use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use epubpress_core::{strip_html_tags, Block, BookIR};
use regex::Regex;

static PAGE_NUM_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(\d{1,4}|trang\s+\d{1,4}|-\s*\d{1,4}\s*-|page\s+\d{1,4})$")
        .expect("valid PAGE_NUM_RE")
});

/// Quét đoạn < 80 ký tự lặp >= 4 lần hoặc số trang đứng lẻ, xóa tự động và ghi log.
pub fn strip_repeated_headers_and_page_numbers(ir: &mut BookIR) -> usize {
    let mut freq: HashMap<String, usize> = HashMap::new();
    for ch in &ir.chapters {
        for block in &ch.blocks {
            if let Block::Paragraph { html_inline, .. } = block {
                let plain = strip_html_tags(html_inline);
                let trimmed = plain.trim();
                if !trimmed.is_empty() && trimmed.chars().count() < 80 {
                    *freq.entry(trimmed.to_string()).or_insert(0) += 1;
                }
            }
        }
    }

    let mut removed_count = 0usize;
    let mut logged: HashSet<String> = ir.stripped_artifacts.iter().cloned().collect();

    for ch in &mut ir.chapters {
        ch.blocks.retain(|block| {
            let Block::Paragraph { html_inline, .. } = block else {
                return true;
            };
            let plain = strip_html_tags(html_inline);
            let trimmed = plain.trim();
            let is_repeated = freq.get(trimmed).copied().unwrap_or(0) >= 4;
            let is_page_num = PAGE_NUM_RE.is_match(trimmed);

            if is_repeated || is_page_num {
                removed_count += 1;
                if logged.insert(trimmed.to_string()) {
                    ir.stripped_artifacts.push(trimmed.to_string());
                }
                false
            } else {
                true
            }
        });
    }

    removed_count
}

#[cfg(test)]
mod tests {
    use epubpress_core::Chapter;

    use super::*;

    #[test]
    fn strip_artifacts_removes_repeated_headers_and_page_nums() {
        let mut blocks = Vec::new();
        for i in 0..5 {
            blocks.push(Block::Paragraph {
                id: format!("h{i}"),
                html_inline: "Đắc Nhân Tâm - Dale Carnegie".into(),
            });
        }
        blocks.push(Block::Paragraph {
            id: "n1".into(),
            html_inline: "12".into(),
        });
        blocks.push(Block::Paragraph {
            id: "n2".into(),
            html_inline: "Trang 45".into(),
        });
        blocks.push(Block::Paragraph {
            id: "n3".into(),
            html_inline: "- 99 -".into(),
        });
        blocks.push(Block::Paragraph {
            id: "k1".into(),
            html_inline: "Đúng vậy.".into(),
        });
        blocks.push(Block::Paragraph {
            id: "k2".into(),
            html_inline: "Đúng vậy.".into(),
        });

        let mut ir = BookIR {
            chapters: vec![Chapter {
                id: "c1".into(),
                title: "C1".into(),
                blocks,
            }],
            ..Default::default()
        };

        let removed = strip_repeated_headers_and_page_numbers(&mut ir);
        assert_eq!(removed, 8);
        assert_eq!(ir.chapters[0].blocks.len(), 2);
        assert!(ir
            .stripped_artifacts
            .contains(&"Đắc Nhân Tâm - Dale Carnegie".to_string()));
    }
}
