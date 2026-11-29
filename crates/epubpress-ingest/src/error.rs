use thiserror::Error;

#[derive(Debug, Error)]
pub enum IngestError {
    #[error("File được bảo vệ bởi DRM, không thể chuyển đổi")]
    DrmProtected,

    #[error("Phát hiện bảng mã tiếng Việt cũ ({0}), vui lòng chuyển sang Unicode UTF-8 trước")]
    LegacyEncodingDetected(String),

    #[error("Định dạng không hỗ trợ: {0}")]
    UnsupportedFormat(String),

    #[error("Lỗi đọc file: {0}")]
    Io(#[from] std::io::Error),

    #[error("Lỗi giải nén lưu trữ ZIP: {0}")]
    Zip(#[from] zip::result::ZipError),

    #[error("Lỗi phân tích cấu trúc: {0}")]
    Parse(String),
}
