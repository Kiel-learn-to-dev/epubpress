use thiserror::Error;

#[derive(Debug, Error)]
pub enum EpubError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("ZIP error: {0}")]
    Zip(#[from] zip::result::ZipError),

    #[error("Image processing error: {0}")]
    Image(#[from] image::ImageError),

    #[error("Font không hợp lệ: {0}")]
    InvalidFont(String),

    #[error("EPUB kiểm chuẩn thất bại: {0}")]
    ValidationFailed(String),
}
