// SPDX-License-Identifier: AGPL-3.0-only
//! Life-skill tables: target kinds (fishing holes, gathering nodes, crafting stations), gathering
//! and fishing yields, crafting recipes, profession levels, fishing items and town GTargets.

use crate::tables::ReadTable;
use std::collections::HashMap;
use std::io;
use std::path::Path;

use crate::{parse_f32, parse_f64, parse_i32, parse_i64};

pub const FISHING: &str = "fishing";
pub const GATHERING: &str = "gathering";
pub const MAKING: &str = "making";
/// `ProficiencyType` of fishing and the 9009 Fishing skill.
pub const FISHING_PROFICIENCY: i32 = 9;
/// 30 minutes per Type 47 permit (accumulates on reuse).
pub const FISHING_PERMIT_DURATION_SEC: i64 = 1800;

/// `DictTarget` entry (`(ResourceNum, ResourceIdx)` of a town map object).
#[derive(Debug, Clone, Default)]
pub struct TargetKind {
    pub kind: String,
    pub id: String,
    pub resource_num: i32,
    pub resource_idx: i32,
    pub always_show: bool,
    pub demand_lv: u16,
    pub req_skill: u16,
    pub req_skill_lv: u16,
    pub req_proficiency: f32,
    pub req_item: String,
    pub enable_rate: f64,
    pub regen_second: f64,
    pub regen_prob: f64,
}

/// `(item, count, weight)`.
pub type WeightedItem = (String, u32, f64);

/// `DictKairo:LoadGathering`.
#[derive(Debug, Clone, Default)]
pub struct GatheringKairo {
    pub id: String,
    pub target: String,
    pub proficiency_type: i32,
    pub proficiency_up: f32,
    pub jackpot_prob: f64,
    pub req_items: Vec<String>,
    pub items: Vec<WeightedItem>,
    pub jackpot_items: Vec<WeightedItem>,
}

/// `DictKairo:LoadFishing`.
#[derive(Debug, Clone, Default)]
pub struct FishingKairo {
    pub id: String,
    pub target: String,
    pub proficiency_type: i32,
    pub max_time: i32,
    pub groups: Vec<(String, f64)>,
    /// `(boost group, bonus item group, probability)`.
    pub add_groups: Vec<(String, String, f64)>,
}

/// `DictKairo:LoadMaking`.
#[derive(Debug, Clone, Default)]
pub struct MakingRecipe {
    pub id: String,
    pub target: String,
    pub proficiency_type: i32,
    pub req_skill: u16,
    pub req_skill_lv: u16,
    pub req_proficiency: f32,
    pub buy_price: i64,
    pub success_rate: f64,
    pub success_up: f32,
    pub fail_up: f32,
    pub req_items: Vec<(String, u32)>,
    pub items: Vec<WeightedItem>,
    pub fail_items: Vec<WeightedItem>,
}

/// Profession skill level (`DictSkill:LoadSkill` with `ProficiencyType`).
#[derive(Debug, Clone, Default)]
pub struct LifeSkillLevel {
    pub skill: u16,
    pub level: u16,
    pub max_proficiency: f32,
    pub proficiency_type: i32,
    pub id: String,
    pub demand_lv: u16,
    pub demand_proficiency: f32,
}

/// Recipe skill (`Type = m`).
#[derive(Debug, Clone, Default)]
pub struct RecipeSkill {
    pub skill: u16,
    pub level: u16,
    pub id: String,
    pub demand_lv: u16,
    pub demand_skill: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct LifeSkillAssets {
    pub targets: HashMap<(i32, i32), TargetKind>,
    pub gathering: HashMap<String, GatheringKairo>,
    /// Fishing hole target id -> catch entry.
    pub fishing: HashMap<String, FishingKairo>,
    pub fish_groups: HashMap<String, Vec<WeightedItem>>,
    pub making: HashMap<String, MakingRecipe>,
    pub skills: Vec<LifeSkillLevel>,
    pub recipes: HashMap<(u16, u16), RecipeSkill>,
    pub baits: HashMap<String, i32>,
    pub proficiency_items: HashMap<String, i32>,
    pub permits: HashMap<String, String>,
    pub boost_groups: HashMap<String, Vec<String>>,
    /// Square -> `(uid, target kind)` of the town map objects that are life-skill targets.
    pub town_targets: HashMap<String, Vec<(i32, TargetKind)>>,
}

fn dec2(text: &str) -> Vec<(String, u32)> {
    text.split(',')
        .filter_map(|e| e.split_once(':'))
        .map(|(c, n)| (c.to_owned(), n.parse().unwrap_or(1)))
        .collect()
}

fn dec3(text: &str) -> Vec<WeightedItem> {
    text.split(',')
        .filter_map(|e| {
            let mut p = e.splitn(3, ':');
            Some((
                p.next()?.to_owned(),
                p.next()?.parse().ok()?,
                p.next()?.parse().ok()?,
            ))
        })
        .collect()
}

fn list(text: &str) -> Vec<String> {
    text.split(',')
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

impl LifeSkillAssets {
    pub fn load(dir: &Path) -> io::Result<Self> {
        let mut out = Self::default();
        for r in crate::tables::TARGETS.read(dir)? {
            if r.len() >= 13 {
                let t = TargetKind {
                    kind: r[0].clone(),
                    id: r[1].clone(),
                    resource_num: parse_i32(&r[2]),
                    resource_idx: parse_i32(&r[3]),
                    always_show: r[4] == "1",
                    demand_lv: parse_i32(&r[5]).max(0) as u16,
                    req_skill: parse_i32(&r[6]).max(0) as u16,
                    req_skill_lv: parse_i32(&r[7]).max(0) as u16,
                    req_proficiency: parse_f32(&r[8]),
                    req_item: r[9].clone(),
                    enable_rate: parse_f64(&r[10]),
                    regen_second: parse_f64(&r[11]),
                    regen_prob: parse_f64(&r[12]),
                };
                out.targets.insert((t.resource_num, t.resource_idx), t);
            }
        }
        for r in crate::tables::GATHERING.read(dir)? {
            if r.len() >= 8 {
                out.gathering.insert(
                    r[0].clone(),
                    GatheringKairo {
                        id: r[0].clone(),
                        target: r[1].clone(),
                        proficiency_type: parse_i32(&r[2]),
                        proficiency_up: parse_f32(&r[3]),
                        jackpot_prob: parse_f64(&r[4]),
                        req_items: list(&r[5]),
                        items: dec3(&r[6]),
                        jackpot_items: dec3(&r[7]),
                    },
                );
            }
        }
        for r in crate::tables::FISHING.read(dir)? {
            if r.len() >= 6 {
                let groups = r[4]
                    .split(',')
                    .filter_map(|e| e.split_once(':'))
                    .map(|(g, p)| (g.to_owned(), p.parse().unwrap_or(0.0)))
                    .collect();
                let add_groups = r[5]
                    .split(',')
                    .filter_map(|e| {
                        let mut p = e.splitn(3, ':');
                        Some((
                            p.next()?.to_owned(),
                            p.next()?.to_owned(),
                            p.next()?.parse().ok()?,
                        ))
                    })
                    .collect();
                out.fishing.insert(
                    r[1].clone(),
                    FishingKairo {
                        id: r[0].clone(),
                        target: r[1].clone(),
                        proficiency_type: parse_i32(&r[2]),
                        max_time: parse_i32(&r[3]),
                        groups,
                        add_groups,
                    },
                );
            }
        }
        for r in crate::tables::FISH_GROUPS.read(dir)? {
            if r.len() >= 4 {
                out.fish_groups.entry(r[0].clone()).or_default().push((
                    r[1].clone(),
                    parse_i32(&r[2]).max(1) as u32,
                    parse_f64(&r[3]),
                ));
            }
        }
        for r in crate::tables::MAKING.read(dir)? {
            if r.len() >= 13 {
                out.making.insert(
                    r[0].clone(),
                    MakingRecipe {
                        id: r[0].clone(),
                        target: r[1].clone(),
                        proficiency_type: parse_i32(&r[2]),
                        req_skill: parse_i32(&r[3]).max(0) as u16,
                        req_skill_lv: parse_i32(&r[4]).max(0) as u16,
                        req_proficiency: parse_f32(&r[5]),
                        buy_price: parse_i64(&r[6]),
                        success_rate: parse_f64(&r[7]),
                        success_up: parse_f32(&r[8]),
                        fail_up: parse_f32(&r[9]),
                        req_items: dec2(&r[10]),
                        items: dec3(&r[11]),
                        fail_items: dec3(&r[12]),
                    },
                );
            }
        }
        for r in crate::tables::LIFE_SKILLS.read(dir)? {
            if r.len() >= 7 {
                out.skills.push(LifeSkillLevel {
                    skill: parse_i32(&r[0]).max(0) as u16,
                    level: parse_i32(&r[1]).max(0) as u16,
                    max_proficiency: parse_f32(&r[2]),
                    proficiency_type: parse_i32(&r[3]),
                    id: r[4].clone(),
                    demand_lv: parse_i32(&r[5]).max(0) as u16,
                    demand_proficiency: parse_f32(&r[6]),
                });
            }
        }
        for r in crate::tables::LIFE_RECIPES.read(dir)? {
            if r.len() >= 5 {
                let skill = parse_i32(&r[0]).max(0) as u16;
                let level = parse_i32(&r[1]).max(0) as u16;
                out.recipes.insert(
                    (skill, level),
                    RecipeSkill {
                        skill,
                        level,
                        id: r[2].clone(),
                        demand_lv: parse_i32(&r[3]).max(0) as u16,
                        demand_skill: list(&r[4]),
                    },
                );
            }
        }
        for r in crate::tables::FISHING_ITEMS.read(dir)? {
            if r.len() >= 3 {
                match r[0].as_str() {
                    "bait" => {
                        out.baits.insert(r[1].clone(), parse_i32(&r[2]));
                    }
                    "proficiency" => {
                        out.proficiency_items.insert(r[1].clone(), parse_i32(&r[2]));
                    }
                    "permit" => {
                        out.permits.insert(r[1].clone(), r[2].clone());
                    }
                    _ => {}
                }
            }
        }
        for r in crate::tables::FISHING_BOOST_GROUPS.read(dir)? {
            if r.len() >= 2 {
                out.boost_groups.insert(r[0].clone(), list(&r[1]));
            }
        }
        for r in crate::tables::GTARGETS.read(dir)? {
            if r.len() >= 4
                && let Some(kind) = out.targets.get(&(parse_i32(&r[2]), parse_i32(&r[3])))
            {
                out.town_targets
                    .entry(r[0].clone())
                    .or_default()
                    .push((parse_i32(&r[1]), kind.clone()));
            }
        }
        Ok(out)
    }

    /// `(bonus item group, probability)` when `boost_code` boosts this hole.
    pub fn fishing_boost_bonus(
        &self,
        kairo: &FishingKairo,
        boost_code: &str,
    ) -> Option<(String, f64)> {
        kairo
            .add_groups
            .iter()
            .find(|(bg, _, _)| {
                self.boost_groups
                    .get(bg)
                    .is_some_and(|l| l.iter().any(|c| c == boost_code))
            })
            .map(|(_, ig, p)| (ig.clone(), *p))
    }

    /// `MaxProficiency` of a life skill at the learned level (0 when not learned).
    pub fn max_proficiency(&self, skill: u16, level: u16) -> f32 {
        self.skills
            .iter()
            .filter(|s| s.skill == skill && s.level <= level)
            .map(|s| s.max_proficiency)
            .fold(0.0, f32::max)
    }

    /// Profession skill id (e.g. `spnw19301`) -> `(NameIndex, level)`.
    pub fn skill_level_by_id(&self, id: &str) -> Option<(u16, u16)> {
        self.skills
            .iter()
            .find(|s| s.id == id)
            .map(|s| (s.skill, s.level))
    }
}
