use ttf_parser::Face;

use crate::error::EpubError;

/// Đủ chính xác 146 ký tự nguyên âm tiếng Việt (12 nguyên âm gốc + 132 nguyên âm có dấu hoa/thường + đ/Đ).
pub const VIETNAMESE_146_CHARS: &str = concat!(
    "AÁÀẢÃẠÂẤẦẨẪẬĂẮẰẲẴẶ",
    "EÉÈẺẼẸÊẾỀỂỄỆ",
    "IÍÌỈĨỊ",
    "OÓÒỎÕỌÔỐỒỔỖỘƠỚỜỞỠỢ",
    "UÚÙỦŨỤƯỨỪỬỮỰ",
    "YÝỲỶỸỴ",
    "Đ",
    "aáàảãạâấầẩẫậăắằẳẵặ",
    "eéèẻẽẹêếềểễệ",
    "iíìỉĩị",
    "oóòỏõọôốồổỗộơớờởỡợ",
    "uúùủũụưứừửữự",
    "yýỳỷỹỵ",
    "đ"
);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontAuditResult {
    pub is_variable_font: bool,
    pub missing_chars: Vec<char>,
}

impl FontAuditResult {
    pub fn is_valid(&self) -> bool {
        !self.is_variable_font && self.missing_chars.is_empty()
    }
}

/// Quét bảng `cmap` và `fvar` của file Static TTF bằng `ttf-parser`.
pub fn audit_ttf_font(ttf_bytes: &[u8]) -> Result<FontAuditResult, EpubError> {
    let face = Face::parse(ttf_bytes, 0)
        .map_err(|e| EpubError::InvalidFont(format!("Không parse được TTF: {e}")))?;

    let is_variable_font = face.is_variable();
    let mut missing_chars = Vec::new();

    for ch in VIETNAMESE_146_CHARS.chars() {
        if face.glyph_index(ch).is_none() {
            missing_chars.push(ch);
        }
    }

    Ok(FontAuditResult {
        is_variable_font,
        missing_chars,
    })
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn vietnamese_charset_has_exactly_146_unique_chars() {
        let chars: Vec<char> = VIETNAMESE_146_CHARS.chars().collect();
        let unique: HashSet<char> = chars.iter().copied().collect();
        assert_eq!(chars.len(), 146);
        assert_eq!(unique.len(), 146);
        for ch in "ẾỀỂỄỆẮẰẲẴẶỚỜỞỠỢỨỪỬỮỰđĐ".chars() {
            assert!(unique.contains(&ch), "Thiếu ký tự {ch}");
        }
    }

    #[test]
    fn font_gate_passes_bundled_static_ttf() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/assets/fonts");
        let mut families = 0;
        for entry in std::fs::read_dir(&root).expect("fonts dir") {
            let dir = entry.expect("entry").path();
            if !dir.is_dir() {
                continue;
            }
            families += 1;
            for file in [
                "Medium.ttf",
                "MediumItalic.ttf",
                "Bold.ttf",
                "BoldItalic.ttf",
            ] {
                let path = dir.join(file);
                let bytes = std::fs::read(&path).unwrap_or_else(|_| panic!("thiếu {path:?}"));
                let audit = audit_ttf_font(&bytes).expect("parse ttf");
                assert!(!audit.is_variable_font, "{path:?} là Variable Font");
                assert!(
                    audit.missing_chars.is_empty(),
                    "{path:?} thiếu dấu: {:?}",
                    audit.missing_chars
                );
            }
        }
        assert_eq!(families, 7, "cần đủ 7 họ font trong app/assets/fonts");
    }
}
