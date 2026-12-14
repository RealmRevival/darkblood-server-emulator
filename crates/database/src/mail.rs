// SPDX-License-Identifier: AGPL-3.0-only
//! Mailbox (post) persistence: one row per mail, shared by sender (outbox) and recipient (inbox).

use rusqlite::{OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};

use crate::{CharacterRecord, Database, DbError, ItemRecord};

/// Days a mail is kept; a saved mail is kept 90.
pub const MAIL_KEEP_DAYS: i32 = 30;
pub const MAIL_SAVED_DAYS: i32 = 90;

/// One mail row.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Mail {
    pub uid: i64,
    pub recipient_char_id: i64,
    pub sender_char_id: i64,
    pub sender_name: String,
    /// `0` player mail, `1` system, `2` returned.
    pub post_type: i32,
    pub title: String,
    pub content: String,
    pub gold: i64,
    pub extra: i64,
    pub is_read: bool,
    pub has_item: bool,
    pub can_return: bool,
    pub remain_days: i32,
    pub send_time: i64,
    pub items: Vec<ItemRecord>,
}

/// A mail to insert.
#[derive(Debug, Clone, Default)]
pub struct NewMail {
    pub sender_char_id: i64,
    pub sender_name: String,
    pub recipient_char_id: i64,
    pub title: String,
    pub content: String,
    pub gold: i64,
    pub extra: i64,
    pub items: Vec<ItemRecord>,
    pub post_type: i32,
}

const COLUMNS: &str = "uid, recipient_char_id, sender_char_id, sender_name, post_type, title, content, \
    gold, extra, is_read, has_item, can_return, remain_days, send_time, items_json";

fn from_row(r: &Row<'_>) -> rusqlite::Result<Mail> {
    let items_json: String = r.get(14)?;
    Ok(Mail {
        uid: r.get(0)?,
        recipient_char_id: r.get(1)?,
        sender_char_id: r.get(2)?,
        sender_name: r.get(3)?,
        post_type: r.get(4)?,
        title: r.get(5)?,
        content: r.get(6)?,
        gold: r.get(7)?,
        extra: r.get(8)?,
        is_read: r.get(9)?,
        has_item: r.get(10)?,
        can_return: r.get(11)?,
        remain_days: r.get(12)?,
        send_time: r.get(13)?,
        items: serde_json::from_str(&items_json).unwrap_or_default(),
    })
}

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

impl Database {
    fn mail_query(&self, filter: &str, char_id: i64) -> Result<Vec<Mail>, DbError> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(&format!(
            "SELECT {COLUMNS} FROM mailbox WHERE {filter} = ?1 AND is_deleted = 0 ORDER BY uid DESC"
        ))?;
        let rows = stmt.query_map(params![char_id], from_row)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn mail_inbox(&self, char_id: i64) -> Result<Vec<Mail>, DbError> {
        self.mail_query("recipient_char_id", char_id)
    }

    pub fn mail_outbox(&self, char_id: i64) -> Result<Vec<Mail>, DbError> {
        self.mail_query("sender_char_id", char_id)
    }

    /// Insert a mail; returns its uid. Mail from a character (`sender > 0`) can be returned.
    pub fn send_mail(&self, m: &NewMail) -> Result<i64, DbError> {
        let items = serde_json::to_string(&m.items)?;
        let has_item = !m.items.is_empty() || m.gold > 0;
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO mailbox (recipient_char_id, sender_char_id, sender_name, post_type, title, \
             content, gold, extra, is_read, has_item, can_return, remain_days, send_time, items_json, \
             is_deleted) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0, ?9, ?10, ?11, ?12, ?13, 0)",
            params![
                m.recipient_char_id,
                m.sender_char_id,
                m.sender_name,
                m.post_type,
                m.title,
                m.content,
                m.gold,
                m.extra,
                has_item,
                m.sender_char_id > 0,
                MAIL_KEEP_DAYS,
                unix_now(),
                items
            ],
        )?;
        Ok(conn.last_insert_rowid())
    }

    pub fn read_mail(&self, uid: i64) -> Result<bool, DbError> {
        Ok(self.conn.lock().execute(
            "UPDATE mailbox SET is_read = 1 WHERE uid = ?1",
            params![uid],
        )? > 0)
    }

    /// Keep a mail 90 days (and mark it read).
    pub fn save_mail(&self, uid: i64) -> Result<bool, DbError> {
        Ok(self.conn.lock().execute(
            "UPDATE mailbox SET remain_days = ?2, is_read = 1 WHERE uid = ?1 AND is_deleted = 0",
            params![uid, MAIL_SAVED_DAYS],
        )? > 0)
    }

    pub fn delete_mail(&self, uids: &[i64]) -> Result<(), DbError> {
        let conn = self.conn.lock();
        for uid in uids {
            conn.execute(
                "UPDATE mailbox SET is_deleted = 1 WHERE uid = ?1",
                params![uid],
            )?;
        }
        Ok(())
    }

    /// Take the attachments together: `None` when they do not fit in `available_slots`,
    /// `(0, [])` for a missing mail.
    pub fn claim_mail_append(
        &self,
        uid: i64,
        recipient: i64,
        available_slots: usize,
    ) -> Result<Option<(i64, Vec<ItemRecord>)>, DbError> {
        let conn = self.conn.lock();
        let row: Option<(i64, String)> = conn
            .query_row(
                "SELECT gold, items_json FROM mailbox WHERE uid = ?1 AND recipient_char_id = ?2 AND is_deleted = 0",
                params![uid, recipient],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((gold, items_json)) = row else {
            return Ok(Some((0, Vec::new())));
        };
        let items: Vec<ItemRecord> = serde_json::from_str(&items_json).unwrap_or_default();
        if items.len() > available_slots {
            return Ok(None);
        }
        conn.execute(
            "UPDATE mailbox SET gold = 0, items_json = '[]', has_item = 0 WHERE uid = ?1",
            params![uid],
        )?;
        Ok(Some((gold, items)))
    }

    /// Move a mail's AR to the recipient in one transaction; returns the amount (`None` when
    /// the mail is unavailable).
    pub fn claim_mail_gold(
        &self,
        uid: i64,
        ch: &mut CharacterRecord,
    ) -> Result<Option<i64>, DbError> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        let row: Option<(i64, String)> = tx
            .query_row(
                "SELECT gold, items_json FROM mailbox WHERE uid = ?1 AND recipient_char_id = ?2 AND is_deleted = 0",
                params![uid, ch.id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((gold, items_json)) = row else {
            return Ok(None);
        };
        if gold <= 0 {
            return Ok(Some(0));
        }
        let items: Vec<ItemRecord> = serde_json::from_str(&items_json).unwrap_or_default();
        let mut updated = ch.clone();
        updated.gold += gold;
        tx.execute(
            "UPDATE mailbox SET gold = 0, has_item = ?2 WHERE uid = ?1",
            params![uid, !items.is_empty()],
        )?;
        tx.execute(
            "UPDATE characters SET gold = ?1 WHERE id = ?2",
            params![updated.gold, ch.id],
        )?;
        tx.commit()?;
        *ch = updated;
        Ok(Some(gold))
    }

    /// Send a returnable mail back to its (existing) sender as a returned mail.
    pub fn return_mail(&self, uid: i64, recipient: i64) -> Result<bool, DbError> {
        let conn = self.conn.lock();
        let row: Option<(i64, i64)> = conn
            .query_row(
                "SELECT recipient_char_id, sender_char_id FROM mailbox WHERE uid = ?1 \
                 AND recipient_char_id = ?2 AND is_deleted = 0 AND can_return = 1 \
                 AND EXISTS (SELECT 1 FROM characters WHERE id = mailbox.sender_char_id)",
                params![uid, recipient],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((rec, snd)) = row else {
            return Ok(false);
        };
        conn.execute(
            "UPDATE mailbox SET recipient_char_id = ?1, sender_char_id = ?2, \
             sender_name = COALESCE((SELECT name FROM characters WHERE id = ?2), sender_name), \
             post_type = 2, can_return = 0, is_read = 0 WHERE uid = ?3",
            params![snd, rec, uid],
        )?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn send_claim_return_and_delete() {
        let db = Database::open_in_memory().unwrap();
        let a = db
            .create_character(CharacterRecord::new(0, "acc".into(), "Alice".into(), 0))
            .unwrap();
        let mut b = db
            .create_character(CharacterRecord::new(0, "acc".into(), "Bob".into(), 0))
            .unwrap();
        let uid = db
            .send_mail(&NewMail {
                sender_char_id: a.id,
                sender_name: a.name.clone(),
                recipient_char_id: b.id,
                title: "hi".into(),
                gold: 50,
                items: vec![ItemRecord::new(5, "Ihppa0001", 3, 0, 2)],
                ..Default::default()
            })
            .unwrap();
        assert_eq!(db.mail_inbox(b.id).unwrap().len(), 1);
        assert_eq!(db.mail_outbox(a.id).unwrap().len(), 1);
        assert_eq!(db.claim_mail_append(uid, b.id, 0).unwrap(), None);
        assert_eq!(db.claim_mail_gold(uid, &mut b).unwrap(), Some(50));
        assert_eq!(b.gold, 50);
        assert_eq!(db.get_character(b.id).unwrap().unwrap().gold, 50);
        let (gold, items) = db.claim_mail_append(uid, b.id, 5).unwrap().unwrap();
        assert_eq!((gold, items.len()), (0, 1));
        assert!(db.return_mail(uid, b.id).unwrap());
        assert_eq!(db.mail_inbox(a.id).unwrap()[0].post_type, 2);
        assert!(
            !db.return_mail(uid, a.id).unwrap(),
            "a returned mail cannot go back again"
        );
        db.delete_mail(&[uid]).unwrap();
        assert!(db.mail_inbox(a.id).unwrap().is_empty());
    }
}
