// SPDX-License-Identifier: AGPL-3.0-only

//! Inspect outer opcode matches in boolean domain routers, excluding nested decisions.
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fmt::Write,
    fs, io,
    path::Path,
};
use syn::{Expr, Item, Pat, ReturnType, Stmt, Type};

type Names = BTreeMap<String, BTreeSet<u32>>;
type Routes = BTreeMap<u32, (String, String)>;

fn patterns(pat: &Pat, out: &mut Vec<String>) -> io::Result<()> {
    match pat {
        Pat::Or(or) => {
            for case in &or.cases {
                patterns(case, out)?;
            }
        }
        Pat::Path(p) => {
            let mut segments = p.path.segments.iter().rev();
            if let Some(last) = segments.next()
                && last.ident == "OPCODE"
                && let Some(message) = segments.next()
            {
                out.push(message.ident.to_string());
            } else {
                return Err(io::Error::other("expected Message::OPCODE"));
            }
        }
        Pat::Ident(i) => out.push(i.ident.to_string()),
        Pat::Wild(_) => (),
        _ => return Err(io::Error::other("unsupported opcode pattern")),
    }
    Ok(())
}

fn inspect(file: &str, source: &str, names: &Names, routes: &mut Routes) -> io::Result<()> {
    let syntax = syn::parse_file(source).map_err(|e| io::Error::other(format!("{file}: {e}")))?;
    let lines: Vec<_> = source.lines().collect();
    for item in syntax.items {
        let Item::Fn(f) = item else { continue };
        let ReturnType::Type(_, ty) = &f.sig.output else {
            continue;
        };
        if !matches!(&**ty,Type::Path(p) if p.path.is_ident("bool")) {
            continue;
        }
        for stmt in &f.block.stmts {
            let Stmt::Expr(Expr::Match(m), _) = stmt else {
                continue;
            };
            if !matches!(&*m.expr,Expr::Path(p) if p.path.is_ident("opcode")) {
                continue;
            }
            for arm in &m.arms {
                let arrow = arm.fat_arrow_token.spans[0].start().line - 1;
                // rustfmt moves an inline comment inside the block onto its first line.
                let marker = lines[arrow]
                    .split_once("// coverage:")
                    .map(|(_, v)| v)
                    .or_else(|| {
                        if lines[arrow].trim_end().ends_with('{') {
                            lines.get(arrow + 1)?.trim().strip_prefix("// coverage:")
                        } else {
                            None
                        }
                    });
                let kind = match marker.map(str::trim) {
                    Some(v @ ("empty" | "partial" | "ignored")) => v,
                    Some(other) => {
                        return Err(io::Error::other(format!(
                            "{file}: unknown coverage {other}"
                        )));
                    }
                    None if matches!(&*arm.body,Expr::Block(b) if b.block.stmts.is_empty()) => {
                        "ignored"
                    }
                    None => "routed",
                };
                let mut keys = Vec::new();
                patterns(&arm.pat, &mut keys)?;
                for key in keys {
                    let id = names
                        .get(&key)
                        .filter(|ids| ids.len() == 1)
                        .and_then(|ids| ids.first())
                        .ok_or_else(|| {
                            io::Error::other(format!("{file}: unresolved or ambiguous {key}"))
                        })?;
                    if let Some((owner, _)) = routes.get(id) {
                        return Err(io::Error::other(format!(
                            "opcode {id} claimed by {owner} and {file}"
                        )));
                    }
                    routes.insert(*id, (file.to_owned(), kind.to_owned()));
                }
            }
        }
    }
    Ok(())
}

fn sources(dir: &Path, files: &mut BTreeMap<String, String>, root: &Path) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            sources(&path, files, root)?;
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            let name = path
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            files.insert(name, fs::read_to_string(&path)?);
        }
    }
    Ok(())
}

pub fn report(root: &Path, opcodes: &HashMap<u32, String>, mut names: Names) -> io::Result<String> {
    let mut files = BTreeMap::new();
    let dir = root.join("crates/server/src/handlers");
    sources(&dir, &mut files, &dir)?;
    // Named constants still present in handwritten routes are checked against the opcode map.
    for source in files.values() {
        for item in syn::parse_file(source).map_err(io::Error::other)?.items {
            if let Item::Const(c) = item
                && c.ident.to_string().starts_with("OPCODE_")
                && let Expr::Lit(l) = *c.expr
                && let syn::Lit::Int(i) = l.lit
            {
                names
                    .entry(c.ident.to_string())
                    .or_default()
                    .insert(i.base10_parse().map_err(io::Error::other)?);
            }
        }
    }
    let mut routes = Routes::new();
    for (name, src) in files {
        inspect(&name, &src, &names, &mut routes)?;
    }
    let mut out = String::from(
        "# Server request routes\n\nGenerated by darkblood-codegen. Outer opcode matches in boolean handlers are static evidence. Routed means a declared arm. Empty means a default reply. Partial marks known incomplete behavior. Ignored consumes the message without action. Reachability and client behavior require tests.\n\n",
    );
    for kind in ["routed", "partial", "empty", "ignored"] {
        writeln!(
            out,
            "- {kind}  {}",
            routes.values().filter(|(_, k)| k == kind).count()
        )
        .unwrap();
    }
    out.push_str("\n| Opcode | Client name | Status | Handler |\n| ---: | --- | --- | --- |\n");
    for (id, (file, kind)) in routes {
        let name = opcodes
            .get(&id)
            .ok_or_else(|| io::Error::other(format!("unknown opcode {id} in {file}")))?;
        writeln!(
            out,
            "| {id} | {name} | {kind} | [{file}](../crates/server/src/handlers/{file}) |"
        )
        .unwrap();
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_duplicates_and_marks_nested_choices_once() {
        let src = "fn route(opcode:u32)->bool {match opcode {A::OPCODE | B::OPCODE => { // coverage: partial\n match opcode { A::OPCODE=>{}, _=>{} } }, _=>return false } true}";
        let mut routes = Routes::new();
        let names = Names::from([
            ("A".into(), BTreeSet::from([1])),
            ("B".into(), BTreeSet::from([2])),
        ]);
        inspect("one", src, &names, &mut routes).unwrap();
        assert_eq!(routes.len(), 2);
        assert!(routes.values().all(|(_, v)| v == "partial"));
        assert!(inspect("two", src, &names, &mut routes).is_err());
        let mut formatted = Routes::new();
        inspect(
            "one",
            &src.replace("{ // coverage:", "{\n // coverage:"),
            &names,
            &mut formatted,
        )
        .unwrap();
        assert_eq!(routes, formatted);
    }
}
