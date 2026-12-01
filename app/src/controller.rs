use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use epubpress_core::{compute_file_sha256, BookPreset, CheckpointDb, RecookRules, ThemeId};
use epubpress_epub::{
    audit_ttf_font, ensure_cover_image, package_and_validate_epub, prepare_export, PackageOptions,
    PreparedBook, RecookCache,
};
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
    /// File EPUB xuất gần nhất (để nút "Mở thư mục đã xuất").
    pub last_output: Option<PathBuf>,
    pub edit_db: Option<Arc<CheckpointDb>>,
    pub editor: Option<crate::edit_controller::EditSession>,
    pub preview_generation: u64,
    pub recook_cache: Arc<Mutex<RecookCache>>,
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

#[cfg(test)]
pub fn run_fast_recook_file(
    input_path: &Path,
    output_dir: &Path,
    theme: ThemeId,
    rules: &RecookRules,
    excluded_assets: &HashSet<String>,
) -> Result<(PathBuf, String), String> {
    let prepared = epubpress_epub::prepare_book(
        input_path,
        rules,
        &epubpress_core::BookEdits::default(),
        &mut RecookCache::default(),
    )
    .map_err(|error| error.to_string())?;
    export_prepared(
        input_path,
        output_dir,
        theme,
        rules,
        excluded_assets,
        &prepared,
    )
}

pub fn export_prepared(
    input_path: &Path,
    output_dir: &Path,
    theme: ThemeId,
    rules: &RecookRules,
    excluded_assets: &HashSet<String>,
    prepared: &PreparedBook,
) -> Result<(PathBuf, String), String> {
    let (mut ir, toc) = prepare_export(prepared).map_err(|error| error.to_string())?;
    for asset in &mut ir.assets {
        if excluded_assets.contains(&asset.id) {
            asset.excluded = true;
        }
    }
    let chapters = ir.chapters.len();
    let images_kept = ir.assets.iter().filter(|a| !a.excluded).count();
    ensure_cover_image(&mut ir, DEFAULT_COVER_FONT).map_err(|e| e.to_string())?;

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
    let mut summary = format!(
        "{} · {chapters} chương · giữ {images_kept} ảnh",
        summarize_report(prepared)
    );
    let orphaned = prepared.apply_report.orphaned_block_indices.len()
        + prepared.apply_report.orphaned_toc_indices.len();
    if orphaned > 0 {
        summary.push_str(&format!(
            " · {orphaned} bản sửa chưa áp được; xem lại trong Xem trước"
        ));
    }
    Ok((out_path, summary))
}

/// Mô tả ngắn những gì Re-cook đã làm với sách.
pub fn summarize_report(prepared: &PreparedBook) -> String {
    let r = &prepared.recook_report;
    let junk =
        r.junk_images.blank_removed + r.junk_images.tiny_removed + r.junk_images.watermark_removed;
    let joined = r.paragraphs_merged + prepared.apply_report.joined_origins.len();
    format!(
        "đã dọn {} header/footer/số trang · nối {joined} chỗ ngắt dòng · loại {junk} ảnh rác",
        r.artifacts_removed
    )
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
