use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::LazyLock;

use epubpress_core::{
    compute_bytes_sha256, escape_xml, Block, BookIR, BookMetadata, Chapter, ImageAsset,
};
use kindling::huffcdic::{text_body, Huffdic};
use regex::{Captures, Regex};

use crate::epub_reader::extract_blocks_from_xhtml;
use crate::error::IngestError;
use crate::FormatReader;

mod kf8;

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

fn number(data: &[u8], offset: usize) -> Option<usize> {
    Some(u32::from_be_bytes(data.get(offset..offset.checked_add(4)?)?.try_into().ok()?) as usize)
}

fn word(data: &[u8], offset: usize) -> Option<usize> {
    Some(u16::from_be_bytes(data.get(offset..offset.checked_add(2)?)?.try_into().ok()?) as usize)
}

fn slice(data: &[u8], offset: usize, length: usize) -> Option<&[u8]> {
    data.get(offset..offset.checked_add(length)?)
}

fn invalid(message: &str) -> IngestError {
    IngestError::Parse(format!("MOBI: {message}"))
}

fn records(bytes: &[u8]) -> Result<Vec<&[u8]>, IngestError> {
    let count = word(bytes, 76)
        .filter(|&n| n != 0)
        .ok_or_else(|| invalid("bảng PalmDB trống"))?;
    let table_end = 78 + count * 8;
    let table = bytes
        .get(78..table_end)
        .ok_or_else(|| invalid("thiếu bảng PalmDB"))?;
    let offsets = table
        .chunks_exact(8)
        .map(|entry| number(entry, 0).unwrap())
        .chain(std::iter::once(bytes.len()))
        .collect::<Vec<_>>();
    offsets
        .windows(2)
        .map(|pair| {
            if pair[0] < table_end || pair[0] > pair[1] {
                return Err(invalid("vị trí record PalmDB không hợp lệ"));
            }
            bytes
                .get(pair[0]..pair[1])
                .ok_or_else(|| invalid("record PalmDB ngoài file"))
        })
        .collect()
}

fn exth_fields(header: &[u8]) -> Vec<(usize, &[u8])> {
    let Some(start) = number(header, 20).and_then(|length| length.checked_add(16)) else {
        return Vec::new();
    };
    let Some(exth) = header.get(start..).filter(|data| data.starts_with(b"EXTH")) else {
        return Vec::new();
    };
    let Some(exth) = number(exth, 4).and_then(|length| exth.get(..length)) else {
        return Vec::new();
    };
    let mut entries = Vec::new();
    let mut position = 12;
    for _ in 0..number(exth, 8).unwrap_or_default() {
        let Some((tag, length)) = number(exth, position).zip(number(exth, position + 4)) else {
            break;
        };
        let Some(data) = length
            .checked_sub(8)
            .and_then(|n| slice(exth, position + 8, n))
        else {
            break;
        };
        entries.push((tag, data));
        position += length;
    }
    entries
}

fn check_encryption(header: &[u8]) -> Result<(), IngestError> {
    match word(header, 12) {
        Some(0) => Ok(()),
        Some(_) => Err(IngestError::DrmProtected),
        None => Err(invalid("thiếu header PalmDOC")),
    }
}

fn decode(data: &[u8], encoding: usize) -> String {
    if encoding == 1252 {
        encoding_rs::WINDOWS_1252.decode(data).0.into_owned()
    } else {
        String::from_utf8_lossy(data).into_owned()
    }
}

fn image_assets(
    records: &[&[u8]],
    first: usize,
    cover_offset: Option<usize>,
) -> (Vec<ImageAsset>, Option<ImageAsset>, HashMap<String, String>) {
    let mut assets = Vec::new();
    let mut cover = None;
    let mut paths = HashMap::new();
    for (offset, &data) in records.get(first..).unwrap_or_default().iter().enumerate() {
        let Ok(format) = image::guess_format(data) else {
            continue;
        };
        let Ok(image) = image::load_from_memory_with_format(data, format) else {
            continue;
        };
        let id = format!("mobi_img_{}", offset + 1);
        let asset = ImageAsset {
            id: id.clone(),
            media_type: format.to_mime_type().to_string(),
            data: data.to_vec(),
            width: image.width(),
            height: image.height(),
            sha256: compute_bytes_sha256(data),
            excluded: false,
        };
        paths.insert(id, asset.id.clone());
        if cover_offset == Some(offset) {
            cover = Some(asset.clone());
        }
        assets.push(asset);
    }
    (assets, cover, paths)
}

fn normalize_image_sources(html: &str, paths: &HashMap<String, String>) -> String {
    static IMAGE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r#"(?i)<(?:img|(?:svg:)?image)\b[^>]*?\b(?:recindex|src|href)\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s/>]+))[^>]*>"#,
        )
        .expect("valid MOBI image pattern")
    });
    IMAGE
        .replace_all(html, |caps: &Captures<'_>| {
            let value = (1..=3).find_map(|i| caps.get(i)).unwrap().as_str();
            let index = if let Some(uri) = value.strip_prefix("kindle:embed:") {
                usize::from_str_radix(uri.split('?').next().unwrap_or_default(), 32).ok()
            } else {
                value.parse().ok()
            };
            let id = index.map(|n| format!("mobi_img_{n}"));
            match id.filter(|id| paths.contains_key(id)) {
                Some(id) => format!(r#"<img src="{id}" />"#),
                None => caps[0].to_string(),
            }
        })
        .into_owned()
}

/// Read DRM-free PalmDOC, MOBI and KF8 records into the shared book model.
pub fn parse_mobi_bytes(fallback_title: &str, bytes: &[u8]) -> Result<BookIR, IngestError> {
    let records = records(bytes)?;
    let original = records[0];
    check_encryption(original)?;
    let original_fields = exth_fields(original);
    let section = original_fields
        .iter()
        .find(|(tag, _)| *tag == 121)
        .and_then(|(_, value)| number(value, 0))
        .filter(|&index| index != u32::MAX as usize)
        .unwrap_or(0);
    let header = records
        .get(section)
        .ok_or_else(|| invalid("thiếu header KF8"))?;
    check_encryption(header)?;
    let has_mobi = header.get(16..20) == Some(b"MOBI");
    let encoding = number(header, 28).filter(|_| has_mobi).unwrap_or(65001);
    let version = number(header, 36).filter(|_| has_mobi).unwrap_or_default();
    let count = word(header, 8).ok_or_else(|| invalid("thiếu số record văn bản"))?;
    let text_records = records
        .get(section + 1..section + 1 + count)
        .ok_or_else(|| invalid("thiếu record văn bản"))?;
    let flags = number(header, 20)
        .filter(|&len| len >= 228 && has_mobi)
        .and_then(|_| word(header, 242))
        .unwrap_or_default() as u32;
    let compression = word(header, 0).unwrap_or_default();
    let huff = if compression == 17480 {
        let decoder = Huffdic::load(&records, section).map_err(|e| invalid(&e.to_string()))?;
        Some(decoder.ok_or_else(|| invalid("thiếu bảng HUFF/CDIC"))?)
    } else {
        None
    };
    let mut text = Vec::new();
    for record in text_records {
        let body = text_body(record, flags);
        match compression {
            1 => text.extend_from_slice(body),
            2 => text.extend(palmdoc_decompress(body)),
            17480 => text.extend(
                huff.as_ref()
                    .unwrap()
                    .decompress(body)
                    .map_err(|e| invalid(&e.to_string()))?,
            ),
            _ => return Err(invalid("kiểu nén không hỗ trợ")),
        }
    }
    let fields = exth_fields(header);
    let values = |tag| {
        fields
            .iter()
            .chain(&original_fields)
            .filter(move |(id, _)| *id == tag)
            .map(|(_, data)| *data)
    };
    let title = values(503)
        .next()
        .or_else(|| {
            number(header, 84)
                .zip(number(header, 88))
                .and_then(|(offset, len)| has_mobi.then(|| slice(header, offset, len)).flatten())
        })
        .map(|data| decode(data, encoding))
        .filter(|title| !title.trim().is_empty())
        .unwrap_or_else(|| fallback_title.to_string());
    let mut authors = Vec::new();
    for author in values(100).map(|data| decode(data, encoding)) {
        if !authors.contains(&author) {
            authors.push(author);
        }
    }
    let first_image = number(original, 108)
        .filter(|&n| n > 0 && n < records.len())
        .or_else(|| number(header, 108).and_then(|n| section.checked_add(n)))
        .filter(|_| has_mobi)
        .unwrap_or(records.len());
    let cover_offset = values(201).next().and_then(|data| number(data, 0));
    let (assets, cover, paths) = image_assets(&records, first_image, cover_offset);
    let documents = if version >= 8 {
        kf8::sections(&records, section, header, &text)?
    } else {
        vec![text]
    };
    let mut counter = 0;
    let mut chapters = Vec::new();
    static PAGE_BREAK: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)<mbp:pagebreak\b[^>]*>").expect("valid MOBI page break"));
    for document in documents {
        let html = decode(&document, encoding);
        let html = normalize_image_sources(html.trim_end_matches('\0'), &paths);
        for part in PAGE_BREAK.split(&html) {
            let (heading, mut blocks) = extract_blocks_from_xhtml(part, &paths, &mut counter);
            if blocks.is_empty() && !part.contains('<') && !part.trim().is_empty() {
                counter += 1;
                blocks.push(Block::Paragraph {
                    id: format!("p_{counter}"),
                    html_inline: escape_xml(part.trim()),
                });
            }
            if !blocks.is_empty() {
                chapters.push(Chapter {
                    id: format!("ch_{:02}", chapters.len() + 1),
                    title: heading.unwrap_or_else(|| title.clone()),
                    blocks,
                });
            }
        }
    }
    Ok(BookIR {
        metadata: BookMetadata {
            title,
            authors,
            publisher: values(101).next().map(|data| decode(data, encoding)),
            language: values(524)
                .next()
                .map_or_else(|| "vi".to_string(), |data| decode(data, encoding)),
            ..Default::default()
        },
        chapters,
        assets,
        cover,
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
    fn reads_huffcdic_mobi_and_reconstructs_palmdoc_kf8() {
        for (filename, heading) in [("sample.mobi", "MOBI"), ("sample.azw3", "KF8")] {
            let path = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures")
                .join(filename);
            let (_, ir) = crate::ingest_file(&path).unwrap();
            assert_eq!(ir.metadata.title, "Sách mẫu");
            assert_eq!(ir.metadata.authors, ["Tác giả"]);
            assert_eq!(ir.chapters.len(), 1);
            assert_eq!(ir.chapters[0].title, heading);
            assert!(
                matches!(&ir.chapters[0].blocks[1], Block::Paragraph { html_inline, .. } if html_inline == "Nội dung")
            );
            assert!(
                matches!(&ir.chapters[0].blocks[2], Block::Figure { asset_id, .. } if asset_id == "mobi_img_2")
            );
            assert_eq!(ir.assets.len(), 2);
            assert_eq!(ir.cover.unwrap().id, "mobi_img_1");
        }
    }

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
