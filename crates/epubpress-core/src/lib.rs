pub mod book_ir;
pub mod checkpoint;
pub mod config;
pub mod edits;
pub mod error;
pub mod hasher;
pub mod text_utils;
pub mod unicode;

pub use book_ir::{Block, BookIR, BookMetadata, Chapter, Footnote, ImageAsset};
pub use checkpoint::{CheckpointDb, JobRecord, JobStatus, UnitCheckpoint, UnitStatus, UnitType};
pub use config::{
    load_config_or_default, save_config, BookPreset, FontSelection, PipelineMode, RecookRules,
    ThemeId,
};
pub use edits::{
    apply_edits, block_fingerprint, html_plain_text, html_to_markup, is_suspected_line_break,
    markup_to_html, suspected_line_breaks, ApplyReport,
    BlockAnchor, BlockEdit, BlockOrigin, BookEdits, ChapterKey, EditHistory, LineBreakDecision,
    TocOp,
};
pub use error::CoreError;
pub use hasher::{compute_bytes_sha256, compute_file_sha256};
pub use text_utils::{ends_with_sentence_punct, escape_xml, strip_html_tags};
pub use unicode::normalize_nfc;

#[cfg(test)]
mod tests {
    #[test]
    fn workspace_compiles() {
        assert_eq!(2 + 2, 4);
    }
}
