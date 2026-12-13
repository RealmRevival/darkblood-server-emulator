// SPDX-License-Identifier: AGPL-3.0-only
//! `darkblood_options.ini` and the shared option schema
//! (`assets/launcher/options.json`), used to write the Rust server INI.

use crate::paths::Paths;
use emu_launcher_core::{
    ini::IniDocument,
    options::{OptionCategory, OptionKind, OptionSpec, OptionValues, format_number},
};
use serde::Deserialize;
use std::{collections::HashMap, fs, io};

const HEADER: [&str; 3] = [
    "Dark Blood custom launcher & emulator options (crates/launcher, tools/launcher).",
    "[network] and [client] keys are applied by steam_api.dll on client start.",
    "[server] keys are read by the Rust server.",
];

#[derive(Deserialize)]
struct RawCategory {
    id: String,
    title: String,
}

#[derive(Deserialize)]
struct RawToggle {
    key: String,
    section: String,
    default: bool,
    category: String,
    source: String,
    label: String,
    description: String,
}

#[derive(Deserialize)]
struct RawNumber {
    key: String,
    section: String,
    default: f64,
    min: f64,
    max: f64,
    category: String,
    source: String,
    label: String,
    description: String,
    #[serde(default)]
    presets: Vec<f64>,
}

#[derive(Deserialize)]
struct RawSchema {
    categories: Vec<RawCategory>,
    toggles: Vec<RawToggle>,
    numbers: Vec<RawNumber>,
}

/// Option categories and specs, with the INI section of every key.
pub struct Schema {
    pub categories: Vec<OptionCategory>,
    pub specs: Vec<OptionSpec>,
    sections: HashMap<String, String>,
}

impl Schema {
    pub fn load(paths: &Paths) -> io::Result<Self> {
        Self::parse(&fs::read(&paths.options_schema)?)
    }

    pub fn parse(raw: &[u8]) -> io::Result<Self> {
        let raw: RawSchema = serde_json::from_slice(raw)?;
        let ids: std::collections::HashSet<_> =
            raw.categories.iter().map(|c| c.id.as_str()).collect();
        if ids.len() != raw.categories.len() || ids.contains("") {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid or duplicate category",
            ));
        }
        let mut sections = HashMap::new();
        let mut add = |key: &str, section: String, category: &str| -> io::Result<()> {
            if key.is_empty()
                || !matches!(section.as_str(), "server" | "client")
                || !ids.contains(category)
                || sections.insert(key.to_ascii_lowercase(), section).is_some()
            {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("invalid or duplicate option {key}"),
                ));
            }
            Ok(())
        };
        let mut specs = Vec::new();
        for t in raw.toggles {
            add(&t.key, t.section, &t.category)?;
            specs.push(
                OptionSpec::toggle(&t.key, &t.category, &t.label, &t.description, t.default)
                    .source(&t.source),
            );
        }
        for n in raw.numbers {
            add(&n.key, n.section, &n.category)?;
            let range = n.min..=n.max;
            if !range.contains(&n.default) || n.presets.iter().any(|v| !range.contains(v)) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("invalid range for {}", n.key),
                ));
            }
            let kind = OptionKind::Number {
                default: n.default,
                min: n.min,
                max: n.max,
                integer: false,
                presets: n.presets,
            };
            specs.push(
                OptionSpec::new(&n.key, &n.category, &n.label, &n.description, kind)
                    .source(&n.source),
            );
        }
        let categories = raw
            .categories
            .into_iter()
            .map(|c| OptionCategory {
                id: c.id,
                title: c.title,
            })
            .collect();
        Ok(Self {
            categories,
            specs,
            sections,
        })
    }

    pub fn section(&self, key: &str) -> &str {
        self.sections
            .get(&key.to_ascii_lowercase())
            .map_or("server", String::as_str)
    }
}

pub struct Settings {
    pub host: String,
    pub port: u16,
    pub relay_port: u16,
    pub account: String,
    pub clients: usize,
    pub options: OptionValues,
}

fn port(raw: Option<&str>, default: u16) -> u16 {
    raw.and_then(|v| v.trim().parse().ok())
        .filter(|&p| p != 0)
        .unwrap_or(default)
}

impl Settings {
    pub fn load(paths: &Paths, schema: &Schema) -> io::Result<Self> {
        let ini = IniDocument::load(&paths.options_ini)?;
        let host = ini
            .get("network", "host")
            .map(str::trim)
            .filter(|h| !h.is_empty())
            .unwrap_or("127.0.0.1")
            .to_string();
        let account = ini
            .get("launcher", "account")
            .map(str::trim)
            .filter(|a| !a.is_empty())
            .unwrap_or("OfflinePlayer")
            .to_string();
        let clients = ini
            .get("launcher", "clients")
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(1usize)
            .clamp(1, 4);
        let options = schema
            .specs
            .iter()
            .filter_map(|spec| {
                let raw = ini.get(schema.section(&spec.key), &spec.key)?;
                Some((spec.key.clone(), spec.normalize(raw)))
            })
            .collect();
        Ok(Self {
            host,
            port: port(ini.get("network", "port"), 9400),
            relay_port: port(ini.get("network", "relay_port"), 9401),
            account,
            clients,
            options,
        })
    }

    /// Writes every launcher-owned key, keeping other INI content.
    pub fn save(&self, paths: &Paths, schema: &Schema) -> io::Result<()> {
        let mut ini = IniDocument::load(&paths.options_ini)?;
        ini.set("network", "host", self.host.clone());
        ini.set("network", "port", self.port.to_string());
        ini.set("network", "relay_port", self.relay_port.to_string());
        ini.set("launcher", "account", self.account.clone());
        ini.set("launcher", "clients", self.clients.clamp(1, 4).to_string());
        for spec in &schema.specs {
            let value = spec.value(&self.options);
            let value = match spec.kind {
                OptionKind::Number { .. } => format_number(value.parse().unwrap_or_default()),
                _ => value,
            };
            ini.set(schema.section(&spec.key), &spec.key, value);
        }
        ini.save(&paths.options_ini, &HEADER)
    }

    pub fn gm_enabled(&self, schema: &Schema) -> bool {
        schema
            .specs
            .iter()
            .find(|spec| spec.key == "gm_mode")
            .is_some_and(|spec| spec.value(&self.options) == "1")
    }

    /// `OfflinePlayer` keeps the existing characters and continues with
    /// `Player2`...; other names continue with `name_2`, `name_3`...
    pub fn accounts(&self) -> Vec<String> {
        let count = self.clients.clamp(1, 4);
        let base = self.account.trim();
        (0..count)
            .map(|i| match (i, base) {
                (0, _) => base.to_string(),
                (_, "OfflinePlayer") => format!("Player{}", i + 1),
                (_, _) => format!("{base}_{}", i + 1),
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn repo() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    #[test]
    fn shared_schema_parses() {
        let schema = Schema::load(&Paths::at(repo())).unwrap();
        assert!(schema.specs.iter().any(|s| s.key == "gm_mode"));
        assert_eq!(schema.section("borderless_fullscreen"), "client");
        let ids: Vec<_> = schema.categories.iter().map(|c| c.id.as_str()).collect();
        assert!(
            schema
                .specs
                .iter()
                .all(|s| ids.contains(&s.category.as_str()))
        );
    }

    #[test]
    fn rejects_invalid_option_contracts() {
        let bytes = fs::read(Paths::at(repo()).options_schema).unwrap();
        let raw: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        for (field, value) in [
            ("category", serde_json::json!("unknown")),
            ("key", raw["toggles"][0]["key"].clone()),
            ("min", serde_json::json!(9999)),
        ] {
            let mut mutated = raw.clone();
            mutated["numbers"][0][field] = value;
            assert!(Schema::parse(&serde_json::to_vec(&mutated).unwrap()).is_err());
        }
    }

    #[test]
    fn settings_round_trip_through_ini() {
        let dir = std::env::temp_dir().join(format!("darkblood-launcher-{}", std::process::id()));
        let mut paths = Paths::at(repo());
        paths.options_ini = dir.join("options.ini");
        let schema = Schema::load(&paths).unwrap();
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            &paths.options_ini,
            "[client]\nskip_logos = no\n[custom]\nkeep = 1\n",
        )
        .unwrap();
        let mut settings = Settings::load(&paths, &schema).unwrap();
        assert_eq!(settings.options["skip_logos"], "0");
        assert_eq!(settings.port, 9400);
        settings.clients = 3;
        settings
            .options
            .insert("gather_respawn_time".into(), "0.1".into());
        settings.save(&paths, &schema).unwrap();
        let ini = IniDocument::load(&paths.options_ini).unwrap();
        assert_eq!(ini.get("custom", "keep"), Some("1"));
        assert_eq!(ini.get("server", "gather_respawn_time"), Some("0.1"));
        assert_eq!(ini.get("client", "skip_logos"), Some("0"));
        let server = darkblood_assets::ServerOptions::load_ini(&paths.options_ini);
        assert_eq!(server.number("gather_respawn_time", 1.0), 0.1);
        assert_eq!(server.gm_mode, settings.gm_enabled(&schema));
        for spec in &schema.specs {
            if schema.section(&spec.key) != "server" {
                continue;
            }
            let value = spec.value(&settings.options);
            match spec.kind {
                OptionKind::Toggle { .. } => {
                    assert_eq!(server.raw_bools.get(&spec.key), Some(&(value == "1")))
                }
                OptionKind::Number { .. } => assert_eq!(
                    server.raw_numbers.get(&spec.key),
                    Some(&value.parse::<f64>().unwrap())
                ),
                _ => panic!("unsupported server option"),
            }
        }
        let reloaded = Settings::load(&paths, &schema).unwrap();
        assert_eq!(reloaded.accounts(), ["OfflinePlayer", "Player2", "Player3"]);
        fs::remove_dir_all(dir).unwrap();
    }
}
