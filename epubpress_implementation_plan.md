# EpubPress — Kế Hoạch Triển Khai & Phân Rã Task Chi Tiết (Junior-Ready TDD Plan)

Tài liệu này phân rã toàn bộ bản thiết kế `Epubpress Blueprint.md` thành **8 Phase (Phase 0 → Phase 7)** và **43 Task nguyên tử (atomic tasks)** theo chuẩn quy trình kỹ thuật phần mềm chuyên nghiệp, kết hợp phương pháp luận từ [Addy Osmani — `planning-and-task-breakdown`](https://github.com/addyosmani/agent-skills/blob/main/skills/planning-and-task-breakdown/SKILL.md) (xây dựng đồ thị phụ thuộc bottom-up, chia task có tiêu chí nghiệm thu rõ ràng, checkpoint theo phase) và [Obra — `superpowers:writing-plans`](https://github.com/obra/superpowers/blob/main/skills/writing-plans/SKILL.md) (mỗi task đủ rõ để Junior dev hoặc coding agent chưa biết gì về codebase cũng có thể code đúng ngay lần đầu: đường dẫn file chính xác, chữ ký hàm/struct cụ thể, chu trình TDD Red → Green → Refactor, lệnh `cargo test` và commit checkpoint).

## 1. Quy Trình Làm Việc Chuẩn Cho Junior Dev (Engineering SOP)

Mọi task trong tài liệu này đều tuân thủ đúng **5 bước khép kín** sau. Không nhảy bước, không gộp nhiều task vào một lần sửa lớn:

1. **Đọc đúng phạm vi task:** Chỉ mở/tạo đúng các file liệt kê ở mục **File tạo / sửa** của task đang làm. Không tự ý refactor code ngoài phạm vi (YAGNI).
2. **Bước RED (Viết test fail trước):** Viết unit test hoặc integration test với đúng tên hàm và assertion được chỉ định. Chạy `cargo test -p <crate> <test_name>` và xác nhận test **FAIL** (hoặc lỗi compile vì chưa có hàm).
3. **Bước GREEN (Code tối thiểu để pass):** Viết phần thân hàm/struct sao cho vừa đủ để toàn bộ test trong task **PASS**.
4. **Bước VERIFY (Kiểm tra chất lượng):** Chạy đủ 3 lệnh kiểm chuẩn trước khi coi là xong task:
   - `cargo test -p <crate>` (tất cả test cũ + mới đều xanh)
   - `cargo clippy -p <crate> --all-targets -- -D warnings` (0 warning)
   - `cargo fmt --check` (đúng chuẩn format Rust)
5. **Commit Checkpoint:** Tạo 1 Git commit nhỏ gọn theo chuẩn Conventional Commits (`feat(...)`, `chore(...)`, `test(...)`) sau mỗi task pass. Nhờ đó, nếu task sau gặp lỗi, luôn có thể `git revert` an toàn.

### Môi trường & Công cụ bắt buộc trước khi bắt đầu

- **Hệ điều hành đích:** Windows 11 (ASUS Zenbook 14 OLED — Ryzen AI 7 350, 32 GB RAM, NPU XDNA 2).
- **Toolchain:** Rust stable (`rustup update stable`), MSVC Build Tools (Windows), `cargo-clippy`, `rustfmt`.
- **Thiết bị kiểm thử thực tế:** Máy đọc sách **Boox Savi 6S** (6 inch, E-Ink Carta 1200, `758 × 1024`, 212 PPI, Android 11, không camera).
- **Local AI Runtime (cho Phase 4 & 6):** [FastFlowLM (FLM)](https://rits.shanghai.nyu.edu/ai/fastflowlm-running-llms-on-amd-ryzen-ai-npus-with-ease/) chạy tại `http://localhost:52625/v1`.

## 2. Tổng Quan Các Phase & Đồ Thị Phụ Thuộc (Dependency Graph)

Các crate được xây dựng theo thứ tự **bottom-up** (nền tảng trước, nghiệp vụ giữa, UI và mở rộng sau) để ở mỗi thời điểm đều biên dịch và chạy `cargo test` độc lập được:

```text
Phase 0 (Workspace + Slint Shell + Font Test Savi 6S)
   └── Phase 1 (epubpress-core: BookIR, NFC, SHA-256, Config, SQLite Checkpoint)
          ├── Phase 2 (epubpress-ingest: TXT/MD, EPUB, DOCX, FB2, MOBI/AZW3 -> BookIR)
          ├── Phase 3 (epubpress-epub: Re-cook, 146-Glyph Gate, 3 Themes, Smart TOC 1-2, Packager + epubveri)
          └── Phase 4 (epubpress-ai: FLM Client, Token Chunker, Overlap, Protected Terms, Guardrail, AI TOC 3A/3B)
                 └── Phase 5 (app: Slint Bento Grid UI + Controller + E2E v1 MVP)
                        ├── Phase 6 [v2] (epubpress-pdf: pdfium-render, Digital/Scan, 220 DPI VLM OCR, Stitcher)
                        └── Phase 7 [v3] (epubpress-manga + epubpress-lan: Manga 758x1024 + Axum OPDS 1.2)
```

| Phase | Phiên bản | Crate chính | Số Task | Mục tiêu nghiệm thu (Phase Gate) |
| :--- | :--- | :--- | :--- | :--- |
| **Phase 0** | v1 | Workspace + `app` | 4 | `epubpress.exe` release RAM rảnh < 50 MB; chốt bộ Static TTF sau test mắt thật trên Savi 6S |
| **Phase 1** | v1 | `epubpress-core` | 8 | `BookIR` chuẩn NFC, SHA-256 streaming, Config JSON, SQLite WAL checkpoint/resume và lưu bền `BookEdits` đạt toàn bộ kiểm thử |
| **Phase 2** | v1 | `epubpress-ingest` | 7 | Đọc được `.txt`, `.md`, `.epub`, `.docx`, `.fb2`, `.mobi`/`.azw3`/`.prc` về chung `BookIR`; chặn DRM & cảnh báo TCVN3/VNI |
| **Phase 3** | v1 | `epubpress-epub` | 11 | Re-cook EPUB bẩn không AI < 1s, pass cổng 146 dấu + `epubveri`, đọc đẹp trên Savi 6S qua OneDrive |
| **Phase 4** | v1 | `epubpress-ai` | 6 | Mock HTTP test pass cho token cap 800, overlap 2–3 câu, protected terms, Levenshtein > 15% & AI TOC 3A/3B |
| **Phase 5** | v1 | `app` | 8 | UI Bento Grid đủ 3 phân khu + 4 tab Preview; chạy E2E có AI, tắt app mở lại resume tới khi xuất OneDrive |
| **Phase 6** | v2 | `epubpress-pdf` | 4 | Auto-extract `pdfium.dll`, phân luồng Digital/Scan, VLM OCR 220 DPI lưu SQLite theo trang, khâu đoạn sang `BookIR` |
| **Phase 7** | v3 | `epubpress-manga`, `epubpress-lan` | 4 | Tối ưu Manga giảm 60–75% dung lượng (`758×1024`, 16-level grayscale); Axum server `:8787` phục vụ `/` và `/opds` |

---

## Phase 0: Khởi Tạo Workspace, Slint Shell & Kiểm Chứng Font Tiếng Việt (M1.0 + M1.1)

**Mục tiêu Phase:** Có ngay khung Cargo Workspace biên dịch sạch, file `.exe` chạy [Slint](https://crates.io/crates/slint) `renderer-software` nhẹ dưới 50 MB RAM, và chốt xong bộ Static TTF tiếng Việt trên màn E-Ink 212 PPI thật của Boox Savi 6S trước khi code tính năng.

### Task 0.1: Khởi tạo Cargo Workspace 5 crate v1 và tối ưu Profile Release

- **Phụ thuộc:** Không
- **File tạo / sửa:**
  - `Cargo.toml`
  - `.gitignore`
  - `crates/epubpress-core/Cargo.toml`, `crates/epubpress-core/src/lib.rs`
  - `crates/epubpress-ingest/Cargo.toml`, `crates/epubpress-ingest/src/lib.rs`
  - `crates/epubpress-ai/Cargo.toml`, `crates/epubpress-ai/src/lib.rs`
  - `crates/epubpress-epub/Cargo.toml`, `crates/epubpress-epub/src/lib.rs`
  - `app/Cargo.toml`, `app/src/main.rs`
- **Cấu hình bắt buộc trong `Cargo.toml` (root):**
  ```toml
  [workspace]
  resolver = "2"
  members = [
      "crates/epubpress-core",
      "crates/epubpress-ingest",
      "crates/epubpress-ai",
      "crates/epubpress-epub",
      "app",
  ]

  [profile.release]
  opt-level = "z"
  lto = true
  codegen-units = 1
  panic = "abort"
  strip = true
  ```
- **Các bước thực hiện:**
  1. Tạo đủ 5 crate rỗng (4 lib crate trong `crates/`, 1 bin crate trong `app/`) và khai báo `[workspace.dependencies]` cho các crate dùng chung (`serde`, `serde_json`, `thiserror`, `tokio`, `tracing`).
  2. Thêm `.gitignore` bỏ qua `/target`, `*.db`, `*.db-wal`, `*.db-shm`, `.DS_Store`.
  3. Viết 1 smoke test `workspace_compiles` trong `crates/epubpress-core/src/lib.rs`.
- **Kiểm chứng:**
  ```bash
  cargo test --workspace
  cargo clippy --workspace --all-targets -- -D warnings
  ```
  *Kỳ vọng:* Biên dịch xanh toàn workspace, 1 test pass, 0 warning.
- **Commit:** `chore(workspace): initialize 5-crate cargo workspace with size-optimized release profile`

### Task 0.2: Tích hợp Slint `renderer-software` & Khung cửa sổ chính `1200×760`

- **Phụ thuộc:** Task 0.1
- **File tạo / sửa:**
  - `app/Cargo.toml`
  - `app/build.rs`
  - `app/ui/theme.slint`
  - `app/ui/app.slint`
  - `app/src/main.rs`
- **Ràng buộc kỹ thuật:**
  - Dùng `slint = { version = "1.18", default-features = false, features = ["backend-winit", "renderer-software", "compat-1-2"] }` và `slint-build = "1.18"`. Tuyệt đối **không** bật `renderer-skia` hay `renderer-femtovg`.
  - Cửa sổ mặc định `preferred-width: 1200px; preferred-height: 760px; min-width: 1024px; min-height: 680px;`.
- **Các bước thực hiện:**
  1. Viết `app/build.rs` gọi `slint_build::compile("ui/app.slint").unwrap();`.
  2. Tạo `app/ui/theme.slint` chứa `export global Theme` với các token màu sắc tối giản (nền sáng sạch, chữ đậm, màu nhấn đỏ/vàng cờ cảnh báo) và spacing tokens (`8px`, `12px`, `16px`).
  3. Tạo `app/ui/app.slint` với `export component MainWindow inherits Window` có tiêu đề `"EpubPress"` và 3 khung placeholder tỷ lệ ngang `28% / 44% / 28%`.
  4. Trong `app/src/main.rs`, gọi `slint::include_modules!();` và khởi chạy `MainWindow::new()?.run()?`.
- **Kiểm chứng:**
  ```bash
  cargo build --release -p app
  ```
  Mở `target/release/app.exe` trên Windows 11, kiểm tra Task Manager: RAM rảnh **< 50 MB**, cửa sổ khởi động tức thì, resize không bị nhỏ hơn `1024×680`.
- **Commit:** `feat(app): bootstrap Slint software-renderer window shell (1200x760)`

### Task 0.3: Tuyển chọn & Kiểm kê bộ Static TTF tiếng Việt (Medium 500 + Bold 700)

- **Phụ thuộc:** Task 0.1
- **File tạo / sửa:**
  - `app/assets/fonts/MANIFEST.md`
  - Các thư mục con trong `app/assets/fonts/` cho từng họ font: `crimson-pro/`, `eb-garamond/`, `playfair-display/`, `newsreader/`, `source-serif-4/`, `literata/`, `be-vietnam-pro/`.
- **Ràng buộc kỹ thuật:**
  - Chỉ dùng **Static TTF** (mỗi họ font đủ 4 file: `Medium.ttf` (500), `MediumItalic.ttf`, `Bold.ttf` (700), `BoldItalic.ttf`).
  - **Cấm tuyệt đối Variable Font** (`*-VariableFont_*.ttf`) vì NeoReader trên Android 11 dựng sai dấu tiếng Việt trên Variable Font.
- **Các bước thực hiện:**
  1. Tải bản phát hành SIL OFL Static TTF của các họ font trên về đúng thư mục trong `app/assets/fonts/`.
  2. Ghi lại nguồn tải, phiên bản, giấy phép SIL OFL và danh sách file vào `app/assets/fonts/MANIFEST.md`.
- **Kiểm chứng:** Kiểm tra thủ công không có file nào mang tên `Variable` trong `app/assets/fonts/` (bước quét tự động bảng `fvar` sẽ được viết test ở Task 3.6).
- **Commit:** `chore(assets): add static TTF font candidates for Vietnamese E-Ink testing`

### Task 0.4: Tạo tool xuất `vietnamese_font_test.epub` và Test mắt thật trên Boox Savi 6S

- **Phụ thuộc:** Task 0.3
- **File tạo / sửa:**
  - `crates/epubpress-epub/examples/gen_font_test.rs`
  - `crates/epubpress-epub/Cargo.toml` (thêm `zip`)
- **Mục tiêu:** Sinh 1 file `vietnamese_font_test.epub` chứa đủ **146 nguyên âm có dấu thường & hoa** (nhấn mạnh cụm dấu kép `Ế Ề Ể Ễ Ệ Ắ Ằ Ẳ Ẵ Ặ Ớ Ờ Ở Ỡ Ợ Ứ Ừ Ử Ữ Ự`) hiển thị ở cả 4 kiểu nét (Thường = Medium 500, Nghiêng = MediumItalic, Đậm = Bold 700, Đậm-Nghiêng = BoldItalic) cho từng họ font ứng viên.
- **Các bước thực hiện:**
  1. Viết `gen_font_test.rs` tạo EPUB hợp lệ gồm `mimetype` (`Stored`), `container.xml`, `content.opf`, `nav.xhtml` và mỗi họ font 1 trang XHTML riêng kèm đoạn văn mẫu tiếng Việt + bảng 146 nguyên âm có dấu.
  2. Chạy `cargo run -p epubpress-epub --example gen_font_test` để xuất `vietnamese_font_test.epub`.
  3. Chép file sang **Boox Savi 6S**, mở bằng NeoReader/KOReader, kiểm tra bằng mắt thật độ sắc nét dấu kép và độ đậm trên màn 212 PPI, chốt 3 bộ font cuối cùng cho 3 Theme (Vintage, Editorial NYT, Academic) và ghi quyết định vào `app/assets/fonts/MANIFEST.md`.
- **Kiểm chứng:** File `vietnamese_font_test.epub` mở trơn tru trên Boox Savi 6S, không vỡ dấu kép, không bị mờ nét.
- **Commit:** `chore(fonts): add Vietnamese 146-glyph test EPUB generator and lock finalized Savi 6S fonts`

**Phase 0 Gate:** Toàn workspace build xanh; `app.exe` release < 50 MB RAM; đã chốt bộ font Static TTF cho 3 Theme trên thiết bị thật.

---

## Phase 1: Mô Hình Dữ Liệu Lõi `BookIR`, Cấu Hình & SQLite Checkpointing (`epubpress-core` — M1.2)

**Mục tiêu Phase:** Hoàn thiện toàn bộ tầng lõi dữ liệu bất biến, chuẩn hóa Unicode NFC, băm SHA-256 tiết kiệm RAM, quản lý Preset/Config và cơ chế lưu/khôi phục tiến độ SQLite WAL.

### Task 1.1: Định nghĩa `CoreError` và Unified `BookIR` Data Model

- **Phụ thuộc:** Task 0.1
- **File tạo / sửa:**
  - `crates/epubpress-core/src/error.rs`
  - `crates/epubpress-core/src/book_ir.rs`
  - `crates/epubpress-core/src/lib.rs`
- **Interface bắt buộc (`book_ir.rs`):**
  ```rust
  #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
  pub struct BookIR {
      pub metadata: BookMetadata,
      pub cover: Option<ImageAsset>,
      pub chapters: Vec<Chapter>,
      pub footnotes: Vec<Footnote>,
      pub assets: Vec<ImageAsset>,
      pub protected_terms: Vec<String>,
      pub stripped_artifacts: Vec<String>,
  }

  #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
  pub struct BookMetadata {
      pub title: String,
      pub subtitle: Option<String>,
      pub authors: Vec<String>,
      pub language: String, // "vi" | "en"
      pub publisher: Option<String>,
      pub series: Option<String>,
  }

  #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
  pub struct Chapter {
      pub id: String,
      pub title: String,
      pub blocks: Vec<Block>,
  }

  #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
  pub enum Block {
      Heading { level: u8, text: String, id: String },
      Paragraph { id: String, html_inline: String },
      Blockquote { paragraphs: Vec<String> },
      Verse { lines: Vec<String> },
      List { ordered: bool, items: Vec<String> },
      Table { headers: Vec<String>, rows: Vec<Vec<String>> },
      Figure { asset_id: String, caption: Option<String>, alt: String },
      SceneBreak,
  }

  #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
  pub struct Footnote {
      pub id: String,
      pub label: String,
      pub content_html: String,
  }

  #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
  pub struct ImageAsset {
      pub id: String,
      pub media_type: String, // "image/jpeg" | "image/png"
      pub data: Vec<u8>,
      pub width: u32,
      pub height: u32,
      pub sha256: String,
      pub excluded: bool,     // Người dùng có thể bỏ tick ở Tab Duyệt Ảnh
  }
  ```
- **Các bước TDD:**
  1. **RED:** Viết test `book_ir_json_roundtrip` trong `book_ir.rs` khởi tạo 1 `BookIR` chứa đủ mọi biến thể `Block`, serialize ra JSON rồi deserialize lại, assert `orig == restored`.
  2. **GREEN:** Khai báo đủ structs/enums với `serde` và `CoreError` với `thiserror`.
  3. **VERIFY:** `cargo test -p epubpress-core book_ir_json_roundtrip`
- **Commit:** `feat(core): define Unified BookIR data model and CoreError`

### Task 1.2: Chuẩn hóa Unicode NFC bắt buộc cho toàn bộ `BookIR`

- **Phụ thuộc:** Task 1.1
- **File tạo / sửa:**
  - `crates/epubpress-core/Cargo.toml` (thêm `unicode-normalization`)
  - `crates/epubpress-core/src/unicode.rs`
  - `crates/epubpress-core/src/book_ir.rs`
- **Interface bắt buộc:**
  ```rust
  pub fn normalize_nfc(input: &str) -> String;
  impl BookIR {
      pub fn normalize_all_nfc(&mut self);
  }
  ```
- **Các bước TDD:**
  1. **RED:** Viết 2 test:
     - `normalize_nfc_converts_decomposed_vietnamese`: input NFD `"E\u{0302}\u{0301}"` phải thành `"\u{1EBE}"` (`"Ế"`), tương tự với `Ắ`, `Ổ`, `ữ`, `ệ`, `ở`.
     - `book_ir_normalize_all_nfc_updates_nested_blocks`: đặt chuỗi NFD trong `metadata.title`, `Chapter.title`, `Block::Paragraph`, `Block::Table`, `Footnote.content_html`; gọi `normalize_all_nfc()` và assert tất cả đã thành NFC.
  2. **GREEN:** Dùng `unicode_normalization::UnicodeNormalization::nfc` cài đặt `normalize_nfc` và duyệt toàn bộ trường text trong `BookIR`.
  3. **VERIFY:** `cargo test -p epubpress-core unicode`
- **Commit:** `feat(core): enforce mandatory Unicode NFC normalization across BookIR`

### Task 1.3: Streaming `SHA-256` Hasher (Không nạp toàn file vào RAM)

- **Phụ thuộc:** Task 1.1
- **File tạo / sửa:**
  - `crates/epubpress-core/Cargo.toml` (thêm `sha2`, `hex`, dev-dep `tempfile`)
  - `crates/epubpress-core/src/hasher.rs`
- **Interface bắt buộc:**
  ```rust
  pub fn compute_file_sha256(path: &std::path::Path) -> Result<String, CoreError>;
  pub fn compute_bytes_sha256(bytes: &[u8]) -> String;
  ```
- **Các bước TDD:**
  1. **RED:** Viết 2 test:
     - `compute_bytes_sha256_known_vector`: chuỗi `b"hello"` khớp đúng hex `2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824`.
     - `compute_file_sha256_streams_large_temp_file`: ghi 200 KB dữ liệu vào `tempfile`, kiểm tra kết quả khớp `compute_bytes_sha256`.
  2. **GREEN:** Đọc file theo buffer `64 * 1024` byte bằng `BufReader`, cập nhật `Sha256::new()`, xuất lowercase hex.
  3. **VERIFY:** `cargo test -p epubpress-core hasher`
- **Commit:** `feat(core): implement 64KB streaming SHA-256 file and byte hasher`

### Task 1.4: Cấu hình `BookPreset`, 3 Theme & Persistence JSON

- **Phụ thuộc:** Task 1.1
- **File tạo / sửa:**
  - `crates/epubpress-core/src/config.rs`
- **Interface bắt buộc:**
  ```rust
  pub enum ThemeId { Vintage, EditorialNyt, Academic }
  pub enum PipelineMode { RecookFast, RecookAi, PdfOcr, MangaOpt }
  pub enum FontSelection { BundledThemeDefault, CustomTtfPath(std::path::PathBuf) }

  pub struct RecookRules {
      pub strip_legacy_css: bool,
      pub remove_repeated_headers_footers: bool,
      pub reflow_hard_line_breaks: bool,
      pub filter_junk_images: bool,
      pub enable_drop_cap: bool,
      pub convert_images_grayscale: bool,
  }

  pub struct BookPreset {
      pub mode: PipelineMode,
      pub theme: ThemeId,
      pub font: FontSelection,
      pub recook_rules: RecookRules,
      pub protected_terms: Vec<String>,
      pub flm_base_url: String,         // Mặc định "http://localhost:52625/v1"
      pub flm_model: Option<String>,
      pub onedrive_output_dir: Option<std::path::PathBuf>,
  }

  pub fn save_config(path: &std::path::Path, cfg: &BookPreset) -> Result<(), CoreError>;
  pub fn load_config_or_default(path: &std::path::Path) -> Result<BookPreset, CoreError>;
  ```
- **Các bước TDD:**
  1. **RED:** Viết test `config_default_values` (kiểm tra `flm_base_url == "http://localhost:52625/v1"`, các cờ Re-cook bật sẵn) và `config_save_and_reload` dùng `tempfile`.
  2. **GREEN:** Implement `Default`, `Serialize`/`Deserialize`, tạo thư mục cha tự động trước khi ghi file.
  3. **VERIFY:** `cargo test -p epubpress-core config`
- **Commit:** `feat(core): add BookPreset, ThemeId, RecookRules and JSON config persistence`

### Task 1.5: Khởi tạo SQLite Checkpoint Database (WAL Mode + Schema Migration)

- **Phụ thuộc:** Task 1.1
- **File tạo / sửa:**
  - `crates/epubpress-core/Cargo.toml` (dùng `rusqlite` từ workspace với feature `bundled`)
  - `crates/epubpress-core/src/checkpoint/mod.rs`
  - `crates/epubpress-core/src/checkpoint/db.rs`
- **Interface bắt buộc:**
  ```rust
  pub struct CheckpointDb { conn: rusqlite::Connection }
  impl CheckpointDb {
      pub fn open(path: &std::path::Path) -> Result<Self, CoreError>;
      pub fn open_in_memory() -> Result<Self, CoreError>;
  }
  ```
- **Ràng buộc schema:** Schema cơ sở tạo 2 bảng `jobs` và `unit_checkpoints` với toàn bộ cột, `PRIMARY KEY`, và `FOREIGN KEY (file_hash) REFERENCES jobs(file_hash) ON DELETE CASCADE` như Mục 5A của Blueprint. Bật `PRAGMA journal_mode = WAL;` cho DB file và `PRAGMA foreign_keys = ON;`. Task 1.8 bổ sung bảng `book_edits` qua migration v2.
- **Các bước TDD:**
  1. **RED:** Viết test `db_initializes_tables_and_wal_mode` mở file DB tạm bằng `tempfile`, query `PRAGMA journal_mode` phải trả về `"wal"` và `sqlite_master` có đủ 2 bảng `jobs`, `unit_checkpoints`.
  2. **GREEN:** Thực thi SQL migration idempotent (`CREATE TABLE IF NOT EXISTS ...`).
  3. **VERIFY:** `cargo test -p epubpress-core db_initializes`
- **Commit:** `feat(core): initialize SQLite WAL checkpoint database and schema`

### Task 1.6: CRUD Repository cho bảng `jobs`

- **Phụ thuộc:** Task 1.5
- **File tạo / sửa:**
  - `crates/epubpress-core/src/checkpoint/jobs_repo.rs`
- **Interface bắt buộc:**
  ```rust
  pub enum JobStatus { Queued, Running, Paused, Completed, Failed }
  pub struct JobRecord { /* ánh xạ đủ 14 cột của bảng jobs */ }

  impl CheckpointDb {
      pub fn upsert_job(&self, job: &JobRecord) -> Result<(), CoreError>;
      pub fn get_job(&self, file_hash: &str) -> Result<Option<JobRecord>, CoreError>;
      pub fn list_jobs(&self) -> Result<Vec<JobRecord>, CoreError>;
      pub fn update_job_status(&self, file_hash: &str, status: JobStatus, error: Option<&str>) -> Result<(), CoreError>;
      pub fn update_job_progress(&self, file_hash: &str, done_units: u32, flagged_units: u32) -> Result<(), CoreError>;
      pub fn delete_job(&self, file_hash: &str) -> Result<(), CoreError>;
  }
  ```
- **Các bước TDD:**
  1. **RED:** Viết test `jobs_crud_lifecycle`: tạo job mới → `get_job` khớp dữ liệu → cập nhật status sang `Running` & progress `(5, 1)` → `list_jobs` trả về 1 bản ghi → `delete_job` → `get_job` trả về `None`.
  2. **GREEN:** Viết các câu SQL parameterized (`params![]`), không bao giờ nối chuỗi SQL thủ công.
  3. **VERIFY:** `cargo test -p epubpress-core jobs_crud`
- **Commit:** `feat(core): implement CRUD repository for checkpoint jobs table`

### Task 1.7: CRUD & Resume Logic cho bảng `unit_checkpoints`

- **Phụ thuộc:** Task 1.6
- **File tạo / sửa:**
  - `crates/epubpress-core/src/checkpoint/units_repo.rs`
- **Interface bắt buộc:**
  ```rust
  pub enum UnitType { EpubChunk, PdfPage, MangaPage }
  pub enum UnitStatus { Pending, Done, Flagged, Error }
  pub struct UnitCheckpoint { /* ánh xạ đủ 9 cột của unit_checkpoints */ }

  impl CheckpointDb {
      pub fn init_units(&self, file_hash: &str, unit_type: UnitType, sources: &[(u32, String)]) -> Result<(), CoreError>;
      pub fn save_unit_result(&self, file_hash: &str, unit_index: u32, status: UnitStatus, output: &str, diff_ratio: f64, flagged_ids: &[String]) -> Result<(), CoreError>;
      pub fn get_pending_units(&self, file_hash: &str) -> Result<Vec<UnitCheckpoint>, CoreError>;
      pub fn get_flagged_units(&self, file_hash: &str) -> Result<Vec<UnitCheckpoint>, CoreError>;
      pub fn get_all_units_ordered(&self, file_hash: &str) -> Result<Vec<UnitCheckpoint>, CoreError>;
  }
  ```
- **Các bước TDD:**
  1. **RED:** Viết test `units_resume_skips_completed_units`: tạo 1 job với 5 unit (`0..5`), đánh dấu unit `0, 1` là `Done`, unit `2` là `Flagged` (`diff_ratio = 0.22`, `flagged_ids = ["p_3"]`). Đóng DB, mở lại (giả lập tắt app mở lại) → `get_pending_units` chỉ trả về unit `3, 4`; `get_flagged_units` trả về đúng unit `2`; `delete_job` phải cascade xóa sạch toàn bộ `unit_checkpoints`.
  2. **GREEN:** Dùng transaction (`unchecked_transaction`) khi `init_units` hàng loạt (`INSERT OR IGNORE` để resume không ghi đè unit đã xong).
  3. **VERIFY:** `cargo test -p epubpress-core`
- **Commit:** `feat(core): implement unit_checkpoints repository with crash-safe resume`

### Task 1.8: Lớp chỉnh sửa người dùng `BookEdits` (Edit Overlay) & Lưu bền SQLite

- **Phụ thuộc:** Task 1.1, 1.5
- **Bối cảnh:** Người dùng sửa chữ và sửa mục lục ngay trong Live Preview (Task 5.3a–5.3c). Bản sửa **không** ghi đè `BookIR` gốc mà nằm ở một lớp phủ riêng, gắn với `file_hash` (SHA-256) của sách, để đổi quy tắc Re-cook / đổi Theme / mở lại app vẫn không mất công sửa.
- **File tạo / sửa:**
  - `crates/epubpress-core/src/edits.rs`
  - `crates/epubpress-core/src/checkpoint/edits_repo.rs` và `checkpoint/db.rs` (bảng `book_edits`, migration `v2`)
  - `crates/epubpress-core/src/lib.rs`
- **Interface bắt buộc:**
  ```rust
  /// Neo một block bằng "dấu vân tay" nội dung chứ KHÔNG dùng id đoạn,
  /// vì Re-cook (khâu đoạn, dọn header) có thể đổi/gộp id.
  pub struct BlockAnchor {
      pub chapter_ordinal: usize,   // thứ tự chương tại thời điểm sửa
      pub block_ordinal: usize,     // vị trí block trong chương
      pub fingerprint: String,      // SHA-256 của plain text NFC gốc (đã chuẩn hóa khoảng trắng)
  }
  pub enum BlockEdit {
      Replace { anchor: BlockAnchor, new_markup: String }, // markup nhẹ: *nghiêng*, **đậm**
      Delete  { anchor: BlockAnchor },
      InsertAfter { anchor: BlockAnchor, new_markup: String },
  }
  pub type ChapterKey = String; // Chapter.id của bản Re-cook
  pub enum TocOp {
      Rename { chapter_key: ChapterKey, title: String },
      MergeWithPrevious { chapter_key: ChapterKey },
      Delete { chapter_key: ChapterKey },              // gộp nội dung vào chương trước
      Move { chapter_key: ChapterKey, to_index: usize },
      SplitAt { anchor: BlockAnchor, new_title: String },
  }
  pub struct BookEdits { pub file_hash: String, pub toc_ops: Vec<TocOp>, pub block_edits: Vec<BlockEdit> }
  pub struct EditHistory { /* undo/redo trong RAM, tối đa 200 bước */ }
  ```
- **Quy tắc thiết kế (quyết định đã chốt):**
  - Áp bản sửa lên **bản đã Re-cook** (người dùng sửa đúng thứ họ đang nhìn thấy), không áp lên bản gốc trước Re-cook.
  - Neo dựa trên bản Re-cook trước khi áp lớp phủ. Tìm `fingerprint` trong chương gốc. Khi có nhiều kết quả, dùng `block_ordinal` nếu dấu vân tay tại vị trí đó khớp. Theo dõi block qua các thao tác mục lục rồi áp bản sửa văn bản. Bản sửa không xác định được đích được đưa vào báo cáo `orphaned` để UI hiển thị.
  - `SplitAt` bắt đầu chương mới ngay sau block được chọn. Gộp hoặc xóa chương cần có chương đứng trước để nhận nội dung.
  - Markup nhẹ hai chiều: `<em>/<i>` ↔ `*...*`, `<strong>/<b>` ↔ `**...**`; `sup/sub` giữ nguyên thẻ; đoạn chưa sửa giữ nguyên `html_inline` gốc (không mất định dạng).
  - Lưu bền vào SQLite (WAL) theo `file_hash`. API lưu đồng bộ ở `epubpress-core`; bộ điều khiển Live Preview ở Task 5.3b ghi các bản sửa đã commit với debounce 500 ms.
- **Các bước TDD:**
  1. **RED:** Viết các test: `edits_roundtrip_markup_preserves_italic_bold`, `anchor_survives_reflow_by_fingerprint`, `orphaned_edit_is_reported_not_dropped`, `undo_redo_restores_exact_state`, `edits_persist_and_reload_by_file_hash`.
  2. **GREEN:** Cài đặt model, `apply_edits(&mut BookIR, &BookEdits) -> ApplyReport { applied, orphaned }`, repo SQLite.
  3. **VERIFY:** `cargo test -p epubpress-core edits`
- **Commit:** `feat(core): add BookEdits overlay with fingerprint anchors, undo/redo and SQLite persistence`

**Phase 1 Gate:** Hoàn thành Task 1.1–1.8, `cargo test -p epubpress-core --locked` xanh 100% và `cargo clippy -p epubpress-core --all-targets --locked -- -D warnings` thành công.

---

## Phase 2: Tầng Đọc & Chuyển Đổi Đa Định Dạng (`epubpress-ingest` — M1.3)

**Mục tiêu Phase:** Chuyển đổi thuần Rust toàn bộ định dạng văn bản/ebook v1 (`TXT`, `MD`, `EPUB`, `DOCX`, `FB2`, `MOBI`/`AZW3`/`PRC`) về chung `BookIR`, tự phát hiện DRM và cảnh báo bảng mã cũ (TCVN3/VNI).

### Task 2.1: Trait `FormatReader`, `IngestError` & Bộ phát hiện bảng mã cũ TCVN3/VNI

- **Phụ thuộc:** Task 1.2
- **File tạo / sửa:**
  - `crates/epubpress-ingest/Cargo.toml` (phụ thuộc `epubpress-core`, `thiserror`, `encoding_rs`)
  - `crates/epubpress-ingest/src/error.rs`
  - `crates/epubpress-ingest/src/encoding.rs`
  - `crates/epubpress-ingest/src/lib.rs`
- **Interface bắt buộc:**
  ```rust
  #[derive(Debug, thiserror::Error)]
  pub enum IngestError {
      #[error("File được bảo vệ bởi DRM, không thể chuyển đổi")]
      DrmProtected,
      #[error("Phát hiện bảng mã tiếng Việt cũ ({0}), vui lòng chuyển sang Unicode UTF-8 trước")]
      LegacyEncodingDetected(String),
      #[error("Định dạng không hỗ trợ: {0}")]
      UnsupportedFormat(String),
      #[error("Lỗi đọc file: {0}")]
      Io(#[from] std::io::Error),
      #[error("Lỗi phân tích cấu trúc: {0}")]
      Parse(String),
  }

  pub trait FormatReader {
      fn read_from_path(&self, path: &std::path::Path) -> Result<BookIR, IngestError>;
  }

  pub fn detect_legacy_vietnamese_encoding(sample: &str) -> Option<&'static str>; // Some("TCVN3") | Some("VNI") | None
  pub fn decode_text_bytes(bytes: &[u8]) -> Result<String, IngestError>; // UTF-8 / UTF-16LE / UTF-16BE / Windows-1258
  ```
- **Các bước TDD:**
  1. **RED:** Viết test cho `decode_text_bytes` (UTF-8 BOM, UTF-16LE BOM, Windows-1258) và `detect_legacy_vietnamese_encoding` (chuỗi mẫu TCVN3 như `"Céng hoµ x· héi"` trả `Some("TCVN3")`, chuỗi UTF-8 bình thường trả `None`).
  2. **GREEN:** Kiểm tra BOM trước, thử `std::str::from_utf8`, fallback `encoding_rs::WINDOWS_1258`, sau đó quét tần suất ký tự đặc trưng TCVN3/VNI.
  3. **VERIFY:** `cargo test -p epubpress-ingest encoding`
- **Commit:** `feat(ingest): define FormatReader trait, IngestError and legacy VN encoding detector`

### Task 2.2: Bộ đọc `TXT` và `Markdown (.md)` sang `BookIR`

- **Phụ thuộc:** Task 2.1
- **File tạo / sửa:**
  - `crates/epubpress-ingest/Cargo.toml` (thêm `pulldown-cmark`)
  - `crates/epubpress-ingest/src/text_md.rs`
- **Interface bắt buộc:**
  ```rust
  pub struct TextMdReader;
  impl FormatReader for TextMdReader { ... }
  ```
- **Các bước TDD:**
  1. **RED:** Viết 2 test:
     - `read_plain_txt_splits_paragraphs_by_blank_lines`: file `.txt` có 3 đoạn cách nhau dòng trống → `BookIR` có 1 chapter, 3 `Block::Paragraph`.
     - `read_markdown_preserves_headings_emphasis_lists_tables`: file `.md` (kiểu ghi chú Obsidian) có `# Chương 1`, `**đậm**`, `*nghiêng*`, danh sách, bảng → ánh xạ đúng sang `Block::Heading`, `Block::Paragraph`, `Block::List`, `Block::Table`.
  2. **GREEN:** Với `.md` dùng `pulldown_cmark::Parser::new_ext(text, Options::ENABLE_TABLES)`; với `.txt` tách đoạn theo `\r?\n\s*\r?\n`.
  3. **VERIFY:** `cargo test -p epubpress-ingest text_md`
- **Commit:** `feat(ingest): implement TXT and Markdown reader to BookIR`

### Task 2.3: Bộ đọc `EPUB 2 / EPUB 3` sang `BookIR`

- **Phụ thuộc:** Task 2.1
- **File tạo / sửa:**
  - `crates/epubpress-ingest/Cargo.toml` (thêm `zip`, `quick-xml`, `lol_html`)
  - `crates/epubpress-ingest/src/epub_reader.rs`
- **Interface bắt buộc:**
  ```rust
  pub struct EpubReader;
  impl FormatReader for EpubReader { ... }
  ```
- **Ràng buộc xử lý:**
  - Kiểm tra `META-INF/encryption.xml` — nếu có thẻ `<EncryptedData>` cho nội dung (không phải font obfuscation) → trả `IngestError::DrmProtected`.
  - Đọc `META-INF/container.xml` → tìm đường dẫn `content.opf` → trích `metadata`, `manifest` (ảnh + bìa), `spine` (thứ tự đọc).
  - Đọc từng file XHTML theo `spine`, dùng `lol_html` hoặc `quick-xml` lột sạch vỏ CSS cũ, giữ văn bản inline + ảnh đưa vào `BookIR`.
- **Các bước TDD:**
  1. **RED:** Viết helper tạo 1 file `.epub` tối giản trong `tempfile` (gồm `container.xml`, `content.opf`, `ch1.xhtml` có rác `style="color:red"` và `class="calibre3"`, kèm 1 ảnh PNG 100×100). Test `epub_reader_extracts_metadata_chapters_and_images` kiểm tra lấy đúng title, author, 1 chapter, 1 image asset, và không giữ thuộc tính `style="color:red"`. Thêm test `epub_reader_rejects_drm_encrypted_epub`.
  2. **GREEN:** Cài đặt `EpubReader`.
  3. **VERIFY:** `cargo test -p epubpress-ingest epub_reader`
- **Commit:** `feat(ingest): implement pure-Rust EPUB 2/3 reader with DRM check`

### Task 2.4: Bộ đọc `DOCX (Word)` sang `BookIR`

- **Phụ thuộc:** Task 2.1
- **File tạo / sửa:**
  - `crates/epubpress-ingest/src/docx_reader.rs`
- **Interface bắt buộc:**
  ```rust
  pub struct DocxReader;
  impl FormatReader for DocxReader { ... }
  ```
- **Ràng buộc xử lý:** Giải nén `word/document.xml`, `word/_rels/document.xml.rels`, `word/footnotes.xml` (nếu có) và `word/media/*`. Giữ đúng `Heading1`–`Heading3`, in đậm (`<w:b/>` → `<strong>`), in nghiêng (`<w:i/>` → `<em>`), bảng (`<w:tbl>`) và ảnh nhúng.
- **Các bước TDD:**
  1. **RED:** Tạo file `.docx` tối giản bằng `zip::ZipWriter` trong test chứa 1 `Heading1`, 1 đoạn có chữ đậm & nghiêng, 1 bảng 2×2 và 1 ảnh trong `word/media/image1.png`. Assert `DocxReader` ánh xạ đúng sang `BookIR`.
  2. **GREEN:** Parse XML tuần tự bằng `quick_xml::Reader`.
  3. **VERIFY:** `cargo test -p epubpress-ingest docx_reader`
- **Commit:** `feat(ingest): implement pure-Rust DOCX reader preserving headings, emphasis, tables and media`

### Task 2.5: Bộ đọc `FB2 (FictionBook 2.0)` sang `BookIR`

- **Phụ thuộc:** Task 2.1
- **File tạo / sửa:**
  - `crates/epubpress-ingest/Cargo.toml` (thêm `base64`)
  - `crates/epubpress-ingest/src/fb2_reader.rs`
- **Interface bắt buộc:**
  ```rust
  pub struct Fb2Reader;
  impl FormatReader for Fb2Reader { ... }
  ```
- **Ràng buộc xử lý:** Ánh xạ `<section>` → `Chapter`, `<title>` → `Heading`, `<epigraph>`/`<cite>` → `Blockquote`, `<poem>`/`<stanza>`/`<v>` → `Block::Verse`, `<binary>` (base64) → `ImageAsset`.
- **Các bước TDD:**
  1. **RED:** Tạo fixture chuỗi XML `.fb2` mẫu có đủ `<title-info>`, `<section>`, `<poem>`, `<cite>`, và `<binary id="img1.png">` base64. Assert `Fb2Reader` tạo đúng `BookIR` với `Block::Verse`, `Block::Blockquote` và 1 `ImageAsset`.
  2. **GREEN:** Cài đặt parser bằng `quick-xml` + `base64::engine::general_purpose::STANDARD`.
  3. **VERIFY:** `cargo test -p epubpress-ingest fb2_reader`
- **Commit:** `feat(ingest): implement FictionBook 2.0 (FB2) reader to BookIR`

### Task 2.6: Bộ đọc `MOBI / AZW3 (KF8) / PRC` thuần Rust + Phát hiện DRM

- **Phụ thuộc:** Task 2.1
- **File tạo / sửa:**
  - `crates/epubpress-ingest/Cargo.toml` (thêm [boko](https://lib.rs/crates/boko) hoặc [ebook](https://crates.io/crates/ebook))
  - `crates/epubpress-ingest/src/mobi_reader.rs`
- **Interface bắt buộc:**
  ```rust
  pub struct MobiReader;
  impl FormatReader for MobiReader { ... }
  ```
- **Ràng buộc xử lý:** Kiểm tra header encryption flag (`encryption_type != 0`) ngay đầu tiên → trả `IngestError::DrmProtected`; giải mã PalmDOC/HUFFCDIC/KF8 HTML và trích ảnh nhúng + ảnh bìa sang `BookIR`.
- **Các bước TDD:**
  1. **RED:** Viết 2 test:
     - `mobi_reader_detects_drm_flag`: buffer header PalmDB/MOBI có `encryption_type = 2` → trả `Err(IngestError::DrmProtected)`.
     - `mobi_reader_parses_sample_mobi`: dùng 1 file `.mobi` không DRM tối giản trong `crates/epubpress-ingest/tests/fixtures/` → assert trích xuất được metadata, nội dung chương và ảnh.
  2. **GREEN:** Tích hợp crate pure-Rust đã chọn và ánh xạ HTML đầu ra qua bộ trích xuất chung với `EpubReader`.
  3. **VERIFY:** `cargo test -p epubpress-ingest mobi_reader`
- **Commit:** `feat(ingest): implement pure-Rust MOBI/AZW3/PRC reader with DRM detection`

### Task 2.7: `IngestDispatcher` thống nhất (Auto-detect + Mandatory NFC)

- **Phụ thuộc:** Task 2.2, 2.3, 2.4, 2.5, 2.6
- **File tạo / sửa:**
  - `crates/epubpress-ingest/src/dispatcher.rs`
  - `crates/epubpress-ingest/src/lib.rs`
- **Interface bắt buộc:**
  ```rust
  pub enum SourceFormat { Epub, Mobi, Azw3, Prc, Fb2, Docx, Txt, Markdown }
  pub fn detect_format(path: &std::path::Path) -> Result<SourceFormat, IngestError>;
  pub fn ingest_file(path: &std::path::Path) -> Result<(SourceFormat, BookIR), IngestError>;
  ```
- **Các bước TDD:**
  1. **RED:** Viết test `dispatcher_routes_all_supported_extensions_and_normalizes_nfc` kiểm tra nhận diện đúng cả 8 đuôi file, từ chối `.exe` bằng `UnsupportedFormat`, và đảm bảo kết quả luôn đã chạy `normalize_all_nfc()`.
  2. **GREEN:** Điều phối đến đúng `FormatReader`, gọi `ir.normalize_all_nfc()` trước khi trả về.
  3. **VERIFY:** `cargo test -p epubpress-ingest`
- **Commit:** `feat(ingest): add unified IngestDispatcher with format detection and NFC normalization`

**Phase 2 Gate:** `cargo test -p epubpress-ingest` xanh 100% cho đủ 6 nhóm định dạng v1, có test chặn DRM và cảnh báo TCVN3/VNI.

---

## Phase 3: Bộ Re-cook EPUB Bẩn, Cổng Font 146 Dấu, 3 Theme CSS, Smart TOC (Lớp 1–2), Ảnh/Bìa & EPUB 3 Packager (`epubpress-epub` — M1.4)

**Mục tiêu Phase:** Sau khi xong Phase 3, hệ thống đã có thể chạy hoàn chỉnh chế độ **Re-cook nhanh (không AI)** (< 1 giây/cuốn), xuất ra EPUB 3 đạt chuẩn Kindle/Google Play Books/Standard Ebooks, pass cổng 146 dấu tiếng Việt và pass [epubveri](https://crates.io/crates/epubveri).

### Task 3.1: Nuclear Strip Cleaner (Lột vỏ HTML/CSS rác)

- **Phụ thuộc:** Task 1.1
- **File tạo / sửa:**
  - `crates/epubpress-epub/Cargo.toml` (thêm `epubpress-core`, `lol_html`, `regex`, `thiserror`)
  - `crates/epubpress-epub/src/recook/mod.rs`
  - `crates/epubpress-epub/src/recook/strip.rs`
- **Interface bắt buộc:**
  ```rust
  pub fn nuclear_strip_inline_html(raw_html: &str) -> String;
  pub fn apply_nuclear_strip(ir: &mut BookIR);
  ```
- **Quy tắc chặt:** Xóa 100% thuộc tính `style`, `class` (đặc biệt `calibre*`), `color`, `bgcolor`, `position: absolute`, bỏ bọc `<span>`/`<div>`/`<font>` vô nghĩa; **chỉ giữ** các thẻ inline ngữ nghĩa: `<em>`, `<strong>`, `<code>`, `<sup>`, `<sub>`, và `<a epub:type="noteref" href="...">`.
- **Các bước TDD:**
  1. **RED:** Viết test `nuclear_strip_removes_calibre_junk_but_keeps_semantic_tags`: input `<span class="calibre4" style="color:#000;position:absolute">Xin <strong>chào</strong> <em>bạn</em></span>` → output `"Xin <strong>chào</strong> <em>bạn</em>"`.
  2. **GREEN:** Dùng `lol_html::rewrite_str` cài đặt whitelist thẻ và thuộc tính.
  3. **VERIFY:** `cargo test -p epubpress-epub nuclear_strip`
- **Commit:** `feat(epub): implement Nuclear Strip HTML cleaner with semantic inline whitelist`

### Task 3.2: Tự động dọn Header / Footer / Số trang lặp lại + Ghi log `stripped_artifacts`

- **Phụ thuộc:** Task 3.1
- **File tạo / sửa:**
  - `crates/epubpress-epub/src/recook/artifacts.rs`
- **Interface bắt buộc:**
  ```rust
  pub fn strip_repeated_headers_and_page_numbers(ir: &mut BookIR) -> usize;
  ```
- **Quy tắc từ Blueprint:**
  - Đếm tần suất mọi `Block::Paragraph` có độ dài text thuần `< 80` ký tự trên toàn `BookIR`.
  - Xóa và ghi log vào `ir.stripped_artifacts` nếu: (a) chuỗi lặp lại **≥ 4 lần**, HOẶC (b) khớp regex số trang đứng lẻ (`^\d{1,4}$`, `^Trang\s+\d+$`, `^-\s*\d+\s*-$`, case-insensitive).
- **Các bước TDD:**
  1. **RED:** Viết test `strip_artifacts_removes_repeated_headers_and_page_nums`: tạo `BookIR` có 5 lần lặp `"Đắc Nhân Tâm - Dale Carnegie"`, các đoạn `"12"`, `"Trang 45"`, `"- 99 -"`, và 1 đoạn văn bình thường lặp 2 lần `"Đúng vậy."`. Assert chỉ xóa tiêu đề lặp 5 lần + 3 số trang, giữ nguyên `"Đúng vậy."`, và `ir.stripped_artifacts` ghi đủ danh sách đã xóa.
  2. **GREEN:** Quét 2 lượt (pass 1 đếm `HashMap<String, usize>`, pass 2 lọc `retain` và ghi log không trùng lặp).
  3. **VERIFY:** `cargo test -p epubpress-epub strip_artifacts`
- **Commit:** `feat(epub): detect and strip repeated PDF headers, footers and page numbers`

### Task 3.3: Khâu đoạn văn bị ngắt dòng cứng (Line-Break Reflow)

- **Phụ thuộc:** Task 3.2
- **File tạo / sửa:**
  - `crates/epubpress-epub/src/recook/reflow.rs`
- **Interface bắt buộc:**
  ```rust
  pub fn reflow_hard_line_breaks(ir: &mut BookIR) -> usize; // trả về số lần ghép đoạn
  ```
- **Quy tắc từ Blueprint:** Chạy **sau** khi đã dọn header/footer. Nối 2 `Block::Paragraph` liền kề (`prev` và `next`) bằng 1 dấu cách nếu:
  - `prev` không kết thúc bằng dấu kết câu (`.`, `?`, `!`, `:`, `”`, `"`, `…`, `»`), VÀ
  - `next` bắt đầu bằng chữ cái thường (kể cả chữ thường tiếng Việt có dấu `char::is_lowercase()`) hoặc dấu nối tiếp (`,`, `;`, `)`, `]`).
- **Các bước TDD:**
  1. **RED:** Viết 2 test:
     - `reflow_merges_broken_vietnamese_sentence`: `"Hôm nay trời rất"` + `"đẹp và mát mẻ."` → gộp thành 1 đoạn `"Hôm nay trời rất đẹp và mát mẻ."`.
     - `reflow_preserves_real_paragraph_boundary`: `"Hôm nay trời rất đẹp."` + `"Ngày mai tôi đi học."` → giữ nguyên 2 đoạn riêng.
  2. **GREEN:** Duyệt `chapter.blocks` và gộp các cặp `Paragraph` thỏa điều kiện (bỏ thẻ inline tạm khi kiểm tra ký tự cuối/đầu).
  3. **VERIFY:** `cargo test -p epubpress-epub reflow`
- **Commit:** `feat(epub): implement hard line-break paragraph reflow stitcher`

### Task 3.4: Bộ lọc ảnh rác (Trang trắng, Icon nhỏ, Watermark trùng SHA-256)

- **Phụ thuộc:** Task 1.3
- **File tạo / sửa:**
  - `crates/epubpress-epub/Cargo.toml` (thêm `image = "0.25"`)
  - `crates/epubpress-epub/src/recook/image_filter.rs`
- **Interface bắt buộc:**
  ```rust
  pub struct ImageFilterReport {
      pub blank_removed: usize,
      pub tiny_removed: usize,
      pub watermark_removed: usize,
  }
  pub fn filter_junk_images(ir: &mut BookIR) -> ImageFilterReport;
  ```
- **Quy tắc từ Blueprint:** Đánh dấu `excluded = true` (hoặc loại khỏi `Figure` và `assets`) nếu:
  - Kích thước `< 60 × 60 px` (icon/đường kẻ).
  - Ảnh trang trắng đơn sắc (độ lệch chuẩn độ sáng pixel `< 2.0` và độ sáng trung bình `> 250`).
  - Cùng mã `sha256` xuất hiện **> 3 lần** trong các `Block::Figure` (watermark lặp).
- **Các bước TDD:**
  1. **RED:** Sinh bằng code `image::RgbImage` 4 loại ảnh test: ảnh trắng 200×200, icon 32×32, ảnh thật 400×300 (dùng 1 lần), và 1 logo 100×100 xuất hiện 4 lần. Assert `filter_junk_images` chỉ giữ lại đúng ảnh thật 400×300 và `ImageFilterReport` báo đúng `(1, 1, 1)`.
  2. **GREEN:** Tính thống kê độ sáng grayscale + kiểm tra kích thước + đếm tần suất `sha256`.
  3. **VERIFY:** `cargo test -p epubpress-epub filter_junk_images`
- **Commit:** `feat(epub): filter blank pages, tiny icons and repeated watermark images`

### Task 3.5: Typogrify & Ngữ nghĩa hóa chuẩn Standard Ebooks

- **Phụ thuộc:** Task 3.3
- **File tạo / sửa:**
  - `crates/epubpress-epub/src/typogrify.rs`
- **Interface bắt buộc:**
  ```rust
  pub fn typogrify_text(input: &str) -> String;
  pub fn apply_typogrify(ir: &mut BookIR);
  ```
- **Quy tắc từ Blueprint:**
  - `...` → `…`
  - `--` (hoặc ` — ` sai khoảng) → `—`
  - Ngoặc kép thẳng `"..."` (ngoài thẻ HTML attribute) → ngoặc kép cong `“...”`
  - Xóa dấu cách thừa trước `, . ; : ? !`
  - Chèn `&nbsp;` (`\u{00A0}`) giữa số và đơn vị phổ biến (`10 kg`, `212 PPI`, `50 MB`, `100 %` → `10\u{00A0}kg`...)
- **Các bước TDD:**
  1. **RED:** Viết test `typogrify_formats_punctuation_quotes_and_units` kiểm tra đủ 5 quy tắc trên và **không phá vỡ** thuộc tính HTML như `<a href="ch1.xhtml">`.
  2. **GREEN:** Tách token text node vs tag HTML, chỉ áp dụng Typogrify trên phần text node.
  3. **VERIFY:** `cargo test -p epubpress-epub typogrify`
- **Commit:** `feat(epub): implement Standard Ebooks typogrify normalizer`

### Task 3.6: Cổng kiểm tra 146 dấu tiếng Việt (`ttf-parser`) & Cấm Variable Font

- **Phụ thuộc:** Task 0.3
- **File tạo / sửa:**
  - `crates/epubpress-epub/Cargo.toml` (thêm `ttf-parser`)
  - `crates/epubpress-epub/src/font_gate.rs`
- **Interface bắt buộc:**
  ```rust
  pub const VIETNAMESE_146_CHARS: &str = "..."; // Đủ 146 nguyên âm có dấu thường & hoa + đ/Đ
  pub struct FontAuditResult {
      pub is_variable_font: bool,
      pub missing_chars: Vec<char>,
  }
  impl FontAuditResult {
      pub fn is_valid(&self) -> bool { !self.is_variable_font && self.missing_chars.is_empty() }
  }
  pub fn audit_ttf_font(ttf_bytes: &[u8]) -> Result<FontAuditResult, EpubError>;
  ```
- **Các bước TDD:**
  1. **RED:** Viết 2 test:
     - `vietnamese_charset_has_exactly_146_unique_chars`: kiểm tra độ dài và tính duy nhất của `VIETNAMESE_146_CHARS` (bao gồm đầy đủ `Ế Ề Ể Ễ Ệ Ắ Ằ Ẳ Ẵ Ặ Ớ Ờ Ở Ỡ Ợ Ứ Ừ Ử Ữ Ự` thường & hoa).
     - `font_gate_passes_bundled_static_ttf`: nạp 1 font Static TTF đã chốt từ `app/assets/fonts/`, assert `audit.is_valid() == true` và `audit.is_variable_font == false`.
  2. **GREEN:** Dùng `ttf_parser::Face::parse(ttf_bytes, 0)`: kiểm tra `face.is_variable()` và tra `face.glyph_index(ch)` cho cả 146 ký tự.
  3. **VERIFY:** `cargo test -p epubpress-epub font_gate`
- **Commit:** `feat(epub): implement 146-char Vietnamese font gate and Variable Font rejection`

### Task 3.7: 3 Theme CSS chuẩn xuất bản & CSS Assembler

- **Phụ thuộc:** Task 1.4
- **File tạo / sửa:**
  - `app/assets/themes/base.css`
  - `app/assets/themes/vintage.css`
  - `app/assets/themes/editorial_nyt.css`
  - `app/assets/themes/academic.css`
  - `crates/epubpress-epub/src/theme.rs`
- **Ràng buộc CSS từ Blueprint:**
  - Cấm `px`/`pt` cho thân bài; lề trái/phải dùng `%` (`@page { margin: 2% 3%; }`, `body { margin: 0 2%; }`); không ép cứng `color`/`background-color` trên `body`.
  - `p { text-indent: 1.35em; margin: 0; orphans: 2; widows: 2; }`, đoạn đầu sau heading/scene-break/blockquote/figure đặt `text-indent: 0`, `line-height: 1.45`.
  - Khai báo `@font-face` map `Medium.ttf` → `font-weight: 400`, `Bold.ttf` → `font-weight: 700`.
  - Theme Vintage hỗ trợ tùy chọn Drop Cap tính theo `em`/`%` khi `enable_drop_cap == true`.
- **Các bước TDD:**
  1. **RED:** Viết test `theme_css_enforces_kindle_rules`: sinh CSS cho cả 3 Theme, assert không chứa `font-size: .*px`, không chứa `color:` trên `body`, có `margin-bottom: 0` hoặc `margin: 0` cho `p`, có `line-height: 1.45`.
  2. **GREEN:** Viết 4 file CSS và hàm `build_stylesheet(theme: ThemeId, enable_drop_cap: bool, font_faces_css: &str) -> String`.
  3. **VERIFY:** `cargo test -p epubpress-epub theme`
- **Commit:** `feat(epub): create base and 3 publication-grade theme stylesheets`

### Task 3.8: Smart TOC Builder Lớp 1 & Lớp 2 + Tách `chapter_XX.xhtml` (< 150 KB)

- **Phụ thuộc:** Task 1.1
- **File tạo / sửa:**
  - `crates/epubpress-epub/src/toc_builder.rs`
- **Interface bắt buộc:**
  ```rust
  pub struct TocEntry {
      pub id: String,
      pub title: String,
      pub href: String,
      pub level: u8,         // 1..=3
      pub ai_suggested: bool,
  }
  pub fn build_smart_toc_l1_l2(ir: &mut BookIR) -> Vec<TocEntry>;
  pub fn render_nav_xhtml(book_title: &str, entries: &[TocEntry]) -> String;
  pub fn render_toc_ncx(book_uid: &str, book_title: &str, entries: &[TocEntry]) -> String;
  ```
- **Quy tắc từ Blueprint:**
  - Lớp 1: Nếu `ir.chapters` đã có cấu trúc chương rõ ràng (> 1 chương, mỗi chương có tiêu đề hợp lệ) → giữ nguyên.
  - Lớp 2: Nếu chỉ có 1 khối lớn hoặc tiêu đề chưa tách → quét `<h1>`–`<h3>` và đoạn ngắn khớp regex `^(Phần|Quyển|Tập|Chương|Hồi|Mục|Part|Chapter|Lời nói đầu|Mở đầu|Lời kết|Phụ lục)\b` để tự tách thành các `Chapter` riêng (`chapter_01.xhtml`, `chapter_02.xhtml`...).
  - Đảm bảo không file chương nào vượt 150 KB (tự cắt mềm theo ranh giới đoạn nếu quá lớn).
  - Sinh đồng thời `nav.xhtml` (EPUB 3) và `toc.ncx` (EPUB 2), không ghi số trang.
- **Các bước TDD:**
  1. **RED:** Viết test `smart_toc_l2_splits_vietnamese_chapters`: đưa 1 `BookIR` gộp chung có `"Lời nói đầu"`, `"Chương 1: Khởi đầu"`, `"Chương 2: Hành trình"` → assert tách thành 3 `Chapter`, sinh `nav.xhtml` chứa `<nav epub:type="toc">` và `toc.ncx` chứa 3 `<navPoint>`.
  2. **GREEN:** Cài đặt `build_smart_toc_l1_l2`, `render_nav_xhtml`, `render_toc_ncx`.
  3. **VERIFY:** `cargo test -p epubpress-epub toc_builder`
- **Commit:** `feat(epub): implement Layer 1-2 Smart TOC builder, chapter splitter, nav.xhtml and toc.ncx`

### Task 3.9: Image Optimizer (`758×1024`) & Auto Cover Generator (`≥ 1024 px`)

- **Phụ thuộc:** Task 3.6
- **File tạo / sửa:**
  - `crates/epubpress-epub/Cargo.toml` (thêm `ab_glyph`, `imageproc`)
  - `crates/epubpress-epub/src/media.rs`
- **Interface bắt buộc:**
  ```rust
  pub fn optimize_content_image(asset: &mut ImageAsset, grayscale: bool) -> Result<(), EpubError>;
  pub fn ensure_cover_image(ir: &mut BookIR, font_ttf_bytes: &[u8]) -> Result<(), EpubError>;
  ```
- **Quy tắc từ Blueprint:**
  - Ảnh nội dung: resize giữ nguyên tỷ lệ về tối đa `758 × 1024 px`; nếu là ảnh chụp + `grayscale == true` xuất Grayscale JPEG chất lượng `82%`; nếu là sơ đồ/PNG áp dụng đẩy nhẹ gamma `0.90` và giữ PNG.
  - Ảnh bìa: nếu có sẵn bìa gốc → resize đảm bảo chiều cao `>= 1024 px` (không méo tỷ lệ); nếu `ir.cover.is_none()` → tự vẽ ảnh bìa E-Ink tối giản `758 × 1024` (nền trắng ngà/trắng, khung viền tinh tế, tên sách + tác giả render bằng chính font Static TTF tiếng Việt).
- **Các bước TDD:**
  1. **RED:** Viết 2 test:
     - `optimize_image_downscales_to_savi_bounds`: ảnh 2000×3000 → sau tối ưu có `width <= 758 && height <= 1024`.
     - `auto_cover_generates_1024px_tall_vietnamese_cover`: `ir.cover = None`, tiêu đề `"Tiếng Việt Ế Ắ Ổ"` → sinh `Some(cover)` với `cover.height >= 1024` và `cover.data` giải mã được bằng `image::load_from_memory`.
  2. **GREEN:** Cài đặt resize bằng `image::imageops::FilterType::Lanczos3`, gamma LUT và vẽ chữ bìa bằng `imageproc::drawing::draw_text_mut` + `ab_glyph`.
  3. **VERIFY:** `cargo test -p epubpress-epub media`
- **Commit:** `feat(epub): implement 758x1024 image optimizer and E-Ink auto cover generator`

### Task 3.10: EPUB 3 Packager & Cổng kiểm chuẩn `epubveri`

- **Phụ thuộc:** Task 3.5, 3.6, 3.7, 3.8, 3.9
- **File tạo / sửa:**
  - `crates/epubpress-epub/Cargo.toml` (thêm [epubveri](https://crates.io/crates/epubveri), `uuid`, `chrono`)
  - `crates/epubpress-epub/src/xhtml.rs` (render `cover.xhtml`, `titlepage.xhtml`, `chapter_XX.xhtml`, `endnotes.xhtml` kèm `xml:lang="vi" lang="vi"` và EPUB 3 pop-up footnotes)
  - `crates/epubpress-epub/src/packager.rs`
  - `crates/epubpress-epub/tests/recook_e2e.rs`
- **Interface bắt buộc:**
  ```rust
  pub struct PackageOptions {
      pub theme: ThemeId,
      pub enable_drop_cap: bool,
      pub include_inline_toc_page: bool,
      pub font_files: Vec<(String, Vec<u8>)>, // Đã qua Font Gate 146 dấu
  }
  pub fn package_and_validate_epub(
      ir: &BookIR,
      toc: &[TocEntry],
      opts: &PackageOptions,
      output_path: &std::path::Path,
  ) -> Result<(), EpubError>;
  ```
- **Ràng buộc đóng gói:**
  - File đầu tiên trong ZIP **bắt buộc** là `mimetype` với `CompressionMethod::Stored` (không nén, không extra field), nội dung `"application/epub+zip"`.
  - Thứ tự `spine`: `cover.xhtml` → `titlepage.xhtml` → (tùy chọn `toc_page.xhtml`) → `chapter_01..XX.xhtml` → `endnotes.xhtml` (nếu có chú thích).
  - Gắn đủ `properties="cover-image"` trong `manifest` + `<meta name="cover" content="cover-img"/>`.
  - Sau khi ghi file tạm, chạy kiểm chuẩn bằng `epubveri` — chỉ move sang `output_path` khi pass validation.
- **Các bước TDD:**
  1. **RED:** Viết integration test `e2e_recook_dirty_epub_passes_epubveri` trong `tests/recook_e2e.rs`: chạy toàn bộ pipeline Re-cook (không AI) trên 1 `BookIR` chứa đủ rác CSS, header lặp, đoạn gãy, ảnh rác, dấu kép tiếng Việt, chú thích, bảng biểu → xuất `.epub` → kiểm tra `mimetype` là entry đầu tiên dạng `Stored` và `epubveri` trả về 0 lỗi.
  2. **GREEN:** Hoàn thiện `xhtml.rs` và `packager.rs`.
  3. **VERIFY:** `cargo test -p epubpress-epub`
- **Commit:** `feat(epub): implement EPUB 3 packager with epubveri validation gate`

**Phase 3 Gate:** Chạy thử Re-cook nhanh trên 1 file EPUB bẩn từ PDF và 1 file `.mobi` thật → pass `epubveri`, thời gian < 1 giây/cuốn, chép qua OneDrive mở đọc đẹp trên Boox Savi 6S.

### Task 3.11: Áp `BookEdits` vào pipeline & Bộ nhớ đệm bản Re-cook (`RecookCache`)

- **Phụ thuộc:** Task 1.8, 3.8, 3.10
- **Bối cảnh:** Hiện mỗi lần xem trước app đọc lại sách và chạy Re-cook từ đầu, lúc xuất lại chạy thêm một lần. Reader/Editor cần chuyển chương tức thì và cần một `BookIR` "đã Re-cook" duy nhất làm nền để sửa.
- **File tạo / sửa:**
  - `crates/epubpress-epub/src/recook/cache.rs`
  - `crates/epubpress-epub/src/pipeline.rs` (hàm gộp `prepare_book`)
  - `crates/epubpress-epub/src/toc_builder.rs` (tôn trọng chương đã bị người dùng khóa)
- **Interface bắt buộc:**
  ```rust
  pub struct RecookCache { /* key = (file_hash, hash(RecookRules)) -> Arc<BookIR> */ }
  pub fn prepare_book(
      path: &Path, rules: &RecookRules, edits: &BookEdits, cache: &mut RecookCache,
  ) -> Result<PreparedBook, EpubError>; // ir đã Re-cook + áp sửa, kèm ApplyReport
  ```
- **Thứ tự pipeline cố định:** `ingest` → `run_recook_pipeline` → `apply_edits` (TocOp rồi BlockEdit) → `build_smart_toc_l1_l2` → `package_and_validate_epub`.
- **Quy tắc:**
  - Nếu `BookEdits.toc_ops` không rỗng thì Smart TOC Lớp 2 **không** tự tách/gộp lại chương (đánh dấu `Chapter.user_locked = true`), tránh phá cấu trúc người dùng đã chỉnh.
  - Bộ nhớ đệm tối đa 3 cuốn (LRU); đổi quy tắc chỉ vô hiệu đúng khóa tương ứng, không xóa `BookEdits`.
  - Block đã bị người dùng sửa được gắn cờ `user_edited`, các bước AI sau này (Task 4.6) **bỏ qua** những block này.
- **Các bước TDD:**
  1. **RED:** `prepare_book_applies_edits_after_recook`, `cache_hit_skips_recook`, `rules_change_invalidates_cache_but_keeps_edits`, `smart_toc_respects_user_locked_chapters`, `exported_epub_with_edits_passes_epubveri`.
  2. **GREEN:** Cài đặt cache, `prepare_book`, cờ `user_locked` / `user_edited`.
  3. **VERIFY:** `cargo test -p epubpress-epub pipeline`
- **Commit:** `feat(epub): add RecookCache and prepare_book pipeline applying user edits before TOC/packaging`

---

## Phase 4: FastFlowLM Short-Context AI Engine, AI TOC (Lớp 3A/3B) & Levenshtein Guardrail (`epubpress-ai` — M1.5)

**Mục tiêu Phase:** Xây dựng tầng gọi [FastFlowLM (FLM)](https://rits.shanghai.nyu.edu/ai/fastflowlm-running-llms-on-amd-ryzen-ai-npus-with-ease/) an toàn tuyệt đối cho context ngắn (NPU XDNA 2), chạy tuần tự không timeout, chống AI bịa chữ bằng Levenshtein Guardrail theo từng đoạn `<p>`, và hỗ trợ AI đề xuất mục lục (Lớp 3A & 3B).

### Task 4.1: FastFlowLM OpenAI-Compatible Client (`concurrency = 1`, Stall Watchdog)

- **Phụ thuộc:** Task 1.1
- **File tạo / sửa:**
  - `crates/epubpress-ai/Cargo.toml` (thêm `reqwest = { version = "0.12", features = ["json"] }`, `tokio`, `serde`, `serde_json`, `thiserror`, dev-dep `wiremock`)
  - `crates/epubpress-ai/src/error.rs`
  - `crates/epubpress-ai/src/client.rs`
- **Interface bắt buộc:**
  ```rust
  pub struct FlmClient {
      base_url: String,
      http: reqwest::Client,
      semaphore: std::sync::Arc<tokio::sync::Semaphore>, // Luôn khởi tạo permits = 1
  }
  impl FlmClient {
      pub fn new(base_url: impl Into<String>) -> Self;
      pub async fn list_models(&self) -> Result<Vec<String>, AiError>;
      pub async fn chat_completion(&self, model: &str, system_prompt: &str, user_prompt: &str) -> Result<String, AiError>;
  }
  ```
- **Ràng buộc từ Blueprint:**
  - Luôn gửi tường minh trong **mọi** request: `"temperature": 0.05`, `"top_p": 0.9`, `"stream": false`, và tắt `think` (VD: `"think": false` / `extra_body` tương thích FLM) vì FLM reset cấu hình mặc định ở mỗi request.
  - `concurrency = 1` bằng `Semaphore::new(1)`.
  - Timeout **120 giây** (stall watchdog), tự retry tối đa **2 lần** khi gặp lỗi mạng/timeout/5xx.
- **Các bước TDD:**
  1. **RED:** Dùng `wiremock::MockServer` viết 3 test:
     - `flm_list_models_parses_openai_response`
     - `flm_chat_sends_explicit_params_and_retries_twice_on_503` (assert payload JSON chứa đúng `temperature: 0.05`, `top_p: 0.9`, `stream: false`, `think: false`).
     - `flm_enforces_concurrency_one` (bắn 2 task song song vào mock có delay 100ms, xác nhận request 2 chỉ bắt đầu sau khi request 1 kết thúc).
  2. **GREEN:** Cài đặt `FlmClient`.
  3. **VERIFY:** `cargo test -p epubpress-ai client`
- **Commit:** `feat(ai): implement sequential FastFlowLM OpenAI client with watchdog and retry`

### Task 4.2: Token-Budgeted Micro-Batch Chunker & Sliding Overlap (2–3 câu)

- **Phụ thuộc:** Task 1.1
- **File tạo / sửa:**
  - `crates/epubpress-ai/Cargo.toml` (thêm `text-splitter`)
  - `crates/epubpress-ai/src/chunker.rs`
- **Interface bắt buộc:**
  ```rust
  pub struct TextChunk {
      pub unit_index: u32,
      pub overlap_context: String,          // 2-3 câu cuối cụm trước (chỉ đọc, không sửa)
      pub paragraphs: Vec<(String, String)>, // (p_id, text)
      pub estimated_input_tokens: usize,
  }
  pub fn estimate_vn_tokens(text: &str) -> usize; // Ước lượng an toàn cho tiếng Việt (~1.7 token/từ)
  pub fn build_micro_batches(paragraphs: &[(String, String)], hard_cap_tokens: usize) -> Vec<TextChunk>;
  pub fn extract_last_sentences(text: &str, count: usize) -> String; // Lấy 2-3 câu cuối
  ```
- **Ràng buộc từ Blueprint:** Cắt theo ranh giới đoạn văn `<p>`, mục tiêu **300–450 từ tiếng Việt (~500–750 input tokens)**, **hard cap = 800 input tokens** để tổng input + output luôn dưới 1.800–2.000 tokens. Nếu 1 đoạn đơn lẻ vượt quá 800 tokens, tự cắt mềm bằng `text-splitter` theo ranh giới câu.
- **Các bước TDD:**
  1. **RED:** Viết 2 test:
     - `chunker_never_exceeds_800_token_hard_cap`: đưa 40 đoạn văn tiếng Việt (~6.000 từ) → mọi `TextChunk` đều có `estimated_input_tokens <= 800` và không mất bất kỳ `p_id` nào.
     - `extract_last_sentences_takes_tail_2_to_3_sentences`: kiểm tra lấy đúng 2–3 câu cuối của cụm `N-1` làm `overlap_context` cho cụm `N` (cụm 0 có `overlap_context` rỗng).
  2. **GREEN:** Cài đặt `chunker.rs`.
  3. **VERIFY:** `cargo test -p epubpress-ai chunker`
- **Commit:** `feat(ai): implement token-budgeted micro-batch chunker with sliding sentence overlap`

### Task 4.3: Per-Chunk Protected Terms Filter & Stateless Prompt Builder

- **Phụ thuộc:** Task 4.2
- **File tạo / sửa:**
  - `crates/epubpress-ai/src/protected_terms.rs`
  - `crates/epubpress-ai/src/prompt.rs`
- **Interface bắt buộc:**
  ```rust
  pub fn filter_terms_for_chunk(all_terms: &[String], chunk: &TextChunk) -> Vec<String>;
  pub const PROOFREAD_SYSTEM_PROMPT: &str = "..."; // Cố định, siêu gọn < 120 tokens để tận dụng prefix cache
  pub fn build_proofread_user_prompt(chunk: &TextChunk, active_terms: &[String]) -> String;
  ```
- **Ràng buộc từ Blueprint:** Chỉ tiêm những tên riêng/thuật ngữ **thực sự xuất hiện** trong cụm hiện tại (so khớp không phân biệt hoa/thường theo ranh giới từ) vào mục *"Giữ nguyên, không tự sửa"*. Yêu cầu AI trả về JSON map 1-1 `{"items": [{"p_id": "...", "text": "..."}]}`.
- **Các bước TDD:**
  1. **RED:** Viết test `filter_terms_includes_only_present_terms` (danh sách 50 tên riêng, chỉ có 2 tên xuất hiện trong cụm → chỉ trả về đúng 2 tên đó) và `system_prompt_under_120_tokens`.
  2. **GREEN:** Cài đặt bộ lọc và template prompt cố định.
  3. **VERIFY:** `cargo test -p epubpress-ai protected_terms`
- **Commit:** `feat(ai): add per-chunk protected terms filter and prefix-cached stateless prompt`

### Task 4.4: JSON Mapper & Levenshtein Non-Blocking Guardrail (> 15% = Cờ Vàng)

- **Phụ thuộc:** Task 1.2
- **File tạo / sửa:**
  - `crates/epubpress-ai/Cargo.toml` (thêm `strsim`)
  - `crates/epubpress-ai/src/guardrail.rs`
- **Interface bắt buộc:**
  ```rust
  pub struct ParagraphAudit {
      pub p_id: String,
      pub final_text: String,
      pub ai_suggested_text: Option<String>,
      pub diff_ratio: f64,
      pub needs_review: bool, // true nếu diff_ratio > 0.15 hoặc AI làm mất p_id / JSON gãy
  }
  pub fn evaluate_ai_response(
      original_paragraphs: &[(String, String)],
      raw_ai_output: &str,
      max_diff_ratio: f64, // Mặc định 0.15
  ) -> Vec<ParagraphAudit>;
  ```
- **Ràng buộc từ Blueprint:**
  - Tự bóc markdown code fence (` ```json ... ``` `) nếu model bọc thừa.
  - Chuẩn hóa NFC trước khi so sánh.
  - Đo `diff = 1.0 - strsim::normalized_levenshtein(orig, edited)` trên **từng đoạn `<p>`**.
  - Nếu JSON hỏng hoàn toàn, thiếu `p_id`, hoặc `diff > 0.15` → **giữ nguyên `orig` làm `final_text`**, đặt `needs_review = true`, không trả `Err` làm sập job.
- **Các bước TDD:**
  1. **RED:** Viết 3 test:
     - `guardrail_accepts_minor_typo_fix`: sửa lỗi chính tả nhẹ (`diff <= 0.15`) → `final_text == edited`, `needs_review == false`.
     - `guardrail_flags_hallucination_over_15_percent`: AI viết lại cả câu (`diff > 0.15`) → `final_text == orig`, `needs_review == true`, lưu bản AI vào `ai_suggested_text` để hiển thị tab Diff.
     - `guardrail_falls_back_cleanly_on_broken_json`: raw output bị cắt cụt → tất cả đoạn giữ nguyên `orig` và `needs_review == true`, không panic.
  2. **GREEN:** Cài đặt parser an toàn + `strsim::normalized_levenshtein`.
  3. **VERIFY:** `cargo test -p epubpress-ai guardrail`
- **Commit:** `feat(ai): implement 1-to-1 JSON mapper and non-blocking Levenshtein >15% guardrail`

### Task 4.5: AI TOC Builder Lớp 3A (Lọc tiêu đề không đánh số) & Lớp 3B (Tự chia chương Opt-in)

- **Phụ thuộc:** Task 4.1
- **File tạo / sửa:**
  - `crates/epubpress-ai/src/ai_toc.rs`
- **Interface bắt buộc:**
  ```rust
  pub struct SuggestedChapterBreak {
      pub paragraph_id: String,
      pub suggested_title: String,
      pub level: u8,
  }
  // Lớp 3A: lọc ứng viên < 90 ký tự đứng độc lập không dấu chấm cuối, cắt batch tối đa 40-50 dòng/request
  pub async fn suggest_toc_layer_3a(client: &FlmClient, model: &str, ir: &BookIR) -> Result<Vec<SuggestedChapterBreak>, AiError>;
  // Lớp 3B: cắt theo chuyển cảnh hoặc cụm 3000-5000 từ, trích ~250 từ đầu + ~100 từ cuối/request
  pub async fn suggest_toc_layer_3b(client: &FlmClient, model: &str, ir: &BookIR) -> Result<Vec<SuggestedChapterBreak>, AiError>;
  ```
- **Các bước TDD:**
  1. **RED:** Dùng `wiremock` viết 2 test:
     - `ai_toc_3a_batches_max_50_candidates_per_request`: tạo 110 dòng ứng viên `< 90` ký tự → kiểm tra client gửi đúng 3 request (50 + 50 + 10) và ghép kết quả đúng thứ tự.
     - `ai_toc_3b_sends_only_250_head_and_100_tail_words`: tạo đoạn dài 4.000 từ → kiểm tra prompt gửi đi chỉ chứa tối đa ~350 từ (~500 tokens), không gửi toàn bộ 4.000 từ.
  2. **GREEN:** Cài đặt bộ lọc ứng viên 3A, bộ trích xuất đầu/cuối 3B và gắn kết quả với nhãn đề xuất cho TOC Editor.
  3. **VERIFY:** `cargo test -p epubpress-ai ai_toc`
- **Commit:** `feat(ai): implement Layer 3A and 3B token-budgeted AI TOC suggestions`

### Task 4.6: AI Proofread Orchestrator tích hợp SQLite Checkpoint (Pause / Resume)

- **Phụ thuộc:** Task 1.7, 4.1, 4.2, 4.3, 4.4
- **File tạo / sửa:**
  - `crates/epubpress-ai/src/orchestrator.rs`
  - `crates/epubpress-ai/tests/ai_resume_e2e.rs`
- **Interface bắt buộc:**
  ```rust
  pub async fn run_ai_proofread_with_checkpoint(
      db: &CheckpointDb,
      file_hash: &str,
      ir: &mut BookIR,
      client: &FlmClient,
      model: &str,
      cancel_flag: std::sync::Arc<std::sync::atomic::AtomicBool>,
      on_progress: impl Fn(u32, u32, u32) + Send + Sync, // (done, total, flagged)
  ) -> Result<(), AiError>;
  ```
- **Các bước TDD:**
  1. **RED:** Viết integration test `ai_orchestrator_pauses_and_resumes_from_sqlite` dùng `wiremock` + `CheckpointDb::open_in_memory()`:
     - Tạo sách chia thành 4 cụm. Đặt `cancel_flag = true` ngay sau khi xong cụm 2 → kiểm tra job ở trạng thái `Paused`, SQLite đã lưu 2 unit `Done`.
     - Chạy lại lần 2 với `cancel_flag = false` → kiểm tra MockServer chỉ nhận thêm đúng **2 request** (cụm 3 và 4), không gọi lại cụm 1 và 2; cuối cùng `BookIR` được cập nhật đủ 4 cụm.
  2. **GREEN:** Kết nối Chunker + `init_units` + vòng lặp `get_pending_units` + kiểm tra `cancel_flag` trước mỗi cụm + `save_unit_result` + cập nhật `overlap_context` từ output cụm trước.
  3. **VERIFY:** `cargo test -p epubpress-ai`
- **Commit:** `feat(ai): integrate checkpointed AI proofread orchestrator with pause/resume`

**Phase 4 Gate:** `cargo test -p epubpress-ai` xanh 100%, kiểm chứng đủ token cap, overlap, protected terms, Levenshtein guardrail, AI TOC 3A/3B và resume qua SQLite.

---

## Phase 5: Giao Diện Slint Bento Grid & Điều Phối End-to-End v1 (`app` — M1.6)

**Mục tiêu Phase:** Nối toàn bộ 4 crate v1 lên giao diện Bento Grid 3 phân khu (28% / 44% / 28%) với 4 tab Preview, hoàn thiện MVP v1 sẵn sàng sử dụng hàng ngày.

### Task 5.1: Controller State Bridge & Worker Channel (`app/src/controller.rs`)

- **Phụ thuộc:** Task 0.2, 1.7, 2.7, 3.10, 4.6
- **File tạo / sửa:**
  - `app/Cargo.toml` (thêm `epubpress-core`, `epubpress-ingest`, `epubpress-epub`, `epubpress-ai`, `tokio`, `rfd`)
  - `app/src/controller.rs`
  - `app/src/main.rs`
- **Kiến trúc luồng an toàn:**
  - UI Thread (Slint) chỉ gửi lệnh qua `tokio::sync::mpsc::UnboundedSender<UiCommand>` (`AddFiles`, `StartQueue`, `PauseJob`, `ResumeJob`, `SelectJob`, `ToggleImageExcluded`, `UpdateTocEntry`, `RunAiToc`, `ResolveDiffFlag`, `SavePreset`, `RefreshFlmModels`).
  - Background Tokio Worker xử lý ingest/recook/AI/packager, sau đó đẩy cập nhật về UI qua `slint::invoke_from_event_loop`.
- **Các bước TDD:**
  1. **RED:** Viết unit test `controller_command_channel_handles_add_and_pause` kiểm tra chuyển đổi trạng thái hàng đợi (`Queued` → `Running` → `Paused`) trong state machine không cần mở cửa sổ GUI.
  2. **GREEN:** Tách `QueueState` thuần Rust để dễ test, bọc bởi `AppController`.
  3. **VERIFY:** `cargo test -p app controller`
- **Commit:** `feat(app): implement Tokio-to-Slint state bridge and queue controller`

### Task 5.2: Phân khu 1 — Queue Panel (`app/ui/queue_panel.slint`, Trái 28%)

- **Phụ thuộc:** Task 5.1
- **File tạo / sửa:**
  - `app/ui/queue_panel.slint`
  - `app/ui/app.slint`
- **Thành phần bắt buộc:**
  - Vùng thêm file (nút chọn nhiều file đa định dạng + hướng dẫn kéo-thả).
  - Danh sách hàng đợi hiển thị từng cuốn: tên file, badge định dạng gốc (`EPUB`, `MOBI`, `AZW3`, `DOCX`, `FB2`, `TXT`, `MD`), thanh tiến độ (`done/total`), badge số cờ vàng (`NeedsReview`), trạng thái.
  - Thanh điều khiển: `Chạy`, `Tạm dừng`, `Tiếp tục`, `Xóa khỏi hàng đợi`.
- **Kiểm chứng:** `cargo check -p app` và mở app thử thêm 3 file khác định dạng, bấm chọn từng dòng thấy cập nhật active job.
- **Commit:** `feat(ui): build Queue Panel with format badges, progress bars and controls`

### Task 5.3: Phân khu 2 — Live Preview Panel 4 Tab (`app/ui/preview_panel.slint`, Giữa 44%)

- **Phụ thuộc:** Task 5.2
- **File tạo / sửa:**
  - `app/ui/preview_panel.slint`
  - `app/src/preview_bridge.rs`
- **4 Tab bắt buộc phía trên:**
  1. **Xem trang 3:4 dọc (`758:1024`):** Khung mô phỏng tỷ lệ màn hình Boox Savi 6S hiển thị đoạn trích chương đang chọn theo Theme/Font hiện tại + thanh thử nhanh cụm dấu kép tiếng Việt (`Ế Ắ Ổ ữ ệ ở`).
  2. **Mục lục (TOC Editor):** Danh sách chương tách tự động (hiển thị nhãn `[AI đề xuất]` nếu có), cho phép sửa tên chương, gộp chương với chương trước, và nút bấm **AI đề xuất mục lục** (chọn Lớp 3A hoặc 3B).
  3. **Duyệt Ảnh (Image Gallery):** Lưới thumbnail các ảnh còn lại sau lọc rác, có checkbox để người dùng bỏ tick nhanh ảnh vỡ/cắt mảnh từ PDF cũ.
  4. **Duyệt cờ vàng (Diff):** Danh sách các đoạn `NeedsReview` hiển thị song song Bản gốc vs Bản AI sửa + `% diff`, kèm 2 nút `Giữ bản gốc` / `Dùng bản AI`.
- **Mở rộng:** tab Xem trang và tab Mục lục được nâng cấp bởi Task 5.3a (đọc theo chương), 5.3b (sửa chữ trực tiếp), 5.3c (TOC Editor đầy đủ). Task 5.3 chỉ giữ khung 4 tab.
- **Kiểm chứng:** `cargo test -p app preview_bridge` (test logic sửa/gộp TOC và áp dụng quyết định Diff) + kiểm tra UI đủ 4 tab chuyển mượt.
- **Commit:** `feat(ui): build 4-tab Live Preview Panel (3:4 reader, TOC Editor, Image Gallery, Yellow Diff)`

### Task 5.3a: Chapter Reader — Xem trước theo mục lục (chưa sửa)

- **Phụ thuộc:** Task 3.11, 5.3
- **File tạo / sửa:**
  - `app/ui/chapter_reader.slint`
  - `app/ui/preview_panel.slint`, `app/src/preview_bridge.rs`
- **Yêu cầu:**
  - Tab "Xem trước" có **thanh chọn chương** (dropdown + nút Chương trước / sau) và bấm một mục trong tab Mục lục thì nhảy tới đúng chương đó.
  - Hiển thị **toàn bộ chương** theo trang giấy 758:1024 (cuộn được), công tắc `Sau Re-cook / Gốc` giữ nguyên.
  - Chương dài phải được **ảo hóa** (chỉ dựng các block đang nhìn thấy, tối thiểu theo lô 50 block) để chương nghìn đoạn vẫn mượt.
  - Hỗ trợ block `Heading`, `Paragraph`, `Blockquote`, `Verse`, `List`, `Figure` (ảnh hiện khung giữ chỗ).
- **Kiểm chứng:** test e2e (Slint testing backend) chọn chương thứ 3 trong Mục lục → trang đọc hiện đúng tiêu đề chương 3; chuyển chương < 100 ms với bản đã cache.
- **Commit:** `feat(ui): add chapter-by-chapter reader driven by TOC with virtualized rendering`

### Task 5.3b: Inline Text Editor — Sửa chữ trực tiếp từng đoạn

- **Phụ thuộc:** Task 5.3a, 1.8
- **File tạo / sửa:**
  - `app/ui/editable_block.slint` (ô nhập nhiều dòng **tự vẽ** bằng `TextInput`, không dùng `std-widgets` để tránh lỗi màu theo chế độ tối/sáng của Windows)
  - `app/src/preview_bridge.rs`, `app/src/edit_controller.rs`
- **Yêu cầu:**
  - Nút **Sửa** bật chế độ chỉnh sửa; bấm vào một đoạn hoặc tiêu đề để sửa tại chỗ. `Ctrl+Enter` lưu, `Esc` hủy. `Ctrl+Z` / `Ctrl+Y` hoàn tác / làm lại (`EditHistory`).
  - Menu mỗi đoạn: **Xóa đoạn**, **Chèn đoạn mới phía dưới**, **Tách chương tại đây**.
  - Đoạn đã sửa có chấm nhận diện; nút **Hoàn tác về bản gốc** theo từng đoạn và cho cả sách.
  - Hộp **"Bản sửa không tìm thấy vị trí"** (danh sách `orphaned`) khi đổi quy tắc làm mất neo, cho phép người dùng áp lại thủ công hoặc bỏ.
  - Định dạng in nghiêng / đậm giữ qua markup nhẹ `*...*`, `**...**`.
  - Lưu bản sửa đã commit qua API của Task 1.8 với debounce 500 ms. Ghi bản sửa đang chờ khi đổi sách hoặc đóng ứng dụng.
- **Kiểm chứng:** e2e: sửa 1 đoạn → xuất EPUB chứa đúng chữ mới và pass `epubveri`; đổi quy tắc Re-cook → bản sửa vẫn còn; tắt mở lại app → bản sửa vẫn còn.
- **Commit:** `feat(ui): add inline paragraph editor with undo/redo, delete/insert and orphaned-edit recovery`

### Task 5.3c: TOC Editor đầy đủ — Đổi tên, Gộp, Xóa, Di chuyển, Tách chương

- **Phụ thuộc:** Task 5.3b
- **File tạo / sửa:**
  - `app/ui/preview_panel.slint` (tab Mục lục), `app/src/preview_bridge.rs`
- **Yêu cầu:**
  - Mỗi dòng mục lục có: sửa tên tại chỗ, **Gộp với chương trước**, **Xóa** (nội dung nhập vào chương trước), **Lên / Xuống**, **Tách** (từ Reader: chọn đoạn → "Tách chương tại đây").
  - Cạnh nhãn `[AI đề xuất]` (Task 4.5) vẫn hiện; khi người dùng sửa mục do AI đề xuất thì nhãn đổi thành `Đã sửa` và AI không ghi đè lại.
  - Mọi thao tác đi qua `TocOp` và `EditHistory` (hoàn tác được).
- **Kiểm chứng:** e2e: đổi tên + gộp + tách chương → `nav.xhtml` và `toc.ncx` khớp mục lục mới, không file chương nào > 150 KB.
- **Commit:** `feat(ui): complete TOC editor (rename, merge, delete, move, split) on top of TocOp history`

### Task 5.4: Phân khu 3 — Presets & Output Panel (`app/ui/presets_panel.slint`, Phải 28%)

- **Phụ thuộc:** Task 5.2
- **File tạo / sửa:**
  - `app/ui/presets_panel.slint`
- **Thành phần bắt buộc:**
  - Chọn chế độ xử lý: *Re-cook nhanh (không AI)* / *Re-cook + AI* / *(disabled placeholder cho v2 PDF OCR & v3 Manga)*.
  - Chọn **3 Theme**: *Sách Cổ Điển (Vintage)* / *Editorial NYT* / *Học Thuật*.
  - Chọn Font + nút **Nạp font Windows (`C:\Windows\Fonts\`)** → chạy ngay `audit_ttf_font`, nếu thiếu bất kỳ ký tự nào trong 146 dấu thì hiện thông báo đỏ liệt kê chính xác ký tự thiếu và chặn chọn.
  - Công tắc bật/tắt các Re-cook rules (`strip_legacy_css`, `remove_repeated_headers_footers`, `reflow_hard_line_breaks`, `filter_junk_images`, `enable_drop_cap`, `convert_images_grayscale`) + nút xem log `stripped_artifacts`.
  - Ô nhập/quản lý `Protected Terms` (mỗi dòng 1 thuật ngữ).
  - Chọn Model FastFlowLM (kèm nút làm mới danh sách từ `/v1/models`).
  - Chọn thư mục **OneDrive Output**.
- **Kiểm chứng:** `cargo check -p app` và test nạp 1 font thiếu dấu tiếng Việt trên Windows → hiển thị cảnh báo đỏ đúng ký tự thiếu.
- **Commit:** `feat(ui): build Presets & Output Panel with 146-glyph Windows font picker and FLM selector`

### Task 5.5: Kiểm thử End-to-End v1 MVP & Release Build Audit

- **Phụ thuộc:** Task 5.3c, 5.4
- **File tạo / sửa:**
  - `app/tests/v1_smoke.rs`
- **Kịch bản nghiệm thu bắt buộc:**
  1. Chạy `cargo test --workspace` và `cargo clippy --workspace --all-targets -- -D warnings` → 100% xanh.
  2. Chạy `cargo build --release -p app` → kiểm tra dung lượng `.exe` gọn và RAM rảnh `< 50 MB`.
  3. Test tay: mở 1 sách, vào chương 5 trong Mục lục, sửa 1 đoạn + đổi tên 1 chương + gộp 2 chương, đổi Theme, tắt mở lại app → bản sửa còn nguyên → xuất EPUB pass `epubveri` và đúng nội dung đã sửa.
  4. Test tay E2E trên máy thật: nạp 1 EPUB bẩn từ PDF + bật **Re-cook + AI** với FastFlowLM đang chạy → đợi chạy được 30% thì tắt ngang app → mở lại app → bấm **Tiếp tục** → xác nhận chạy tiếp từ đúng cụm dừng, duyệt 1 cờ vàng, xuất file `.epub` thẳng vào thư mục OneDrive, mở đọc trên **Boox Savi 6S**.
- **Commit:** `chore(release): verify v1 MVP end-to-end pipeline and release build`

**Phase 5 Gate (Chốt phát hành v1 MVP):** Ứng dụng chạy ổn định end-to-end, resume không mất tiến độ, xuất EPUB chuẩn `epubveri` vào OneDrive.

---

## Phase 6 (v2): NPU OCR Cho PDF & Tài Liệu Học Thuật (`epubpress-pdf` — M2.1 → M2.4)

**Mục tiêu Phase:** Mở rộng đọc PDF (cả Digital 1 cột lẫn Scan / Paper học thuật 2 cột nhiều bảng/công thức) bằng [pdfium-render](https://crates.io/crates/pdfium-render) + FastFlowLM Vision, lưu checkpoint từng trang vào SQLite và đổ vào `BookIR` để tái sử dụng toàn bộ pipeline v1.

### Task 6.1: Tạo crate `epubpress-pdf` & Auto-extract `pdfium.dll`

- **Phụ thuộc:** Phase 5 hoàn tất
- **File tạo / sửa:**
  - `Cargo.toml` (thêm `crates/epubpress-pdf` vào `members`)
  - `crates/epubpress-pdf/Cargo.toml` (`pdfium-render = { version = "0.9", features = ["image_025"] }`, `epubpress-core`)
  - `crates/epubpress-pdf/assets/pdfium.dll` (bản Windows x64)
  - `crates/epubpress-pdf/src/loader.rs`
- **Interface bắt buộc:**
  ```rust
  pub fn ensure_pdfium_extracted(target_dir: &std::path::Path) -> Result<std::path::PathBuf, PdfError>;
  pub fn bind_pdfium(bin_dir: &std::path::Path) -> Result<pdfium_render::prelude::Pdfium, PdfError>;
  ```
- **Các bước TDD:**
  1. **RED:** Viết test `pdfium_extracts_once_and_binds_runtime`: giải nén ra `tempfile::tempdir()`, gọi lần 2 không ghi đè nếu khớp SHA-256, gọi `bind_pdfium` thành công.
  2. **GREEN:** Nhúng bằng `include_bytes!("../assets/pdfium.dll")`, ghi ra `%LOCALAPPDATA%\EpubPress\bin\pdfium.dll` và bind qua `Pdfium::bind_to_library`.
  3. **VERIFY:** `cargo test -p epubpress-pdf loader`
- **Commit:** `feat(pdf): add epubpress-pdf crate with auto-extracted pdfium.dll runtime binding`

### Task 6.2: Phân luồng Digital vs Scan & Rasterizer 220 DPI (Cạnh dài ≤ 1.600 px)

- **Phụ thuộc:** Task 6.1
- **File tạo / sửa:**
  - `crates/epubpress-pdf/src/classifier.rs`
  - `crates/epubpress-pdf/src/rasterizer.rs`
- **Interface bắt buộc:**
  ```rust
  pub enum PdfPageMode { DigitalText(String), NeedsVlmOcr }
  pub fn classify_page(page: &PdfPage, force_vlm_ocr: bool) -> PdfPageMode;
  pub fn rasterize_page_for_vlm(page: &PdfPage, dpi: u16, max_long_edge: u32) -> Result<Vec<u8>, PdfError>; // PNG/JPEG grayscale, dpi=220, max_long_edge=1600
  ```
- **Quy tắc từ Blueprint:**
  - Nếu `force_vlm_ocr == true` (người dùng bật nút *"Ép VLM OCR (2 cột / Học thuật)"*) hoặc trang có `< 40` ký tự text layer → trả `NeedsVlmOcr`.
  - Rasterize ở 220 DPI, chuyển Grayscale, ép cạnh dài tối đa `<= 1.600 px` để khống chế số lượng vision tokens.
- **Các bước TDD:**
  1. **RED:** Viết test `rasterizer_caps_long_edge_at_1600px_grayscale` và `classifier_honors_force_vlm_flag`.
  2. **GREEN:** Cài đặt `classifier.rs` và `rasterizer.rs`.
  3. **VERIFY:** `cargo test -p epubpress-pdf`
- **Commit:** `feat(pdf): implement digital-vs-scan classifier and 220 DPI 1600px-capped rasterizer`

### Task 6.3: VLM OCR Worker + Bounded Channel (`capacity = 4`) + SQLite Page Checkpoint

- **Phụ thuộc:** Task 4.1, 6.2
- **File tạo / sửa:**
  - `crates/epubpress-ai/src/client.rs` (thêm hàm `vision_ocr_page(&self, model: &str, image_base64: &str) -> Result<String, AiError>`)
  - `crates/epubpress-pdf/src/ocr_worker.rs`
- **Ràng buộc từ Blueprint:**
  - Producer (PDFium rasterizer) đẩy ảnh vào `tokio::sync::mpsc::channel(4)` để không phình RAM.
  - Consumer gọi FastFlowLM (`minicpm-ocr`, `Qwen-VL`, `Gemma-3` vision) với `concurrency = 1`, **1 trang = 1 request stateless**, lưu Markdown trả về vào `unit_checkpoints` (`unit_type = 'pdf_page'`).
- **Các bước TDD:**
  1. **RED:** Dùng `wiremock` test `ocr_worker_checkpoints_each_page_and_resumes`: PDF 3 trang, dừng sau trang 1, chạy lại chỉ OCR trang 2 và 3.
  2. **GREEN:** Cài đặt pipeline producer/consumer và nối `units_repo`.
  3. **VERIFY:** `cargo test -p epubpress-pdf ocr_worker`
- **Commit:** `feat(pdf): implement bounded-channel VLM OCR worker with SQLite page checkpointing`

### Task 6.4: Cross-Page Paragraph Stitcher & Đổ PDF Markdown vào `BookIR` + Nối UI

- **Phụ thuộc:** Task 2.2, 6.3
- **File tạo / sửa:**
  - `crates/epubpress-pdf/src/stitcher.rs`
  - `app/ui/presets_panel.slint` (bật chế độ *PDF OCR* + checkbox *"Ép VLM OCR (2 cột / Học thuật)"*)
  - `app/src/controller.rs`
- **Interface bắt buộc:**
  ```rust
  pub fn stitch_pages_markdown(page_markdowns: &[String]) -> String;
  pub fn pdf_pages_to_book_ir(title: &str, page_markdowns: &[String]) -> Result<BookIR, PdfError>;
  ```
- **Các bước TDD:**
  1. **RED:** Viết test `stitcher_merges_sentence_broken_across_page_boundary`: trang 1 kết thúc bằng `"Quá trình chuyển đổi số giúp doanh nghiệp"` và trang 2 bắt đầu bằng `"tối ưu hóa chi phí vận hành."` → nối mượt thành 1 câu, sau đó parse qua `pulldown-cmark` giữ nguyên bảng biểu và chạy `normalize_all_nfc()`.
  2. **GREEN:** Cài đặt `stitcher.rs` và mở khóa chế độ PDF OCR trên UI.
  3. **VERIFY:** `cargo test --workspace`
- **Commit:** `feat(pdf): stitch cross-page paragraphs into BookIR and enable PDF OCR in UI`

**Phase 6 Gate (Chốt v2):** Chuyển đổi thành công 1 Digital PDF và 1 Scan/2-cột PDF học thuật sang EPUB 3 sạch, có resume theo từng trang.

---

## Phase 7 (v3): Tối Ưu Truyện Tranh Manga/Comic & LAN/OPDS Transfer (`epubpress-manga` + `epubpress-lan` — M3.1 → M3.3)

**Mục tiêu Phase:** Xử lý truyện tranh siêu nhanh đa luồng tối ưu cho màn E-Ink `758×1024`, và bật mini server LAN/OPDS 1.2 để Boox Savi 6S (không có camera) tải sách qua Wi-Fi bằng 1 bookmark cố định.

### Task 7.1: Tạo crate `epubpress-manga`, Reader đa nguồn & Tách trang đôi (RTL/LTR)

- **Phụ thuộc:** Phase 5 hoàn tất
- **File tạo / sửa:**
  - `Cargo.toml` (thêm `crates/epubpress-manga`)
  - `crates/epubpress-manga/Cargo.toml` (`image = "0.25"`, `rayon`, `zip`, `epubpress-core`)
  - `crates/epubpress-manga/src/split.rs`
- **Interface bắt buộc:**
  ```rust
  pub enum ReadingDirection { Rtl, Ltr } // Manga Nhật = Rtl, Comic Tây = Ltr
  pub fn split_double_spread(img: image::DynamicImage, dir: ReadingDirection) -> Vec<image::DynamicImage>;
  ```
- **Quy tắc:** Khi `width > height * 1.15`, tự cắt đôi theo chiều dọc; nếu `Rtl` trả về `[nửa_phải, nửa_trái]`, nếu `Ltr` trả về `[nửa_trái, nửa_phải]`.
- **Các bước TDD:**
  1. **RED:** Viết test `split_double_spread_respects_rtl_and_ltr`: tạo ảnh 1600×1000 nửa trái tô màu đen, nửa phải tô màu trắng → `Rtl` trả ảnh đầu màu trắng, ảnh sau màu đen; `Ltr` ngược lại. Ảnh dọc 758×1024 giữ nguyên 1 ảnh.
  2. **GREEN:** Cài đặt `crop_imm` trong `split.rs`.
  3. **VERIFY:** `cargo test -p epubpress-manga split`
- **Commit:** `feat(manga): implement double-spread RTL/LTR page splitter`

### Task 7.2: Pipeline xử lý ảnh Manga đa luồng (`rayon`: Auto-Crop, `758×1024`, 16-Level Grayscale, Gamma)

- **Phụ thuộc:** Task 7.1
- **File tạo / sửa:**
  - `crates/epubpress-manga/src/processor.rs`
- **Interface bắt buộc:**
  ```rust
  pub struct MangaOptions {
      pub direction: ReadingDirection,
      pub auto_crop_margins: bool,
      pub gamma: f32,           // Mặc định 0.88 (trong khoảng 0.85..=0.90)
      pub target_width: u32,    // 758
      pub target_height: u32,   // 1024
  }
  pub fn process_manga_page(img: &image::DynamicImage, opts: &MangaOptions) -> image::GrayImage;
  pub fn quantize_16_levels(gray: &mut image::GrayImage);
  ```
- **Các bước TDD:**
  1. **RED:** Viết 3 test:
     - `auto_crop_removes_white_borders`: ảnh 1000×1200 có viền trắng 100px xung quanh hộp đen → sau crop kích thước khớp hộp đen.
     - `quantize_16_levels_produces_at_most_16_unique_luma_values`: kiểm tra toàn bộ pixel chỉ rơi vào tập 16 mức xám (`0, 17, 34, ..., 255`).
     - `process_manga_page_fits_758x1024`: kiểm tra kích thước đầu ra `<= 758 × 1024`.
  2. **GREEN:** Cài đặt `processor.rs` và xử lý song song danh sách trang bằng `rayon::prelude::*`.
  3. **VERIFY:** `cargo test -p epubpress-manga processor`
- **Commit:** `feat(manga): implement rayon parallel auto-crop, 758x1024 resize, gamma and 16-level grayscale`

### Task 7.3: Đóng gói `.cbz` / Fixed-Layout EPUB & Live Image Preview trên Slint

- **Phụ thuộc:** Task 7.2
- **File tạo / sửa:**
  - `crates/epubpress-manga/src/packager.rs`
  - `app/ui/preview_panel.slint` (hiển thị ảnh Manga trước/sau trực tiếp trên khung 3:4)
  - `app/ui/presets_panel.slint` (bật chế độ *Manga* + chọn RTL/LTR, thanh gamma)
- **Interface bắt buộc:**
  ```rust
  pub fn pack_cbz(pages: &[Vec<u8>], output_path: &std::path::Path) -> Result<(), MangaError>;
  pub fn pack_fixed_layout_epub(title: &str, dir: ReadingDirection, pages: &[Vec<u8>], output_path: &std::path::Path) -> Result<(), MangaError>;
  ```
- **Các bước TDD:**
  1. **RED:** Viết test `pack_cbz_and_fixed_layout_epub_reduces_size`: tạo 4 trang màu 2000×2800 giả lập → chạy pipeline xuất `.cbz` và Fixed-Layout EPUB (`rendition:layout = pre-paginated`, `page-progression-direction="rtl"`), kiểm tra file hợp lệ và dung lượng giảm mạnh.
  2. **GREEN:** Cài đặt `packager.rs` và nối preview trước/sau lên Slint UI.
  3. **VERIFY:** `cargo test -p epubpress-manga`
- **Commit:** `feat(manga): add CBZ and Fixed-Layout EPUB packager with Slint before/after preview`

### Task 7.4: LAN / OPDS 1.2 Mini Server (`axum`, cổng `:8787`) & Công tắc UI

- **Phụ thuộc:** Phase 5 hoàn tất
- **File tạo / sửa:**
  - `Cargo.toml` (thêm `crates/epubpress-lan`)
  - `crates/epubpress-lan/Cargo.toml` (`axum = "0.8"`, `tokio`, `local-ip-address`, `quick-xml`, `qrcode`)
  - `crates/epubpress-lan/src/server.rs`
  - `crates/epubpress-lan/src/opds.rs`
  - `app/ui/presets_panel.slint` (công tắc bật/tắt LAN/OPDS Server + hiển thị URL `http://<LAN-IP>:8787/opds` + QR phụ cho điện thoại)
- **Endpoints bắt buộc:**
  - `GET /` → Trang HTML tối giản độ tương phản cao dành riêng cho trình duyệt E-Ink (nền trắng, chữ đen lớn, nút tải trực tiếp không cần JavaScript).
  - `GET /opds` → Feed **OPDS 1.2 Atom XML** (`application/atom+xml;profile=opds-catalog;kind=acquisition`) liệt kê các file `.epub`/`.cbz` trong thư mục xuất để KOReader/NeoReader trên Boox Savi 6S bookmark 1 lần dùng mãi mãi.
  - `GET /download/{filename}` → Stream file an toàn (chặn path traversal `..`).
- **Các bước TDD:**
  1. **RED:** Viết 3 test với `axum::Router` + `tower::ServiceExt::oneshot`:
     - `lan_root_returns_high_contrast_eink_html` (HTTP 200, chứa danh sách link tải).
     - `lan_opds_returns_valid_atom_xml_feed` (HTTP 200, `Content-Type` chứa `application/atom+xml`, XML có `<feed>` và `<entry>` khớp file trong thư mục).
     - `lan_download_blocks_path_traversal` (`GET /download/..%2Fsecret.txt` trả `400` hoặc `404`).
  2. **GREEN:** Cài đặt `opds.rs`, `server.rs` (hỗ trợ graceful shutdown khi người dùng tắt công tắc trên UI) và gắn vào Presets Panel.
  3. **VERIFY:** `cargo test -p epubpress-lan` và `cargo test --workspace`
- **Commit:** `feat(lan): implement Axum LAN E-Ink web page and OPDS 1.2 catalog server`

**Phase 7 Gate (Chốt v3 hoàn chỉnh):** Toàn bộ 7 crate + `app` pass `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, Manga giảm 60–75% dung lượng và Boox Savi 6S tải được sách qua bookmark `http://<LAN-IP>:8787/opds`.
