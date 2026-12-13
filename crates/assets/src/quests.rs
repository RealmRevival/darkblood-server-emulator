// SPDX-License-Identifier: AGPL-3.0-only
//! Quest definitions, mission chains, item groups, subclass promotions, and trial skills.

use crate::tables::ReadTable;
use std::collections::HashMap;
use std::io;
use std::path::Path;

use darkblood_protocol::jhash;

use crate::{parse_i32, parse_i64, parse_u32};

#[derive(Debug, Clone)]
pub struct QuestDef {
    pub quest_id: String,
    pub quest_hash: u32,
    pub exp: i64,
    pub gold: i64,
    pub gp: i32,
    pub offer_group: String,
    pub reward_group: String,
    pub select_group: String,
}

#[derive(Debug, Clone)]
pub struct QuestMissionDef {
    pub mission_id: String,
    pub mission_type: i32,
    pub target_id: String,
    pub target_hash: u32,
    pub target_value: u32,
}

#[derive(Debug, Clone)]
pub struct QuestItemGroupEntry {
    pub item_code: String,
    pub field2: i32,
    pub count: u16,
}

#[derive(Debug, Clone, Default)]
pub struct QuestAssets {
    pub quests: HashMap<u32, QuestDef>,
    pub chains: HashMap<u32, Vec<String>>,
    pub missions: HashMap<String, QuestMissionDef>,
    pub item_groups: HashMap<String, Vec<QuestItemGroupEntry>>,
    pub promotions: HashMap<u32, u8>,
    pub temp_skills_by_hash: HashMap<u32, u16>,
    /// `(quest hash, objective index, mission id)` in quest order.
    pub chain_entries: Vec<(u32, usize, String)>,
}

/// One quest objective a target advances: `(quest hash, objective index, target value)`.
pub type Objective = (u32, usize, u32);

impl QuestAssets {
    pub fn load(dir: &Path) -> io::Result<Self> {
        let mut out = Self::default();

        for row in crate::tables::QUESTS.read(dir)? {
            if row.len() >= 4 {
                let id = row[0].clone();
                let hash = jhash(&id);
                out.quests.insert(
                    hash,
                    QuestDef {
                        quest_id: id,
                        quest_hash: hash,
                        exp: parse_i64(&row[1]),
                        gold: parse_i64(&row[2]),
                        gp: parse_i32(&row[3]),
                        offer_group: row.get(4).cloned().unwrap_or_default(),
                        reward_group: row.get(5).cloned().unwrap_or_default(),
                        select_group: row.get(6).cloned().unwrap_or_default(),
                    },
                );
            }
        }

        for row in crate::tables::QUEST_CHAINS.read(dir)? {
            if row.len() >= 3 {
                let qhash = jhash(&row[0]);
                out.chains.entry(qhash).or_default().push(row[2].clone());
                out.chain_entries
                    .push((qhash, parse_i32(&row[1]).max(0) as usize, row[2].clone()));
            }
        }

        for row in crate::tables::QUEST_MISSIONS.read(dir)? {
            if row.len() >= 4 {
                let mid = row[0].clone();
                let target_id = row[2].clone();
                let target_hash = jhash(&target_id);
                out.missions.insert(
                    mid.clone(),
                    QuestMissionDef {
                        mission_id: mid,
                        mission_type: parse_i32(&row[1]),
                        target_id,
                        target_hash,
                        target_value: parse_u32(&row[3]),
                    },
                );
            }
        }

        for row in crate::tables::QUEST_ITEM_GROUPS.read(dir)? {
            if row.len() >= 4 {
                out.item_groups
                    .entry(row[0].clone())
                    .or_default()
                    .push(QuestItemGroupEntry {
                        item_code: row[1].clone(),
                        field2: parse_i32(&row[2]),
                        count: parse_i32(&row[3]).max(1) as u16,
                    });
            }
        }

        for row in crate::tables::QUEST_PROMOTIONS.read(dir)? {
            if row.len() >= 2 {
                out.promotions
                    .insert(jhash(&row[0]), parse_i32(&row[1]) as u8);
            }
        }

        for row in crate::tables::QUEST_TEMP_SKILLS.read(dir)? {
            if row.len() >= 3 {
                out.temp_skills_by_hash
                    .insert(parse_u32(&row[1]), parse_i32(&row[2]) as u16);
            }
        }

        Ok(out)
    }

    /// `target id -> objectives` for missions of the given types.
    pub fn objectives_by_target(&self, types: &[i32]) -> HashMap<String, Vec<Objective>> {
        let mut out: HashMap<String, Vec<Objective>> = HashMap::new();
        for (qhash, idx, mid) in &self.chain_entries {
            let Some(m) = self.missions.get(mid) else {
                continue;
            };
            if !types.contains(&m.mission_type) || m.target_id.is_empty() {
                continue;
            }
            out.entry(m.target_id.clone())
                .or_default()
                .push((*qhash, *idx, m.target_value));
        }
        out
    }

    /// Monster kill objectives (mission type 0) keyed by monster id.
    pub fn monster_objectives(&self, monster_id: &str) -> Vec<Objective> {
        self.objectives_by_target(&[0])
            .remove(monster_id)
            .unwrap_or_default()
    }

    /// Item collection objectives (mission type 1) keyed by item code.
    pub fn item_objectives(&self) -> HashMap<String, Vec<Objective>> {
        self.objectives_by_target(&[1])
    }

    /// Dungeon clear objectives: `(by dungeon id (type 2), by map id (type 3))`.
    pub fn dungeon_objectives(
        &self,
    ) -> (
        HashMap<String, Vec<Objective>>,
        HashMap<String, Vec<Objective>>,
    ) {
        (
            self.objectives_by_target(&[2]),
            self.objectives_by_target(&[3]),
        )
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    #[test]
    fn hex_columns_parse() {
        let q = super::QuestAssets::load(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/game/quests"),
        )
        .unwrap();
        assert!(q.promotions.values().any(|&c| c == 0x10));
        assert_eq!(q.temp_skills_by_hash.get(&0x9b8e_6fa8), Some(&366));
    }
}
