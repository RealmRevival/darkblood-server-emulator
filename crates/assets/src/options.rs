// SPDX-License-Identifier: AGPL-3.0-only
//! Server & client options loaded from `darkblood_options.ini` and `assets/launcher/options.json`.

use std::collections::HashMap;
use std::fs;
use std::path::Path;

/// Runtime values. Direct server startup keeps GM mode disabled unless explicitly enabled.
#[derive(Debug, Clone)]
pub struct ServerOptions {
    pub adult_content: bool,
    pub gm_mode: bool,
    pub wire_log: bool,
    pub exp_multiplier: f64,
    pub gold_multiplier: f64,
    pub drop_multiplier: f64,
    pub gp_multiplier: f64,
    pub raw_bools: HashMap<String, bool>,
    pub raw_numbers: HashMap<String, f64>,
}

impl Default for ServerOptions {
    fn default() -> Self {
        Self {
            adult_content: false,
            gm_mode: false,
            wire_log: true,
            exp_multiplier: 1.0,
            gold_multiplier: 1.0,
            drop_multiplier: 1.0,
            gp_multiplier: 1.0,
            raw_bools: HashMap::new(),
            raw_numbers: HashMap::new(),
        }
    }
}

impl ServerOptions {
    /// Load options from an INI file if present, falling back to defaults.
    /// A numeric launcher option (`options.json` key), or `default` when unset.
    pub fn number(&self, key: &str, default: f64) -> f64 {
        self.raw_numbers.get(key).copied().unwrap_or(default)
    }

    pub fn load_ini(path: impl AsRef<Path>) -> Self {
        let mut opts = Self::default();
        let Ok(text) = fs::read_to_string(path) else {
            return opts;
        };
        for raw_line in text.lines() {
            let line = raw_line.trim();
            if line.is_empty()
                || line.starts_with('#')
                || line.starts_with(';')
                || line.starts_with('[')
            {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim();
            let lower_val = val.to_ascii_lowercase();
            if matches!(lower_val.as_str(), "1" | "true" | "yes" | "on") {
                opts.raw_bools.insert(key.clone(), true);
            } else if matches!(lower_val.as_str(), "0" | "false" | "no" | "off") {
                opts.raw_bools.insert(key.clone(), false);
            }
            if let Ok(num) = val.parse::<f64>()
                && num.is_finite()
            {
                opts.raw_numbers.insert(key.clone(), num);
            }
            match key.as_str() {
                "adult_content" => opts.adult_content = parse_bool(val),
                "gm_mode" => opts.gm_mode = parse_bool(val),
                "wire_log" => opts.wire_log = parse_bool(val),
                "exp_multiplier" | "exp_rate" => {
                    if let Ok(n) = val.parse::<f64>()
                        && n.is_finite()
                    {
                        opts.exp_multiplier = n.max(0.0);
                    }
                }
                "gold_multiplier" | "gold_rate" => {
                    if let Ok(n) = val.parse::<f64>()
                        && n.is_finite()
                    {
                        opts.gold_multiplier = n.max(0.0);
                    }
                }
                "drop_multiplier" | "drop_rate" => {
                    if let Ok(n) = val.parse::<f64>()
                        && n.is_finite()
                    {
                        opts.drop_multiplier = n.max(0.0);
                    }
                }
                "gp_multiplier" | "gp_rate" => {
                    if let Ok(n) = val.parse::<f64>()
                        && n.is_finite()
                    {
                        opts.gp_multiplier = n.max(0.0);
                    }
                }
                _ => {}
            }
        }
        opts
    }
}

fn parse_bool(val: &str) -> bool {
    matches!(
        val.trim().to_ascii_lowercase().as_str(),
        "1" | "true" | "yes" | "on"
    )
}
