// SPDX-License-Identifier: AGPL-3.0-only
//! Fishing permits, bait, proficiency and per-session casting.
use super::*;

/// `JERI_FISHING_04` "You need more bait."
const FISHING_NEED_BAIT: i32 = 417;
/// `JERI_FISHING_05` "You didn't catch anything."
const FISHING_NOTHING: i32 = 418;

/// Inventory item (not equipped, not in the depot) whose ItemID hash is `item_id`.
fn find_item(ch: &CharacterRecord, item_id: u32) -> Option<usize> {
    ch.items.iter().position(|i| {
        i.container != DEPOT_CONTAINER
            && i.container != EQUIPPED_CONTAINER
            && jhash(&i.code) == item_id
            && i.count > 0
    })
}

/// The carried bait (Type 45) with ItemID hash `bait_id`.
fn bait(state: &ServerState, ch: &CharacterRecord, bait_id: u32) -> Option<usize> {
    find_item(ch, bait_id).filter(|&i| {
        state
            .game_data
            .life_skills
            .baits
            .contains_key(&ch.items[i].code)
    })
}

/// Remaining milliseconds of a permit for `hole_id` (0 when absent or expired).
pub fn active_fishing_license_ms(ch: &CharacterRecord, hole_id: &str, at: f64) -> i64 {
    ch.fishing_licenses
        .get(hole_id)
        .map_or(0, |l| (((l.expires_at - at) * 1000.0) as i64).max(0))
}

/// Active permits on town entry (`2541`); expired ones are dropped.
pub fn send_fishing_licenses(state: &ServerState, sess: &GameSession) {
    let Some(mut ch) = current(state, sess) else {
        return;
    };
    let at = now();
    let before = ch.fishing_licenses.len();
    ch.fishing_licenses.retain(|hole, l| {
        let remain = ((l.expires_at - at) * 1000.0) as i64;
        if remain > 0 {
            sess.send(&FishingLicenseChangeNot {
                result: 0,
                fishing_hole_id: hash_i32(hole),
                remain_time: remain,
                item_id: if l.item.is_empty() {
                    0
                } else {
                    hash_i32(&l.item)
                },
            });
        }
        remain > 0
    });
    if ch.fishing_licenses.len() != before {
        let _ = state.db.save_character(&ch);
    }
}

/// Type 47 permit items: unlock or extend a special hole by 30 minutes each (`2541`).
pub fn use_fishing_permit_item(
    state: &ServerState,
    sess: &GameSession,
    ch: &mut CharacterRecord,
    code: &str,
    use_count: u16,
) {
    let Some(hole) = state.game_data.life_skills.permits.get(code).cloned() else {
        return;
    };
    let at = now();
    let base = ch
        .fishing_licenses
        .get(&hole)
        .map_or(at, |l| l.expires_at.max(at));
    let expires_at = base + (FISHING_PERMIT_DURATION_SEC * i64::from(use_count.max(1))) as f64;
    ch.fishing_licenses.insert(
        hole.clone(),
        FishingLicense {
            item: code.to_owned(),
            expires_at,
        },
    );
    sess.send(&FishingLicenseChangeNot {
        result: 0,
        fishing_hole_id: hash_i32(&hole),
        remain_time: (((expires_at - at) * 1000.0) as i64).max(1),
        item_id: hash_i32(code),
    });
}

/// Whether a fishing proficiency item (Type 46) cannot raise it any more.
pub fn fishing_proficiency_item_at_cap(
    state: &ServerState,
    ch: &CharacterRecord,
    code: &str,
) -> bool {
    if state
        .game_data
        .life_skills
        .proficiency_items
        .get(code)
        .copied()
        .unwrap_or(0)
        == 0
    {
        return false;
    }
    let skill = proficiency_to_life_skill(FISHING_PROFICIENCY).unwrap_or(9009);
    let cap = state
        .game_data
        .life_skills
        .max_proficiency(skill, skill_level(ch, skill));
    proficiency(ch, FISHING_PROFICIENCY) >= cap
}

/// Type 46 items raise fishing proficiency by `AdjValue` each (`2529` with the new total).
pub fn use_fishing_proficiency_item(
    state: &ServerState,
    sess: &GameSession,
    ch: &mut CharacterRecord,
    code: &str,
    use_count: u16,
) {
    let gain = state
        .game_data
        .life_skills
        .proficiency_items
        .get(code)
        .copied()
        .unwrap_or(0);
    if gain == 0 {
        return;
    }
    let (changed, prof) = raise_proficiency(
        state,
        ch,
        FISHING_PROFICIENCY,
        (gain * i32::from(use_count.max(1))) as f32,
    );
    if changed {
        sess.send(&FishingProficiencyNot {
            result: 0,
            proficiency: prof,
            proficiency_type: FISHING_PROFICIENCY,
        });
    }
}

/// End the character's cast loop (`2525`, layer change, leaving town, disconnect).
pub fn stop_fishing(state: &ServerState, sess: &GameSession) {
    if let Some(id) = sess.char_id {
        state.fishing.lock().remove(&id);
    }
}

fn roll_group(state: &ServerState, group: &str) -> Option<(String, u32)> {
    state
        .game_data
        .life_skills
        .fish_groups
        .get(group)
        .and_then(|e| pick(e))
}

/// A catch from the hole's groups (their weights may sum below 1: nothing caught).
fn roll_catch(state: &ServerState, k: &FishingKairo) -> Option<(String, u32)> {
    let roll = rand::thread_rng().r#gen::<f64>();
    let mut total = 0.0;
    for (group, w) in &k.groups {
        total += w;
        if roll < total {
            return roll_group(state, group);
        }
    }
    None
}

/// `2523 FishingStartReq` -> `2524`, then the server keeps casting (the client does not resend):
/// each cast takes `MaxTime` minus the bait's reduction, uses one bait and ends with `2527`.
pub fn handle_fishing_start(state: &ServerState, sess: &GameSession, corr: u64, body: &[u8]) {
    let req = FishingStartReq::from_bytes(body).unwrap_or_default();
    let gd = &state.game_data;
    let refuse = |result| FishingStartAck { result };
    let ch = current(state, sess);
    let kairo = gd.life_skills.fishing.get(&req.fishing_hole_id).cloned();
    let hole = gd
        .life_skills
        .targets
        .values()
        .find(|t| t.id == req.fishing_hole_id)
        .cloned();
    let (Some(ch), Some(kairo), Some(hole)) = (ch, kairo, hole) else {
        sess.reply(&refuse(results::INVALID_STATE), corr);
        return;
    };
    if ch.level < hole.demand_lv
        || skill_level(&ch, hole.req_skill) < hole.req_skill_lv
        || proficiency(&ch, FISHING_PROFICIENCY) < hole.req_proficiency
        || (!hole.req_item.is_empty() && active_fishing_license_ms(&ch, &hole.id, now()) <= 0)
    {
        sess.reply(&refuse(results::INVALID_STATE), corr);
        return;
    }
    if bait(state, &ch, req.bait_item_id).is_none() {
        sess.reply(&refuse(FISHING_NEED_BAIT), corr);
        return;
    }
    let cast = state.alloc_cast_id();
    state.fishing.lock().insert(ch.id, cast);
    sess.reply(&refuse(0), corr);
    let arc = state.arc();
    let permit = !hole.req_item.is_empty();
    let mut jobs = state.jobs.lock();
    while jobs.try_join_next().is_some() {}
    jobs.spawn(fish_loop(
        arc,
        ch.id,
        cast,
        kairo,
        req.bait_item_id,
        req.boost_item_id,
        permit,
    ));
}

async fn fish_loop(
    state: std::sync::Arc<ServerState>,
    char_id: i64,
    cast: u64,
    kairo: FishingKairo,
    bait_id: u32,
    boost_id: i32,
    permit: bool,
) {
    let live = |s: &ServerState| s.fishing.lock().get(&char_id) == Some(&cast);
    loop {
        if !live(&state) {
            return;
        }
        let Some(mut ch) = state.db.get_character(char_id).ok().flatten() else {
            return;
        };
        if permit && active_fishing_license_ms(&ch, &kairo.target, now()) <= 0 {
            ch.fishing_licenses.remove(&kairo.target);
            let _ = state.db.save_character(&ch);
            state.send_msg_to(
                char_id,
                &FishingLicenseExpireNot {
                    expire_fishing_hole_id: hash_i32(&kairo.target),
                },
            );
            state.fishing.lock().remove(&char_id);
            return;
        }
        let Some(b) = bait(&state, &ch, bait_id) else {
            state.send_msg_to(
                char_id,
                &FishingFailedNot {
                    result: FISHING_NEED_BAIT,
                },
            );
            state.fishing.lock().remove(&char_id);
            return;
        };
        let reduction = state
            .game_data
            .life_skills
            .baits
            .get(&ch.items[b].code)
            .copied()
            .unwrap_or(0);
        let secs = f64::from((kairo.max_time - reduction).max(1));
        tokio::time::sleep(std::time::Duration::from_secs_f64(secs)).await;
        if !live(&state) || !finish_cast(&state, char_id, &kairo, bait_id, boost_id) {
            return;
        }
    }
}

/// One cast: use a bait (and a matching boost item), roll the catch (and the boost bonus),
/// send `2527`. `false` ends the loop (bags full).
fn finish_cast(
    state: &ServerState,
    char_id: i64,
    kairo: &FishingKairo,
    bait_id: u32,
    boost_id: i32,
) -> bool {
    let gd = &state.game_data;
    let Some(mut ch) = state.db.get_character(char_id).ok().flatten() else {
        return false;
    };
    let Some(b) = bait(state, &ch, bait_id) else {
        return true; // the loop reports the missing bait
    };
    let mut catches: Vec<(String, u32)> = roll_catch(state, kairo).into_iter().collect();
    let mut boost = None;
    if boost_id != 0
        && boost_id != -1
        && let Some(i) = find_item(&ch, boost_id as u32)
        && let Some((group, p)) = gd.life_skills.fishing_boost_bonus(kairo, &ch.items[i].code)
    {
        boost = Some(i);
        if rand::thread_rng().r#gen::<f64>() < p {
            catches.extend(roll_group(state, &group));
        }
    }
    let bait_uid = ch.items[b].uid;
    let boost_uid = boost.map(|i| ch.items[i].uid);
    if !catches.is_empty() {
        let mut probe = ch.clone();
        probe.items.retain(|i| {
            !((i.uid == bait_uid && i.count <= 1) || (Some(i.uid) == boost_uid && i.count <= 1))
        });
        if free_cells(&probe).len() < slots_needed(gd, Some(&probe), &catches) {
            state.send_msg_to(
                char_id,
                &FishingFailedNot {
                    result: results::INVEN_FULL,
                },
            );
            state.fishing.lock().remove(&char_id);
            return false;
        }
    }
    let mut updates = Vec::new();
    for uid in std::iter::once(bait_uid).chain(boost_uid) {
        if let Some(p) = ch.items.iter().position(|i| i.uid == uid) {
            ch.items[p].count = ch.items[p].count.saturating_sub(1);
            let mut w = ch.items[p].to_wire(gd, UPDATE_OWNER);
            if ch.items[p].count == 0 {
                ch.items.remove(p);
                w.count = 0;
            }
            updates.push(w);
        }
    }
    if catches.is_empty() {
        let _ = state.db.save_character(&ch);
        state.send_msg_to(
            char_id,
            &FishingResultNot {
                result: FISHING_NOTHING,
                items: updates,
                license_time: false,
            },
        );
        return true;
    }
    let stored = add_reward_items(gd, &mut ch, &catches);
    updates.extend(
        stored
            .iter()
            .map(|&i| ch.items[i].to_wire(gd, UPDATE_OWNER)),
    );
    let _ = state.db.save_character(&ch);
    state.send_msg_to(
        char_id,
        &FishingResultNot {
            result: 0,
            items: updates,
            license_time: false,
        },
    );
    true
}
