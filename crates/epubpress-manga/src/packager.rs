use std::fs::File;
use std::io::Write;
use std::path::Path;

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use crate::error::MangaError;
use crate::split::ReadingDirection;

pub fn pack_cbz(pages: &[Vec<u8>], output_path: &Path) -> Result<(), MangaError> {
    let mut zip = ZipWriter::new(File::create(output_path)?);
    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    for (i, page) in pages.iter().enumerate() {
        zip.start_file(format!("page_{:04}.jpg", i + 1), stored)?;
        zip.write_all(page)?;
    }
    zip.finish()?;
    Ok(())
}

pub fn pack_fixed_layout_epub(
    title: &str,
    dir: ReadingDirection,
    pages: &[Vec<u8>],
    output_path: &Path,
) -> Result<(), MangaError> {
    let mut zip = ZipWriter::new(File::create(output_path)?);
    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    zip.start_file("mimetype", stored)?;
    zip.write_all(b"application/epub+zip")?;
    zip.start_file("META-INF/container.xml", deflated)?;
    zip.write_all(br#"<?xml version="1.0" encoding="UTF-8"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#)?;

    let mut manifest = String::new();
    let mut spine = String::new();
    for (i, bytes) in pages.iter().enumerate() {
        let idx = i + 1;
        zip.start_file(format!("OEBPS/images/p_{idx:04}.jpg"), stored)?;
        zip.write_all(bytes)?;
        let xhtml = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?><html xmlns="http://www.w3.org/1999/xhtml"><head><meta name="viewport" content="width=758, height=1024"/><title>Page {idx}</title></head><body style="margin:0;padding:0"><img src="images/p_{idx:04}.jpg" style="width:100%;height:100%"/></body></html>"#
        );
        zip.start_file(format!("OEBPS/p_{idx:04}.xhtml"), deflated)?;
        zip.write_all(xhtml.as_bytes())?;
        manifest.push_str(&format!(
            "    <item id=\"img_{idx}\" href=\"images/p_{idx:04}.jpg\" media-type=\"image/jpeg\"/>\n    <item id=\"pg_{idx}\" href=\"p_{idx:04}.xhtml\" media-type=\"application/xhtml+xml\"/>\n"
        ));
        spine.push_str(&format!("    <itemref idref=\"pg_{idx}\"/>\n"));
    }

    let ppd = match dir {
        ReadingDirection::Rtl => "rtl",
        ReadingDirection::Ltr => "ltr",
    };
    let opf = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="uid" prefix="rendition: http://www.idpf.org/vocab/rendition/#">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:identifier id="uid">urn:uuid:epubpress-manga</dc:identifier>
    <dc:title>{title}</dc:title>
    <dc:language>vi</dc:language>
    <meta property="rendition:layout">pre-paginated</meta>
    <meta property="dcterms:modified">2026-11-29T00:00:00Z</meta>
  </metadata>
  <manifest>{manifest}</manifest>
  <spine page-progression-direction="{ppd}">{spine}</spine>
</package>"#
    );
    zip.start_file("OEBPS/content.opf", deflated)?;
    zip.write_all(opf.as_bytes())?;
    zip.finish()?;
    Ok(())
}
