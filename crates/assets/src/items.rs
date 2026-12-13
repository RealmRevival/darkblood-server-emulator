// SPDX-License-Identifier: AGPL-3.0-only
//! Item fields, durabilities, stack limits, equipment index, dyes, mounts, runes, and random boxes.

use crate::tables::ReadTable;
use std::collections::{HashMap, HashSet};
use std::io;
use std::path::Path;

use darkblood_protocol::jhash;

use crate::{parse_f32, parse_f64, parse_i32, parse_i64};

#[derive(Debug, Clone, Copy, Default)]
pub struct ItemFields {
    pub buy_price: i64,
    pub sell_price: i64,
    pub bag_size: u16,
    pub repair_price: i64,
}

#[derive(Debug, Clone)]
pub struct EquipIndexRow {
    pub item_id: String,
    pub grade: i32,
    pub demand_lv: u16,
    pub demand_class: String,
    pub demand_bclass: String,
}

#[derive(Debug, Clone)]
pub struct DyeItemDef {
    pub kind: String,
    pub pattern: i32,
}

#[derive(Debug, Clone)]
pub struct MountItemDef {
    pub ride_code: String,
    pub valid_hours: i32,
}

#[derive(Debug, Clone)]
pub struct MarkItemDef {
    pub kind: i32,
    pub adj_value: String,
}

/// A costume gem (`Cmag*`, item type 26): minimum costume level and accepted costume parts
/// (`bod`, `hel`, `glo`, `sho`, `bel`, `der`, `clo`).
#[derive(Debug, Clone)]
pub struct ZamGemDef {
    pub activate_lv: u16,
    pub parts: Vec<String>,
}

/// A magic stone: the enchant option it inserts, its value range and accepted equipment parts.
#[derive(Debug, Clone)]
pub struct MagicStoneDef {
    pub enchant_id: String,
    pub value_min: f32,
    pub value_max: f32,
    pub success_prob: f32,
    pub insert_price: i64,
    pub remove_price: i64,
    pub parts: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct RandomBoxState {
    pub prob: f64,
    pub groups: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct RandomBoxGroupEntry {
    pub item_code: String,
    pub count: u16,
}

#[derive(Debug, Clone)]
pub struct RandomBoxCriteria {
    pub base_class: i32,
    pub item_type: u8,
    pub lv_min: u16,
    pub lv_max: u16,
    pub grades: Vec<(f64, i32)>,
}

#[derive(Debug, Clone, Default)]
pub struct ItemAssets {
    pub fields: HashMap<String, ItemFields>,
    pub durabilities: HashMap<String, f32>,
    pub overlap_by_prefix: HashMap<String, u16>,
    pub equip_index: HashMap<String, EquipIndexRow>,
    pub dye_items: HashMap<String, DyeItemDef>,
    pub mount_items: HashMap<String, MountItemDef>,
    pub mark_items: HashMap<String, MarkItemDef>,
    pub mark_penalties: Vec<String>,
    /// Costume gem sockets (`ZamSlotNum`) by costume item.
    pub zam_slots: HashMap<String, u16>,
    pub zam_gems: HashMap<String, ZamGemDef>,
    pub magic_stones: HashMap<String, MagicStoneDef>,
    /// Enchant option hash -> `(MagicEnchantID, removal price)`.
    pub magic_enchants: HashMap<u32, (String, i64)>,
    pub untradeable: HashSet<String>,
    pub random_attr_items: HashMap<String, String>,
    pub random_attr_groups: HashMap<String, Vec<Vec<String>>>,
    pub random_box_states: HashMap<String, Vec<RandomBoxState>>,
    pub random_box_groups: HashMap<String, Vec<RandomBoxGroupEntry>>,
    pub random_box_criteria: HashMap<String, RandomBoxCriteria>,
    pub code_by_hash: HashMap<u32, String>,
}

impl ItemAssets {
    pub fn load(dir: &Path) -> io::Result<Self> {
        let mut out = Self::default();

        for row in crate::tables::ITEM_FIELDS.read(dir)? {
            if row.len() >= 5 {
                let id = row[0].clone();
                out.code_by_hash.insert(jhash(&id), id.clone());
                out.fields.insert(
                    id,
                    ItemFields {
                        buy_price: parse_i64(&row[1]),
                        sell_price: parse_i64(&row[2]),
                        bag_size: parse_i32(&row[3]).max(0) as u16,
                        repair_price: parse_i64(&row[4]),
                    },
                );
            }
        }

        for row in crate::tables::ITEM_DURABILITIES.read(dir)? {
            if row.len() >= 2 {
                out.durabilities.insert(row[0].clone(), parse_f32(&row[1]));
            }
        }

        for row in crate::tables::ITEM_OVERLAP.read(dir)? {
            if row.len() >= 2 {
                out.overlap_by_prefix
                    .insert(row[0].clone(), parse_i32(&row[1]).max(1) as u16);
            }
        }

        for row in crate::tables::EQUIP_INDEX.read(dir)? {
            if row.len() >= 5 {
                let id = row[0].clone();
                out.code_by_hash.insert(jhash(&id), id.clone());
                out.equip_index.insert(
                    id.clone(),
                    EquipIndexRow {
                        item_id: id,
                        grade: parse_i32(&row[1]),
                        demand_lv: parse_i32(&row[2]).max(0) as u16,
                        demand_class: row[3].clone(),
                        demand_bclass: row[4].clone(),
                    },
                );
            }
        }

        for row in crate::tables::DYE_ITEMS.read(dir)? {
            if row.len() >= 3 {
                out.dye_items.insert(
                    row[0].clone(),
                    DyeItemDef {
                        kind: row[1].clone(),
                        pattern: parse_i32(&row[2]),
                    },
                );
            }
        }

        for row in crate::tables::MOUNT_ITEMS.read(dir)? {
            if row.len() >= 3 {
                out.mount_items.insert(
                    row[0].clone(),
                    MountItemDef {
                        ride_code: row[1].clone(),
                        valid_hours: parse_i32(&row[2]),
                    },
                );
            }
        }

        for row in crate::tables::MARK_ITEMS.read(dir)? {
            if row.len() >= 3 {
                out.mark_items.insert(
                    row[0].clone(),
                    MarkItemDef {
                        kind: parse_i32(&row[1]),
                        adj_value: row[2].clone(),
                    },
                );
            }
        }

        for row in crate::tables::MARK_PENALTIES.read(dir)? {
            if !row.is_empty() {
                out.mark_penalties.push(row[0].clone());
            }
        }

        for row in crate::tables::AVATAR_ZAM_SLOTS.read(dir)? {
            if row.len() >= 2 {
                out.zam_slots
                    .insert(row[0].clone(), parse_i32(&row[1]).max(0) as u16);
            }
        }

        let list = |cell: &str| -> Vec<String> {
            cell.split(',')
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect()
        };
        for row in crate::tables::ZAM_GEMS.read(dir)? {
            if row.len() >= 3 {
                out.zam_gems.insert(
                    row[0].clone(),
                    ZamGemDef {
                        activate_lv: parse_i32(&row[1]).max(0) as u16,
                        parts: list(&row[2]),
                    },
                );
            }
        }

        for row in crate::tables::MAGIC_STONES.read(dir)? {
            if row.len() >= 8 {
                let def = MagicStoneDef {
                    enchant_id: row[1].clone(),
                    value_min: parse_f32(&row[2]),
                    value_max: parse_f32(&row[3]),
                    success_prob: parse_f32(&row[4]),
                    insert_price: parse_i64(&row[5]),
                    remove_price: parse_i64(&row[6]),
                    parts: list(&row[7]),
                };
                out.magic_enchants.insert(
                    jhash(&def.enchant_id),
                    (def.enchant_id.clone(), def.remove_price),
                );
                out.magic_stones.insert(row[0].clone(), def);
            }
        }

        for row in crate::tables::UNTRADEABLE_ITEMS.read(dir)? {
            if !row.is_empty() {
                out.untradeable.insert(row[0].clone());
            }
        }

        for row in crate::tables::RANDOM_ATTRIBUTE_ITEMS.read(dir)? {
            if row.len() >= 2 {
                out.random_attr_items.insert(row[0].clone(), row[1].clone());
            }
        }

        for row in crate::tables::RANDOM_ATTRIBUTE_GROUPS.read(dir)? {
            if row.len() >= 3 {
                let effects: Vec<String> = row[2]
                    .split(',')
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .collect();
                out.random_attr_groups
                    .entry(row[0].clone())
                    .or_default()
                    .push(effects);
            }
        }

        for row in crate::tables::RANDOM_BOX_STATES.read(dir)? {
            if row.len() >= 3 {
                let groups: Vec<String> = row[2]
                    .split(',')
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .collect();
                out.random_box_states
                    .entry(row[0].clone())
                    .or_default()
                    .push(RandomBoxState {
                        prob: parse_f64(&row[1]),
                        groups,
                    });
            }
        }

        for row in crate::tables::RANDOM_BOX_GROUPS.read(dir)? {
            if row.len() >= 3 {
                out.random_box_groups
                    .entry(row[0].clone())
                    .or_default()
                    .push(RandomBoxGroupEntry {
                        item_code: row[1].clone(),
                        count: parse_i32(&row[2]).max(1) as u16,
                    });
            }
        }

        if let Ok(rows) = crate::tables::RANDOM_BOX_CRITERIA.read(dir) {
            for row in rows {
                if row.len() >= 6 {
                    let mut grades = Vec::new();
                    for pair in row[5].split(',') {
                        if let Some((p, g)) = pair.split_once(':') {
                            let prob = parse_f64(p);
                            let grade = parse_i32(g);
                            if prob > 0.0 {
                                grades.push((prob, grade));
                            }
                        }
                    }
                    out.random_box_criteria.insert(
                        row[0].clone(),
                        RandomBoxCriteria {
                            base_class: parse_i32(&row[1]),
                            item_type: parse_i32(&row[2]).max(0) as u8,
                            lv_min: parse_i32(&row[3]).max(0) as u16,
                            lv_max: parse_i32(&row[4]).max(0) as u16,
                            grades,
                        },
                    );
                }
            }
        }

        Ok(out)
    }

    pub fn max_durability(&self, code: &str) -> f32 {
        self.durabilities.get(code).copied().unwrap_or(100.0)
    }

    /// Max durability from the equipment tables, or `None` when the item has none.
    pub fn durability(&self, code: &str) -> Option<f32> {
        self.durabilities.get(code).copied()
    }

    /// Stack size from `item_overlap` (longest matching prefix), or `None` without a rule.
    pub fn stack_limit(&self, code: &str) -> Option<u16> {
        self.overlap_by_prefix
            .iter()
            .filter(|(prefix, _)| code.starts_with(prefix.as_str()))
            .max_by(|a, b| a.0.len().cmp(&b.0.len()).then_with(|| b.0.cmp(a.0)))
            .map(|(_, &n)| n.max(1))
    }

    pub fn max_stack(&self, code: &str) -> u16 {
        self.stack_limit(code).unwrap_or(1)
    }

    /// Rune (`MMrk*`) slot type from `mark.lua` (`1` base slots, `0` bonus slots).
    pub fn mark_type(&self, code: &str) -> Option<i32> {
        self.mark_items.get(code).map(|m| m.kind)
    }

    pub fn bag_capacity(&self, code: &str) -> u16 {
        self.fields
            .get(code)
            .map(|f| f.bag_size)
            .filter(|&n| n > 0)
            .unwrap_or(24)
    }

    pub fn resolve_hash(&self, hash: u32) -> Option<&str> {
        self.code_by_hash.get(&hash).map(String::as_str)
    }

    /// Equipment of `kind` (`Weapon`/`Armor`/`Accessory`), grade and `DemandLv` `lo..=hi`
    /// usable by `base_class` (`DemandBClass`: one char per base class 0..6).
    pub fn equip_pool(
        &self,
        kind: &str,
        lo: u16,
        hi: u16,
        grade: i32,
        base_class: u8,
    ) -> Vec<&str> {
        const ARMOR: [&str; 6] = ["Abod", "Aglo", "Asho", "Abel", "Ader", "Ahel"];
        const ACCESSORY: [&str; 4] = ["Aclo", "Anec", "Aear", "Arin"];
        let mut out: Vec<&str> = self
            .equip_index
            .values()
            .filter(|r| r.grade == grade && (lo..=hi).contains(&r.demand_lv))
            .filter(|r| {
                let code = r.item_id.as_str();
                let prefix = code.get(..4).unwrap_or("");
                match kind {
                    "Weapon" => code.starts_with('W'),
                    "Armor" => ARMOR.contains(&prefix),
                    _ => ACCESSORY.contains(&prefix),
                }
            })
            .filter(|r| {
                let mask = r.demand_bclass.as_bytes();
                mask.is_empty() || mask.get(usize::from(base_class)) == Some(&b'1')
            })
            .map(|r| r.item_id.as_str())
            .collect();
        out.sort_unstable();
        out
    }
}
