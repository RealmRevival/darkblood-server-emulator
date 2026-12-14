// SPDX-License-Identifier: AGPL-3.0-only
//! One-time import of the retired Python server's store (v0.7.0-alpha and earlier).
//!
//! The Python server kept each character as a JSON document (`characters.data_json`), the
//! account-wide book in `account_data`, guilds in `guilds.data_json` and mail in `mailbox`.
//! Most character fields kept their names in the Rust records; the rest are mapped here.
//! Character, guild and mail ids are preserved, so friends, guild members and mail still
//! point at the right characters. Anything that cannot be converted is listed in the report
//! instead of being dropped silently.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use darkblood_protocol::hashing::jhash;
use rusqlite::{Connection, OpenFlags, params};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};

use crate::{
    AccountRecord, CharacterRecord, Database, DbError, GuildRecord, ItemRecord, MonsterCardRecord,
};

/// What an import wrote, and what it could not carry over.
#[derive(Debug, Default)]
pub struct ImportReport {
    pub accounts: usize,
    pub characters: usize,
    pub guilds: usize,
    pub mails: usize,
    /// Per-record problems (a field or item that did not convert).
    pub warnings: Vec<String>,
    /// Python fields with no Rust counterpart (unrecovered client fields, retired state).
    pub unmapped_fields: BTreeSet<String>,
}

/// Python fields that belong to the account in the Rust store.
const ACCOUNT_FIELDS: &[&str] = &[
    "cash",
    "cash_items",
    "depot_slots",
    "monster_cards",
    "monster_card_album",
    "monster_card_max_slots",
];

/// Python fields consumed by the explicit mapping below.
const MAPPED_FIELDS: &[&str] = &[
    "id",
    "name",
    "char_class",
    "body",
    "face",
    "hair",
    "extra",
    "quests_active",
    "quests_done",
    "quickslots",
    "dual_skill_sets",
    "mark_base_cnt",
    "mark_bonus_cnt",
    "bags",
    "bag_sell_enabled",
    "guild_uid",
    "main_spirit_item",
    "play_option",
    "friends",
    "friend_memos",
    "blocked_friends",
    "pets",
    "tamed_monsters",
    "items",
    "delete_time",
    "leave_penalty_count",
    "leave_penalty_started_at",
    "leave_penalty_step",
    "wipeout_penalty_count",
    "wipeout_penalty_started_at",
    "wipeout_penalty_step",
];

/// Whether `path` holds the Python server's store.
pub fn is_python_store(path: &Path) -> Result<bool, DbError> {
    let conn = Connection::open(path)?;
    let legacy = conn
        .prepare("SELECT 1 FROM pragma_table_info('characters') WHERE name = 'data_json'")?
        .exists([])?;
    Ok(legacy)
}

impl Database {
    /// Imports a Python store into this (character-free) database.
    pub fn import_python_store(&self, source: &Path) -> Result<ImportReport, DbError> {
        if !is_python_store(source)? {
            return Err(DbError::Import(format!(
                "{} is not a Python server database",
                source.display()
            )));
        }
        {
            let conn = self.conn.lock();
            let existing: i64 =
                conn.query_row("SELECT COUNT(*) FROM characters", [], |r| r.get(0))?;
            if existing > 0 {
                return Err(DbError::Import(format!(
                    "the target database already has {existing} character(s); \
                     move it aside so the import starts from an empty database"
                )));
            }
        }
        let src = Connection::open_with_flags(
            source,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        let mut report = ImportReport::default();
        let tables = table_names(&src)?;

        // Characters, in id order, with their names for friend lists.
        let mut py_chars: Vec<(String, i64, Map<String, Value>)> = Vec::new();
        {
            let mut stmt =
                src.prepare("SELECT account, id, data_json FROM characters ORDER BY id")?;
            let rows = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })?;
            for row in rows {
                let (account, id, data) = row?;
                match serde_json::from_str::<Value>(&data) {
                    Ok(Value::Object(map)) => py_chars.push((account, id, map)),
                    _ => report
                        .warnings
                        .push(format!("character {id}: unreadable record, skipped")),
                }
            }
        }
        let names: HashMap<i64, String> = py_chars
            .iter()
            .map(|(_, id, c)| (*id, str_of(c.get("name")).unwrap_or_default()))
            .collect();

        // Accounts: the Python accounts table, the account book, then character-held fields.
        let mut accounts: BTreeMap<String, AccountRecord> = BTreeMap::new();
        if tables.contains("accounts") {
            let mut stmt = src.prepare("SELECT name FROM accounts ORDER BY uid")?;
            for name in stmt.query_map([], |r| r.get::<_, String>(0))? {
                let name = name?;
                accounts
                    .entry(name.clone())
                    .or_insert_with(|| AccountRecord::new(0, name));
            }
        }
        if tables.contains("account_data") {
            let mut stmt = src.prepare("SELECT account, data_json FROM account_data")?;
            let rows =
                stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
            for row in rows {
                let (name, data) = row?;
                let acc = accounts
                    .entry(name.clone())
                    .or_insert_with(|| AccountRecord::new(0, name.clone()));
                if let Ok(Value::Object(book)) = serde_json::from_str::<Value>(&data) {
                    merge_account(acc, &book, &mut report);
                }
            }
        }
        for (account, _, ch) in &py_chars {
            let acc = accounts
                .entry(account.clone())
                .or_insert_with(|| AccountRecord::new(0, account.clone()));
            merge_account(acc, ch, &mut report);
        }

        let mut characters = Vec::new();
        for (account, id, ch) in &py_chars {
            characters.push(convert_character(account, *id, ch, &names, &mut report));
        }

        let mut guilds = Vec::new();
        if tables.contains("guilds") {
            let mut stmt = src.prepare("SELECT uid, data_json FROM guilds ORDER BY uid")?;
            let rows = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
            for row in rows {
                let (uid, data) = row?;
                let Ok(Value::Object(mut g)) = serde_json::from_str::<Value>(&data) else {
                    report
                        .warnings
                        .push(format!("guild {uid}: unreadable record, skipped"));
                    continue;
                };
                g.remove("uid");
                g.insert("id".into(), json!(uid));
                let label = format!("guild {uid}");
                guilds.push(build::<GuildRecord>(
                    GuildRecord {
                        id: uid,
                        ..GuildRecord::default()
                    },
                    g,
                    &label,
                    &mut report,
                ));
            }
        }

        let mut mails = Vec::new();
        if tables.contains("mailbox") {
            let mut stmt = src.prepare(
                "SELECT uid, recipient_char_id, sender_char_id, sender_name, post_type, title, \
                 content, gold, extra, is_read, has_item, can_return, remain_days, send_time, \
                 items_json, is_deleted FROM mailbox ORDER BY uid",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok((
                    [
                        r.get::<_, i64>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, i64>(2)?,
                    ],
                    r.get::<_, String>(3)?,
                    r.get::<_, i64>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, String>(6)?,
                    [
                        r.get::<_, i64>(7)?,
                        r.get::<_, i64>(8)?,
                        r.get::<_, i64>(9)?,
                        r.get::<_, i64>(10)?,
                        r.get::<_, i64>(11)?,
                        r.get::<_, i64>(12)?,
                        r.get::<_, i64>(13)?,
                    ],
                    r.get::<_, String>(14)?,
                    r.get::<_, i64>(15)?,
                ))
            })?;
            for row in rows {
                let (ids, sender_name, post_type, title, content, nums, items_json, deleted) = row?;
                let label = format!("mail {}", ids[0]);
                let items: Vec<ItemRecord> = match serde_json::from_str::<Value>(&items_json) {
                    Ok(Value::Array(list)) => list
                        .into_iter()
                        .enumerate()
                        .filter_map(|(n, item)| {
                            convert_item(item, &format!("{label} item {n}"), &mut report)
                        })
                        .collect(),
                    _ => Vec::new(),
                };
                mails.push((
                    ids,
                    sender_name,
                    post_type,
                    title,
                    content,
                    nums,
                    serde_json::to_string(&items)?,
                    deleted,
                ));
            }
        }

        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        for acc in accounts.values_mut() {
            let existing: Option<i64> = tx
                .query_row(
                    "SELECT uid FROM accounts WHERE name = ?1",
                    params![acc.name],
                    |r| r.get(0),
                )
                .ok();
            match existing {
                Some(uid) => {
                    acc.uid = uid;
                    crate::relational::write_account(&tx, acc)?;
                }
                None => {
                    tx.execute("INSERT INTO accounts (name) VALUES (?1)", params![acc.name])?;
                    acc.uid = tx.last_insert_rowid();
                    crate::relational::write_account(&tx, acc)?;
                }
            }
        }
        for ch in &characters {
            crate::relational::insert_character(&tx, ch)?;
        }
        for g in &guilds {
            crate::relational::insert_guild(&tx, g)?;
        }
        for (ids, sender_name, post_type, title, content, nums, items, deleted) in &mails {
            tx.execute(
                "INSERT INTO mailbox (uid, recipient_char_id, sender_char_id, sender_name, \
                 post_type, title, content, gold, extra, is_read, has_item, can_return, \
                 remain_days, send_time, items_json, is_deleted) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
                params![
                    ids[0],
                    ids[1],
                    ids[2],
                    sender_name,
                    post_type,
                    title,
                    content,
                    nums[0],
                    nums[1],
                    nums[2],
                    nums[3],
                    nums[4],
                    nums[5],
                    nums[6],
                    items,
                    deleted
                ],
            )?;
        }
        tx.commit()?;
        report.accounts = accounts.len();
        report.characters = characters.len();
        report.guilds = guilds.len();
        report.mails = mails.len();
        Ok(report)
    }
}

fn table_names(conn: &Connection) -> Result<BTreeSet<String>, DbError> {
    let mut stmt = conn.prepare("SELECT name FROM sqlite_master WHERE type = 'table'")?;
    let names = stmt
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<Result<_, _>>()?;
    Ok(names)
}

/// Copies account-wide fields (Python kept some per character) into `acc`.
fn merge_account(acc: &mut AccountRecord, src: &Map<String, Value>, report: &mut ImportReport) {
    if let Some(cash) = int_of(src.get("cash")) {
        acc.cash = acc.cash.max(cash);
    }
    if let Some(slots) = int_of(src.get("depot_slots")) {
        acc.depot_slots = acc
            .depot_slots
            .max(slots.clamp(0, i64::from(u16::MAX)) as u16);
    }
    if let Some(max) = int_of(src.get("monster_card_max_slots")) {
        acc.monster_card_max_slots = acc
            .monster_card_max_slots
            .max(max.clamp(0, i64::from(u16::MAX)) as u16);
    }
    for code in array_of(src.get("cash_items")).filter_map(|v| int_of(Some(v))) {
        let code = code as u32;
        if !acc.cash_items.contains(&code) {
            acc.cash_items.push(code);
        }
    }
    for code in array_of(src.get("monster_card_album")).filter_map(|v| str_of(Some(v))) {
        if !acc.monster_card_album.contains(&code) {
            acc.monster_card_album.push(code);
        }
    }
    for card in array_of(src.get("monster_cards")) {
        let (Some(uid), Some(code)) = (int_of(card.get("uid")), str_of(card.get("code"))) else {
            report.warnings.push(format!(
                "account {}: unreadable monster card skipped",
                acc.name
            ));
            continue;
        };
        if acc.monster_cards.iter().any(|c| c.uid == uid) {
            continue;
        }
        acc.monster_cards.push(MonsterCardRecord {
            uid,
            code,
            level: int_of(card.get("level")).unwrap_or(1).clamp(0, 255) as u8,
            owner_uid: int_of(card.get("owner_uid")).unwrap_or(0),
        });
    }
}

fn convert_character(
    account: &str,
    id: i64,
    py: &Map<String, Value>,
    names: &HashMap<i64, String>,
    report: &mut ImportReport,
) -> CharacterRecord {
    let name = str_of(py.get("name")).unwrap_or_else(|| format!("Character{id}"));
    let class = int_of(py.get("char_class")).unwrap_or(0).clamp(0, 255) as u8;
    let label = format!("character {id} ({name})");
    let mut base = CharacterRecord::new(id, account.to_owned(), name.clone(), class);
    // `CharacterRecord::new` gives a starter bag; a stored character keeps its own bags.
    if py.contains_key("bags") {
        base.bags.clear();
    }

    let mut out = Map::new();
    for (key, value) in py {
        if value.is_null() || MAPPED_FIELDS.contains(&key.as_str()) {
            continue;
        }
        if ACCOUNT_FIELDS.contains(&key.as_str()) {
            continue;
        }
        out.insert(key.clone(), value.clone());
    }

    let mut appearance = Map::new();
    if let Some(body) = py.get("body").filter(|v| v.is_array()) {
        appearance.insert("body_sliders".into(), body.clone());
    }
    for (from, to) in [("face", "face"), ("hair", "hair"), ("extra", "extra")] {
        if let Some(v) = int_of(py.get(from)) {
            appearance.insert(to.into(), json!(v as u32));
        }
    }
    if !appearance.is_empty() {
        let mut merged = serde_json::to_value(base.appearance).unwrap_or_default();
        if let Value::Object(m) = &mut merged {
            m.extend(appearance);
        }
        out.insert("appearance".into(), merged);
    }

    if let Some(Value::Object(active)) = py.get("quests_active") {
        let mut quests = Map::new();
        for (qid, q) in active {
            let Ok(quest_id) = qid.parse::<u32>() else {
                continue;
            };
            let mut q = q.as_object().cloned().unwrap_or_default();
            q.insert("quest_id".into(), json!(quest_id));
            q.entry("uid").or_insert(json!(0));
            q.entry("tracked").or_insert(json!(false));
            q.entry("counters").or_insert(json!([]));
            q.entry("start_time").or_insert(json!(0));
            quests.insert(qid.clone(), Value::Object(q));
        }
        out.insert("active_quests".into(), Value::Object(quests));
    }
    if let Some(done) = py.get("quests_done") {
        out.insert("completed_quests".into(), wrap_u32_array(done));
    }
    for key in ["guide_donelist", "guide_waitlist", "met_npcs"] {
        if let Some(v) = py.get(key).filter(|v| !v.is_null()) {
            out.insert(key.into(), wrap_u32_array(v));
        }
    }
    if let Some(slots) = py.get("quickslots") {
        out.insert("quickslots".into(), quickslots(slots));
    }
    if let Some(Value::Object(sets)) = py.get("dual_skill_sets") {
        let mut converted = Map::new();
        for (index, set) in sets {
            let mut set = set.as_object().cloned().unwrap_or_default();
            if let Some(slots) = set.get("quickslots").cloned() {
                set.insert("quickslots".into(), quickslots(&slots));
            }
            converted.insert(index.clone(), Value::Object(set));
        }
        out.insert("dual_skill_sets".into(), Value::Object(converted));
    }
    for (from, to) in [
        ("mark_base_cnt", "mark_base_count"),
        ("mark_bonus_cnt", "mark_bonus_count"),
        ("guild_uid", "guild_id"),
    ] {
        if let Some(v) = py.get(from).filter(|v| !v.is_null()) {
            out.insert(to.into(), v.clone());
        }
    }
    if let Some(v) = py.get("delete_time").and_then(|v| v.as_f64()) {
        out.insert("delete_time".into(), json!(v as i64));
    }
    if let Some(code) = str_of(py.get("main_spirit_item")).filter(|c| !c.is_empty()) {
        out.insert("main_spirit_stone_item_id".into(), json!(jhash(&code)));
    }
    if let Some(hex) = str_of(py.get("play_option")) {
        match decode_hex(&hex) {
            Some(bytes) => {
                out.insert("play_options".into(), json!(bytes));
            }
            None => report
                .warnings
                .push(format!("{label}: play_option is not hex, reset")),
        }
    }

    if let Some(Value::Array(bags)) = py.get("bags") {
        let enabled = py.get("bag_sell_enabled").and_then(Value::as_object);
        let converted: Vec<Value> = bags
            .iter()
            .filter_map(Value::as_object)
            .map(|bag| {
                let bag_id = int_of(bag.get("bag_id")).unwrap_or(0);
                json!({
                    "bag_id": bag_id,
                    "code": str_of(bag.get("code")).unwrap_or_default(),
                    "slot": int_of(bag.get("w2a")).unwrap_or(0xffff),
                    "b28": int_of(bag.get("b28")).unwrap_or(0),
                    "capacity": int_of(bag.get("b29")).unwrap_or(if bag.contains_key("code") { 5 } else { 0 }),
                    "name": str_of(bag.get("name")).unwrap_or_default(),
                    "sell_enabled": enabled
                        .and_then(|m| m.get(&bag_id.to_string()))
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                })
            })
            .collect();
        out.insert("bags".into(), Value::Array(converted));
    }

    let penalty = |kind: &str| {
        json!({
            "count": int_of(py.get(&format!("{kind}_penalty_count"))).unwrap_or(0),
            "started_at": py.get(&format!("{kind}_penalty_started_at")).and_then(Value::as_f64).unwrap_or(0.0),
            "step": int_of(py.get(&format!("{kind}_penalty_step"))).unwrap_or(0),
        })
    };
    if py.keys().any(|k| k.contains("_penalty_")) {
        out.insert(
            "penalties".into(),
            json!([penalty("leave"), penalty("wipeout")]),
        );
    }

    let memos = py.get("friend_memos").and_then(Value::as_object);
    let friends: Vec<Value> = array_of(py.get("friends"))
        .filter_map(|v| int_of(Some(v)))
        .map(|uid| {
            json!({
                "uid": uid,
                "name": names.get(&uid).cloned().unwrap_or_default(),
                "memo": memos.and_then(|m| str_of(m.get(&uid.to_string()))).unwrap_or_default(),
            })
        })
        .collect();
    out.insert("friends".into(), Value::Array(friends));
    let blocked: Vec<Value> = py
        .get("blocked_friends")
        .and_then(Value::as_object)
        .map(|m| {
            m.iter()
                .filter_map(|(uid, memo)| {
                    let uid = uid.parse::<i64>().ok()?;
                    Some(json!({
                        "uid": uid,
                        "name": names.get(&uid).cloned().unwrap_or_default(),
                        "memo": memo.as_str().unwrap_or_default(),
                    }))
                })
                .collect()
        })
        .unwrap_or_default();
    out.insert("blocked".into(), Value::Array(blocked));

    let summoned = int_of(py.get("summoned_pet"));
    let mut seen_pets = BTreeSet::new();
    let pets: Vec<Value> = array_of(py.get("pets"))
        .filter_map(Value::as_object)
        .filter_map(|pet| {
            let uid = int_of(pet.get("uid"))?;
            // Python could store a pet twice (summon/return race); keep the first.
            if !seen_pets.insert(uid) {
                report
                    .warnings
                    .push(format!("{label}: duplicate pet uid {uid} dropped"));
                return None;
            }
            Some(json!({
                "uid": uid,
                "pet_code": str_of(pet.get("code")).or_else(|| str_of(pet.get("pet_code"))).unwrap_or_default(),
                "name": str_of(pet.get("name")).unwrap_or_default(),
                "level": int_of(pet.get("level")).unwrap_or(1),
                "exp": int_of(pet.get("exp")).unwrap_or(0),
                "satiety": int_of(pet.get("satiety")).unwrap_or(100),
                "active": pet.get("active").and_then(Value::as_bool).unwrap_or(summoned == Some(uid)),
                "slot": int_of(pet.get("slot")).unwrap_or(-1),
                "skills": pet.get("skills").filter(|v| v.is_array()).cloned().unwrap_or(json!([])),
                "is_cash_food": pet.get("is_cash_food").and_then(Value::as_bool).unwrap_or(false),
            }))
        })
        .collect();
    out.insert("pets".into(), Value::Array(pets));

    let tamed: Vec<Value> = array_of(py.get("tamed_monsters"))
        .filter_map(|m| match m {
            Value::Object(m) => Some(json!([
                int_of(m.get("monster_id"))?,
                int_of(m.get("slot")).unwrap_or(0)
            ])),
            Value::Array(_) => Some(m.clone()),
            _ => None,
        })
        .collect();
    out.insert("tamed_monsters".into(), Value::Array(tamed));

    let mut items = Vec::new();
    for (n, item) in array_of(py.get("items")).enumerate() {
        let item_label = format!("{label} item {n}");
        if let Some(item) = convert_item(item.clone(), &item_label, report) {
            items.push(item);
        }
    }

    let mut record = build(base, out, &label, report);
    record.id = id;
    record.account = account.to_owned();
    record.name = name;
    record.char_class = class;
    record.items = items;
    if let Some(max_uid) = record.items.iter().map(|i| i.uid).max() {
        record.next_item_uid = record.next_item_uid.max(max_uid + 1);
    }

    let known = serde_json::to_value(&record)
        .ok()
        .and_then(|v| {
            v.as_object()
                .map(|m| m.keys().cloned().collect::<BTreeSet<_>>())
        })
        .unwrap_or_default();
    for key in py.keys() {
        let k = key.as_str();
        if !known.contains(k)
            && !MAPPED_FIELDS.contains(&k)
            && !ACCOUNT_FIELDS.contains(&k)
            && !matches!(k, "guide_donelist" | "guide_waitlist" | "met_npcs")
        {
            report.unmapped_fields.insert(key.clone());
        }
    }
    record
}

fn convert_item(item: Value, label: &str, report: &mut ImportReport) -> Option<ItemRecord> {
    let Value::Object(mut item) = item else {
        report
            .warnings
            .push(format!("{label}: not an object, dropped"));
        return None;
    };
    item.retain(|_, v| !v.is_null());
    let (Some(uid), Some(code)) = (int_of(item.get("uid")), str_of(item.get("code"))) else {
        report
            .warnings
            .push(format!("{label}: no uid/code, dropped"));
        return None;
    };
    let base = ItemRecord::new(
        uid,
        &code,
        int_of(item.get("container")).unwrap_or(-1),
        int_of(item.get("slot")).unwrap_or(0).clamp(0, 255) as u8,
        1,
    );
    let item_label = format!("{label} ({code})");
    Some(build(base, item, &item_label, report))
}

/// Overlays `fields` on `base`. A field that does not fit the Rust type is retried with
/// whole numbers, then left at its default and reported.
fn build<T: serde::Serialize + DeserializeOwned>(
    base: T,
    fields: Map<String, Value>,
    label: &str,
    report: &mut ImportReport,
) -> T {
    let Ok(Value::Object(mut merged)) = serde_json::to_value(&base) else {
        return base;
    };
    let pristine = merged.clone();
    for (key, value) in fields {
        let fits = |v: &Value| {
            let mut probe = pristine.clone();
            probe.insert(key.clone(), v.clone());
            serde_json::from_value::<T>(Value::Object(probe)).is_ok()
        };
        if !pristine.contains_key(&key) {
            continue;
        }
        if fits(&value) {
            merged.insert(key, value);
            continue;
        }
        let whole = whole_numbers(&value);
        if fits(&whole) {
            merged.insert(key, whole);
        } else {
            report.warnings.push(format!(
                "{label}: field `{key}` did not convert, reset to default"
            ));
        }
    }
    serde_json::from_value(Value::Object(merged)).unwrap_or(base)
}

/// Python wrote quickslots as `{"kind:slot": {type, slot, ref_id, ref_uid}}`.
fn quickslots(value: &Value) -> Value {
    let entries: Vec<&Value> = match value {
        Value::Object(m) => m.values().collect(),
        Value::Array(a) => a.iter().collect(),
        _ => Vec::new(),
    };
    Value::Array(
        entries
            .into_iter()
            .filter_map(|e| {
                let e = e.as_object()?;
                Some(json!({
                    "kind": int_of(e.get("type")).or_else(|| int_of(e.get("kind")))?,
                    "slot": int_of(e.get("slot"))?,
                    "ref_id": int_of(e.get("ref_id")).unwrap_or(-1),
                    "ref_uid": int_of(e.get("ref_uid")).unwrap_or(-1),
                }))
            })
            .collect(),
    )
}

/// Client hashes Python stored as signed 32-bit values, as unsigned.
fn wrap_u32_array(value: &Value) -> Value {
    Value::Array(
        array_of(Some(value))
            .filter_map(|v| int_of(Some(v)))
            .map(|n| json!((n as u64 & 0xffff_ffff) as u32))
            .collect(),
    )
}

/// `value` with every float truncated to an integer.
fn whole_numbers(value: &Value) -> Value {
    match value {
        Value::Number(n) if n.is_f64() => n.as_f64().map_or(Value::Null, |f| json!(f as i64)),
        Value::Array(a) => Value::Array(a.iter().map(whole_numbers).collect()),
        Value::Object(m) => Value::Object(
            m.iter()
                .map(|(k, v)| (k.clone(), whole_numbers(v)))
                .collect(),
        ),
        other => other.clone(),
    }
}

fn decode_hex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(text.get(i..i + 2)?, 16).ok())
        .collect()
}

fn int_of(value: Option<&Value>) -> Option<i64> {
    match value? {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
        Value::Bool(b) => Some(i64::from(*b)),
        Value::String(s) => s.parse().ok(),
        _ => None,
    }
}

fn str_of(value: Option<&Value>) -> Option<String> {
    value?.as_str().map(str::to_owned)
}

fn array_of(value: Option<&Value>) -> impl Iterator<Item = &Value> {
    value
        .and_then(Value::as_array)
        .map(|a| a.iter())
        .into_iter()
        .flatten()
}
