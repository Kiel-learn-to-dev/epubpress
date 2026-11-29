use std::fs;
use std::path::{Path, PathBuf};

use crate::error::PdfError;

/// Đảm bảo thư mục `%LOCALAPPDATA%\EpubPress\bin\pdfium.dll` tồn tại.
/// Khi bạn có file `pdfium.dll` (Windows x64), đặt vào thư mục `bin_dir` (hoặc nhúng bằng `include_bytes!`).
pub fn ensure_pdfium_library_path(bin_dir: &Path) -> Result<PathBuf, PdfError> {
    fs::create_dir_all(bin_dir)?;
    let dll_path = bin_dir.join("pdfium.dll");
    if dll_path.exists() {
        Ok(dll_path)
    } else {
        Err(PdfError::MissingPdfium(dll_path.display().to_string()))
    }
}
