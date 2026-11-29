use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::path::Path;

use epubpress_core::{
    compute_bytes_sha256, escape_xml, Block, BookIR, BookMetadata, Chapter, Footnote, ImageAsset,
};
use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;
use zip::ZipArchive;

use crate::error::IngestError;
use crate::FormatReader;

pub struct DocxReader;

impl FormatReader for DocxReader {
    fn read_from_path(&self, path: &Path) -> Result<BookIR, IngestError> {
        let file = File::open(path)?;
        let mut archive = ZipArchive::new(file)?;

        let doc_xml = {
            let mut f = archive
                .by_name("word/document.xml")
                .map_err(|_| IngestError::Parse("Thiếu word/document.xml".into()))?;
            let mut s = String::new();
            f.read_to_string(&mut s)?;
            s
        };

        let mut assets = Vec::new();
        let mut media_path_to_id = HashMap::new();
        for i in 0..archive.len() {
            let mut entry = archive.by_index(i)?;
            let name = entry.name().to_string();
            if name.starts_with("word/media/") && !name.ends_with('/') {
                let mut data = Vec::new();
                entry.read_to_end(&mut data)?;
                let media_type = image::guess_format(&data)
                    .ok()
                    .or_else(|| image::ImageFormat::from_path(&name).ok())
                    .map_or("application/octet-stream", |format| format.to_mime_type());
                let (w, h) = image::load_from_memory(&data)
                    .map(|img| (img.width(), img.height()))
                    .unwrap_or((0, 0));
                let id = format!("docx_img_{}", assets.len() + 1);
                media_path_to_id.insert(name, id.clone());
                assets.push(ImageAsset {
                    id,
                    media_type: media_type.to_string(),
                    sha256: compute_bytes_sha256(&data),
                    data,
                    width: w,
                    height: h,
                    excluded: false,
                });
            }
        }

        let relationships_xml =
            read_optional_zip_string(&mut archive, "word/_rels/document.xml.rels")?;
        let image_relations = parse_image_relationships(&relationships_xml, &media_path_to_id);
        let blocks = parse_docx_document_xml(&doc_xml, &image_relations);
        let footnotes_xml = read_optional_zip_string(&mut archive, "word/footnotes.xml")?;
        let footnotes = parse_docx_footnotes_xml(&footnotes_xml);
        let title = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Document")
            .to_string();

        Ok(BookIR {
            metadata: BookMetadata {
                title: title.clone(),
                language: "vi".to_string(),
                ..Default::default()
            },
            chapters: vec![Chapter {
                id: "ch_01".to_string(),
                title,
                blocks,
            }],
            footnotes,
            assets,
            ..Default::default()
        })
    }
}

fn read_optional_zip_string(
    archive: &mut ZipArchive<File>,
    path: &str,
) -> Result<String, IngestError> {
    match archive.by_name(path) {
        Ok(mut entry) => {
            let mut xml = String::new();
            entry.read_to_string(&mut xml)?;
            Ok(xml)
        }
        Err(zip::result::ZipError::FileNotFound) => Ok(String::new()),
        Err(error) => Err(error.into()),
    }
}

fn parse_image_relationships(
    xml: &str,
    media_path_to_id: &HashMap<String, String>,
) -> HashMap<String, String> {
    let mut reader = Reader::from_str(xml);
    let mut relations = HashMap::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(event) | Event::Empty(event))
                if event.name().as_ref() == b"Relationship" =>
            {
                let mut id = None;
                let mut target = None;
                let mut is_image = false;
                for attribute in event.attributes().flatten() {
                    match attribute.key.as_ref() {
                        b"Id" => id = Some(String::from_utf8_lossy(&attribute.value).into_owned()),
                        b"Target" => {
                            target = Some(String::from_utf8_lossy(&attribute.value).into_owned())
                        }
                        b"Type" => is_image = attribute.value.ends_with(b"/image"),
                        _ => {}
                    }
                }
                if is_image {
                    if let (Some(id), Some(target)) = (id, target) {
                        let target = target.trim_start_matches('/');
                        let path = if target.starts_with("word/") {
                            target.to_string()
                        } else {
                            format!("word/{target}")
                        };
                        if let Some(asset_id) = media_path_to_id.get(&path) {
                            relations.insert(id, asset_id.clone());
                        }
                    }
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    relations
}

fn integer_id(element: &BytesStart<'_>) -> Option<i32> {
    let id = element.try_get_attribute("w:id").ok().flatten()?;
    std::str::from_utf8(&id.value).ok()?.parse().ok()
}

fn enabled(element: &BytesStart<'_>) -> bool {
    element
        .try_get_attribute("w:val")
        .ok()
        .flatten()
        .is_none_or(|value| !matches!(value.value.as_ref(), b"0" | b"false" | b"off"))
}

fn parse_docx_footnotes_xml(xml: &str) -> Vec<Footnote> {
    let mut reader = Reader::from_str(xml);
    let mut footnotes = Vec::new();
    let mut current: Option<(i32, String)> = None;
    let mut in_text = false;
    loop {
        match reader.read_event() {
            Ok(Event::Start(event)) if event.name().as_ref() == b"w:footnote" => {
                let note_type = event.try_get_attribute("w:type").ok().flatten();
                let include = note_type
                    .as_ref()
                    .is_none_or(|value| value.value.as_ref() == b"normal");
                current = integer_id(&event)
                    .filter(|_| include)
                    .map(|id| (id, String::new()));
            }
            Ok(Event::Empty(event)) if event.name().as_ref() == b"w:footnote" => {}
            Ok(Event::Start(event)) if event.name().as_ref() == b"w:t" => in_text = true,
            Ok(Event::End(event)) if event.name().as_ref() == b"w:t" => in_text = false,
            Ok(Event::Text(event)) if in_text => {
                if let Some((_, text)) = &mut current {
                    text.push_str(&event.unescape().unwrap_or_default());
                }
            }
            Ok(Event::End(event)) if event.name().as_ref() == b"w:footnote" => {
                if let Some((id, text)) = current.take() {
                    if !text.trim().is_empty() {
                        footnotes.push(Footnote {
                            label: id.to_string(),
                            id: format!("fn_{id}"),
                            content_html: escape_xml(text.trim()),
                        });
                    }
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    footnotes
}

fn parse_docx_document_xml(xml: &str, image_relations: &HashMap<String, String>) -> Vec<Block> {
    let mut reader = Reader::from_str(xml);
    let mut blocks = Vec::new();
    let mut in_p = false;
    let mut in_t = false;
    let mut heading_level: Option<u8> = None;
    let mut run_bold = false;
    let mut run_italic = false;
    let mut para_buf = String::new();
    let mut heading_text = String::new();
    let mut counter = 0usize;
    let mut in_table = false;
    let mut in_cell = false;
    let mut table_rows = Vec::<Vec<String>>::new();
    let mut current_row = Vec::<String>::new();
    let mut cell_text = String::new();

    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => match e.name().as_ref() {
                b"w:tbl" => {
                    in_table = true;
                    table_rows.clear();
                }
                b"w:tr" if in_table => {
                    current_row.clear();
                }
                b"w:tc" if in_table => {
                    in_cell = true;
                    cell_text.clear();
                }
                b"w:p" if !in_table => {
                    in_p = true;
                    heading_level = None;
                    para_buf.clear();
                    heading_text.clear();
                }
                b"w:r" => {
                    run_bold = false;
                    run_italic = false;
                }
                b"w:t" => in_t = true,
                _ => {}
            },
            Ok(Event::Empty(e)) => match e.name().as_ref() {
                b"w:pStyle" => {
                    for a in e.attributes().flatten() {
                        if a.key.as_ref() == b"w:val" {
                            let val = String::from_utf8_lossy(&a.value);
                            if let Some(n) = val.strip_prefix("Heading") {
                                heading_level = n.parse::<u8>().ok();
                            }
                        }
                    }
                }
                b"w:b" => run_bold = enabled(&e),
                b"w:i" => run_italic = enabled(&e),
                b"w:footnoteReference" if in_p => {
                    if let Some(id) = integer_id(&e) {
                        para_buf.push_str(&format!(
                            r#"<a epub:type="noteref" href="endnotes.xhtml#fn_{id}">[{id}]</a>"#
                        ));
                    }
                }
                b"a:blip" if !in_table => {
                    if let Some(id) = e
                        .attributes()
                        .flatten()
                        .find(|attribute| attribute.key.as_ref() == b"r:embed")
                        .map(|attribute| String::from_utf8_lossy(&attribute.value).into_owned())
                    {
                        if let Some(asset_id) = image_relations.get(&id) {
                            blocks.push(Block::Figure {
                                asset_id: asset_id.clone(),
                                caption: None,
                                alt: String::new(),
                            });
                        }
                    }
                }
                _ => {}
            },
            Ok(Event::Text(t)) if (in_p || in_cell) && in_t => {
                let txt = t.unescape().unwrap_or_default();
                if in_cell {
                    cell_text.push_str(&txt);
                }
                if run_bold && in_p {
                    para_buf.push_str("<strong>");
                }
                if run_italic && in_p {
                    para_buf.push_str("<em>");
                }
                if in_p {
                    heading_text.push_str(&txt);
                    para_buf.push_str(&escape_xml(&txt));
                }
                if run_italic && in_p {
                    para_buf.push_str("</em>");
                }
                if run_bold && in_p {
                    para_buf.push_str("</strong>");
                }
            }
            Ok(Event::End(e)) => match e.name().as_ref() {
                b"w:t" => in_t = false,
                b"w:p" => {
                    if in_table {
                        continue;
                    }
                    in_p = false;
                    let content = para_buf.trim().to_string();
                    if !content.is_empty() {
                        counter += 1;
                        if let Some(level) = heading_level {
                            blocks.push(Block::Heading {
                                level,
                                text: heading_text.trim().to_string(),
                                id: format!("h_{counter}"),
                            });
                        } else {
                            blocks.push(Block::Paragraph {
                                id: format!("p_{counter}"),
                                html_inline: content,
                            });
                        }
                    }
                }
                b"w:tc" if in_table => {
                    in_cell = false;
                    current_row.push(cell_text.trim().to_string());
                }
                b"w:tr" if in_table && !current_row.is_empty() => {
                    table_rows.push(std::mem::take(&mut current_row));
                }
                b"w:tbl" if in_table => {
                    in_table = false;
                    if let Some(headers) = table_rows.first().cloned() {
                        blocks.push(Block::Table {
                            headers,
                            rows: table_rows.drain(1..).collect(),
                        });
                    }
                }
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }

    blocks
}

#[cfg(test)]
mod tests {
    use std::io::{Cursor, Write};
    use zip::write::SimpleFileOptions;

    use super::*;

    #[test]
    fn ingests_docx_package_with_formatting_table_image_and_footnote() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Ta\u{301}c pha\u{302}\u{309}m.docx");
        let mut zip = zip::ZipWriter::new(File::create(&path).unwrap());
        let mut png = Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(2, 3)
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let document = r#"<w:document><w:body>
            <w:p><w:pPr><w:pStyle w:val="Heading3"/></w:pPr><w:r><w:t>Chương &amp; mục</w:t></w:r></w:p>
            <w:p><w:r><w:rPr><w:b/><w:i/></w:rPr><w:t>Đậm &amp; nghiêng</w:t></w:r>
            <w:r><w:rPr><w:i w:val="off"/></w:rPr><w:t> thường</w:t><w:footnoteReference w:id="1"/></w:r></w:p>
            <w:tbl><w:tr><w:tc><w:p><w:r><w:t>A</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>B</w:t></w:r></w:p></w:tc></w:tr>
            <w:tr><w:tc><w:p><w:r><w:t>C</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>D</w:t></w:r></w:p></w:tc></w:tr></w:tbl>
            <w:p><w:r><w:drawing><a:blip r:embed="rId1"/></w:drawing></w:r></w:p>
        </w:body></w:document>"#;
        let rels = r#"<Relationships><Relationship Id="rId1" Type="x/image" Target="media/picture.png"/></Relationships>"#;
        let notes = r#"<w:footnotes><w:footnote w:id="1"><w:p><w:r><w:t>Chú thích &amp; ví dụ</w:t></w:r></w:p></w:footnote></w:footnotes>"#;
        for (name, bytes) in [
            ("word/document.xml", document.as_bytes()),
            ("word/_rels/document.xml.rels", rels.as_bytes()),
            ("word/footnotes.xml", notes.as_bytes()),
            ("word/media/picture.png", png.get_ref().as_slice()),
        ] {
            zip.start_file(name, SimpleFileOptions::default()).unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap();

        let (format, ir) = crate::ingest_file(&path).unwrap();
        assert_eq!(format, crate::SourceFormat::Docx);
        assert_eq!(ir.metadata.title, "Tác phẩm");
        assert_eq!((ir.assets[0].width, ir.assets[0].height), (2, 3));
        assert_eq!(ir.footnotes[0].content_html, "Chú thích &amp; ví dụ");
        let blocks = &ir.chapters[0].blocks;
        assert_eq!(blocks.len(), 4);
        assert!(
            matches!(&blocks[0], Block::Heading { level: 3, text, .. } if text == "Chương & mục")
        );
        assert!(
            matches!(&blocks[1], Block::Paragraph { html_inline, .. } if html_inline.contains("<strong><em>Đậm &amp; nghiêng</em></strong> thường<a epub:type=\"noteref\" href=\"endnotes.xhtml#fn_1\">[1]</a>"))
        );
        assert!(
            matches!(&blocks[2], Block::Table { headers, rows } if headers == &["A", "B"] && rows[0] == ["C", "D"])
        );
        assert!(
            matches!(&blocks[3], Block::Figure { asset_id, .. } if asset_id == &ir.assets[0].id)
        );
    }

    #[test]
    fn parses_docx_heading_and_bold_paragraph() {
        let xml = r#"
        <w:document><w:body>
          <w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Chương 1</w:t></w:r></w:p>
          <w:p><w:r><w:rPr><w:b/></w:rPr><w:t>Đậm</w:t></w:r><w:r><w:t> thường</w:t></w:r></w:p>
        </w:body></w:document>"#;
        let blocks = parse_docx_document_xml(xml, &std::collections::HashMap::new());
        assert_eq!(blocks.len(), 2);
        assert!(matches!(blocks[0], Block::Heading { level: 1, .. }));
        assert!(matches!(
            &blocks[1],
            Block::Paragraph { html_inline, .. } if html_inline.contains("<strong>Đậm</strong>")
        ));
    }

    #[test]
    fn parses_docx_table_and_footnotes() {
        let xml = r#"<w:document><w:body><w:tbl>
            <w:tr><w:tc><w:p><w:r><w:t>H1</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>H2</w:t></w:r></w:p></w:tc></w:tr>
            <w:tr><w:tc><w:p><w:r><w:t>A</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>B</w:t></w:r></w:p></w:tc></w:tr>
        </w:tbl></w:body></w:document>"#;
        let blocks = parse_docx_document_xml(xml, &std::collections::HashMap::new());
        assert!(
            matches!(&blocks[0], Block::Table { headers, rows } if headers == &["H1", "H2"] && rows == &[vec!["A".to_string(), "B".to_string()]])
        );

        let footnotes = parse_docx_footnotes_xml(
            r#"<w:footnotes>
            <w:footnote w:id="-1" w:type="separator"><w:p><w:r><w:t>skip</w:t></w:r></w:p></w:footnote>
            <w:footnote w:id="2"><w:p><w:r><w:t>Chú thích</w:t></w:r></w:p></w:footnote>
        </w:footnotes>"#,
        );
        assert_eq!(footnotes.len(), 1);
        assert_eq!(footnotes[0].content_html, "Chú thích");
    }

    #[test]
    fn maps_docx_image_relationship_to_figure_block() {
        let mut paths = std::collections::HashMap::new();
        paths.insert(
            "word/media/image1.png".to_string(),
            "docx_img_1".to_string(),
        );
        let relations = parse_image_relationships(
            r#"<Relationships><Relationship Id="rId1" Type="x/image" Target="media/image1.png"/></Relationships>"#,
            &paths,
        );
        let blocks = parse_docx_document_xml(
            r#"<w:document><w:body><w:p><w:r><w:drawing><a:blip r:embed="rId1"/></w:drawing></w:r></w:p></w:body></w:document>"#,
            &relations,
        );
        assert!(matches!(&blocks[0], Block::Figure { asset_id, .. } if asset_id == "docx_img_1"));
    }
}
