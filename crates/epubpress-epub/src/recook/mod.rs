pub mod artifacts;
pub mod image_filter;
pub mod reflow;
pub mod strip;

use epubpress_core::{BookIR, RecookRules};

use crate::typogrify::apply_typogrify;

pub struct RecookReport {
    pub artifacts_removed: usize,
    pub paragraphs_merged: usize,
    pub junk_images: image_filter::ImageFilterReport,
}

pub fn run_recook_pipeline(ir: &mut BookIR, rules: &RecookRules) -> RecookReport {
    ir.normalize_all_nfc();
    if rules.strip_legacy_css {
        strip::apply_nuclear_strip(ir);
    }
    let artifacts_removed = if rules.remove_repeated_headers_footers {
        artifacts::strip_repeated_headers_and_page_numbers(ir)
    } else {
        0
    };
    let paragraphs_merged = if rules.reflow_hard_line_breaks {
        reflow::reflow_hard_line_breaks(ir)
    } else {
        0
    };
    let junk_images = if rules.filter_junk_images {
        image_filter::filter_junk_images(ir)
    } else {
        image_filter::ImageFilterReport::default()
    };
    apply_typogrify(ir);
    ir.normalize_all_nfc();

    RecookReport {
        artifacts_removed,
        paragraphs_merged,
        junk_images,
    }
}
