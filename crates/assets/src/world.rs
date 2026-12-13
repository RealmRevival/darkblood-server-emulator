// SPDX-License-Identifier: AGPL-3.0-only
//! Monsters, dungeon maps/gates/rewards/entry rules, loot tables, money drops, and waypoints.

use crate::tables::ReadTable;
use std::collections::HashMap;
use std::io;
use std::path::Path;

use darkblood_protocol::jhash;

use crate::{parse_f32, parse_f64, parse_i32};

#[derive(Debug, Clone)]
pub struct MonsterAi {
    pub targeting_range: f32,
    pub initial_delay_rate: f32,
    pub attack_time: [f32; 2],
}

#[derive(Debug, Clone)]
pub struct MonsterDef {
    pub ai: Option<String>,
    pub aggro_max: Option<f32>,
    pub aggro_value: Option<f32>,
    pub attack: f32,
    pub defence: f32,
    pub magic_attack: f32,
    pub magic_defence: f32,
    pub critical_chance: f32,
    pub critical_bonus: f32,
    pub monster_id: String,
    pub hp: f32,
    pub level: u16,
    pub exp: f32,
    pub drop_count: u8,
}

#[derive(Debug, Clone)]
pub struct DungeonMapDef {
    pub map_id: String,
    pub dungeon_id: String,
    pub difficulty: u8,
    pub quest_link: String,
    pub same_as: String,
}

#[derive(Debug, Clone)]
pub struct DungeonEntryRule {
    pub map_id: String,
    pub dungeon_id: String,
    pub enter_item_id: String,
    pub enter_item_amount: u16,
    pub enter_limit: i32,
    pub clear_limit: i32,
    pub is_citadel: bool,
}

#[derive(Debug, Clone)]
pub struct WaypointDef {
    pub square: String,
    pub layer: u32,
    pub id: String,
    pub id_hash: u32,
    pub name: String,
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Clone)]
pub struct LootRule {
    pub mon_id: String,
    pub looting_id: String,
    pub prob: f64,
    pub ave_hp: f64,
    pub adjust_hp: bool,
    pub rotate: u32,
}

#[derive(Debug, Clone)]
pub struct LootItemDef {
    pub one_item: String,
    pub groups: Vec<String>,
}

/// `dungeonreward.lua` prize: fixed items, or an equipment kind/level/grade to roll.
#[derive(Debug, Clone, Default)]
pub struct DungeonPrize {
    pub items: Vec<(String, u32)>,
    pub kind: String,
    pub level: u16,
    pub grade: i32,
}

#[derive(Debug, Clone, Default)]
pub struct WorldAssets {
    pub citadel_prizes: HashMap<String, std::collections::BTreeMap<u16, CitadelPool>>,
    /// Cumulative regular and completion boxes, indexed by cleared round minus one.
    pub citadel_rounds: Vec<(u16, u16)>,
    pub explore_durations: HashMap<u16, ExploreDuration>,
    pub cronos_choices: HashMap<(u16, u16), Vec<(String, u32)>>,
    pub explore_prizes: Vec<(f64, DungeonPrize)>,
    pub cronos_periods: Vec<u16>,
    pub castles: HashMap<String, (u8, f32)>,
    pub monster_ai: HashMap<String, MonsterAi>,
    pub monsters: HashMap<u32, MonsterDef>,
    pub map_gates: HashMap<String, Vec<String>>,
    pub dungeon_maps: HashMap<String, DungeonMapDef>,
    pub dungeon_entry_rules: HashMap<String, DungeonEntryRule>,
    pub money_drops: HashMap<String, (f64, f64)>,
    pub looting_monsters: HashMap<String, Vec<LootRule>>,
    pub looting_items: HashMap<String, LootItemDef>,
    pub looting_groups: HashMap<String, Vec<String>>,
    pub waypoints: Vec<WaypointDef>,
    pub waypoint_costs: HashMap<(String, String), i32>,
    pub waypoint_level_ratios: HashMap<u16, f64>,
    pub dungeon_prizes: HashMap<String, DungeonPrize>,
    /// Dungeon id -> `(prize code, [N, S, R, U] probabilities)`.
    pub dungeon_reward_tables: HashMap<String, Vec<(String, [f64; 4])>>,
    /// Citadel ranking season rewards: rank -> `(item code, count)`.
    pub citadel_rank_rewards: HashMap<i32, Vec<(String, u16)>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExploreDuration {
    pub ticket: String,
    pub tickets: u16,
    pub stress: u16,
    pub boxes: u16,
}

fn positive_or_zero(value: &str) -> io::Result<u16> {
    value.parse().map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("Invalid event count {value}"),
        )
    })
}
#[derive(Debug, Clone, Default)]
pub struct CitadelPool {
    pub boxes: [Vec<(String, f64)>; 2],
}

impl WorldAssets {
    pub fn load(dir: &Path) -> io::Result<Self> {
        let mut out = Self::default();
        let invalid = || io::Error::new(io::ErrorKind::InvalidData, "Invalid event reward table");
        let items = |cell: &str| -> io::Result<Vec<(String, u32)>> {
            cell.split(',')
                .map(|part| {
                    let (code, n) = part.split_once(':').ok_or_else(invalid)?;
                    let n = positive_or_zero(n)?;
                    if code.is_empty() || n == 0 {
                        return Err(invalid());
                    }
                    Ok((code.to_string(), u32::from(n)))
                })
                .collect()
        };
        for row in crate::tables::CRONOS_CHOICES.read(dir)? {
            let [period, min, max, cell] = row.as_slice() else {
                return Err(invalid());
            };
            let choices = items(cell)?;
            for level in positive_or_zero(min)?..=positive_or_zero(max)? {
                if out
                    .cronos_choices
                    .insert((positive_or_zero(period)?, level), choices.clone())
                    .is_some()
                {
                    return Err(invalid());
                }
            }
        }
        for row in crate::tables::EXPLORE_PRIZES.read(dir)? {
            let [weight, kind, level, grade, cell] = row.as_slice() else {
                return Err(invalid());
            };
            let weight = weight.parse::<f64>().map_err(|_| invalid())?;
            if !weight.is_finite()
                || weight <= 0.0
                || !matches!(kind.as_str(), "Weapon" | "Armor" | "Accessory" | "fixed")
                || (kind == "fixed") != (cell != "-")
            {
                return Err(invalid());
            }
            out.explore_prizes.push((
                weight,
                DungeonPrize {
                    kind: kind.clone(),
                    level: positive_or_zero(level)?,
                    grade: positive_or_zero(grade)?.into(),
                    items: if cell == "-" { vec![] } else { items(cell)? },
                },
            ));
        }
        if (out.explore_prizes.iter().map(|p| p.0).sum::<f64>() - 1.0).abs() > 1e-6 {
            return Err(invalid());
        }
        for row in crate::tables::CITADEL_ROUNDS.read(dir)? {
            let [round, regular, finish] = row.as_slice() else {
                return Err(invalid());
            };
            if usize::from(positive_or_zero(round)?) != out.citadel_rounds.len() + 1 {
                return Err(invalid());
            }
            out.citadel_rounds
                .push((positive_or_zero(regular)?, positive_or_zero(finish)?));
        }
        for row in crate::tables::EXPLORE_DURATIONS.read(dir)? {
            let [time, ticket, cost, stress, boxes] = row.as_slice() else {
                return Err(invalid());
            };
            let time = positive_or_zero(time)?;
            let rule = ExploreDuration {
                ticket: ticket.clone(),
                tickets: positive_or_zero(cost)?,
                stress: positive_or_zero(stress)?,
                boxes: positive_or_zero(boxes)?,
            };
            if time == 0
                || ticket.is_empty()
                || rule.tickets == 0
                || rule.boxes == 0
                || out.explore_durations.insert(time, rule).is_some()
            {
                return Err(invalid());
            }
        }
        let periods = crate::tables::CRONOS_PERIODS.read(dir)?;
        let [row] = periods.as_slice() else {
            return Err(invalid());
        };
        out.cronos_periods = row
            .iter()
            .map(|v| positive_or_zero(v))
            .collect::<io::Result<_>>()?;
        if out.citadel_rounds.is_empty()
            || out.explore_durations.is_empty()
            || out
                .cronos_periods
                .iter()
                .any(|&p| (1..=50).any(|l| !out.cronos_choices.contains_key(&(p, l))))
            || out.cronos_periods.len() != 4
            || out.cronos_periods[0] == 0
            || out.cronos_periods.windows(2).any(|w| w[0] >= w[1])
        {
            return Err(invalid());
        }

        for row in crate::tables::CASTLES.read(dir)? {
            let [id, kind, tax] = row.as_slice() else {
                return Err(io::Error::other("Invalid castle"));
            };
            let kind = kind.parse::<u8>().map_err(io::Error::other)?;
            let tax = tax.parse::<f32>().map_err(io::Error::other)?;
            if !(0.0..=1.0).contains(&tax) || out.castles.insert(id.clone(), (kind, tax)).is_some()
            {
                return Err(io::Error::other("Invalid castle rule"));
            }
        }
        let invalid_monster = || io::Error::other("Invalid monster or AI profile");
        let number = |cell: &str| {
            cell.parse::<f32>()
                .ok()
                .filter(|n| n.is_finite() && *n >= 0.0)
                .ok_or_else(invalid_monster)
        };
        let optional = |cell: &str| (cell != "-").then(|| number(cell)).transpose();
        for row in crate::tables::MONSTER_AI.read(dir)? {
            let [id, range, delay, min, max] = row.as_slice() else {
                return Err(invalid_monster());
            };
            let ai = MonsterAi {
                targeting_range: number(range)?,
                initial_delay_rate: number(delay)?,
                attack_time: [number(min)?, number(max)?],
            };
            if out.monster_ai.insert(id.clone(), ai).is_some() {
                return Err(invalid_monster());
            }
        }
        for row in crate::tables::MONSTERS.read(dir)? {
            let [
                id,
                hp,
                level,
                exp,
                count,
                ai,
                max,
                value,
                atk,
                def,
                matk,
                mdef,
                crit,
                bonus,
            ] = row.as_slice()
            else {
                return Err(invalid_monster());
            };
            if ai != "-" && !out.monster_ai.contains_key(ai) {
                return Err(invalid_monster());
            }
            let monster = MonsterDef {
                monster_id: id.clone(),
                hp: parse_f32(hp),
                level: parse_i32(level).max(1) as u16,
                exp: parse_f32(exp),
                drop_count: parse_i32(count).max(0) as u8,
                ai: (ai != "-").then(|| ai.clone()),
                aggro_max: optional(max)?,
                aggro_value: optional(value)?,
                attack: number(atk)?,
                defence: number(def)?,
                magic_attack: number(matk)?,
                magic_defence: number(mdef)?,
                critical_chance: number(crit)?,
                critical_bonus: number(bonus)?,
            };
            if monster.critical_chance > 1.0 || out.monsters.insert(jhash(id), monster).is_some() {
                return Err(invalid_monster());
            }
        }

        for row in crate::tables::MAP_GATES.read(dir)? {
            if row.len() >= 2 {
                let list = row[1]
                    .split(',')
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .collect();
                out.map_gates.insert(row[0].clone(), list);
            }
        }

        for row in crate::tables::DUNGEON_MAPS.read(dir)? {
            if row.len() >= 3 {
                let map_id = row[0].clone();
                out.dungeon_maps.insert(
                    map_id.clone(),
                    DungeonMapDef {
                        map_id,
                        dungeon_id: row[1].clone(),
                        difficulty: parse_i32(&row[2]).max(0) as u8,
                        quest_link: row.get(3).cloned().unwrap_or_default(),
                        same_as: row.get(4).cloned().unwrap_or_default(),
                    },
                );
            }
        }

        for row in crate::tables::DUNGEON_ENTRY_RULES.read(dir)? {
            if row.len() >= 7 {
                let map_id = row[0].clone();
                out.dungeon_entry_rules.insert(
                    map_id.clone(),
                    DungeonEntryRule {
                        map_id,
                        dungeon_id: row[1].clone(),
                        enter_item_id: row[2].clone(),
                        enter_item_amount: parse_i32(&row[3]).max(0) as u16,
                        enter_limit: parse_i32(&row[4]),
                        clear_limit: parse_i32(&row[5]),
                        is_citadel: row[6] == "1",
                    },
                );
            }
        }

        for row in crate::tables::MONEY_DROPS.read(dir)? {
            if row.len() >= 3 {
                out.money_drops
                    .insert(row[0].clone(), (parse_f64(&row[1]), parse_f64(&row[2])));
            }
        }

        for row in crate::tables::LOOTING_MONSTERS.read(dir)? {
            if row.len() >= 7 {
                out.looting_monsters
                    .entry(row[0].clone())
                    .or_default()
                    .push(LootRule {
                        mon_id: row[1].clone(),
                        looting_id: row[2].clone(),
                        prob: parse_f64(&row[3]),
                        ave_hp: parse_f64(&row[4]),
                        adjust_hp: row[5] == "1",
                        rotate: parse_i32(&row[6]).max(1) as u32,
                    });
            }
        }

        for row in crate::tables::LOOTING_ITEMS.read(dir)? {
            if !row.is_empty() {
                let groups = row
                    .get(2)
                    .map(|s| {
                        s.split(',')
                            .filter(|v| !v.is_empty())
                            .map(str::to_owned)
                            .collect()
                    })
                    .unwrap_or_default();
                out.looting_items.insert(
                    row[0].clone(),
                    LootItemDef {
                        one_item: row.get(1).cloned().unwrap_or_default(),
                        groups,
                    },
                );
            }
        }

        for row in crate::tables::LOOTING_GROUPS.read(dir)? {
            if row.len() >= 2 {
                let items = row[1]
                    .split(',')
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .collect();
                out.looting_groups.insert(row[0].clone(), items);
            }
        }

        for row in crate::tables::DUNGEON_REWARD_PRIZES.read(dir)? {
            if row.len() >= 4 {
                let items = row
                    .get(4)
                    .map(|cell| {
                        cell.split(',')
                            .filter_map(|e| e.split_once(':'))
                            .map(|(c, n)| (c.to_owned(), n.trim().parse().unwrap_or(1)))
                            .collect()
                    })
                    .unwrap_or_default();
                out.dungeon_prizes.insert(
                    row[0].clone(),
                    DungeonPrize {
                        items,
                        kind: row[1].clone(),
                        level: parse_i32(&row[2]).max(0) as u16,
                        grade: parse_i32(&row[3]),
                    },
                );
            }
        }

        for row in crate::tables::CITADEL_PRIZES.read(dir)? {
            let [map, level, kind, prize, weight] = row.as_slice() else {
                return Err(invalid());
            };
            let weight = weight.parse::<f64>().map_err(|_| invalid())?;
            if !out.dungeon_prizes.contains_key(prize) || !(0.0..=1.0).contains(&weight) {
                return Err(invalid());
            }
            out.citadel_prizes
                .entry(map.clone())
                .or_default()
                .entry(positive_or_zero(level)?)
                .or_default()
                .boxes
                .get_mut(usize::from(positive_or_zero(kind)?))
                .ok_or_else(invalid)?
                .push((prize.clone(), weight));
        }
        for levels in out.citadel_prizes.values() {
            for pool in levels.values() {
                for rewards in &pool.boxes {
                    if (rewards.iter().map(|(_, weight)| weight).sum::<f64>() - 1.0).abs() > 1e-6 {
                        return Err(invalid());
                    }
                }
            }
        }
        if out
            .dungeon_entry_rules
            .values()
            .any(|rule| rule.is_citadel && !out.citadel_prizes.contains_key(&rule.dungeon_id))
        {
            return Err(invalid());
        }

        for row in crate::tables::DUNGEON_REWARD_DUNGEONS.read(dir)? {
            if row.len() >= 6 {
                out.dungeon_reward_tables
                    .entry(row[0].clone())
                    .or_default()
                    .push((
                        row[1].clone(),
                        [
                            parse_f64(&row[2]),
                            parse_f64(&row[3]),
                            parse_f64(&row[4]),
                            parse_f64(&row[5]),
                        ],
                    ));
            }
        }

        for row in crate::tables::CITADEL_RANK_REWARDS.read(dir)? {
            if row.len() >= 3 {
                out.citadel_rank_rewards
                    .entry(parse_i32(&row[0]))
                    .or_default()
                    .push((row[1].clone(), parse_i32(&row[2]).max(1) as u16));
            }
        }

        for row in crate::tables::WAYPOINTS.read(dir)? {
            if row.len() >= 6 {
                let id = row[2].clone();
                let id_hash = jhash(&id);
                out.waypoints.push(WaypointDef {
                    square: row[0].clone(),
                    layer: parse_i32(&row[1]).max(0) as u32,
                    id,
                    id_hash,
                    name: row[3].clone(),
                    x: parse_f32(&row[4]),
                    y: parse_f32(&row[5]),
                });
            }
        }

        for row in crate::tables::WAYPOINT_COSTS.read(dir)? {
            if row.len() >= 3 {
                out.waypoint_costs
                    .insert((row[0].clone(), row[1].clone()), parse_i32(&row[2]));
            }
        }

        for row in crate::tables::WAYPOINT_LEVEL_RATIOS.read(dir)? {
            if row.len() >= 2 {
                out.waypoint_level_ratios
                    .insert(parse_i32(&row[0]) as u16, parse_f64(&row[1]));
            }
        }

        Ok(out)
    }

    /// Regular map a quest map duplicates (`same_as`), else the map itself.
    pub fn map_copy_of<'a>(&'a self, map_code: &'a str) -> &'a str {
        self.dungeon_maps
            .get(map_code)
            .filter(|m| !m.same_as.is_empty())
            .map_or(map_code, |m| m.same_as.as_str())
    }

    /// Waypoint of a town layer (`layer_net_id`: high dword `jhash(square)`, low dword layer).
    pub fn waypoint_info(&self, layer_net_id: u64) -> Option<&WaypointDef> {
        self.waypoints.iter().find(|w| {
            (u64::from(darkblood_protocol::hashing::jhash(&w.square)) << 32 | u64::from(w.layer))
                == layer_net_id
        })
    }

    /// Waypoint teleport AR cost (`DictSquarePortal::GetCost`: `int(base * ratio + 0.5)`).
    pub fn portal_cost(&self, start: &str, dest: &str, level: u16) -> i64 {
        if start.is_empty() || dest.is_empty() || start == dest {
            return 0;
        }
        let Some(&base) = self
            .waypoint_costs
            .get(&(start.to_owned(), dest.to_owned()))
        else {
            return 0;
        };
        let max_lv = self
            .waypoint_level_ratios
            .keys()
            .copied()
            .max()
            .unwrap_or(1);
        let lv = level.clamp(1, max_lv.max(1));
        let ratio = self.waypoint_level_ratios.get(&lv).copied().unwrap_or(1.0);
        (f64::from(base) * ratio + 0.5).max(0.0) as i64
    }
}
