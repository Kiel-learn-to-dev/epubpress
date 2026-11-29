use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::sync::LazyLock;

use epubpress_core::{
    compute_bytes_sha256, strip_html_tags, Block, BookIR, BookMetadata, Chapter, ImageAsset,
};

static OPF_PATH_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"full-path\s*=\s*["']([^"']+)["']"#).expect("valid OPF_PATH_RE"));
static BODY_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<body[^>]*>(.*)</body>").expect("valid BODY_RE"));
static BLOCK_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?is)<(h[1-6]|p|blockquote|img)\b([^>]*)>(.*?)</(?:h[1-6]|p|blockquote)>|<img\b([^>]*)/?>").expect("valid BLOCK_RE")
});
static SRC_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?i)src\s*=\s*["']([^"']+)["']"#).expect("valid SRC_RE"));
use quick_xml::events::Event;
use quick_xml::Reader;
use regex::Regex;
use zip::ZipArchive;

use crate::error::IngestError;
use crate::FormatReader;

pub struct EpubReader;

impl FormatReader for EpubReader {
    fn read_from_path(&self, path: &Path) -> Result<BookIR, IngestError> {
        let file = File::open(path)?;
        let mut archive = ZipArchive::new(file)?;

        // 1. Kiểm tra DRM trong META-INF/encryption.xml
        if let Ok(mut enc_file) = archive.by_name("META-INF/encryption.xml") {
            let mut xml = String::new();
            enc_file.read_to_string(&mut xml)?;
            if xml.contains("EncryptedData") && !xml.contains("http://www.idpf.org/2008/embedding")
            {
                return Err(IngestError::DrmProtected);
            }
        }

        // 2. Đọc META-INF/container.xml tìm đường dẫn OPF
        let opf_path = {
            let mut container = archive
                .by_name("META-INF/container.xml")
                .map_err(|_| IngestError::Parse("Thiếu META-INF/container.xml".into()))?;
            let mut xml = String::new();
            container.read_to_string(&mut xml)?;
            extract_opf_path(&xml)
                .ok_or_else(|| IngestError::Parse("Không tìm thấy full-path OPF".into()))?
        };

        let opf_dir = Path::new(&opf_path)
            .parent()
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_default();

        // 3. Parse OPF: metadata, manifest, spine
        let opf_xml = read_zip_string(&mut archive, &opf_path)?;
        let (metadata, manifest, spine, cover_id) = parse_opf(&opf_xml);

        // 4. Trích xuất ảnh & bìa từ manifest
        let mut assets = Vec::new();
        let mut cover = None;
        let mut href_to_asset_id: HashMap<String, String> = HashMap::new();

        for (id, (href, media_type)) in &manifest {
            if !media_type.starts_with("image/") {
                continue;
            }
            let full_path = join_zip_path(&opf_dir, href);
            if let Ok(bytes) = read_zip_bytes(&mut archive, &full_path) {
                let (w, h) = image::load_from_memory(&bytes)
                    .map(|img| (img.width(), img.height()))
                    .unwrap_or((0, 0));
                let asset = ImageAsset {
                    id: id.clone(),
                    media_type: media_type.clone(),
                    sha256: compute_bytes_sha256(&bytes),
                    data: bytes,
                    width: w,
                    height: h,
                    excluded: false,
                };
                href_to_asset_id.insert(href.clone(), id.clone());
                if cover_id.as_deref() == Some(id.as_str()) {
                    cover = Some(asset);
                } else {
                    assets.push(asset);
                }
            }
        }

        // 5. Đọc các file XHTML theo spine
        let mut chapters = Vec::new();
        let mut p_counter = 0usize;
        for (idx, itemref) in spine.iter().enumerate() {
            let Some((href, media_type)) = manifest.get(itemref) else {
                continue;
            };
            if !media_type.contains("html") {
                continue;
            }
            let full_path = join_zip_path(&opf_dir, href);
            let Ok(xhtml) = read_zip_string(&mut archive, &full_path) else {
                continue;
            };
            let (ch_title, blocks) =
                extract_blocks_from_xhtml(&xhtml, &href_to_asset_id, &mut p_counter);
            if !blocks.is_empty() {
                chapters.push(Chapter {
                    id: format!("ch_{:02}", idx + 1),
                    title: ch_title.unwrap_or_else(|| format!("Chương {}", idx + 1)),
                    blocks,
                });
            }
        }

        Ok(BookIR {
            metadata,
            cover,
            chapters,
            assets,
            ..Default::default()
        })
    }
}

fn read_zip_string(archive: &mut ZipArchive<File>, name: &str) -> Result<String, IngestError> {
    let mut f = archive.by_name(name)?;
    let mut s = String::new();
    f.read_to_string(&mut s)?;
    Ok(s)
}

fn read_zip_bytes(archive: &mut ZipArchive<File>, name: &str) -> Result<Vec<u8>, IngestError> {
    let mut f = archive.by_name(name)?;
    let mut buf = Vec::new();
    f.read_to_end(&mut buf)?;
    Ok(buf)
}

fn join_zip_path(base: &str, rel: &str) -> String {
    if base.is_empty() {
        rel.trim_start_matches('/').to_string()
    } else {
        format!(
            "{}/{}",
            base.trim_end_matches('/'),
            rel.trim_start_matches('/')
        )
    }
}

fn extract_opf_path(xml: &str) -> Option<String> {
    OPF_PATH_RE.captures(xml).map(|c| c[1].to_string())
}

type ManifestMap = HashMap<String, (String, String)>;

fn parse_opf(opf_xml: &str) -> (BookMetadata, ManifestMap, Vec<String>, Option<String>) {
    let mut reader = Reader::from_str(opf_xml);
    let mut metadata = BookMetadata::default();
    let mut manifest = HashMap::new();
    let mut spine = Vec::new();
    let mut cover_id = None;
    let mut current_tag = String::new();

    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                current_tag = String::from_utf8_lossy(e.name().as_ref()).to_string();
                inspect_opf_element(&e, &mut manifest, &mut spine, &mut cover_id);
            }
            Ok(Event::Empty(e)) => {
                inspect_opf_element(&e, &mut manifest, &mut spine, &mut cover_id);
            }
            Ok(Event::Text(t)) => {
                let text = t.unescape().unwrap_or_default().trim().to_string();
                if text.is_empty() {
                    continue;
                }
                if current_tag.ends_with("title") && metadata.title.is_empty() {
                    metadata.title = text;
                } else if current_tag.ends_with("creator") {
                    metadata.authors.push(text);
                } else if current_tag.ends_with("language") {
                    metadata.language = text;
                } else if current_tag.ends_with("publisher") {
                    metadata.publisher = Some(text);
                }
            }
            Ok(Event::End(_)) => current_tag.clear(),
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }

    (metadata, manifest, spine, cover_id)
}

fn inspect_opf_element(
    e: &quick_xml::events::BytesStart<'_>,
    manifest: &mut ManifestMap,
    spine: &mut Vec<String>,
    cover_id: &mut Option<String>,
) {
    let name = String::from_utf8_lossy(e.name().as_ref()).to_string();
    let mut attrs = HashMap::new();
    for a in e.attributes().flatten() {
        let k = String::from_utf8_lossy(a.key.as_ref()).to_string();
        let v = String::from_utf8_lossy(&a.value).to_string();
        attrs.insert(k, v);
    }

    if name.ends_with("item") {
        if let (Some(id), Some(href), Some(mt)) =
            (attrs.get("id"), attrs.get("href"), attrs.get("media-type"))
        {
            if attrs
                .get("properties")
                .map(|p| p.contains("cover-image"))
                .unwrap_or(false)
            {
                *cover_id = Some(id.clone());
            }
            manifest.insert(id.clone(), (href.clone(), mt.clone()));
        }
    } else if name.ends_with("itemref") {
        if let Some(idref) = attrs.get("idref") {
            spine.push(idref.clone());
        }
    } else if name.ends_with("meta") && attrs.get("name").map(String::as_str) == Some("cover") {
        if let Some(content) = attrs.get("content") {
            *cover_id = Some(content.clone());
        }
    }
}

pub fn extract_blocks_from_xhtml(
    xhtml: &str,
    href_to_asset_id: &HashMap<String, String>,
    p_counter: &mut usize,
) -> (Option<String>, Vec<Block>) {
    let body = BODY_RE
        .captures(xhtml)
        .map(|c| c[1].to_string())
        .unwrap_or_else(|| xhtml.to_string());

    let mut first_heading = None;
    let mut blocks = Vec::new();

    for cap in BLOCK_RE.captures_iter(&body) {
        if let Some(img_attrs) = cap.get(4) {
            if let Some(src_cap) = SRC_RE.captures(img_attrs.as_str()) {
                let src = src_cap[1].trim_start_matches("../");
                if let Some(asset_id) = href_to_asset_id
                    .iter()
                    .find(|(k, _)| k.ends_with(src) || src.ends_with(k.as_str()))
                    .map(|(_, v)| v.clone())
                {
                    blocks.push(Block::Figure {
                        asset_id,
                        caption: None,
                        alt: String::new(),
                    });
                }
            }
            continue;
        }

        let tag = cap
            .get(1)
            .map(|m| m.as_str().to_lowercase())
            .unwrap_or_default();
        let inner = cap.get(3).map(|m| m.as_str()).unwrap_or("");
        let plain = strip_html_tags(inner).trim().to_string();
        if plain.is_empty() {
            continue;
        }

        if let Some(lvl_ch) = tag.strip_prefix('h') {
            let level = lvl_ch.parse::<u8>().unwrap_or(1);
            if first_heading.is_none() {
                first_heading = Some(plain.clone());
            }
            *p_counter += 1;
            blocks.push(Block::Heading {
                level,
                text: plain,
                id: format!("h_{}", *p_counter),
            });
        } else if tag == "blockquote" {
            blocks.push(Block::Blockquote {
                paragraphs: vec![plain],
            });
        } else {
            *p_counter += 1;
            blocks.push(Block::Paragraph {
                id: format!("p_{}", *p_counter),
                html_inline: inner.trim().to_string(),
            });
        }
    }

    (first_heading, blocks)
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use tempfile::NamedTempFile;
    use zip::write::SimpleFileOptions;
    use zip::ZipWriter;

    use super::*;

    #[test]
    fn epub_reader_rejects_drm_encrypted_epub() {
        let tmp = NamedTempFile::new().unwrap();
        {
            let mut z = ZipWriter::new(tmp.reopen().unwrap());
            z.start_file("META-INF/encryption.xml", SimpleFileOptions::default())
                .unwrap();
            z.write_all(b"<encryption><EncryptedData/></encryption>")
                .unwrap();
            z.finish().unwrap();
        }
        let err = EpubReader.read_from_path(tmp.path()).unwrap_err();
        assert!(matches!(err, IngestError::DrmProtected));
    }

    #[test]
    fn epub_reader_extracts_metadata_and_chapters() {
        let tmp = NamedTempFile::new().unwrap();
        {
            let mut z = ZipWriter::new(tmp.reopen().unwrap());
            let opts = SimpleFileOptions::default();
            z.start_file("META-INF/container.xml", opts).unwrap();
            z.write_all(br#"<container><rootfiles><rootfile full-path="OEBPS/content.opf"/></rootfiles></container>"#).unwrap();
            z.start_file("OEBPS/content.opf", opts).unwrap();
            z.write_all(r#"<package><metadata><dc:title>Sách EPUB</dc:title><dc:creator>Tác giả</dc:creator></metadata><manifest><item id="c1" href="ch1.xhtml" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="c1"/></spine></package>"#.as_bytes()).unwrap();
            z.start_file("OEBPS/ch1.xhtml", opts).unwrap();
            z.write_all(r#"<html><body><h1>Chương 1</h1><p class="calibre3">Nội dung mẫu.</p></body></html>"#.as_bytes()).unwrap();
            z.finish().unwrap();
        }
        let ir = EpubReader.read_from_path(tmp.path()).unwrap();
        assert_eq!(ir.metadata.title, "Sách EPUB");
        assert_eq!(ir.chapters.len(), 1);
        assert_eq!(ir.chapters[0].blocks.len(), 2);
    }
}
