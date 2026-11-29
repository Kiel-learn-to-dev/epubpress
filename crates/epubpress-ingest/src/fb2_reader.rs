use std::fs;
use std::path::Path;

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use epubpress_core::{compute_bytes_sha256, Block, BookIR, BookMetadata, Chapter, ImageAsset};
use quick_xml::events::Event;
use quick_xml::Reader;

use crate::error::IngestError;
use crate::FormatReader;

pub struct Fb2Reader;

impl FormatReader for Fb2Reader {
    fn read_from_path(&self, path: &Path) -> Result<BookIR, IngestError> {
        let xml = fs::read_to_string(path)?;
        Ok(parse_fb2_xml(&xml))
    }
}

pub fn parse_fb2_xml(xml: &str) -> BookIR {
    let mut reader = Reader::from_str(xml);
    let mut metadata = BookMetadata::default();
    let mut chapters = Vec::new();
    let mut assets = Vec::new();

    let mut cur_blocks: Vec<Block> = Vec::new();
    let mut cur_title = String::new();
    let mut in_book_title = false;
    let mut in_title = false;
    let mut in_p = false;
    let mut poem_lines: Vec<String> = Vec::new();
    let mut in_v = false;
    let mut in_cite = false;
    let mut cite_paras: Vec<String> = Vec::new();
    let mut binary_meta: Option<(String, String)> = None;
    let mut text_buf = String::new();
    let mut counter = 0usize;

    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => match e.name().as_ref() {
                b"book-title" => {
                    in_book_title = true;
                    text_buf.clear();
                }
                b"title" => {
                    in_title = true;
                    text_buf.clear();
                }
                b"p" => {
                    in_p = true;
                    text_buf.clear();
                }
                b"poem" => {
                    poem_lines.clear();
                }
                b"v" => {
                    in_v = true;
                    text_buf.clear();
                }
                b"cite" | b"epigraph" => {
                    in_cite = true;
                    cite_paras.clear();
                }
                b"binary" => {
                    let mut id = String::new();
                    let mut ct = "image/jpeg".to_string();
                    for a in e.attributes().flatten() {
                        match a.key.as_ref() {
                            b"id" => id = String::from_utf8_lossy(&a.value).to_string(),
                            b"content-type" => ct = String::from_utf8_lossy(&a.value).to_string(),
                            _ => {}
                        }
                    }
                    binary_meta = Some((id, ct));
                    text_buf.clear();
                }
                _ => {}
            },
            Ok(Event::Text(t)) => {
                if in_book_title || in_title || in_p || in_v || binary_meta.is_some() {
                    text_buf.push_str(&t.unescape().unwrap_or_default());
                }
            }
            Ok(Event::End(e)) => match e.name().as_ref() {
                b"book-title" => {
                    in_book_title = false;
                    metadata.title = text_buf.trim().to_string();
                }
                b"title" => {
                    in_title = false;
                    let t = text_buf.trim().to_string();
                    if !t.is_empty() {
                        cur_title = t.clone();
                        counter += 1;
                        cur_blocks.push(Block::Heading {
                            level: 1,
                            text: t,
                            id: format!("h_{counter}"),
                        });
                    }
                }
                b"p" => {
                    in_p = false;
                    let s = text_buf.trim().to_string();
                    if !s.is_empty() && !in_title {
                        if in_cite {
                            cite_paras.push(s);
                        } else {
                            counter += 1;
                            cur_blocks.push(Block::Paragraph {
                                id: format!("p_{counter}"),
                                html_inline: s,
                            });
                        }
                    }
                }
                b"v" => {
                    in_v = false;
                    let s = text_buf.trim().to_string();
                    if !s.is_empty() {
                        poem_lines.push(s);
                    }
                }
                b"poem" => {
                    if !poem_lines.is_empty() {
                        cur_blocks.push(Block::Verse {
                            lines: std::mem::take(&mut poem_lines),
                        });
                    }
                }
                b"cite" | b"epigraph" => {
                    in_cite = false;
                    if !cite_paras.is_empty() {
                        cur_blocks.push(Block::Blockquote {
                            paragraphs: std::mem::take(&mut cite_paras),
                        });
                    }
                }
                b"section" => {
                    if !cur_blocks.is_empty() {
                        let idx = chapters.len() + 1;
                        chapters.push(Chapter {
                            id: format!("ch_{idx:02}"),
                            title: if cur_title.is_empty() {
                                format!("Chương {idx}")
                            } else {
                                std::mem::take(&mut cur_title)
                            },
                            blocks: std::mem::take(&mut cur_blocks),
                        });
                    }
                }
                b"binary" => {
                    if let Some((id, ct)) = binary_meta.take() {
                        let compact: String =
                            text_buf.chars().filter(|c| !c.is_whitespace()).collect();
                        if let Ok(data) = STANDARD.decode(compact) {
                            assets.push(ImageAsset {
                                id,
                                media_type: ct,
                                sha256: compute_bytes_sha256(&data),
                                data,
                                width: 0,
                                height: 0,
                                excluded: false,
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

    BookIR {
        metadata,
        chapters,
        assets,
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fb2_parses_poem_cite_and_binary() {
        let fb2 = r#"
        <FictionBook>
          <description><title-info><book-title>Thơ FB2</book-title></title-info></description>
          <body>
            <section>
              <title><p>Mục 1</p></title>
              <cite><p>Lời đề từ</p></cite>
              <poem><stanza><v>Dòng thơ 1</v><v>Dòng thơ 2</v></stanza></poem>
            </section>
          </body>
          <binary id="img1.png" content-type="image/png">iVBORw0KGgo=</binary>
        </FictionBook>"#;
        let ir = parse_fb2_xml(fb2);
        assert_eq!(ir.metadata.title, "Thơ FB2");
        assert_eq!(ir.chapters.len(), 1);
        assert!(ir.chapters[0].blocks.iter().any(|b| matches!(b, Block::Verse { .. })));
        assert!(ir.chapters[0].blocks.iter().any(|b| matches!(b, Block::Blockquote { .. })));
        assert_eq!(ir.assets.len(), 1);
    }
}
