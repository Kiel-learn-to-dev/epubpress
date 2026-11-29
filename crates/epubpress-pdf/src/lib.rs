pub mod classifier;
pub mod error;
pub mod loader;
pub mod ocr_worker;
pub mod stitcher;

pub use classifier::{classify_page_text, PdfPageMode};
pub use error::PdfError;
pub use loader::ensure_pdfium_library_path;
pub use ocr_worker::{run_vlm_ocr_pages, OcrPageInput};
pub use stitcher::{pdf_pages_to_book_ir, stitch_pages_markdown};
