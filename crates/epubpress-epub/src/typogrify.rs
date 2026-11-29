use std::sync::LazyLock;

use epubpress_core::{Block, BookIR};
use regex::Regex;

static TAG_SPLIT_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(<[^>]+>)").expect("valid TAG_SPLIT_RE"));
static SPACE_BEFORE_PUNCT_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\s+([,.;:?!])").expect("valid SPACE_BEFORE_PUNCT_RE"));
static NUM_PERCENT_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(\d+)\s+%").expect("valid NUM_PERCENT_RE"));
static NUM_UNIT_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(\d+)\s+(kg|g|km|m|cm|mm|MB|GB|PPI|px|em)\b").expect("valid NUM_UNIT_RE")
});

/// Chuẩn hóa Typogrify chuẩn Standard Ebooks chỉ trên text node (không phá thẻ HTML).
/// Trạng thái ngoặc kép mở/đóng được giữ xuyên suốt các text node trong cùng một chuỗi.
pub fn typogrify_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut last = 0usize;
    let mut quote_open = true;

    for m in TAG_SPLIT_RE.find_iter(input) {
        out.push_str(&transform_plain(&input[last..m.start()], &mut quote_open));
        out.push_str(m.as_str());
        last = m.end();
    }
    out.push_str(&transform_plain(&input[last..], &mut quote_open));
    out
}

fn transform_plain(s: &str, quote_open: &mut bool) -> String {
    let mut t = s
        .replace("...", "…")
        .replace(" -- ", "—")
        .replace("--", "—");
    t = t.replace(" — ", "—");
    t = SPACE_BEFORE_PUNCT_RE.replace_all(&t, "$1").into_owned();
    t = NUM_UNIT_RE.replace_all(&t, "$1\u{00A0}$2").into_owned();
    t = NUM_PERCENT_RE.replace_all(&t, "$1\u{00A0}%").into_owned();

    let mut quoted = String::with_capacity(t.len());
    for ch in t.chars() {
        if ch == '"' {
            quoted.push(if *quote_open { '“' } else { '”' });
            *quote_open = !*quote_open;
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
        // ngoặc kép bao quanh thẻ inline vẫn mở/đóng đúng cặp
        assert_eq!(
            typogrify_text(r#""<em>Chào</em>" bạn"#),
            "“<em>Chào</em>” bạn"
        );
        // không dính nhầm đơn vị vào từ tiếng Việt, % có nbsp
        assert_eq!(typogrify_text("3 mèo, 100 %"), "3 mèo, 100\u{00A0}%");
    }
}
