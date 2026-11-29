use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use epubpress_epub::font_gate::{audit_ttf_font, VIETNAMESE_146_CHARS};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

const DOUBLE_UPPER: &str = "Ế Ề Ể Ễ Ệ Ắ Ằ Ẳ Ẵ Ặ Ớ Ờ Ở Ỡ Ợ Ứ Ừ Ử Ữ Ự";
const DOUBLE_LOWER: &str = "ế ề ể ễ ệ ắ ằ ẳ ẵ ặ ớ ờ ở ỡ ợ ứ ừ ử ữ ự";

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let fonts_root = Path::new("app/assets/fonts");
    let out_path = Path::new("vietnamese_font_test.epub");
    let mut zip = ZipWriter::new(File::create(out_path)?);
    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    zip.start_file("mimetype", stored)?;
    zip.write_all(b"application/epub+zip")?;
    zip.start_file("META-INF/container.xml", deflated)?;
    zip.write_all(br#"<?xml version="1.0" encoding="UTF-8"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#)?;

    let mut found_fonts: Vec<(String, PathBuf)> = Vec::new();
    if let Ok(dirs) = fs::read_dir(fonts_root) {
        for d in dirs.flatten() {
            if d.path().is_dir() {
                if let Ok(files) = fs::read_dir(d.path()) {
                    for f in files.flatten() {
                        if f.path().extension().and_then(|e| e.to_str()) == Some("ttf") {
                            let bytes = fs::read(f.path())?;
                            if let Ok(audit) = audit_ttf_font(&bytes) {
                                if audit.is_valid() {
                                    found_fonts.push((
                                        f.file_name().to_string_lossy().to_string(),
                                        f.path(),
                                    ));
                                } else {
                                    eprintln!(
                                        "Bỏ qua {:?}: variable={}, thiếu {} dấu",
                                        f.path(),
                                        audit.is_variable_font,
                                        audit.missing_chars.len()
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    let xhtml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<html xmlns="http://www.w3.org/1999/xhtml" xml:lang="vi" lang="vi">
<head><title>Test 146 Dấu Savi 6S</title></head>
<body>
  <h1>Kiểm thử 146 dấu tiếng Việt (Boox Savi 6S — 212 PPI)</h1>
  <p><strong>Dấu kép HOA:</strong> {DOUBLE_UPPER}</p>
  <p><strong>Dấu kép thường:</strong> {DOUBLE_LOWER}</p>
  <p><strong>Đầy đủ:</strong> {VIETNAMESE_146_CHARS}</p>
  <p>Số font Static TTF đạt chuẩn tìm thấy: {}</p>
</body>
</html>"#,
        found_fonts.len()
    );
    zip.start_file("OEBPS/ch_01.xhtml", deflated)?;
    zip.write_all(xhtml.as_bytes())?;
    zip.start_file("OEBPS/nav.xhtml", deflated)?;
    zip.write_all(br#"<?xml version="1.0" encoding="UTF-8"?><html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><head><title>TOC</title></head><body><nav epub:type="toc"><ol><li><a href="ch_01.xhtml">Test</a></li></ol></nav></body></html>"#)?;
    zip.start_file("OEBPS/content.opf", deflated)?;
    zip.write_all(br#"<?xml version="1.0" encoding="UTF-8"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="uid"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="uid">urn:uuid:vn-font-test</dc:identifier><dc:title>Test 146 Dau VN</dc:title><dc:language>vi</dc:language><meta property="dcterms:modified">2026-11-29T00:00:00Z</meta></metadata><manifest><item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/><item id="c1" href="ch_01.xhtml" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="c1"/></spine></package>"#)?;
    zip.finish()?;
    println!("Đã xuất {}", out_path.display());
    Ok(())
}
