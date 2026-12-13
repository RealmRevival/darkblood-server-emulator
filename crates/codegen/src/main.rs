// SPDX-License-Identifier: AGPL-3.0-only
//! CLI entry point for `darkblood-codegen`.
//!
//! Usage:
//!   cargo run -p darkblood-codegen           # regenerate crates/protocol/src/messages/*.rs
//!   cargo run -p darkblood-codegen -- --check # exit 1 if any generated file is stale

mod parser;
mod routes;
mod rust_gen;

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process;

fn workspace_root() -> PathBuf {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    manifest_dir
        .parent()
        .and_then(Path::parent)
        .expect("crates/codegen is 2 levels below workspace root")
        .to_path_buf()
}

fn main() {
    let check_only = env::args().any(|a| a == "--check");
    let root = workspace_root();
    let schema_dir = root.join("schemas");
    let opcodes_path = root.join("assets/protocol/opcodes.tsv");
    let out_dir = root.join("crates/protocol/src/messages");

    let opcodes = parser::load_opcodes(&opcodes_path).unwrap_or_else(|e| {
        eprintln!("error: {e}");
        process::exit(1);
    });

    let mut schema_files: Vec<PathBuf> = fs::read_dir(&schema_dir)
        .unwrap_or_else(|e| {
            eprintln!("error reading {}: {e}", schema_dir.display());
            process::exit(1);
        })
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("jsch"))
        .collect();
    schema_files.sort();

    let mut messages = std::collections::BTreeMap::new();
    let mut domains = Vec::new();
    let mut stale = Vec::new();
    let mut total_structs = 0usize;
    let mut total_messages = 0usize;

    if !check_only {
        fs::create_dir_all(&out_dir).unwrap_or_else(|e| {
            eprintln!("error creating {}: {e}", out_dir.display());
            process::exit(1);
        });
    }

    for path in &schema_files {
        let schema = parser::parse_schema(path, &opcodes).unwrap_or_else(|e| {
            eprintln!("schema error: {e}");
            process::exit(1);
        });
        for message in &schema.structs {
            if let Some(id) = message.opcode {
                messages
                    .entry(message.name.clone())
                    .or_insert_with(std::collections::BTreeSet::new)
                    .insert(id);
            }
        }
        total_structs += schema.structs.len();
        total_messages += schema.structs.iter().filter(|s| s.opcode.is_some()).count();

        let rendered = rust_gen::generate_domain_rs(&schema);
        let dest = out_dir.join(format!("{}.rs", schema.domain));
        domains.push(schema.domain);

        if check_only {
            let existing = fs::read_to_string(&dest)
                .unwrap_or_default()
                .replace("\r\n", "\n");
            if existing != rendered {
                stale.push(dest);
            }
        } else {
            fs::write(&dest, rendered).unwrap_or_else(|e| {
                eprintln!("error writing {}: {e}", dest.display());
                process::exit(1);
            });
        }
    }

    let registry = routes::report(&root, &opcodes, messages).unwrap_or_else(|error| {
        eprintln!("invalid server routes: {error}");
        process::exit(1)
    });
    let path = root.join("docs/SERVER_ROUTES.md");
    if check_only {
        if fs::read_to_string(&path)
            .unwrap_or_default()
            .replace("\r\n", "\n")
            != registry
        {
            stale.push(path);
        }
    } else {
        fs::write(path, registry).expect("write route inventory");
    }
    domains.sort();
    let mod_rendered = rust_gen::generate_mod_rs(&domains);
    let mod_dest = out_dir.join("mod.rs");
    if check_only {
        let existing = fs::read_to_string(&mod_dest)
            .unwrap_or_default()
            .replace("\r\n", "\n");
        if existing != mod_rendered {
            stale.push(mod_dest);
        }
        if !stale.is_empty() {
            for p in &stale {
                eprintln!("stale: {}", p.display());
            }
            process::exit(1);
        }
        println!(
            "OK: {} domains, {} structs ({} messages) up to date.",
            domains.len(),
            total_structs,
            total_messages
        );
    } else {
        fs::write(&mod_dest, mod_rendered).unwrap_or_else(|e| {
            eprintln!("error writing {}: {e}", mod_dest.display());
            process::exit(1);
        });
        println!(
            "Generated {} domains, {} structs ({} messages) into {}",
            domains.len(),
            total_structs,
            total_messages,
            out_dir.display()
        );
    }
}
