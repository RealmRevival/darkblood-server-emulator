// SPDX-License-Identifier: AGPL-3.0-only
//! Dark Blood Online normalized TSV asset loaders and server options.

pub mod character;
pub mod economy;
pub mod items;
pub mod life_skills;
pub mod options;
pub mod pets;
pub mod quests;
pub mod skills;
pub mod world;

mod tables;
use std::io;
use std::path::Path;

use darkblood_protocol::{OpcodeTable, ResultCodeTable};

pub use character::CharacterAssets;
pub use economy::EconomyAssets;
pub use items::ItemAssets;
pub use life_skills::LifeSkillAssets;
pub use options::ServerOptions;
pub use pets::PetAssets;
pub use quests::QuestAssets;
pub use skills::SkillAssets;
pub use world::WorldAssets;

/// Complete read-only game data catalog loaded from `assets/`.
#[derive(Debug, Clone)]
pub struct GameData {
    pub opcodes: OpcodeTable,
    pub result_codes: ResultCodeTable,
    pub character: CharacterAssets,
    pub economy: EconomyAssets,
    pub items: ItemAssets,
    pub life_skills: LifeSkillAssets,
    pub pets: PetAssets,
    pub quests: QuestAssets,
    pub skills: SkillAssets,
    pub world: WorldAssets,
}

impl GameData {
    /// Load every protocol and game data table from `assets_dir` (usually `<repo>/assets`).
    pub fn load(assets_dir: impl AsRef<Path>) -> io::Result<Self> {
        let root = assets_dir.as_ref();
        let proto = root.join("protocol");
        let game = root.join("game");

        Ok(Self {
            opcodes: OpcodeTable::load(proto.join("opcodes.tsv"))?,
            result_codes: ResultCodeTable::load(proto.join("result_codes.tsv"))?,
            character: CharacterAssets::load(&game.join("character"))?,
            economy: EconomyAssets::load(&game.join("economy"))?,
            items: ItemAssets::load(&game.join("items"))?,
            life_skills: LifeSkillAssets::load(&game.join("life_skills"))?,
            pets: PetAssets::load(&game.join("pets"))?,
            quests: QuestAssets::load(&game.join("quests"))?,
            skills: SkillAssets::load(&game.join("skills"))?,
            world: WorldAssets::load(&game.join("world"))?,
        })
    }
}

pub(crate) fn parse_i32(s: &str) -> i32 {
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        i32::from_str_radix(hex, 16).unwrap_or(0)
    } else {
        s.parse::<i32>().unwrap_or(0)
    }
}

pub(crate) fn parse_u32(s: &str) -> u32 {
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u32::from_str_radix(hex, 16).unwrap_or(0)
    } else {
        s.parse::<u32>().unwrap_or(0)
    }
}

pub(crate) fn jhash_str(s: &str) -> u32 {
    darkblood_protocol::jhash(s)
}

pub(crate) fn parse_i64(s: &str) -> i64 {
    s.parse::<i64>().unwrap_or(0)
}

pub(crate) fn parse_f32(s: &str) -> f32 {
    s.parse::<f32>().unwrap_or(0.0)
}

pub(crate) fn parse_f64(s: &str) -> f64 {
    s.parse::<f64>().unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_entire_bundled_assets_directory() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let data = GameData::load(&dir).unwrap();
        assert!(data.opcodes.len() > 1400);
        assert!(data.result_codes.len() > 450);
        assert!(!data.character.char_stats.is_empty());
        assert!(!data.character.starter_equipment.is_empty());
        assert!(!data.items.fields.is_empty());
        assert!(!data.items.durabilities.is_empty());
        assert!(!data.economy.stores.is_empty());
        assert!(!data.economy.cash_shop.is_empty());
        assert!(!data.quests.quests.is_empty());
        assert!(!data.skills.skills.is_empty());
        assert!(!data.skills.formulas.is_empty());
        assert_eq!(data.world.citadel_rounds.len(), 10);
        assert_eq!(data.world.citadel_rounds.last(), Some(&(7, 1)));
        assert_eq!(data.world.monster_ai.len(), 923);
        assert_eq!(data.world.monsters.len(), 3749);
        let profile = &data.world.monsters[&darkblood_protocol::jhash("1npi01n0")];
        assert_eq!(profile.aggro_max, Some(10.0));
        assert_eq!(profile.aggro_value, Some(1.5));
        assert!(profile.attack > 20.0);
        assert!(
            data.world
                .monster_ai
                .contains_key(profile.ai.as_ref().unwrap())
        );
        assert_eq!(data.world.cronos_periods, [1, 10, 30, 100]);
        assert_eq!(data.world.explore_durations[&20].boxes, 10);
        assert_eq!(data.world.explore_durations[&2].tickets, 1);
        assert!(!data.world.monsters.is_empty());
        assert!(!data.world.dungeon_maps.is_empty());
        assert!(!data.world.waypoints.is_empty());
        assert!(!data.pets.forms.is_empty());
        assert!(!data.life_skills.fishing.is_empty());
        assert!(!data.life_skills.making.is_empty());
    }
}
