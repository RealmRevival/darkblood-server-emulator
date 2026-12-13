// SPDX-License-Identifier: AGPL-3.0-only
//! Pet forms, feed energy, level EXP curves, and satiety thresholds.

use crate::tables::ReadTable;
use std::collections::HashMap;
use std::io;
use std::path::Path;

use crate::{parse_i32, parse_i64};

#[derive(Debug, Clone)]
pub struct PetFeedDef {
    pub energy: i32,
    pub kind: String,
}

#[derive(Debug, Clone)]
pub struct PetFormDef {
    pub pet_id: String,
    pub demand_pet: String,
    pub demand_lv: u16,
    pub demand_ar: i64,
    pub kind: i32,
    pub skills: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct PetAssets {
    pub feeds: HashMap<String, PetFeedDef>,
    pub forms: HashMap<String, PetFormDef>,
    pub level_exp: HashMap<u16, i64>,
    pub satiety: HashMap<String, i32>,
}

impl PetAssets {
    pub fn load(dir: &Path) -> io::Result<Self> {
        let mut out = Self::default();

        for row in crate::tables::PET_FEEDS.read(dir)? {
            if row.len() >= 3 {
                out.feeds.insert(
                    row[0].clone(),
                    PetFeedDef {
                        energy: parse_i32(&row[1]),
                        kind: row[2].clone(),
                    },
                );
            }
        }

        for row in crate::tables::PET_FORMS.read(dir)? {
            if row.len() >= 5 {
                let id = row[0].clone();
                let skills = row
                    .get(5)
                    .map(|s| {
                        s.split(',')
                            .filter(|v| !v.is_empty())
                            .map(str::to_owned)
                            .collect()
                    })
                    .unwrap_or_default();
                out.forms.insert(
                    id.clone(),
                    PetFormDef {
                        pet_id: id,
                        demand_pet: row[1].clone(),
                        demand_lv: parse_i32(&row[2]).max(0) as u16,
                        demand_ar: parse_i64(&row[3]),
                        kind: parse_i32(&row[4]),
                        skills,
                    },
                );
            }
        }

        for row in crate::tables::PET_LEVEL_EXP.read(dir)? {
            if row.len() >= 2 {
                // UPExp is fractional in pet.lua; the server compares integer EXP (`int()`).
                out.level_exp.insert(
                    parse_i32(&row[0]) as u16,
                    row[1].trim().parse::<f64>().unwrap_or(0.0) as i64,
                );
            }
        }

        for row in crate::tables::PET_SATIETY.read(dir)? {
            if row.len() >= 2 {
                out.satiety.insert(row[0].clone(), parse_i32(&row[1]));
            }
        }

        Ok(out)
    }

    /// `DictPet:LoadPetSatiety` value (`Max`, `Burst`, `BurstCash`).
    pub fn satiety_value(&self, key: &str, default: i32) -> i32 {
        self.satiety.get(key).copied().unwrap_or(default)
    }

    /// Highest pet level (`80` without the table).
    pub fn max_level(&self) -> u16 {
        self.level_exp.keys().copied().max().unwrap_or(80)
    }
}
