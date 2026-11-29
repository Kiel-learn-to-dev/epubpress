use epubpress_core::{ends_with_sentence_punct, strip_html_tags, Block, BookIR};

/// Khâu 2 đoạn `<p>` liền kề bị ngắt dòng cứng từ PDF (không dùng Regex, O(n)).
pub fn reflow_hard_line_breaks(ir: &mut BookIR) -> usize {
    let mut merged = 0usize;

    for ch in &mut ir.chapters {
        let mut out: Vec<Block> = Vec::with_capacity(ch.blocks.len());
        for block in ch.blocks.drain(..) {
            if let (
                Some(Block::Paragraph {
                    html_inline: prev_html,
                    ..
                }),
                Block::Paragraph {
                    html_inline: next_html,
                    ..
                },
            ) = (out.last_mut(), &block)
            {
                let prev_plain = strip_html_tags(prev_html);
                let next_plain = strip_html_tags(next_html);
                let next_first = next_plain.trim_start().chars().next();
                let continues_sentence = next_first
                    .map(|c| c.is_lowercase() || matches!(c, ',' | ';' | ')' | ']'))
                    .unwrap_or(false);

                if !ends_with_sentence_punct(&prev_plain) && continues_sentence {
                    prev_html.push(' ');
                    prev_html.push_str(next_html.trim_start());
                    merged += 1;
                    continue;
                }
            }
            out.push(block);
        }
        ch.blocks = out;
    }

    merged
}

#[cfg(test)]
mod tests {
    use epubpress_core::Chapter;

    use super::*;

    #[test]
    fn reflow_merges_broken_vietnamese_sentence_only() {
        let mut ir = BookIR {
            chapters: vec![Chapter {
                id: "c1".into(),
                title: "C1".into(),
                blocks: vec![
                    Block::Paragraph {
                        id: "p1".into(),
                        html_inline: "Hôm nay trời rất".into(),
                    },
                    Block::Paragraph {
                        id: "p2".into(),
                        html_inline: "đẹp và mát mẻ.".into(),
                    },
                    Block::Paragraph {
                        id: "p3".into(),
                        html_inline: "Ngày mai tôi đi học.".into(),
                    },
                ],
            }],
            ..Default::default()
        };
        let merged = reflow_hard_line_breaks(&mut ir);
        assert_eq!(merged, 1);
        assert_eq!(ir.chapters[0].blocks.len(), 2);
    }
}
