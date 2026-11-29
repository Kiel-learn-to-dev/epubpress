#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod controller;

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use controller::{
    build_preview, check_windows_font, fetch_flm_models, run_fast_recook_file, QueueState,
};
use epubpress_core::{RecookRules, ThemeId};
use epubpress_lan::serve_lan;
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use tokio::sync::oneshot;

slint::include_modules!();

/// Các hộp thoại chọn file/thư mục. Tách ra để test e2e thay được bằng đường dẫn cố định.
pub struct Pickers {
    pub files: Box<dyn Fn() -> Option<Vec<PathBuf>>>,
    pub font: Box<dyn Fn() -> Option<PathBuf>>,
    pub folder: Box<dyn Fn() -> Option<PathBuf>>,
}

impl Pickers {
    fn native() -> Self {
        Self {
            files: Box::new(|| {
                rfd::FileDialog::new()
                    .add_filter(
                        "Ebooks",
                        &[
                            "epub", "mobi", "azw3", "prc", "fb2", "docx", "txt", "md", "pdf", "cbz",
                        ],
                    )
                    .pick_files()
            }),
            font: Box::new(|| {
                rfd::FileDialog::new()
                    .add_filter("TrueType Font", &["ttf"])
                    .pick_file()
            }),
            folder: Box::new(|| rfd::FileDialog::new().pick_folder()),
        }
    }
}

fn lock_state(st: &Mutex<QueueState>) -> MutexGuard<'_, QueueState> {
    st.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn theme_from_index(idx: i32) -> ThemeId {
    match idx {
        1 => ThemeId::EditorialNyt,
        2 => ThemeId::Academic,
        _ => ThemeId::Vintage,
    }
}

fn sync_queue_to_ui(ui: &MainWindow, state: &QueueState) {
    let rows: Vec<QueueItem> = state
        .items
        .iter()
        .map(|it| QueueItem {
            id: SharedString::from(&it.file_hash),
            file_name: SharedString::from(&it.file_name),
            format_badge: SharedString::from(&it.format_badge),
            status_label: SharedString::from(&it.status_label),
            progress_percent: it.progress_percent,
            flagged_count: it.flagged_count,
        })
        .collect();
    ui.set_queue_items(ModelRc::new(Rc::new(VecModel::from(rows))));
}

/// Cập nhật một mục trong hàng đợi từ luồng nền rồi đồng bộ lên UI.
fn update_item_async(
    ui_w: &slint::Weak<MainWindow>,
    st: &Arc<Mutex<QueueState>>,
    idx: usize,
    status: String,
    progress: i32,
) {
    {
        let mut guard = lock_state(st);
        if let Some(item) = guard.items.get_mut(idx) {
            item.status_label = status;
            item.progress_percent = progress;
        }
    }
    let ui_c = ui_w.clone();
    let st_c = Arc::clone(st);
    let _ = slint::invoke_from_event_loop(move || {
        if let Some(win) = ui_c.upgrade() {
            let guard = lock_state(&st_c);
            sync_queue_to_ui(&win, &guard);
        }
    });
}

fn rules_from_ui(win: &MainWindow) -> RecookRules {
    RecookRules {
        strip_legacy_css: win.get_rule_strip_css(),
        remove_repeated_headers_footers: win.get_rule_headers(),
        reflow_hard_line_breaks: win.get_rule_reflow(),
        filter_junk_images: win.get_rule_junk_images(),
        enable_drop_cap: win.get_rule_drop_cap(),
        convert_images_grayscale: win.get_rule_grayscale(),
    }
}

fn sync_log_to_ui(ui: &MainWindow, state: &QueueState) {
    let lines: Vec<SharedString> = state.log.iter().rev().map(SharedString::from).collect();
    ui.set_log_lines(ModelRc::new(Rc::new(VecModel::from(lines))));
}

fn push_log_async(ui_w: &slint::Weak<MainWindow>, st: &Arc<Mutex<QueueState>>, line: String) {
    lock_state(st).log.push(line);
    let ui_c = ui_w.clone();
    let st_c = Arc::clone(st);
    let _ = slint::invoke_from_event_loop(move || {
        if let Some(win) = ui_c.upgrade() {
            sync_log_to_ui(&win, &lock_state(&st_c));
        }
    });
}

/// Nạp xem trước ở luồng nền (đọc sách + Re-cook thử trong bộ nhớ) rồi cập nhật UI.
fn load_preview(
    win: &MainWindow,
    state: &Arc<Mutex<QueueState>>,
    handle: &tokio::runtime::Handle,
    idx: i32,
) {
    let (path, excluded) = {
        let guard = lock_state(state);
        match guard.items.get(idx as usize) {
            Some(it) => (it.path.clone(), it.excluded_assets.clone()),
            None => return,
        }
    };
    win.set_selected_queue_index(idx);
    win.set_preview_loading(true);
    let rules = rules_from_ui(win);
    let ui_w = win.as_weak();
    handle.spawn(async move {
        let res = tokio::task::spawn_blocking(move || build_preview(&path, &rules, &excluded))
            .await
            .map_err(|e| e.to_string())
            .and_then(|r| r);
        let _ = slint::invoke_from_event_loop(move || {
            let Some(win) = ui_w.upgrade() else { return };
            if win.get_selected_queue_index() != idx {
                return; // người dùng đã chọn cuốn khác
            }
            win.set_preview_loading(false);
            match res {
                Ok(p) => {
                    win.set_preview_title(SharedString::from(p.title));
                    win.set_preview_before(SharedString::from(p.before));
                    win.set_preview_after(SharedString::from(p.after));
                    win.set_recook_summary(SharedString::from(p.summary));
                    let toc: Vec<TocRow> = p
                        .toc
                        .into_iter()
                        .map(|(id, title)| TocRow {
                            id: id.into(),
                            title: title.into(),
                            ai_suggested: false,
                        })
                        .collect();
                    win.set_toc_rows(ModelRc::new(Rc::new(VecModel::from(toc))));
                    let imgs: Vec<ImageRow> = p
                        .images
                        .into_iter()
                        .map(|(id, label, excluded)| ImageRow {
                            id: id.into(),
                            label: label.into(),
                            excluded,
                        })
                        .collect();
                    win.set_image_rows(ModelRc::new(Rc::new(VecModel::from(imgs))));
                    win.set_diff_rows(ModelRc::new(Rc::new(VecModel::from(Vec::<DiffRow>::new()))));
                }
                Err(e) => {
                    win.set_preview_title(SharedString::from("Không đọc được sách"));
                    win.set_preview_before(SharedString::from(e.clone()));
                    win.set_preview_after(SharedString::from(e));
                    win.set_recook_summary(SharedString::new());
                    win.set_toc_rows(ModelRc::new(Rc::new(VecModel::from(Vec::<TocRow>::new()))));
                    win.set_image_rows(ModelRc::new(Rc::new(VecModel::from(
                        Vec::<ImageRow>::new(),
                    ))));
                }
            }
        });
    });
}

/// Nối toàn bộ callback của UI với logic ứng dụng.
fn wire(
    ui: &MainWindow,
    handle: tokio::runtime::Handle,
    state: Arc<Mutex<QueueState>>,
    pickers: Rc<Pickers>,
) {
    // Thêm file đa định dạng
    {
        let ui_weak = ui.as_weak();
        let st = Arc::clone(&state);
        let pickers = Rc::clone(&pickers);
        let rt_h = handle.clone();
        ui.on_add_files_clicked(move || {
            let Some(files) = (pickers.files)() else {
                return;
            };
            let mut guard = lock_state(&st);
            let first_new = guard.items.len();
            for path in files {
                let _ = guard.add_path(path);
            }
            if let Some(win) = ui_weak.upgrade() {
                sync_queue_to_ui(&win, &guard);
                let has_new = guard.items.len() > first_new;
                let auto_select = has_new && win.get_selected_queue_index() < 0;
                drop(guard);
                if auto_select {
                    load_preview(&win, &st, &rt_h, first_new as i32);
                }
            }
        });
    }

    // Chọn sách trong hàng đợi -> tải bản xem trước 3:4, TOC và danh sách ảnh
    {
        let ui_weak = ui.as_weak();
        let st = Arc::clone(&state);
        let rt_h = handle.clone();
        ui.on_select_item(move |idx| {
            if let Some(win) = ui_weak.upgrade() {
                load_preview(&win, &st, &rt_h, idx);
            }
        });
    }

    // Đổi quy tắc / theme -> tính lại xem trước cho cuốn đang chọn
    {
        let ui_weak = ui.as_weak();
        let st = Arc::clone(&state);
        let rt_h = handle.clone();
        ui.on_rules_changed(move || {
            if let Some(win) = ui_weak.upgrade() {
                let sel = win.get_selected_queue_index();
                if sel >= 0 {
                    load_preview(&win, &st, &rt_h, sel);
                }
            }
        });
    }

    // Duyệt ảnh: bỏ/giữ ảnh cho sách đang chọn
    {
        let ui_weak = ui.as_weak();
        let st = Arc::clone(&state);
        ui.on_toggle_image_excluded(move |row, excluded| {
            let Some(win) = ui_weak.upgrade() else { return };
            let rows = win.get_image_rows();
            let Some(mut r) = rows.row_data(row as usize) else {
                return;
            };
            r.excluded = excluded;
            let id = r.id.to_string();
            rows.set_row_data(row as usize, r);
            let sel = win.get_selected_queue_index();
            let mut guard = lock_state(&st);
            if let Some(item) = guard.items.get_mut(sel.max(0) as usize) {
                if excluded {
                    item.excluded_assets.insert(id);
                } else {
                    item.excluded_assets.remove(&id);
                }
            }
        });
    }

    // Cờ vàng: quyết định xong thì gỡ khỏi danh sách duyệt
    {
        let ui_weak = ui.as_weak();
        ui.on_resolve_diff(move |row, _use_ai| {
            let Some(win) = ui_weak.upgrade() else { return };
            let rows: Vec<DiffRow> = win
                .get_diff_rows()
                .iter()
                .enumerate()
                .filter(|(i, _)| *i != row as usize)
                .map(|(_, r)| r)
                .collect();
            win.set_diff_rows(ModelRc::new(Rc::new(VecModel::from(rows))));
        });
    }

    // Chạy Re-cook theo đúng Theme & Preset đang chọn trên UI
    {
        let ui_weak = ui.as_weak();
        let st = Arc::clone(&state);
        let rt_handle = handle.clone();
        ui.on_run_clicked(move || {
            let Some(win) = ui_weak.upgrade() else { return };
            let rules = rules_from_ui(&win);
            let theme = theme_from_index(win.get_selected_theme());

            let (jobs, out_dir) = {
                let mut guard = lock_state(&st);
                if guard.running || guard.items.is_empty() {
                    return;
                }
                guard.running = true;
                guard.clear_pause();
                guard.log.clear();
                sync_log_to_ui(&win, &guard);
                for it in guard.items.iter_mut() {
                    it.status_label = "Đang chờ".into();
                    it.progress_percent = 0;
                }
                let jobs: Vec<_> = guard
                    .items
                    .iter()
                    .enumerate()
                    .map(|(i, it)| {
                        (
                            i,
                            it.path.clone(),
                            it.excluded_assets.clone(),
                            it.file_name.clone(),
                        )
                    })
                    .collect();
                let out_dir = guard
                    .preset
                    .onedrive_output_dir
                    .clone()
                    .unwrap_or_else(|| PathBuf::from("output"));
                sync_queue_to_ui(&win, &guard);
                (jobs, out_dir)
            };

            let ui_w = ui_weak.clone();
            let st_bg = Arc::clone(&st);
            rt_handle.spawn(async move {
                for (idx, path, excluded, name) in jobs {
                    // "Dừng" = dừng sau cuốn đang xử lý; chờ tới khi bấm "Tiếp".
                    let mut announced = false;
                    while lock_state(&st_bg).cancel_flag.load(Ordering::Relaxed) {
                        if !announced {
                            update_item_async(&ui_w, &st_bg, idx, "Tạm dừng".into(), 0);
                            announced = true;
                        }
                        tokio::time::sleep(Duration::from_millis(100)).await;
                    }
                    update_item_async(&ui_w, &st_bg, idx, "Đang xử lý…".into(), 10);

                    let out = out_dir.clone();
                    let rules = rules.clone();
                    let res = tokio::task::spawn_blocking(move || {
                        std::fs::create_dir_all(&out).ok();
                        run_fast_recook_file(&path, &out, theme, &rules, &excluded)
                    })
                    .await
                    .map_err(|e| e.to_string())
                    .and_then(|r| r);

                    match res {
                        Ok((out_path, summary)) => {
                            update_item_async(&ui_w, &st_bg, idx, "Hoàn thành".into(), 100);
                            push_log_async(
                                &ui_w,
                                &st_bg,
                                format!("Hoàn thành · {name}\n{summary}\n→ {}", out_path.display()),
                            );
                        }
                        Err(e) => {
                            update_item_async(&ui_w, &st_bg, idx, "Lỗi: xem tab Nhật ký".into(), 0);
                            push_log_async(&ui_w, &st_bg, format!("Lỗi · {name}\n{e}"));
                        }
                    }
                }
                lock_state(&st_bg).running = false;
            });
        });
    }

    // Tạm dừng / Tiếp tục
    {
        let st = Arc::clone(&state);
        ui.on_pause_clicked(move || lock_state(&st).request_pause());
    }
    {
        let st = Arc::clone(&state);
        ui.on_resume_clicked(move || lock_state(&st).clear_pause());
    }

    // Kiểm tra font Windows qua cổng 146 dấu
    {
        let ui_weak = ui.as_weak();
        let pickers = Rc::clone(&pickers);
        ui.on_pick_windows_font(move || {
            let Some(path) = (pickers.font)() else { return };
            if let Some(win) = ui_weak.upgrade() {
                match check_windows_font(&path) {
                    Ok(msg) => {
                        win.set_font_gate_error(false);
                        win.set_font_gate_status(SharedString::from(msg));
                    }
                    Err(err) => {
                        win.set_font_gate_error(true);
                        win.set_font_gate_status(SharedString::from(err));
                    }
                }
            }
        });
    }

    // Chọn thư mục OneDrive
    {
        let ui_weak = ui.as_weak();
        let st = Arc::clone(&state);
        let pickers = Rc::clone(&pickers);
        ui.on_pick_onedrive_dir(move || {
            let Some(dir) = (pickers.folder)() else {
                return;
            };
            lock_state(&st).preset.onedrive_output_dir = Some(dir.clone());
            if let Some(win) = ui_weak.upgrade() {
                win.set_onedrive_dir(SharedString::from(dir.display().to_string()));
            }
        });
    }

    // Làm mới danh sách model FastFlowLM
    {
        let ui_weak = ui.as_weak();
        let rt_handle = handle.clone();
        ui.on_refresh_flm_models(move || {
            let ui_w = ui_weak.clone();
            rt_handle.spawn(async move {
                if let Ok(models) = fetch_flm_models("http://localhost:52625/v1").await {
                    if !models.is_empty() {
                        let _ = slint::invoke_from_event_loop(move || {
                            if let Some(win) = ui_w.upgrade() {
                                let shared: Vec<SharedString> =
                                    models.into_iter().map(SharedString::from).collect();
                                win.set_flm_models(ModelRc::new(Rc::new(VecModel::from(shared))));
                            }
                        });
                    }
                }
            });
        });
    }

    // Bật/tắt LAN / OPDS Server (:8787)
    {
        let st = Arc::clone(&state);
        let rt_handle = handle;
        ui.on_toggle_lan_server(move |enabled| {
            let mut guard = lock_state(&st);
            if enabled {
                let dir = guard
                    .preset
                    .onedrive_output_dir
                    .clone()
                    .unwrap_or_else(|| PathBuf::from("output"));
                let (tx, rx) = oneshot::channel();
                guard.lan_shutdown = Some(tx);
                rt_handle.spawn(async move {
                    let _ = serve_lan(dir, 8787, rx).await;
                });
            } else if let Some(tx) = guard.lan_shutdown.take() {
                let _ = tx.send(());
            }
        });
    }
}

fn main() -> Result<(), slint::PlatformError> {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("build tokio runtime");
    let ui = MainWindow::new()?;
    let state = Arc::new(Mutex::new(QueueState::default()));
    wire(&ui, rt.handle().clone(), state, Rc::new(Pickers::native()));
    ui.run()
}

#[cfg(test)]
mod e2e;
