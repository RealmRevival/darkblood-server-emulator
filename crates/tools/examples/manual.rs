// SPDX-License-Identifier: AGPL-3.0-only
//! Build the manual playtest register. Only a human can record a pass.
use emu_reporting::manual::{Cases, Labels, Result, add, tsv, valid};
use std::{collections::BTreeMap, fs, path::Path};

fn render(labels: &Labels, dir: &Path, cases: Cases, command: &str) -> Result<()> {
    emu_reporting::manual::render(
        dir,
        cases,
        command,
        "with DARKBLOOD_STRINGS pointing to the extracted localization_st directory",
        |group, key| {
            if matches!(group, "Explore" | "Siege" | "Cronos") {
                return Some(key.to_owned());
            }
            lookup(labels, group, key)
        },
    )
}
fn main() -> Result<()> {
    std::env::set_current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))?;
    let mut c = Cases::new();
    for (group, checks) in [
        (
            "Cronos",
            "Verify attendance at twenty stress|Claim daily reward at one hundred seventy stress|Select an alternative reward|Prevent duplicate claims after reconnect|Claim ten day reward|Claim thirty day reward|Claim one hundred day reward|Reset streak after missing a day",
        ),
        (
            "Explore",
            "Reject entry without a ticket|Charge tickets and stress once|Cancel before completion|Verify completion time in Forest of Oblivion|Rejoin and claim remaining boxes|Retry with free inventory space|Reject duplicate reward claims",
        ),
        (
            "Siege",
            "Appoint a guild siege officer|Assign guild teams|Restore teams after relog|Reject assignment by ordinary members|Breach the gate|Capture the flag|Verify castle ownership after restart",
        ),
        (
            "Party",
            "Race for the same floor item|Continue after the dungeon host disconnects|Reconnect to town without stale floor drops|Switch characters in the same town layer|Follow a peer after world map movement",
        ),
        (
            "Session",
            "Create a character|Reject duplicate name|Delete a character|Return to character select|Reconnect after network loss|Restore position on login|Restart server and restore character|Switch channels|Log out during combat",
        ),
        (
            "Social",
            "Local chat|Whisper|Party chat|Guild chat|Invite a friend|Remove a friend|Block a player|Create guild|Invite guild member|Promote member|Leave guild|Disband guild|Send mail|Claim attachment once|Trade accept|Trade cancel|Reject trade with full bag",
        ),
        (
            "Party",
            "Invite|Reject invitation|Transfer leadership|Kick member|Leave group|Reconnect member|Share XP|Share quest credit|Distribute loot once|Observe movement on second client|Isolate simultaneous dungeon groups",
        ),
        (
            "Inventory",
            "Split stack|Merge stacks|Move slot|Equip|Unequip|Repair|Buy|Sell|Buy back|Reject purchase without funds|Deposit in storage|Withdraw from storage|Reject duplicate claim|Persist quick slots|Reject full bag overflow|Dismantle|Enchant|Bind item",
        ),
        (
            "Combat",
            "Miss|Critical hit|Block|Interrupt cast|Stun|Knockdown|Recover|Die|Revive|Restore health|Restore mana|Apply buff|Expire buff|Cleanse debuff|Reset encounter on wipe|Observe peer attack animation|Duel start|Duel end",
        ),
        (
            "Launcher",
            "Save settings|Restore settings|Start local server|Stop local server|Join LAN host|Report unreachable host|Launch client|Reconnect after restart",
        ),
    ] {
        for check in checks.split('|') {
            add(
                &mut c,
                group,
                check,
                &["Verify expected client and server state"],
            );
        }
    }
    if std::env::args().nth(1).as_deref() == Some("--summary") {
        c.clear();
    } else {
        populate(&mut c)?;
        for (file, activity, unit) in [
            ("citadel_rounds", "Citadel", "Round"),
            ("explore_durations", "Forest of Oblivion", "Duration"),
        ] {
            tsv(&format!("assets/game/world/{file}.tsv"), |row| {
                add(
                    &mut c,
                    "Systems",
                    format!("{activity} / {unit} {:0>2}", row[0]),
                    &["Verify reward box count"],
                )
            })?;
        }
        tsv("assets/game/world/cronos_periods.tsv", |row| {
            for period in row {
                add(
                    &mut c,
                    "Systems",
                    format!("Cronos / Day {period:0>3}"),
                    &["Claim attendance reward once"],
                )
            }
        })?;
    }
    render(
        &if c.is_empty() {
            Labels::new()
        } else {
            labels()?
        },
        Path::new("docs/manual"),
        c,
        "cargo run --locked -p darkblood-tools --example manual",
    )
}

#[test]
fn human_pass_survives_insertion_and_missing_source() -> Result<()> {
    let path = std::env::temp_dir().join(format!(
        "{}-manual-{}",
        env!("CARGO_PKG_NAME"),
        std::process::id()
    ));
    fs::create_dir(&path)?;
    let mut c = Cases::new();
    add(&mut c, "Session", 2, &["Finish"]);
    render(&Labels::new(), &path, c, "test")?;
    let page = path.join("Session/0001.md");
    fs::write(&page, fs::read_to_string(&page)?.replace("[ ]", "[X]"))?;
    let mut c = Cases::new();
    add(&mut c, "Session", 1, &["Finish"]);
    render(&Labels::new(), &path, c, "test")?;
    let text = fs::read_to_string(page)?;
    assert!(text.contains("[x] `2` Finish") && text.contains("[ ] `1` Finish"));
    fs::remove_dir_all(path)?;
    Ok(())
}

fn populate(c: &mut Cases) -> Result<()> {
    for (file, group, fields, actions) in [
        (
            "quests/quests",
            "Quests",
            1,
            &[
                "Accept",
                "Turn in and verify rewards",
                "Restore progress after relog",
            ][..],
        ),
        (
            "quests/quest_chains",
            "Quest-steps",
            3,
            &["Complete objective and verify journal"],
        ),
        (
            "quests/quest_promotions",
            "Promotions",
            2,
            &["Verify class change and skill tree"],
        ),
        (
            "skills/skills",
            "Skills",
            2,
            &[
                "Learn rank",
                "Verify effect",
                "Check costs and cooldown where applicable",
            ],
        ),
        (
            "world/dungeon_maps",
            "Dungeon-maps",
            1,
            &[
                "Enter",
                "Verify gates",
                "Clear",
                "Verify rewards",
                "Party synchronization",
                "Reset",
            ],
        ),
        (
            "world/dungeon_entry_rules",
            "Entry-rules",
            2,
            &["Check permitted entry", "Reject unmet requirements"],
        ),
        (
            "world/monsters",
            "Monsters",
            1,
            &["Verify aggro and combat", "Verify kill credit and loot"],
        ),
        (
            "world/waypoints",
            "Waypoints",
            3,
            &["Travel and check destination"],
        ),
        (
            "character/achievements",
            "Achievements",
            1,
            &["Meet conditions and check credit"],
        ),
        (
            "character/char_stats",
            "Level-up",
            2,
            &["Verify HP and MP after level change"],
        ),
        (
            "items/item_fields",
            "Items",
            1,
            &["Check inventory and permitted operations"],
        ),
        (
            "items/equip_index",
            "Equipment",
            1,
            &["Equip", "Check stats", "Unequip"],
        ),
        (
            "items/mount_items",
            "Mounts",
            1,
            &["Summon", "Ride", "Dismiss"],
        ),
        (
            "items/dye_items",
            "Dyes",
            1,
            &["Apply and check after relog"],
        ),
        (
            "items/magic_stones",
            "Enchants",
            1,
            &["Apply and verify stats"],
        ),
        ("items/zam_gems", "Gems", 1, &["Socket and verify effect"]),
        (
            "pets/pet_forms",
            "Pets",
            1,
            &["Summon", "Feed", "Verify growth"],
        ),
        ("economy/npcs", "NPCs", 1, &["Verify interaction"]),
        (
            "economy/stores",
            "Stores",
            2,
            &["Purchase and verify balance"],
        ),
        (
            "economy/cash_shop",
            "Shop",
            1,
            &["Check product and local transaction"],
        ),
        (
            "life_skills/fishing",
            "Fishing",
            2,
            &["Catch and verify rewards"],
        ),
        (
            "life_skills/gathering",
            "Gathering",
            2,
            &["Gather and verify proficiency"],
        ),
        (
            "life_skills/making",
            "Crafting",
            2,
            &["Verify ingredients and output"],
        ),
        (
            "world/citadel_rank_rewards",
            "Citadel-ranks",
            1,
            &["Claim weekly reward once"],
        ),
    ] {
        tsv(&format!("assets/game/{file}.tsv"), |r| {
            add(c, group, r[..fields].join("/"), actions)
        })?;
    }
    tsv("assets/game/character/char_stats.tsv", |r| {
        add(
            c,
            "Classes",
            r[0],
            &[
                "Create",
                "Starting gear",
                "Basic attack",
                "Resource recovery",
                "Skill tree",
                "Subclass promotion",
                "Restore hotbar",
            ],
        )
    })?;
    for (name, actions) in [
        (
            "Citadel",
            "Round advance|Round reward|Final ranking|Weekly rollover|Duplicate claim refusal",
        ),
        (
            "Cronos",
            "Stamp|Check eligibility|Select reward|Reject repeated claim",
        ),
        ("Explore", "Join|Start|Cancel|Finish|Claim once"),
        (
            "Siege",
            "Declare war|Assign officers|Destroy gate|Capture flag|Resolve winner",
        ),
        (
            "Fishing",
            "Use permit|Extend permit|Expire permit|Apply boost",
        ),
        (
            "Arena",
            "Create room|Join listed room|Ready|Start|Complete|Leave",
        ),
        (
            "Town",
            "Walk with peers|Click to move|Switch layer|Observe equipment change|Reconnect peer",
        ),
    ] {
        for action in actions.split('|') {
            add(c, "Systems", name, &[action]);
        }
    }
    Ok(())
}
fn labels() -> Result<Labels> {
    let mut strings = BTreeMap::new();
    let source = std::env::var("DARKBLOOD_STRINGS")
        .unwrap_or_else(|_| "../darkblood-client-data/files/data/localization_st".into());
    for entry in fs::read_dir(source)? {
        let path = entry?.path();
        if path.extension().is_none_or(|v| v != "dat") {
            continue;
        }
        let bytes = fs::read(path)?;
        let units: Vec<_> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|p| u16::from_le_bytes([p[0], p[1]]))
            .collect();
        for line in String::from_utf16_lossy(&units)
            .trim_start_matches('\u{feff}')
            .lines()
        {
            if let Some((key, value)) = line.split_once('\t')
                && valid(value)
            {
                strings.insert(key.to_string(), value.trim().to_owned());
            }
        }
    }
    let mut labels = Labels::new();
    let mut put = |area: &str, id: &str, label: String| {
        if valid(&label) {
            labels.insert((area.into(), id.into()), label);
        }
    };
    let get = |prefix: &str, id: &str| {
        strings
            .get(&format!("{prefix}_{id}"))
            .cloned()
            .unwrap_or_default()
    };
    let quest = |id: &str| {
        [get("QTitleM", id), get("QTitleS", id)]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" / ")
    };
    tsv("assets/game/quests/quests.tsv", |r| {
        put("Quests", r[0], quest(r[0]))
    })?;
    tsv("assets/game/skills/skill_formulas.tsv", |r| {
        let mut skill = get("SkillName", r[2]);
        if skill.is_empty()
            && let Some(base) = r[2].get(..r[2].len().saturating_sub(2))
        {
            skill = get("SkillName", &format!("{base}01"));
        }
        if !skill.is_empty() {
            put(
                "Skills",
                &r[..2].join("/"),
                format!("{skill} / Rank {:0>2}", r[1]),
            );
        }
    })?;
    tsv("assets/game/world/dungeon_maps.tsv", |r| {
        let mut name = get("DunName", r[1]);
        if name.is_empty() && r[1].starts_with("Act1_G1_A0_") {
            name = format!("Tutorial / {}", r[1].rsplit('_').next().unwrap())
        }
        if name.is_empty() {
            return;
        }
        let mut label = format!("{name} / Difficulty {}", r[2]);
        if !r[3].is_empty() {
            label += &format!(" / {}", quest(r[3]));
        }
        put("Dungeon-maps", r[0], label.clone());
        put("Entry-rules", &r[..2].join("/"), label);
    })?;
    tsv("assets/game/life_skills/making.tsv", |r| {
        put(
            "Crafting",
            &r[..2].join("/"),
            get("Item", r[11].split(':').next().unwrap()),
        )
    })?;
    tsv("assets/game/economy/cash_shop.tsv", |r| {
        put("Shop", r[0], get("Item", r[1]))
    })?;
    tsv("assets/game/world/waypoints.tsv", |r| {
        put(
            "Waypoints",
            &r[..3].join("/"),
            strings
                .get(r[3].trim_start_matches('@'))
                .cloned()
                .unwrap_or_default(),
        )
    })?;
    for (name, value) in strings {
        for (prefix, area) in [
            ("AMon_", "Monsters"),
            ("NMon_", "Monsters"),
            ("Mon_", "Monsters"),
            ("NpcName_", "NPCs"),
            ("Item_", "Items"),
            ("AchvName", "Achievements"),
            ("Gat_", "Gathering"),
            ("Name_Fish_", "Fishing"),
            ("Name_pet", "Pets"),
        ] {
            if let Some(id) = name.strip_prefix(prefix) {
                let id = match area {
                    "Fishing" => format!("Fish_{id}"),
                    "Pets" => format!("PetCall{}", id.chars().take(3).collect::<String>()),
                    _ => id.to_string(),
                };
                put(area, &id, value.clone());
            }
        }
    }
    Ok(labels)
}
fn lookup(labels: &Labels, group: &str, key: &str) -> Option<String> {
    let get = |g: &str, k: &str| labels.get(&(g.into(), k.into())).cloned();
    let mut parts = key.split('/');
    let first = parts.next()?;
    let class = || {
        [
            "Warrior",
            "Knight",
            "Hunter",
            "Mage",
            "Thief",
            "Fighter",
            "Hunter variant",
        ]
        .get(first.parse::<usize>().ok()?)
        .map(|s| s.to_string())
    };
    match group {
        "Classes" => class(),
        "Level-up" => Some(format!("{} / Level {:0>2}", class()?, parts.next()?)),
        "Quest-steps" => Some(format!(
            "{} / Objective {:02}",
            get("Quests", first)?,
            parts.next()?.parse::<u32>().ok()? + 1
        )),
        "Promotions" => get("Quests", first),
        "Citadel-ranks" => Some(format!("Citadel / Rank {key:0>2}")),
        "Fishing" | "Gathering" => get(group, parts.next()?),
        "Equipment" | "Dyes" | "Gems" | "Mounts" | "Enchants" => get("Items", key),
        "Stores" => get("Items", parts.next()?),
        "Systems" => Some(key.into()),
        _ => get(group, key),
    }
}

#[test]
fn label_changes_preserve_only_the_matching_action() -> Result<()> {
    let path = std::env::temp_dir().join(format!(
        "{}-rename-{}",
        env!("CARGO_PKG_NAME"),
        std::process::id()
    ));
    fs::create_dir(&path)?;
    let mut c = Cases::new();
    add(&mut c, "Quests", "Q", &["Accept", "Finish"]);
    let mut labels = Labels::new();
    let key = ("Quests".to_string(), "Q".to_string());
    labels.insert(key.clone(), "First name".into());
    render(&labels, &path, c.clone(), "test")?;
    let page = path.join("Quests/0001.md");
    fs::write(
        &page,
        fs::read_to_string(&page)?.replacen("- [ ]", "- [x]", 1),
    )?;
    labels.insert(key, "Second name".into());
    render(&labels, &path, c, "test")?;
    render(&Labels::new(), &path, Cases::new(), "test")?;
    let text = fs::read_to_string(page)?;
    assert!(
        fs::read_to_string(path.join("Quests/README.md"))?
            .contains("[`Second name`](0001.md) (1/2)")
    );
    assert!(!text.contains("First name"));
    assert!(text.contains("[x] `Second name` Accept") && text.contains("[ ] `Second name` Finish"));
    assert!(fs::read_to_string(path.join("coverage.md"))?.contains("| Quests | 2 | 2 | 0 |"));
    fs::remove_dir_all(path)?;
    Ok(())
}
