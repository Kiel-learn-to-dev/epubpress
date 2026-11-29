use std::sync::LazyLock;

use epubpress_core::{Block, BookIR};
use regex::Regex;

static TAG_SPLIT_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(<[^>]+>)").expect("valid TAG_SPLIT_RE"));
static SPACE_BEFORE_PUNCT_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\s+([,.;:?!])").expect("valid SPACE_BEFORE_PUNCT_RE"));
static NUM_UNIT_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(\d+)\s+(kg|g|km|m|cm|mm|MB|GB|PPI|px|em|%)").expect("valid NUM_UNIT_RE")
});

/// Chuẩn hóa Typogrify chuẩn Standard Ebooks chỉ trên text node (không phá thẻ HTML).
pub fn typogrify_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut last = 0usize;

    for m in TAG_SPLIT_RE.find_iter(input) {
        out.push_str(&transform_plain(&input[last..m.start()]));
        out.push_str(m.as_str());
        last = m.end();
    }
    out.push_str(&transform_plain(&input[last..]));
    out
}

fn transform_plain(s: &str) -> String {
    let mut t = s.replace("...", "…").replace("--", "—");
    t = SPACE_BEFORE_PUNCT_RE.replace_all(&t, "$1").into_owned();
    t = NUM_UNIT_RE.replace_all(&t, "$1\u{00A0}$2").into_owned();

    let mut quoted = String::with_capacity(t.len());
    let mut open = true;
    for ch in t.chars() {
        if ch == '"' {
            quoted.push(if open { '“' } else { '”' });
            open = !open;
        } else {
            quoted.push(ch);
        }
    }
    quoted
}

pub fn apply_typogrify(ir: &mut BookIR) {
    for ch in &mut ir.chapters {
        for block in &mut ch.blocks {
            if let Block::Paragraph { html_inline, .. } = block {
                *html_inline = typogrify_text(html_inline);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typogrify_preserves_html_attributes() {
        let input = r#"Anh nói "Xin chào..." -- nặng 10 kg , <a href="ch1.xhtml">xem</a> !"#;
        let out = typogrify_text(input);
        assert!(out.contains("“Xin chào…”"));
        assert!(out.contains('—'));
        assert!(out.contains("10\u{00A0}kg,"));
        assert!(out.contains(r#"<a href="ch1.xhtml">xem</a>!"#));
    }
}
