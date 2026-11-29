use std::fs;
use std::path::Path;

use epubpress_core::{escape_xml, Block, BookIR, BookMetadata, Chapter};
use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd};

use crate::encoding::{decode_text_bytes, detect_legacy_vietnamese_encoding};
use crate::error::IngestError;
use crate::FormatReader;

pub struct TextMdReader;

impl FormatReader for TextMdReader {
    fn read_from_path(&self, path: &Path) -> Result<BookIR, IngestError> {
        let bytes = fs::read(path)?;
        let text = decode_text_bytes(&bytes)?;
        if let Some(enc) = detect_legacy_vietnamese_encoding(&text) {
            return Err(IngestError::LegacyEncodingDetected(enc.to_string()));
        }

        let title = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Untitled")
            .to_string();

        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_lowercase();

        if ext == "md" || ext == "markdown" {
            Ok(parse_markdown_to_ir(&title, &text))
        } else {
            Ok(parse_plain_text_to_ir(&title, &text))
        }
    }
}

pub fn parse_plain_text_to_ir(title: &str, text: &str) -> BookIR {
    let mut blocks = Vec::new();
    let mut p_idx = 0usize;
    let mut paragraph = Vec::new();

    for line in text.lines() {
        if line.trim().is_empty() {
            push_plain_text_paragraph(&mut blocks, &mut p_idx, &mut paragraph);
        } else {
            paragraph.push(line.trim());
        }
    }
    push_plain_text_paragraph(&mut blocks, &mut p_idx, &mut paragraph);

    BookIR {
        metadata: BookMetadata {
            title: title.to_string(),
            language: "vi".to_string(),
            ..Default::default()
        },
        chapters: vec![Chapter {
            id: "ch_01".to_string(),
            title: title.to_string(),
            blocks,
        }],
        ..Default::default()
    }
}

fn push_plain_text_paragraph(blocks: &mut Vec<Block>, p_idx: &mut usize, lines: &mut Vec<&str>) {
    if lines.is_empty() {
        return;
    }
    *p_idx += 1;
    blocks.push(Block::Paragraph {
        id: format!("p_{p_idx}"),
        html_inline: escape_xml(&lines.join(" ")),
    });
    lines.clear();
}

pub fn parse_markdown_to_ir(title: &str, md: &str) -> BookIR {
    let parser = Parser::new_ext(md, Options::ENABLE_TABLES);
    let mut blocks = Vec::new();
    let mut buf = String::new();
    let mut in_heading: Option<u8> = None;
    let mut in_paragraph = false;
    let mut in_blockquote = false;
    let mut quote_paras: Vec<String> = Vec::new();
    let mut in_list: Option<bool> = None;
    let mut list_items: Vec<String> = Vec::new();
    let mut in_table = false;
    let mut table_headers: Vec<String> = Vec::new();
    let mut table_rows: Vec<Vec<String>> = Vec::new();
    let mut current_row: Vec<String> = Vec::new();
    let mut in_table_head = false;
    let mut counter = 0usize;

    for event in parser {
        match event {
            Event::Start(Tag::Heading { level, .. }) => {
                buf.clear();
                in_heading = Some(match level {
                    HeadingLevel::H1 => 1,
                    HeadingLevel::H2 => 2,
                    HeadingLevel::H3 => 3,
                    HeadingLevel::H4 => 4,
                    HeadingLevel::H5 => 5,
                    HeadingLevel::H6 => 6,
                });
            }
            Event::End(TagEnd::Heading(_)) => {
                if let Some(level) = in_heading.take() {
                    counter += 1;
                    blocks.push(Block::Heading {
                        level,
                        text: buf.trim().to_string(),
                        id: format!("h_{counter}"),
                    });
                    buf.clear();
                }
            }
            Event::Start(Tag::Paragraph) => {
                buf.clear();
                in_paragraph = true;
            }
            Event::End(TagEnd::Paragraph) => {
                in_paragraph = false;
                let content = buf.trim().to_string();
                buf.clear();
                if content.is_empty() {
                    continue;
                }
                if in_blockquote {
                    quote_paras.push(content);
                } else if in_list.is_some() {
                    list_items.push(content);
                } else {
                    counter += 1;
                    blocks.push(Block::Paragraph {
                        id: format!("p_{counter}"),
                        html_inline: content,
                    });
                }
            }
            Event::Start(Tag::BlockQuote(_)) => {
                in_blockquote = true;
                quote_paras.clear();
            }
            Event::End(TagEnd::BlockQuote(_)) => {
                in_blockquote = false;
                if !quote_paras.is_empty() {
                    blocks.push(Block::Blockquote {
                        paragraphs: std::mem::take(&mut quote_paras),
                    });
                }
            }
            Event::Start(Tag::List(start)) => {
                in_list = Some(start.is_some());
                list_items.clear();
            }
            Event::End(TagEnd::List(_)) => {
                if let Some(ordered) = in_list.take() {
                    blocks.push(Block::List {
                        ordered,
                        items: std::mem::take(&mut list_items),
                    });
                }
            }
            Event::Start(Tag::Item) => buf.clear(),
            Event::End(TagEnd::Item) => {
                let s = buf.trim().to_string();
                buf.clear();
                if !s.is_empty() {
                    list_items.push(s);
                }
            }
            Event::Start(Tag::Table(_)) => {
                in_table = true;
                table_headers.clear();
                table_rows.clear();
            }
            Event::End(TagEnd::Table) => {
                in_table = false;
                blocks.push(Block::Table {
                    headers: std::mem::take(&mut table_headers),
                    rows: std::mem::take(&mut table_rows),
                });
            }
            Event::Start(Tag::TableHead) => {
                in_table_head = true;
                current_row.clear();
            }
            Event::End(TagEnd::TableHead) => {
                in_table_head = false;
                table_headers = std::mem::take(&mut current_row);
            }
            Event::Start(Tag::TableRow) => current_row.clear(),
            Event::End(TagEnd::TableRow) if !current_row.is_empty() => {
                table_rows.push(std::mem::take(&mut current_row));
            }
            Event::Start(Tag::TableCell) => buf.clear(),
            Event::End(TagEnd::TableCell) => {
                current_row.push(buf.trim().to_string());
                buf.clear();
            }
            Event::Start(Tag::Strong) => buf.push_str("<strong>"),
            Event::End(TagEnd::Strong) => buf.push_str("</strong>"),
            Event::Start(Tag::Emphasis) => buf.push_str("<em>"),
            Event::End(TagEnd::Emphasis) => buf.push_str("</em>"),
            Event::Code(c) => {
                buf.push_str("<code>");
                buf.push_str(&escape_xml(&c));
                buf.push_str("</code>");
            }
            Event::Rule => blocks.push(Block::SceneBreak),
            Event::Text(t)
                if in_heading.is_some()
                    || in_paragraph
                    || in_list.is_some()
                    || in_table
                    || in_table_head =>
            {
                buf.push_str(&escape_xml(&t));
            }
            Event::SoftBreak | Event::HardBreak => buf.push(' '),
            _ => {}
        }
    }

    BookIR {
        metadata: BookMetadata {
            title: title.to_string(),
            language: "vi".to_string(),
            ..Default::default()
        },
        chapters: vec![Chapter {
            id: "ch_01".to_string(),
            title: title.to_string(),
            blocks,
        }],
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_plain_txt_splits_paragraphs() {
        let ir = parse_plain_text_to_ir("Test", "Đoạn 1.\n\nĐoạn 2.\n\nĐoạn 3.");
        assert_eq!(ir.chapters[0].blocks.len(), 3);
    }

    #[test]
    fn read_plain_txt_splits_paragraphs_on_whitespace_only_lines() {
        let ir = parse_plain_text_to_ir("Test", "Đoạn 1.\r\n \t\r\nĐoạn 2.");
        assert!(matches!(
            ir.chapters[0].blocks.as_slice(),
            [Block::Paragraph { html_inline: first, .. }, Block::Paragraph { html_inline: second, .. }]
                if first == "Đoạn 1." && second == "Đoạn 2."
        ));
    }

    #[test]
    fn read_markdown_preserves_headings_emphasis_lists_tables() {
        let md = "# Chương 1\n\nXin **chào** *bạn*.\n\n- Mục 1\n- Mục 2\n\n| A | B |\n|---|---|\n| 1 | 2 |\n";
        let ir = parse_markdown_to_ir("Notes", md);
        assert!(matches!(
            &ir.chapters[0].blocks[0],
            Block::Heading { level: 1, text, .. } if text == "Chương 1"
        ));
        assert!(matches!(
            &ir.chapters[0].blocks[1],
            Block::Paragraph { html_inline, .. } if html_inline == "Xin <strong>chào</strong> <em>bạn</em>."
        ));
        assert!(matches!(
            &ir.chapters[0].blocks[2],
            Block::List { ordered: false, items } if items == &["Mục 1", "Mục 2"]
        ));
        assert!(matches!(
            &ir.chapters[0].blocks[3],
            Block::Table { headers, rows } if headers == &["A", "B"] && rows.len() == 1 && rows[0] == ["1", "2"]
        ));
    }
}
