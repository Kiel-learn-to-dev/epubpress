use std::fs;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, TransactionBehavior};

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

const EDITS_SCHEMA_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS book_edits (
    file_hash  TEXT PRIMARY KEY NOT NULL,
    edits_json TEXT NOT NULL,
    updated_at INTEGER NOT NULL
);
"#;

const SCHEMA_VERSION: i64 = 2;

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
        let mut conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        initialize_schema(&mut conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    pub fn open_in_memory() -> Result<Self, CoreError> {
        let mut conn = Connection::open_in_memory()?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        initialize_schema(&mut conn)?;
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

fn initialize_schema(conn: &mut Connection) -> Result<(), CoreError> {
    let version: i64 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if version == SCHEMA_VERSION {
        return Ok(());
    }
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let version: i64 = tx.pragma_query_value(None, "user_version", |row| row.get(0))?;
    match version {
        0 | 1 => {
            tx.execute_batch(SCHEMA_SQL)?;
            tx.execute_batch(EDITS_SCHEMA_SQL)?;
            tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        }
        SCHEMA_VERSION => {}
        version => return Err(CoreError::UnsupportedCheckpointSchema(version)),
    }
    tx.commit()?;
    Ok(())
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
    fn db_creates_tables_with_full_columns_and_foreign_keys() {
        let db = CheckpointDb::open_in_memory().expect("open");
        let conn = db.lock_conn();
        let tables: Vec<String> = conn
            .prepare("SELECT name FROM sqlite_master WHERE type='table' ORDER BY name")
            .expect("prepare")
            .query_map([], |r| r.get(0))
            .expect("query")
            .collect::<Result<_, _>>()
            .expect("rows");
        assert_eq!(tables, vec!["book_edits", "jobs", "unit_checkpoints"]);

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

    #[test]
    fn db_migrates_unversioned_checkpoint_data_and_rejects_newer_schema() {
        let dir = tempdir().expect("tempdir");
        let path = dir.path().join("legacy.db");
        {
            let conn = Connection::open(&path).expect("legacy db");
            conn.execute_batch(SCHEMA_SQL).expect("v1 schema");
            conn.execute_batch(
                "INSERT INTO jobs (file_hash, file_path, file_name, source_format, pipeline_mode, status, preset_json, created_at, updated_at)
                 VALUES ('old', 'book.txt', 'book.txt', 'txt', 'recook_fast', 'running', '{}', 0, 0);
                 INSERT INTO unit_checkpoints (file_hash, unit_index, unit_type, status, output_text, updated_at)
                 VALUES ('old', 0, 'epub_chunk', 'done', 'existing output', 0);",
            )
            .expect("legacy data");
        }
        let db = CheckpointDb::open(&path).expect("migrate legacy database");
        let conn = db.lock_conn();
        let version: i64 = conn
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .expect("version");
        assert_eq!(version, 2);
        let output: String = conn.query_row(
            "SELECT output_text FROM unit_checkpoints JOIN jobs USING (file_hash) WHERE file_hash = 'old'",
            [],
            |row| row.get(0),
        ).expect("legacy job and unit");
        assert_eq!(output, "existing output");
        drop(conn);
        assert_eq!(db.load_book_edits("old").expect("v2 table"), None);
        drop(db);

        let newer_path = dir.path().join("newer.db");
        let conn = Connection::open(&newer_path).expect("newer db");
        conn.pragma_update(None, "user_version", 3)
            .expect("version");
        drop(conn);
        assert!(matches!(
            CheckpointDb::open(&newer_path),
            Err(CoreError::UnsupportedCheckpointSchema(3))
        ));
    }
}
