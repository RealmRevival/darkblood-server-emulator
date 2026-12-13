// SPDX-License-Identifier: AGPL-3.0-only
//! Skill learning costs and skill damage/cooldown formulas.

use crate::tables::ReadTable;
use std::collections::HashMap;
use std::io;
use std::path::Path;

use crate::{parse_f32, parse_i32, parse_i64};

#[derive(Debug, Clone, Copy)]
pub struct SkillCost {
    pub demand_sp: i32,
    pub demand_ar: i64,
}

#[derive(Debug, Clone)]
pub struct SkillFormula {
    pub skill_index: u16,
    pub level: u16,
    pub skill_id: String,
    pub skill_type: String,
    pub demand_lv: u16,
    pub cooldown: f32,
    pub mp_cost: f32,
    pub mp_rate: f32,
    pub hp_cost: f32,
    pub atk_rate: f32,
    pub atk_add: f32,
    pub atk_rate_per_hit: f32,
}

#[derive(Debug, Clone, Default)]
pub struct SkillAssets {
    pub skills: HashMap<(u16, u16), SkillCost>,
    pub formulas: HashMap<(u16, u16), SkillFormula>,
}

impl SkillAssets {
    pub fn load(dir: &Path) -> io::Result<Self> {
        let mut out = Self::default();

        for row in crate::tables::SKILLS.read(dir)? {
            if row.len() >= 4 {
                let idx = parse_i32(&row[0]) as u16;
                let lv = parse_i32(&row[1]) as u16;
                out.skills.insert(
                    (idx, lv),
                    SkillCost {
                        demand_sp: parse_i32(&row[2]),
                        demand_ar: parse_i64(&row[3]),
                    },
                );
            }
        }

        for row in crate::tables::SKILL_FORMULAS.read(dir)? {
            if row.len() >= 12 {
                let idx = parse_i32(&row[0]) as u16;
                let lv = parse_i32(&row[1]) as u16;
                out.formulas.insert(
                    (idx, lv),
                    SkillFormula {
                        skill_index: idx,
                        level: lv,
                        skill_id: row[2].clone(),
                        skill_type: row[3].clone(),
                        demand_lv: parse_i32(&row[4]).max(0) as u16,
                        cooldown: parse_f32(&row[5]),
                        mp_cost: parse_f32(&row[6]),
                        mp_rate: parse_f32(&row[7]),
                        hp_cost: parse_f32(&row[8]),
                        atk_rate: parse_f32(&row[9]),
                        atk_add: parse_f32(&row[10]),
                        atk_rate_per_hit: parse_f32(&row[11]),
                    },
                );
            }
        }

        Ok(out)
    }

    /// `(SP, AR)` to raise skill `index` from level `current` to `target` (missing rows cost 0).
    pub fn learn_cost(&self, index: u16, current: u16, target: u16) -> (i32, i64) {
        let mut sp = 0;
        let mut ar = 0;
        for lv in current.saturating_add(1)..=target {
            if let Some(c) = self.skills.get(&(index, lv)) {
                sp += c.demand_sp;
                ar += c.demand_ar;
            }
        }
        (sp, ar)
    }
}
