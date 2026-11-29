/// Escape các ký tự đặc biệt XML/XHTML (`&`, `<`, `>`, `"`, `'`).
pub fn escape_xml(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Bóc toàn bộ thẻ HTML `<...>` theo máy trạng thái O(n), không tốn chi phí biên dịch Regex.
pub fn strip_html_tags(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut in_tag = false;
    for ch in input.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out
}

/// Kiểm tra chuỗi có kết thúc bằng dấu kết câu chuẩn tiếng Việt/Anh hay không.
pub fn ends_with_sentence_punct(s: &str) -> bool {
    matches!(
        s.trim_end().chars().last(),
        Some('.' | '?' | '!' | ':' | '”' | '"' | '…' | '»')
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escape_xml_and_strip_tags_work() {
        assert_eq!(
            escape_xml(r#"A & <B> "C""#),
            "A &amp; &lt;B&gt; &quot;C&quot;"
        );
        assert_eq!(strip_html_tags("<span>Xin <b>chào</b></span>"), "Xin chào");
        assert!(ends_with_sentence_punct("Kết câu."));
        assert!(!ends_with_sentence_punct("Chưa kết"));
    }
}
