use std::fs::File;
use std::io::Read;
use std::path::Path;

use epubpress_core::{compute_bytes_sha256, Block, BookIR, BookMetadata, Chapter, ImageAsset};
use quick_xml::events::Event;
use quick_xml::Reader;
use zip::ZipArchive;

use crate::error::IngestError;
use crate::FormatReader;

pub struct DocxReader;

impl FormatReader for DocxReader {
    fn read_from_path(&self, path: &Path) -> Result<BookIR, IngestError> {
        let file = File::open(path)?;
        let mut archive = ZipArchive::new(file)?;

        let doc_xml = {
            let mut f = archive
                .by_name("word/document.xml")
                .map_err(|_| IngestError::Parse("Thiếu word/document.xml".into()))?;
            let mut s = String::new();
            f.read_to_string(&mut s)?;
            s
        };

        let mut assets = Vec::new();
        for i in 0..archive.len() {
            let mut entry = archive.by_index(i)?;
            let name = entry.name().to_string();
            if name.starts_with("word/media/") && !name.ends_with('/') {
                let mut data = Vec::new();
                entry.read_to_end(&mut data)?;
                let media_type = if name.ends_with(".png") {
                    "image/png"
                } else {
                    "image/jpeg"
                };
                let (w, h) = image::load_from_memory(&data)
                    .map(|img| (img.width(), img.height()))
                    .unwrap_or((0, 0));
                assets.push(ImageAsset {
                    id: format!("docx_img_{}", assets.len() + 1),
                    media_type: media_type.to_string(),
                    sha256: compute_bytes_sha256(&data),
                    data,
                    width: w,
                    height: h,
                    excluded: false,
                });
            }
        }

        let blocks = parse_docx_document_xml(&doc_xml);
        let title = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Document")
            .to_string();

        Ok(BookIR {
            metadata: BookMetadata {
                title: title.clone(),
                language: "vi".to_string(),
                ..Default::default()
            },
            chapters: vec![Chapter {
                id: "ch_01".to_string(),
                title,
                blocks,
            }],
            assets,
            ..Default::default()
        })
    }
}

fn parse_docx_document_xml(xml: &str) -> Vec<Block> {
    let mut reader = Reader::from_str(xml);
    let mut blocks = Vec::new();
    let mut in_p = false;
    let mut in_t = false;
    let mut heading_level: Option<u8> = None;
    let mut run_bold = false;
    let mut run_italic = false;
    let mut para_buf = String::new();
    let mut counter = 0usize;

    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => match e.name().as_ref() {
                b"w:p" => {
                    in_p = true;
                    heading_level = None;
                    para_buf.clear();
                }
                b"w:r" => {
                    run_bold = false;
                    run_italic = false;
                }
                b"w:t" => in_t = true,
                _ => {}
            },
            Ok(Event::Empty(e)) => match e.name().as_ref() {
                b"w:pStyle" => {
                    for a in e.attributes().flatten() {
                        if a.key.as_ref() == b"w:val" {
                            let val = String::from_utf8_lossy(&a.value);
                            if let Some(n) = val.strip_prefix("Heading") {
                                heading_level = n.parse::<u8>().ok();
                            }
                        }
                    }
                }
                b"w:b" => run_bold = true,
                b"w:i" => run_italic = true,
                _ => {}
            },
            Ok(Event::Text(t)) if in_p && in_t => {
                let txt = t.unescape().unwrap_or_default();
                if run_bold {
                    para_buf.push_str("<strong>");
                }
                if run_italic {
                    para_buf.push_str("<em>");
                }
                para_buf.push_str(&txt);
                if run_italic {
                    para_buf.push_str("</em>");
                }
                if run_bold {
                    para_buf.push_str("</strong>");
                }
            }
            Ok(Event::End(e)) => match e.name().as_ref() {
                b"w:t" => in_t = false,
                b"w:p" => {
                    in_p = false;
                    let content = para_buf.trim().to_string();
                    if !content.is_empty() {
                        counter += 1;
                        if let Some(level) = heading_level {
                            blocks.push(Block::Heading {
                                level,
                                text: content
                                    .replace("<strong>", "")
                                    .replace("</strong>", "")
                                    .replace("<em>", "")
                                    .replace("</em>", ""),
                                id: format!("h_{counter}"),
                            });
                        } else {
                            blocks.push(Block::Paragraph {
                                id: format!("p_{counter}"),
                                html_inline: content,
                            });
                        }
                    }
                }
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }

    blocks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_docx_heading_and_bold_paragraph() {
        let xml = r#"
        <w:document><w:body>
          <w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Chương 1</w:t></w:r></w:p>
          <w:p><w:r><w:rPr><w:b/></w:rPr><w:t>Đậm</w:t></w:r><w:r><w:t> thường</w:t></w:r></w:p>
        </w:body></w:document>"#;
        let blocks = parse_docx_document_xml(xml);
        assert_eq!(blocks.len(), 2);
        assert!(matches!(blocks[0], Block::Heading { level: 1, .. }));
        assert!(matches!(
            &blocks[1],
            Block::Paragraph { html_inline, .. } if html_inline.contains("<strong>Đậm</strong>")
        ));
    }
}
