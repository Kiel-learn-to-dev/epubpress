use epubpress_core::BookIR;
use epubpress_ingest::text_md::parse_markdown_to_ir;

/// Khâu các câu bị ngắt giữa trang N và trang N+1 trước khi đổ sang `BookIR`.
pub fn stitch_pages_markdown(page_markdowns: &[String]) -> String {
    let mut out = String::new();
    for page in page_markdowns {
        let trimmed = page.trim();
        if trimmed.is_empty() {
            continue;
        }
        if out.is_empty() {
            out.push_str(trimmed);
            continue;
        }
        let prev_last = out.trim_end().chars().last();
        let next_first = trimmed.chars().next();
        let ends_sentence = matches!(prev_last, Some('.' | '?' | '!' | ':' | '”' | '"' | '…'));
        let continues = next_first.map(|c| c.is_lowercase()).unwrap_or(false);

        if !ends_sentence && continues {
            out.push(' ');
            out.push_str(trimmed);
        } else {
            out.push_str("\n\n");
            out.push_str(trimmed);
        }
    }
    out
}

pub fn pdf_pages_to_book_ir(title: &str, page_markdowns: &[String]) -> BookIR {
    let stitched = stitch_pages_markdown(page_markdowns);
    let mut ir = parse_markdown_to_ir(title, &stitched);
    ir.normalize_all_nfc();
    ir
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stitcher_merges_sentence_across_page_boundary() {
        let pages = vec![
            "Quá trình chuyển đổi số giúp doanh nghiệp".to_string(),
            "tối ưu hóa chi phí vận hành.".to_string(),
        ];
        assert_eq!(
            stitch_pages_markdown(&pages),
            "Quá trình chuyển đổi số giúp doanh nghiệp tối ưu hóa chi phí vận hành."
        );
    }
}
