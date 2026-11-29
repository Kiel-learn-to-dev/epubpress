use std::fs;
use std::path::Path;

use epubpress_core::{Block, BookIR, BookMetadata, Chapter};

use crate::error::IngestError;
use crate::FormatReader;

pub struct MobiReader;

impl FormatReader for MobiReader {
    fn read_from_path(&self, path: &Path) -> Result<BookIR, IngestError> {
        let bytes = fs::read(path)?;
        parse_mobi_bytes(
            path.file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("MOBI Book"),
            &bytes,
        )
    }
}

/// Giải mã PalmDB / MOBI thuần Rust: kiểm tra cờ DRM (encryption_type != 0),
/// hỗ trợ nén PalmDOC LZ77 (compression = 2) và không nén (compression = 1).
pub fn parse_mobi_bytes(fallback_title: &str, bytes: &[u8]) -> Result<BookIR, IngestError> {
    if bytes.len() < 86 {
        return Err(IngestError::Parse(
            "File MOBI/PRC quá ngắn hoặc hỏng header".into(),
        ));
    }

    let num_records = u16::from_be_bytes([bytes[76], bytes[77]]) as usize;
    if num_records == 0 || bytes.len() < 78 + num_records * 8 {
        return Err(IngestError::Parse("Bảng record PalmDB không hợp lệ".into()));
    }

    let mut offsets = Vec::with_capacity(num_records);
    for i in 0..num_records {
        let pos = 78 + i * 8;
        let off = u32::from_be_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]])
            as usize;
        offsets.push(off);
    }

    let rec0_start = offsets[0];
    let rec0_end = offsets
        .get(1)
        .copied()
        .unwrap_or(bytes.len())
        .min(bytes.len());
    if rec0_start + 16 > rec0_end {
        return Err(IngestError::Parse("Record 0 MOBI bị cắt cụt".into()));
    }
    let rec0 = &bytes[rec0_start..rec0_end];

    let compression = u16::from_be_bytes([rec0[0], rec0[1]]);
    let text_record_count = u16::from_be_bytes([rec0[8], rec0[9]]) as usize;
    let encryption_type = u16::from_be_bytes([rec0[12], rec0[13]]);

    if encryption_type != 0 {
        return Err(IngestError::DrmProtected);
    }

    let mut raw_text = Vec::new();
    let max_rec = (1 + text_record_count).min(num_records);
    for i in 1..max_rec {
        let start = offsets[i];
        let end = offsets
            .get(i + 1)
            .copied()
            .unwrap_or(bytes.len())
            .min(bytes.len());
        if start >= end {
            continue;
        }
        let slice = &bytes[start..end];
        match compression {
            1 => raw_text.extend_from_slice(slice),
            2 => raw_text.extend_from_slice(&palmdoc_decompress(slice)),
            other => {
                return Err(IngestError::Parse(format!(
                    "Kiểu nén MOBI ({other}) chưa hỗ trợ (HUFFCDIC cần bổ sung bộ giải nén nâng cao)"
                )));
            }
        }
    }

    let decoded = String::from_utf8_lossy(&raw_text).into_owned();
    let mut blocks = Vec::new();
    for (idx, chunk) in decoded
        .split("\n\n")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .enumerate()
    {
        blocks.push(Block::Paragraph {
            id: format!("p_{}", idx + 1),
            html_inline: chunk.to_string(),
        });
    }

    Ok(BookIR {
        metadata: BookMetadata {
            title: fallback_title.to_string(),
            language: "vi".to_string(),
            ..Default::default()
        },
        chapters: vec![Chapter {
            id: "ch_01".to_string(),
            title: fallback_title.to_string(),
            blocks,
        }],
        ..Default::default()
    })
}

fn palmdoc_decompress(input: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len() * 2);
    let mut i = 0;
    while i < input.len() {
        let b = input[i];
        i += 1;
        match b {
            0x00 | 0x09..=0x7F => out.push(b),
            0x01..=0x08 => {
                let count = (b as usize).min(input.len().saturating_sub(i));
                out.extend_from_slice(&input[i..i + count]);
                i += count;
            }
            0x80..=0xBF => {
                if i >= input.len() {
                    break;
                }
                let next = input[i];
                i += 1;
                let pair = (((b as u16) << 8) | (next as u16)) & 0x3FFF;
                let distance = (pair >> 3) as usize;
                let length = ((pair & 0x07) + 3) as usize;
                if distance > 0 && distance <= out.len() {
                    for _ in 0..length {
                        let idx = out.len() - distance;
                        let val = out[idx];
                        out.push(val);
                    }
                }
            }
            0xC0..=0xFF => {
                out.push(b' ');
                out.push(b ^ 0x80);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mobi_reader_detects_drm_flag() {
        let mut buf = vec![0u8; 128];
        // num_records = 1 at offset 76..78
        buf[76] = 0;
        buf[77] = 1;
        // record 0 offset = 96 at offset 78..82
        buf[78..82].copy_from_slice(&96u32.to_be_bytes());
        // encryption_type = 2 at rec0 + 12..14
        buf[96 + 12..96 + 14].copy_from_slice(&2u16.to_be_bytes());

        let err = parse_mobi_bytes("DRM Book", &buf).unwrap_err();
        assert!(matches!(err, IngestError::DrmProtected));
    }

    #[test]
    fn mobi_reader_reads_uncompressed_record() {
        let text = b"Xin chao tu MOBI.";
        let rec0_off = 78 + 16; // 2 records * 8 bytes
        let rec1_off = rec0_off + 24;
        let mut buf = vec![0u8; rec1_off + text.len()];
        buf[76..78].copy_from_slice(&2u16.to_be_bytes());
        buf[78..82].copy_from_slice(&(rec0_off as u32).to_be_bytes());
        buf[86..90].copy_from_slice(&(rec1_off as u32).to_be_bytes());
        // compression = 1 (none), text_record_count = 1, encryption = 0
        buf[rec0_off..rec0_off + 2].copy_from_slice(&1u16.to_be_bytes());
        buf[rec0_off + 8..rec0_off + 10].copy_from_slice(&1u16.to_be_bytes());
        buf[rec1_off..].copy_from_slice(text);

        let ir = parse_mobi_bytes("TestMobi", &buf).unwrap();
        assert_eq!(ir.chapters[0].blocks.len(), 1);
    }
}
