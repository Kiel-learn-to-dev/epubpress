use epubpress_core::escape_xml;
use std::fs;
use std::path::Path;

pub struct CatalogBook {
    pub file_name: String,
    pub mime_type: &'static str,
}

pub fn list_catalog_books(dir: &Path) -> Vec<CatalogBook> {
    let mut books = Vec::new();
    if let Ok(entries) = fs::read_dir(dir) {
        for e in entries.flatten() {
            let path = e.path();
            if !path.is_file() {
                continue;
            }
            let mime = match path
                .extension()
                .and_then(|x| x.to_str())
                .map(str::to_lowercase)
                .as_deref()
            {
                Some("epub") => "application/epub+zip",
                Some("cbz") => "application/vnd.comicbook+zip",
                _ => continue,
            };
            if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                books.push(CatalogBook {
                    file_name: name.to_string(),
                    mime_type: mime,
                });
            }
        }
    }
    books.sort_by(|a, b| a.file_name.cmp(&b.file_name));
    books
}

/// Sinh feed OPDS 1.2 Atom XML để Boox Savi 6S (KOReader/NeoReader) bookmark tải sách qua Wi-Fi.
pub fn render_opds_feed(books: &[CatalogBook]) -> String {
    let mut entries = String::new();
    for b in books {
        let escaped = escape_xml(&b.file_name);
        entries.push_str(&format!(
            r#"  <entry>
    <title>{escaped}</title>
    <id>urn:epubpress:{escaped}</id>
    <updated>2026-11-29T00:00:00Z</updated>
    <link rel="http://opds-spec.org/acquisition" href="/download/{escaped}" type="{}"/>
  </entry>
"#,
            b.mime_type
        ));
    }
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<feed xmlns="http://www.w3.org/2005/Atom">
  <id>urn:epubpress:opds-root</id>
  <title>EpubPress — Thư viện Savi 6S</title>
  <updated>2026-11-29T00:00:00Z</updated>
{entries}</feed>"#
    )
}
