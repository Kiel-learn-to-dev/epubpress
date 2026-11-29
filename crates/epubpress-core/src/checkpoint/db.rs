use std::fs;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::Connection;

use crate::error::CoreError;

const SCHEMA_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS jobs (
    file_hash       TEXT PRIMARY KEY,
    file_path       TEXT NOT NULL,
    file_name       TEXT NOT NULL,
    source_format   TEXT NOT NULL,
    pipeline_mode   TEXT NOT NULL,
    status          TEXT NOT NULL,
    total_units     INTEGER NOT NULL DEFAULT 0,
    done_units      INTEGER NOT NULL DEFAULT 0,
    flagged_units   INTEGER NOT NULL DEFAULT 0,
    preset_json     TEXT NOT NULL,
    output_path     TEXT,
    error_message   TEXT,
    created_at      INTEGER NOT NULL,
    updated_at      INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS unit_checkpoints (
    file_hash       TEXT NOT NULL,
    unit_index      INTEGER NOT NULL,
    unit_type       TEXT NOT NULL,
    status          TEXT NOT NULL,
    source_text     TEXT,
    output_text     TEXT,
    diff_ratio      REAL DEFAULT 0.0,
    flagged_ids     TEXT,
    updated_at      INTEGER NOT NULL,
    PRIMARY KEY (file_hash, unit_index),
    FOREIGN KEY (file_hash) REFERENCES jobs(file_hash) ON DELETE CASCADE
);
"#;

/// Thread-safe (`Send + Sync`) SQLite WAL checkpoint store.
pub struct CheckpointDb {
    conn: Mutex<Connection>,
}

impl CheckpointDb {
    pub fn open(path: &Path) -> Result<Self, CoreError> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.execute_batch(SCHEMA_SQL)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    pub fn open_in_memory() -> Result<Self, CoreError> {
        let conn = Connection::open_in_memory()?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.execute_batch(SCHEMA_SQL)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    pub(crate) fn lock_conn(&self) -> MutexGuard<'_, Connection> {
        self.conn
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub(crate) fn now_unix_secs() -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use tempfile::tempdir;

    use super::*;

    fn assert_send_sync<T: Send + Sync>() {}

    #[test]
    fn db_is_send_sync_and_initializes_wal_mode() {
        assert_send_sync::<CheckpointDb>();
        let dir = tempdir().expect("tempdir");
        let db = CheckpointDb::open(&dir.path().join("state.db")).expect("open db");
        let mode: String = db
            .lock_conn()
            .query_row("PRAGMA journal_mode;", [], |row| row.get(0))
            .expect("query journal_mode");
        assert_eq!(mode.to_lowercase(), "wal");
    }

    #[test]
    fn db_creates_both_tables_with_full_columns_and_foreign_keys() {
        let db = CheckpointDb::open_in_memory().expect("open");
        let conn = db.lock_conn();
        let tables: Vec<String> = conn
            .prepare("SELECT name FROM sqlite_master WHERE type='table' ORDER BY name")
            .expect("prepare")
            .query_map([], |r| r.get(0))
            .expect("query")
            .collect::<Result<_, _>>()
            .expect("rows");
        assert_eq!(tables, vec!["jobs", "unit_checkpoints"]);

        let col_count = |table: &str| -> usize {
            conn.prepare(&format!("PRAGMA table_info({table})"))
                .expect("prepare")
                .query_map([], |_| Ok(()))
                .expect("query")
                .count()
        };
        assert_eq!(col_count("jobs"), 14);
        assert_eq!(col_count("unit_checkpoints"), 9);

        let fk: i64 = conn
            .query_row("PRAGMA foreign_keys;", [], |r| r.get(0))
            .expect("fk pragma");
        assert_eq!(fk, 1);
    }
}
