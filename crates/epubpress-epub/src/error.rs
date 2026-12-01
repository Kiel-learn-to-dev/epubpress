use thiserror::Error;

#[derive(Debug, Error)]
pub enum EpubError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("ZIP error: {0}")]
    Zip(#[from] zip::result::ZipError),

    #[error("Image processing error: {0}")]
    Image(#[from] image::ImageError),

    #[error("Could not ingest the source book: {0}")]
    Ingest(String),

    #[error("Core processing failed: {0}")]
    Core(String),

    #[error("Chapter {chapter_id} contains one unsplittable block of {bytes} bytes")]
    ChapterTooLarge { chapter_id: String, bytes: usize },

    #[error("Font không hợp lệ: {0}")]
    InvalidFont(String),

    #[error("EPUB kiểm chuẩn thất bại: {0}")]
    ValidationFailed(String),
}
