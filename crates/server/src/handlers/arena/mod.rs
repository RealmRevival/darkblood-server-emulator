// SPDX-License-Identifier: AGPL-3.0-only
//! Arena: channels and rooms (`2304`..`2307`, `5137`..`5180`), teams (`5269`..`5275`), 1v1 town
//! duels (`5097`..`5113`), league season rankings (`2550`/`2552`) and the GBB minigame
//! (`2715`..`2720`).

mod match_results;
use match_results::{handle_duel_result, handle_finish_game, route_league};
mod rooms;
pub use rooms::leave_room;
use rooms::{handle_create_room, handle_join_room, room_peers};
mod matchmaking;
use matchmaking::handle_team;
mod duels;
use duels::{deliver_duel_dialog, handle_duel_start};

use std::sync::atomic::Ordering;

use darkblood_database::CharacterRecord;
use darkblood_protocol::messages::arena::{
    ArenaBanishUserAck, ArenaBanishUserReq, ArenaChangeRoomCharInfoAck, ArenaChangeRoomCharInfoReq,
    ArenaChangeRoomHostAck, ArenaChangeRoomHostReq, ArenaChangeSlotCharInfoAck,
    ArenaChangeSlotCharInfoReq, ArenaChangeTeamInfoAck, ArenaChangeTeamInfoReq, ArenaCreateRoomAck,
    ArenaCreateRoomReq, ArenaFinishGameNot, ArenaFinishGameReq, ArenaGetInviteListAck,
    ArenaGetInviteListReq, ArenaGetRoomListAck, ArenaGetRoomListReq, ArenaJoinLayerAck,
    ArenaJoinLayerNot, ArenaJoinLayerReq, ArenaJoinRoomAck, ArenaJoinRoomReq, ArenaJoinSquareAck,
    ArenaJoinSquareReq, ArenaLeaveRoomAck, ArenaLeaveRoomReq, ArenaLeaveSquareAck,
    ArenaLeaveSquareReq, ArenaRandomMatchingRequestAck, ArenaRandomMatchingRequestReq,
    ArenaReadyGameAck, ArenaReadyGameReq, ArenaSquare, ArenaSquareChangeRelayAddressNot,
    ArenaSquareListAck, ArenaSquareListReq, ArenaStartGameAck, ArenaStartGameReq,
    ArenaTeamBanishAck, ArenaTeamBanishReq, ArenaTeamChangeHostAck, ArenaTeamChangeHostReq,
    ArenaTeamCreateAck, ArenaTeamCreateReq, ArenaTeamInfo, ArenaTeamJoinAck, ArenaTeamJoinReq,
    ArenaTeamLeaveAck, ArenaTeamLeaveReq, DuelInfo, DuelP2pDirectConnectResultNot, DuelRefuseAck,
    DuelRefuseReq, DuelRequestAck, DuelRequestReq, DuelResultAck, DuelResultInfo, DuelResultReq,
    DuelStartAck, DuelStartNot, DuelStartReq, GbbChallengeAck, GbbChallengeReq, GbbGiveupAck,
    GbbGiveupReq, LeagueSeasonArenaCharStatInitAck, LeagueSeasonArenaCharStatInitReq,
    LeagueSeasonArenaCharStatUpdateAck, LeagueSeasonArenaCharStatUpdateReq,
    LeagueSeasonArenaGetMyRankAck, LeagueSeasonArenaGetMyRankReq, LeagueSeasonArenaGetRankAck,
    LeagueSeasonArenaGetRankReq, MinigameGbbStartAck, MinigameGbbStartReq,
};
use darkblood_protocol::messages::character::ArenaGradeInfo;
use darkblood_protocol::proudnet::relay_address;
use darkblood_protocol::results;
use rand::Rng;

use crate::game::league::{
    league_arena_info, league_ladder, league_rank, record_league_match_result,
};
use crate::handlers::char_id_from_uid;
use crate::handlers::lobby::select::learned_skill_map;
use crate::handlers::skills::proficiency_values_for_char;
use crate::state::{ActiveDuel, ArenaRoom, OnlinePlayer, ServerState};
use crate::transport::GameSession;

/// Arena channels: `(uid, name, load)`.
const ARENA_CHANNELS: [(i64, &str, u32); 2] = [
    (101, "Colosseum Channel 1", 45),
    (102, "Gladiator Channel 2", 20),
];
const DEFAULT_ARENA_SQUARE: i64 = 101;

fn current(state: &ServerState, sess: &GameSession) -> Option<CharacterRecord> {
    state.db.get_character(sess.char_id?).ok().flatten()
}

fn next_id(state: &ServerState) -> i64 {
    state.arena_ids.fetch_add(1, Ordering::Relaxed)
}

pub fn route(
    state: &ServerState,
    sess: &mut GameSession,
    opcode: u32,
    corr: u64,
    body: &[u8],
) -> bool {
    if route_league(state, sess, opcode, corr, body) {
        return true;
    }
    match opcode {
        ArenaSquareListReq::OPCODE => sess.reply(
            &ArenaSquareListAck {
                result: 0,
                squares: ARENA_CHANNELS
                    .iter()
                    .map(|&(uid, name, load)| ArenaSquare {
                        square_id: uid as u64,
                        name: name.into(),
                        load,
                    })
                    .collect(),
            },
            corr,
        ),
        ArenaJoinSquareReq::OPCODE => {
            let uid = ArenaJoinSquareReq::from_bytes(body).map_or(0, |r| r.channel_uid);
            if sess.char_id.is_none() {
                sess.reply(
                    &ArenaJoinSquareAck {
                        result: results::NO_EXIST_CHAR as _,
                        square_id: 0,
                    },
                    corr,
                );
            } else if !ARENA_CHANNELS.iter().any(|c| c.0 == uid) {
                sess.reply(
                    &ArenaJoinSquareAck {
                        result: results::INVALID_STATE as _,
                        square_id: 0,
                    },
                    corr,
                );
            } else {
                sess.arena.square_id = Some(uid);
                sess.send(&ArenaSquareChangeRelayAddressNot {
                    p2p_address: relay_address(state.relay_port),
                });
                sess.reply(
                    &ArenaJoinSquareAck {
                        result: 0,
                        square_id: uid,
                    },
                    corr,
                );
            }
        }
        ArenaLeaveSquareReq::OPCODE => {
            leave_room(state, sess);
            sess.arena.square_id = None;
            sess.reply(&ArenaLeaveSquareAck { result: 0 }, corr);
        }
        ArenaGetRoomListReq::OPCODE => {
            let rooms: Vec<_> = state
                .arena_rooms
                .lock()
                .values()
                .map(|r| r.info.clone())
                .collect();
            sess.reply(
                &ArenaGetRoomListAck {
                    result: 0,
                    flag: true,
                    room_count: rooms.len() as i32,
                    rooms,
                },
                corr,
            );
        }
        ArenaCreateRoomReq::OPCODE => handle_create_room(state, sess, corr, body),
        ArenaJoinRoomReq::OPCODE => handle_join_room(state, sess, corr, body),
        ArenaLeaveRoomReq::OPCODE => {
            leave_room(state, sess);
            sess.reply(&ArenaLeaveRoomAck::default(), corr);
        }
        ArenaGetInviteListReq::OPCODE => sess.reply(&ArenaGetInviteListAck::default(), corr), // coverage: empty
        ArenaTeamCreateReq::OPCODE
        | ArenaTeamJoinReq::OPCODE
        | ArenaTeamLeaveReq::OPCODE
        | ArenaChangeTeamInfoReq::OPCODE => handle_team(state, sess, opcode, corr, body),
        DuelRequestReq::OPCODE => {
            let target = DuelRequestReq::from_bytes(body).map_or(0, |r| r.target_uid);
            deliver_duel_dialog(state, sess, corr, target, false);
        }
        DuelRefuseReq::OPCODE => {
            let target = DuelRefuseReq::from_bytes(body).map_or(0, |r| r.challenger_uid);
            deliver_duel_dialog(state, sess, corr, target, true);
        }
        DuelStartReq::OPCODE => handle_duel_start(state, sess, corr, body),
        DuelP2pDirectConnectResultNot::OPCODE => {}
        DuelResultReq::OPCODE => handle_duel_result(state, sess, corr, body),
        ArenaJoinLayerReq::OPCODE => {
            let layer = ArenaJoinLayerReq::from_bytes(body).map_or(0, |r| r.layer_net_id);
            let square = sess.arena.square_id.unwrap_or(DEFAULT_ARENA_SQUARE);
            sess.reply(
                &ArenaJoinLayerAck {
                    result: 0,
                    arena_square_uid: square,
                    join_layer_net_id: layer,
                    join_square_uid: square,
                },
                corr,
            );
            sess.send(&ArenaJoinLayerNot {
                players: Vec::new(),
            });
        }
        ArenaBanishUserReq::OPCODE => sess.reply(&ArenaBanishUserAck::default(), corr), // coverage: empty
        ArenaChangeRoomHostReq::OPCODE => {
            let new_host = char_id_from_uid(
                ArenaChangeRoomHostReq::from_bytes(body).map_or(0, |r| r.new_host_uid),
            );
            let me = sess.char_id.unwrap_or(0);
            let ok = sess.arena.room_id.is_some_and(|r| {
                let mut rooms = state.arena_rooms.lock();
                match rooms.get_mut(&r) {
                    Some(room)
                        if room.info.host_uid as i64 == me && room.members.contains(&new_host) =>
                    {
                        room.info.host_uid = new_host as u64;
                        true
                    }
                    _ => false,
                }
            });
            if ok {
                let ack = ArenaChangeRoomHostAck {
                    result: 0,
                    new_host_uid: new_host,
                };
                sess.reply(&ack, corr);
                for p in room_peers(state, sess.arena.room_id, me) {
                    state.send_msg_to(p, &ack);
                }
            } else {
                sess.reply(
                    &ArenaChangeRoomHostAck {
                        result: results::INVALID_STATE as _,
                        new_host_uid: 0,
                    },
                    corr,
                );
            }
        }
        ArenaStartGameReq::OPCODE => sess.reply(
            &ArenaStartGameAck {
                result: 0,
                rand_sync: 1,
                played_map_id: 1,
                ..Default::default()
            },
            corr,
        ),
        ArenaFinishGameReq::OPCODE => handle_finish_game(state, sess),
        ArenaReadyGameReq::OPCODE => {
            let ready = ArenaReadyGameReq::from_bytes(body).is_ok_and(|r| r.is_ready);
            let me = sess.char_id.unwrap_or(0);
            let in_room = sess.arena.room_id.is_some_and(|r| {
                state
                    .arena_rooms
                    .lock()
                    .get(&r)
                    .is_some_and(|room| room.members.contains(&me))
            });
            if !in_room {
                sess.reply(
                    &ArenaReadyGameAck {
                        result: results::INVALID_STATE as _,
                        ..Default::default()
                    },
                    corr,
                );
            } else {
                let ack = ArenaReadyGameAck {
                    result: 0,
                    char_uid: me,
                    is_ready: ready,
                };
                sess.reply(&ack, corr);
                for p in room_peers(state, sess.arena.room_id, me) {
                    state.send_msg_to(p, &ack);
                }
            }
        }
        ArenaRandomMatchingRequestReq::OPCODE => {
            sess.reply(&ArenaRandomMatchingRequestAck { result: 0 }, corr)
        }
        ArenaChangeRoomCharInfoReq::OPCODE => {
            let req = ArenaChangeRoomCharInfoReq::from_bytes(body).unwrap_or_default();
            sess.reply(
                &ArenaChangeRoomCharInfoAck {
                    result: 0,
                    char_uid: sess.char_id.unwrap_or(0),
                    team_id: req.team_id,
                    is_ready: req.is_ready,
                    ..Default::default()
                },
                corr,
            );
        }
        ArenaChangeSlotCharInfoReq::OPCODE => {
            sess.reply(&ArenaChangeSlotCharInfoAck::default(), corr)
        }
        ArenaTeamBanishReq::OPCODE => sess.reply(&ArenaTeamBanishAck::default(), corr), // coverage: empty
        ArenaTeamChangeHostReq::OPCODE => {
            let new_host_uid =
                ArenaTeamChangeHostReq::from_bytes(body).map_or(0, |r| r.new_host_uid);
            sess.reply(
                &ArenaTeamChangeHostAck {
                    result: 0,
                    new_host_uid,
                },
                corr,
            );
        }
        MinigameGbbStartReq::OPCODE => sess.reply(&MinigameGbbStartAck { result: 0 }, corr),
        GbbChallengeReq::OPCODE => {
            let choice = GbbChallengeReq::from_bytes(body).map_or(0, |r| r.choice);
            let server_choice = rand::thread_rng().gen_range(0..3i16);
            let outcome = if choice == server_choice {
                0
            } else if (choice - server_choice).rem_euclid(3) == 1 {
                1
            } else {
                2
            };
            sess.reply(
                &GbbChallengeAck {
                    result: 0,
                    server_choice,
                    outcome,
                },
                corr,
            );
        }
        GbbGiveupReq::OPCODE => sess.reply(&GbbGiveupAck { result: 0 }, corr),
        _ => return false,
    }
    true
}
