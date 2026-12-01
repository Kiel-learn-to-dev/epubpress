use thiserror::Error;

#[derive(Debug, Error)]
pub enum CoreError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("SQLite database error: {0}")]
    Sqlite(#[from] rusqlite::Error),

    #[error("Unsupported checkpoint schema version: {0}")]
    UnsupportedCheckpointSchema(i64),

    #[error("Invalid enum value in storage: {0}")]
    InvalidEnumValue(String),
}
