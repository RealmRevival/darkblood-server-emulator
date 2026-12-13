// SPDX-License-Identifier: AGPL-3.0-only
//! Dungeon events: war flags, telemetry, beginner guides, Cronos, Explore (Forest of Oblivion)
//! and clear rankings.

use darkblood_protocol::messages::dungeon::{
    ActiveWarFlagReq, ClearRankHistoryInfoAck, ClearRankHistoryInfoReq, ClearRankInfoAck,
    ClearRankInfoReq, CronosDateAck, CronosDateReq, CronosInfoAck, CronosInfoReq, CronosRewardAck,
    CronosRewardReq, CronosStampAck, CronosStampReq, CronosTodayTimeAck, CronosTodayTimeReq,
    ExploreCancelAck, ExploreCancelByUserUidAck, ExploreCancelByUserUidReq, ExploreCancelReq,
    ExploreGetRewardAck, ExploreGetRewardReq, ExploreJoinAck, ExploreJoinReq, ExploreLeaveAck,
    ExploreLeaveReq, ExploreStartAck, ExploreStartReq,
};
use darkblood_protocol::messages::quests::GuideBeginnerUpdateReq;
use darkblood_protocol::results;

use crate::game::progression::now_secs;
use crate::state::ServerState;
use crate::transport::GameSession;

/// `eEGS_FRAME_STAT_NOT`: client frame-rate telemetry after dungeon results (no ACK).
pub const OPCODE_FRAME_STAT_NOT: u32 = 2204;

pub fn route(
    state: &ServerState,
    sess: &mut GameSession,
    opcode: u32,
    corr: u64,
    body: &[u8],
) -> bool {
    match opcode {
        ActiveWarFlagReq::OPCODE => {
            if let Ok(r) = ActiveWarFlagReq::from_bytes(body) {
                sess.active_war_flag = r.war_flag_id;
            }
        }
        OPCODE_FRAME_STAT_NOT => {}
        GuideBeginnerUpdateReq::OPCODE => {} // recorded only; no ACK
        CronosRewardReq::OPCODE => {
            let req = CronosRewardReq::from_bytes(body).ok();
            let mut ack = CronosRewardAck::default();
            let outcome = req.ok_or(INVALID_STATE).and_then(|r| {
                ack.index = r.index;
                ack.reward_select = r.reward_select;
                let mut ch = character(state, sess)?;
                let prize = attendance::select(
                    &state.game_data,
                    &mut ch,
                    r.index,
                    r.reward_select,
                    now_secs(),
                )?;
                ack.items = grant(state, ch, prize)?;
                Ok(())
            });
            ack.result = outcome.err().unwrap_or_default() as _;
            sess.reply(&ack, corr);
        }
        CronosInfoReq::OPCODE => sess.reply(&CronosInfoAck::default(), corr), // coverage: empty
        CronosDateReq::OPCODE => sess.reply(
            &CronosDateAck {
                date: date(now_secs()),
                result: 0,
            },
            corr,
        ),
        CronosTodayTimeReq::OPCODE => sess.reply(&CronosTodayTimeAck::default(), corr), // coverage: empty
        CronosStampReq::OPCODE => sess.reply(&CronosStampAck::default(), corr), // coverage: empty
        ExploreStartReq::OPCODE
        | ExploreJoinReq::OPCODE
        | ExploreCancelReq::OPCODE
        | ExploreCancelByUserUidReq::OPCODE
        | ExploreGetRewardReq::OPCODE => explore::route(state, sess, opcode, corr, body),
        ExploreLeaveReq::OPCODE => sess.reply(&ExploreLeaveAck { result: 0 }, corr),
        ClearRankHistoryInfoReq::OPCODE => {
            let r = ClearRankHistoryInfoReq::from_bytes(body).unwrap_or_default();
            sess.reply(
                &ClearRankHistoryInfoAck {
                    result: 0,
                    start_time: now_secs(),
                    cur_page: r.page,
                    map_id: r.map_id,
                    ..Default::default()
                },
                corr,
            );
        }
        ClearRankInfoReq::OPCODE => {
            let r = ClearRankInfoReq::from_bytes(body).unwrap_or_default();
            sess.reply(
                &ClearRankInfoAck {
                    result: 0,
                    cur_page: r.page,
                    map_id: r.map_id,
                    ..Default::default()
                },
                corr,
            );
        }
        _ => return false,
    }
    true
}

mod attendance;
mod explore;
use crate::game::inventory::{add_reward_items, has_room};
use darkblood_database::CharacterRecord;
use darkblood_protocol::{
    results::INVALID_STATE,
    types::{Item, UPDATE_OWNER},
};
pub use explore::complete;

fn character(state: &ServerState, sess: &GameSession) -> Result<CharacterRecord, i32> {
    state
        .db
        .get_character(sess.char_id.ok_or(INVALID_STATE)?)
        .ok()
        .flatten()
        .ok_or(INVALID_STATE)
}

// The consumed claim and the inventory change share a single character write.
fn grant(
    state: &ServerState,
    mut ch: CharacterRecord,
    prize: (String, u32),
) -> Result<Vec<Item>, i32> {
    let gd = &state.game_data;
    let rewards = [prize];
    if !has_room(gd, &ch, &rewards) {
        return Err(results::INVEN_FULL);
    }
    let indices = add_reward_items(gd, &mut ch, &rewards);
    if indices.is_empty() {
        return Err(INVALID_STATE);
    }
    state.db.save_character(&ch).map_err(|_| INVALID_STATE)?;
    Ok(indices
        .into_iter()
        .map(|i| ch.items[i].to_wire(gd, UPDATE_OWNER))
        .collect())
}

fn date(at: i64) -> [u8; 12] {
    let t = super::citadel::date6(at);
    let mut bytes = [0; 12];
    for (chunk, n) in bytes
        .as_chunks_mut::<2>()
        .0
        .iter_mut()
        .zip([t.year, t.month, t.day, t.hour, t.minute, t.second])
    {
        chunk.copy_from_slice(&n.to_le_bytes());
    }
    bytes
}
