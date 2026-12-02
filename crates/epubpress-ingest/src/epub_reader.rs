use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::path::Path;

use epubpress_core::{
    compute_bytes_sha256, escape_xml, html_plain_text, Block, BookIR, BookMetadata, Chapter,
    ImageAsset,
};

use quick_xml::events::Event;
use quick_xml::Reader;
use scraper::{ElementRef, Html, Selector};
use zip::ZipArchive;

use crate::error::IngestError;
use crate::FormatReader;

pub struct EpubReader;

impl FormatReader for EpubReader {
    fn read_from_path(&self, path: &Path) -> Result<BookIR, IngestError> {
        let file = File::open(path)?;
        let mut archive = ZipArchive::new(file)?;

        // 1. Kiểm tra các mục mã hóa và cho phép hai chuẩn obfuscation font EPUB.
        match read_zip_string(&mut archive, "META-INF/encryption.xml") {
            Ok(xml) if has_protected_encryption(&xml) => return Err(IngestError::DrmProtected),
            Ok(_) | Err(IngestError::Zip(zip::result::ZipError::FileNotFound)) => {}
            Err(error) => return Err(error),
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
        let (metadata, manifest, spine, cover_id, mut toc_files) = parse_opf(&opf_xml);
        // Mục lục EPUB 3 (nav) được ưu tiên hơn NCX khi cùng trỏ tới một file.
        toc_files.sort_by_key(|(_, is_nav)| !*is_nav);
        let toc_labels = read_toc_labels(&mut archive, &opf_dir, &toc_files);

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
                if cover_id.as_deref() == Some(id.as_str()) {
                    // Ảnh bìa được packager xuất riêng; không map vào href để trang bìa
                    // gốc (<img src=cover.jpg>) không tạo Figure trỏ tới asset không tồn tại.
                    cover = Some(asset);
                } else {
                    href_to_asset_id.insert(full_path, id.clone());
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
            let chapter_dir = full_path.rsplit_once('/').map_or("", |(dir, _)| dir);
            let nav_title = toc_labels.get(&full_path).cloned();
            let (ch_title, blocks) = extract_blocks(
                &xhtml,
                |src| {
                    href_to_asset_id
                        .get(&join_zip_path(chapter_dir, src))
                        .cloned()
                },
                &mut p_counter,
            );
            if !blocks.is_empty() {
                let title = nav_title.or(ch_title).unwrap_or_else(|| {
                    untitled_label(&blocks, &metadata.title, idx, !toc_labels.is_empty())
                });
                chapters.push(Chapter {
                    id: format!("ch_{:02}", idx + 1),
                    title,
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

fn has_protected_encryption(xml: &str) -> bool {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().expand_empty_elements = true;
    let mut in_encrypted_data = false;
    let mut font_obfuscation = false;

    loop {
        match reader.read_event() {
            Ok(Event::Start(event)) if event.local_name().as_ref() == b"EncryptedData" => {
                if in_encrypted_data {
                    return true;
                }
                in_encrypted_data = true;
                font_obfuscation = false;
            }
            Ok(Event::Start(event))
                if in_encrypted_data && event.local_name().as_ref() == b"EncryptionMethod" =>
            {
                if font_obfuscation || !encryption_method_is_font_obfuscation(&event) {
                    return true;
                }
                font_obfuscation = true;
            }
            Ok(Event::End(event)) if event.local_name().as_ref() == b"EncryptedData" => {
                if !font_obfuscation {
                    return true;
                }
                in_encrypted_data = false;
            }
            Ok(Event::Eof) => return in_encrypted_data,
            Err(_) => return true,
            _ => {}
        }
    }
}

fn encryption_method_is_font_obfuscation(event: &quick_xml::events::BytesStart<'_>) -> bool {
    let algorithm = event
        .attributes()
        .flatten()
        .find(|attribute| attribute.key.as_ref() == b"Algorithm")
        .map(|attribute| String::from_utf8_lossy(&attribute.value).into_owned());
    matches!(
        algorithm.as_deref(),
        Some("http://www.idpf.org/2008/embedding" | "http://ns.adobe.com/pdf/enc#RC")
    )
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

/// Tên của file không có trong mục lục gốc và không có tiêu đề. Khi sách có mục lục gốc,
/// không đánh số "Chương N" (dễ nhầm với chương thật): lấy dòng chữ đầu tiên, rút gọn.
fn untitled_label(
    blocks: &[Block],
    book_title: &str,
    index: usize,
    has_source_toc: bool,
) -> String {
    if !has_source_toc {
        return format!("Chương {}", index + 1);
    }
    let first_line = blocks.iter().find_map(|block| match block {
        Block::Paragraph { html_inline, .. } => {
            let text = normalize_label(&html_plain_text(html_inline));
            (!text.is_empty()).then_some(text)
        }
        _ => None,
    });
    let label = first_line.unwrap_or_else(|| normalize_label(book_title));
    if label.is_empty() {
        return format!("Mục {}", index + 1);
    }
    if label.chars().count() > 60 {
        format!("{}…", label.chars().take(60).collect::<String>())
    } else {
        label
    }
}

/// Nhãn mục lục theo file đích (đường dẫn trong zip). Giữ nhãn đầu tiên của mỗi file,
/// theo thứ tự xuất hiện trong mục lục.
fn read_toc_labels(
    archive: &mut ZipArchive<File>,
    opf_dir: &str,
    toc_files: &TocFiles,
) -> HashMap<String, String> {
    let mut labels = HashMap::new();
    for (href, is_nav) in toc_files {
        let path = join_zip_path(opf_dir, href);
        let Ok(xml) = read_zip_string(archive, &path) else {
            continue;
        };
        let dir = path.rsplit_once('/').map_or("", |(dir, _)| dir);
        let entries = if *is_nav {
            toc_labels_from_nav(&xml, dir)
        } else {
            toc_labels_from_ncx(&xml, dir)
        };
        for (target, label) in entries {
            labels.entry(target).or_insert(label);
        }
    }
    labels
}

/// Các cặp (đường dẫn đích, nhãn) của NCX, theo thứ tự tài liệu.
/// Mỗi `navPoint` khai `navLabel` trước `content`, nên nhãn cha đi trước nhãn con.
fn toc_labels_from_ncx(xml: &str, toc_dir: &str) -> Vec<(String, String)> {
    let mut reader = Reader::from_str(xml);
    let mut entries = Vec::new();
    let (mut in_nav_label, mut in_text) = (false, false);
    let mut label = String::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => match e.local_name().as_ref() {
                b"navLabel" => {
                    in_nav_label = true;
                    label.clear();
                }
                b"text" if in_nav_label => in_text = true,
                b"content" => push_ncx_content(&e, toc_dir, &label, &mut entries),
                _ => {}
            },
            Ok(Event::Empty(e)) if e.local_name().as_ref() == b"content" => {
                push_ncx_content(&e, toc_dir, &label, &mut entries);
            }
            Ok(Event::Text(t)) if in_text => {
                label.push_str(&t.unescape().unwrap_or_default());
            }
            Ok(Event::End(e)) => match e.local_name().as_ref() {
                b"text" => in_text = false,
                b"navLabel" => in_nav_label = false,
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    entries
}

fn push_ncx_content(
    e: &quick_xml::events::BytesStart<'_>,
    toc_dir: &str,
    label: &str,
    entries: &mut Vec<(String, String)>,
) {
    let Some(src) = e.try_get_attribute("src").ok().flatten() else {
        return;
    };
    let Ok(src) = src.unescape_value() else {
        return;
    };
    let target = join_zip_path(toc_dir, &percent_decode(&src));
    entries.push((target, normalize_label(label)));
}

/// Các cặp (đường dẫn đích, nhãn) của mục lục EPUB 3, theo thứ tự tài liệu.
/// Chỉ đọc `<nav epub:type="toc">`; mỗi liên kết lấy toàn bộ chữ bên trong.
fn toc_labels_from_nav(xhtml: &str, nav_dir: &str) -> Vec<(String, String)> {
    let mut reader = Reader::from_str(xhtml);
    let mut entries = Vec::new();
    let mut in_toc = false;
    let mut link: Option<String> = None;
    let mut label = String::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) if e.local_name().as_ref() == b"nav" => {
                in_toc = e.attributes().flatten().any(|a| {
                    a.key.as_ref() == b"epub:type"
                        && a.unescape_value().is_ok_and(|value| {
                            value.split_ascii_whitespace().any(|kind| kind == "toc")
                        })
                });
            }
            Ok(Event::End(e)) if e.local_name().as_ref() == b"nav" => in_toc = false,
            Ok(Event::Start(e)) if in_toc && e.local_name().as_ref() == b"a" => {
                link = e
                    .try_get_attribute("href")
                    .ok()
                    .flatten()
                    .and_then(|href| href.unescape_value().ok())
                    .map(|href| join_zip_path(nav_dir, &percent_decode(&href)));
                label.clear();
            }
            Ok(Event::Text(t)) if link.is_some() => {
                // Khoảng trắng giữa các phần tử con (span) để chữ không dính vào nhau.
                label.push(' ');
                label.push_str(&t.unescape().unwrap_or_default());
            }
            Ok(Event::End(e)) if link.is_some() && e.local_name().as_ref() == b"a" => {
                if let Some(target) = link.take() {
                    entries.push((target, normalize_label(&label)));
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    entries
}

fn normalize_label(label: &str) -> String {
    label.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Giải mã `%XX` trong đường dẫn (UTF-8), để `chuong%201.xhtml` khớp với file trong zip.
fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok();
            if let Some(byte) = hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(byte);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn join_zip_path(base: &str, rel: &str) -> String {
    let rel = rel.split(['?', '#']).next().unwrap_or_default();
    let base = if rel.starts_with('/') { "" } else { base };
    let mut components = Vec::new();
    for part in base.split('/').chain(rel.split('/')) {
        match part {
            "" | "." => {}
            ".." => {
                components.pop();
            }
            part => components.push(part),
        }
    }
    components.join("/")
}

fn extract_opf_path(xml: &str) -> Option<String> {
    let mut reader = Reader::from_str(xml);
    loop {
        match reader.read_event().ok()? {
            Event::Start(element) | Event::Empty(element)
                if element.local_name().as_ref() == b"rootfile" =>
            {
                let path = element.try_get_attribute("full-path").ok().flatten()?;
                return Some(path.unescape_value().ok()?.into_owned());
            }
            Event::Eof => return None,
            _ => {}
        }
    }
}

type ManifestMap = HashMap<String, (String, String)>;

/// (href, là mục lục EPUB 3 `nav`?) của mọi file mục lục khai trong manifest.
type TocFiles = Vec<(String, bool)>;

fn parse_opf(opf_xml: &str) -> (BookMetadata, ManifestMap, Vec<String>, Option<String>, TocFiles) {
    let mut reader = Reader::from_str(opf_xml);
    let mut metadata = BookMetadata::default();
    let mut manifest = HashMap::new();
    let mut spine = Vec::new();
    let mut cover_id = None;
    let mut toc_files = Vec::new();
    let mut current_tag = String::new();

    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                current_tag = String::from_utf8_lossy(e.local_name().as_ref()).to_string();
                inspect_opf_element(&e, &mut manifest, &mut spine, &mut cover_id, &mut toc_files);
            }
            Ok(Event::Empty(e)) => {
                inspect_opf_element(&e, &mut manifest, &mut spine, &mut cover_id, &mut toc_files);
            }
            Ok(Event::Text(t)) => {
                let text = t.unescape().unwrap_or_default().trim().to_string();
                if text.is_empty() {
                    continue;
                }
                if current_tag == "title" && metadata.title.is_empty() {
                    metadata.title = text;
                } else if current_tag == "creator" {
                    metadata.authors.push(text);
                } else if current_tag == "language" {
                    metadata.language = text;
                } else if current_tag == "publisher" {
                    metadata.publisher = Some(text);
                }
            }
            Ok(Event::End(_)) => current_tag.clear(),
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }

    (metadata, manifest, spine, cover_id, toc_files)
}

fn inspect_opf_element(
    e: &quick_xml::events::BytesStart<'_>,
    manifest: &mut ManifestMap,
    spine: &mut Vec<String>,
    cover_id: &mut Option<String>,
    toc_files: &mut TocFiles,
) {
    let name = e.local_name();
    let mut attrs = HashMap::new();
    for a in e.attributes().flatten() {
        let k = String::from_utf8_lossy(a.key.as_ref()).to_string();
        if let Ok(v) = a.unescape_value() {
            attrs.insert(k, v.into_owned());
        }
    }

    if name.as_ref() == b"item" {
        if let (Some(id), Some(href), Some(mt)) =
            (attrs.get("id"), attrs.get("href"), attrs.get("media-type"))
        {
            if attrs
                .get("properties")
                .map(|p| {
                    p.split_ascii_whitespace()
                        .any(|property| property == "cover-image")
                })
                .unwrap_or(false)
            {
                *cover_id = Some(id.clone());
            }
            let is_nav = attrs.get("properties").is_some_and(|p| {
                p.split_ascii_whitespace().any(|property| property == "nav")
            });
            if is_nav || mt == "application/x-dtbncx+xml" {
                toc_files.push((href.clone(), is_nav));
            }
            manifest.insert(id.clone(), (href.clone(), mt.clone()));
        }
    } else if name.as_ref() == b"itemref" {
        if let Some(idref) = attrs.get("idref") {
            spine.push(idref.clone());
        }
    } else if name.as_ref() == b"meta" && attrs.get("name").map(String::as_str) == Some("cover") {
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
    extract_blocks(
        xhtml,
        |src| href_to_asset_id.get(&join_zip_path("", src)).cloned(),
        p_counter,
    )
}

fn extract_blocks(
    xhtml: &str,
    resolve_image: impl Fn(&str) -> Option<String>,
    p_counter: &mut usize,
) -> (Option<String>, Vec<Block>) {
    let document = Html::parse_document(xhtml);
    let body_selector = Selector::parse("body").expect("valid body selector");
    let blocks_selector = Selector::parse("h1, h2, h3, h4, h5, h6, p, blockquote, img, div")
        .expect("valid block selector");
    let Some(body) = document.select(&body_selector).next() else {
        return (None, Vec::new());
    };
    let mut first_heading = None;
    let mut blocks = Vec::new();

    for element in body.select(&blocks_selector) {
        let tag = element.value().name();
        if tag == "div" && contains_child_block(&element, &blocks_selector) {
            continue;
        }
        if tag != "img" && has_block_ancestor(&element) {
            continue;
        }
        if tag == "img" {
            if let Some(asset_id) = element.attr("src").and_then(&resolve_image) {
                blocks.push(Block::Figure {
                    asset_id,
                    caption: None,
                    alt: element.attr("alt").unwrap_or_default().to_string(),
                });
            }
            continue;
        }
        let plain = text_with_word_breaks(&element);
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
            let mut inline = String::new();
            collect_inline(&element, &mut inline, 0);
            let inline = inline.trim();
            if !inline.is_empty() {
                *p_counter += 1;
                blocks.push(Block::Paragraph {
                    id: format!("p_{}", *p_counter),
                    html_inline: inline.to_string(),
                });
            }
        }
    }

    (first_heading, blocks)
}

fn collect_inline(element: &ElementRef<'_>, output: &mut String, depth: usize) {
    if depth == 128 {
        for text in element.text() {
            output.push_str(&escape_xml(text));
        }
        return;
    }
    for child in element.children() {
        if let Some(text) = child.value().as_text() {
            output.push_str(&escape_xml(text));
            continue;
        }
        let Some(child) = ElementRef::wrap(child) else {
            continue;
        };
        let tag = child.value().name();
        let keep_tag = match tag {
            "script" | "style" | "img" | "svg" | "iframe" | "object" => continue,
            "br" => {
                output.push_str("<br />");
                continue;
            }
            "b" | "i" | "em" | "strong" | "code" | "sup" | "sub" | "u" | "s" | "del" | "small"
            | "mark" | "ruby" | "rt" | "rp" | "abbr" | "q" | "cite" | "a" => true,
            _ => false,
        };
        if keep_tag {
            output.push('<');
            output.push_str(tag);
            if tag == "a" {
                if let Some(href) = child.attr("href").filter(|href| is_book_link(href)) {
                    output.push_str(&format!(r#" href="{}""#, escape_xml(href)));
                }
            }
            output.push('>');
        }
        collect_inline(&child, output, depth + 1);
        if keep_tag {
            output.push_str("</");
            output.push_str(tag);
            output.push('>');
        }
    }
}

fn is_book_link(href: &str) -> bool {
    let href = href.trim();
    if href.chars().any(char::is_control) {
        return false;
    }
    let first_segment = href.split(['/', '#', '?']).next().unwrap_or_default();
    match first_segment.split_once(':') {
        Some((scheme, _)) => ["http", "https", "mailto"]
            .iter()
            .any(|allowed| scheme.eq_ignore_ascii_case(allowed)),
        // Link nội bộ (file/anchor trong sách gốc) không còn đích sau khi Re-cook
        // (chương được đánh số lại, id đoạn bị đổi) => bỏ link, giữ chữ.
        None => false,
    }
}

/// Text của tiêu đề/đoạn trích dẫn, có khoảng trắng tại ranh giới `<br>` và `<span>`.
/// Ví dụ `<span>Chương một</span><span>Ông Ba Quốc</span>` cho "Chương một Ông Ba Quốc",
/// không phải "Chương mộtÔng Ba Quốc".
fn text_with_word_breaks(element: &ElementRef<'_>) -> String {
    let mut output = String::new();
    push_text_with_word_breaks(element, &mut output, 0);
    output.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn push_text_with_word_breaks(element: &ElementRef<'_>, output: &mut String, depth: usize) {
    for child in element.children() {
        if let Some(text) = child.value().as_text() {
            output.push_str(text);
            continue;
        }
        let Some(child) = ElementRef::wrap(child) else {
            continue;
        };
        let tag = child.value().name();
        match tag {
            "script" | "style" => continue,
            "br" => {
                output.push(' ');
                continue;
            }
            _ => {}
        }
        let is_span = tag == "span";
        if is_span {
            output.push(' ');
        }
        if depth < 128 {
            push_text_with_word_breaks(&child, output, depth + 1);
        } else {
            output.extend(child.text());
        }
        if is_span {
            output.push(' ');
        }
    }
}

fn contains_child_block(element: &ElementRef<'_>, selector: &Selector) -> bool {
    element
        .select(selector)
        .any(|child| child.value().name() != "img")
}

fn has_block_ancestor(element: &ElementRef<'_>) -> bool {
    let mut parent = element.parent();
    while let Some(node) = parent {
        let next = node.parent();
        if let Some(ancestor) = ElementRef::wrap(node) {
            if matches!(
                ancestor.value().name(),
                "p" | "blockquote" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6"
            ) {
                return true;
            }
        }
        parent = next;
    }
    false
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use tempfile::Builder;
    use zip::write::SimpleFileOptions;
    use zip::ZipWriter;

    use super::*;

    #[test]
    fn epub_reader_rejects_drm_encrypted_epub() {
        let tmp = Builder::new().suffix(".epub").tempfile().unwrap();
        {
            let mut z = ZipWriter::new(tmp.reopen().unwrap());
            z.start_file("META-INF/encryption.xml", SimpleFileOptions::default())
                .unwrap();
            z.write_all(br#"<encryption xmlns:enc="http://www.w3.org/2001/04/xmlenc#">
                <enc:EncryptedData><enc:EncryptionMethod Algorithm="urn:example:content-encryption"/></enc:EncryptedData>
            </encryption>"#)
                .unwrap();
            z.finish().unwrap();
        }
        let err = EpubReader.read_from_path(tmp.path()).unwrap_err();
        assert!(matches!(err, IngestError::DrmProtected));
    }

    #[test]
    fn epub_font_obfuscation_is_allowed() {
        let font_only = r#"<encryption>
            <EncryptedData><EncryptionMethod Algorithm="http://www.idpf.org/2008/embedding"/></EncryptedData>
            <EncryptedData><EncryptionMethod Algorithm="http://ns.adobe.com/pdf/enc#RC"/></EncryptedData>
        </encryption>"#;
        assert!(!has_protected_encryption(font_only));
    }

    #[test]
    fn epub_xhtml_keeps_inline_emphasis_and_removes_legacy_css_attributes() {
        let mut image_map = HashMap::new();
        image_map.insert("images/figure.png".to_string(), "figure".to_string());
        let (_, blocks) = extract_blocks_from_xhtml(
            r#"<html><body><p class="calibre3" style="color:red"><strong class="old">Bold</strong> text</p><img src="../images/figure.png" /></body></html>"#,
            &image_map,
            &mut 0,
        );
        let Block::Paragraph { html_inline, .. } = &blocks[0] else {
            panic!("expected paragraph block");
        };
        assert!(html_inline.contains("<strong>Bold</strong>"));
        assert!(!html_inline.contains("class="));
        assert!(!html_inline.contains("style="));
        assert!(matches!(blocks[1], Block::Figure { ref asset_id, .. } if asset_id == "figure"));
    }

    #[test]
    fn ncx_labels_follow_document_order_and_resolve_relative_paths() {
        let ncx = r#"<ncx><navMap>
            <navPoint id="np11"><navLabel><text>Chương một: Ông Ba Quốc</text></navLabel><content src="text/chuong-1.xhtml#h3"/>
                <navPoint id="np4"><navLabel><text>Buổi chia tay</text></navLabel><content src="text/chuong-1.xhtml#h4"/></navPoint>
            </navPoint>
            <navPoint id="np12"><navLabel><text>Chương hai</text></navLabel><content src="text/chuong%202.xhtml"/></navPoint>
        </navMap></ncx>"#;
        assert_eq!(
            toc_labels_from_ncx(ncx, "OEBPS"),
            vec![
                ("OEBPS/text/chuong-1.xhtml".to_string(), "Chương một: Ông Ba Quốc".to_string()),
                ("OEBPS/text/chuong-1.xhtml".to_string(), "Buổi chia tay".to_string()),
                ("OEBPS/text/chuong 2.xhtml".to_string(), "Chương hai".to_string()),
            ]
        );
    }

    #[test]
    fn nav_labels_come_only_from_toc_nav_and_keep_span_words_apart() {
        let nav = r#"<html xmlns:epub="http://www.idpf.org/2007/ops"><body>
            <nav epub:type="landmarks"><ol><li><a href="x.xhtml">Bìa</a></li></ol></nav>
            <nav epub:type="toc"><ol>
                <li><a href="index_split_012.html#sec_chuong_1"><span class="toc-main">Chương 1: HÒA BÌNH</span><span class="toc-sub">Điệp viên</span></a></li>
            </ol></nav>
        </body></html>"#;
        assert_eq!(
            toc_labels_from_nav(nav, "OEBPS"),
            vec![(
                "OEBPS/index_split_012.html".to_string(),
                "Chương 1: HÒA BÌNH Điệp viên".to_string()
            )]
        );
    }

    #[test]
    fn toc_labels_keep_ampersand_entities() {
        let ncx = r#"<ncx><navMap><navPoint><navLabel><text>Phụ lục: Ký ức đồng đội &amp; Phỏng vấn</text></navLabel><content src="a.xhtml"/></navPoint></navMap></ncx>"#;
        assert_eq!(
            toc_labels_from_ncx(ncx, ""),
            vec![("a.xhtml".to_string(), "Phụ lục: Ký ức đồng đội & Phỏng vấn".to_string())]
        );
        let nav = r#"<html xmlns:epub="http://www.idpf.org/2007/ops"><body><nav epub:type="toc"><ol><li><a href="a.xhtml">Tom &amp; Jerry</a></li></ol></nav></body></html>"#;
        assert_eq!(
            toc_labels_from_nav(nav, ""),
            vec![("a.xhtml".to_string(), "Tom & Jerry".to_string())]
        );
    }

    #[test]
    fn percent_decode_handles_utf8_escapes_and_keeps_bad_escapes() {
        assert_eq!(percent_decode("a%20b%C3%A9.xhtml"), "a bé.xhtml");
        assert_eq!(percent_decode("100%.xhtml"), "100%.xhtml");
    }

    #[test]
    fn heading_text_keeps_word_breaks_between_spans_and_br() {
        let xhtml = r#"<html><body>
            <h1 class="chapter"><span class="chnum">Chương một</span><span class="chtitle">Ông Ba Quốc</span></h1>
            <h2>Chương hai<br/>Campuchia</h2>
        </body></html>"#;
        let mut counter = 0;
        let (title, blocks) = extract_blocks_from_xhtml(xhtml, &HashMap::new(), &mut counter);
        assert_eq!(title.as_deref(), Some("Chương một Ông Ba Quốc"));
        assert!(matches!(&blocks[0], Block::Heading { text, .. } if text == "Chương một Ông Ba Quốc"));
        assert!(matches!(&blocks[1], Block::Heading { text, .. } if text == "Chương hai Campuchia"));
    }

    #[test]
    fn epub_cover_page_does_not_create_orphan_figure() {
        let tmp = Builder::new().suffix(".epub").tempfile().unwrap();
        let mut z = ZipWriter::new(tmp.reopen().unwrap());
        let opts = SimpleFileOptions::default();
        let mut png = Vec::new();
        image::DynamicImage::new_rgb8(10, 10)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let opf = r#"<package version="3.0" xmlns="http://www.idpf.org/2007/opf" xmlns:dc="http://purl.org/dc/elements/1.1/">
            <metadata><dc:title>Bìa</dc:title></metadata>
            <manifest>
                <item id="cover" href="text/cover.xhtml" media-type="application/xhtml+xml"/>
                <item id="c1" href="text/c1.xhtml" media-type="application/xhtml+xml"/>
                <item id="img-cover" href="images/cover.png" media-type="image/png" properties="cover-image"/>
            </manifest>
            <spine><itemref idref="cover"/><itemref idref="c1"/></spine>
        </package>"#;
        for (name, data) in [
            ("META-INF/container.xml", &br#"<container><rootfiles><rootfile full-path="OEBPS/content.opf"/></rootfiles></container>"#[..]),
            ("OEBPS/content.opf", opf.as_bytes()),
            ("OEBPS/text/cover.xhtml", br#"<html><body><div class="cover"><img src="../images/cover.png"/></div></body></html>"#),
            ("OEBPS/text/c1.xhtml", "<html><body><h1>Một</h1><p>Nội dung</p></body></html>".as_bytes()),
            ("OEBPS/images/cover.png", png.as_slice()),
        ] {
            z.start_file(name, opts).unwrap();
            z.write_all(data).unwrap();
        }
        z.finish().unwrap();
        let book = EpubReader.read_from_path(tmp.path()).unwrap();
        assert!(book.cover.is_some());
        assert!(book
            .chapters
            .iter()
            .flat_map(|c| &c.blocks)
            .all(|b| !matches!(b, Block::Figure { .. })));
    }

    #[test]
    fn epub_reader_extracts_epub2_and_epub3_in_spine_order_with_images() {
        for (version, cover_meta, cover_property) in [
            ("2.0", r#"<meta name="cover" content="cover-image"/>"#, ""),
            ("3.0", "", r#"properties="cover-image""#),
        ] {
            let tmp = Builder::new().suffix(".epub").tempfile().unwrap();
            let mut z = ZipWriter::new(tmp.reopen().unwrap());
            let opts = SimpleFileOptions::default();
            let mut png = Vec::new();
            image::DynamicImage::new_rgb8(100, 100)
                .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
                .unwrap();
            let opf = format!(
                r#"
                <package version="{version}" xmlns="http://www.idpf.org/2007/opf" xmlns:dc="http://purl.org/dc/elements/1.1/">
                    <metadata><dc:title>{title}</dc:title><dc:creator>Tác giả</dc:creator>{cover_meta}</metadata>
                    <manifest>
                        <item id="c2" href="ch2.xhtml" media-type="application/xhtml+xml"/>
                        <item id="c1" href="text/ch1.xhtml" media-type="application/xhtml+xml"/>
                        <item id="cover-image" href="images/cover.png" media-type="image/png" {cover_property}/>
                        <item id="figure-image" href="images/figure.png" media-type="image/png"/>
                    </manifest>
                    <spine><itemref idref="c1"/><itemref idref="c2"/></spine>
                </package>"#,
                title = "Sa\u{301}ch EPUB"
            );
            for (name, data) in [
                ("META-INF/container.xml", &br#"<container><rootfiles><rootfile full-path="OEBPS/content.opf"/></rootfiles></container>"#[..]),
                ("META-INF/encryption.xml", &br#"<encryption><EncryptedData><EncryptionMethod Algorithm="http://www.idpf.org/2008/embedding"/></EncryptedData></encryption>"#[..]),
                ("OEBPS/content.opf", opf.as_bytes()),
                ("OEBPS/text/ch1.xhtml", r#"<html><body><h1>Chương 1</h1><p class="calibre3" style="color:red">Nội dung <strong>mẫu</strong><img src="../images/figure.png" alt="Minh họa"/></p></body></html>"#.as_bytes()),
                ("OEBPS/ch2.xhtml", "<html><body><h1>Chương 2</h1></body></html>".as_bytes()),
                ("OEBPS/images/cover.png", png.as_slice()),
                ("OEBPS/images/figure.png", png.as_slice()),
            ] {
                z.start_file(name, opts).unwrap();
                z.write_all(data).unwrap();
            }
            z.finish().unwrap();

            let (format, ir) = crate::ingest_file(tmp.path()).unwrap();
            assert_eq!(format, crate::SourceFormat::Epub);
            assert_eq!(ir.metadata.title, "Sách EPUB");
            assert_eq!(ir.metadata.authors, ["Tác giả"]);
            assert_eq!(ir.chapters.len(), 2);
            assert_eq!(ir.chapters[0].title, "Chương 1");
            assert_eq!(ir.chapters[1].title, "Chương 2");
            assert_eq!(ir.chapters[0].blocks.len(), 3);
            assert_eq!(ir.cover.as_ref().unwrap().id, "cover-image");
            assert_eq!(ir.assets.len(), 1);
            assert_eq!((ir.assets[0].width, ir.assets[0].height), (100, 100));
            assert!(
                matches!(&ir.chapters[0].blocks[2], Block::Figure { asset_id, alt, .. } if asset_id == "figure-image" && alt == "Minh họa")
            );
            assert!(
                matches!(&ir.chapters[0].blocks[1], Block::Paragraph { html_inline, .. } if html_inline == "Nội dung <strong>mẫu</strong>")
            );
        }
    }
}

#[cfg(test)]
mod link_tests {
    use super::is_book_link;

    #[test]
    fn keeps_only_external_links() {
        assert!(is_book_link("https://example.com/x"));
        assert!(is_book_link("mailto:a@b.c"));
        assert!(!is_book_link("../Text/HoaNguc.html#chuong1"));
        assert!(!is_book_link("section_3.htm"));
        assert!(!is_book_link("#note1"));
    }
}
