use rusqlite::{params, OptionalExtension};

use crate::checkpoint::db::CheckpointDb;
use crate::edits::BookEdits;
use crate::error::CoreError;

impl CheckpointDb {
    /// Persist one complete overlay atomically. The overlay is independent of jobs
    /// so deleting a processing queue entry does not discard user changes.
    pub fn save_book_edits(&self, edits: &BookEdits) -> Result<(), CoreError> {
        let json = serde_json::to_string(edits)?;
        self.lock_conn().execute(
            "INSERT INTO book_edits (file_hash, edits_json, updated_at) VALUES (?1, ?2, ?3) ON CONFLICT(file_hash) DO UPDATE SET edits_json = excluded.edits_json, updated_at = excluded.updated_at",
            params![edits.file_hash, json, Self::now_unix_secs()],
        )?;
        Ok(())
    }

    pub fn load_book_edits(&self, file_hash: &str) -> Result<Option<BookEdits>, CoreError> {
        let conn = self.lock_conn();
        let json: Option<String> = conn
            .query_row(
                "SELECT edits_json FROM book_edits WHERE file_hash = ?1",
                [file_hash],
                |row| row.get(0),
            )
            .optional()?;
        json.map(|value| serde_json::from_str(&value).map_err(CoreError::from))
            .transpose()
    }
}

#[cfg(test)]
mod tests {
    use crate::checkpoint::CheckpointDb;
    use crate::edits::{BlockAnchor, BlockEdit, BookEdits};
    use tempfile::tempdir;

    #[test]
    fn edits_persist_and_reload_by_file_hash() {
        let dir = tempdir().expect("tempdir");
        let path = dir.path().join("state.db");
        let mut edits = BookEdits {
            file_hash: "book-hash".into(),
            ..Default::default()
        };
        edits.block_edits.push(BlockEdit::Delete {
            anchor: BlockAnchor {
                chapter_ordinal: 1,
                block_ordinal: 2,
                fingerprint: "fingerprint".into(),
            },
        });
        {
            let db = CheckpointDb::open(&path).expect("open");
            db.save_book_edits(&edits).expect("save");
            let second_book = BookEdits {
                file_hash: "other-hash".into(),
                ..Default::default()
            };
            db.save_book_edits(&second_book).expect("save second book");
            edits.block_edits.push(edits.block_edits[0].clone());
            db.save_book_edits(&edits).expect("update first book");
            assert_eq!(
                db.load_book_edits("other-hash").expect("load second book"),
                Some(second_book)
            );
        }
        let db = CheckpointDb::open(&path).expect("reopen");
        assert_eq!(db.load_book_edits("book-hash").expect("load"), Some(edits));
        assert_eq!(db.load_book_edits("missing").expect("missing"), None);
    }
}
