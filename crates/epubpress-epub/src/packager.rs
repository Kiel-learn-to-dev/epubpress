use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::Path;

use epubpress_core::{escape_xml, BookIR, ThemeId};
use uuid::Uuid;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::error::EpubError;
use crate::font_gate::audit_ttf_font;
use crate::theme::build_stylesheet;
use crate::toc_builder::{render_nav_xhtml, render_toc_ncx, TocEntry};
use crate::xhtml::{
    render_chapter_xhtml, render_cover_xhtml, render_endnotes_xhtml, render_titlepage_xhtml,
    render_toc_page_xhtml,
};

pub struct PackageOptions {
    pub theme: ThemeId,
    pub enable_drop_cap: bool,
    pub include_inline_toc_page: bool,
    pub font_files: Vec<(String, Vec<u8>)>,
}

/// Đóng gói EPUB 3 chuẩn xuất bản (mimetype Stored đầu tiên, nav.xhtml + toc.ncx, cover metadata)
/// và tự động chạy cổng kiểm chuẩn cấu trúc trước khi ghi file đích.
pub fn package_and_validate_epub(
    ir: &BookIR,
    toc: &[TocEntry],
    opts: &PackageOptions,
    output_path: &Path,
) -> Result<(), EpubError> {
    // 1. Cổng kiểm tra 146 dấu tiếng Việt trên mọi font nhúng
    for (name, bytes) in &opts.font_files {
        let audit = audit_ttf_font(bytes)?;
        if !audit.is_valid() {
            return Err(EpubError::InvalidFont(format!(
                "Font {name} không đạt chuẩn (variable={}, thiếu {} ký tự)",
                audit.is_variable_font,
                audit.missing_chars.len()
            )));
        }
    }

    if let Some(parent) = output_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }

    let tmp_path = output_path.with_extension("epub.tmp");
    {
        let file = File::create(&tmp_path)?;
        let mut zip = ZipWriter::new(file);

        // Entry 1 bắt buộc: mimetype không nén (Stored)
        let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        zip.start_file("mimetype", stored)?;
        zip.write_all(b"application/epub+zip")?;

        let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

        zip.start_file("META-INF/container.xml", deflated)?;
        zip.write_all(
            br#"<?xml version="1.0" encoding="UTF-8"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles>
    <rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/>
  </rootfiles>
</container>"#,
        )?;

        let mut manifest = String::new();
        let mut spine = String::new();
        let mut font_faces_css = String::new();

        // Nhúng font đã qua Font Gate
        for (idx, (fname, bytes)) in opts.font_files.iter().enumerate() {
            let href = format!("fonts/{fname}");
            zip.start_file(format!("OEBPS/{href}"), deflated)?;
            zip.write_all(bytes)?;
            manifest.push_str(&format!(
                "    <item id=\"font_{idx}\" href=\"{href}\" media-type=\"font/ttf\"/>\n"
            ));
            let lower = fname.to_lowercase();
            let weight = if lower.contains("bold") { "700" } else { "400" };
            let style = if lower.contains("italic") {
                "italic"
            } else {
                "normal"
            };
            for family in ["EpubBody", "EpubHeading", "EpubCaption"] {
                font_faces_css.push_str(&format!(
                    "@font-face {{ font-family: \"{family}\"; src: url(\"{href}\"); font-weight: {weight}; font-style: {style}; }}\n"
                ));
            }
        }

        // Stylesheet
        let css = build_stylesheet(opts.theme, opts.enable_drop_cap, &font_faces_css);
        zip.start_file("OEBPS/style.css", deflated)?;
        zip.write_all(css.as_bytes())?;
        manifest.push_str("    <item id=\"css\" href=\"style.css\" media-type=\"text/css\"/>\n");

        // Cover
        if let Some(cover) = &ir.cover {
            let ext = if cover.media_type == "image/png" {
                "png"
            } else {
                "jpg"
            };
            let cover_href = format!("images/cover.{ext}");
            zip.start_file(format!("OEBPS/{cover_href}"), deflated)?;
            zip.write_all(&cover.data)?;
            manifest.push_str(&format!(
                "    <item id=\"cover-img\" href=\"{cover_href}\" media-type=\"{}\" properties=\"cover-image\"/>\n",
                cover.media_type
            ));
            zip.start_file("OEBPS/cover.xhtml", deflated)?;
            zip.write_all(render_cover_xhtml(&cover_href, &ir.metadata.title).as_bytes())?;
            manifest.push_str(
                "    <item id=\"cover\" href=\"cover.xhtml\" media-type=\"application/xhtml+xml\"/>\n",
            );
            spine.push_str("    <itemref idref=\"cover\"/>\n");
        }

        // Title page
        zip.start_file("OEBPS/titlepage.xhtml", deflated)?;
        zip.write_all(render_titlepage_xhtml(ir).as_bytes())?;
        manifest.push_str(
            "    <item id=\"titlepage\" href=\"titlepage.xhtml\" media-type=\"application/xhtml+xml\"/>\n",
        );
        spine.push_str("    <itemref idref=\"titlepage\"/>\n");

        // Trang mục lục nội dòng (tùy chọn)
        if opts.include_inline_toc_page {
            zip.start_file("OEBPS/toc_page.xhtml", deflated)?;
            zip.write_all(render_toc_page_xhtml(&ir.metadata.title, toc).as_bytes())?;
            manifest.push_str(
                "    <item id=\"toc_page\" href=\"toc_page.xhtml\" media-type=\"application/xhtml+xml\"/>\n",
            );
            spine.push_str("    <itemref idref=\"toc_page\"/>\n");
        }

        // Content images (bỏ qua ảnh bị excluded, khớp đúng đuôi png/jpg)
        let mut asset_hrefs: HashMap<String, String> = HashMap::new();
        for asset in ir.assets.iter().filter(|a| !a.excluded) {
            let ext = if asset.media_type == "image/png" {
                "png"
            } else {
                "jpg"
            };
            let href = format!("images/{}.{ext}", asset.id);
            asset_hrefs.insert(asset.id.clone(), href.clone());
            zip.start_file(format!("OEBPS/{href}"), deflated)?;
            zip.write_all(&asset.data)?;
            manifest.push_str(&format!(
                "    <item id=\"img_{}\" href=\"{href}\" media-type=\"{}\"/>\n",
                asset.id, asset.media_type
            ));
        }

        // Chapters
        let lang = if ir.metadata.language.is_empty() {
            "vi"
        } else {
            &ir.metadata.language
        };
        let footnote_ids: std::collections::HashSet<String> =
            ir.footnotes.iter().map(|f| f.id.clone()).collect();
        for (i, ch) in ir.chapters.iter().enumerate() {
            let idx = i + 1;
            let href = format!("chapter_{idx:02}.xhtml");
            zip.start_file(format!("OEBPS/{href}"), deflated)?;
            zip.write_all(render_chapter_xhtml(ch, lang, &asset_hrefs, &footnote_ids).as_bytes())?;
            manifest.push_str(&format!(
                "    <item id=\"ch_{idx:02}\" href=\"{href}\" media-type=\"application/xhtml+xml\"/>\n"
            ));
            spine.push_str(&format!("    <itemref idref=\"ch_{idx:02}\"/>\n"));
        }

        // Endnotes
        if !ir.footnotes.is_empty() {
            zip.start_file("OEBPS/endnotes.xhtml", deflated)?;
            zip.write_all(render_endnotes_xhtml(ir).as_bytes())?;
            manifest.push_str(
                "    <item id=\"endnotes\" href=\"endnotes.xhtml\" media-type=\"application/xhtml+xml\"/>\n",
            );
            spine.push_str("    <itemref idref=\"endnotes\"/>\n");
        }

        // nav.xhtml & toc.ncx
        let uid = format!("urn:uuid:{}", Uuid::new_v4());
        zip.start_file("OEBPS/nav.xhtml", deflated)?;
        zip.write_all(render_nav_xhtml(&ir.metadata.title, toc).as_bytes())?;
        manifest.push_str(
            "    <item id=\"nav\" href=\"nav.xhtml\" media-type=\"application/xhtml+xml\" properties=\"nav\"/>\n",
        );

        zip.start_file("OEBPS/toc.ncx", deflated)?;
        zip.write_all(render_toc_ncx(&uid, &ir.metadata.title, toc).as_bytes())?;
        manifest.push_str(
            "    <item id=\"ncx\" href=\"toc.ncx\" media-type=\"application/x-dtbncx+xml\"/>\n",
        );

        // content.opf
        let cover_meta = if ir.cover.is_some() {
            "    <meta name=\"cover\" content=\"cover-img\"/>\n"
        } else {
            ""
        };
        let opf = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="uid" xml:lang="{lang}">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:identifier id="uid">{uid}</dc:identifier>
    <dc:title>{title}</dc:title>
    <dc:language>{lang}</dc:language>
{creators}    <meta property="dcterms:modified">{modified}</meta>
{cover_meta}  </metadata>
  <manifest>
{manifest}  </manifest>
  <spine toc="ncx">
{spine}  </spine>
</package>"#,
            title = escape_xml(&ir.metadata.title),
            creators = ir
                .metadata
                .authors
                .iter()
                .map(|a| format!("    <dc:creator>{}</dc:creator>\n", escape_xml(a)))
                .collect::<String>(),
            modified = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ"),
        );
        zip.start_file("OEBPS/content.opf", deflated)?;
        zip.write_all(opf.as_bytes())?;
        zip.finish()?;
    }

    let verdict = validate_epub_archive(&tmp_path).and_then(|()| run_epubveri(&tmp_path));
    if let Err(e) = verdict {
        let _ = fs::remove_file(&tmp_path);
        return Err(e);
    }
    if output_path.exists() {
        fs::remove_file(output_path)?;
    }
    fs::rename(&tmp_path, output_path)?;
    Ok(())
}

/// Chạy `epubveri` (Rust thuần, không cần JVM); trả lỗi nếu có ERROR/FATAL.
pub fn run_epubveri(path: &Path) -> Result<(), EpubError> {
    let report = epubveri::validate_path(path)?;
    if report.is_valid() {
        return Ok(());
    }
    let details: Vec<String> = report
        .messages
        .iter()
        .filter(|m| {
            matches!(
                m.severity.as_str().to_uppercase().as_str(),
                "ERROR" | "FATAL"
            )
        })
        .take(10)
        .map(|m| {
            format!(
                "{}: {} [{}]",
                m.id,
                m.text,
                m.location.as_deref().unwrap_or("-")
            )
        })
        .collect();
    if details.is_empty() {
        return Err(EpubError::ValidationFailed(report.render_summary()));
    }
    Err(EpubError::ValidationFailed(details.join(" | ")))
}

/// Kiểm chuẩn cấu trúc EPUB 3: mimetype Stored đứng đầu, có container.xml, content.opf, nav.xhtml, toc.ncx.
pub fn validate_epub_archive(path: &Path) -> Result<(), EpubError> {
    let file = File::open(path)?;
    let mut archive = ZipArchive::new(file)?;
    if archive.is_empty() {
        return Err(EpubError::ValidationFailed("File EPUB rỗng".into()));
    }
    {
        let mut first = archive.by_index(0)?;
        if first.name() != "mimetype" {
            return Err(EpubError::ValidationFailed(
                "Entry đầu tiên phải là mimetype".into(),
            ));
        }
        if first.compression() != CompressionMethod::Stored {
            return Err(EpubError::ValidationFailed(
                "mimetype phải được lưu ở chế độ Stored (không nén)".into(),
            ));
        }
        let mut content = String::new();
        first.read_to_string(&mut content)?;
        if content != "application/epub+zip" {
            return Err(EpubError::ValidationFailed(
                "Nội dung mimetype không khớp application/epub+zip".into(),
            ));
        }
    }
    for required in [
        "META-INF/container.xml",
        "OEBPS/content.opf",
        "OEBPS/nav.xhtml",
        "OEBPS/toc.ncx",
    ] {
        archive
            .by_name(required)
            .map_err(|_| EpubError::ValidationFailed(format!("Thiếu file bắt buộc: {required}")))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use epubpress_core::{Block, BookMetadata, Chapter, RecookRules};
    use tempfile::tempdir;

    use super::*;
    use crate::media::ensure_cover_image;
    use crate::recook::run_recook_pipeline;
    use crate::toc_builder::build_smart_toc_l1_l2;

    #[test]
    fn e2e_recook_and_package_passes_validation() {
        let mut ir = BookIR {
            metadata: BookMetadata {
                title: "Sách Re-cook Tiếng Việt Ế Ắ Ổ".into(),
                authors: vec!["Tác giả".into()],
                language: "vi".into(),
                ..Default::default()
            },
            chapters: vec![Chapter {
                id: "raw".into(),
                title: "Raw".into(),
                blocks: vec![
                    Block::Paragraph {
                        id: "p1".into(),
                        html_inline: "Chương 1: Khởi đầu".into(),
                    },
                    Block::Paragraph {
                        id: "p2".into(),
                        html_inline: r#"<span class="calibre2">Hôm nay trời rất</span>"#.into(),
                    },
                    Block::Paragraph {
                        id: "p3".into(),
                        html_inline: "đẹp -- và mát...".into(),
                    },
                ],
            }],
            ..Default::default()
        };

        run_recook_pipeline(&mut ir, &RecookRules::default());
        let font = std::fs::read(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../app/assets/fonts/crimson-pro/Bold.ttf"),
        )
        .unwrap();
        ensure_cover_image(&mut ir, &font).unwrap();
        let toc = build_smart_toc_l1_l2(&mut ir);

        let dir = tempdir().unwrap();
        let out = dir.path().join("book_clean.epub");
        package_and_validate_epub(
            &ir,
            &toc,
            &PackageOptions {
                theme: ThemeId::Vintage,
                enable_drop_cap: true,
                include_inline_toc_page: true,
                font_files: vec![],
            },
            &out,
        )
        .unwrap();
        assert!(out.exists());
    }
}
