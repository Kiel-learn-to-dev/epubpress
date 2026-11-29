use std::io::{Cursor, Read};
use std::path::Path;
use std::time::Instant;

use epubpress_core::{
    compute_bytes_sha256, Block, BookIR, BookMetadata, Chapter, Footnote, ImageAsset, RecookRules,
    ThemeId,
};
use epubpress_epub::{
    build_smart_toc_l1_l2, ensure_cover_image, package_and_validate_epub, run_epubveri,
    run_recook_pipeline, PackageOptions,
};
use image::{ImageFormat, Rgb, RgbImage};

fn png(img: &RgbImage) -> Vec<u8> {
    let mut buf = Cursor::new(Vec::new());
    img.write_to(&mut buf, ImageFormat::Png).unwrap();
    buf.into_inner()
}

fn asset(id: &str, img: &RgbImage) -> ImageAsset {
    let data = png(img);
    ImageAsset {
        id: id.into(),
        media_type: "image/png".into(),
        sha256: compute_bytes_sha256(&data),
        data,
        width: img.width(),
        height: img.height(),
        excluded: false,
    }
}

fn p(id: &str, html: &str) -> Block {
    Block::Paragraph {
        id: id.into(),
        html_inline: html.into(),
    }
}

fn fonts_dir() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/assets/fonts/crimson-pro")
}

fn dirty_book() -> BookIR {
    let mut real = RgbImage::from_pixel(400, 300, Rgb([190, 190, 190]));
    for x in 0..400 {
        real.put_pixel(x, x % 300, Rgb([0, 0, 0]));
    }
    let logo = RgbImage::from_pixel(100, 100, Rgb([90, 90, 90]));
    let white = RgbImage::from_pixel(200, 200, Rgb([255, 255, 255]));
    let icon = RgbImage::from_pixel(32, 32, Rgb([5, 5, 5]));

    let mut blocks = vec![
        p("a1", "Lời nói đầu"),
        p(
            "a2",
            r#"<span class="calibre3" style="color:#000;position:absolute">Hôm nay trời rất</span>"#,
        ),
        p("a3", "đẹp và mát mẻ."),
        p(
            "a4",
            r#"Anh nói "Xin chào..." -- rồi đi. <a href="n1" epub:type="noteref" class="x">1</a>"#,
        ),
        p("a5", "Chương 1: Khởi đầu"),
    ];
    for i in 0..5 {
        blocks.push(p(&format!("h{i}"), "Đắc Nhân Tâm - Dale Carnegie"));
        blocks.push(p(
            &format!("t{i}"),
            &format!("Nội dung đoạn số {i} khá dài để không bị coi là tiêu đề lặp."),
        ));
    }
    blocks.push(p("pg", "Trang 45"));
    blocks.push(Block::Table {
        headers: vec!["Tên".into(), "Giá".into()],
        rows: vec![vec!["Sách".into(), "10 kg".into()]],
    });
    blocks.push(Block::Figure {
        asset_id: "real".into(),
        caption: Some("Hình thật".into()),
        alt: "hình".into(),
    });
    for i in 0..4 {
        blocks.push(Block::Figure {
            asset_id: "logo".into(),
            caption: None,
            alt: format!("logo{i}"),
        });
    }
    blocks.push(Block::Figure {
        asset_id: "white".into(),
        caption: None,
        alt: "".into(),
    });
    blocks.push(Block::Figure {
        asset_id: "icon".into(),
        caption: None,
        alt: "".into(),
    });
    blocks.push(p("a6", "Chương 2: Hành trình"));
    blocks.push(p("a7", "Kết thúc."));

    BookIR {
        metadata: BookMetadata {
            title: "Sách Re-cook Tiếng Việt Ế Ắ Ổ".into(),
            authors: vec!["Nguyễn Văn Ạ".into()],
            language: "vi".into(),
            ..Default::default()
        },
        chapters: vec![Chapter {
            id: "raw".into(),
            title: "Raw".into(),
            blocks,
        }],
        footnotes: vec![Footnote {
            id: "n1".into(),
            label: "1".into(),
            content_html: "Chú thích mẫu.".into(),
        }],
        assets: vec![
            asset("real", &real),
            asset("logo", &logo),
            asset("white", &white),
            asset("icon", &icon),
        ],
        ..Default::default()
    }
}

#[test]
fn e2e_recook_dirty_epub_passes_epubveri() {
    let dir = fonts_dir();
    let font_files: Vec<(String, Vec<u8>)> = [
        "Medium.ttf",
        "MediumItalic.ttf",
        "Bold.ttf",
        "BoldItalic.ttf",
    ]
    .iter()
    .map(|n| (n.to_string(), std::fs::read(dir.join(n)).unwrap()))
    .collect();
    let cover_font = font_files[2].1.clone();

    let started = Instant::now();
    let mut ir = dirty_book();
    let report = run_recook_pipeline(&mut ir, &RecookRules::default());
    ensure_cover_image(&mut ir, &cover_font).unwrap();
    let toc = build_smart_toc_l1_l2(&mut ir);

    assert!(
        report.artifacts_removed >= 6,
        "header lặp + số trang phải bị xóa"
    );
    assert_eq!(report.paragraphs_merged, 1);
    assert_eq!(report.junk_images.blank_removed, 1);
    assert_eq!(report.junk_images.tiny_removed, 1);
    assert_eq!(report.junk_images.watermark_removed, 1);
    assert_eq!(toc.len(), 3, "Lời nói đầu + Chương 1 + Chương 2");

    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("clean.epub");
    package_and_validate_epub(
        &ir,
        &toc,
        &PackageOptions {
            theme: ThemeId::Vintage,
            enable_drop_cap: true,
            include_inline_toc_page: true,
            font_files,
        },
        &out,
    )
    .expect("pipeline phải pass epubveri");
    assert!(
        started.elapsed().as_secs_f32() < 5.0,
        "Re-cook nhanh phải gọn (debug build)"
    );

    // mimetype là entry đầu tiên, Stored, không extra field
    let mut zip = zip::ZipArchive::new(std::fs::File::open(&out).unwrap()).unwrap();
    {
        let mut first = zip.by_index(0).unwrap();
        assert_eq!(first.name(), "mimetype");
        assert_eq!(first.compression(), zip::CompressionMethod::Stored);
        assert!(first.extra_data().map(|e| e.is_empty()).unwrap_or(true));
        let mut s = String::new();
        first.read_to_string(&mut s).unwrap();
        assert_eq!(s, "application/epub+zip");
    }
    let mut opf = String::new();
    zip.by_name("OEBPS/content.opf")
        .unwrap()
        .read_to_string(&mut opf)
        .unwrap();
    assert!(opf.contains(r#"properties="cover-image""#));
    assert!(opf.contains(r#"<meta name="cover" content="cover-img"/>"#));
    let order = [
        "cover",
        "titlepage",
        "toc_page",
        "ch_01",
        "ch_03",
        "endnotes",
    ];
    let pos: Vec<usize> = order
        .iter()
        .map(|id| opf.find(&format!(r#"idref="{id}""#)).unwrap())
        .collect();
    assert!(pos.windows(2).all(|w| w[0] < w[1]), "spine sai thứ tự");

    let mut ch = String::new();
    zip.by_name("OEBPS/chapter_01.xhtml")
        .unwrap()
        .read_to_string(&mut ch)
        .unwrap();
    assert!(ch.contains(r#"xml:lang="vi" lang="vi""#));
    assert!(!ch.contains("calibre") && !ch.contains("style="));
    assert!(ch.contains("“Xin chào…”"));
    assert!(ch.contains(r#"epub:type="noteref""#));

    run_epubveri(&out).unwrap();
}

#[test]
fn packager_rejects_variable_or_incomplete_font() {
    let mut ir = dirty_book();
    let toc = build_smart_toc_l1_l2(&mut ir);
    let tmp = tempfile::tempdir().unwrap();
    let res = package_and_validate_epub(
        &ir,
        &toc,
        &PackageOptions {
            theme: ThemeId::Academic,
            enable_drop_cap: false,
            include_inline_toc_page: false,
            font_files: vec![("Bad.ttf".into(), vec![0u8; 64])],
        },
        &tmp.path().join("x.epub"),
    );
    assert!(res.is_err());
    assert!(!tmp.path().join("x.epub").exists());
}
