use thiserror::Error;

#[derive(Debug, Error)]
pub enum AiError {
    #[error("HTTP/Network error: {0}")]
    Http(#[from] reqwest::Error),

    #[error("FastFlowLM server returned status {0}: {1}")]
    ServerError(u16, String),

    #[error("JSON parse error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("Core checkpoint error: {0}")]
    Core(#[from] epubpress_core::CoreError),

    #[error("Empty response from FastFlowLM")]
    EmptyResponse,
}
