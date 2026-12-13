// SPDX-License-Identifier: AGPL-3.0-only
//! Character progression, achievements, starter gear, and tutorial rewards.

use crate::tables::ReadTable;
use std::collections::HashMap;
use std::io;
use std::path::Path;

use darkblood_protocol::jhash;

use crate::{parse_i32, parse_i64};

#[derive(Debug, Clone)]
pub struct AchievementDef {
    pub achieve_id: String,
    pub achieve_hash: u32,
    pub kind: i32,
    pub division: i32,
    pub goal: i64,
    pub accumulate: bool,
    pub requires: Vec<String>,
    pub title: Option<u32>,
}

#[derive(Debug, Clone, Copy)]
pub struct CharStatRow {
    pub class_id: u8,
    pub level: u16,
    pub hp: i32,
    pub mp: i32,
    pub up_exp: i64,
}

#[derive(Debug, Clone)]
pub struct TutorialReward {
    pub item_code: String,
    pub count: u16,
}

#[derive(Debug, Clone)]
pub struct GuildSkillRule {
    pub guild_level: u16,
    pub ar: i64,
    pub points: i64,
    pub requires: Vec<(u16, u8)>,
    pub effect: String,
}

#[derive(Debug, Clone, Default)]
pub struct CharacterAssets {
    pub guild_skills: HashMap<(u16, u8), GuildSkillRule>,
    pub achievements: Vec<AchievementDef>,
    pub char_stats: HashMap<(u8, u16), CharStatRow>,
    pub levelup_ap: HashMap<u16, i32>,
    pub starter_equipment: HashMap<u8, Vec<String>>,
    pub tutorial_rewards: HashMap<String, Vec<TutorialReward>>,
}

impl CharacterAssets {
    pub fn load(dir: &Path) -> io::Result<Self> {
        let mut out = Self::default();

        let invalid = || io::Error::other("Invalid guild skill rule");
        for row in crate::tables::GUILD_SKILLS.read(dir)? {
            let [id, level, guild_level, ar, points, deps, effect] = row.as_slice() else {
                return Err(invalid());
            };
            let key = (
                id.parse().map_err(|_| invalid())?,
                level.parse().map_err(|_| invalid())?,
            );
            let mut requires = Vec::new();
            if deps != "-" {
                for dep in deps.split(',') {
                    let (id, rank) = dep.split_once(':').ok_or_else(invalid)?;
                    requires.push((
                        id.parse().map_err(|_| invalid())?,
                        rank.parse().map_err(|_| invalid())?,
                    ));
                }
            }
            let rule = GuildSkillRule {
                guild_level: guild_level.parse().map_err(|_| invalid())?,
                ar: ar.parse().map_err(|_| invalid())?,
                points: points.parse().map_err(|_| invalid())?,
                requires,
                effect: effect.clone(),
            };
            if rule.ar < 0 || rule.points < 0 || out.guild_skills.insert(key, rule).is_some() {
                return Err(invalid());
            }
        }
        if out
            .guild_skills
            .values()
            .flat_map(|r| &r.requires)
            .any(|k| !out.guild_skills.contains_key(k))
        {
            return Err(invalid());
        }
        for row in crate::tables::ACHIEVEMENTS.read(dir)? {
            if row.len() != 7 {
                return Err(io::Error::other("Missing achievement conditions"));
            }
            {
                let id = row[0].clone();
                let hash = jhash(&id);
                out.achievements.push(AchievementDef {
                    achieve_id: id,
                    achieve_hash: hash,
                    kind: parse_i32(&row[1]),
                    division: parse_i32(&row[2]),
                    goal: parse_i64(&row[3]),
                    accumulate: row[4] == "1",
                    requires: if row[5] == "-" {
                        vec![]
                    } else {
                        row[5].split(',').map(str::to_owned).collect()
                    },
                    title: (row[6] != "-").then(|| jhash(&row[6])),
                });
            }
        }

        let known: std::collections::HashSet<_> =
            out.achievements.iter().map(|a| &a.achieve_id).collect();
        if out
            .achievements
            .iter()
            .any(|a| a.requires.iter().any(|id| !known.contains(id)))
        {
            return Err(io::Error::other("Unknown achievement prerequisite"));
        }
        for row in crate::tables::CHAR_STATS.read(dir)? {
            if row.len() >= 5 {
                let class_id = parse_i32(&row[0]) as u8;
                let level = parse_i32(&row[1]) as u16;
                out.char_stats.insert(
                    (class_id, level),
                    CharStatRow {
                        class_id,
                        level,
                        hp: parse_i32(&row[2]),
                        mp: parse_i32(&row[3]),
                        up_exp: parse_i64(&row[4]),
                    },
                );
            }
        }

        for row in crate::tables::LEVELUP_AP.read(dir)? {
            if row.len() >= 2 {
                out.levelup_ap
                    .insert(parse_i32(&row[0]) as u16, parse_i32(&row[1]));
            }
        }

        for row in crate::tables::STARTER_EQUIPMENT.read(dir)? {
            if row.len() >= 2 {
                let class_id = parse_i32(&row[0]) as u8;
                out.starter_equipment
                    .entry(class_id)
                    .or_default()
                    .push(row[1].clone());
            }
        }

        for row in crate::tables::TUTORIAL_REWARDS.read(dir)? {
            if row.len() >= 3 {
                out.tutorial_rewards
                    .entry(row[0].clone())
                    .or_default()
                    .push(TutorialReward {
                        item_code: row[1].clone(),
                        count: parse_i32(&row[2]).max(1) as u16,
                    });
            }
        }

        Ok(out)
    }

    /// Compute `(level, max_hp, max_mp, exp_to_next)` for a character class and cumulative EXP.
    pub fn level_for_exp(&self, char_class: u8, total_exp: i64) -> (u16, i32, i32, i64) {
        let base_class = char_class & 0x0f;
        let mut level = 1u16;
        let mut remaining = total_exp.max(0);
        let mut hp = 240;
        let mut mp = 50;
        let mut next_up = 144i64;
        while let Some(row) = self.char_stats.get(&(base_class, level)) {
            hp = row.hp;
            mp = row.mp;
            next_up = row.up_exp;
            if row.up_exp <= 0 || remaining < row.up_exp {
                break;
            }
            if !self.char_stats.contains_key(&(base_class, level + 1)) {
                break;
            }
            remaining -= row.up_exp;
            level += 1;
        }
        (level, hp, mp, next_up)
    }

    /// AP gained on reaching `level` (`DictChar:LoadLevelUp`; 3 below Lv 20, else 4 without a row).
    pub fn ap_at_level(&self, level: u16) -> i32 {
        self.levelup_ap
            .get(&level)
            .copied()
            .unwrap_or(if level < 20 { 3 } else { 4 })
    }

    /// AP earned from levels `2..=level` (Lv 1 starts with 0 AP).
    pub fn total_ap(&self, level: u16) -> i32 {
        (2..=level).map(|lv| self.ap_at_level(lv)).sum()
    }

    /// `(upexp, hp, mp)` for a class and level, with the client fallback formula.
    pub fn level_stat(&self, char_class: u8, level: u16) -> (i64, i32, i32) {
        if let Some(row) = self
            .char_stats
            .get(&(char_class, level))
            .or_else(|| self.char_stats.get(&(char_class & 0x0f, level)))
        {
            return (row.up_exp, row.hp, row.mp);
        }
        let lv = i32::from(level);
        (
            (144.0 * 1.5f64.powi(lv - 1)) as i64,
            200 + lv * 150,
            50 + lv * 20,
        )
    }
}
