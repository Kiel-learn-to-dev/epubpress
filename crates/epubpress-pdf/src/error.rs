use thiserror::Error;

#[derive(Debug, Error)]
pub enum PdfError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Thiếu thư viện pdfium.dll tại {0}")]
    MissingPdfium(String),

    #[error("Lỗi Core/Checkpoint: {0}")]
    Core(#[from] epubpress_core::CoreError),

    #[error("Lỗi VLM OCR: {0}")]
    Ai(#[from] epubpress_ai::AiError),
}
