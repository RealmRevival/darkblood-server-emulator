// SPDX-License-Identifier: AGPL-3.0-only
//! GM commands: the catalog from `docs/GM_COMMANDS.md`, the server's GM
//! bridge (JSON lines on 127.0.0.1:9402) and the hook's in-client channel.

use crate::win;
use emu_launcher_core::{
    gm::{Delivery, GmCommand, GmParam},
    gm_bridge::{GmBridgeClient, GmCommandReply, GmCommandRequest},
};
use serde::Deserialize;
use std::{io, path::Path, time::Duration};

/// Dark Blood–specific online character entry reported by `GET /api/status`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct OnlinePlayer {
    pub name: String,
    #[serde(default)]
    pub char_id: i64,
    #[serde(default)]
    pub level: i32,
    #[serde(default)]
    pub client_port: u16,
    #[serde(default)]
    pub active_quests: Vec<String>,
    #[serde(default)]
    pub completed_quests: Vec<String>,
}

/// Dark Blood–specific status payload returned by `GET /api/status`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct ServerStatus {
    #[serde(default)]
    pub server: String,
    #[serde(default)]
    pub players: Vec<OnlinePlayer>,
    #[serde(default)]
    pub live_commands: Vec<String>,
}

const BRIDGE_PORT: u16 = 9402;
const BRIDGE_TIMEOUT: Duration = Duration::from_millis(2500);
/// Commands routed directly through the server GM bridge: either unknown to
/// the client console (`dualskill`) or diagnostic commands whose client output
/// only goes to an invisible debug log instead of chat/terminal.
const BRIDGE_ONLY: [&str; 7] = [
    "dualskill",
    "questhistory",
    "questlist",
    "questinfo",
    "questenable",
    "queststart",
    "questdropinfo",
];

fn bridge_client() -> GmBridgeClient {
    GmBridgeClient::localhost(BRIDGE_PORT).timeout(BRIDGE_TIMEOUT)
}

fn strip_markdown(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    // `[label](url)` -> `label`
    while let Some(start) = rest.find('[') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after
            .find("](")
            .and_then(|mid| after[mid..].find(')').map(|end| (mid, mid + end)))
        {
            Some((mid, end)) => {
                out.push_str(&after[..mid]);
                rest = &after[end + 1..];
            }
            None => {
                out.push('[');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out.replace('`', "").replace("\\|", "|").trim().to_string()
}

/// Splits a Markdown table row on `|`, keeping escaped `\|` inside cells.
fn cells(line: &str) -> Vec<String> {
    let mut cells = Vec::new();
    let mut cell = String::new();
    let mut chars = line.trim().trim_matches('|').chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek() == Some(&'|') => {
                cell.push_str("\\|");
                chars.next();
            }
            '|' => cells.push(std::mem::take(&mut cell)),
            _ => cell.push(c),
        }
    }
    cells.push(cell);
    cells.into_iter().map(|c| c.trim().to_string()).collect()
}

fn extract_range(text: &str) -> Option<(Option<i64>, Option<i64>)> {
    // Matches `1–60`, `0-330`, `0..100`, `1+`
    let cleaned = text.replace(['(', ')', '`'], "");
    for token in cleaned.split_whitespace() {
        let tok = token.trim_matches(|c: char| {
            !c.is_ascii_digit() && c != '+' && c != '.' && c != '-' && c != '\u{2013}'
        });
        if let Some(prefix) = tok.strip_suffix('+')
            && let Ok(lo) = prefix.parse::<i64>()
        {
            return Some((Some(lo), None));
        }
        for sep in ["..", "\u{2013}", "-"] {
            if let Some((a, b)) = tok.split_once(sep)
                && let (Ok(lo), Ok(hi)) = (a.parse::<i64>(), b.parse::<i64>())
            {
                return Some((Some(lo), Some(hi)));
            }
        }
    }
    None
}

fn parse_gm_params(raw: &str) -> (bool, Vec<GmParam>) {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "-" || trimmed == "\u{2014}" {
        return (false, Vec::new());
    }
    let comma_separated = trimmed.contains(">,") || trimmed.contains("],");
    let global_range = extract_range(trimmed);
    let mut specs = Vec::new();
    let chars: Vec<char> = trimmed.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let (open, close, required) = match chars[i] {
            '<' => ('<', '>', true),
            '[' => ('[', ']', false),
            _ => {
                i += 1;
                continue;
            }
        };
        let start = i + 1;
        let mut end = start;
        while end < chars.len() && chars[end] != close {
            end += 1;
        }
        if end < chars.len() && open != close {
            let inner: String = chars[start..end].iter().collect();
            let (name_part, default_val) = match inner.split_once('=') {
                Some((n, d)) => (n.trim().to_string(), d.trim().to_string()),
                None => (inner.trim().to_string(), String::new()),
            };
            let mut param = if name_part.contains('|') {
                let choices: Vec<String> = name_part
                    .split('|')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect();
                // `<value | off>` accepts arbitrary numbers too, so keep it as text with a hint.
                if choices.iter().any(|c| c.eq_ignore_ascii_case("value")) {
                    GmParam::text(
                        &name_part,
                        &format!("Number or one of: {}", choices.join(" | ")),
                        &default_val,
                    )
                } else {
                    GmParam::choice(&name_part, "", choices, &default_val)
                }
            } else if let Some((min, max)) = extract_range(&name_part) {
                GmParam::integer(
                    &name_part,
                    "",
                    min.unwrap_or(i64::MIN),
                    max.unwrap_or(i64::MAX),
                    &default_val,
                )
            } else {
                let lower = name_part.to_ascii_lowercase();
                if lower.contains("rate") || lower.contains("speed") {
                    GmParam::float(&name_part, "", 0.0, f64::INFINITY, &default_val)
                } else if lower.contains("level")
                    || lower.contains("amount")
                    || lower.contains("count")
                    || lower.contains("days")
                    || lower.contains("minutes")
                    || lower.contains("seconds")
                    || lower.contains("value")
                    || lower.contains("exp")
                    || lower.contains("grade")
                    || lower.contains("daily")
                    || lower.contains("pcbang")
                    || lower.contains("weekly")
                    || lower.contains("chakra")
                {
                    let (min, max) = global_range.unwrap_or((None, None));
                    GmParam::integer(
                        &name_part,
                        "",
                        min.unwrap_or(i64::MIN),
                        max.unwrap_or(i64::MAX),
                        &default_val,
                    )
                } else {
                    GmParam::text(&name_part, "", &default_val)
                }
            };
            if !required {
                param = param.optional();
            }
            specs.push(param);
            i = end + 1;
        } else {
            i += 1;
        }
    }
    (comma_separated, specs)
}

/// Parses the command tables: `| \`name\` | description | params | example |`
/// under `### Category` headings into typed `emu_launcher_core::gm::GmCommand`s.
pub fn parse_catalog(markdown: &str) -> Vec<GmCommand> {
    let mut commands = Vec::new();
    let mut category = "General".to_string();
    for line in markdown.lines() {
        let line = line.trim();
        if let Some(title) = line.strip_prefix("### ") {
            category = title.trim().to_string();
            continue;
        }
        if !line.starts_with("| `") {
            continue;
        }
        let cols = cells(line);
        if cols.len() < 4 {
            continue;
        }
        let name = cols[0].trim_matches('`').trim();
        if name.is_empty() {
            continue;
        }
        let raw_params = strip_markdown(&cols[2]);
        let description = strip_markdown(&cols[1]);
        let example = strip_markdown(&cols[3])
            .split(" / ")
            .next()
            .unwrap_or_default()
            .split(" \u{2014} ")
            .next()
            .unwrap_or_default()
            .trim()
            .to_string();
        let (comma_separated, params) = parse_gm_params(&raw_params);
        let mut cmd = GmCommand::new(
            &format!("%{name}"),
            &category,
            &description,
            Delivery::Remote,
        )
        .example(&example);
        if comma_separated {
            cmd = cmd.separator(",");
        }
        for param in params {
            cmd = cmd.param(param);
        }
        commands.push(cmd);
    }
    if !commands.iter().any(|c| c.name == "%dualskill") {
        commands.push(
            GmCommand::new(
                "%dualskill",
                "Skills & Buffs",
                "Activate or extend the Dual Skill duration directly.",
                Delivery::Remote,
            )
            .param(GmParam::integer("days", "Duration in days", 1, 3650, "30").optional())
            .example("%dualskill 30"),
        );
    }
    commands
}

fn clean_md_cell(cell: &str) -> String {
    strip_markdown(cell)
        .replace(" \u{2014} ", " - ")
        .replace('_', "")
        .trim()
        .to_string()
}

fn format_catalog_entry(id: &str, name: &str, extra: &str) -> String {
    let id = id.trim();
    let name = name.trim();
    let extra = extra.trim();
    let has_extra = !extra.is_empty() && extra != "-" && extra != "\u{2014}";
    match (name.is_empty(), has_extra) {
        (true, false) => id.to_string(),
        (true, true) => format!("{id} \u{2014} {extra}"),
        (false, false) => format!("{id} \u{2014} {name}"),
        (false, true) => format!("{id} \u{2014} {name} ({extra})"),
    }
}

/// Parses a `docs/gm_ids/*.md` reference table into `"ID — Name (Extra)"` entries.
/// `kind` selects the column mapping for that reference file.
fn load_md_catalog(path: &Path, kind: &str) -> Vec<String> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut section = String::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(heading) = trimmed.strip_prefix("## ") {
            section = heading.trim().to_string();
            continue;
        }
        if !trimmed.starts_with("| `") {
            continue;
        }
        if kind == "mount" && !section.to_ascii_lowercase().starts_with("mount") {
            continue;
        }
        let cols = cells(trimmed);
        if cols.len() < 2 {
            continue;
        }
        let id = cols[0].trim_matches('`').trim();
        if id.is_empty() || !seen.insert(id.to_ascii_lowercase()) {
            continue;
        }
        let entry = match kind {
            "item" => {
                let name = clean_md_cell(&cols[1]);
                let extra = cols.get(2).map(|c| clean_md_cell(c)).unwrap_or_default();
                let extra_fmt = if section.to_ascii_lowercase().starts_with("inventory bags")
                    && !extra.is_empty()
                {
                    format!("{extra} slots")
                } else {
                    extra
                };
                format_catalog_entry(id, &name, &extra_fmt)
            }
            "equip" => {
                let name = clean_md_cell(&cols[1]);
                let lv = cols.get(2).map(|c| clean_md_cell(c)).unwrap_or_default();
                let extra = if !lv.is_empty() && lv != "-" && lv != "\u{2014}" {
                    format!("Lv {lv}")
                } else {
                    String::new()
                };
                format_catalog_entry(id, &name, &extra)
            }
            "monster" => {
                let name = clean_md_cell(&cols[1]);
                let lv = cols.get(2).map(|c| clean_md_cell(c)).unwrap_or_default();
                let grade = cols.get(3).map(|c| clean_md_cell(c)).unwrap_or_default();
                let extra = match (lv.is_empty(), grade.is_empty()) {
                    (false, false) => format!("Lv {lv}, {grade}"),
                    (false, true) => format!("Lv {lv}"),
                    (true, false) => grade,
                    (true, true) => String::new(),
                };
                format_catalog_entry(id, &name, &extra)
            }
            "skill" => {
                // | `SkillNumber` | `InternalID` | Name | Req Lv | Type |
                let name = cols.get(2).map(|c| clean_md_cell(c)).unwrap_or_default();
                let lv = cols.get(3).map(|c| clean_md_cell(c)).unwrap_or_default();
                let ty = cols.get(4).map(|c| clean_md_cell(c)).unwrap_or_default();
                let extra = match (lv.is_empty(), ty.is_empty()) {
                    (false, false) => format!("Lv {lv}, {ty}"),
                    (false, true) => format!("Lv {lv}"),
                    (true, false) => ty,
                    (true, true) => String::new(),
                };
                format_catalog_entry(id, &name, &extra)
            }
            "quest" => {
                let title = clean_md_cell(&cols[1]);
                let lv = cols.get(2).map(|c| clean_md_cell(c)).unwrap_or_default();
                let extra = if !lv.is_empty() && lv != "-" && lv != "\u{2014}" {
                    format!("Lv {lv}")
                } else {
                    String::new()
                };
                format_catalog_entry(id, &title, &extra)
            }
            "buff" => {
                let name = clean_md_cell(&cols[1]);
                let desc = cols.get(2).map(|c| clean_md_cell(c)).unwrap_or_default();
                format_catalog_entry(id, &name, &desc)
            }
            "mount" => {
                // | `MountID` | `VehicleID` | Name |
                let name = cols
                    .get(2)
                    .or_else(|| cols.get(1))
                    .map(|c| clean_md_cell(c))
                    .unwrap_or_default();
                format_catalog_entry(id, &name, "")
            }
            _ => {
                let name = clean_md_cell(&cols[1]);
                format_catalog_entry(id, &name, "")
            }
        };
        out.push(entry);
    }
    out
}

fn load_tsv_ids(path: &Path) -> Vec<String> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let mut ids = Vec::new();
    for line in text.lines().skip(1) {
        if let Some(first) = line.split('\t').next().map(str::trim)
            && !first.is_empty()
            && !first.starts_with('#')
        {
            ids.push(first.to_string());
        }
    }
    ids.sort();
    ids.dedup();
    ids
}

pub fn load_catalog(path: &Path) -> Vec<GmCommand> {
    let mut commands = std::fs::read_to_string(path)
        .map(|text| parse_catalog(&text))
        .unwrap_or_default();
    if let Some(root) = path.parent().and_then(|p| p.parent()) {
        let gm_ids = root.join("docs").join("gm_ids");
        let game = root.join("assets").join("game");

        let mut items = load_md_catalog(&gm_ids.join("items.md"), "item");
        items.extend(load_md_catalog(&gm_ids.join("items_equipment.md"), "equip"));
        if items.is_empty() {
            items = load_tsv_ids(&game.join("items").join("items.tsv"));
        }

        let mut monsters = load_md_catalog(&gm_ids.join("monsters.md"), "monster");
        if monsters.is_empty() {
            monsters = load_tsv_ids(&game.join("world").join("monsters.tsv"));
        }

        let skills = load_md_catalog(&gm_ids.join("skills.md"), "skill");

        let mut quests = load_md_catalog(&gm_ids.join("quests.md"), "quest");
        if quests.is_empty() {
            quests = load_tsv_ids(&game.join("quests").join("quests.tsv"));
        }

        let buffs = load_md_catalog(&gm_ids.join("buffs.md"), "buff");
        let npcs = load_md_catalog(&gm_ids.join("npcs.md"), "npc");
        let mut mounts = load_md_catalog(&gm_ids.join("mounts_and_pets.md"), "mount");
        if !mounts.is_empty() {
            mounts.insert(0, "off \u{2014} Dismount".to_string());
        }
        let maps = load_tsv_ids(&game.join("world").join("dungeon_maps.tsv"));

        for cmd in &mut commands {
            for param in &mut cmd.params {
                let lower = param.name.to_ascii_lowercase();
                let is_mount_choice = matches!(&param.kind, emu_launcher_core::gm::ParamKind::Choice(c) if c.iter().any(|x| x.eq_ignore_ascii_case("mount_id")));
                let is_quest_choice = matches!(&param.kind, emu_launcher_core::gm::ParamKind::Choice(c) if c.iter().any(|x| x.eq_ignore_ascii_case("quest_id")));
                if !matches!(param.kind, emu_launcher_core::gm::ParamKind::Text)
                    && !is_mount_choice
                    && !is_quest_choice
                {
                    continue;
                }
                let catalog: Option<(&Vec<String>, &str)> = if (lower.contains("item")
                    || lower == "code")
                    && !items.is_empty()
                {
                    Some((&items, "Item ID — type ID or name to search"))
                } else if (lower.contains("monster") || lower.contains("mob"))
                    && !monsters.is_empty()
                {
                    Some((&monsters, "Monster ID — type ID or name to search"))
                } else if (lower.contains("skill_number")
                    || lower.contains("skill_idx")
                    || lower == "skill")
                    && !skills.is_empty()
                {
                    Some((&skills, "Skill ID — type number or name to search"))
                } else if (lower.contains("quest") || is_quest_choice) && !quests.is_empty() {
                    Some((&quests, "Quest ID — type ID or title to search"))
                } else if lower.contains("buff") && !buffs.is_empty() {
                    Some((&buffs, "Buff ID — type ID or name to search"))
                } else if lower.contains("npc") && !npcs.is_empty() {
                    Some((&npcs, "NPC ID — type ID or name to search"))
                } else if (lower.contains("mount") || is_mount_choice) && !mounts.is_empty() {
                    Some((&mounts, "Mount ID or off — type ID or name to search"))
                } else if (lower.contains("map") || lower.contains("dungeon")) && !maps.is_empty() {
                    Some((&maps, "Map / Dungeon ID — type to search"))
                } else {
                    None
                };
                if let Some((list, hint)) = catalog {
                    param.kind = emu_launcher_core::gm::ParamKind::Choice(list.clone());
                    if param.hint.is_empty() {
                        param.hint = hint.to_string();
                    }
                }
            }
        }
    }
    commands
}

pub fn status() -> io::Result<ServerStatus> {
    bridge_client().status_as()
}

/// Build live dropdown choices for quest GM commands (`%questclear`, `%questcancel`),
/// placing the player's active (and optionally completed) quests at the top with
/// human-readable titles from the catalog.
pub fn format_live_quest_choices(
    active: &[String],
    completed: &[String],
    all_quests: &[String],
    include_completed: bool,
) -> Vec<String> {
    let label_for = |id: &str, tag: &str| -> String {
        if let Some(full) = all_quests.iter().find(|entry| {
            entry
                .split(" \u{2014} ")
                .next()
                .is_some_and(|code| code.eq_ignore_ascii_case(id))
        }) {
            format!("{full} [{tag}]")
        } else {
            format!("{id} \u{2014} [{tag}]")
        }
    };

    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for id in active {
        let key = id.to_ascii_lowercase();
        if seen.insert(key) {
            out.push(label_for(id, "ACTIVE"));
        }
    }
    if include_completed {
        for id in completed {
            let key = id.to_ascii_lowercase();
            if seen.insert(key) {
                out.push(label_for(id, "DONE"));
            }
        }
    }
    if out.is_empty() {
        return all_quests.to_vec();
    }
    out
}

fn bridge_exec(command: &str, player: Option<&str>, char_id: Option<i64>) -> GmCommandReply {
    match bridge_client().send_request(&GmCommandRequest {
        player: player.unwrap_or_default().to_string(),
        char_id,
        command: command.to_string(),
    }) {
        Ok(reply) => reply,
        Err(e) => GmCommandReply {
            ok: false,
            message: format!("Server GM bridge offline ({e})."),
        },
    }
}

fn channel_message(code: usize) -> &'static str {
    match code {
        1 => "Executed in the client.",
        2 => {
            "GM mode is off for this client (enable the GM console in Patches & Hacks, then relog)."
        }
        3 => "The character is not in the game yet.",
        4 => "The client hook could not resolve its runtime functions (see hook_log.txt).",
        5 => "The command raised an exception in the client (see hook_log.txt).",
        _ => "The client rejected the message.",
    }
}

/// Runs one command for `target` (a character name, or the only online
/// character). Console commands go through the client's GM channel, exactly
/// as if typed in chat; the bridge runs launcher-only commands and stands in
/// when the client has no channel.
pub fn run(command: &str, target: Option<&str>) -> GmCommandReply {
    let text = command.trim().trim_start_matches('%').trim();
    let Some(name) = text.split_whitespace().next().map(str::to_ascii_lowercase) else {
        return GmCommandReply {
            ok: false,
            message: "Empty command.".into(),
        };
    };
    let status = status().unwrap_or_default();
    let player = match target {
        Some(target) => status.players.iter().find(|p| p.name == target),
        None if status.players.len() == 1 => status.players.first(),
        None => None,
    };
    let char_id = player.map(|p| p.char_id);
    if BRIDGE_ONLY.contains(&name.as_str()) {
        return bridge_exec(text, target, char_id);
    }
    let live = status
        .live_commands
        .iter()
        .any(|c| c.eq_ignore_ascii_case(&name));
    if target.is_none() && status.players.len() > 1 {
        return GmCommandReply {
            ok: false,
            message: "Several characters are online; select the target character.".into(),
        };
    }
    let channels = win::gm_channels();
    let pid = player
        .and_then(|p| win::pid_for_local_port(p.client_port))
        .filter(|pid| channels.contains_key(pid))
        .or_else(|| {
            (player.is_none() && channels.len() == 1).then(|| *channels.keys().next().unwrap())
        });
    let Some(hwnd) = pid.and_then(|pid| channels.get(&pid)) else {
        if live {
            return bridge_exec(text, target, char_id);
        }
        return GmCommandReply {
            ok: false,
            message: if channels.is_empty() {
                "No running client with the GM channel (start the game; rebuild the hook if it is old).".into()
            } else {
                "The selected character has no client with the GM channel.".into()
            },
        };
    };
    match win::send_gm_channel(*hwnd, text) {
        Ok(code) => GmCommandReply {
            ok: code == 1,
            message: channel_message(code).into(),
        },
        Err(error) if error.raw_os_error() == Some(5) => GmCommandReply {
            ok: false,
            message: "Windows blocked the command because the client runs as administrator. Rebuild and deploy the hook, then restart the client.".into(),
        },
        Err(_) => GmCommandReply {
            ok: false,
            message: "The client did not answer in time.".into(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_rows_parse() {
        let doc = "### Economy\n| Command | Description | Params | Example |\n|---|---|---|---|\n\
            | `lv` | Change character level | `<level>` (`1`\u{2013}`60`) | `%lv 20` |\n\
            | `attack` | Override attack | `<value \\| off>` | `%attack 9999` / `%attack off` |\n\
            | `help` | Show [help](x.md) | \u{2014} | [`%help`](x.md) |\n";
        let catalog = parse_catalog(doc);
        assert_eq!(catalog[0].name, "%lv");
        assert_eq!(catalog[0].category, "Economy");
        assert_eq!(catalog[0].example, "%lv 20");
        assert_eq!(catalog[0].params.len(), 1);
        assert_eq!(catalog[0].params[0].format_limits(), "int (1\u{2013}60)");
        assert_eq!(catalog[1].example, "%attack 9999");
        assert_eq!(catalog[2].summary, "Show help");
        assert_eq!(catalog[2].example, "%help");
        assert!(catalog.iter().any(|c| c.name == "%dualskill"));
    }

    #[test]
    fn repository_catalog_loads() {
        let doc = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/GM_COMMANDS.md");
        let catalog = load_catalog(&doc);
        assert!(catalog.len() > 100);

        let lv = catalog.iter().find(|c| c.name == "%lv").unwrap();
        assert!(lv.validate("%lv 20").is_ok());
        assert!(lv.validate("%lv 0").is_err());
        assert!(lv.validate("%lv 61").is_err());
        assert!(lv.validate("%lv abc").is_err());

        let crit = catalog.iter().find(|c| c.name == "%critical").unwrap();
        assert!(crit.validate("%critical 100").is_ok());
        assert!(crit.validate("%critical 101").is_err());

        let tf = catalog.iter().find(|c| c.name == "%transform").unwrap();
        assert!(tf.validate("%transform on").is_ok());
        assert!(tf.validate("%transform maybe").is_err());

        let ic = catalog.iter().find(|c| c.name == "%itemcall").unwrap();
        assert_eq!(ic.separator, ",");
        assert!(ic.validate("%itemcall IbagU160,1").is_ok());
        assert!(matches!(
            &ic.params[0].kind,
            emu_launcher_core::gm::ParamKind::Choice(list)
                if list
                    .iter()
                    .filter(|e| e.starts_with("IbagU160 \u{2014} "))
                    .count()
                    == 1
                    && list.iter().any(|e| e == "IbagU160 \u{2014} Santa's Starlight Bag (25 slots)")
        ));

        let sk = catalog.iter().find(|c| c.name == "%skill").unwrap();
        assert!(sk.validate("%skill 5 1").is_ok());
        assert!(matches!(
            &sk.params[0].kind,
            emu_launcher_core::gm::ParamKind::Choice(list)
                if list.iter().any(|e| e.starts_with("5 \u{2014} Slash"))
        ));

        let qe = catalog.iter().find(|c| c.name == "%questenable").unwrap();
        assert!(qe.validate("%questenable Q0001S01").is_ok());
        assert!(matches!(
            &qe.params[0].kind,
            emu_launcher_core::gm::ParamKind::Choice(list)
                if list.iter().any(|e| e.starts_with("Q0001S01 \u{2014} "))
        ));

        let ride = catalog.iter().find(|c| c.name == "%riding").unwrap();
        assert!(ride.validate("%riding off").is_ok());
        assert!(ride.validate("%riding ridecall0").is_ok());
    }
}
