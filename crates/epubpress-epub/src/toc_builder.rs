use std::sync::LazyLock;

use epubpress_core::{escape_xml, strip_html_tags, Block, BookIR, Chapter};
use regex::Regex;

const MAX_CHAPTER_BYTES: usize = 140 * 1024; // Giữ < 150 KB/file theo chuẩn Kindle/Savi 6S

static CHAPTER_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)^(phần|quyển|tập|chương|hồi|mục|part|chapter|lời nói đầu|mở đầu|lời kết|phụ lục)\b.*",
    )
    .expect("valid CHAPTER_RE")
});

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TocEntry {
    pub id: String,
    pub title: String,
    pub href: String,
    pub level: u8,
    pub ai_suggested: bool,
}

/// Lớp 1: sách chỉ có một chương thì dò tiêu đề "Chương/Phần/..." để tách thành nhiều chương.
/// Sách đã có nhiều chương được giữ nguyên.
pub fn split_single_chapter(ir: &mut BookIR) {
    if ir.chapters.len() == 1 {
        let single = ir.chapters.remove(0);
        let mut split_chapters: Vec<Chapter> = Vec::new();
        let mut current = Chapter {
            id: "ch_01".to_string(),
            title: single.title.clone(),
            blocks: Vec::new(),
        };

        for block in single.blocks {
            let detected_title = match &block {
                Block::Heading { level, text, .. } if *level <= 3 => Some(text.clone()),
                Block::Paragraph { html_inline, .. } => {
                    let plain = strip_html_tags(html_inline);
                    let trimmed = plain.trim();
                    if trimmed.chars().count() < 90 && CHAPTER_RE.is_match(trimmed) {
                        Some(trimmed.to_string())
                    } else {
                        None
                    }
                }
                _ => None,
            };

            if let Some(new_title) = detected_title {
                if !current.blocks.is_empty() {
                    split_chapters.push(current);
                }
                let next_idx = split_chapters.len() + 1;
                current = Chapter {
                    id: format!("ch_{next_idx:02}"),
                    title: new_title.clone(),
                    blocks: vec![Block::Heading {
                        level: 1,
                        text: new_title,
                        id: format!("h_ch_{next_idx}"),
                    }],
                };
            } else {
                current.blocks.push(block);
            }
        }
        if !current.blocks.is_empty() {
            split_chapters.push(current);
        }
        ir.chapters = split_chapters;
    }
}

/// Smart TOC Lớp 1 (kế thừa gốc hợp lệ) + Lớp 2 (Rust heuristic tách chương & giữ < 150 KB/chương).
pub fn build_smart_toc_l1_l2(ir: &mut BookIR) -> Vec<TocEntry> {
    split_single_chapter(ir);

    // Bảo vệ ngưỡng < 150 KB/file chương bằng cách cắt mềm theo ranh giới block nếu quá lớn
    let mut bounded_chapters = Vec::with_capacity(ir.chapters.len());
    for ch in ir.chapters.drain(..) {
        let mut part_blocks = Vec::new();
        let mut approx_bytes = 0usize;
        let mut part_num = 1usize;

        for b in ch.blocks {
            let b_len = estimate_block_bytes(&b);
            if !part_blocks.is_empty() && approx_bytes + b_len > MAX_CHAPTER_BYTES {
                let title = if part_num == 1 {
                    ch.title.clone()
                } else {
                    format!("{} (tiếp {part_num})", ch.title)
                };
                bounded_chapters.push(Chapter {
                    id: String::new(),
                    title,
                    blocks: std::mem::take(&mut part_blocks),
                });
                part_num += 1;
                approx_bytes = 0;
            }
            approx_bytes += b_len;
            part_blocks.push(b);
        }
        if !part_blocks.is_empty() {
            let title = if part_num == 1 {
                ch.title
            } else {
                format!("{} (tiếp {part_num})", ch.title)
            };
            bounded_chapters.push(Chapter {
                id: String::new(),
                title,
                blocks: part_blocks,
            });
        }
    }
    ir.chapters = bounded_chapters;

    ir.chapters
        .iter_mut()
        .enumerate()
        .map(|(i, ch)| {
            let idx = i + 1;
            ch.id = format!("chapter_{idx:02}");
            TocEntry {
                id: ch.id.clone(),
                title: ch.title.clone(),
                href: format!("chapter_{idx:02}.xhtml"),
                level: 1,
                ai_suggested: false,
            }
        })
        .collect()
}

fn estimate_block_bytes(block: &Block) -> usize {
    match block {
        Block::Heading { text, .. } => text.len() + 32,
        Block::Paragraph { html_inline, .. } => html_inline.len() + 24,
        Block::Blockquote { paragraphs } => paragraphs.iter().map(String::len).sum::<usize>() + 48,
        Block::Verse { lines } => lines.iter().map(String::len).sum::<usize>() + 48,
        Block::List { items, .. } => items.iter().map(String::len).sum::<usize>() + 48,
        Block::Table { headers, rows } => {
            headers.iter().map(String::len).sum::<usize>()
                + rows
                    .iter()
                    .flat_map(|r| r.iter())
                    .map(String::len)
                    .sum::<usize>()
                + 128
        }
        Block::Figure { caption, alt, .. } => {
            caption.as_ref().map(String::len).unwrap_or(0) + alt.len() + 96
        }
        Block::SceneBreak => 32,
    }
}

pub fn render_nav_xhtml(book_title: &str, entries: &[TocEntry]) -> String {
    let mut items = String::new();
    for e in entries {
        items.push_str(&format!(
            "      <li><a href=\"{}\">{}</a></li>\n",
            e.href,
            escape_xml(&e.title)
        ));
    }
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops" xml:lang="vi" lang="vi">
<head>
  <title>{title}</title>
  <link rel="stylesheet" type="text/css" href="style.css"/>
</head>
<body>
  <nav epub:type="toc" id="toc">
    <h1>Mục lục</h1>
    <ol>
{items}    </ol>
  </nav>
</body>
</html>"#,
        title = escape_xml(book_title),
    )
}

pub fn render_toc_ncx(book_uid: &str, book_title: &str, entries: &[TocEntry]) -> String {
    let mut nav_points = String::new();
    for (i, e) in entries.iter().enumerate() {
        let order = i + 1;
        nav_points.push_str(&format!(
            r#"    <navPoint id="navPoint-{order}" playOrder="{order}">
      <navLabel><text>{title}</text></navLabel>
      <content src="{href}"/>
    </navPoint>
"#,
            title = escape_xml(&e.title),
            href = e.href,
        ));
    }
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<ncx xmlns="http://www.daisy.org/z3986/2005/ncx/" version="2005-1">
  <head>
    <meta name="dtb:uid" content="{book_uid}"/>
    <meta name="dtb:depth" content="1"/>
  </head>
  <docTitle><text>{title}</text></docTitle>
  <navMap>
{nav_points}  </navMap>
</ncx>"#,
        title = escape_xml(book_title),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smart_toc_l2_splits_vietnamese_chapters() {
        let mut ir = BookIR {
            chapters: vec![Chapter {
                id: "ch_01".into(),
                title: "Full".into(),
                blocks: vec![
                    Block::Paragraph {
                        id: "p1".into(),
                        html_inline: "Lời nói đầu".into(),
                    },
                    Block::Paragraph {
                        id: "p2".into(),
                        html_inline: "Nội dung mở đầu.".into(),
                    },
                    Block::Paragraph {
                        id: "p3".into(),
                        html_inline: "Chương 1: Khởi đầu".into(),
                    },
                    Block::Paragraph {
                        id: "p4".into(),
                        html_inline: "Đoạn văn chương 1.".into(),
                    },
                    Block::Paragraph {
                        id: "p5".into(),
                        html_inline: "Chương 2: Hành trình".into(),
                    },
                    Block::Paragraph {
                        id: "p6".into(),
                        html_inline: "Đoạn văn chương 2.".into(),
                    },
                ],
            }],
            ..Default::default()
        };

        let entries = build_smart_toc_l1_l2(&mut ir);
        assert_eq!(entries.len(), 3);
        assert!(render_nav_xhtml("Sách", &entries).contains("chapter_03.xhtml"));
        assert!(render_toc_ncx("uid-1", "Sách", &entries).contains("navPoint-3"));
    }
}
