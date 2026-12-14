// SPDX-License-Identifier: AGPL-3.0-only
//! Relational SQLite read/write helpers for accounts, characters, guilds, and broker listings.

use std::collections::BTreeMap;

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::{
    AccountRecord, ActiveQuestRecord, BrokerListingRecord, CharacterRecord, DbError, FriendRecord,
    GuildHistoryRecord, GuildMemberRecord, GuildRecord, ItemRecord, MonsterCardRecord, PetRecord,
    RuneRoll,
};

#[derive(Default, Serialize, Deserialize)]
struct ItemExtra {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    rand_attrs: Vec<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    dyes: Option<BTreeMap<u8, (u16, u32, u32)>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mark: Option<RuneRoll>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    magic_slots: Option<u16>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    enchants: Vec<(u32, f32)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    zams: Vec<u32>,
}

fn encode_item_extra(item: &ItemRecord) -> Result<String, DbError> {
    let extra = ItemExtra {
        rand_attrs: item.rand_attrs.clone(),
        dyes: item.dyes.clone(),
        mark: item.mark.clone(),
        magic_slots: item.magic_slots,
        enchants: item.enchants.clone(),
        zams: item.zams.clone(),
    };
    Ok(serde_json::to_string(&extra)?)
}

#[allow(clippy::too_many_arguments)]
fn decode_item(
    uid: i64,
    code: String,
    container: i64,
    slot: i64,
    count: i64,
    durability: Option<f64>,
    upgrade: i64,
    quality: i64,
    extra_json: &str,
) -> Result<ItemRecord, DbError> {
    let extra: ItemExtra = serde_json::from_str(extra_json)?;
    Ok(ItemRecord {
        uid,
        code,
        container,
        slot: slot as u8,
        count: count as u16,
        durability: durability.map(|d| d as f32),
        upgrade: upgrade as u16,
        quality: quality as u16,
        rand_attrs: extra.rand_attrs,
        dyes: extra.dyes,
        mark: extra.mark,
        magic_slots: extra.magic_slots,
        enchants: extra.enchants,
        zams: extra.zams,
    })
}

// ------------------------------------------------------------------ Accounts

pub(crate) fn write_account(conn: &Connection, acc: &AccountRecord) -> Result<(), DbError> {
    conn.execute(
        "UPDATE accounts
         SET cash = ?1, depot_ar = ?2, depot_slots = ?3, monster_card_max_slots = ?4,
             cash_items_json = ?5, monster_card_album_json = ?6
         WHERE uid = ?7",
        params![
            acc.cash,
            acc.depot_ar,
            i64::from(acc.depot_slots),
            i64::from(acc.monster_card_max_slots),
            serde_json::to_string(&acc.cash_items)?,
            serde_json::to_string(&acc.monster_card_album)?,
            acc.uid,
        ],
    )?;

    conn.execute(
        "DELETE FROM account_depot_items WHERE account_uid = ?1",
        params![acc.uid],
    )?;
    {
        let mut stmt = conn.prepare_cached(
            "INSERT INTO account_depot_items
             (account_uid, uid, code, container, slot, count, durability, upgrade, quality, extra_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        )?;
        for item in &acc.depot_items {
            stmt.execute(params![
                acc.uid,
                item.uid,
                item.code,
                item.container,
                i64::from(item.slot),
                i64::from(item.count),
                item.durability.map(f64::from),
                i64::from(item.upgrade),
                i64::from(item.quality),
                encode_item_extra(item)?,
            ])?;
        }
    }

    conn.execute(
        "DELETE FROM account_monster_cards WHERE account_uid = ?1",
        params![acc.uid],
    )?;
    {
        let mut stmt = conn.prepare_cached(
            "INSERT INTO account_monster_cards (account_uid, uid, code, level, owner_uid)
             VALUES (?1, ?2, ?3, ?4, ?5)",
        )?;
        for card in &acc.monster_cards {
            stmt.execute(params![
                acc.uid,
                card.uid,
                card.code,
                i64::from(card.level),
                card.owner_uid,
            ])?;
        }
    }
    Ok(())
}

pub(crate) fn read_account(conn: &Connection, uid: i64) -> Result<Option<AccountRecord>, DbError> {
    let row = conn
        .query_row(
            "SELECT uid, name, cash, depot_ar, depot_slots, monster_card_max_slots,
                    cash_items_json, monster_card_album_json
             FROM accounts WHERE uid = ?1",
            params![uid],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, i64>(4)?,
                    r.get::<_, i64>(5)?,
                    r.get::<_, String>(6)?,
                    r.get::<_, String>(7)?,
                ))
            },
        )
        .optional()?;
    let Some((
        uid,
        name,
        cash,
        depot_ar,
        depot_slots,
        monster_card_max_slots,
        cash_items_json,
        album_json,
    )) = row
    else {
        return Ok(None);
    };

    let mut depot_items = Vec::new();
    {
        let mut stmt = conn.prepare_cached(
            "SELECT uid, code, container, slot, count, durability, upgrade, quality, extra_json
             FROM account_depot_items WHERE account_uid = ?1 ORDER BY slot, uid",
        )?;
        let rows = stmt.query_map(params![uid], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, Option<f64>>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, i64>(7)?,
                r.get::<_, String>(8)?,
            ))
        })?;
        for r in rows {
            let (i_uid, code, container, slot, count, dur, upg, qual, extra) = r?;
            depot_items.push(decode_item(
                i_uid, code, container, slot, count, dur, upg, qual, &extra,
            )?);
        }
    }

    let mut monster_cards = Vec::new();
    {
        let mut stmt = conn.prepare_cached(
            "SELECT uid, code, level, owner_uid
             FROM account_monster_cards WHERE account_uid = ?1 ORDER BY uid",
        )?;
        let rows = stmt.query_map(params![uid], |r| {
            Ok(MonsterCardRecord {
                uid: r.get(0)?,
                code: r.get(1)?,
                level: r.get::<_, i64>(2)? as u8,
                owner_uid: r.get(3)?,
            })
        })?;
        for r in rows {
            monster_cards.push(r?);
        }
    }

    Ok(Some(AccountRecord {
        uid,
        name,
        cash,
        depot_ar,
        depot_slots: depot_slots as u16,
        depot_items,
        cash_items: serde_json::from_str(&cash_items_json)?,
        monster_card_max_slots: monster_card_max_slots as u16,
        monster_cards,
        monster_card_album: serde_json::from_str(&album_json)?,
    }))
}

// ---------------------------------------------------------------- Characters

fn encode_character_state(ch: &CharacterRecord) -> Result<String, DbError> {
    let mut slim = ch.clone();
    slim.items.clear();
    slim.skills.clear();
    slim.active_quests.clear();
    slim.completed_quests.clear();
    slim.pets.clear();
    slim.friends.clear();
    slim.blocked.clear();
    Ok(serde_json::to_string(&slim)?)
}

pub(crate) fn insert_character(conn: &Connection, ch: &CharacterRecord) -> Result<i64, DbError> {
    let state_json = encode_character_state(ch)?;
    if ch.id > 0 {
        conn.execute(
            "INSERT INTO characters
             (id, account, name, char_class, level, exp, gold, gp, sp, total_ap,
              guild_id, delete_time, next_item_uid, state_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
            params![
                ch.id,
                ch.account,
                ch.name,
                i64::from(ch.char_class),
                i64::from(ch.level),
                ch.exp,
                ch.gold,
                i64::from(ch.gp),
                i64::from(ch.sp),
                i64::from(ch.total_ap),
                ch.guild_id,
                ch.delete_time,
                ch.next_item_uid,
                state_json,
            ],
        )?;
        write_character_children(conn, ch.id, ch)?;
        Ok(ch.id)
    } else {
        conn.execute(
            "INSERT INTO characters
             (account, name, char_class, level, exp, gold, gp, sp, total_ap,
              guild_id, delete_time, next_item_uid, state_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            params![
                ch.account,
                ch.name,
                i64::from(ch.char_class),
                i64::from(ch.level),
                ch.exp,
                ch.gold,
                i64::from(ch.gp),
                i64::from(ch.sp),
                i64::from(ch.total_ap),
                ch.guild_id,
                ch.delete_time,
                ch.next_item_uid,
                state_json,
            ],
        )?;
        let id = conn.last_insert_rowid();
        write_character_children(conn, id, ch)?;
        Ok(id)
    }
}

pub(crate) fn write_character(conn: &Connection, ch: &CharacterRecord) -> Result<(), DbError> {
    let state_json = encode_character_state(ch)?;
    conn.execute(
        "UPDATE characters
         SET name = ?1, char_class = ?2, level = ?3, exp = ?4, gold = ?5,
             gp = ?6, sp = ?7, total_ap = ?8, guild_id = ?9, delete_time = ?10,
             next_item_uid = ?11, state_json = ?12
         WHERE id = ?13",
        params![
            ch.name,
            i64::from(ch.char_class),
            i64::from(ch.level),
            ch.exp,
            ch.gold,
            i64::from(ch.gp),
            i64::from(ch.sp),
            i64::from(ch.total_ap),
            ch.guild_id,
            ch.delete_time,
            ch.next_item_uid,
            state_json,
            ch.id,
        ],
    )?;
    write_character_children(conn, ch.id, ch)
}

fn write_character_children(
    conn: &Connection,
    char_id: i64,
    ch: &CharacterRecord,
) -> Result<(), DbError> {
    conn.execute(
        "DELETE FROM character_items WHERE character_id = ?1",
        params![char_id],
    )?;
    {
        let mut stmt = conn.prepare_cached(
            "INSERT INTO character_items
             (character_id, uid, code, container, slot, count, durability, upgrade, quality, extra_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        )?;
        for item in &ch.items {
            stmt.execute(params![
                char_id,
                item.uid,
                item.code,
                item.container,
                i64::from(item.slot),
                i64::from(item.count),
                item.durability.map(f64::from),
                i64::from(item.upgrade),
                i64::from(item.quality),
                encode_item_extra(item)?,
            ])?;
        }
    }

    conn.execute(
        "DELETE FROM character_skills WHERE character_id = ?1",
        params![char_id],
    )?;
    {
        let mut stmt = conn.prepare_cached(
            "INSERT INTO character_skills (character_id, skill_id, level) VALUES (?1, ?2, ?3)",
        )?;
        for (&skill_id, &level) in &ch.skills {
            stmt.execute(params![char_id, i64::from(skill_id), i64::from(level)])?;
        }
    }

    conn.execute(
        "DELETE FROM character_active_quests WHERE character_id = ?1",
        params![char_id],
    )?;
    {
        let mut stmt = conn.prepare_cached(
            "INSERT INTO character_active_quests
             (character_id, quest_id, uid, tracked, counters_json, start_time)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        )?;
        for q in ch.active_quests.values() {
            stmt.execute(params![
                char_id,
                i64::from(q.quest_id),
                q.uid,
                i64::from(q.tracked),
                serde_json::to_string(&q.counters)?,
                q.start_time,
            ])?;
        }
    }

    conn.execute(
        "DELETE FROM character_completed_quests WHERE character_id = ?1",
        params![char_id],
    )?;
    {
        let mut stmt = conn.prepare_cached(
            "INSERT OR IGNORE INTO character_completed_quests (character_id, quest_id, ord)
             VALUES (?1, ?2, ?3)",
        )?;
        for (ord, &quest_id) in ch.completed_quests.iter().enumerate() {
            stmt.execute(params![char_id, i64::from(quest_id), ord as i64])?;
        }
    }

    conn.execute(
        "DELETE FROM character_pets WHERE character_id = ?1",
        params![char_id],
    )?;
    {
        let mut stmt = conn.prepare_cached(
            "INSERT INTO character_pets
             (character_id, uid, pet_code, name, level, exp, satiety, active, slot, skills_json, is_cash_food)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        )?;
        for p in &ch.pets {
            stmt.execute(params![
                char_id,
                p.uid,
                p.pet_code,
                p.name,
                i64::from(p.level),
                p.exp,
                i64::from(p.satiety),
                i64::from(p.active),
                i64::from(p.slot),
                serde_json::to_string(&p.skills)?,
                i64::from(p.is_cash_food),
            ])?;
        }
    }

    conn.execute(
        "DELETE FROM character_contacts WHERE character_id = ?1",
        params![char_id],
    )?;
    {
        let mut stmt = conn.prepare_cached(
            "INSERT OR REPLACE INTO character_contacts (character_id, kind, target_uid, name, memo)
             VALUES (?1, ?2, ?3, ?4, ?5)",
        )?;
        for f in &ch.friends {
            stmt.execute(params![char_id, "friend", f.uid, f.name, f.memo])?;
        }
        for b in &ch.blocked {
            stmt.execute(params![char_id, "block", b.uid, b.name, b.memo])?;
        }
    }
    Ok(())
}

pub(crate) fn read_character(
    conn: &Connection,
    id: i64,
) -> Result<Option<CharacterRecord>, DbError> {
    let row = conn
        .query_row(
            "SELECT id, account, name, char_class, level, exp, gold, gp, sp, total_ap,
                    guild_id, delete_time, next_item_uid, state_json
             FROM characters WHERE id = ?1",
            params![id],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, i64>(4)?,
                    r.get::<_, i64>(5)?,
                    r.get::<_, i64>(6)?,
                    r.get::<_, i64>(7)?,
                    r.get::<_, i64>(8)?,
                    r.get::<_, i64>(9)?,
                    r.get::<_, Option<i64>>(10)?,
                    r.get::<_, Option<i64>>(11)?,
                    r.get::<_, i64>(12)?,
                    r.get::<_, String>(13)?,
                ))
            },
        )
        .optional()?;
    let Some((
        id,
        account,
        name,
        char_class,
        level,
        exp,
        gold,
        gp,
        sp,
        total_ap,
        guild_id,
        delete_time,
        next_item_uid,
        state_json,
    )) = row
    else {
        return Ok(None);
    };

    let mut ch: CharacterRecord = serde_json::from_str(&state_json)?;
    ch.id = id;
    ch.account = account;
    ch.name = name;
    ch.char_class = char_class as u8;
    ch.level = level as u16;
    ch.exp = exp;
    ch.gold = gold;
    ch.gp = gp as i32;
    ch.sp = sp as i32;
    ch.total_ap = total_ap as i32;
    ch.guild_id = guild_id;
    ch.delete_time = delete_time;
    ch.next_item_uid = next_item_uid;

    ch.items.clear();
    {
        let mut stmt = conn.prepare_cached(
            "SELECT uid, code, container, slot, count, durability, upgrade, quality, extra_json
             FROM character_items WHERE character_id = ?1 ORDER BY container, slot, uid",
        )?;
        let rows = stmt.query_map(params![id], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, Option<f64>>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, i64>(7)?,
                r.get::<_, String>(8)?,
            ))
        })?;
        for r in rows {
            let (i_uid, code, container, slot, count, dur, upg, qual, extra) = r?;
            ch.items.push(decode_item(
                i_uid, code, container, slot, count, dur, upg, qual, &extra,
            )?);
        }
    }

    ch.skills.clear();
    {
        let mut stmt = conn.prepare_cached(
            "SELECT skill_id, level FROM character_skills WHERE character_id = ?1",
        )?;
        let rows = stmt.query_map(params![id], |r| {
            Ok((r.get::<_, i64>(0)? as u16, r.get::<_, i64>(1)? as u16))
        })?;
        for r in rows {
            let (skill_id, lvl) = r?;
            ch.skills.insert(skill_id, lvl);
        }
    }

    ch.active_quests.clear();
    {
        let mut stmt = conn.prepare_cached(
            "SELECT quest_id, uid, tracked, counters_json, start_time
             FROM character_active_quests WHERE character_id = ?1",
        )?;
        let rows = stmt.query_map(params![id], |r| {
            Ok((
                r.get::<_, i64>(0)? as u32,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)? != 0,
                r.get::<_, String>(3)?,
                r.get::<_, i64>(4)?,
            ))
        })?;
        for r in rows {
            let (quest_id, uid, tracked, counters_json, start_time) = r?;
            ch.active_quests.insert(
                quest_id,
                ActiveQuestRecord {
                    quest_id,
                    uid,
                    tracked,
                    counters: serde_json::from_str(&counters_json)?,
                    start_time,
                },
            );
        }
    }

    ch.completed_quests.clear();
    {
        let mut stmt = conn.prepare_cached(
            "SELECT quest_id FROM character_completed_quests
             WHERE character_id = ?1 ORDER BY ord, quest_id",
        )?;
        let rows = stmt.query_map(params![id], |r| Ok(r.get::<_, i64>(0)? as u32))?;
        for r in rows {
            ch.completed_quests.push(r?);
        }
    }

    ch.pets.clear();
    {
        let mut stmt = conn.prepare_cached(
            "SELECT uid, pet_code, name, level, exp, satiety, active, slot, skills_json, is_cash_food
             FROM character_pets WHERE character_id = ?1 ORDER BY uid",
        )?;
        let rows = stmt.query_map(params![id], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)? as u16,
                r.get::<_, i64>(4)?,
                r.get::<_, i64>(5)? as i32,
                r.get::<_, i64>(6)? != 0,
                r.get::<_, i64>(7)? as i16,
                r.get::<_, String>(8)?,
                r.get::<_, i64>(9)? != 0,
            ))
        })?;
        for r in rows {
            let (uid, pet_code, name, level, exp, satiety, active, slot, skills_json, is_cash_food) =
                r?;
            ch.pets.push(PetRecord {
                uid,
                pet_code,
                name,
                level,
                exp,
                satiety,
                active,
                slot,
                skills: serde_json::from_str(&skills_json)?,
                is_cash_food,
            });
        }
    }

    ch.friends.clear();
    ch.blocked.clear();
    {
        let mut stmt = conn.prepare_cached(
            "SELECT kind, target_uid, name, memo
             FROM character_contacts WHERE character_id = ?1 ORDER BY target_uid",
        )?;
        let rows = stmt.query_map(params![id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                FriendRecord {
                    uid: r.get(1)?,
                    name: r.get(2)?,
                    memo: r.get(3)?,
                },
            ))
        })?;
        for r in rows {
            let (kind, entry) = r?;
            if kind == "block" {
                ch.blocked.push(entry);
            } else {
                ch.friends.push(entry);
            }
        }
    }

    Ok(Some(ch))
}

// -------------------------------------------------------------------- Guilds

pub(crate) fn insert_guild(conn: &Connection, g: &GuildRecord) -> Result<i64, DbError> {
    let id = if g.id > 0 {
        conn.execute(
            "INSERT INTO guilds
             (id, name, master_id, siege_officer, level, money, notice, notice_time, created)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                g.id,
                g.name,
                g.master_id,
                g.siege_officer,
                i64::from(g.level),
                g.money,
                g.notice,
                g.notice_time,
                g.created,
            ],
        )?;
        g.id
    } else {
        conn.execute(
            "INSERT INTO guilds
             (name, master_id, siege_officer, level, money, notice, notice_time, created)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                g.name,
                g.master_id,
                g.siege_officer,
                i64::from(g.level),
                g.money,
                g.notice,
                g.notice_time,
                g.created,
            ],
        )?;
        conn.last_insert_rowid()
    };
    write_guild_children(conn, id, g)?;
    Ok(id)
}

pub(crate) fn write_guild(conn: &Connection, g: &GuildRecord) -> Result<(), DbError> {
    conn.execute(
        "UPDATE guilds
         SET name = ?1, master_id = ?2, siege_officer = ?3, level = ?4, money = ?5,
             notice = ?6, notice_time = ?7, created = ?8
         WHERE id = ?9",
        params![
            g.name,
            g.master_id,
            g.siege_officer,
            i64::from(g.level),
            g.money,
            g.notice,
            g.notice_time,
            g.created,
            g.id,
        ],
    )?;
    write_guild_children(conn, g.id, g)
}

fn write_guild_children(conn: &Connection, guild_id: i64, g: &GuildRecord) -> Result<(), DbError> {
    conn.execute(
        "DELETE FROM guild_members WHERE guild_id = ?1",
        params![guild_id],
    )?;
    {
        let mut stmt = conn.prepare_cached(
            "INSERT INTO guild_members (guild_id, character_id, grade, join_time, siege_team)
             VALUES (?1, ?2, ?3, ?4, ?5)",
        )?;
        for (&char_id, m) in &g.members {
            let team = g.siege_teams.get(&char_id).copied().map(i64::from);
            stmt.execute(params![
                guild_id,
                char_id,
                i64::from(m.grade),
                m.join_time,
                team,
            ])?;
        }
        // Preserve siege team entries for any character not yet in `members`.
        for (&char_id, &team) in &g.siege_teams {
            if !g.members.contains_key(&char_id) {
                stmt.execute(params![guild_id, char_id, 0_i64, 0_i64, i64::from(team)])?;
            }
        }
    }

    conn.execute(
        "DELETE FROM guild_history WHERE guild_id = ?1",
        params![guild_id],
    )?;
    {
        let mut stmt = conn.prepare_cached(
            "INSERT INTO guild_history
             (guild_id, seq, history_uid, history_type, actor_uid, target_uid, actor_name, timestamp)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        )?;
        for (seq, h) in g.history.iter().enumerate() {
            stmt.execute(params![
                guild_id,
                seq as i64,
                h.history_uid,
                i64::from(h.history_type),
                h.actor_uid,
                h.target_uid,
                h.actor_name,
                h.timestamp,
            ])?;
        }
    }
    Ok(())
}

pub(crate) fn read_guild(conn: &Connection, id: i64) -> Result<Option<GuildRecord>, DbError> {
    let row = conn
        .query_row(
            "SELECT id, name, master_id, siege_officer, level, money, notice, notice_time, created
             FROM guilds WHERE id = ?1",
            params![id],
            |r| {
                Ok(GuildRecord {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    master_id: r.get(2)?,
                    siege_officer: r.get(3)?,
                    siege_teams: BTreeMap::new(),
                    level: r.get::<_, i64>(4)? as u16,
                    money: r.get(5)?,
                    notice: r.get(6)?,
                    notice_time: r.get(7)?,
                    created: r.get(8)?,
                    members: BTreeMap::new(),
                    history: Vec::new(),
                })
            },
        )
        .optional()?;
    let Some(mut g) = row else {
        return Ok(None);
    };

    {
        let mut stmt = conn.prepare_cached(
            "SELECT character_id, grade, join_time, siege_team
             FROM guild_members WHERE guild_id = ?1",
        )?;
        let rows = stmt.query_map(params![id], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)? as u16,
                r.get::<_, i64>(2)?,
                r.get::<_, Option<i64>>(3)?,
            ))
        })?;
        for r in rows {
            let (char_id, grade, join_time, team) = r?;
            g.members
                .insert(char_id, GuildMemberRecord { grade, join_time });
            if let Some(t) = team {
                g.siege_teams.insert(char_id, t as i16);
            }
        }
    }

    {
        let mut stmt = conn.prepare_cached(
            "SELECT history_uid, history_type, actor_uid, target_uid, actor_name, timestamp
             FROM guild_history WHERE guild_id = ?1 ORDER BY seq",
        )?;
        let rows = stmt.query_map(params![id], |r| {
            Ok(GuildHistoryRecord {
                history_uid: r.get(0)?,
                history_type: r.get::<_, i64>(1)? as i16,
                actor_uid: r.get(2)?,
                target_uid: r.get(3)?,
                actor_name: r.get(4)?,
                timestamp: r.get(5)?,
            })
        })?;
        for r in rows {
            g.history.push(r?);
        }
    }
    Ok(Some(g))
}

// -------------------------------------------------------------------- Broker

pub(crate) fn insert_broker_listing(
    conn: &Connection,
    listing: &BrokerListingRecord,
) -> Result<i64, DbError> {
    conn.execute(
        "INSERT INTO broker_listings
         (seller_id, seller_name, price, created_at, period_hours,
          item_uid, item_code, item_container, item_slot, item_count,
          item_durability, item_upgrade, item_quality, item_extra_json)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
        params![
            listing.seller_id,
            listing.seller_name,
            listing.price,
            listing.created_at,
            listing.period_hours,
            listing.item.uid,
            listing.item.code,
            listing.item.container,
            i64::from(listing.item.slot),
            i64::from(listing.item.count),
            listing.item.durability.map(f64::from),
            i64::from(listing.item.upgrade),
            i64::from(listing.item.quality),
            encode_item_extra(&listing.item)?,
        ],
    )?;
    Ok(conn.last_insert_rowid())
}

pub(crate) fn update_broker_listing(
    conn: &Connection,
    listing: &BrokerListingRecord,
) -> Result<(), DbError> {
    conn.execute(
        "UPDATE broker_listings
         SET price = ?1, item_count = ?2, item_durability = ?3, item_upgrade = ?4,
             item_quality = ?5, item_extra_json = ?6
         WHERE id = ?7",
        params![
            listing.price,
            i64::from(listing.item.count),
            listing.item.durability.map(f64::from),
            i64::from(listing.item.upgrade),
            i64::from(listing.item.quality),
            encode_item_extra(&listing.item)?,
            listing.id,
        ],
    )?;
    Ok(())
}

pub(crate) fn list_broker(conn: &Connection) -> Result<Vec<BrokerListingRecord>, DbError> {
    let mut stmt = conn.prepare_cached(
        "SELECT id, seller_id, seller_name, price, created_at, period_hours,
                item_uid, item_code, item_container, item_slot, item_count,
                item_durability, item_upgrade, item_quality, item_extra_json
         FROM broker_listings ORDER BY id",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, i64>(3)?,
            r.get::<_, i64>(4)?,
            r.get::<_, i64>(5)?,
            r.get::<_, i64>(6)?,
            r.get::<_, String>(7)?,
            r.get::<_, i64>(8)?,
            r.get::<_, i64>(9)?,
            r.get::<_, i64>(10)?,
            r.get::<_, Option<f64>>(11)?,
            r.get::<_, i64>(12)?,
            r.get::<_, i64>(13)?,
            r.get::<_, String>(14)?,
        ))
    })?;
    let mut out = Vec::new();
    for r in rows {
        let (
            id,
            seller_id,
            seller_name,
            price,
            created_at,
            period_hours,
            item_uid,
            item_code,
            item_container,
            item_slot,
            item_count,
            item_durability,
            item_upgrade,
            item_quality,
            item_extra_json,
        ) = r?;
        let item = decode_item(
            item_uid,
            item_code,
            item_container,
            item_slot,
            item_count,
            item_durability,
            item_upgrade,
            item_quality,
            &item_extra_json,
        )?;
        out.push(BrokerListingRecord {
            id,
            seller_id,
            seller_name,
            price,
            item,
            created_at,
            period_hours,
        });
    }
    Ok(out)
}
