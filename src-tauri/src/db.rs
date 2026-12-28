//! SQLite storage: settings, clipboard history, shelf items and pinned apps.

use std::{
    path::Path,
    sync::{Mutex, MutexGuard},
    time::{SystemTime, UNIX_EPOCH},
};

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

use crate::{error::Result, settings::Settings};

/// Each entry upgrades the schema by one version. Only ever append.
const MIGRATIONS: &[&str] = &["
    CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
    CREATE TABLE clipboard (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        kind TEXT NOT NULL CHECK (kind IN ('text', 'image')),
        data BLOB NOT NULL,
        preview BLOB NOT NULL,
        length INTEGER NOT NULL,
        pinned INTEGER NOT NULL DEFAULT 0,
        used_at INTEGER NOT NULL
    );
    CREATE INDEX clipboard_order ON clipboard (pinned, used_at);
    CREATE TABLE shelf (path TEXT PRIMARY KEY, added_at INTEGER NOT NULL);
    CREATE TABLE pins (
        id TEXT PRIMARY KEY,
        kind TEXT NOT NULL CHECK (kind IN ('app', 'path')),
        name TEXT NOT NULL,
        position INTEGER NOT NULL
    );
", "
    CREATE TABLE secrets (key TEXT PRIMARY KEY, value BLOB NOT NULL);
"];

pub struct Db(Mutex<Connection>);

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Pin {
    pub id: String,
    pub kind: String,
    pub name: String,
}

/// A clipboard row. `data` and `preview` are encrypted by the caller.
pub struct ClipRow {
    pub id: i64,
    pub kind: String,
    pub preview: Vec<u8>,
    pub length: i64,
    pub pinned: bool,
    pub used_at: i64,
}

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

impl Db {
    pub fn open(path: &Path) -> Result<Self> {
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        // Overwrite deleted rows, so cleared clipboard entries do not linger on disk.
        conn.pragma_update(None, "secure_delete", "ON")?;
        Self::migrate(conn)
    }

    #[cfg(test)]
    pub fn in_memory() -> Self {
        Self::migrate(Connection::open_in_memory().unwrap()).unwrap()
    }

    fn migrate(mut conn: Connection) -> Result<Self> {
        let version: u32 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        for (index, sql) in MIGRATIONS.iter().enumerate().skip(version as usize) {
            let tx = conn.transaction()?;
            tx.execute_batch(sql)?;
            tx.pragma_update(None, "user_version", index as u32 + 1)?;
            tx.commit()?;
        }
        Ok(Self(Mutex::new(conn)))
    }

    fn conn(&self) -> MutexGuard<'_, Connection> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn load_settings(&self) -> Result<Settings> {
        let json: Option<String> = self
            .conn()
            .query_row("SELECT value FROM settings WHERE key = 'app'", [], |r| r.get(0))
            .optional()?;
        let settings = match json {
            // Settings from a damaged row are not worth refusing to start for.
            Some(json) => serde_json::from_str(&json).unwrap_or_else(|e| {
                log::warn!("stored settings were unreadable, using defaults: {e}");
                Settings::default()
            }),
            None => Settings::default(),
        };
        Ok(settings.normalized())
    }

    pub fn save_settings(&self, settings: &Settings) -> Result<()> {
        self.conn().execute(
            "INSERT INTO settings (key, value) VALUES ('app', ?1)
             ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            [serde_json::to_string(settings)?],
        )?;
        Ok(())
    }

    /// A stored value that the caller has encrypted.
    pub fn secret(&self, key: &str) -> Result<Option<Vec<u8>>> {
        Ok(self
            .conn()
            .query_row("SELECT value FROM secrets WHERE key = ?1", [key], |r| r.get(0))
            .optional()?)
    }

    /// Stores an encrypted value, or removes it.
    pub fn set_secret(&self, key: &str, value: Option<&[u8]>) -> Result<()> {
        match value {
            Some(value) => self.conn().execute(
                "INSERT INTO secrets (key, value) VALUES (?1, ?2)
                 ON CONFLICT (key) DO UPDATE SET value = excluded.value",
                params![key, value],
            )?,
            None => self.conn().execute("DELETE FROM secrets WHERE key = ?1", [key])?,
        };
        Ok(())
    }

    pub fn clip_insert(&self, kind: &str, data: &[u8], preview: &[u8], length: i64) -> Result<i64> {
        let conn = self.conn();
        conn.execute(
            "INSERT INTO clipboard (kind, data, preview, length, used_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![kind, data, preview, length, now_ms()],
        )?;
        Ok(conn.last_insert_rowid())
    }

    pub fn clip_touch(&self, id: i64) -> Result<()> {
        self.conn()
            .execute("UPDATE clipboard SET used_at = ?2 WHERE id = ?1", params![id, now_ms()])?;
        Ok(())
    }

    /// Drops the oldest unpinned rows past `limit` and returns the ids that went.
    pub fn clip_prune(&self, limit: u32) -> Result<Vec<i64>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "DELETE FROM clipboard WHERE pinned = 0 AND id NOT IN
                (SELECT id FROM clipboard WHERE pinned = 0 ORDER BY used_at DESC, id DESC LIMIT ?1)
             RETURNING id",
        )?;
        let ids = stmt.query_map([limit], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        Ok(ids)
    }

    pub fn clip_list(&self) -> Result<Vec<ClipRow>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT id, kind, preview, length, pinned, used_at FROM clipboard
             ORDER BY pinned DESC, used_at DESC, id DESC",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok(ClipRow {
                    id: r.get(0)?,
                    kind: r.get(1)?,
                    preview: r.get(2)?,
                    length: r.get(3)?,
                    pinned: r.get(4)?,
                    used_at: r.get(5)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }

    pub fn clip_ids(&self) -> Result<Vec<i64>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT id FROM clipboard")?;
        let ids = stmt.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        Ok(ids)
    }

    /// The kind and encrypted content of one entry.
    pub fn clip_data(&self, id: i64) -> Result<Option<(String, Vec<u8>)>> {
        Ok(self
            .conn()
            .query_row("SELECT kind, data FROM clipboard WHERE id = ?1", [id], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .optional()?)
    }

    pub fn clip_pin(&self, id: i64, pinned: bool) -> Result<()> {
        self.conn()
            .execute("UPDATE clipboard SET pinned = ?2 WHERE id = ?1", params![id, pinned])?;
        Ok(())
    }

    pub fn clip_delete(&self, id: i64) -> Result<()> {
        self.conn().execute("DELETE FROM clipboard WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn shelf_add(&self, paths: &[String]) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        for path in paths {
            tx.execute(
                "INSERT INTO shelf (path, added_at) VALUES (?1, ?2) ON CONFLICT (path) DO NOTHING",
                params![path, now_ms()],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn shelf_list(&self) -> Result<Vec<String>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT path FROM shelf ORDER BY added_at DESC, rowid DESC")?;
        let paths = stmt.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        Ok(paths)
    }

    pub fn shelf_remove(&self, path: &str) -> Result<()> {
        self.conn().execute("DELETE FROM shelf WHERE path = ?1", [path])?;
        Ok(())
    }

    pub fn shelf_clear(&self) -> Result<()> {
        self.conn().execute("DELETE FROM shelf", [])?;
        Ok(())
    }

    pub fn pin_list(&self) -> Result<Vec<Pin>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT id, kind, name FROM pins ORDER BY position")?;
        let pins = stmt
            .query_map([], |r| Ok(Pin { id: r.get(0)?, kind: r.get(1)?, name: r.get(2)? }))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(pins)
    }

    pub fn pin_add(&self, pin: &Pin) -> Result<()> {
        self.conn().execute(
            "INSERT INTO pins (id, kind, name, position)
             VALUES (?1, ?2, ?3, (SELECT COALESCE(MAX(position), 0) + 1 FROM pins))
             ON CONFLICT (id) DO NOTHING",
            params![pin.id, pin.kind, pin.name],
        )?;
        Ok(())
    }

    pub fn pin_remove(&self, id: &str) -> Result<()> {
        self.conn().execute("DELETE FROM pins WHERE id = ?1", [id])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_survive_a_round_trip() {
        let db = Db::in_memory();
        assert_eq!(db.load_settings().unwrap(), Settings::default());
        let changed = Settings { clipboard_limit: 25, ..Settings::default() };
        db.save_settings(&changed).unwrap();
        assert_eq!(db.load_settings().unwrap(), changed);
    }

    #[test]
    fn secrets_can_be_replaced_and_removed() {
        let db = Db::in_memory();
        db.set_secret("a", Some(b"one")).unwrap();
        db.set_secret("a", Some(b"two")).unwrap();
        assert_eq!(db.secret("a").unwrap().as_deref(), Some(b"two".as_slice()));
        db.set_secret("a", None).unwrap();
        assert_eq!(db.secret("a").unwrap(), None);
    }

    #[test]
    fn damaged_settings_fall_back_to_defaults() {
        let db = Db::in_memory();
        db.conn().execute("INSERT INTO settings VALUES ('app', 'not json')", []).unwrap();
        assert_eq!(db.load_settings().unwrap(), Settings::default());
    }

    #[test]
    fn pruning_keeps_pinned_and_newest() {
        let db = Db::in_memory();
        let ids: Vec<i64> = (0..5).map(|_| db.clip_insert("text", b"x", b"x", 1).unwrap()).collect();
        db.clip_pin(ids[0], true).unwrap();
        let mut gone = db.clip_prune(2).unwrap();
        gone.sort();
        assert_eq!(gone, vec![ids[1], ids[2]]);
        let left: Vec<i64> = db.clip_list().unwrap().iter().map(|r| r.id).collect();
        assert_eq!(left, vec![ids[0], ids[4], ids[3]]);
    }

    #[test]
    fn shelf_ignores_duplicates_and_pins_keep_order() {
        let db = Db::in_memory();
        db.shelf_add(&["C:\\a".into(), "C:\\a".into(), "C:\\b".into()]).unwrap();
        assert_eq!(db.shelf_list().unwrap().len(), 2);
        for id in ["z", "a", "m"] {
            db.pin_add(&Pin { id: id.into(), kind: "app".into(), name: id.into() }).unwrap();
        }
        db.pin_remove("a").unwrap();
        let order: Vec<String> = db.pin_list().unwrap().into_iter().map(|p| p.id).collect();
        assert_eq!(order, ["z", "m"]);
    }
}
