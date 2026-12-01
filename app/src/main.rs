#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod controller;
mod edit_controller;
mod preview_bridge;

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use controller::{check_windows_font, export_prepared, QueueState};
use epubpress_core::{RecookRules, ThemeId};
use epubpress_lan::serve_lan;
use preview_bridge::{load_preview, wire_reader};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use tokio::sync::oneshot;

slint::include_modules!();

/// Các hộp thoại chọn file/thư mục. Tách ra để test e2e thay được bằng đường dẫn cố định.
pub struct Pickers {
    pub files: Box<dyn Fn() -> Option<Vec<PathBuf>>>,
    pub font: Box<dyn Fn() -> Option<PathBuf>>,
    pub folder: Box<dyn Fn() -> Option<PathBuf>>,
    /// Mở thư mục chứa file đã xuất trong Explorer.
    pub open_path: Box<dyn Fn(&std::path::Path)>,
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
            open_path: Box::new(|p| {
                let _ = std::process::Command::new("explorer")
                    .arg(format!("/select,{}", p.display()))
                    .spawn();
            }),
        }
    }
}

fn lock_state<T>(st: &Mutex<T>) -> MutexGuard<'_, T> {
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
        reflow_hard_line_breaks: false,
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

/// Thêm file vào hàng đợi; nếu chưa chọn cuốn nào thì tự chọn cuốn mới đầu tiên và nạp xem trước.
fn add_files(
    win: &MainWindow,
    st: &Arc<Mutex<QueueState>>,
    handle: &tokio::runtime::Handle,
    files: Vec<PathBuf>,
) {
    let mut guard = lock_state(st);
    let first_new = guard.items.len();
    for path in files {
        let _ = guard.add_path(path);
    }
    sync_queue_to_ui(win, &guard);
    let auto_select = guard.items.len() > first_new && win.get_selected_queue_index() < 0;
    drop(guard);
    if auto_select {
        load_preview(win, st, handle, first_new as i32);
    }
}

/// Nối toàn bộ callback của UI với logic ứng dụng.
fn wire(
    ui: &MainWindow,
    handle: tokio::runtime::Handle,
    state: Arc<Mutex<QueueState>>,
    pickers: Rc<Pickers>,
) {
    wire_reader(ui, &state);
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
            if let Some(win) = ui_weak.upgrade() {
                add_files(&win, &st, &rt_h, files);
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

    // Xóa sách khỏi hàng đợi
    {
        let ui_weak = ui.as_weak();
        let st = Arc::clone(&state);
        ui.on_remove_item(move |idx| {
            let Some(win) = ui_weak.upgrade() else { return };
            let mut guard = lock_state(&st);
            if guard.running || idx < 0 || idx as usize >= guard.items.len() {
                return;
            }
            if win.get_selected_queue_index() == idx {
                if let Err(error) = preview_bridge::flush(&mut guard) {
                    win.set_reader_status(error.into());
                    return;
                }
                guard.editor = None;
                guard.preview_generation += 1;
                preview_bridge::clear(&win);
                win.set_preview_loading(false);
            }
            guard.items.remove(idx as usize);
            sync_queue_to_ui(&win, &guard);
            let sel = win.get_selected_queue_index();
            if sel == idx {
                win.set_selected_queue_index(-1);
                win.set_preview_title(SharedString::from("Chưa chọn sách"));
                let hint = SharedString::from(
                    "Thêm sách ở cột trái để xem trước bố cục 3:4 dọc (758×1024 — Boox Savi 6S).",
                );
                win.set_preview_before(hint.clone());
                win.set_preview_after(hint);
                win.set_recook_summary(SharedString::new());
                win.set_toc_rows(ModelRc::new(Rc::new(VecModel::from(Vec::<TocRow>::new()))));
                win.set_image_rows(ModelRc::new(Rc::new(
                    VecModel::from(Vec::<ImageRow>::new()),
                )));
            } else if sel > idx {
                win.set_selected_queue_index(sel - 1);
            }
        });
    }

    // Mở thư mục chứa file đã xuất gần nhất
    {
        let st = Arc::clone(&state);
        let pickers = Rc::clone(&pickers);
        ui.on_open_output(move || {
            let last = lock_state(&st).last_output.clone();
            if let Some(p) = last {
                (pickers.open_path)(&p);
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

    // Chạy Re-cook theo đúng Theme & Preset đang chọn trên UI
    {
        let ui_weak = ui.as_weak();
        let st = Arc::clone(&state);
        let rt_handle = handle.clone();
        ui.on_run_clicked(move || {
            let Some(win) = ui_weak.upgrade() else { return };
            let rules = rules_from_ui(&win);
            let theme = theme_from_index(win.get_selected_theme());
            let auto_join = win.get_rule_reflow();
            let reload_handle = rt_handle.clone();

            let (jobs, out_dir, edit_db, cache) = {
                let mut guard = lock_state(&st);
                if guard.running || guard.items.is_empty() {
                    return;
                }
                if let Err(error) = preview_bridge::flush(&mut guard) {
                    win.set_reader_status(error.into());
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
                            it.file_hash.clone(),
                        )
                    })
                    .collect();
                let out_dir = guard.preset.onedrive_output_dir.clone();
                win.set_run_state(1);
                win.set_active_tab(3); // mở tab Nhật ký để thấy tiến trình
                sync_queue_to_ui(&win, &guard);
                (
                    jobs,
                    out_dir,
                    guard.edit_db.clone(),
                    Arc::clone(&guard.recook_cache),
                )
            };

            let ui_w = ui_weak.clone();
            let st_bg = Arc::clone(&st);
            rt_handle.spawn(async move {
                for (idx, path, excluded, name, hash) in jobs {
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

                    let out = out_dir
                        .clone()
                        .or_else(|| path.parent().map(|p| p.to_path_buf()))
                        .unwrap_or_else(|| PathBuf::from("."));
                    let rules = rules.clone();
                    let db = edit_db.clone();
                    let cache = Arc::clone(&cache);
                    let res = tokio::task::spawn_blocking(move || {
                        std::fs::create_dir_all(&out).map_err(|error| error.to_string())?;
                        let edits = preview_bridge::persisted_edits(db.as_deref(), hash)?;
                        let prepared = epubpress_epub::prepare_book(
                            &path,
                            &rules,
                            &edits,
                            &mut lock_state(&cache),
                        )
                        .map_err(|error| error.to_string())?;
                        if prepared.file_hash != edits.file_hash {
                            return Err(
                                "Tệp sách đã thay đổi. Hãy thêm lại tệp vào hàng đợi.".into()
                            );
                        }
                        // Chuẩn hóa tự nối các đoạn nghi ngắt dòng; quyết định được lưu
                        // cùng bản sửa để rà lại thủ công sau.
                        let prepared = if auto_join {
                            let mut session = edit_controller::EditSession::new(prepared, edits);
                            session.join_all_line_breaks();
                            session.save(db.as_deref())?;
                            session.prepared
                        } else {
                            prepared
                        };
                        export_prepared(&path, &out, theme, &rules, &excluded, &prepared)
                    })
                    .await
                    .map_err(|e| e.to_string())
                    .and_then(|r| r);

                    match res {
                        Ok((out_path, summary)) => {
                            update_item_async(&ui_w, &st_bg, idx, "Hoàn thành".into(), 100);
                            lock_state(&st_bg).last_output = Some(out_path.clone());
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
                let any_done = {
                    let mut g = lock_state(&st_bg);
                    g.running = false;
                    g.last_output.is_some()
                };
                let ui_c = ui_w.clone();
                let st_c = Arc::clone(&st_bg);
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(win) = ui_c.upgrade() {
                        win.set_run_state(0);
                        win.set_can_open_output(any_done);
                        if auto_join {
                            // Bản sửa đã đổi trong DB: bỏ phiên cũ rồi nạp lại để tab Rà khớp.
                            let row = win.get_selected_queue_index();
                            lock_state(&st_c).editor = None;
                            load_preview(&win, &st_c, &reload_handle, row);
                        }
                    }
                });
            });
        });
    }

    // Tạm dừng / Tiếp tục
    {
        let st = Arc::clone(&state);
        let ui_weak = ui.as_weak();
        ui.on_pause_clicked(move || {
            lock_state(&st).request_pause();
            if let Some(win) = ui_weak.upgrade() {
                win.set_run_state(2);
            }
        });
    }
    {
        let st = Arc::clone(&state);
        let ui_weak = ui.as_weak();
        ui.on_resume_clicked(move || {
            lock_state(&st).clear_pause();
            if let Some(win) = ui_weak.upgrade() {
                win.set_run_state(1);
            }
        });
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
                    .or_else(|| {
                        guard
                            .last_output
                            .as_ref()
                            .and_then(|p| p.parent().map(|d| d.to_path_buf()))
                    })
                    .unwrap_or_else(|| PathBuf::from("."));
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
    let db_root = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("XDG_DATA_HOME").map(PathBuf::from))
        .or_else(|| {
            std::env::var_os("USERPROFILE")
                .map(PathBuf::from)
                .map(|dir| dir.join("AppData").join("Local"))
        });
    let edit_db = db_root.and_then(|dir| {
        match epubpress_core::CheckpointDb::open(&dir.join("EpubPress").join("checkpoints.sqlite3"))
        {
            Ok(db) => Some(Arc::new(db)),
            Err(error) => {
                ui.set_reader_status(format!("Không mở được kho lưu bản sửa: {error}").into());
                None
            }
        }
    });
    let state = Arc::new(Mutex::new(QueueState {
        edit_db,
        ..QueueState::default()
    }));
    wire(
        &ui,
        rt.handle().clone(),
        Arc::clone(&state),
        Rc::new(Pickers::native()),
    );
    // Kéo file thả lên biểu tượng app / "Mở bằng EpubPress" => đã nằm sẵn trong hàng đợi.
    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    if !args.is_empty() {
        add_files(&ui, &state, rt.handle(), args);
    }
    ui.run()
}

#[cfg(test)]
mod e2e;
