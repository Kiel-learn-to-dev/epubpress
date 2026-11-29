//! Test e2e: chạy cả cửa sổ thật (backend test của Slint), bấm chuột vào từng nút
//! và kiểm tra kết quả — nếu một nút chưa được nối callback thì test này đỏ.
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use i_slint_backend_testing::ElementHandle;
use slint::{ComponentHandle, Model};

use crate::controller::QueueState;
use crate::{wire, MainWindow, Pickers};

fn book_path() -> PathBuf {
    if let Ok(p) = std::env::var("EPUBPRESS_E2E_BOOK") {
        return PathBuf::from(p);
    }
    // Tìm theo "Puzo" để không phụ thuộc cách mã hóa dấu tiếng Việt trong tên file.
    std::fs::read_dir(r"D:\Download")
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .find(|p| {
            p.to_string_lossy().contains("Puzo") && p.extension().is_some_and(|x| x == "epub")
        })
        .unwrap_or_default()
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

#[test]
fn e2e_full_user_flow() {
    let book = book_path();
    assert!(
        book.exists(),
        "thiếu sách test: {book:?} (đặt EPUBPRESS_E2E_BOOK)"
    );
    let small = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../vietnamese_font_test.epub");
    let font =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/fonts/crimson-pro/Medium.ttf");
    let bad_font = small.clone(); // không phải TTF
    let out = tempfile::tempdir().unwrap();
    let out_dir = out.path().to_path_buf();

    i_slint_backend_testing::init_integration_test_with_system_time();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let ui = MainWindow::new().unwrap();
    ui.window().set_size(slint::PhysicalSize::new(1360, 2200));
    ui.show().unwrap();
    let state = Arc::new(Mutex::new(QueueState::default()));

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
        assert!(
            ui.get_preview_loading(),
            "Đổi quy tắc phải tính lại xem trước"
        );
        wait_until("xem trước sau đổi quy tắc", 120, || {
            !ui.get_preview_loading()
        })
        .await;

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
