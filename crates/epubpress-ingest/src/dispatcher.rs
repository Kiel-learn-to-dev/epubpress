use std::path::Path;

use epubpress_core::BookIR;

use crate::docx_reader::DocxReader;
use crate::epub_reader::EpubReader;
use crate::error::IngestError;
use crate::fb2_reader::Fb2Reader;
use crate::mobi_reader::MobiReader;
use crate::text_md::TextMdReader;
use crate::FormatReader;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceFormat {
    Epub,
    Mobi,
    Azw3,
    Prc,
    Fb2,
    Docx,
    Txt,
    Markdown,
}

impl SourceFormat {
    pub fn as_badge(&self) -> &'static str {
        match self {
            Self::Epub => "EPUB",
            Self::Mobi => "MOBI",
            Self::Azw3 => "AZW3",
            Self::Prc => "PRC",
            Self::Fb2 => "FB2",
            Self::Docx => "DOCX",
            Self::Txt => "TXT",
            Self::Markdown => "MD",
        }
    }
}

pub fn detect_format(path: &Path) -> Result<SourceFormat, IngestError> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();
    match ext.as_str() {
        "epub" => Ok(SourceFormat::Epub),
        "mobi" => Ok(SourceFormat::Mobi),
        "azw3" | "kf8" => Ok(SourceFormat::Azw3),
        "prc" => Ok(SourceFormat::Prc),
        "fb2" => Ok(SourceFormat::Fb2),
        "docx" => Ok(SourceFormat::Docx),
        "txt" => Ok(SourceFormat::Txt),
        "md" | "markdown" => Ok(SourceFormat::Markdown),
        other => Err(IngestError::UnsupportedFormat(other.to_string())),
    }
}

pub fn ingest_file(path: &Path) -> Result<(SourceFormat, BookIR), IngestError> {
    let fmt = detect_format(path)?;
    let mut ir = match fmt {
        SourceFormat::Epub => EpubReader.read_from_path(path)?,
        SourceFormat::Mobi | SourceFormat::Azw3 | SourceFormat::Prc => {
            MobiReader.read_from_path(path)?
        }
        SourceFormat::Fb2 => Fb2Reader.read_from_path(path)?,
        SourceFormat::Docx => DocxReader.read_from_path(path)?,
        SourceFormat::Txt | SourceFormat::Markdown => TextMdReader.read_from_path(path)?,
    };
    ir.normalize_all_nfc();
    Ok((fmt, ir))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_all_supported_extensions() {
        assert_eq!(
            detect_format(Path::new("a.epub")).unwrap(),
            SourceFormat::Epub
        );
        assert_eq!(
            detect_format(Path::new("a.mobi")).unwrap(),
            SourceFormat::Mobi
        );
        assert_eq!(
            detect_format(Path::new("a.azw3")).unwrap(),
            SourceFormat::Azw3
        );
        assert_eq!(
            detect_format(Path::new("a.fb2")).unwrap(),
            SourceFormat::Fb2
        );
        assert_eq!(
            detect_format(Path::new("a.docx")).unwrap(),
            SourceFormat::Docx
        );
        assert_eq!(
            detect_format(Path::new("a.md")).unwrap(),
            SourceFormat::Markdown
        );
        assert!(detect_format(Path::new("a.exe")).is_err());
    }
}
