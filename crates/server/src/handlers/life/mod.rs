// SPDX-License-Identifier: AGPL-3.0-only
//! Town GTargets and life skills: target list (`5124`/`5125`/`5126`), gathering and crafting
//! (`2177`/`2496`) and fishing (`2523`-`2529`, permits `2541`/`2542`).

mod gathering;
use gathering::handle_gathering;
mod crafting;
use crafting::craft;
pub use crafting::handle_npc_making_kairo;

use darkblood_assets::life_skills::{
    FISHING_PERMIT_DURATION_SEC, FISHING_PROFICIENCY, FishingKairo, MakingRecipe, TargetKind,
};
use darkblood_database::{CharacterRecord, FishingLicense};
use darkblood_protocol::hashing::jhash;
use darkblood_protocol::messages::fishing::{
    FishingFailedNot, FishingLicenseChangeNot, FishingLicenseExpireNot, FishingProficiencyNot,
    FishingResultNot, FishingStartAck, FishingStartReq, FishingStopAck, FishingStopReq,
};
use darkblood_protocol::messages::inventory::AddedItemNotice;
use darkblood_protocol::messages::quests::{
    ActKairoAck, ActKairoReq, KairoResult, NpcMakingKairoAck, NpcMakingKairoReq,
};
use darkblood_protocol::messages::system::{ChangeGTargetNot, GTargetListAck, TargetState};
use darkblood_protocol::results;
use darkblood_protocol::types::{DEPOT_CONTAINER, EQUIPPED_CONTAINER, Item, UPDATE_OWNER};
use rand::Rng;

use crate::game::inventory::{
    add_gold, add_reward_items, bag_item_count, free_cells, slots_needed, take_bag_items,
};
use crate::game::life_targets::square_of_layer;
use crate::game::progression::now;
use crate::handlers::skills::proficiency_values_for_char;
use crate::state::ServerState;
use crate::transport::GameSession;

pub const OPCODE_GTARGET_LIST_REQ: u32 = 5124;
/// `JERI_GATHERING_00` "This item has been collected by another player."
const GATHERING_COLLECTED: i32 = 5;
mod fishing;
pub use fishing::*;

/// Life skill index of a proficiency type (`0..=9`).
pub fn proficiency_to_life_skill(pf: i32) -> Option<u16> {
    const MAP: [u16; 10] = [9007, 9008, 9000, 9001, 9002, 9003, 9004, 9005, 9006, 9009];
    MAP.get(usize::try_from(pf).ok()?).copied()
}

fn skill_level(ch: &CharacterRecord, skill: u16) -> u16 {
    ch.skills.get(&skill).copied().unwrap_or(0)
}

fn proficiency(ch: &CharacterRecord, pf: i32) -> f32 {
    proficiency_values_for_char(ch)
        .get(pf as usize)
        .copied()
        .unwrap_or(0.0)
}

fn current(state: &ServerState, sess: &GameSession) -> Option<CharacterRecord> {
    state.db.get_character(sess.char_id?).ok().flatten()
}

fn hash_i32(text: &str) -> i32 {
    jhash(text) as i32
}

/// Add proficiency (scaled by `life_proficiency_rate`), capped by the skill's `MaxProficiency`.
fn raise_proficiency(
    state: &ServerState,
    ch: &mut CharacterRecord,
    pf: i32,
    amount: f32,
) -> (bool, f32) {
    let rate = state.options.read().number("life_proficiency_rate", 1.0) as f32;
    let mut values = proficiency_values_for_char(ch);
    let Some(cur) = values.get(pf as usize).copied() else {
        return (false, 0.0);
    };
    let cap = proficiency_to_life_skill(pf).map_or(0.0, |s| {
        state
            .game_data
            .life_skills
            .max_proficiency(s, skill_level(ch, s))
    });
    let new = cap.min(cur + amount * rate);
    if new <= cur {
        return (false, cur);
    }
    values[pf as usize] = new;
    ch.proficiencies = values;
    (true, new)
}

/// The town square of the session's character.
fn session_square(state: &ServerState, sess: &GameSession) -> Option<String> {
    let layer =
        current(state, sess).map(|c| crate::handlers::lobby::square::town_layer(Some(&c)))?;
    square_of_layer(&state.game_data, layer)
}

/// `5126 ChangeGTargetNot` to every player standing in the town `square`.
pub fn broadcast_targets(state: &ServerState, square: &str, targets: Vec<TargetState>) {
    if targets.is_empty() {
        return;
    }
    let not = ChangeGTargetNot { result: 0, targets };
    let players: Vec<_> = state.online.read().values().cloned().collect();
    for p in players {
        if square_of_layer(&state.game_data, p.layer_id).as_deref() == Some(square) {
            p.handle.send(&not);
        }
    }
}

/// Bring back depleted gathering nodes and announce them (any session timer advances it).
pub fn tick_regeneration(state: &ServerState) {
    let scale = state.options.read().number("gather_respawn_time", 1.0);
    let changes = state.life_targets.lock().regenerate(scale, now());
    for (square, states) in changes {
        broadcast_targets(state, &square, states);
    }
}

/// `5124` (town loaded) -> `5125`; then the players already there, the auto-feed selection,
/// the guild state and the fishing permits.
pub fn handle_get_gtarget_list(state: &ServerState, sess: &mut GameSession, corr: u64) {
    let targets = session_square(state, sess)
        .map(|sq| {
            state
                .life_targets
                .lock()
                .states(&state.game_data, &sq, now())
        })
        .unwrap_or_default();
    sess.reply(&GTargetListAck { result: 0, targets }, corr);
    crate::game::world::player_ready(state, sess);
    crate::handlers::pets::restore_cash_food(state, sess);
    crate::handlers::guild::send_guild_state(state, sess);
    send_fishing_licenses(state, sess);
    if !sess.greeted {
        sess.greeted = true;
        sess.send(&server_banner());
    }
}

/// Server banner shown once per connection in the system chat. It is the author attribution
/// that NOTICE.md (AGPL-3.0 section 7(b)) requires every version to keep displaying.
fn server_banner() -> darkblood_protocol::messages::social::ChatAck {
    darkblood_protocol::messages::social::ChatAck {
        result: 0,
        channel: 1,
        sender: "[Server]".to_owned(),
        message: "Dark Blood Server Emulator by saitatter - github.com/RealmRevival/darkblood-server-emulator".to_owned(),
        ..Default::default()
    }
}

/// Weighted pick from `(code, count, weight)` entries.
fn pick(entries: &[(String, u32, f64)]) -> Option<(String, u32)> {
    let live: Vec<_> = entries.iter().filter(|e| e.2 > 0.0).collect();
    let total: f64 = live.iter().map(|e| e.2).sum();
    if live.is_empty() || total <= 0.0 {
        return None;
    }
    let mut roll = rand::thread_rng().r#gen::<f64>() * total;
    for e in &live {
        roll -= e.2;
        if roll < 0.0 {
            return Some((e.0.clone(), e.1));
        }
    }
    live.last().map(|e| (e.0.clone(), e.1))
}

fn kairo_result(
    state: &ServerState,
    id: &str,
    changed: bool,
    jackpot: bool,
    prof: f32,
    rolled: &[(String, u32)],
    items: Vec<Item>,
) -> KairoResult {
    let _ = state;
    KairoResult {
        kairo_id: id.to_owned(),
        proficiency_changed: changed,
        jackpot,
        proficiency: prof,
        notices: rolled
            .iter()
            .map(|(c, n)| AddedItemNotice {
                item_id: jhash(c),
                count: *n as u16,
                ..Default::default()
            })
            .collect(),
        items,
    }
}

/// `2177 ActKairoReq`: gathering, crafting at a station, or a plain Kairo action.
pub fn handle_act_kairo(state: &ServerState, sess: &GameSession, corr: u64, body: &[u8]) {
    let req = ActKairoReq::from_bytes(body).unwrap_or_default();
    let gd = &state.game_data;
    if gd.life_skills.gathering.contains_key(&req.kairo_id) {
        return handle_gathering(state, sess, corr, &req);
    }
    if gd.life_skills.making.contains_key(&req.kairo_id) {
        let (result, kairo, remain_gold) = craft(state, sess, &req.kairo_id);
        sess.reply(
            &ActKairoAck {
                result,
                kairo,
                remain_gold,
            },
            corr,
        );
        return;
    }
    sess.reply(
        &ActKairoAck {
            result: 0,
            kairo: KairoResult {
                kairo_id: req.kairo_id,
                ..Default::default()
            },
            remain_gold: current(state, sess).map_or(0, |c| c.gold),
        },
        corr,
    );
}

pub fn route(
    state: &ServerState,
    sess: &mut GameSession,
    opcode: u32,
    corr: u64,
    body: &[u8],
) -> bool {
    match opcode {
        OPCODE_GTARGET_LIST_REQ => handle_get_gtarget_list(state, sess, corr),
        ActKairoReq::OPCODE => handle_act_kairo(state, sess, corr, body),
        NpcMakingKairoReq::OPCODE => handle_npc_making_kairo(state, sess, corr, body),
        FishingStartReq::OPCODE => handle_fishing_start(state, sess, corr, body),
        FishingStopReq::OPCODE => {
            stop_fishing(state, sess);
            sess.reply(&FishingStopAck { result: 0 }, corr);
        }
        _ => return false,
    }
    true
}
