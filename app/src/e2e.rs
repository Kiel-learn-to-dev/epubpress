//! Test e2e: chạy cả cửa sổ thật (backend test của Slint), bấm chuột vào từng nút
//! và kiểm tra kết quả — nếu một nút chưa được nối callback thì test này đỏ.
use std::cell::RefCell;
use std::io::Read;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use i_slint_backend_testing::ElementHandle;
use slint::platform::{Key, WindowEvent};
use slint::{ComponentHandle, Model};

use crate::controller::QueueState;
use crate::{wire, MainWindow, Pickers};

fn write_reader_fixture(path: &std::path::Path) {
    let mut book = String::from(
        r#"<FictionBook><description><title-info><book-title>Sách nghiệm thu</book-title><lang>vi</lang></title-info></description><body>"#,
    );
    for chapter in 1..=36 {
        book.push_str(&format!("<section><title><p>Chương {chapter}</p></title>"));
        let blocks = if chapter == 3 { 1_000 } else { 4 };
        for block in 0..blocks {
            if chapter == 1 && block < 2 {
                let text =
                    "Buổi chiều, người đi bộ qua phố nhỏ nghe tiếng mưa rơi trên những mái nhà. ";
                book.push_str(&format!("<p>{}{block}.</p>", text.repeat(6)));
                continue;
            }
            if chapter == 1 && block == 2 {
                book.push_str("<p>hôm nay</p>");
                continue;
            }
            if chapter == 1 && block == 3 {
                book.push_str("<p>trời đẹp</p>");
                continue;
            }
            if chapter == 1 && block == 4 {
                book.push_str("<p>và mát mẻ.</p>");
                continue;
            }
            book.push_str(&format!("<p>Văn bản chương {chapter}, đoạn {block}.</p>"));
        }
        book.push_str("</section>");
    }
    book.push_str("</body></FictionBook>");
    std::fs::write(path, book).unwrap();
}

async fn sleep(ms: u64) {
    let (tx, rx) = tokio::sync::oneshot::channel::<()>();
    slint::Timer::single_shot(Duration::from_millis(ms), move || {
        let _ = tx.send(());
    });
    let _ = rx.await;
}

thread_local! { static UI: RefCell<Option<slint::Weak<MainWindow>>> = const { RefCell::new(None) }; }

fn last_error() -> Option<String> {
    let ui = UI.with(|u| u.borrow().as_ref().and_then(|w| w.upgrade()))?;
    ui.get_queue_items()
        .iter()
        .map(|r| r.status_label.to_string())
        .find(|s| s.starts_with("Lỗi"))
}

async fn wait_until(what: &str, secs: u64, mut cond: impl FnMut() -> bool) {
    let t = Instant::now();
    while !cond() {
        assert!(
            t.elapsed() < Duration::from_secs(secs),
            "quá hạn chờ: {what}"
        );
        if let Some(e) = last_error() {
            panic!("{what}: sách báo lỗi: {e}");
        }
        sleep(50).await;
    }
}

fn find_all(ui: &MainWindow, id: &str) -> Vec<ElementHandle> {
    ElementHandle::find_by_element_id(ui, id).collect()
}

async fn click(ui: &MainWindow, id: &str, nth: usize) {
    let els = find_all(ui, id);
    let el = els.get(nth).unwrap_or_else(|| {
        panic!(
            "không thấy phần tử {id}[{nth}] (có {}); ids: {:?}",
            els.len(),
            ElementHandle::find_by_element_type_name(ui, "Btn")
                .filter_map(|e| e.id())
                .collect::<Vec<_>>()
        )
    });
    eprintln!(
        "click {id}[{nth}] pos={:?} size={:?} win={:?}",
        el.absolute_position(),
        el.size(),
        ui.window().size()
    );
    el.single_click(slint::platform::PointerEventButton::Left)
        .await;
    sleep(30).await;
}

fn status_of(ui: &MainWindow, i: usize) -> String {
    ui.get_queue_items()
        .row_data(i)
        .map(|r| r.status_label.to_string())
        .unwrap_or_default()
}

fn control_key(ui: &MainWindow, key: char) {
    let control = char::from(Key::Control);
    for text in [control, key] {
        ui.window()
            .dispatch_event(WindowEvent::KeyPressed { text: text.into() });
    }
    for text in [key, control] {
        ui.window()
            .dispatch_event(WindowEvent::KeyReleased { text: text.into() });
    }
}

fn snapshot(ui: &MainWindow, name: &str) {
    let pixels = ui.window().take_snapshot().expect("render software Slint");
    assert_eq!(pixels.width(), ui.window().size().width);
    assert_eq!(pixels.height(), ui.window().size().height);
    if let Some(path) = std::env::var_os("EPUBPRESS_UI_AUDIT_DIR") {
        image::save_buffer(
            PathBuf::from(path).join(name),
            pixels.as_bytes(),
            pixels.width(),
            pixels.height(),
            image::ColorType::Rgba8,
        )
        .unwrap();
    }
}

fn assert_reader_bounds(ui: &MainWindow) {
    let scroll = find_all(ui, "PreviewPanel::reader-scroll").remove(0);
    let text = find_all(ui, "PreviewPanel::paragraph-text");
    let body = &text[1];
    assert!(body.size().height > 48.0, "đoạn văn dài chưa xuống dòng");
    assert!(body.absolute_position().x >= scroll.absolute_position().x);
    assert!(
        body.absolute_position().x + body.size().width
            <= scroll.absolute_position().x + scroll.size().width + 1.0,
        "văn bản vượt khỏi mép trang"
    );
    if let Some(next) = text.get(2) {
        let gap = next.absolute_position().y - (body.absolute_position().y + body.size().height);
        assert!(
            (0.0..=24.0).contains(&gap),
            "khoảng cách giữa hai đoạn: {gap}px"
        );
    }
}

fn assert_row_actions_fit(ui: &MainWindow, ids: &[&str]) {
    let rows = find_all(ui, "PreviewPanel::reader-row");
    let mut previous: Option<(slint::LogicalPosition, slint::LogicalSize)> = None;
    for id in ids {
        let button = find_all(ui, id).pop().expect(id);
        let position = button.absolute_position();
        let size = button.size();
        assert!(
            (26.0..=32.0).contains(&size.height),
            "{id} cao {}px",
            size.height
        );
        assert!(
            rows.iter().any(|row| {
                let origin = row.absolute_position();
                let bounds = row.size();
                position.x >= origin.x + 8.0
                    && position.x + size.width <= origin.x + bounds.width - 8.0
                    && position.y >= origin.y
                    && position.y + size.height <= origin.y + bounds.height
            }),
            "{id} vượt khỏi mép đoạn"
        );
        if let Some((origin, bounds)) = previous {
            let gap = if (position.y - origin.y).abs() < 1.0 {
                position.x - (origin.x + bounds.width)
            } else {
                position.y - (origin.y + bounds.height)
            };
            assert!(gap >= 3.0, "{id} sát nút bên cạnh");
        }
        previous = Some((position, size));
    }
}

#[test]
fn e2e_full_user_flow() {
    let fixtures = tempfile::tempdir().unwrap();
    let book = fixtures.path().join("reader.fb2");
    write_reader_fixture(&book);
    let small = fixtures.path().join("small.txt");
    std::fs::write(&small, "Đây là cuốn sách thứ hai.").unwrap();
    let font =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/fonts/crimson-pro/Medium.ttf");
    let bad_font = small.clone();
    let out = tempfile::tempdir().unwrap();
    let out_dir = out.path().to_path_buf();
    let db_path = fixtures.path().join("checkpoint.sqlite3");

    slint::platform::set_platform(Box::new(i_slint_backend_testing::TestingBackend::new(
        i_slint_backend_testing::TestingBackendOptions {
            threading: true,
            renderer_name: Some("software".into()),
            ..Default::default()
        },
    )))
    .unwrap();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let ui = MainWindow::new().unwrap();
    ui.window().set_size(slint::PhysicalSize::new(1360, 2200));
    ui.show().unwrap();
    let state = Arc::new(Mutex::new(QueueState {
        edit_db: Some(Arc::new(
            epubpress_core::CheckpointDb::open(&db_path).unwrap(),
        )),
        ..QueueState::default()
    }));

    let opened: Rc<RefCell<Vec<PathBuf>>> = Rc::new(RefCell::new(Vec::new()));
    let opened2 = Rc::clone(&opened);
    let font_choice = Rc::new(RefCell::new(font.clone()));
    let fc = Rc::clone(&font_choice);
    let files = vec![book.clone(), small.clone()];
    let od = out_dir.clone();
    let pickers = Rc::new(Pickers {
        files: Box::new(move || Some(files.clone())),
        font: Box::new(move || Some(fc.borrow().clone())),
        folder: Box::new(move || Some(od.clone())),
        open_path: Box::new(move |p| opened2.borrow_mut().push(p.to_path_buf())),
    });
    wire(&ui, rt.handle().clone(), Arc::clone(&state), pickers);

    let ui_w = ui.as_weak();
    UI.with(|u| *u.borrow_mut() = Some(ui.as_weak()));
    let st = Arc::clone(&state);
    slint::spawn_local(async move {
        let ui = ui_w.unwrap();

        // 1. Thêm sách -> vào hàng đợi, tự chọn cuốn đầu và hiện xem trước
        click(&ui, "QueuePanel::add-btn", 0).await;
        assert_eq!(
            ui.get_queue_items().row_count(),
            2,
            "Thêm sách không vào hàng đợi"
        );
        wait_until("nạp xem trước", 120, || {
            !ui.get_preview_loading() && ui.get_toc_rows().row_count() > 0
        })
        .await;
        assert_ne!(ui.get_preview_title().as_str(), "Chưa chọn sách");
        assert!(
            !ui.get_preview_after().is_empty(),
            "Không có bản xem trước (Sau Re-cook)"
        );
        assert!(
            !ui.get_preview_before().is_empty(),
            "Không có bản xem trước (Gốc)"
        );
        assert!(
            ui.get_recook_summary().contains("header"),
            "Thiếu tóm tắt Re-cook: {}",
            ui.get_recook_summary()
        );
        assert_eq!(ui.get_line_break_candidates().row_count(), 2);
        click(&ui, "PreviewPanel::tab-line-breaks", 0).await;
        click(&ui, "PreviewPanel::review-line-break-join", 0).await;
        assert_eq!(ui.get_line_break_candidates().row_count(), 1);
        click(&ui, "PreviewPanel::review-line-break-join", 0).await;
        assert_eq!(ui.get_line_break_candidates().row_count(), 0);
        click(&ui, "PreviewPanel::review-line-break-undo", 0).await;
        assert_eq!(ui.get_line_break_candidates().row_count(), 1);
        click(&ui, "PreviewPanel::review-line-break-keep", 0).await;
        assert_eq!(ui.get_line_break_candidates().row_count(), 0);
        click(&ui, "PreviewPanel::review-line-break-undo", 0).await;
        assert_eq!(ui.get_line_break_candidates().row_count(), 1);
        click(&ui, "PreviewPanel::review-line-break-join", 0).await;
        assert_eq!(ui.get_line_break_candidates().row_count(), 0);
        wait_until("lưu quyết định nối dòng", 3, || ui.get_reader_status() == "Đã lưu bản sửa").await;
        click(&ui, "PreviewPanel::tab-page", 0).await;

        ui.window().set_size(slint::PhysicalSize::new(1000, 600));
        sleep(50).await;
        snapshot(&ui, "reader-minimum.png");
        let presets = ElementHandle::find_by_element_type_name(&ui, "PresetsPanel")
            .next()
            .expect("cột thiết lập");
        assert!(
            presets.absolute_position().x + presets.size().width <= 1001.0,
            "cột thiết lập vượt khỏi cửa sổ"
        );

        ui.window().set_size(slint::PhysicalSize::new(1100, 680));
        sleep(50).await;
        snapshot(&ui, "reader-1100.png");
        assert_reader_bounds(&ui);
        click(&ui, "PreviewPanel::chapter-picker", 0).await;
        snapshot(&ui, "chapters-1100.png");
        let options = find_all(&ui, "Select::option-list").remove(0);
        assert!(options.size().height <= 260.0);
        options.scroll(0.0, -680.0);
        sleep(30).await;
        let row = find_all(&ui, "Select::option-row")
            .into_iter()
            .find(|row| (5.0..=215.0).contains(&row.absolute_position().y))
            .expect("chương sau khi cuộn");
        row.single_click(slint::platform::PointerEventButton::Left).await;
        assert!(ui.get_selected_chapter() > 6, "danh sách chương chưa cuộn");
        assert!(find_all(&ui, "Select::option-row").is_empty());
        ui.invoke_select_reader_chapter(0);

        ui.window().dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: 1.5 });
        ui.window().set_size(slint::PhysicalSize::new(1650, 1020));
        ui.window().dispatch_event(WindowEvent::Resized {
            size: slint::LogicalSize::new(1100.0, 680.0),
        });
        sleep(50).await;
        snapshot(&ui, "reader-150dpi.png");
        assert_reader_bounds(&ui);
        ui.window().set_size(slint::PhysicalSize::new(1650, 1350));
        ui.window().dispatch_event(WindowEvent::Resized {
            size: slint::LogicalSize::new(1100.0, 900.0),
        });
        sleep(30).await;
        click(&ui, "PreviewPanel::reader-edit-toggle", 0).await;
        click(&ui, "PreviewPanel::block-open", 1).await;
        assert_row_actions_fit(&ui, &["PreviewPanel::row-save", "PreviewPanel::row-cancel"]);
        click(&ui, "PreviewPanel::row-menu-toggle", 1).await;
        assert_row_actions_fit(&ui, &[
            "PreviewPanel::row-menu-insert",
            "PreviewPanel::row-menu-delete",
            "PreviewPanel::row-menu-split",
        ]);
        snapshot(&ui, "edit-actions-150dpi.png");
        click(&ui, "PreviewPanel::row-cancel", 0).await;
        assert_eq!(ui.get_editor_block_index(), -1);
        ui.invoke_edit_mode_changed(false);
        ui.window().dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: 1.0 });

        ui.window().set_size(slint::PhysicalSize::new(1360, 900));
        sleep(50).await;
        snapshot(&ui, "reader-1360.png");
        assert_reader_bounds(&ui);
        click(&ui, "PreviewPanel::reader-edit-toggle", 0).await;
        click(&ui, "PreviewPanel::block-open", 1).await;
        snapshot(&ui, "edit-1360.png");
        assert_eq!(ui.get_editor_block_index(), 1);
        control_key(&ui, 'a');
        ui.window().dispatch_event(WindowEvent::KeyPressed { text: "Bản nháp cần hủy".into() });
        ui.window().dispatch_event(WindowEvent::KeyPressed { text: Key::Escape.into() });
        assert_eq!(ui.get_editor_block_index(), -1);
        assert!(!ui.get_reader_blocks().row_data(1).unwrap().edited);
        ui.invoke_edit_mode_changed(false);
        ui.window().set_size(slint::PhysicalSize::new(1360, 2200));
        sleep(30).await;

        // Nút Gốc / Sau Re-cook
        click(&ui, "PreviewPanel::view-before", 0).await;
        assert!(ui.get_show_before_for_test(), "Nút Gốc không chuyển");
        click(&ui, "PreviewPanel::view-after", 0).await;
        assert!(!ui.get_show_before_for_test());

        // 2. Chọn thẻ sách thứ hai rồi quay lại thứ nhất
        click(&ui, "QueuePanel::card", 1).await;
        assert_eq!(
            ui.get_selected_queue_index(),
            1,
            "Bấm thẻ sách không chọn được"
        );
        click(&ui, "QueuePanel::card", 0).await;
        assert_eq!(ui.get_selected_queue_index(), 0);
        sleep(50).await;
        wait_until("nạp lại cuốn 1", 120, || !ui.get_preview_loading()).await;

        // 3. Các tab
        for (id, n) in [
            ("PreviewPanel::tab-toc", 1),
            ("PreviewPanel::tab-images", 2),
            ("PreviewPanel::tab-log", 3),
            ("PreviewPanel::tab-page", 0),
        ] {
            click(&ui, id, 0).await;
            assert_eq!(ui.get_active_tab(), n, "tab {id} không chuyển được");
        }

        // Chọn chương trong mục lục, đọc đầy đủ và sửa một đoạn.
        click(&ui, "PreviewPanel::tab-toc", 0).await;
        click(&ui, "PreviewPanel::toc-read", 2).await;
        assert_eq!(ui.get_active_tab(), 0);
        let start = Instant::now();
        ui.invoke_select_reader_chapter(1);
        ui.invoke_select_reader_chapter(2);
        assert!(start.elapsed() < Duration::from_millis(100));
        assert_eq!(ui.get_selected_chapter(), 2);
        assert_eq!(ui.get_reader_chapter_titles().row_data(2).unwrap(), "Chương 3");
        assert_eq!(ui.get_reader_blocks().row_count(), 1_001);
        let paragraph = ui.get_reader_blocks().iter().position(|b| b.text == "Văn bản chương 3, đoạn 1.").unwrap() as i32;
        click(&ui, "PreviewPanel::reader-edit-toggle", 0).await;
        assert!(ui.get_editor_enabled());
        click(&ui, "PreviewPanel::block-open", paragraph as usize).await;
        assert_eq!(ui.get_editor_block_index(), paragraph);
        control_key(&ui, 'a');
        ui.window().dispatch_event(WindowEvent::KeyPressed {
            text: "Một câu **đã sửa** để nghiệm thu.".into(),
        });
        assert_eq!(ui.get_editor_text(), "Một câu **đã sửa** để nghiệm thu.");
        control_key(&ui, Key::Return.into());
        assert!(ui.get_reader_blocks().row_data(paragraph as usize).unwrap().edited);
        control_key(&ui, 'z');
        assert!(!ui.get_reader_blocks().row_data(paragraph as usize).unwrap().edited);
        control_key(&ui, 'y');
        assert!(ui.get_reader_blocks().row_data(paragraph as usize).unwrap().edited);
        wait_until("lưu bản sửa", 3, || ui.get_reader_status() == "Đã lưu bản sửa").await;
        ui.invoke_toc_rename(2, "Mục lục đã chỉnh".into());
        ui.invoke_toc_merge_previous(1);
        ui.invoke_split_chapter(paragraph);
        assert!(ui.get_reader_chapter_titles().iter().any(|t| t == "Mục lục đã chỉnh (tiếp)"));
        assert_eq!(ui.get_edit_issues().row_count(), 0);

        // Chuyển sách buộc flush, mở lại kết nối DB và đọc lại bản sửa.
        ui.invoke_select_item(1);
        {
            let mut guard = st.lock().unwrap();
            guard.edit_db = Some(Arc::new(epubpress_core::CheckpointDb::open(&db_path).unwrap()));
        }
        ui.invoke_select_item(0);
        wait_until("khôi phục bản sửa từ SQLite", 30, || !ui.get_preview_loading()).await;
        let restored = ui.get_reader_chapter_titles().iter().position(|t| t == "Mục lục đã chỉnh").unwrap();
        ui.invoke_select_reader_chapter(restored as i32);
        assert!(ui.get_reader_blocks().iter().any(|b| b.text == "Một câu đã sửa để nghiệm thu."));

        // 4. Duyệt ảnh: bỏ tick ảnh đầu tiên (nếu sách có ảnh) -> lưu vào state
        click(&ui, "PreviewPanel::tab-images", 0).await;
        if ui.get_image_rows().row_count() == 0 {
            // Sách test không có ảnh: nạp 2 dòng giả để vẫn kiểm tra được nút tick.
            let rows = vec![
                crate::ImageRow {
                    id: "img1".into(),
                    label: "img1 (10×10)".into(),
                    excluded: false,
                },
                crate::ImageRow {
                    id: "img2".into(),
                    label: "img2 (10×10)".into(),
                    excluded: false,
                },
            ];
            ui.set_image_rows(slint::ModelRc::new(slint::VecModel::from(rows)));
            sleep(30).await;
        }
        click(&ui, "PreviewPanel::img-check", 0).await;
        assert!(
            ui.get_image_rows().row_data(0).unwrap().excluded,
            "Tick ảnh không đổi trạng thái"
        );
        assert_eq!(
            st.lock().unwrap().items[0].excluded_assets.len(),
            1,
            "Ảnh bị loại không được lưu"
        );
        click(&ui, "PreviewPanel::img-check", 0).await;
        assert!(
            st.lock().unwrap().items[0].excluded_assets.is_empty(),
            "Tick lại ảnh phải gỡ khỏi danh sách loại"
        );

        // 5. Cột phải: nâng cao đang gập -> mở ra, rồi font, thư mục, LAN, tick quy tắc, theme
        assert!(
            find_all(&ui, "PresetsPanel::font-btn").is_empty(),
            "Tùy chọn nâng cao phải gập sẵn"
        );
        click(&ui, "PresetsPanel::adv-toggle", 0).await;
        assert!(
            !find_all(&ui, "PresetsPanel::font-btn").is_empty(),
            "Bấm Tùy chọn nâng cao không mở ra"
        );
        click(&ui, "PresetsPanel::font-btn", 0).await;
        assert!(
            ui.get_font_gate_status().starts_with("Đạt chuẩn"),
            "Font hợp lệ: {}",
            ui.get_font_gate_status()
        );
        assert!(!ui.get_font_gate_error());
        *font_choice.borrow_mut() = bad_font;
        click(&ui, "PresetsPanel::font-btn", 0).await;
        assert!(ui.get_font_gate_error(), "Font sai phải báo lỗi");

        click(&ui, "PresetsPanel::dir-btn", 0).await;
        assert_eq!(
            ui.get_onedrive_dir().as_str(),
            out_dir.display().to_string()
        );

        let before = ui.get_rule_strip_css();
        click(&ui, "PresetsPanel::rule-css", 0).await;
        assert_ne!(ui.get_rule_strip_css(), before, "Ô tick quy tắc không đổi");
        wait_until("xem trước sau đổi quy tắc", 120, || {
            !ui.get_preview_loading()
        })
        .await;
        assert!(ui.get_reader_blocks().iter().any(|block| block.edited));

        click(&ui, "PresetsPanel::lan-switch", 0).await;
        assert!(
            st.lock().unwrap().lan_shutdown.is_some(),
            "Bật LAN không khởi động server"
        );
        click(&ui, "PresetsPanel::lan-switch", 0).await;
        assert!(
            st.lock().unwrap().lan_shutdown.is_none(),
            "Tắt LAN không dừng server"
        );

        click(&ui, "PresetsPanel::theme-1", 0).await;
        assert_eq!(ui.get_selected_theme(), 1, "Chọn theme không có tác dụng");
        click(&ui, "PresetsPanel::theme-2", 0).await;
        assert_eq!(ui.get_selected_theme(), 2);
        click(&ui, "PresetsPanel::theme-0", 0).await;
        assert_eq!(ui.get_selected_theme(), 0);
        wait_until("xem trước sau đổi theme", 120, || {
            !ui.get_preview_loading()
        })
        .await;

        // 6. Chạy + Dừng ngay: cuốn 1 xong, cuốn 2 phải "Tạm dừng"; "Tiếp" thì chạy nốt
        // Một nút hành động duy nhất: Chuẩn hóa -> Dừng -> Tiếp tục
        click(&ui, "PresetsPanel::action-btn", 0).await;
        assert_eq!(
            ui.get_run_state(),
            1,
            "Bấm Chuẩn hóa phải vào trạng thái đang chạy"
        );
        assert_eq!(ui.get_active_tab(), 3, "Chạy phải tự mở tab Nhật ký");
        click(&ui, "PresetsPanel::action-btn", 0).await;
        assert_eq!(ui.get_run_state(), 2);
        wait_until("cuốn 1 hoàn thành", 240, || {
            status_of(&ui, 0) == "Hoàn thành"
        })
        .await;
        wait_until("cuốn 2 tạm dừng", 10, || {
            status_of(&ui, 1) == "Tạm dừng"
        })
        .await;
        sleep(1200).await;
        assert_eq!(status_of(&ui, 1), "Tạm dừng", "Dừng không giữ cuốn 2 lại");
        click(&ui, "PresetsPanel::action-btn", 0).await;
        assert_eq!(ui.get_run_state(), 1);
        wait_until("cuốn 2 hoàn thành", 120, || {
            status_of(&ui, 1) == "Hoàn thành"
        })
        .await;

        wait_until("trở về rảnh", 30, || ui.get_run_state() == 0).await;
        assert_eq!(ui.get_active_tab(), 3);
        assert_eq!(ui.get_log_lines().row_count(), 2, "Nhật ký phải có 2 dòng");
        let l = ui.get_log_lines().row_data(0).unwrap();
        assert!(
            l.contains("Hoàn thành") && l.contains("header"),
            "Nhật ký thiếu chi tiết: {l}"
        );

        let epubs: Vec<_> = std::fs::read_dir(&out_dir)
            .unwrap()
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "epub"))
            .collect();
        assert_eq!(
            epubs.len(),
            2,
            "Phải xuất đủ 2 file EPUB, thấy {}",
            epubs.len()
        );

        let exported_path = out_dir.join("reader_savi6s.epub");
        let mut archive = zip::ZipArchive::new(std::fs::File::open(&exported_path).unwrap()).unwrap();
        for name in ["OEBPS/nav.xhtml", "OEBPS/toc.ncx"] {
            let mut contents = String::new();
            archive.by_name(name).unwrap().read_to_string(&mut contents).unwrap();
            assert!(contents.contains("Mục lục đã chỉnh (tiếp)"));
            assert!(contents.contains(">Mục lục đã chỉnh<"));
            assert!(!contents.contains(">Chương 2<"));
        }
        let (.., exported) = epubpress_ingest::ingest_file(&exported_path).unwrap();
        assert!(exported.chapters.iter().flat_map(|c| &c.blocks).any(|block| {
            matches!(block, epubpress_core::Block::Paragraph { html_inline, .. } if html_inline.contains("<strong>đã sửa</strong>"))
        }));
        assert!(exported.chapters.iter().flat_map(|c| &c.blocks).any(|block| {
            matches!(block, epubpress_core::Block::Paragraph { html_inline, .. } if html_inline.contains("hôm nay trời đẹp và mát mẻ."))
        }));

        // Mở thư mục đã xuất
        assert!(ui.get_can_open_output(), "Phải hiện nút Mở thư mục đã xuất");
        click(&ui, "QueuePanel::open-btn", 0).await;
        assert_eq!(opened.borrow().len(), 1, "Nút Mở thư mục không gọi mở");
        assert!(opened.borrow()[0].starts_with(&out_dir));

        // Xóa sách khỏi hàng đợi: xóa cuốn đang chọn (0) -> xem trước về trạng thái trống
        click(&ui, "QueuePanel::remove-btn", 0).await;
        assert_eq!(
            ui.get_queue_items().row_count(),
            1,
            "Nút × không xóa được sách"
        );
        assert_eq!(ui.get_selected_queue_index(), -1);
        click(&ui, "QueuePanel::remove-btn", 0).await;
        assert_eq!(ui.get_queue_items().row_count(), 0);

        slint::quit_event_loop().unwrap();
    })
    .unwrap();

    slint::run_event_loop().unwrap();
}
