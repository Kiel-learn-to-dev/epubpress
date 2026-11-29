use std::sync::LazyLock;

use epubpress_core::{Block, BookIR};
use regex::Regex;

static TAG_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<(/?)([a-z0-9:]+)([^>]*)>").expect("valid TAG_RE"));
static HREF_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?i)href\s*=\s*["']([^"']+)["']"#).expect("valid HREF_RE"));

/// Lột sạch thẻ `<span>`, `<div>`, `<font>`, thuộc tính `style`, `class="calibre*"`, màu cứng;
/// chỉ giữ whitelist inline ngữ nghĩa: `em`, `strong`, `code`, `sup`, `sub`, `a` (noteref).
pub fn nuclear_strip_inline_html(raw_html: &str) -> String {
    let out = TAG_RE.replace_all(raw_html, |caps: &regex::Captures<'_>| {
        let closing = &caps[1];
        let tag = caps[2].to_lowercase();
        let attrs = &caps[3];

        match tag.as_str() {
            "em" | "i" => format!("<{closing}em>"),
            "strong" | "b" => format!("<{closing}strong>"),
            "code" => format!("<{closing}code>"),
            "sup" => format!("<{closing}sup>"),
            "sub" => format!("<{closing}sub>"),
            "a" => {
                if !closing.is_empty() {
                    "</a>".to_string()
                } else if let Some(href) = HREF_RE.captures(attrs) {
                    if attrs.contains("noteref") {
                        format!(r#"<a epub:type="noteref" href="{}">"#, &href[1])
                    } else {
                        format!(r#"<a href="{}">"#, &href[1])
                    }
                } else {
                    String::new()
                }
            }
            _ => String::new(),
        }
    });

    out.trim().to_string()
}

pub fn apply_nuclear_strip(ir: &mut BookIR) {
    for ch in &mut ir.chapters {
        for block in &mut ch.blocks {
            if let Block::Paragraph { html_inline, .. } = block {
                *html_inline = nuclear_strip_inline_html(html_inline);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nuclear_strip_removes_calibre_junk_keeps_semantic() {
        let dirty = r#"<span class="calibre4" style="color:#000;position:absolute">Xin <strong>chào</strong> <em>bạn</em></span>"#;
        assert_eq!(
            nuclear_strip_inline_html(dirty),
            "Xin <strong>chào</strong> <em>bạn</em>"
        );
    }
}
