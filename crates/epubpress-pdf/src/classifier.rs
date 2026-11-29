#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PdfPageMode {
    DigitalText(String),
    NeedsVlmOcr,
}

/// Phân luồng Digital vs Scan + tôn trọng cờ "Ép VLM OCR (2 cột / Học thuật)".
pub fn classify_page_text(extracted_text: &str, force_vlm_ocr: bool) -> PdfPageMode {
    if force_vlm_ocr {
        return PdfPageMode::NeedsVlmOcr;
    }
    let cleaned = extracted_text.trim();
    if cleaned.chars().count() < 40 {
        PdfPageMode::NeedsVlmOcr
    } else {
        PdfPageMode::DigitalText(cleaned.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn honors_force_vlm_and_short_text_threshold() {
        let long_text = "Đây là một đoạn văn bản số dài hơn bốn mươi ký tự để kiểm tra phân luồng.";
        assert!(matches!(
            classify_page_text(long_text, false),
            PdfPageMode::DigitalText(_)
        ));
        assert_eq!(
            classify_page_text(long_text, true),
            PdfPageMode::NeedsVlmOcr
        );
        assert_eq!(
            classify_page_text("Trang 1", false),
            PdfPageMode::NeedsVlmOcr
        );
    }
}
