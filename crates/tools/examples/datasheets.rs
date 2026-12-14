// SPDX-License-Identifier: AGPL-3.0-only
use emu_reporting::coverage::{manual, save, scan_tests, tests};
use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    fmt::Write as _,
    fs, io,
    path::Path,
};

#[derive(Default)]
struct Section {
    rows: usize,
    fields: BTreeSet<String>,
}

// The dictionary export uses literal Load calls. Never execute the input.
fn sections(text: &str) -> io::Result<BTreeMap<String, Section>> {
    let mut result = BTreeMap::<String, Section>::new();
    let mut depth = 0;
    let mut current = String::new();
    for line in text.lines() {
        let mut line = line.trim();
        if depth == 0 {
            let Some((_, tail)) = line.split_once(":Load") else {
                continue;
            };
            let Some((name, body)) = tail.split_once("({") else {
                continue;
            };
            current = format!("Load{name}");
            result.entry(current.clone()).or_default();
            depth = 1;
            line = body;
        }
        let mut quote = None;
        let mut escape = false;
        let mut token = String::new();
        let mut chars = line.chars().peekable();
        while let Some(c) = chars.next() {
            if escape {
                escape = false;
                continue;
            }
            if let Some(q) = quote {
                if c == '\\' {
                    escape = true
                } else if c == q {
                    quote = None
                }
                continue;
            }
            match c {
                '"' | '\'' => quote = Some(c),
                '-' if chars.peek() == Some(&'-') => break,
                '{' => {
                    if depth == 1 {
                        result.get_mut(&current).unwrap().rows += 1;
                    }
                    depth += 1;
                    token.clear();
                }
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                    token.clear();
                }
                '=' if depth == 2 && !token.is_empty() => {
                    result
                        .get_mut(&current)
                        .unwrap()
                        .fields
                        .insert(std::mem::take(&mut token));
                }
                c if c.is_ascii_alphanumeric() || c == '_' => token.push(c),
                c if c.is_whitespace() => (),
                _ => token.clear(),
            }
        }
    }
    if depth != 0 {
        return Err(io::Error::other(format!("Unclosed {current}")));
    }
    Ok(result)
}

fn normalized(s: &str) -> String {
    s.to_ascii_lowercase().replace('_', "")
}

fn main() -> io::Result<()> {
    let path = env::args()
        .skip(1)
        .find(|a| a != "--check")
        .ok_or_else(|| io::Error::other("Pass the local Lua dictionary directory"))?;
    let g = darkblood_assets::GameData::load("assets")?;
    let tables = [
        (
            "character/guild_skills",
            "guildskill",
            "Social",
            "guild",
            g.character.guild_skills.len(),
        ),
        (
            "world/castles",
            "siege",
            "Siege",
            "siege",
            g.world.castles.len(),
        ),
        (
            "character/achievements",
            "achieve",
            "Achievements",
            "achieve",
            g.character.achievements.len(),
        ),
        (
            "character/char_stats",
            "charstat",
            "Classes",
            "stat",
            g.character.char_stats.len(),
        ),
        (
            "character/levelup_ap",
            "levelup",
            "Level-up",
            "level",
            g.character.levelup_ap.len(),
        ),
        (
            "character/starter_equipment",
            "defaultequipitem",
            "Classes",
            "starter",
            g.character
                .starter_equipment
                .values()
                .map(Vec::len)
                .sum::<usize>(),
        ),
        (
            "character/tutorial_rewards",
            "tutorialreward",
            "Classes",
            "tutorial",
            g.character
                .tutorial_rewards
                .values()
                .map(Vec::len)
                .sum::<usize>(),
        ),
        (
            "economy/cash_items",
            "item_cash",
            "Shop",
            "cash",
            g.economy.cash_items.len(),
        ),
        (
            "economy/cash_packages",
            "item_cash",
            "Shop",
            "cash",
            g.economy
                .cash_packages
                .values()
                .map(Vec::len)
                .sum::<usize>(),
        ),
        (
            "economy/cash_shop",
            "item_cash",
            "Shop",
            "shop",
            g.economy.cash_shop.len(),
        ),
        (
            "economy/life_water",
            "dungeonpenalty",
            "Dungeon-maps",
            "penalty",
            g.economy.life_water.len(),
        ),
        (
            "economy/npcs",
            "npc",
            "NPCs",
            "npc",
            g.economy.npc_stores.len(),
        ),
        (
            "economy/stores",
            "storelist",
            "Shop",
            "store",
            g.economy.stores.values().map(Vec::len).sum::<usize>(),
        ),
        (
            "items/avatar_zam_slots",
            "avatarmerge",
            "Equipment",
            "avatar",
            g.items.zam_slots.len(),
        ),
        (
            "items/dye_items",
            "item_*",
            "Dyes",
            "dye",
            g.items.dye_items.len(),
        ),
        (
            "items/equip_index",
            "item_*",
            "Equipment",
            "equip",
            g.items.equip_index.len(),
        ),
        (
            "items/item_durabilities",
            "item_*",
            "Equipment",
            "durability",
            g.items.durabilities.len(),
        ),
        (
            "items/item_fields",
            "item_*",
            "Items",
            "item",
            g.items.fields.len(),
        ),
        (
            "items/item_overlap",
            "item_overlap",
            "Items",
            "stack",
            g.items.overlap_by_prefix.len(),
        ),
        (
            "items/magic_stones",
            "item_magicstone",
            "Enchants",
            "magic",
            g.items.magic_stones.len(),
        ),
        (
            "items/mark_items",
            "mark",
            "Equipment",
            "mark",
            g.items.mark_items.len(),
        ),
        (
            "items/mark_penalties",
            "mark",
            "Equipment",
            "mark",
            g.items.mark_penalties.len(),
        ),
        (
            "items/mount_items",
            "riding",
            "Mounts",
            "mount",
            g.items.mount_items.len(),
        ),
        (
            "items/random_attribute_groups",
            "item_*",
            "Equipment",
            "attribute",
            g.items.random_attr_groups.len(),
        ),
        (
            "items/random_attribute_items",
            "item_*",
            "Equipment",
            "attribute",
            g.items.random_attr_items.len(),
        ),
        (
            "items/random_box_criteria",
            "item_randombox",
            "Items",
            "box",
            g.items.random_box_criteria.len(),
        ),
        (
            "items/random_box_groups",
            "item_randombox",
            "Items",
            "box",
            g.items
                .random_box_groups
                .values()
                .map(Vec::len)
                .sum::<usize>(),
        ),
        (
            "items/random_box_states",
            "item_randombox",
            "Items",
            "box",
            g.items
                .random_box_states
                .values()
                .map(Vec::len)
                .sum::<usize>(),
        ),
        (
            "items/untradeable_items",
            "item_*",
            "Items",
            "trade",
            g.items.untradeable.len(),
        ),
        (
            "items/zam_gems",
            "avatarmerge",
            "Equipment",
            "gem",
            g.items.zam_gems.len(),
        ),
        (
            "life_skills/fish_groups",
            "fishing",
            "Fishing",
            "fishing",
            g.life_skills
                .fish_groups
                .values()
                .map(Vec::len)
                .sum::<usize>(),
        ),
        (
            "life_skills/fishing",
            "fishing",
            "Fishing",
            "fishing",
            g.life_skills.fishing.len(),
        ),
        (
            "life_skills/fishing_boost_groups",
            "fishing",
            "Fishing",
            "fishing",
            g.life_skills
                .boost_groups
                .values()
                .map(Vec::len)
                .sum::<usize>(),
        ),
        (
            "life_skills/fishing_items",
            "fishing",
            "Fishing",
            "fishing",
            g.life_skills.baits.len()
                + g.life_skills.proficiency_items.len()
                + g.life_skills.permits.len(),
        ),
        (
            "life_skills/gathering",
            "gathering",
            "Gathering",
            "gathering",
            g.life_skills.gathering.len(),
        ),
        (
            "life_skills/gtargets",
            "maplist",
            "Gathering",
            "gathering",
            g.life_skills
                .town_targets
                .values()
                .map(Vec::len)
                .sum::<usize>(),
        ),
        (
            "life_skills/life_recipes",
            "makingkairo",
            "Crafting",
            "craft",
            g.life_skills.recipes.len(),
        ),
        (
            "life_skills/life_skills",
            "makingkairo",
            "Crafting",
            "craft",
            g.life_skills.skills.len(),
        ),
        (
            "life_skills/making",
            "making",
            "Crafting",
            "craft",
            g.life_skills.making.len(),
        ),
        (
            "life_skills/targets",
            "maplist",
            "Gathering",
            "gathering",
            g.life_skills.targets.len(),
        ),
        ("pets/pet_feeds", "pet", "Pets", "pet", g.pets.feeds.len()),
        ("pets/pet_forms", "pet", "Pets", "pet", g.pets.forms.len()),
        (
            "pets/pet_level_exp",
            "pet",
            "Pets",
            "pet",
            g.pets.level_exp.len(),
        ),
        (
            "pets/pet_satiety",
            "pet",
            "Pets",
            "pet",
            g.pets.satiety.len(),
        ),
        (
            "quests/quest_chains",
            "quest_*",
            "Quests",
            "quest",
            g.quests.chains.len(),
        ),
        (
            "quests/quest_item_groups",
            "quest_*",
            "Quests",
            "quest",
            g.quests.item_groups.values().map(Vec::len).sum::<usize>(),
        ),
        (
            "quests/quest_missions",
            "quest_*",
            "Quest-steps",
            "quest",
            g.quests.missions.len(),
        ),
        (
            "quests/quest_promotions",
            "quest_promotion",
            "Promotions",
            "promotion",
            g.quests.promotions.len(),
        ),
        (
            "quests/quest_temp_skills",
            "quest_promotion",
            "Promotions",
            "promotion",
            g.quests.temp_skills_by_hash.len(),
        ),
        (
            "quests/quests",
            "quest_*",
            "Quests",
            "quest",
            g.quests.quests.len(),
        ),
        (
            "skills/skill_formulas",
            "skill",
            "Skills",
            "skill",
            g.skills.formulas.len(),
        ),
        (
            "skills/skills",
            "skill",
            "Skills",
            "skill",
            g.skills.skills.len(),
        ),
        (
            "world/citadel_prizes",
            "dungeonreward",
            "Citadel-ranks",
            "citadel",
            g.world
                .citadel_prizes
                .values()
                .flat_map(|m| m.values())
                .flat_map(|p| &p.boxes)
                .map(Vec::len)
                .sum::<usize>(),
        ),
        (
            "world/citadel_rank_rewards",
            "dungeonseason",
            "Citadel-ranks",
            "citadel",
            g.world
                .citadel_rank_rewards
                .values()
                .map(Vec::len)
                .sum::<usize>(),
        ),
        (
            "world/citadel_rounds",
            "citadel",
            "Citadel-ranks",
            "citadel",
            g.world.citadel_rounds.len(),
        ),
        (
            "world/cronos_choices",
            "cronos",
            "Cronos",
            "cronos",
            g.world.cronos_choices.len(),
        ),
        (
            "world/cronos_periods",
            "cronos",
            "Cronos",
            "cronos",
            g.world.cronos_periods.len(),
        ),
        (
            "world/dungeon_entry_rules",
            "maplist",
            "Entry-rules",
            "dungeon",
            g.world.dungeon_entry_rules.len(),
        ),
        (
            "world/dungeon_maps",
            "maplist",
            "Dungeon-maps",
            "dungeon",
            g.world.dungeon_maps.len(),
        ),
        (
            "world/dungeon_reward_dungeons",
            "dungeonreward",
            "Dungeon-maps",
            "dungeon",
            g.world
                .dungeon_reward_tables
                .values()
                .map(Vec::len)
                .sum::<usize>(),
        ),
        (
            "world/dungeon_reward_prizes",
            "dungeonreward",
            "Dungeon-maps",
            "dungeon",
            g.world.dungeon_prizes.len(),
        ),
        (
            "world/explore_durations",
            "explore",
            "Explore",
            "forest",
            g.world.explore_durations.len(),
        ),
        (
            "world/explore_prizes",
            "explore",
            "Explore",
            "forest",
            g.world.explore_prizes.len(),
        ),
        (
            "world/looting_groups",
            "itemlooting",
            "Monsters",
            "loot",
            g.world.looting_groups.values().map(Vec::len).sum::<usize>(),
        ),
        (
            "world/looting_items",
            "itemlooting",
            "Monsters",
            "loot",
            g.world.looting_items.len(),
        ),
        (
            "world/looting_monsters",
            "itemlooting",
            "Monsters",
            "loot",
            g.world
                .looting_monsters
                .values()
                .map(Vec::len)
                .sum::<usize>(),
        ),
        (
            "world/map_gates",
            "maplist",
            "Dungeon-maps",
            "dungeon",
            g.world.map_gates.values().map(Vec::len).sum::<usize>(),
        ),
        (
            "world/money_drops",
            "item_moneysetting",
            "Monsters",
            "money",
            g.world.money_drops.len(),
        ),
        (
            "world/monster_ai",
            "monster",
            "Monsters",
            "monster",
            g.world.monster_ai.len(),
        ),
        (
            "world/monsters",
            "monster",
            "Monsters",
            "monster",
            g.world.monsters.len(),
        ),
        (
            "world/waypoint_costs",
            "waypoint",
            "Waypoints",
            "waypoint",
            g.world.waypoint_costs.len(),
        ),
        (
            "world/waypoint_level_ratios",
            "waypoint",
            "Waypoints",
            "waypoint",
            g.world.waypoint_level_ratios.len(),
        ),
        (
            "world/waypoints",
            "waypoint",
            "Waypoints",
            "waypoint",
            g.world.waypoints.len(),
        ),
    ];
    let qa = manual(Path::new("docs/manual"))?;
    let mut names = BTreeSet::new();
    scan_tests(Path::new("crates/server"), &mut names)?;
    let mut out = String::from(
        "# Gameplay data coverage\n\nRun `cargo run --locked -p darkblood-tools --example datasheets -- DICTIONARY_DIRECTORY` from the repository root. Add `--check` for baseline comparison. No Lua is executed.\n\n## Normalized tables\n\nSource families are investigation leads. See section counts below for the original units. Extracted counts exclude TSV headers. Loaded counts use runtime keys or flattened groups. Joining, filtering and expansion change cardinality. Tests show matching server test names, without asserting execution or field coverage. Client checks come only from the associated human checklist. A dash means unmeasured.\n\n| Table | Related source | Extracted | Loaded | Area | Test leads | Client |\n|---|---|---:|---:|---|---|---|\n",
    );
    let mut headers = BTreeMap::<&str, BTreeSet<String>>::new();
    let mut known = BTreeSet::new();
    for (table, source, area, word, count) in tables {
        let path = format!("assets/game/{table}.tsv");
        let content = fs::read_to_string(&path)?;
        known.insert(std::path::PathBuf::from(path));
        let mut rows = content
            .lines()
            .filter(|l| !l.trim().is_empty() && !l.starts_with('#'));
        headers.entry(source).or_default().extend(
            rows.next()
                .ok_or_else(|| io::Error::other("Missing header"))?
                .split('\t')
                .map(normalized),
        );
        writeln!(
            out,
            "| {table} | {source} | {} | {count} | {area} | {} | {} |",
            rows.count(),
            tests(&names, word),
            qa.get(area).map_or("-", String::as_str)
        )
        .unwrap();
    }
    for dir in fs::read_dir("assets/game")? {
        let dir = dir?;
        if !dir.path().is_dir() {
            continue;
        }
        for file in fs::read_dir(dir.path())? {
            let path = file?.path();
            if path.extension().is_some_and(|s| s == "tsv") && !known.contains(&path) {
                return Err(io::Error::other(format!(
                    "Missing runtime counter for {}",
                    path.display()
                )));
            }
        }
    }
    out.push_str("\n## Source sections\n\nCounts include every literal top-level record inside a Load table, including repeated calls. A function-only dictionary has no row count. Fields absent from related TSV headers are candidates for review. Renames, derived values and unrelated uses of the same name can affect the comparison.\n\n| Dictionary | Section | Records | Unmatched top-level fields |\n|---|---|---:|---|\n");
    let mut files = fs::read_dir(path)?
        .map(|e| e.map(|f| f.path()))
        .collect::<io::Result<Vec<_>>>()?;
    files.sort();
    let mut seen = 0;
    for file in files {
        if !file.extension().is_some_and(|s| s == "lua") {
            continue;
        }
        seen += 1;
        let name = file.file_stem().unwrap().to_string_lossy();
        let text = fs::read_to_string(&file)?;
        let rows = sections(&text)?;
        if rows.is_empty() {
            writeln!(
                out,
                "| {name} | {} functions | - | - |",
                text.lines().filter(|l| l.starts_with("function ")).count()
            )
            .unwrap();
        }
        for (method, s) in rows {
            let missing = s
                .fields
                .into_iter()
                .filter(|f| {
                    !headers.iter().any(|(key, fields)| {
                        let matched = key
                            .strip_suffix('*')
                            .map_or(*key == name, |prefix| name.starts_with(prefix));
                        matched && fields.contains(&normalized(f))
                    })
                })
                .collect::<Vec<_>>();
            writeln!(
                out,
                "| {name} | {method} | {} | {} |",
                s.rows,
                missing.join(", ")
            )
            .unwrap();
        }
    }
    if seen == 0 {
        return Err(io::Error::other("No Lua dictionaries"));
    }
    save(
        Path::new("docs/DATASHEETS.md"),
        out,
        env::args().any(|a| a == "--check"),
    )
}

#[test]
fn repeated_sections_ignore_nested_rows_comments_and_strings() {
    let rows = sections(
        "assert(D:LoadA({{Id=1, Nested={{2}}}, -- }\n {Name=\"}\"}}))\nassert(D:LoadA({{Id=2}}))",
    )
    .unwrap();
    assert_eq!(rows["LoadA"].rows, 3);
    assert_eq!(rows["LoadA"].fields.len(), 3);
    assert!(sections("D:LoadB({{").is_err());
}
