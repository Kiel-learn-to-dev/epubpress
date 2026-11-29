use encoding_rs::{UTF_16BE, UTF_16LE, WINDOWS_1258};

use crate::error::IngestError;

/// Tự động giải mã UTF-8 (có/không BOM), UTF-16LE, UTF-16BE hoặc Windows-1258.
pub fn decode_text_bytes(bytes: &[u8]) -> Result<String, IngestError> {
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return std::str::from_utf8(&bytes[3..])
            .map(|s| s.to_string())
            .map_err(|e| IngestError::Parse(e.to_string()));
    }
    if bytes.starts_with(&[0xFF, 0xFE]) {
        let (cow, _, _) = UTF_16LE.decode(&bytes[2..]);
        return Ok(cow.into_owned());
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        let (cow, _, _) = UTF_16BE.decode(&bytes[2..]);
        return Ok(cow.into_owned());
    }
    if let Ok(utf8) = std::str::from_utf8(bytes) {
        return Ok(utf8.to_string());
    }
    let (cow, _, _) = WINDOWS_1258.decode(bytes);
    Ok(cow.into_owned())
}

/// Phát hiện dấu hiệu bảng mã tiếng Việt cũ TCVN3 hoặc VNI-Windows.
pub fn detect_legacy_vietnamese_encoding(sample: &str) -> Option<&'static str> {
    let tcvn3_markers = [
        "Céng hoµ",
        "x· héi",
        "ViÖt Nam",
        "Ch\u{AD}¬ng",
        "®\u{AD}îc",
        "kh«ng",
        "ng\u{AD}êi",
    ];
    let tcvn3_hits = tcvn3_markers
        .iter()
        .filter(|m| sample.contains(**m))
        .count();
    if tcvn3_hits >= 2 {
        return Some("TCVN3");
    }

    let vni_markers = [
        "Coäng hoøa",
        "Vieät Nam",
        "Chöông",
        "ñöôïc",
        "khoâng",
        "ngöôøi",
    ];
    let vni_hits = vni_markers.iter().filter(|m| sample.contains(**m)).count();
    if vni_hits >= 2 {
        return Some("VNI");
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_utf8_and_utf16le_bom() {
        let utf8_bom = b"\xEF\xBB\xBFXin ch\xC3\xA0o";
        assert_eq!(decode_text_bytes(utf8_bom).unwrap(), "Xin chào");

        let mut utf16 = vec![0xFFu8, 0xFE];
        for unit in "Hi".encode_utf16() {
            utf16.extend_from_slice(&unit.to_le_bytes());
        }
        assert_eq!(decode_text_bytes(&utf16).unwrap(), "Hi");

        let mut utf16_be = vec![0xFE, 0xFF];
        for unit in "Hi".encode_utf16() {
            utf16_be.extend_from_slice(&unit.to_be_bytes());
        }
        assert_eq!(decode_text_bytes(&utf16_be).unwrap(), "Hi");
    }

    #[test]
    fn decodes_windows_1258_and_detects_vni() {
        let windows_1258 = [0x58, 0x69, 0x6e, 0x20, 0xe0, 0x6f];
        assert_eq!(decode_text_bytes(&windows_1258).unwrap(), "Xin ào");
        assert_eq!(
            detect_legacy_vietnamese_encoding("Coäng hoøa Vieät Nam"),
            Some("VNI")
        );
    }

    #[test]
    fn detects_tcvn3_and_allows_unicode() {
        assert_eq!(
            detect_legacy_vietnamese_encoding("Céng hoµ x· héi chñ nghÜa ViÖt Nam"),
            Some("TCVN3")
        );
        assert_eq!(
            detect_legacy_vietnamese_encoding("Cộng hòa xã hội chủ nghĩa Việt Nam"),
            None
        );
    }
}
