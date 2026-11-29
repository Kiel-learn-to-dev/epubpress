# EpubPress — Full Rust + Slint Workspace (v1 + v2 + v3)

Ứng dụng desktop thuần Rust + Slint tối ưu sách điện tử chuẩn xuất bản cho **Boox Savi 6S** (6 inch, E-Ink Carta 1200, `758 × 1024`, 212 PPI) chạy trên Windows 11 (**ASUS Zenbook 14 OLED**, NPU XDNA 2 với FastFlowLM).

## Cấu trúc Workspace (7 crates + 1 binary app)

- `crates/epubpress-core`: `BookIR`, Unicode NFC bắt buộc, streaming SHA-256, `BookPreset` JSON config, SQLite WAL `CheckpointDb` (`jobs` + `unit_checkpoints`).
- `crates/epubpress-ingest`: Bộ đọc đa định dạng (`TXT`, `MD`, `EPUB`, `DOCX`, `FB2`, `MOBI/PRC`), phát hiện DRM và cảnh báo bảng mã cũ `TCVN3`/`VNI`.
- `crates/epubpress-epub`: Bộ Re-cook EPUB bẩn (Nuclear Strip, dọn Header/Footer/Số trang, Reflow ngắt dòng cứng, lọc ảnh rác), Typogrify, cổng kiểm tra 146 dấu tiếng Việt (`ttf-parser`), 3 Theme CSS chuẩn Kindle/Standard Ebooks, Smart TOC Lớp 1–2, tối ưu ảnh `758×1024`, tự sinh ảnh bìa, đóng gói EPUB 3 + kiểm chuẩn cấu trúc.
- `crates/epubpress-ai`: Client FastFlowLM (`concurrency = 1`, timeout 120s, retry 2 lần, explicit params, tắt `think`), micro-batch chunker hard-cap 800 tokens + sliding overlap 2–3 câu, Per-Chunk Protected Terms, Levenshtein Guardrail > 15% (`NeedsReview`), AI TOC Lớp 3A & 3B, Orchestrator tích hợp SQLite resume.
- `crates/epubpress-pdf`: Phân luồng Digital vs Scan + cờ ép VLM OCR, VLM OCR Worker (`mpsc(4)` + SQLite page checkpoint), Cross-Page Paragraph Stitcher sang `BookIR`, loader `pdfium.dll`.
- `crates/epubpress-manga`: Tách trang đôi RTL/LTR, pipeline `rayon` đa luồng (auto-crop viền trắng, resize `758×1024`, gamma `0.85–0.90`, 16-level grayscale), đóng gói `.cbz` & Fixed-Layout EPUB.
- `crates/epubpress-lan`: Mini server `axum` (`:8787`) phục vụ trang web E-Ink tương phản cao (`GET /`), feed OPDS 1.2 XML (`GET /opds`) và tải file an toàn (`GET /download/{filename}`).
- `app`: Giao diện Slint Bento Grid 3 phân khu (28% / 44% / 28%) với 4 tab Preview + Tokio worker controller.

## Lệnh chạy & kiểm thử trên Windows 11

```powershell
# Chạy toàn bộ unit test & mock integration test
cargo test --workspace

# Kiểm tra clippy & format
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --check

# Sinh file test 146 dấu tiếng Việt cho Boox Savi 6S (sau khi chép Static TTF vào app/assets/fonts/)
cargo run -p epubpress-epub --example gen_font_test

# Build bản release tối ưu RAM (< 50 MB)
cargo build --release -p epubpress
.\target\release\epubpress.exe
```
