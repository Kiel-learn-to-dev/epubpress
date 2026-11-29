# Danh mục Font Static TTF tiếng Việt (Task 0.3 & 0.4)

Chỉ dùng **Static TTF** (Medium 500 + Bold 700, mỗi kiểu có bản Italic). **Cấm Variable Font**
(NeoReader trên Android 11 dựng sai dấu tiếng Việt). Mỗi thư mục có đủ 4 file:
`Medium.ttf`, `MediumItalic.ttf`, `Bold.ttf`, `BoldItalic.ttf` và `OFL.txt` (giấy phép gốc).

Sinh file thử: `cargo run -p epubpress-epub --example gen_font_test` → `vietnamese_font_test.epub`
(không commit; mỗi họ font 1 trang, nhúng đủ 4 TTF, hiển thị 4 kiểu nét + bảng 146 dấu).

## Danh mục

| Thư mục | Vai trò đề xuất | Nguồn | Cách tạo static |
| :--- | :--- | :--- | :--- |
| `crimson-pro/` | Theme 1 Vintage (thân bài + tiêu đề) | `google/fonts` `ofl/crimsonpro` | Instance từ Variable (`wght`=500/700) |
| `eb-garamond/` | Theme 1 Vintage (dự phòng) | `google/fonts` `ofl/ebgaramond` | Instance từ Variable (`wght`=500/700) |
| `playfair-display/` | Theme 2 Editorial NYT (tiêu đề) | `google/fonts` `ofl/playfairdisplay` | Instance từ Variable; **đổi tên family thành "Playfair Static"** (Reserved Font Name) |
| `newsreader/` | Theme 2 Editorial NYT (thân bài) | `google/fonts` `ofl/newsreader` | Instance (`wght`=500/700, `opsz`=18 mặc định) |
| `source-serif-4/` | Theme 3 Học Thuật (thân bài) | `google/fonts` `ofl/sourceserif4` | Instance (`wght`=500/700, `opsz`=20 mặc định) |
| `literata/` | Ứng viên thân bài (tối ưu đọc màn hình) | `google/fonts` `ofl/literata` | Instance (`wght`=500/700, `opsz`=12 mặc định) |
| `be-vietnam-pro/` | Chú thích / Bảng biểu (sans) | `google/fonts` `ofl/bevietnampro` | Static gốc, không chỉnh sửa |

- **Giấy phép:** SIL Open Font License 1.1 cho cả 7 họ (xem `OFL.txt` trong từng thư mục).
- **Phiên bản nguồn:** `google/fonts` commit `5026800714d07231937d92eb4cceabf06e05d74e` (tải 2026-11-29).
- **Instance tự tạo:** 6 họ trừ Be Vietnam Pro chỉ phát hành dạng Variable trên Google Fonts, nên được ghim
  trục bằng `fontTools.varLib.instancer` (fonttools 4.69.1) thành Static TTF thật (đã kiểm tra không còn bảng `fvar`).
  Newsreader và Literata giữ nguyên tên nội bộ gốc (ví dụ "Newsreader 16pt") do không cập nhật được tên từ bảng STAT;
  chỉ ảnh hưởng nhãn nội bộ, không ảnh hưởng hiển thị vì CSS đặt `font-family` riêng.

## Kiểm kê tự động (2026-11-29)

- 28/28 file Static TTF, 0 file Variable (không có bảng `fvar`).
- 28/28 file đạt cổng `audit_ttf_font` — đủ 146 nguyên âm có dấu thường & hoa.

## Quyết định 3 bộ font cho 3 Theme

**TẠM THỜI — chưa test mắt thật trên Boox Savi 6S (chưa có thiết bị).** Bộ dưới đây chỉ là đề xuất
dựa trên đặc tính font; cần xác nhận hoặc đổi sau khi mở `vietnamese_font_test.epub` trên máy thật
(độ sắc nét dấu kép và độ đậm ở 212 PPI).

| Theme | Thân bài | Tiêu đề | Chú thích / Bảng |
| :--- | :--- | :--- | :--- |
| Vintage | Crimson Pro (dự phòng: EB Garamond) | Crimson Pro | Be Vietnam Pro |
| Editorial NYT | Newsreader | Playfair Static | Be Vietnam Pro |
| Học Thuật | Source Serif 4 | Source Serif 4 | Be Vietnam Pro |

Trạng thái: [ ] Đã test trên Boox Savi 6S — [ ] Đã chốt bộ cuối cùng.
