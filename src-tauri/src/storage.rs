//! The window's persistent storage: namespaced key/value state, prompt drafts and their blobs.
//! Same tables as upstream's `desktop.sqlite` (read `main/storage/schema.ts`), without the plugin
//! table, write-behind batching or blob GC (known differences, see docs/DECISIONS.md).
use rusqlite::{params, Connection, OptionalExtension};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Mutex;

pub type Result<T> = std::result::Result<T, rusqlite::Error>;

// Every blob id a document references: image parts `{ blob: { id } }` and text chunk lists
// `{ blob: { kind: "text", ids: [...] } }`. Identical to upstream drafts.ts.
const REFERENCED: &str = "
  SELECT json_extract(node.value, '$.id') AS id
  FROM json_tree(?1) AS node
  WHERE node.key = 'blob' AND node.type = 'object' AND json_type(node.value, '$.id') = 'text'
  UNION
  SELECT chunk.value AS id
  FROM json_tree(?1) AS node, json_each(node.value, '$.ids') AS chunk
  WHERE node.key = 'blob' AND node.type = 'object' AND json_type(node.value, '$.ids') = 'array'";

pub struct Store {
    conn: Mutex<Connection>,
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

impl Store {
    pub fn open(path: &Path) -> Result<Store> {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        Store::init(conn)
    }

    pub fn open_in_memory() -> Result<Store> {
        Store::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Store> {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS state (
                name TEXT NOT NULL, key TEXT NOT NULL, value TEXT NOT NULL, updated_at INTEGER NOT NULL,
                PRIMARY KEY (name, key));
             CREATE TABLE IF NOT EXISTS document (key TEXT PRIMARY KEY NOT NULL, value TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS blob (
                id TEXT PRIMARY KEY NOT NULL, data BLOB NOT NULL, touched_at INTEGER NOT NULL DEFAULT 0);
             CREATE TABLE IF NOT EXISTS meta (name TEXT PRIMARY KEY NOT NULL, revision INTEGER NOT NULL);",
        )?;
        Ok(Store { conn: Mutex::new(conn) })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub fn items(&self, name: &str) -> Result<(BTreeMap<String, String>, u64)> {
        let conn = self.lock();
        let mut stmt = conn.prepare("SELECT key, value FROM state WHERE name = ?1")?;
        let items = stmt
            .query_map(params![name], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            .collect::<Result<BTreeMap<_, _>>>()?;
        let revision = revision_of(&conn, name)?;
        Ok((items, revision))
    }

    pub fn update(&self, name: &str, insert: &BTreeMap<String, String>, remove: &[String]) -> Result<u64> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let at = now_ms();
        for key in remove {
            tx.execute("DELETE FROM state WHERE name = ?1 AND key = ?2", params![name, key])?;
        }
        for (key, value) in insert {
            tx.execute(
                "INSERT INTO state (name, key, value, updated_at) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(name, key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
                params![name, key, value, at],
            )?;
        }
        let revision = bump(&tx, name)?;
        tx.commit()?;
        Ok(revision)
    }

    pub fn clear(&self, name: &str) -> Result<u64> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        tx.execute("DELETE FROM state WHERE name = ?1", params![name])?;
        let revision = bump(&tx, name)?;
        tx.commit()?;
        Ok(revision)
    }

    pub fn doc_get(&self, key: &str) -> Result<Option<String>> {
        self.lock()
            .query_row("SELECT value FROM document WHERE key = ?1", params![key], |r| r.get(0))
            .optional()
    }

    /// Returns the referenced blob ids this store does not hold. A `strict` write is refused
    /// (nothing written) while any are missing, so the stored document never dangles.
    pub fn doc_set(&self, key: &str, value: &str, strict: bool) -> Result<Vec<String>> {
        let mut conn = self.lock();
        let valid: bool = conn.query_row("SELECT json_valid(?1)", params![value], |r| r.get(0))?;
        let missing = if valid {
            let sql = format!("SELECT ref.id FROM ({REFERENCED}) AS ref WHERE ref.id NOT IN (SELECT id FROM blob)");
            let mut stmt = conn.prepare(&sql)?;
            let rows = stmt.query_map(params![value], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>>>()?;
            rows
        } else {
            Vec::new()
        };
        if strict && !missing.is_empty() {
            return Ok(missing);
        }
        let tx = conn.transaction()?;
        tx.execute(
            "INSERT INTO document (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        if valid {
            let sql = format!("UPDATE blob SET touched_at = ?2 WHERE id IN ({REFERENCED})");
            tx.execute(&sql, params![value, now_ms()])?;
        }
        tx.commit()?;
        Ok(missing)
    }

    pub fn doc_delete(&self, key: &str) -> Result<()> {
        self.lock().execute("DELETE FROM document WHERE key = ?1", params![key])?;
        Ok(())
    }

    /// The id is the hex SHA-256 of the bytes, as upstream's `putBlob`.
    pub fn blob_put(&self, bytes: &[u8]) -> Result<String> {
        let id = hex::encode(Sha256::digest(bytes));
        self.lock().execute(
            "INSERT INTO blob (id, data, touched_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(id) DO UPDATE SET touched_at = excluded.touched_at",
            params![id, bytes, now_ms()],
        )?;
        Ok(id)
    }

    pub fn blob_get(&self, id: &str) -> Result<Option<Vec<u8>>> {
        self.lock()
            .query_row("SELECT data FROM blob WHERE id = ?1", params![id], |r| r.get(0))
            .optional()
    }
}

fn revision_of(conn: &Connection, name: &str) -> Result<u64> {
    Ok(conn
        .query_row("SELECT revision FROM meta WHERE name = ?1", params![name], |r| r.get::<_, i64>(0))
        .optional()?
        .unwrap_or(0) as u64)
}

fn bump(tx: &rusqlite::Transaction<'_>, name: &str) -> Result<u64> {
    tx.execute(
        "INSERT INTO meta (name, revision) VALUES (?1, 1) ON CONFLICT(name) DO UPDATE SET revision = revision + 1",
        params![name],
    )?;
    revision_of(tx, name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn cold_start_is_empty_at_revision_zero() {
        let s = Store::open_in_memory().unwrap();
        let (items, rev) = s.items("opencode.global.dat").unwrap();
        assert!(items.is_empty());
        assert_eq!(rev, 0);
    }

    #[test]
    fn update_remove_clear_and_strictly_increasing_revisions() {
        let s = Store::open_in_memory().unwrap();
        let r1 = s.update("n", &map(&[("a", "1"), ("b", "2")]), &[]).unwrap();
        let (items, rev) = s.items("n").unwrap();
        assert_eq!(items, map(&[("a", "1"), ("b", "2")]));
        assert_eq!(rev, r1);
        let r2 = s.update("n", &map(&[("a", "9")]), &["b".to_string()]).unwrap();
        assert!(r2 > r1);
        assert_eq!(s.items("n").unwrap().0, map(&[("a", "9")]));
        let r3 = s.clear("n").unwrap();
        assert!(r3 > r2);
        assert!(s.items("n").unwrap().0.is_empty());
        // another namespace is untouched
        s.update("other", &map(&[("x", "y")]), &[]).unwrap();
        s.clear("n").unwrap();
        assert_eq!(s.items("other").unwrap().0, map(&[("x", "y")]));
    }

    #[test]
    fn blob_round_trip_uses_the_sha256_id() {
        let s = Store::open_in_memory().unwrap();
        let id = s.blob_put(b"hello").unwrap();
        assert_eq!(id, "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824");
        assert_eq!(s.blob_get(&id).unwrap().as_deref(), Some(&b"hello"[..]));
        assert_eq!(s.blob_get("nope").unwrap(), None);
    }

    #[test]
    fn strict_draft_with_a_missing_blob_is_refused_and_non_strict_reports_it() {
        let s = Store::open_in_memory().unwrap();
        let doc = r#"{"parts":[{"blob":{"id":"missing-1"}},{"blob":{"kind":"text","ids":["missing-2"]}}]}"#;
        let missing = s.doc_set("k", doc, true).unwrap();
        assert_eq!(missing.len(), 2);
        assert_eq!(s.doc_get("k").unwrap(), None, "a strict write with missing blobs must not write");
        let missing = s.doc_set("k", doc, false).unwrap();
        assert_eq!(missing.len(), 2);
        assert_eq!(s.doc_get("k").unwrap().as_deref(), Some(doc));
    }

    #[test]
    fn strict_draft_succeeds_once_blobs_are_present() {
        let s = Store::open_in_memory().unwrap();
        let id = s.blob_put(b"img").unwrap();
        let doc = format!(r#"{{"parts":[{{"blob":{{"id":"{id}"}}}}]}}"#);
        assert!(s.doc_set("k", &doc, true).unwrap().is_empty());
        assert_eq!(s.doc_get("k").unwrap().as_deref(), Some(doc.as_str()));
        s.doc_delete("k").unwrap();
        assert_eq!(s.doc_get("k").unwrap(), None);
    }

    #[test]
    fn a_non_json_draft_is_stored_as_is() {
        let s = Store::open_in_memory().unwrap();
        assert!(s.doc_set("k", "plain text", true).unwrap().is_empty());
        assert_eq!(s.doc_get("k").unwrap().as_deref(), Some("plain text"));
    }

    #[test]
    fn reopening_the_file_keeps_data() {
        let dir = std::env::temp_dir().join(format!("oc-store-{}", uuid::Uuid::new_v4()));
        let path = dir.join("desktop.sqlite");
        {
            let s = Store::open(&path).unwrap();
            s.update("n", &map(&[("a", "1")]), &[]).unwrap();
        }
        let s = Store::open(&path).unwrap();
        let (items, rev) = s.items("n").unwrap();
        assert_eq!(items, map(&[("a", "1")]));
        assert_eq!(rev, 1);
        let _ = std::fs::remove_dir_all(dir);
    }
}
