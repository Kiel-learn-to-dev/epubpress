use std::fs;
use std::path::Path;

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use epubpress_core::{
    compute_bytes_sha256, escape_xml, Block, BookIR, BookMetadata, Chapter, ImageAsset,
};
use quick_xml::events::Event;
use quick_xml::Reader;

use crate::error::IngestError;
use crate::FormatReader;

pub struct Fb2Reader;

#[derive(Default)]
struct SectionDraft {
    order: usize,
    title: String,
    blocks: Vec<Block>,
}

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

    let mut section_stack: Vec<SectionDraft> = Vec::new();
    let mut root_blocks: Vec<Block> = Vec::new();
    let mut in_book_title = false;
    let mut in_title = false;
    let mut title_parts = Vec::new();
    let mut in_p = false;
    let mut poem_lines: Vec<String> = Vec::new();
    let mut in_poem = false;
    let mut in_v = false;
    let mut in_cite = false;
    let mut cite_paras: Vec<String> = Vec::new();
    let mut binary_meta: Option<(String, String)> = None;
    let mut text_buf = String::new();
    let mut counter = 0usize;
    let mut author_parts = Vec::new();
    let mut in_author = false;
    let mut language = String::new();
    let mut in_language = false;
    let mut section_count = 0usize;

    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => match e.name().as_ref() {
                b"book-title" => {
                    in_book_title = true;
                    text_buf.clear();
                }
                b"title" if !in_poem && !in_cite => {
                    in_title = true;
                    text_buf.clear();
                    title_parts.clear();
                }
                b"section" => {
                    section_count += 1;
                    section_stack.push(SectionDraft {
                        order: section_count,
                        ..Default::default()
                    });
                }
                b"author" => {
                    in_author = true;
                    author_parts.clear();
                }
                b"first-name" | b"middle-name" | b"last-name" | b"nickname" if in_author => {
                    text_buf.clear();
                }
                b"lang" => {
                    in_language = true;
                    text_buf.clear();
                }
                b"p" => {
                    in_p = true;
                    text_buf.clear();
                }
                b"poem" => {
                    in_poem = true;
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
            Ok(Event::Text(t))
                if in_book_title
                    || in_title
                    || in_p
                    || in_v
                    || binary_meta.is_some()
                    || in_author
                    || in_language =>
            {
                text_buf.push_str(&t.unescape().unwrap_or_default());
            }
            Ok(Event::End(e)) => match e.name().as_ref() {
                b"book-title" => {
                    in_book_title = false;
                    metadata.title = text_buf.trim().to_string();
                }
                b"first-name" | b"middle-name" | b"last-name" | b"nickname" if in_author => {
                    let part = text_buf.trim();
                    if !part.is_empty() {
                        author_parts.push(part.to_string());
                    }
                }
                b"author" => {
                    in_author = false;
                    let name = author_parts.join(" ");
                    if !name.is_empty() {
                        metadata.authors.push(name);
                    }
                }
                b"lang" => {
                    language = text_buf.trim().to_string();
                    in_language = false;
                }
                b"title" if in_title && !in_poem && !in_cite => {
                    in_title = false;
                    let t = if title_parts.is_empty() {
                        text_buf.trim().to_string()
                    } else {
                        title_parts.join(" ")
                    };
                    if !t.is_empty() {
                        counter += 1;
                        let blocks = section_stack
                            .last_mut()
                            .map(|section| &mut section.blocks)
                            .unwrap_or(&mut root_blocks);
                        blocks.push(Block::Heading {
                            level: 1,
                            text: t.clone(),
                            id: format!("h_{counter}"),
                        });
                        if let Some(section) = section_stack.last_mut() {
                            section.title = t;
                        }
                    }
                }
                b"p" => {
                    in_p = false;
                    let s = text_buf.trim().to_string();
                    if in_title && !s.is_empty() {
                        title_parts.push(s);
                    } else if !s.is_empty() && !in_poem {
                        if in_cite {
                            cite_paras.push(s);
                        } else {
                            counter += 1;
                            let blocks = section_stack
                                .last_mut()
                                .map(|section| &mut section.blocks)
                                .unwrap_or(&mut root_blocks);
                            blocks.push(Block::Paragraph {
                                id: format!("p_{counter}"),
                                html_inline: escape_xml(&s),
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
                    in_poem = false;
                    if !poem_lines.is_empty() {
                        let blocks = section_stack
                            .last_mut()
                            .map(|section| &mut section.blocks)
                            .unwrap_or(&mut root_blocks);
                        blocks.push(Block::Verse {
                            lines: std::mem::take(&mut poem_lines),
                        });
                    }
                }
                b"cite" | b"epigraph" => {
                    in_cite = false;
                    if !cite_paras.is_empty() {
                        let blocks = section_stack
                            .last_mut()
                            .map(|section| &mut section.blocks)
                            .unwrap_or(&mut root_blocks);
                        blocks.push(Block::Blockquote {
                            paragraphs: std::mem::take(&mut cite_paras),
                        });
                    }
                }
                b"section" if !section_stack.is_empty() => {
                    let section = section_stack.pop().expect("section stack checked");
                    let idx = section.order;
                    if !section.blocks.is_empty() {
                        chapters.push(Chapter {
                            id: format!("ch_{idx:02}"),
                            title: if section.title.is_empty() {
                                format!("Chương {idx}")
                            } else {
                                section.title
                            },
                            blocks: section.blocks,
                        });
                    }
                }
                b"binary" => {
                    if let Some((id, ct)) = binary_meta.take() {
                        let compact: String =
                            text_buf.chars().filter(|c| !c.is_whitespace()).collect();
                        if let Ok(data) = STANDARD.decode(compact) {
                            let (width, height) = image::load_from_memory(&data)
                                .map(|image| (image.width(), image.height()))
                                .unwrap_or_default();
                            assets.push(ImageAsset {
                                id,
                                media_type: ct,
                                sha256: compute_bytes_sha256(&data),
                                data,
                                width,
                                height,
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
    chapters.sort_by_key(|chapter| {
        chapter
            .id
            .trim_start_matches("ch_")
            .parse::<usize>()
            .unwrap_or(0)
    });

    if !root_blocks.is_empty() {
        chapters.insert(
            0,
            Chapter {
                id: "ch_intro".to_string(),
                title: metadata.title.clone(),
                blocks: root_blocks,
            },
        );
    }
    if !language.is_empty() {
        metadata.language = language;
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
        assert!(ir.chapters[0]
            .blocks
            .iter()
            .any(|b| matches!(b, Block::Verse { .. })));
        assert!(ir.chapters[0]
            .blocks
            .iter()
            .any(|b| matches!(b, Block::Blockquote { .. })));
        assert_eq!(ir.assets.len(), 1);
    }

    #[test]
    fn fb2_keeps_nested_sections_and_reads_author_metadata() {
        let xml = "<FictionBook><description><title-info>
          <book-title>Sa\u{301}ch mẫu</book-title><author><first-name>An</first-name><last-name>Nguyễn</last-name></author><lang>vi</lang>
        </title-info></description><body><section><title><p>Chương</p><p>cha</p></title><p>Đoạn cha</p>
          <epigraph><p>Đề từ</p></epigraph>
          <poem><title><p>Tựa bài thơ</p></title><stanza><v>Dòng 1</v><v>Dòng 2</v></stanza></poem>
          <section><title><p>Mục con</p></title><p>Đoạn con</p></section>
        </section></body></FictionBook>";
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sample.fb2");
        fs::write(&path, xml).unwrap();
        let (format, ir) = crate::ingest_file(&path).unwrap();
        assert_eq!(format, crate::SourceFormat::Fb2);
        assert_eq!(ir.metadata.title, "Sách mẫu");
        assert_eq!(ir.metadata.authors, vec!["An Nguyễn"]);
        assert_eq!(ir.metadata.language, "vi");
        assert_eq!(ir.chapters.len(), 2);
        assert_eq!(ir.chapters[0].title, "Chương cha");
        assert_eq!(ir.chapters[1].title, "Mục con");
        assert!(
            matches!(&ir.chapters[0].blocks[2], Block::Blockquote { paragraphs } if paragraphs == &["Đề từ"])
        );
        assert!(
            matches!(&ir.chapters[0].blocks[3], Block::Verse { lines } if lines == &["Dòng 1", "Dòng 2"])
        );
        assert!(ir.chapters[0].blocks.iter().any(|block| matches!(block, Block::Paragraph { html_inline, .. } if html_inline == "Đoạn cha")));
        assert!(ir.chapters[1].blocks.iter().any(|block| matches!(block, Block::Paragraph { html_inline, .. } if html_inline == "Đoạn con")));
    }
}
