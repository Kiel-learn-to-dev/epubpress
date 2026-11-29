use rusqlite::{params, OptionalExtension};

use crate::checkpoint::db::CheckpointDb;
use crate::error::CoreError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobStatus {
    Queued,
    Running,
    Paused,
    Completed,
    Failed,
}

impl JobStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Paused => "paused",
            Self::Completed => "completed",
            Self::Failed => "failed",
        }
    }

    pub fn parse(s: &str) -> Result<Self, CoreError> {
        match s {
            "queued" => Ok(Self::Queued),
            "running" => Ok(Self::Running),
            "paused" => Ok(Self::Paused),
            "completed" => Ok(Self::Completed),
            "failed" => Ok(Self::Failed),
            other => Err(CoreError::InvalidEnumValue(format!("JobStatus: {other}"))),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobRecord {
    pub file_hash: String,
    pub file_path: String,
    pub file_name: String,
    pub source_format: String,
    pub pipeline_mode: String,
    pub status: JobStatus,
    pub total_units: u32,
    pub done_units: u32,
    pub flagged_units: u32,
    pub preset_json: String,
    pub output_path: Option<String>,
    pub error_message: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

impl CheckpointDb {
    pub fn upsert_job(&self, job: &JobRecord) -> Result<(), CoreError> {
        self.lock_conn().execute(
            r#"
            INSERT INTO jobs (
                file_hash, file_path, file_name, source_format, pipeline_mode,
                status, total_units, done_units, flagged_units, preset_json,
                output_path, error_message, created_at, updated_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)
            ON CONFLICT(file_hash) DO UPDATE SET
                file_path = excluded.file_path,
                file_name = excluded.file_name,
                source_format = excluded.source_format,
                pipeline_mode = excluded.pipeline_mode,
                status = excluded.status,
                total_units = excluded.total_units,
                done_units = excluded.done_units,
                flagged_units = excluded.flagged_units,
                preset_json = excluded.preset_json,
                output_path = excluded.output_path,
                error_message = excluded.error_message,
                updated_at = excluded.updated_at
            "#,
            params![
                job.file_hash,
                job.file_path,
                job.file_name,
                job.source_format,
                job.pipeline_mode,
                job.status.as_str(),
                job.total_units,
                job.done_units,
                job.flagged_units,
                job.preset_json,
                job.output_path,
                job.error_message,
                job.created_at,
                job.updated_at,
            ],
        )?;
        Ok(())
    }

    pub fn get_job(&self, file_hash: &str) -> Result<Option<JobRecord>, CoreError> {
        let conn = self.lock_conn();
        let mut stmt = conn.prepare(
            r#"
            SELECT file_hash, file_path, file_name, source_format, pipeline_mode,
                   status, total_units, done_units, flagged_units, preset_json,
                   output_path, error_message, created_at, updated_at
            FROM jobs WHERE file_hash = ?1
            "#,
        )?;
        let job = stmt
            .query_row(params![file_hash], Self::map_job_row)
            .optional()?;
        Ok(job)
    }

    pub fn list_jobs(&self) -> Result<Vec<JobRecord>, CoreError> {
        let conn = self.lock_conn();
        let mut stmt = conn.prepare(
            r#"
            SELECT file_hash, file_path, file_name, source_format, pipeline_mode,
                   status, total_units, done_units, flagged_units, preset_json,
                   output_path, error_message, created_at, updated_at
            FROM jobs ORDER BY created_at ASC
            "#,
        )?;
        let rows = stmt.query_map([], Self::map_job_row)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn update_job_status(
        &self,
        file_hash: &str,
        status: JobStatus,
        error: Option<&str>,
    ) -> Result<(), CoreError> {
        let now = Self::now_unix_secs();
        self.lock_conn().execute(
            "UPDATE jobs SET status = ?1, error_message = ?2, updated_at = ?3 WHERE file_hash = ?4",
            params![status.as_str(), error, now, file_hash],
        )?;
        Ok(())
    }

    pub fn update_job_progress(
        &self,
        file_hash: &str,
        done_units: u32,
        flagged_units: u32,
    ) -> Result<(), CoreError> {
        let now = Self::now_unix_secs();
        self.lock_conn().execute(
            "UPDATE jobs SET done_units = ?1, flagged_units = ?2, updated_at = ?3 WHERE file_hash = ?4",
            params![done_units, flagged_units, now, file_hash],
        )?;
        Ok(())
    }

    pub fn delete_job(&self, file_hash: &str) -> Result<(), CoreError> {
        self.lock_conn()
            .execute("DELETE FROM jobs WHERE file_hash = ?1", params![file_hash])?;
        Ok(())
    }

    fn map_job_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<JobRecord> {
        let status_raw: String = row.get(5)?;
        let status = JobStatus::parse(&status_raw).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(5, rusqlite::types::Type::Text, Box::new(e))
        })?;
        Ok(JobRecord {
            file_hash: row.get(0)?,
            file_path: row.get(1)?,
            file_name: row.get(2)?,
            source_format: row.get(3)?,
            pipeline_mode: row.get(4)?,
            status,
            total_units: row.get(6)?,
            done_units: row.get(7)?,
            flagged_units: row.get(8)?,
            preset_json: row.get(9)?,
            output_path: row.get(10)?,
            error_message: row.get(11)?,
            created_at: row.get(12)?,
            updated_at: row.get(13)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jobs_crud_lifecycle() {
        let db = CheckpointDb::open_in_memory().expect("in-memory db");
        let job = JobRecord {
            file_hash: "hash_001".to_string(),
            file_path: r"C:\Books\sample.epub".to_string(),
            file_name: "sample.epub".to_string(),
            source_format: "epub".to_string(),
            pipeline_mode: "recook_ai".to_string(),
            status: JobStatus::Queued,
            total_units: 10,
            done_units: 0,
            flagged_units: 0,
            preset_json: "{}".to_string(),
            output_path: None,
            error_message: None,
            created_at: 1000,
            updated_at: 1000,
        };
        db.upsert_job(&job).expect("upsert");
        db.update_job_status("hash_001", JobStatus::Running, None)
            .expect("status");
        db.update_job_progress("hash_001", 5, 1).expect("progress");
        let loaded = db.get_job("hash_001").expect("get").expect("some");
        assert_eq!(loaded.status, JobStatus::Running);
        assert_eq!(loaded.done_units, 5);
        assert_eq!(loaded.flagged_units, 1);
        assert_eq!(loaded.file_name, job.file_name);
        assert_eq!(loaded.total_units, 10);
        let all = db.list_jobs().expect("list");
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].file_hash, "hash_001");
        db.delete_job("hash_001").expect("delete");
        assert!(db.list_jobs().expect("list").is_empty());
        assert!(db.get_job("hash_001").expect("get").is_none());
    }
}
