use unicode_normalization::UnicodeNormalization;

use crate::book_ir::{Block, BookIR};

pub fn normalize_nfc(input: &str) -> String {
    input.nfc().collect()
}

fn normalize_opt(opt: &mut Option<String>) {
    if let Some(s) = opt.as_mut() {
        *s = normalize_nfc(s);
    }
}

fn normalize_vec(items: &mut [String]) {
    for item in items.iter_mut() {
        *item = normalize_nfc(item);
    }
}

impl BookIR {
    pub fn normalize_all_nfc(&mut self) {
        self.metadata.title = normalize_nfc(&self.metadata.title);
        normalize_opt(&mut self.metadata.subtitle);
        normalize_vec(&mut self.metadata.authors);
        self.metadata.language = normalize_nfc(&self.metadata.language);
        normalize_opt(&mut self.metadata.publisher);
        normalize_opt(&mut self.metadata.series);

        for chapter in &mut self.chapters {
            chapter.title = normalize_nfc(&chapter.title);
            for block in &mut chapter.blocks {
                match block {
                    Block::Heading { text, .. } => *text = normalize_nfc(text),
                    Block::Paragraph { html_inline, .. } => {
                        *html_inline = normalize_nfc(html_inline);
                    }
                    Block::Blockquote { paragraphs } => normalize_vec(paragraphs),
                    Block::Verse { lines } => normalize_vec(lines),
                    Block::List { items, .. } => normalize_vec(items),
                    Block::Table { headers, rows } => {
                        normalize_vec(headers);
                        for row in rows.iter_mut() {
                            normalize_vec(row);
                        }
                    }
                    Block::Figure { caption, alt, .. } => {
                        normalize_opt(caption);
                        *alt = normalize_nfc(alt);
                    }
                    Block::SceneBreak => {}
                }
            }
        }

        for footnote in &mut self.footnotes {
            footnote.label = normalize_nfc(&footnote.label);
            footnote.content_html = normalize_nfc(&footnote.content_html);
        }

        normalize_vec(&mut self.protected_terms);
        normalize_vec(&mut self.stripped_artifacts);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::book_ir::{BookMetadata, Chapter, Footnote};

    #[test]
    fn normalize_nfc_converts_decomposed_vietnamese() {
        let nfd = "E\u{0302}\u{0301} A\u{0306}\u{0301} O\u{0302}\u{0309} u\u{031B}\u{0303} e\u{0302}\u{0323} o\u{031B}\u{0309}";
        let expected_nfc = "\u{1EBE} \u{1EAE} \u{1ED4} \u{1EEF} \u{1EC7} \u{1EDF}";
        assert_eq!(normalize_nfc(nfd), expected_nfc);
    }

    #[test]
    fn book_ir_normalize_all_nfc_updates_nested_blocks() {
        let nfd_e = "E\u{0302}\u{0301}";
        let nfc_e = "\u{1EBE}";

        let mut ir = BookIR {
            metadata: BookMetadata {
                title: format!("Tiêu đề {nfd_e}"),
                ..Default::default()
            },
            chapters: vec![Chapter {
                id: "c1".to_string(),
                title: format!("Chương {nfd_e}"),
                blocks: vec![
                    Block::Paragraph {
                        id: "p1".to_string(),
                        html_inline: format!("Đoạn {nfd_e}"),
                    },
                    Block::Table {
                        headers: vec![format!("Cột {nfd_e}")],
                        rows: vec![vec![format!("Ô {nfd_e}")]],
                    },
                ],
            }],
            footnotes: vec![Footnote {
                id: "fn1".to_string(),
                label: "1".to_string(),
                content_html: format!("Ghi chú {nfd_e}"),
            }],
            ..Default::default()
        };

        ir.normalize_all_nfc();
        assert_eq!(ir.metadata.title, format!("Tiêu đề {nfc_e}"));
        assert_eq!(ir.chapters[0].title, format!("Chương {nfc_e}"));
        assert_eq!(ir.footnotes[0].content_html, format!("Ghi chú {nfc_e}"));
        match &ir.chapters[0].blocks[0] {
            Block::Paragraph { html_inline, .. } => {
                assert_eq!(html_inline, &format!("Đoạn {nfc_e}"));
            }
            other => panic!("unexpected block: {other:?}"),
        }
        match &ir.chapters[0].blocks[1] {
            Block::Table { headers, rows } => {
                assert_eq!(headers[0], format!("Cột {nfc_e}"));
                assert_eq!(rows[0][0], format!("Ô {nfc_e}"));
            }
            other => panic!("unexpected block: {other:?}"),
        }
    }
}
