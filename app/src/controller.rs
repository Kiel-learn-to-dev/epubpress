use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use epubpress_ai::FlmClient;
use epubpress_core::{compute_file_sha256, Block, BookIR, BookPreset, RecookRules, ThemeId};
use epubpress_epub::recook::RecookReport;
use epubpress_epub::{
    audit_ttf_font, build_smart_toc_l1_l2, ensure_cover_image, package_and_validate_epub,
    run_recook_pipeline, PackageOptions,
};
use epubpress_ingest::ingest_file;
use tokio::sync::oneshot;

#[derive(Debug, Clone)]
pub struct QueuedBook {
    pub file_hash: String,
    pub path: PathBuf,
    pub file_name: String,
    pub format_badge: String,
    pub status_label: String,
    pub progress_percent: i32,
    pub flagged_count: i32,
    /// Id ảnh người dùng bỏ tick ở tab "Duyệt ảnh" — sẽ bị loại khỏi bản xuất.
    pub excluded_assets: HashSet<String>,
}

#[derive(Default)]
pub struct QueueState {
    pub items: Vec<QueuedBook>,
    pub preset: BookPreset,
    pub cancel_flag: Arc<AtomicBool>,
    pub lan_shutdown: Option<oneshot::Sender<()>>,
    /// Đang có một lượt Chạy hoạt động (chặn bấm Chạy hai lần).
    pub running: bool,
    /// Nhật ký xử lý hiển thị ở tab "Nhật ký".
    pub log: Vec<String>,
}

impl QueueState {
    pub fn add_path(&mut self, path: PathBuf) -> Result<usize, String> {
        let hash = compute_file_sha256(&path).map_err(|e| e.to_string())?;
        if let Some(pos) = self.items.iter().position(|i| i.file_hash == hash) {
            return Ok(pos);
        }
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("unknown")
            .to_string();
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("FILE")
            .to_uppercase();
        self.items.push(QueuedBook {
            file_hash: hash,
            path,
            file_name,
            format_badge: ext,
            status_label: "Đang chờ".to_string(),
            progress_percent: 0,
            flagged_count: 0,
            excluded_assets: HashSet::new(),
        });
        Ok(self.items.len() - 1)
    }

    pub fn request_pause(&self) {
        self.cancel_flag.store(true, Ordering::Relaxed);
    }

    pub fn clear_pause(&self) {
        self.cancel_flag.store(false, Ordering::Relaxed);
    }
}

const DEFAULT_COVER_FONT: &[u8] = include_bytes!("../assets/fonts/crimson-pro/Bold.ttf");

/// Bộ Static TTF mặc định (Crimson Pro) nhúng vào EPUB, đã qua Font Gate 146 dấu khi đóng gói.
fn default_font_files() -> Vec<(String, Vec<u8>)> {
    vec![
        (
            "Medium.ttf".into(),
            include_bytes!("../assets/fonts/crimson-pro/Medium.ttf").to_vec(),
        ),
        (
            "MediumItalic.ttf".into(),
            include_bytes!("../assets/fonts/crimson-pro/MediumItalic.ttf").to_vec(),
        ),
        ("Bold.ttf".into(), DEFAULT_COVER_FONT.to_vec()),
        (
            "BoldItalic.ttf".into(),
            include_bytes!("../assets/fonts/crimson-pro/BoldItalic.ttf").to_vec(),
        ),
    ]
}

pub fn run_fast_recook_file(
    input_path: &Path,
    output_dir: &Path,
    theme: ThemeId,
    rules: &RecookRules,
    excluded_assets: &HashSet<String>,
) -> Result<(PathBuf, String), String> {
    let (_fmt, mut ir) = ingest_file(input_path).map_err(|e| e.to_string())?;
    for asset in &mut ir.assets {
        if excluded_assets.contains(&asset.id) {
            asset.excluded = true;
        }
    }
    let report = run_recook_pipeline(&mut ir, rules);
    let chapters = ir.chapters.len();
    let images_kept = ir.assets.iter().filter(|a| !a.excluded).count();
    ensure_cover_image(&mut ir, DEFAULT_COVER_FONT).map_err(|e| e.to_string())?;
    let toc = build_smart_toc_l1_l2(&mut ir);

    let stem = input_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("book");
    let out_path = output_dir.join(format!("{stem}_savi6s.epub"));
    package_and_validate_epub(
        &ir,
        &toc,
        &PackageOptions {
            theme,
            enable_drop_cap: rules.enable_drop_cap,
            include_inline_toc_page: false,
            font_files: default_font_files(),
        },
        &out_path,
    )
    .map_err(|e| e.to_string())?;
    let summary = format!(
        "{} · {chapters} chương · giữ {images_kept} ảnh",
        summarize_report(&report)
    );
    Ok((out_path, summary))
}

/// Mô tả ngắn những gì Re-cook đã làm với sách.
pub fn summarize_report(r: &RecookReport) -> String {
    let junk =
        r.junk_images.blank_removed + r.junk_images.tiny_removed + r.junk_images.watermark_removed;
    format!(
        "đã dọn {} header/footer/số trang · khâu {} đoạn ngắt cứng · loại {} ảnh rác",
        r.artifacts_removed, r.paragraphs_merged, junk
    )
}

/// Trích văn bản trang đầu có nội dung (tiêu đề + vài đoạn) để xem trước.
pub fn page_text(ir: &BookIR) -> String {
    let count = |ch: &epubpress_core::Chapter| {
        ch.blocks
            .iter()
            .filter(|b| matches!(b, Block::Paragraph { .. }))
            .count()
    };
    let Some(ch) = ir
        .chapters
        .iter()
        .find(|c| count(c) >= 3)
        .or_else(|| ir.chapters.first())
    else {
        return String::new();
    };
    let mut parts: Vec<String> = Vec::new();
    if !ch.title.trim().is_empty() {
        parts.push(ch.title.trim().to_uppercase());
    }
    for b in &ch.blocks {
        if parts.len() >= 9 {
            break;
        }
        match b {
            Block::Heading { text, .. } => parts.push(text.trim().to_string()),
            Block::Paragraph { html_inline, .. } => {
                let t = epubpress_core::strip_html_tags(html_inline);
                if !t.trim().is_empty() {
                    parts.push(t.trim().to_string());
                }
            }
            _ => {}
        }
    }
    parts.join(
        "

",
    )
}

pub struct PreviewData {
    pub title: String,
    pub before: String,
    pub after: String,
    pub summary: String,
    pub toc: Vec<(String, String)>,
    pub images: Vec<(String, String, bool)>,
}

/// Đọc sách, chụp bản gốc, chạy Re-cook thử trong bộ nhớ (không ghi file) để xem trước "Sau".
pub fn build_preview(
    path: &Path,
    rules: &RecookRules,
    excluded: &HashSet<String>,
) -> Result<PreviewData, String> {
    let (_fmt, mut ir) = ingest_file(path).map_err(|e| e.to_string())?;
    let before = page_text(&ir);
    let report = run_recook_pipeline(&mut ir, rules);
    let after = page_text(&ir);
    Ok(PreviewData {
        title: ir.metadata.title.clone(),
        before,
        after,
        summary: summarize_report(&report),
        toc: ir
            .chapters
            .iter()
            .map(|c| (c.id.clone(), c.title.clone()))
            .collect(),
        images: ir
            .assets
            .iter()
            .map(|a| {
                (
                    a.id.clone(),
                    format!("{} ({}×{})", a.id, a.width, a.height),
                    a.excluded || excluded.contains(&a.id),
                )
            })
            .collect(),
    })
}

pub fn check_windows_font(path: &Path) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("Không đọc được file font: {e}"))?;
    let audit = audit_ttf_font(&bytes).map_err(|e| e.to_string())?;
    if audit.is_variable_font {
        return Err("Từ chối Variable Font! Vui lòng chọn Static TTF.".into());
    }
    if !audit.missing_chars.is_empty() {
        let missing: String = audit.missing_chars.iter().take(20).collect();
        return Err(format!(
            "Thiếu {} dấu tiếng Việt: {missing}",
            audit.missing_chars.len()
        ));
    }
    Ok(format!(
        "Đạt chuẩn 146/146 dấu: {}",
        path.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("font.ttf")
    ))
}

pub async fn fetch_flm_models(base_url: &str) -> Result<Vec<String>, String> {
    FlmClient::new(base_url)
        .list_models()
        .await
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    #[test]
    fn fast_recook_mobi_and_azw3_fixtures_pass_epubveri() {
        let fx = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../crates/epubpress-ingest/tests/fixtures");
        let out = tempfile::tempdir().unwrap();
        for name in ["sample.mobi", "sample.azw3"] {
            let t = Instant::now();
            let path = super::run_fast_recook_file(
                &fx.join(name),
                out.path(),
                epubpress_core::ThemeId::Vintage,
                &epubpress_core::RecookRules::default(),
                &HashSet::new(),
            )
            .unwrap_or_else(|e| panic!("{name}: {e}"))
            .0;
            epubpress_epub::run_epubveri(&path).unwrap();
            eprintln!("{name}: {:?}", t.elapsed());
        }
    }
    use std::io::Write;
    use tempfile::NamedTempFile;

    use super::*;

    #[test]
    fn queue_state_deduplicates_and_toggles_pause() {
        let mut tmp = NamedTempFile::new().unwrap();
        tmp.write_all(b"sample content").unwrap();
        let mut state = QueueState::default();
        let idx1 = state.add_path(tmp.path().to_path_buf()).unwrap();
        let idx2 = state.add_path(tmp.path().to_path_buf()).unwrap();
        assert_eq!(idx1, idx2);
        assert_eq!(state.items.len(), 1);

        state.request_pause();
        assert!(state.cancel_flag.load(Ordering::Relaxed));
        state.clear_pause();
        assert!(!state.cancel_flag.load(Ordering::Relaxed));
    }
}
