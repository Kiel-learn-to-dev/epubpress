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
    use std::fs;

    use epubpress_core::Block;

    use super::*;

    #[test]
    fn detects_all_supported_extensions() {
        for (filename, format) in [
            ("a.epub", SourceFormat::Epub),
            ("a.mobi", SourceFormat::Mobi),
            ("a.azw3", SourceFormat::Azw3),
            ("a.prc", SourceFormat::Prc),
            ("a.fb2", SourceFormat::Fb2),
            ("a.docx", SourceFormat::Docx),
            ("a.TXT", SourceFormat::Txt),
            ("a.md", SourceFormat::Markdown),
        ] {
            assert_eq!(detect_format(Path::new(filename)).unwrap(), format);
        }
        assert!(matches!(
            ingest_file(Path::new("a.exe")),
            Err(IngestError::UnsupportedFormat(ext)) if ext == "exe"
        ));
    }

    #[test]
    fn routes_text_markdown_and_prc_and_normalizes_nfc() {
        let dir = tempfile::tempdir().unwrap();
        for (ext, format) in [("txt", SourceFormat::Txt), ("md", SourceFormat::Markdown)] {
            let path = dir.path().join(format!("Sa\u{301}ch.{ext}"));
            fs::write(&path, "No\u{323}\u{302}i dung").unwrap();
            let (actual, ir) = ingest_file(&path).unwrap();
            assert_eq!(actual, format);
            assert_eq!(ir.metadata.title, "Sách");
            assert!(matches!(
                &ir.chapters[0].blocks[0],
                Block::Paragraph { html_inline, .. } if html_inline == "Nội dung"
            ));
        }

        let path = dir.path().join("sample.prc");
        fs::write(&path, include_bytes!("../tests/fixtures/sample.mobi")).unwrap();
        let (format, ir) = ingest_file(&path).unwrap();
        assert_eq!(format, SourceFormat::Prc);
        assert_eq!(ir.metadata.title, "Sách mẫu");
        assert_eq!(ir.chapters[0].title, "MOBI");
    }

    #[test]
    fn reports_tcvn3_and_vni_text_files() {
        let dir = tempfile::tempdir().unwrap();
        for (filename, contents, expected) in [
            ("a.txt", &b"C\xe9ng ho\xb5 x\xb7 h\xe9i"[..], "TCVN3"),
            ("b.md", &b"Co\xe4ng ho\xf8a Vie\xe4t Nam"[..], "VNI"),
        ] {
            let path = dir.path().join(filename);
            fs::write(&path, contents).unwrap();
            assert!(matches!(
                ingest_file(&path),
                Err(IngestError::LegacyEncodingDetected(name)) if name == expected
            ));
        }
    }
}
