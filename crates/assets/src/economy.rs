// SPDX-License-Identifier: AGPL-3.0-only
//! NPC stores, Cash Shop catalog, cash items/packages, and life water costs.

use crate::tables::ReadTable;
use std::collections::HashMap;
use std::io;
use std::path::Path;

use darkblood_protocol::jhash;

use crate::parse_i32;

#[derive(Debug, Clone)]
pub struct StoreEntry {
    pub item_code: String,
    pub count: i16,
}

#[derive(Debug, Clone)]
pub struct CashShopProduct {
    pub product_id: i32,
    pub item_code: String,
    pub quantity: u16,
}

#[derive(Debug, Clone)]
pub struct CashItemDef {
    pub item_type: i32,
    pub adj: String,
}

#[derive(Debug, Clone)]
pub struct CashPackageItem {
    pub item_code: String,
    pub count: u16,
}

#[derive(Debug, Clone, Default)]
pub struct EconomyAssets {
    pub stores: HashMap<String, Vec<StoreEntry>>,
    pub stores_by_hash: HashMap<u32, String>,
    pub npc_stores: HashMap<String, Vec<String>>,
    pub cash_shop: HashMap<i32, CashShopProduct>,
    pub cash_items: HashMap<String, CashItemDef>,
    pub cash_packages: HashMap<String, Vec<CashPackageItem>>,
    pub life_water: HashMap<u16, [i32; 5]>,
}

impl EconomyAssets {
    pub fn load(dir: &Path) -> io::Result<Self> {
        let mut out = Self::default();

        for row in crate::tables::STORES.read(dir)? {
            if row.len() >= 3 {
                let store_id = row[0].clone();
                out.stores_by_hash
                    .entry(jhash(&store_id))
                    .or_insert_with(|| store_id.clone());
                out.stores.entry(store_id).or_default().push(StoreEntry {
                    item_code: row[1].clone(),
                    count: parse_i32(&row[2]) as i16,
                });
            }
        }

        for row in crate::tables::NPCS.read(dir)? {
            if !row.is_empty() {
                let list: Vec<String> = row
                    .get(1)
                    .map(|s| {
                        s.split(',')
                            .filter(|v| !v.is_empty())
                            .map(str::to_owned)
                            .collect()
                    })
                    .unwrap_or_default();
                out.npc_stores.insert(row[0].clone(), list);
            }
        }

        for row in crate::tables::CASH_SHOP.read(dir)? {
            if row.len() >= 3 {
                let product_id = parse_i32(&row[0]);
                out.cash_shop.insert(
                    product_id,
                    CashShopProduct {
                        product_id,
                        item_code: row[1].clone(),
                        quantity: parse_i32(&row[2]).max(1) as u16,
                    },
                );
            }
        }

        for row in crate::tables::CASH_ITEMS.read(dir)? {
            if row.len() >= 2 {
                out.cash_items.insert(
                    row[0].clone(),
                    CashItemDef {
                        item_type: parse_i32(&row[1]),
                        adj: row.get(2).cloned().unwrap_or_default(),
                    },
                );
            }
        }

        for row in crate::tables::CASH_PACKAGES.read(dir)? {
            if row.len() >= 3 {
                out.cash_packages
                    .entry(row[0].clone())
                    .or_default()
                    .push(CashPackageItem {
                        item_code: row[1].clone(),
                        count: parse_i32(&row[2]).max(1) as u16,
                    });
            }
        }

        for row in crate::tables::LIFE_WATER.read(dir)? {
            if row.len() >= 6 {
                let lv = parse_i32(&row[0]) as u16;
                out.life_water.insert(
                    lv,
                    [
                        parse_i32(&row[1]),
                        parse_i32(&row[2]),
                        parse_i32(&row[3]),
                        parse_i32(&row[4]),
                        parse_i32(&row[5]),
                    ],
                );
            }
        }

        Ok(out)
    }

    /// `(npc id, items)` of every store an NPC opens, in table order, without duplicates.
    pub fn items_for_npc(&self, npc_hash: u32) -> Option<(String, Vec<(String, i16)>)> {
        let (npc, stores) = self
            .npc_stores
            .iter()
            .find(|(n, _)| crate::jhash_str(n) == npc_hash)?;
        let mut seen = std::collections::HashSet::new();
        let mut items = Vec::new();
        for store in stores {
            for e in self.stores.get(store).into_iter().flatten() {
                if seen.insert(e.item_code.clone()) {
                    items.push((e.item_code.clone(), e.count));
                }
            }
        }
        Some((npc.clone(), items))
    }
}
