pub mod dispatcher;
pub mod docx_reader;
pub mod encoding;
pub mod epub_reader;
pub mod error;
pub mod fb2_reader;
pub mod mobi_reader;
pub mod text_md;

pub use dispatcher::{detect_format, ingest_file, SourceFormat};
pub use error::IngestError;

use epubpress_core::BookIR;
use std::path::Path;

pub trait FormatReader {
    fn read_from_path(&self, path: &Path) -> Result<BookIR, IngestError>;
}
