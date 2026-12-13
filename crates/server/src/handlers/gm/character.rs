// SPDX-License-Identifier: AGPL-3.0-only
use super::*;

pub(super) fn handle_character(
    state: &ServerState,
    sess: &GameSession,
    opcode: u32,
    corr: u64,
    body: &[u8],
) -> bool {
    let gd = &state.game_data;
    match opcode {
        CheatLevelUpReq::OPCODE => {
            let target = CheatLevelUpReq::from_bytes(body).map_or(1, |r| r.target_level);
            let Some(mut ch) = current(state, sess) else {
                sess.reply(
                    &CheatLevelUpAck {
                        result: results::NO_EXIST_CHAR as _,
                        ..Default::default()
                    },
                    corr,
                );
                return true;
            };
            let (_, mark) = apply_level_up(gd, &mut ch, i64::from(target));
            save(state, &ch);
            let layer = state.online_player(ch.id).map_or(0, |p| p.layer_id);
            sess.reply(
                &CheatLevelUpAck {
                    result: 0,
                    character: world_details(state, &ch, layer),
                },
                corr,
            );
            sess.send(&level_up_not(&ch));
            if let Some(base) = mark {
                let (tab, item) = rune_slate_notices(&ch, base);
                sess.send(&tab);
                sess.send(&item);
            }
        }
        CheatLearnAllSkillReq::OPCODE => sess.reply(&CheatLearnAllSkillAck::default(), corr), // coverage: empty
        CheatLearnSkillReq::OPCODE => {
            let req = CheatLearnSkillReq::from_bytes(body).unwrap_or_default();
            let ch = with_char(state, sess, |ch| {
                apply_learn_skill(ch, i64::from(req.skill_id), i64::from(req.skill_level));
                ch.clone()
            });
            let skills = ch
                .map(|c| {
                    learned_skill_map(&c)
                        .into_iter()
                        .filter(|(k, _)| i32::from(*k) == i32::from(req.skill_id))
                        .map(|(_, v)| v)
                        .collect()
                })
                .unwrap_or_default();
            sess.reply(&CheatLearnSkillAck { result: 0, skills }, corr);
        }
        CheatPleaseReq::OPCODE => {
            let cheat = CheatPleaseReq::from_bytes(body).unwrap_or_default().cheat;
            sess.reply(&CheatPleaseAck { result: 0, cheat }, corr);
        }
        CheatInsertCoinReq::OPCODE => {
            let coins = CheatInsertCoinReq::from_bytes(body).map_or(0, |r| r.coins);
            let total = with_char(state, sess, |ch| {
                apply_rebirth_coins_delta(ch, i64::from(coins))
            })
            .unwrap_or(i64::from(coins.max(0)));
            let clamped = total.min(i64::from(i16::MAX)) as i16;
            sess.reply(
                &CheatInsertCoinAck {
                    result: 0,
                    total_coins: clamped,
                },
                corr,
            );
            sess.send(&RebirthCoinChangeNot {
                result: 0,
                coins: clamped,
            });
        }
        CheatInsertArReq::OPCODE => {
            let amount = CheatInsertArReq::from_bytes(body).map_or(0, |r| r.amount);
            let cur_ar = with_char(state, sess, |ch| apply_ar_delta(ch, amount)).unwrap_or(0);
            sess.reply(&CheatInsertArAck { result: 0, cur_ar }, corr);
        }
        CheatInsertApReq::OPCODE => {
            let amount = CheatInsertApReq::from_bytes(body).map_or(0, |r| r.amount);
            with_char(state, sess, |ch| apply_ap_delta(gd, ch, amount));
            sess.reply(&CheatInsertApAck::default(), corr);
        }
        CheatPromotionReq::OPCODE => {
            let job = CheatPromotionReq::from_bytes(body).map_or(0, |r| r.target_job);
            with_char(state, sess, |ch| ch.char_class = job);
            sess.reply(&CheatPromotionAck { result: 0, job }, corr);
        }
        CheatChangeStressReq::OPCODE => {
            let r = CheatChangeStressReq::from_bytes(body).unwrap_or_default();
            let not = with_char(state, sess, |ch| {
                apply_stress(ch, r.stress, Some(r.stress_pcb), Some(r.stress_week))
            })
            .unwrap_or(darkblood_protocol::messages::system::StressChangedNot {
                stress: r.stress as i16,
                stress_pcb: r.stress_pcb as i16,
                stress_week: r.stress_week as i16,
                ..Default::default()
            });
            sess.send(&not);
        }
        CheatProficiencyChangeReq::OPCODE => {
            let r = CheatProficiencyChangeReq::from_bytes(body).unwrap_or_default();
            if let Ok(idx) = usize::try_from(r.prof_type)
                && idx < PROFICIENCY_SLOTS
            {
                with_char(state, sess, |ch| {
                    if ch.proficiencies.len() < PROFICIENCY_SLOTS {
                        ch.proficiencies.resize(PROFICIENCY_SLOTS, 0.0);
                    }
                    ch.proficiencies[idx] = r.value;
                });
            }
            sess.reply(
                &CheatProficiencyChangeAck {
                    result: 0,
                    prof_type: r.prof_type,
                    value: r.value,
                },
                corr,
            );
        }
        CheatPetSatietyReq::OPCODE => {
            let r = CheatPetSatietyReq::from_bytes(body).unwrap_or_default();
            let satiety = i32::from(r.satiety).clamp(0, pet_max_energy(state));
            if let Some(mut ch) = current(state, sess) {
                let summoned = ch.summoned_pet;
                let mut drained = false;
                if let Some(pet) = pet_for_feeding(&mut ch) {
                    pet.satiety = satiety;
                    pet.is_cash_food = r.is_cash_food;
                    if summoned == Some(pet.uid) && satiety <= 0 {
                        pet.satiety = 1;
                        drained = true;
                    }
                }
                save(state, &ch);
                sess.reply(
                    &CheatPetSatietyAck {
                        result: 0,
                        satiety: satiety as i16,
                        is_cash_food: r.is_cash_food,
                    },
                    corr,
                );
                if drained {
                    consume_pet_energy(state, &mut ch, 1);
                    save(state, &ch);
                }
            } else {
                sess.reply(
                    &CheatPetSatietyAck {
                        result: 0,
                        satiety: satiety as i16,
                        is_cash_food: r.is_cash_food,
                    },
                    corr,
                );
            }
        }
        CheatPetEvolutionReq::OPCODE => {
            let pet_id = CheatPetEvolutionReq::from_bytes(body).map_or(0, |r| r.pet_id);
            sess.reply(
                &CheatPetEvolutionAck {
                    result: 0,
                    pet_uid: 1,
                    new_pet_id: pet_id,
                    skills: Vec::new(),
                },
                corr,
            );
        }
        CheatInitSkillReq::OPCODE => {
            let sp = with_char(state, sess, |ch| apply_skill_reset(gd, ch)).unwrap_or(0);
            sess.send(&InitSkillNot {
                result: 0,
                sp,
                skills: BTreeMap::new(),
            });
        }
        CheatInitProficiencyReq::OPCODE => {
            let pf = CheatInitProficiencyReq::from_bytes(body).map_or(0, |r| r.pf_index);
            let skills =
                with_char(state, sess, |ch| reset_proficiency(state, ch, pf)).unwrap_or_default();
            sess.reply(
                &CheatInitProficiencyAck {
                    result: 0,
                    pf_index: pf,
                    skills,
                },
                corr,
            );
        }
        CheatPetLevelReq::OPCODE => {
            let level = CheatPetLevelReq::from_bytes(body).map_or(1, |r| r.level);
            let done = with_char(state, sess, |ch| {
                let uid = ch.summoned_pet?;
                let pet = ch.pets.iter_mut().find(|p| p.uid == uid)?;
                pet.level = u16::from(level).clamp(1, gd.pets.max_level().max(1));
                pet.exp = 0;
                Some((pet.uid, pet.level))
            })
            .flatten();
            let ack = match done {
                Some((pet_uid, lv)) => CheatPetLevelAck {
                    result: 0,
                    pet_uid,
                    level: lv.min(255) as u8,
                    exp: 0,
                },
                None => CheatPetLevelAck {
                    result: results::INVALID_STATE as _,
                    ..Default::default()
                },
            };
            sess.reply(&ack, corr);
        }
        CheatLeagueSeasonArenaStatExpReq::OPCODE => {
            let exp = CheatLeagueSeasonArenaStatExpReq::from_bytes(body).map_or(0, |r| r.exp);
            with_char(state, sess, |ch| ch.league_stat_exp = i64::from(exp));
        }
        _ => return false,
    }
    true
}
