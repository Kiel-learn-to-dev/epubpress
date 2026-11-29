#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod controller;

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex, MutexGuard};

use controller::{check_windows_font, fetch_flm_models, run_fast_recook_file, QueueState};
use epubpress_core::{Block, RecookRules, ThemeId};
use epubpress_ingest::ingest_file;
use epubpress_lan::serve_lan;
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use tokio::sync::oneshot;

slint::include_modules!();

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

fn main() -> Result<(), slint::PlatformError> {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("build tokio runtime");
    let handle = rt.handle().clone();

    let ui = MainWindow::new()?;
    let state = Arc::new(Mutex::new(QueueState::default()));

    // Thêm file đa định dạng
    {
        let ui_weak = ui.as_weak();
        let st = Arc::clone(&state);
        ui.on_add_files_clicked(move || {
            if let Some(files) = rfd::FileDialog::new()
                .add_filter(
                    "Ebooks",
                    &[
                        "epub", "mobi", "azw3", "prc", "fb2", "docx", "txt", "md", "pdf", "cbz",
                    ],
                )
                .pick_files()
            {
                let mut guard = lock_state(&st);
                for path in files {
                    let _ = guard.add_path(path);
                }
                if let Some(win) = ui_weak.upgrade() {
                    sync_queue_to_ui(&win, &guard);
                }
            }
        });
    }

    // Chọn sách trong hàng đợi -> tải nhanh bản xem trước 3:4, TOC và danh sách ảnh
    {
        let ui_weak = ui.as_weak();
        let st = Arc::clone(&state);
        ui.on_select_item(move |idx| {
            let path = {
                let guard = lock_state(&st);
                guard.items.get(idx as usize).map(|it| it.path.clone())
            };
            let (Some(path), Some(win)) = (path, ui_weak.upgrade()) else {
                return;
            };
            win.set_selected_queue_index(idx);
            if let Ok((_fmt, ir)) = ingest_file(&path) {
                win.set_preview_title(SharedString::from(&ir.metadata.title));
                let snippet: String = ir
                    .chapters
                    .first()
                    .map(|ch| {
                        ch.blocks
                            .iter()
                            .filter_map(|b| match b {
                                Block::Paragraph { html_inline, .. } => {
                                    Some(epubpress_core::strip_html_tags(html_inline))
                                }
                                _ => None,
                            })
                            .take(6)
                            .collect::<Vec<_>>()
                            .join("\n\n")
                    })
                    .unwrap_or_default();
                win.set_preview_body(SharedString::from(snippet));

                let toc_rows: Vec<TocRow> = ir
                    .chapters
                    .iter()
                    .map(|c| TocRow {
                        id: SharedString::from(&c.id),
                        title: SharedString::from(&c.title),
                        ai_suggested: false,
                    })
                    .collect();
                win.set_toc_rows(ModelRc::new(Rc::new(VecModel::from(toc_rows))));

                let img_rows: Vec<ImageRow> = ir
                    .assets
                    .iter()
                    .map(|a| ImageRow {
                        id: SharedString::from(&a.id),
                        label: SharedString::from(format!("{} ({}×{})", a.id, a.width, a.height)),
                        excluded: a.excluded,
                    })
                    .collect();
                win.set_image_rows(ModelRc::new(Rc::new(VecModel::from(img_rows))));
            }
        });
    }

    // Chạy Re-cook theo đúng Theme & Preset đang chọn trên UI
    {
        let ui_weak = ui.as_weak();
        let st = Arc::clone(&state);
        let rt_handle = handle.clone();
        ui.on_run_clicked(move || {
            let (theme, rules) = ui_weak
                .upgrade()
                .map(|w| {
                    let rules = RecookRules {
                        strip_legacy_css: w.get_rule_strip_css(),
                        remove_repeated_headers_footers: w.get_rule_headers(),
                        reflow_hard_line_breaks: w.get_rule_reflow(),
                        filter_junk_images: w.get_rule_junk_images(),
                        enable_drop_cap: w.get_rule_drop_cap(),
                        convert_images_grayscale: w.get_rule_grayscale(),
                    };
                    (theme_from_index(w.get_selected_theme()), rules)
                })
                .unwrap_or_else(|| (ThemeId::Vintage, RecookRules::default()));
            let (jobs, out_dir) = {
                let guard = lock_state(&st);
                guard.clear_pause();
                let jobs: Vec<(usize, PathBuf)> = guard
                    .items
                    .iter()
                    .enumerate()
                    .map(|(i, it)| (i, it.path.clone()))
                    .collect();
                let out_dir = guard
                    .preset
                    .onedrive_output_dir
                    .clone()
                    .unwrap_or_else(|| PathBuf::from("output"));
                (jobs, out_dir)
            };

            let ui_w = ui_weak.clone();
            let st_bg = Arc::clone(&st);
            rt_handle.spawn(async move {
                for (idx, path) in jobs {
                    let res = run_fast_recook_file(&path, &out_dir, theme, &rules);
                    {
                        let mut guard = lock_state(&st_bg);
                        if let Some(item) = guard.items.get_mut(idx) {
                            match res {
                                Ok(_) => {
                                    item.status_label = "Hoàn thành".into();
                                    item.progress_percent = 100;
                                }
                                Err(e) => {
                                    item.status_label = format!("Lỗi: {e}");
                                }
                            }
                        }
                    }
                    let ui_c = ui_w.clone();
                    let st_c = Arc::clone(&st_bg);
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(win) = ui_c.upgrade() {
                            let guard = lock_state(&st_c);
                            sync_queue_to_ui(&win, &guard);
                        }
                    });
                }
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
        ui.on_pick_windows_font(move || {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("TrueType Font", &["ttf"])
                .pick_file()
            {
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
            }
        });
    }

    // Chọn thư mục OneDrive
    {
        let ui_weak = ui.as_weak();
        let st = Arc::clone(&state);
        ui.on_pick_onedrive_dir(move || {
            if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                lock_state(&st).preset.onedrive_output_dir = Some(dir.clone());
                if let Some(win) = ui_weak.upgrade() {
                    win.set_onedrive_dir(SharedString::from(dir.display().to_string()));
                }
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
        let rt_handle = handle.clone();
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

    ui.run()
}
