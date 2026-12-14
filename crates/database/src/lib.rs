// SPDX-License-Identifier: AGPL-3.0-only
//! Dark Blood Online SQLite persistence layer (`rusqlite` bundled).

pub mod legacy;
pub mod mail;
pub mod models;
mod relational;

use std::fmt;
use std::fs;
use std::path::Path;

use parking_lot::Mutex;
use rusqlite::{Connection, OptionalExtension, params};

pub use legacy::ImportReport;
pub use mail::{Mail, NewMail};
pub use models::*;

#[derive(Debug)]
pub enum DbError {
    Sql(rusqlite::Error),
    Json(serde_json::Error),
    Io(std::io::Error),
    DuplicateName(String),
    NotFound(String),
    Import(String),
}

impl fmt::Display for DbError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Sql(e) => write!(f, "SQLite error: {e}"),
            Self::Json(e) => write!(f, "JSON serialization error: {e}"),
            Self::Io(e) => write!(f, "I/O error: {e}"),
            Self::DuplicateName(name) => write!(f, "duplicate name: {name}"),
            Self::NotFound(what) => write!(f, "not found: {what}"),
            Self::Import(why) => write!(f, "import failed: {why}"),
        }
    }
}

impl std::error::Error for DbError {}

impl From<rusqlite::Error> for DbError {
    fn from(e: rusqlite::Error) -> Self {
        Self::Sql(e)
    }
}

impl From<serde_json::Error> for DbError {
    fn from(e: serde_json::Error) -> Self {
        Self::Json(e)
    }
}

impl From<std::io::Error> for DbError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

/// Renames a Python store (and its WAL side files) out of the way, keeping it as a backup.
fn set_aside_python_store(path: &Path) -> Result<(), DbError> {
    for suffix in ["", "-wal", "-shm"] {
        let mut from = path.as_os_str().to_owned();
        from.push(suffix);
        let from = std::path::PathBuf::from(from);
        if !from.is_file() {
            continue;
        }
        let mut to = path.as_os_str().to_owned();
        to.push(format!(".python-legacy.bak{suffix}"));
        let to = std::path::PathBuf::from(to);
        let _ = fs::remove_file(&to);
        fs::rename(&from, &to)?;
    }
    Ok(())
}

/// Thread-safe SQLite database handle.
pub struct Database {
    conn: Mutex<Connection>,
}

impl Database {
    /// Open or create a SQLite database at `path` (enables WAL mode).
    ///
    /// A store written by the retired Python server (v0.7.0-alpha and earlier) has an
    /// incompatible layout: it is renamed to `<name>.python-legacy.bak` and a fresh database
    /// is created in its place. [`Database::import_python_store`] imports the backup.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, DbError> {
        let path = path.as_ref();
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }
        if path.is_file() && legacy::is_python_store(path)? {
            set_aside_python_store(path)?;
        }
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "foreign_keys", true)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "busy_timeout", 5000)?;
        let db = Self {
            conn: Mutex::new(conn),
        };
        db.init_schema()?;
        Ok(db)
    }

    /// Open an isolated in-memory SQLite database (for headless tests).
    pub fn open_in_memory() -> Result<Self, DbError> {
        let conn = Connection::open_in_memory()?;
        conn.pragma_update(None, "foreign_keys", true)?;
        let db = Self {
            conn: Mutex::new(conn),
        };
        db.init_schema()?;
        Ok(db)
    }

    fn init_schema(&self) -> Result<(), DbError> {
        let conn = self.conn.lock();
        conn.execute_batch(include_str!("../schema.sql"))?;
        Ok(())
    }

    // ---------------------------------------------------------------- Accounts

    pub fn ensure_account(&self, name: &str) -> Result<AccountRecord, DbError> {
        let mut conn = self.conn.lock();
        if let Some(uid) = conn
            .query_row(
                "SELECT uid FROM accounts WHERE name = ?1",
                params![name],
                |row| row.get::<_, i64>(0),
            )
            .optional()?
        {
            return relational::read_account(&conn, uid)?
                .ok_or_else(|| DbError::NotFound(format!("account {name}")));
        }

        let tx = conn.transaction()?;
        tx.execute("INSERT INTO accounts (name) VALUES (?1)", params![name])?;
        let uid = tx.last_insert_rowid();
        let acc = AccountRecord::new(uid, name.to_owned());
        relational::write_account(&tx, &acc)?;
        tx.commit()?;
        Ok(acc)
    }

    pub fn save_account(&self, acc: &AccountRecord) -> Result<(), DbError> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        relational::write_account(&tx, acc)?;
        tx.commit()?;
        Ok(())
    }

    pub fn list_accounts(&self) -> Result<Vec<AccountRecord>, DbError> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare("SELECT uid FROM accounts ORDER BY uid")?;
        let uids: Vec<i64> = stmt
            .query_map([], |row| row.get::<_, i64>(0))?
            .collect::<Result<_, _>>()?;
        let mut out = Vec::with_capacity(uids.len());
        for uid in uids {
            if let Some(acc) = relational::read_account(&conn, uid)? {
                out.push(acc);
            }
        }
        Ok(out)
    }

    // -------------------------------------------------------------- Characters

    /// Insert a prepared character under a unique (case-insensitive) name; assigns its id.
    pub fn create_character(&self, mut ch: CharacterRecord) -> Result<CharacterRecord, DbError> {
        self.ensure_account(&ch.account)?;
        let mut conn = self.conn.lock();
        let exists: Option<i64> = conn
            .query_row(
                "SELECT id FROM characters WHERE LOWER(name) = LOWER(?1)",
                params![ch.name],
                |r| r.get(0),
            )
            .optional()?;
        if exists.is_some() {
            return Err(DbError::DuplicateName(ch.name));
        }
        let tx = conn.transaction()?;
        ch.id = relational::insert_character(&tx, &ch)?;
        tx.commit()?;
        Ok(ch)
    }

    pub fn list_characters(&self, account: &str) -> Result<Vec<CharacterRecord>, DbError> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare("SELECT id FROM characters WHERE account = ?1 ORDER BY id")?;
        let ids: Vec<i64> = stmt
            .query_map(params![account], |r| r.get::<_, i64>(0))?
            .collect::<Result<_, _>>()?;
        let mut out = Vec::with_capacity(ids.len());
        for id in ids {
            if let Some(ch) = relational::read_character(&conn, id)? {
                out.push(ch);
            }
        }
        Ok(out)
    }

    pub fn all_characters(&self) -> Result<Vec<CharacterRecord>, DbError> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare("SELECT id FROM characters ORDER BY id")?;
        let ids: Vec<i64> = stmt
            .query_map([], |r| r.get::<_, i64>(0))?
            .collect::<Result<_, _>>()?;
        let mut out = Vec::with_capacity(ids.len());
        for id in ids {
            if let Some(ch) = relational::read_character(&conn, id)? {
                out.push(ch);
            }
        }
        Ok(out)
    }

    pub fn get_character(&self, id: i64) -> Result<Option<CharacterRecord>, DbError> {
        let conn = self.conn.lock();
        relational::read_character(&conn, id)
    }

    pub fn find_character_by_name(&self, name: &str) -> Result<Option<CharacterRecord>, DbError> {
        let conn = self.conn.lock();
        let id: Option<i64> = conn
            .query_row(
                "SELECT id FROM characters WHERE LOWER(name) = LOWER(?1)",
                params![name],
                |r| r.get(0),
            )
            .optional()?;
        match id {
            Some(id) => relational::read_character(&conn, id),
            None => Ok(None),
        }
    }

    pub fn save_character(&self, ch: &CharacterRecord) -> Result<(), DbError> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        relational::write_character(&tx, ch)?;
        tx.commit()?;
        Ok(())
    }

    /// Persist multiple characters in one atomic SQLite transaction (e.g. player trade or mail).
    pub fn save_characters_atomic(&self, chars: &[&CharacterRecord]) -> Result<(), DbError> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        for ch in chars {
            relational::write_character(&tx, ch)?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Save an account and one of its characters in one transaction (Premium inventory use).
    pub fn save_characters_with_account(
        &self,
        acc: &AccountRecord,
        ch: &CharacterRecord,
    ) -> Result<(), DbError> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        relational::write_account(&tx, acc)?;
        relational::write_character(&tx, ch)?;
        tx.commit()?;
        Ok(())
    }

    pub fn delete_character(&self, id: i64) -> Result<bool, DbError> {
        let conn = self.conn.lock();
        let affected = conn.execute("DELETE FROM characters WHERE id = ?1", params![id])?;
        Ok(affected > 0)
    }

    // ------------------------------------------------------------------ Guilds

    /// Insert a guild under a unique name (assigns its id); `None` when the name is taken.
    pub fn create_guild(&self, mut g: GuildRecord) -> Result<Option<GuildRecord>, DbError> {
        let mut conn = self.conn.lock();
        let exists: Option<i64> = conn
            .query_row(
                "SELECT id FROM guilds WHERE LOWER(name) = LOWER(?1)",
                params![g.name],
                |r| r.get(0),
            )
            .optional()?;
        if exists.is_some() {
            return Ok(None);
        }
        let tx = conn.transaction()?;
        g.id = relational::insert_guild(&tx, &g)?;
        tx.commit()?;
        Ok(Some(g))
    }

    pub fn guild_name_taken(&self, name: &str) -> Result<bool, DbError> {
        let conn = self.conn.lock();
        Ok(conn
            .query_row(
                "SELECT 1 FROM guilds WHERE LOWER(name) = LOWER(?1)",
                params![name],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
    }

    /// Save characters and a guild in one transaction.
    pub fn save_characters_with_guild(
        &self,
        chars: &[&CharacterRecord],
        g: &GuildRecord,
    ) -> Result<(), DbError> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        for ch in chars {
            relational::write_character(&tx, ch)?;
        }
        relational::write_guild(&tx, g)?;
        tx.commit()?;
        Ok(())
    }

    pub fn get_guild(&self, id: i64) -> Result<Option<GuildRecord>, DbError> {
        let conn = self.conn.lock();
        relational::read_guild(&conn, id)
    }

    pub fn save_guild(&self, g: &GuildRecord) -> Result<(), DbError> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        relational::write_guild(&tx, g)?;
        tx.commit()?;
        Ok(())
    }

    /// One guarded update per objective. A second capture cannot increment the counter.
    pub fn siege_objective(&self, castle: &str, guild: i64, action: &str) -> Result<bool, DbError> {
        let sql = match action {
            "start" => {
                "INSERT INTO castles(code,challenger) VALUES (?1,?2)
            ON CONFLICT(code) DO UPDATE SET challenger=?2, breached=0
            WHERE challenger IS NULL AND owner IS NOT ?2"
            }
            "breach" => {
                "UPDATE castles SET breached=1 WHERE code=?1 AND challenger=?2 AND breached=0"
            }
            "capture" => {
                "UPDATE castles SET owner=?2, challenger=NULL, breached=0,captures=captures+1
            WHERE code=?1 AND challenger=?2 AND breached=1"
            }
            "withdraw" => {
                "UPDATE castles SET challenger=NULL,breached=0 WHERE code=?1 AND challenger=?2"
            }
            _ => return Ok(false),
        };
        Ok(self.conn.lock().execute(sql, params![castle, guild])? == 1)
    }

    pub fn castle_owner(&self, castle: &str) -> Result<Option<(i64, i64)>, DbError> {
        Ok(self
            .conn
            .lock()
            .query_row(
                "SELECT owner,captures FROM castles WHERE code=?1 AND owner IS NOT NULL",
                params![castle],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?)
    }

    pub fn delete_guild(&self, id: i64) -> Result<bool, DbError> {
        let conn = self.conn.lock();
        let affected = conn.execute("DELETE FROM guilds WHERE id = ?1", params![id])?;
        Ok(affected > 0)
    }

    // ------------------------------------------------------------------ Broker

    pub fn add_broker_listing(
        &self,
        mut listing: BrokerListingRecord,
    ) -> Result<BrokerListingRecord, DbError> {
        let conn = self.conn.lock();
        listing.id = relational::insert_broker_listing(&conn, &listing)?;
        Ok(listing)
    }

    pub fn update_broker_listing(&self, listing: &BrokerListingRecord) -> Result<(), DbError> {
        let conn = self.conn.lock();
        relational::update_broker_listing(&conn, listing)
    }

    pub fn list_broker(&self) -> Result<Vec<BrokerListingRecord>, DbError> {
        let conn = self.conn.lock();
        relational::list_broker(&conn)
    }

    pub fn remove_broker_listing(&self, id: i64) -> Result<bool, DbError> {
        let conn = self.conn.lock();
        let affected = conn.execute("DELETE FROM broker_listings WHERE id = ?1", params![id])?;
        Ok(affected > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn account_character_guild_and_atomic_save_roundtrip() {
        let db = Database::open_in_memory().unwrap();
        let acc = db.ensure_account("OfflinePlayer").unwrap();
        assert_eq!(acc.uid, 1);

        let new = |name: &str, class: u8| {
            CharacterRecord::new(0, "OfflinePlayer".into(), name.into(), class)
        };
        let mut c1 = db.create_character(new("WarriorOne", 0)).unwrap();
        assert!(c1.id > 0);
        assert!(matches!(
            db.create_character(new("warriorone", 0)),
            Err(DbError::DuplicateName(_))
        ));
        let mut c2 = db.create_character(new("MageTwo", 3)).unwrap();

        c1.gold = 500;
        c2.gold = 1500;
        db.save_characters_atomic(&[&c1, &c2]).unwrap();
        assert_eq!(db.get_character(c1.id).unwrap().unwrap().gold, 500);
        assert_eq!(db.get_character(c2.id).unwrap().unwrap().gold, 1500);

        let g = GuildRecord {
            name: "IronClad".into(),
            master_id: c1.id,
            ..Default::default()
        };
        let g = db.create_guild(g.clone()).unwrap().unwrap();
        assert_eq!(db.get_guild(g.id).unwrap().unwrap().name, "IronClad");
        assert!(db.create_guild(g).unwrap().is_none(), "unique name");
        assert!(db.delete_character(c2.id).unwrap());
        assert_eq!(db.list_characters("OfflinePlayer").unwrap().len(), 1);
    }

    #[test]
    fn python_store_is_set_aside_and_replaced() {
        let dir = std::env::temp_dir().join(format!("darkblood-db-legacy-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("darkblood.db");
        {
            // The v0.7.0-alpha Python layout.
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE characters (id INTEGER PRIMARY KEY, account TEXT NOT NULL,
                     name TEXT NOT NULL, char_class INTEGER NOT NULL,
                     level INTEGER NOT NULL DEFAULT 1, data_json TEXT NOT NULL);
                 CREATE TABLE accounts (uid INTEGER PRIMARY KEY AUTOINCREMENT,
                     name TEXT NOT NULL UNIQUE, created REAL NOT NULL);
                 INSERT INTO characters VALUES (1, 'OfflinePlayer', 'Old', 0, 5, '{}');",
            )
            .unwrap();
        }
        let db = Database::open(&path).unwrap();
        db.ensure_account("OfflinePlayer").unwrap();
        assert!(db.list_characters("OfflinePlayer").unwrap().is_empty());
        assert!(dir.join("darkblood.db.python-legacy.bak").is_file());
        drop(db);
        // A Rust store is opened as is.
        let db = Database::open(&path).unwrap();
        db.ensure_account("OfflinePlayer").unwrap();
        drop(db);
        let _ = fs::remove_dir_all(&dir);
    }
}
