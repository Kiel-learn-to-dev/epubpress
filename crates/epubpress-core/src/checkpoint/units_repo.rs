use rusqlite::params;

use crate::checkpoint::db::CheckpointDb;
use crate::error::CoreError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnitType {
    EpubChunk,
    PdfPage,
    MangaPage,
}

impl UnitType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::EpubChunk => "epub_chunk",
            Self::PdfPage => "pdf_page",
            Self::MangaPage => "manga_page",
        }
    }

    pub fn parse(s: &str) -> Result<Self, CoreError> {
        match s {
            "epub_chunk" => Ok(Self::EpubChunk),
            "pdf_page" => Ok(Self::PdfPage),
            "manga_page" => Ok(Self::MangaPage),
            other => Err(CoreError::InvalidEnumValue(format!("UnitType: {other}"))),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnitStatus {
    Pending,
    Done,
    Flagged,
    Error,
}

impl UnitStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Done => "done",
            Self::Flagged => "flagged",
            Self::Error => "error",
        }
    }

    pub fn parse(s: &str) -> Result<Self, CoreError> {
        match s {
            "pending" => Ok(Self::Pending),
            "done" => Ok(Self::Done),
            "flagged" => Ok(Self::Flagged),
            "error" => Ok(Self::Error),
            other => Err(CoreError::InvalidEnumValue(format!("UnitStatus: {other}"))),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct UnitCheckpoint {
    pub file_hash: String,
    pub unit_index: u32,
    pub unit_type: UnitType,
    pub status: UnitStatus,
    pub source_text: Option<String>,
    pub output_text: Option<String>,
    pub diff_ratio: f64,
    pub flagged_ids: Vec<String>,
    pub updated_at: i64,
}

impl CheckpointDb {
    pub fn init_units(
        &self,
        file_hash: &str,
        unit_type: UnitType,
        sources: &[(u32, String)],
    ) -> Result<(), CoreError> {
        let now = Self::now_unix_secs();
        let conn = self.lock_conn();
        let tx = conn.unchecked_transaction()?;
        {
            let mut stmt = tx.prepare(
                r#"
                INSERT OR IGNORE INTO unit_checkpoints (
                    file_hash, unit_index, unit_type, status, source_text,
                    output_text, diff_ratio, flagged_ids, updated_at
                ) VALUES (?1, ?2, ?3, 'pending', ?4, NULL, 0.0, '[]', ?5)
                "#,
            )?;
            for (idx, src) in sources {
                stmt.execute(params![file_hash, idx, unit_type.as_str(), src, now])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn save_unit_result(
        &self,
        file_hash: &str,
        unit_index: u32,
        status: UnitStatus,
        output: &str,
        diff_ratio: f64,
        flagged_ids: &[String],
    ) -> Result<(), CoreError> {
        let now = Self::now_unix_secs();
        let flagged_json = serde_json::to_string(flagged_ids)?;
        self.lock_conn().execute(
            r#"
            UPDATE unit_checkpoints
            SET status = ?1, output_text = ?2, diff_ratio = ?3, flagged_ids = ?4, updated_at = ?5
            WHERE file_hash = ?6 AND unit_index = ?7
            "#,
            params![
                status.as_str(),
                output,
                diff_ratio,
                flagged_json,
                now,
                file_hash,
                unit_index,
            ],
        )?;
        Ok(())
    }

    pub fn get_pending_units(&self, file_hash: &str) -> Result<Vec<UnitCheckpoint>, CoreError> {
        self.query_units_by_sql(
            r#"
            SELECT file_hash, unit_index, unit_type, status, source_text,
                   output_text, diff_ratio, flagged_ids, updated_at
            FROM unit_checkpoints
            WHERE file_hash = ?1 AND status IN ('pending', 'error')
            ORDER BY unit_index ASC
            "#,
            file_hash,
        )
    }

    pub fn get_flagged_units(&self, file_hash: &str) -> Result<Vec<UnitCheckpoint>, CoreError> {
        self.query_units_by_sql(
            r#"
            SELECT file_hash, unit_index, unit_type, status, source_text,
                   output_text, diff_ratio, flagged_ids, updated_at
            FROM unit_checkpoints
            WHERE file_hash = ?1 AND status = 'flagged'
            ORDER BY unit_index ASC
            "#,
            file_hash,
        )
    }

    pub fn get_all_units_ordered(&self, file_hash: &str) -> Result<Vec<UnitCheckpoint>, CoreError> {
        self.query_units_by_sql(
            r#"
            SELECT file_hash, unit_index, unit_type, status, source_text,
                   output_text, diff_ratio, flagged_ids, updated_at
            FROM unit_checkpoints
            WHERE file_hash = ?1
            ORDER BY unit_index ASC
            "#,
            file_hash,
        )
    }

    fn query_units_by_sql(
        &self,
        sql: &str,
        file_hash: &str,
    ) -> Result<Vec<UnitCheckpoint>, CoreError> {
        let conn = self.lock_conn();
        let mut stmt = conn.prepare(sql)?;
        let rows = stmt.query_map(params![file_hash], Self::map_unit_row)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    fn map_unit_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<UnitCheckpoint> {
        let unit_type_raw: String = row.get(2)?;
        let status_raw: String = row.get(3)?;
        let flagged_raw: Option<String> = row.get(7)?;
        let unit_type = UnitType::parse(&unit_type_raw).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(2, rusqlite::types::Type::Text, Box::new(e))
        })?;
        let status = UnitStatus::parse(&status_raw).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(3, rusqlite::types::Type::Text, Box::new(e))
        })?;
        let flagged_ids: Vec<String> = match flagged_raw {
            Some(ref s) if !s.is_empty() => serde_json::from_str(s).unwrap_or_default(),
            _ => Vec::new(),
        };
        Ok(UnitCheckpoint {
            file_hash: row.get(0)?,
            unit_index: row.get(1)?,
            unit_type,
            status,
            source_text: row.get(4)?,
            output_text: row.get(5)?,
            diff_ratio: row.get(6)?,
            flagged_ids,
            updated_at: row.get(8)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use tempfile::tempdir;

    use super::*;
    use crate::checkpoint::jobs_repo::{JobRecord, JobStatus};

    #[test]
    fn units_resume_skips_completed_units() {
        let dir = tempdir().expect("tempdir");
        let db_path = dir.path().join("resume.db");
        {
            let db = CheckpointDb::open(&db_path).expect("open db");
            db.upsert_job(&JobRecord {
                file_hash: "book_sha".to_string(),
                file_path: "book.epub".to_string(),
                file_name: "book.epub".to_string(),
                source_format: "epub".to_string(),
                pipeline_mode: "recook_ai".to_string(),
                status: JobStatus::Running,
                total_units: 5,
                done_units: 0,
                flagged_units: 0,
                preset_json: "{}".to_string(),
                output_path: None,
                error_message: None,
                created_at: 100,
                updated_at: 100,
            })
            .expect("insert job");
            let sources: Vec<(u32, String)> = (0..5).map(|i| (i, format!("Cụm {i}"))).collect();
            db.init_units("book_sha", UnitType::EpubChunk, &sources)
                .expect("init");
            db.save_unit_result("book_sha", 0, UnitStatus::Done, "Out 0", 0.02, &[])
                .expect("0");
            db.save_unit_result("book_sha", 1, UnitStatus::Done, "Out 1", 0.01, &[])
                .expect("1");
            db.save_unit_result(
                "book_sha",
                2,
                UnitStatus::Flagged,
                "Out 2",
                0.22,
                &["p_3".into()],
            )
            .expect("2");
        }
        let reopened = CheckpointDb::open(&db_path).expect("reopen");
        let pending: Vec<u32> = reopened
            .get_pending_units("book_sha")
            .expect("pending")
            .iter()
            .map(|u| u.unit_index)
            .collect();
        assert_eq!(pending, vec![3, 4]);
        let flagged = reopened.get_flagged_units("book_sha").expect("flagged");
        assert_eq!(flagged.len(), 1);
        assert_eq!(flagged[0].unit_index, 2);
        assert!((flagged[0].diff_ratio - 0.22).abs() < 1e-9);
        assert_eq!(flagged[0].flagged_ids, vec!["p_3".to_string()]);

        // Resume: init lại không được ghi đè unit đã xong (INSERT OR IGNORE).
        let sources: Vec<(u32, String)> = (0..5).map(|i| (i, format!("Cụm {i}"))).collect();
        reopened
            .init_units("book_sha", UnitType::EpubChunk, &sources)
            .expect("re-init");
        let all = reopened.get_all_units_ordered("book_sha").expect("all");
        assert_eq!(all.len(), 5);
        assert_eq!(all[0].status, UnitStatus::Done);
        assert_eq!(all[0].output_text.as_deref(), Some("Out 0"));

        // delete_job phải cascade xóa sạch unit_checkpoints.
        reopened.delete_job("book_sha").expect("delete job");
        assert!(reopened
            .get_all_units_ordered("book_sha")
            .expect("all after delete")
            .is_empty());
    }
}
