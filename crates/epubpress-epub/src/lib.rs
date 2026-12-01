pub mod error;
pub mod font_gate;
pub mod media;
pub mod packager;
pub mod pipeline;
pub mod recook;
pub mod theme;
pub mod toc_builder;
pub mod typogrify;
pub mod xhtml;

pub use error::EpubError;
pub use font_gate::{audit_ttf_font, FontAuditResult, VIETNAMESE_146_CHARS};
pub use media::{ensure_cover_image, optimize_content_image};
pub use packager::{
    package_and_validate_epub, run_epubveri, validate_epub_archive, PackageOptions,
};
pub use pipeline::{prepare_book, prepare_export, PreparedBook, RecookCache};
pub use recook::run_recook_pipeline;
pub use theme::build_stylesheet;
pub use toc_builder::{build_smart_toc_l1_l2, render_nav_xhtml, render_toc_ncx, TocEntry};
pub use typogrify::{apply_typogrify, typogrify_text};
