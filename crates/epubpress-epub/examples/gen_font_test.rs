//! Sinh `vietnamese_font_test.epub` (Task 0.4): mỗi họ font Static TTF đạt cổng 146 dấu
//! có 1 trang riêng, nhúng đủ 4 file (Medium/MediumItalic/Bold/BoldItalic) và hiển thị
//! đoạn văn mẫu + cụm dấu kép + bảng 146 nguyên âm có dấu ở cả 4 kiểu nét.

use std::fs::{self, File};
use std::io::Write;
use std::path::Path;

use epubpress_epub::font_gate::{audit_ttf_font, VIETNAMESE_146_CHARS};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

const DOUBLE_UPPER: &str = "Ế Ề Ể Ễ Ệ Ắ Ằ Ẳ Ẵ Ặ Ớ Ờ Ở Ỡ Ợ Ứ Ừ Ử Ữ Ự";
const DOUBLE_LOWER: &str = "ế ề ể ễ ệ ắ ằ ẳ ẵ ặ ớ ờ ở ỡ ợ ứ ừ ử ữ ự";
const SAMPLE_PARAGRAPH: &str =
    "Nguyễn Du viết: “Trăm năm trong cõi người ta, chữ tài chữ mệnh khéo là ghét nhau.” \
Ở những nơi xa xôi, người đọc vẫn thắp đèn dưới ánh trăng, lật từng trang sách cũ.";

/// (file, font-weight CSS, font-style CSS, nhãn hiển thị)
const STYLES: [(&str, u16, &str, &str); 4] = [
    ("Medium.ttf", 400, "normal", "Thường (Medium 500)"),
    ("MediumItalic.ttf", 400, "italic", "Nghiêng (Medium Italic)"),
    ("Bold.ttf", 700, "normal", "Đậm (Bold 700)"),
    ("BoldItalic.ttf", 700, "italic", "Đậm-Nghiêng (Bold Italic)"),
];

struct FamilyPage {
    dir: String,
    fonts: Vec<(String, Vec<u8>)>,
}

fn collect_families(fonts_root: &Path) -> Result<Vec<FamilyPage>, Box<dyn std::error::Error>> {
    let mut dirs: Vec<_> = fs::read_dir(fonts_root)?
        .flatten()
        .filter(|d| d.path().is_dir())
        .collect();
    dirs.sort_by_key(|d| d.file_name());

    let mut out = Vec::new();
    for d in dirs {
        let dir = d.file_name().to_string_lossy().to_string();
        let mut fonts = Vec::new();
        let mut ok = true;
        for (file, ..) in STYLES {
            let path = d.path().join(file);
            let Ok(bytes) = fs::read(&path) else {
                eprintln!("Bỏ qua họ {dir}: thiếu {file}");
                ok = false;
                break;
            };
            match audit_ttf_font(&bytes) {
                Ok(a) if a.is_valid() => fonts.push((file.to_string(), bytes)),
                Ok(a) => {
                    eprintln!(
                        "Bỏ qua họ {dir}/{file}: variable={}, thiếu {} dấu",
                        a.is_variable_font,
                        a.missing_chars.len()
                    );
                    ok = false;
                    break;
                }
                Err(e) => {
                    eprintln!("Bỏ qua họ {dir}/{file}: {e}");
                    ok = false;
                    break;
                }
            }
        }
        if ok {
            out.push(FamilyPage { dir, fonts });
        }
    }
    Ok(out)
}

fn family_xhtml(page: &FamilyPage) -> String {
    let face_name = format!("F-{}", page.dir);
    let mut css = String::new();
    for (file, weight, style, _) in STYLES {
        css.push_str(&format!(
            "@font-face {{ font-family: \"{face_name}\"; src: url(\"fonts/{}/{file}\"); \
             font-weight: {weight}; font-style: {style}; }}\n",
            page.dir
        ));
    }
    css.push_str(&format!(
        "body {{ font-family: \"{face_name}\", serif; line-height: 1.45; margin: 0 2%; }}\n\
         h1, h2 {{ font-weight: 700; }}\n\
         p {{ margin: 0 0 0.6em 0; }}\n\
         .glyphs {{ letter-spacing: 0.08em; word-spacing: 0.3em; }}\n"
    ));

    let mut body = format!("<h1>{}</h1>\n", page.dir);
    for (_, weight, style, label) in STYLES {
        body.push_str(&format!(
            "<h2>{label}</h2>\n\
             <div style=\"font-weight:{weight};font-style:{style}\">\n\
             <p>{SAMPLE_PARAGRAPH}</p>\n\
             <p class=\"glyphs\">{DOUBLE_UPPER}</p>\n\
             <p class=\"glyphs\">{DOUBLE_LOWER}</p>\n\
             <p class=\"glyphs\">{VIETNAMESE_146_CHARS}</p>\n\
             </div>\n"
        ));
    }

    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <html xmlns=\"http://www.w3.org/1999/xhtml\" xml:lang=\"vi\" lang=\"vi\">\n\
         <head><meta charset=\"utf-8\"/><title>{}</title><style>\n{css}</style></head>\n\
         <body>\n{body}</body>\n</html>",
        page.dir
    )
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let fonts_root = Path::new("app/assets/fonts");
    let out_path = Path::new("vietnamese_font_test.epub");
    let families = collect_families(fonts_root)?;
    if families.is_empty() {
        return Err(
            "Không có họ font Static TTF nào đạt cổng 146 dấu trong app/assets/fonts/".into(),
        );
    }

    let mut zip = ZipWriter::new(File::create(out_path)?);
    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    zip.start_file("mimetype", stored)?;
    zip.write_all(b"application/epub+zip")?;
    zip.start_file("META-INF/container.xml", deflated)?;
    zip.write_all(br#"<?xml version="1.0" encoding="UTF-8"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#)?;

    let mut manifest = String::new();
    let mut spine = String::new();
    let mut nav_items = String::new();

    for (i, page) in families.iter().enumerate() {
        let id = format!("f{:02}", i + 1);
        let href = format!("{id}.xhtml");
        zip.start_file(format!("OEBPS/{href}"), deflated)?;
        zip.write_all(family_xhtml(page).as_bytes())?;
        manifest.push_str(&format!(
            "<item id=\"{id}\" href=\"{href}\" media-type=\"application/xhtml+xml\"/>\n"
        ));
        spine.push_str(&format!("<itemref idref=\"{id}\"/>\n"));
        nav_items.push_str(&format!("<li><a href=\"{href}\">{}</a></li>\n", page.dir));

        for (j, (file, bytes)) in page.fonts.iter().enumerate() {
            let path = format!("OEBPS/fonts/{}/{file}", page.dir);
            zip.start_file(&path, deflated)?;
            zip.write_all(bytes)?;
            manifest.push_str(&format!(
                "<item id=\"{id}_ttf{j}\" href=\"fonts/{}/{file}\" media-type=\"font/ttf\"/>\n",
                page.dir
            ));
        }
    }

    zip.start_file("OEBPS/nav.xhtml", deflated)?;
    zip.write_all(
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\" xml:lang=\"vi\" lang=\"vi\">\n\
             <head><title>Mục lục</title></head>\n\
             <body><nav epub:type=\"toc\"><h1>Họ font thử nghiệm</h1><ol>\n{nav_items}</ol></nav></body>\n</html>"
        )
        .as_bytes(),
    )?;

    zip.start_file("OEBPS/content.opf", deflated)?;
    zip.write_all(
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <package xmlns=\"http://www.idpf.org/2007/opf\" version=\"3.0\" unique-identifier=\"uid\">\n\
             <metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\">\n\
             <dc:identifier id=\"uid\">urn:uuid:5d0e7a52-6a0e-4c0e-9d57-0e5f0e0f0e01</dc:identifier>\n\
             <dc:title>Test 146 Dấu Tiếng Việt - Boox Savi 6S</dc:title>\n\
             <dc:language>vi</dc:language>\n\
             <meta property=\"dcterms:modified\">2026-11-29T00:00:00Z</meta>\n\
             </metadata>\n<manifest>\n\
             <item id=\"nav\" href=\"nav.xhtml\" media-type=\"application/xhtml+xml\" properties=\"nav\"/>\n\
             {manifest}</manifest>\n<spine>\n{spine}</spine>\n</package>"
        )
        .as_bytes(),
    )?;
    zip.finish()?;

    println!(
        "Đã xuất {} với {} họ font ({} file TTF nhúng)",
        out_path.display(),
        families.len(),
        families.iter().map(|f| f.fonts.len()).sum::<usize>()
    );
    Ok(())
}
