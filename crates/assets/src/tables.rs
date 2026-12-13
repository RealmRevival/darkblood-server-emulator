// SPDX-License-Identifier: AGPL-3.0-only

//! Gameplay table contracts. Key width zero denotes an ordered list with repeated owners.
use std::{collections::HashSet, fs, io, path::Path};

pub(crate) struct Table {
    file: &'static str,
    header: &'static str,
    key: usize,
    types: &'static str,
}

macro_rules! tables {
    ($($id:ident, $file:literal, $header:literal, $key:literal, $types:literal;)*) => {
        $(pub(crate) const $id: Table = Table {
            file: $file, header: $header, key: $key, types: $types,
        };)*
        #[cfg(test)]
        const ALL: &[Table] = &[$($id),*];
    };
}

tables! {
    ACHIEVEMENTS, "character/achievements.tsv", "achieve_id type division goal accumulate group_condition title", 1, "text i32 i32 i64 text text text";
    CHAR_STATS, "character/char_stats.tsv", "class_id level hp mp upexp", 2, "u8 u16 i32 i32 i64";
    GUILD_SKILLS, "character/guild_skills.tsv", "name_index lv demand_lv demand_ar demand_point demand_skill skill_effect", 2, "text text text text text text text";
    LEVELUP_AP, "character/levelup_ap.tsv", "level gain_ap", 1, "u16 i32";
    STARTER_EQUIPMENT, "character/starter_equipment.tsv", "class_id item_code", 0, "u8 text";
    TUTORIAL_REWARDS, "character/tutorial_rewards.tsv", "mode item_code count", 0, "text text i32";
    CASH_ITEMS, "economy/cash_items.tsv", "item_id type adj", 1, "text i32 text";
    CASH_PACKAGES, "economy/cash_packages.tsv", "group_id item_code count", 0, "text text i32";
    CASH_SHOP, "economy/cash_shop.tsv", "product_id item_code quantity", 1, "i32 text i32";
    LIFE_WATER, "economy/life_water.tsv", "level step0 step1 step2 step3 step4", 1, "u16 i32 i32 i32 i32 i32";
    NPCS, "economy/npcs.tsv", "npc_id stores", 1, "text text";
    STORES, "economy/stores.tsv", "store_id item_code count", 0, "text text i16";
    AVATAR_ZAM_SLOTS, "items/avatar_zam_slots.tsv", "item_id zam_slots", 1, "text i32";
    DYE_ITEMS, "items/dye_items.tsv", "item_code kind pattern", 1, "text text i32";
    EQUIP_INDEX, "items/equip_index.tsv", "item_id grade demand_lv demand_class demand_bclass", 1, "text i32 i32 text text";
    ITEM_DURABILITIES, "items/item_durabilities.tsv", "item_code max_durability", 1, "text f32";
    ITEM_FIELDS, "items/item_fields.tsv", "item_id buy_price sell_price bag_size repair_price", 1, "text i64 i64 i32 i64";
    ITEM_OVERLAP, "items/item_overlap.tsv", "code_prefix max_stack", 1, "text i32";
    MAGIC_STONES, "items/magic_stones.tsv", "item_id enchant_id value_min value_max success_prob insert_price remove_price parts", 1, "text text f32 f32 f32 i64 i64 text";
    MARK_ITEMS, "items/mark_items.tsv", "item_id type adj_value", 1, "text i32 text";
    MARK_PENALTIES, "items/mark_penalties.tsv", "penalty_id", 1, "text";
    MOUNT_ITEMS, "items/mount_items.tsv", "item_code ride_code valid_hours", 1, "text text i32";
    RANDOM_ATTRIBUTE_GROUPS, "items/random_attribute_groups.tsv", "group_id slot effects", 2, "text text text";
    RANDOM_ATTRIBUTE_ITEMS, "items/random_attribute_items.tsv", "item_id group_id", 1, "text text";
    RANDOM_BOX_CRITERIA, "items/random_box_criteria.tsv", "random_id base_class item_type lv_min lv_max grades", 1, "text i32 i32 i32 i32 text";
    RANDOM_BOX_GROUPS, "items/random_box_groups.tsv", "group_id item_code count", 0, "text text i32";
    RANDOM_BOX_STATES, "items/random_box_states.tsv", "random_id prob groups", 0, "text f64 text";
    UNTRADEABLE_ITEMS, "items/untradeable_items.tsv", "item_code", 1, "text";
    ZAM_GEMS, "items/zam_gems.tsv", "item_id activate_lv parts", 1, "text i32 text";
    FISH_GROUPS, "life_skills/fish_groups.tsv", "group_id item_code count prob", 0, "text text i32 f64";
    FISHING, "life_skills/fishing.tsv", "id target proficiency_type max_time groups add_groups", 1, "text text i32 i32 text text";
    FISHING_BOOST_GROUPS, "life_skills/fishing_boost_groups.tsv", "group_id items", 1, "text text";
    FISHING_ITEMS, "life_skills/fishing_items.tsv", "kind item_code value", 2, "text text text";
    GATHERING, "life_skills/gathering.tsv", "id target proficiency_type proficiency_up jackpot_prob req_items items jackpot_items", 1, "text text i32 f32 f64 text text text";
    GTARGETS, "life_skills/gtargets.tsv", "square uid resource_num resource_idx layer x y", 2, "text i32 i32 i32 i32 f32 f32";
    LIFE_RECIPES, "life_skills/life_recipes.tsv", "skill level id demand_lv demand_skill", 2, "i32 i32 text i32 text";
    LIFE_SKILLS, "life_skills/life_skills.tsv", "skill level max_proficiency proficiency_type id demand_lv demand_proficiency", 2, "i32 i32 f32 i32 text i32 f32";
    MAKING, "life_skills/making.tsv", "id target proficiency_type req_skill req_skill_lv req_proficiency buy_price success_rate success_up fail_up req_items items fail_items", 1, "text text i32 i32 i32 f32 i64 f64 f32 f32 text text text";
    TARGETS, "life_skills/targets.tsv", "kind id resource_num resource_idx always_show demand_lv req_skill req_skill_lv req_proficiency req_item enable_rate regen_second regen_prob", 2, "text text i32 i32 text i32 i32 i32 f32 text f64 f64 f64";
    PET_FEEDS, "pets/pet_feeds.tsv", "item_code energy kind", 1, "text i32 text";
    PET_FORMS, "pets/pet_forms.tsv", "pet_id demand_pet demand_lv demand_ar type skills", 1, "text text i32 i64 i32 text";
    PET_LEVEL_EXP, "pets/pet_level_exp.tsv", "level upexp", 1, "u16 f64";
    PET_SATIETY, "pets/pet_satiety.tsv", "key value", 1, "text text";
    QUEST_CHAINS, "quests/quest_chains.tsv", "quest_id objective_index mission_id", 2, "text i32 text";
    QUEST_ITEM_GROUPS, "quests/quest_item_groups.tsv", "group_id item_code field2 count", 0, "text text i32 i32";
    QUEST_MISSIONS, "quests/quest_missions.tsv", "mission_id mission_type target_id target_value", 1, "text i32 text u32";
    QUEST_PROMOTIONS, "quests/quest_promotions.tsv", "quest_id target_class", 1, "text text";
    QUEST_TEMP_SKILLS, "quests/quest_temp_skills.tsv", "skill_id skill_hash skill_index", 1, "text text u16";
    QUESTS, "quests/quests.tsv", "quest_id exp gold gp offer_group reward_group select_group", 1, "text i64 i64 i32 text text text";
    SKILL_FORMULAS, "skills/skill_formulas.tsv", "skill_index level skill_id skill_type demand_lv cooldown mp_cost mp_rate hp_cost atk_rate atk_add atk_rate_per_hit", 2, "u16 u16 text text i32 f32 f32 f32 f32 f32 f32 f32";
    SKILLS, "skills/skills.tsv", "skill_index level demand_sp demand_ar", 2, "u16 u16 i32 i64";
    CASTLES, "world/castles.tsv", "id type tax_rate", 1, "text text text";
    CITADEL_PRIZES, "world/citadel_prizes.tsv", "dungeon_id level box_type prize weight", 0, "text text text text text";
    CITADEL_RANK_REWARDS, "world/citadel_rank_rewards.tsv", "rank item_code count", 0, "i32 text i32";
    CITADEL_ROUNDS, "world/citadel_rounds.tsv", "FinalRound RoundBoxCount FinishBoxCount", 0, "text text text";
    CRONOS_CHOICES, "world/cronos_choices.tsv", "period min_level max_level choices", 0, "text text text text";
    CRONOS_PERIODS, "world/cronos_periods.tsv", "Period1 Period2 Period3 Period4", 0, "text text text text";
    DUNGEON_ENTRY_RULES, "world/dungeon_entry_rules.tsv", "map_id dungeon_id enter_item_id enter_item_amount enter_limit clear_limit is_citadel", 1, "text text text i32 i32 i32 text";
    DUNGEON_MAPS, "world/dungeon_maps.tsv", "map_id dungeon_id difficult quest_link same_as", 1, "text text i32 text text";
    DUNGEON_REWARD_DUNGEONS, "world/dungeon_reward_dungeons.tsv", "dungeon_id prize_code n_prob s_prob r_prob u_prob", 0, "text text f64 f64 f64 f64";
    DUNGEON_REWARD_PRIZES, "world/dungeon_reward_prizes.tsv", "prize_code kind level grade items", 1, "text text i32 i32 text";
    EXPLORE_DURATIONS, "world/explore_durations.tsv", "Time DemandItemID DemandItemNum UseStress RewardBoxNum", 0, "text text text text text";
    EXPLORE_PRIZES, "world/explore_prizes.tsv", "weight kind level grade items", 0, "text text text text text";
    LOOTING_GROUPS, "world/looting_groups.tsv", "group_id items", 1, "text text";
    LOOTING_ITEMS, "world/looting_items.tsv", "looting_id one_item groups", 1, "text text text";
    LOOTING_MONSTERS, "world/looting_monsters.tsv", "dungeon_id mon_id looting_id prob ave_hp adjust_hp rotate", 0, "text text text f64 f64 text i32";
    MAP_GATES, "world/map_gates.tsv", "gate_id dungeon_ids", 1, "text text";
    MONEY_DROPS, "world/money_drops.tsv", "item_code gold_min gold_max", 1, "text f64 f64";
    MONSTER_AI, "world/monster_ai.tsv", "ID TargetingRange InitAtkDelayRate AtkTotalTimeMin AtkTotalTimeMax", 1, "text text text text text";
    MONSTERS, "world/monsters.tsv", "monster_id hp lv exp drop_cnt AI AggroMax AggroValue Attack Defence MagicAtk MagicDef CriticalProb CriticalPowUPRate", 1, "text f32 u16 f32 u8 text text text text text text text text text";
    WAYPOINT_COSTS, "world/waypoint_costs.tsv", "from_id to_id cost", 2, "text text i32";
    WAYPOINT_LEVEL_RATIOS, "world/waypoint_level_ratios.tsv", "level ratio", 1, "u16 f64";
    WAYPOINTS, "world/waypoints.tsv", "square layer id name x y", 0, "text i32 text text f32 f32";

}

impl Table {
    pub fn read(&self, dir: &Path) -> io::Result<Vec<Vec<String>>> {
        let (_, file) = self.file.split_once('/').unwrap();
        let path = dir.join(file);
        let text = fs::read_to_string(&path)
            .map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", path.display())))?;
        self.parse(&text)
    }

    fn parse(&self, text: &str) -> io::Result<Vec<Vec<String>>> {
        let mut lines = text
            .trim_start_matches('\u{feff}')
            .lines()
            .enumerate()
            .filter(|(_, l)| !l.trim().is_empty() && !l.starts_with('#'));
        let columns: Vec<_> = self.header.split_whitespace().collect();
        let types: Vec<_> = self.types.split_whitespace().collect();
        let invalid = |line: usize, field: &str, reason: &str| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("{}:{}:{field}: {reason}", self.file, line + 1),
            )
        };
        let (index, header) = lines
            .next()
            .ok_or_else(|| invalid(0, "header", "missing header"))?;
        if header.split('\t').ne(columns.iter().copied()) {
            return Err(invalid(
                index,
                "header",
                &format!("expected {}", self.header),
            ));
        }
        let mut keys = HashSet::new();
        let mut rows = Vec::new();
        for (index, line) in lines {
            let row: Vec<_> = line.split('\t').map(|s| s.trim().to_owned()).collect();
            if row.len() != columns.len() {
                return Err(invalid(
                    index,
                    columns.get(row.len()).unwrap_or(&"row"),
                    &format!("expected {} columns, got {}", columns.len(), row.len()),
                ));
            }
            let mut key = Vec::with_capacity(self.key);
            for (i, (cell, kind)) in row.iter().zip(&types).enumerate() {
                let valid = match *kind {
                    "text" => true,
                    "u8" => cell.parse::<u8>().is_ok(),
                    "u16" => cell.parse::<u16>().is_ok(),
                    "u32" => cell.parse::<u32>().is_ok(),
                    "i16" => cell.parse::<i16>().is_ok(),
                    "i32" => cell.parse::<i32>().is_ok(),
                    "i64" => cell.parse::<i64>().is_ok(),
                    "f32" => cell.parse::<f32>().is_ok_and(f32::is_finite),
                    "f64" => cell.parse::<f64>().is_ok_and(f64::is_finite),
                    _ => unreachable!("unknown field type"),
                };
                if !valid {
                    return Err(invalid(index, columns[i], &format!("expected {kind}")));
                }
                if i < self.key {
                    if cell.is_empty() {
                        return Err(invalid(index, columns[i], "empty key"));
                    }
                    key.push(if *kind == "text" {
                        cell.clone()
                    } else {
                        cell.parse::<i64>()
                            .map_or_else(|_| cell.clone(), |v| v.to_string())
                    });
                }
            }
            if self.key != 0 && !keys.insert(key) {
                return Err(invalid(
                    index,
                    &columns[..self.key].join(","),
                    "duplicate key",
                ));
            }
            rows.push(row);
        }
        Ok(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_invalid_ap_and_preserves_line_numbers() {
        for (data, field) in [
            ("1\tbad", "gain_ap"),
            ("1", "gain_ap"),
            ("65536\t3", "level"),
            ("01\t4\n1\t3", "duplicate key"),
        ] {
            let error = LEVELUP_AP
                .parse(&format!("# AP\nlevel\tgain_ap\n{data}"))
                .unwrap_err();
            assert!(error.to_string().contains(field), "{error}");
            assert!(error.to_string().contains("levelup_ap.tsv:"));
        }
        assert!(LEVELUP_AP.parse("gain_ap\tlevel\n3\t1").is_err());
        assert_eq!(
            STARTER_EQUIPMENT
                .parse("class_id\titem_code\n1\ta\n1\tb")
                .unwrap()
                .len(),
            2
        );
    }

    #[test]
    fn registry_matches_bundled_tables() {
        let mut files = HashSet::new();
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/game");
        for dir in fs::read_dir(root).unwrap() {
            let dir = dir.unwrap().path();
            if !dir.is_dir() {
                continue;
            }
            for file in fs::read_dir(&dir).unwrap() {
                let path = file.unwrap().path();
                if path.extension().is_some_and(|e| e == "tsv") {
                    files.insert(path);
                }
            }
        }
        for table in ALL {
            assert!(
                files.remove(
                    &Path::new(env!("CARGO_MANIFEST_DIR"))
                        .join("../../assets/game")
                        .join(table.file)
                ),
                "{}",
                table.file
            );
            let width = table.header.split_whitespace().count();
            assert_eq!(width, table.types.split_whitespace().count());
            assert!(table.key <= width);
        }
        assert!(files.is_empty(), "{files:?}");
    }
}
