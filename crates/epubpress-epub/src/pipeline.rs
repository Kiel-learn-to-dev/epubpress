use std::collections::VecDeque;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

use epubpress_core::{
    apply_edits, compute_file_sha256, ApplyReport, BookEdits, BookIR, Chapter, RecookRules,
};
use epubpress_ingest::ingest_file;

use crate::error::EpubError;
use crate::recook::{run_recook_pipeline, RecookReport};
use crate::toc_builder::{split_single_chapter, TocEntry};
use crate::xhtml::render_chapter_xhtml;

const CACHE_CAPACITY: usize = 3;
const MAX_CHAPTER_BYTES: usize = 140 * 1024;

struct CacheEntry {
    file_hash: String,
    rules: RecookRules,
    original: Arc<BookIR>,
    baseline: Arc<BookIR>,
    recook_report: Arc<RecookReport>,
}

/// Keeps the three most recently used source and Re-cook snapshots.
#[derive(Default)]
pub struct RecookCache {
    entries: VecDeque<CacheEntry>,
    recook_runs: usize,
}

impl RecookCache {
    fn get(&mut self, file_hash: &str, rules: &RecookRules) -> Option<CacheEntry> {
        let index = self
            .entries
            .iter()
            .position(|entry| entry.file_hash == file_hash && entry.rules == *rules)?;
        let entry = self.entries.remove(index)?;
        let result = CacheEntry {
            file_hash: entry.file_hash.clone(),
            rules: entry.rules.clone(),
            original: Arc::clone(&entry.original),
            baseline: Arc::clone(&entry.baseline),
            recook_report: Arc::clone(&entry.recook_report),
        };
        self.entries.push_front(entry);
        Some(result)
    }

    fn insert(&mut self, entry: CacheEntry) {
        self.entries.push_front(entry);
        while self.entries.len() > CACHE_CAPACITY {
            self.entries.pop_back();
        }
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.entries.len()
    }
}

/// A source snapshot, its Re-cook baseline, and the current editable overlay.
pub struct PreparedBook {
    pub file_hash: String,
    pub original: Arc<BookIR>,
    pub baseline: Arc<BookIR>,
    pub book: BookIR,
    pub toc: Vec<TocEntry>,
    pub apply_report: ApplyReport,
    pub recook_report: Arc<RecookReport>,
    pub edits: BookEdits,
}

impl PreparedBook {
    /// Rebuild the visible book from the cached baseline and a new edit snapshot.
    pub fn apply_edits(&mut self, edits: &BookEdits) {
        self.book = (*self.baseline).clone();
        let safe_edits = if edits.file_hash.is_empty() || edits.file_hash == self.file_hash {
            edits.clone()
        } else {
            BookEdits {
                file_hash: self.file_hash.clone(),
                ..Default::default()
            }
        };
        self.apply_report = apply_edits(&mut self.book, &safe_edits);
        self.toc = chapter_toc(&self.book);
        self.edits = safe_edits;
    }
}

/// Ingest and Re-cook a book once per source hash and rules combination, then apply edits.
pub fn prepare_book(
    path: &Path,
    rules: &RecookRules,
    edits: &BookEdits,
    cache: &mut RecookCache,
) -> Result<PreparedBook, EpubError> {
    let file_hash =
        compute_file_sha256(path).map_err(|error| EpubError::Core(error.to_string()))?;
    let cached = if edits.file_hash.is_empty() || edits.file_hash == file_hash {
        cache.get(&file_hash, rules)
    } else {
        None
    };

    let entry = match cached {
        Some(entry) => entry,
        None => {
            let (_, mut original) =
                ingest_file(path).map_err(|error| EpubError::Ingest(error.to_string()))?;
            original.normalize_all_nfc();
            let original = Arc::new(original);
            let mut baseline = (*original).clone();
            let report = run_recook_pipeline(&mut baseline, rules);
            let entry = CacheEntry {
                file_hash: file_hash.clone(),
                rules: rules.clone(),
                original,
                baseline: Arc::new(baseline),
                recook_report: Arc::new(report),
            };
            cache.recook_runs += 1;
            cache.insert(entry);
            cache
                .get(&file_hash, rules)
                .expect("just inserted cache entry")
        }
    };

    let mut book = (*entry.baseline).clone();
    let mut applied_edits = edits.clone();
    if !applied_edits.file_hash.is_empty() && applied_edits.file_hash != file_hash {
        applied_edits = BookEdits {
            file_hash: file_hash.clone(),
            ..Default::default()
        };
    } else {
        applied_edits.file_hash = file_hash.clone();
    }
    let apply_report = apply_edits(&mut book, &applied_edits);
    let toc = chapter_toc(&book);
    Ok(PreparedBook {
        file_hash,
        original: entry.original,
        baseline: entry.baseline,
        book,
        toc,
        apply_report,
        recook_report: entry.recook_report,
        edits: applied_edits,
    })
}

/// Shape a cloned editor snapshot for EPUB export.
///
/// The exported TOC always lists the same chapters the editor shows. Size
/// splitting only creates extra XHTML files and never adds TOC entries, so a
/// text edit cannot change the table of contents. Automatic detection of
/// chapters inside a single-chapter book runs only while the user has not
/// edited the TOC.
pub fn prepare_export(prepared: &PreparedBook) -> Result<(BookIR, Vec<TocEntry>), EpubError> {
    let mut book = prepared.book.clone();
    if prepared.edits.toc_ops.is_empty() {
        split_single_chapter(&mut book);
    }
    split_for_export(&mut book)
}

fn split_for_export(book: &mut BookIR) -> Result<(BookIR, Vec<TocEntry>), EpubError> {
    let mut export_book = book.clone();
    let lang = if book.metadata.language.is_empty() {
        "vi"
    } else {
        &book.metadata.language
    };
    let footnote_ids = book
        .footnotes
        .iter()
        .map(|footnote| footnote.id.clone())
        .collect::<HashSet<_>>();
    let asset_hrefs = book
        .assets
        .iter()
        .map(|asset| {
            let extension = if asset.media_type == "image/png" {
                "png"
            } else {
                "jpg"
            };
            (asset.id.clone(), format!("images/{}.{extension}", asset.id))
        })
        .collect::<HashMap<_, _>>();
    let mut physical_chapters = Vec::new();
    let mut toc = Vec::new();
    let mut reserved_ids = book
        .chapters
        .iter()
        .map(|chapter| chapter.id.clone())
        .collect::<HashSet<_>>();

    for logical_chapter in &book.chapters {
        let first_physical_index = physical_chapters.len() + 1;
        toc.push(TocEntry {
            id: logical_chapter.id.clone(),
            title: logical_chapter.title.clone(),
            href: format!("chapter_{first_physical_index:02}.xhtml"),
            level: 1,
            ai_suggested: false,
        });

        let mut blocks = Vec::new();
        let mut continuation = 1usize;
        for block in &logical_chapter.blocks {
            blocks.push(block.clone());
            let candidate = Chapter {
                id: logical_chapter.id.clone(),
                title: logical_chapter.title.clone(),
                blocks: blocks.clone(),
            };
            let candidate_bytes =
                render_chapter_xhtml(&candidate, lang, &asset_hrefs, &footnote_ids).len();
            if candidate_bytes <= MAX_CHAPTER_BYTES {
                continue;
            }

            blocks.pop();
            if blocks.is_empty() {
                return Err(EpubError::ChapterTooLarge {
                    chapter_id: logical_chapter.id.clone(),
                    bytes: render_chapter_xhtml(&candidate, lang, &asset_hrefs, &footnote_ids)
                        .len(),
                });
            }

            physical_chapters.push(Chapter {
                id: physical_chapter_id(&logical_chapter.id, continuation, &mut reserved_ids),
                title: logical_chapter.title.clone(),
                blocks: std::mem::take(&mut blocks),
            });
            continuation += 1;
            blocks.push(block.clone());
            let single_block = Chapter {
                id: logical_chapter.id.clone(),
                title: logical_chapter.title.clone(),
                blocks: blocks.clone(),
            };
            let single_bytes =
                render_chapter_xhtml(&single_block, lang, &asset_hrefs, &footnote_ids).len();
            if single_bytes > MAX_CHAPTER_BYTES {
                return Err(EpubError::ChapterTooLarge {
                    chapter_id: logical_chapter.id.clone(),
                    bytes: single_bytes,
                });
            }
        }
        if !blocks.is_empty() {
            physical_chapters.push(Chapter {
                id: if continuation == 1 {
                    logical_chapter.id.clone()
                } else {
                    physical_chapter_id(&logical_chapter.id, continuation, &mut reserved_ids)
                },
                title: logical_chapter.title.clone(),
                blocks,
            });
        } else if continuation == 1 {
            physical_chapters.push(Chapter {
                id: logical_chapter.id.clone(),
                title: logical_chapter.title.clone(),
                blocks: Vec::new(),
            });
        }
    }

    export_book.chapters = physical_chapters;
    Ok((export_book, toc))
}

fn physical_chapter_id(
    logical_id: &str,
    continuation: usize,
    reserved_ids: &mut HashSet<String>,
) -> String {
    let base = format!("{logical_id}-continuation-{continuation}");
    let mut candidate = base.clone();
    let mut suffix = 2usize;
    while !reserved_ids.insert(candidate.clone()) {
        candidate = format!("{base}-{suffix}");
        suffix += 1;
    }
    candidate
}

fn chapter_toc(book: &BookIR) -> Vec<TocEntry> {
    book.chapters
        .iter()
        .enumerate()
        .map(|(index, chapter)| TocEntry {
            id: chapter.id.clone(),
            title: chapter.title.clone(),
            href: format!("chapter_{:02}.xhtml", index + 1),
            level: 1,
            ai_suggested: false,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::io::Read;

    use epubpress_core::{
        block_fingerprint, Block, BlockAnchor, BlockEdit, BookEdits, RecookRules, ThemeId,
    };
    use tempfile::tempdir;

    use crate::packager::{package_and_validate_epub, run_epubveri, PackageOptions};

    use super::*;

    #[test]
    fn export_toc_matches_chapters_even_when_a_chapter_is_size_split() {
        let para = |i: usize| Block::Paragraph {
            id: format!("p{i}"),
            html_inline: "chữ ".repeat(2_000),
        };
        let mut book = BookIR {
            chapters: vec![
                Chapter {
                    id: "ch_01".into(),
                    title: "Chương 1".into(),
                    blocks: (0..40).map(para).collect(),
                },
                Chapter {
                    id: "ch_02".into(),
                    title: "Chương 2".into(),
                    blocks: vec![para(99)],
                },
            ],
            ..Default::default()
        };
        let (export, toc) = split_for_export(&mut book).expect("export");
        let titles: Vec<_> = toc.iter().map(|entry| entry.title.as_str()).collect();
        assert_eq!(titles, ["Chương 1", "Chương 2"]);
        assert!(export.chapters.len() > 2, "large chapter should become several files");
    }

    fn sample_book(path: &Path) {
        fs::write(
            path,
            "Chapter One\n\nAn old sentence for editing.\n\nAnother paragraph.",
        )
        .expect("write sample book");
    }

    #[test]
    fn prepare_book_applies_edits_to_cached_recook_baseline_and_reuses_cache() {
        let dir = tempdir().expect("tempdir");
        let path = dir.path().join("sample.txt");
        sample_book(&path);
        let mut cache = RecookCache::default();
        let empty = BookEdits::default();
        let first = prepare_book(&path, &RecookRules::default(), &empty, &mut cache)
            .expect("first prepare");
        assert_eq!(cache.recook_runs, 1);

        let target = first
            .baseline
            .chapters
            .iter()
            .enumerate()
            .find_map(|(chapter_index, chapter)| {
                chapter
                    .blocks
                    .iter()
                    .enumerate()
                    .find_map(|(block_index, block)| {
                        matches!(block, Block::Paragraph { .. }).then_some(BlockAnchor {
                            chapter_ordinal: chapter_index,
                            block_ordinal: block_index,
                            fingerprint: block_fingerprint(block),
                        })
                    })
            })
            .expect("paragraph anchor");
        let edits = BookEdits {
            file_hash: first.file_hash.clone(),
            block_edits: vec![BlockEdit::Replace {
                anchor: target,
                new_markup: "Edited sentence.".into(),
            }],
            ..Default::default()
        };
        let second = prepare_book(&path, &RecookRules::default(), &edits, &mut cache)
            .expect("cached prepare with edit");
        assert_eq!(cache.recook_runs, 1);
        assert_eq!(second.apply_report.applied, 1);
        assert!(second.book.chapters.iter().flat_map(|c| &c.blocks).any(|b| {
            matches!(b, Block::Paragraph { html_inline, .. } if html_inline == "Edited sentence.")
        }));
    }

    #[test]
    fn changed_rules_recook_and_editor_edits_survive() {
        let dir = tempdir().expect("tempdir");
        let path = dir.path().join("sample.txt");
        sample_book(&path);
        let mut cache = RecookCache::default();
        let first = prepare_book(
            &path,
            &RecookRules::default(),
            &BookEdits::default(),
            &mut cache,
        )
        .expect("first prepare");
        let rules = RecookRules {
            strip_legacy_css: false,
            ..Default::default()
        };
        let second = prepare_book(&path, &rules, &first.edits, &mut cache)
            .expect("prepare after rules change");
        assert_eq!(cache.recook_runs, 2);
        assert_eq!(second.edits.file_hash, first.file_hash);
    }

    #[test]
    fn cache_is_lru_bounded_to_three_source_and_rules_pairs() {
        let dir = tempdir().expect("tempdir");
        let mut cache = RecookCache::default();
        let rules = RecookRules::default();
        for index in 0..4 {
            let path = dir.path().join(format!("{index}.txt"));
            fs::write(&path, format!("Unique title {index}\n\nSome text.")).expect("write text");
            prepare_book(&path, &rules, &BookEdits::default(), &mut cache).expect("prepare");
        }
        assert_eq!(cache.len(), CACHE_CAPACITY);
        assert_eq!(cache.recook_runs, 4);
    }

    #[test]
    fn user_toc_operations_keep_chapter_boundaries_in_export() {
        let mut baseline = BookIR {
            chapters: vec![
                epubpress_core::Chapter {
                    id: "chapter_a".into(),
                    title: "First".into(),
                    blocks: vec![Block::Paragraph {
                        id: "p_1".into(),
                        html_inline: "First text.".into(),
                    }],
                },
                epubpress_core::Chapter {
                    id: "chapter_b".into(),
                    title: "Second".into(),
                    blocks: vec![Block::Paragraph {
                        id: "p_2".into(),
                        html_inline: "Second text.".into(),
                    }],
                },
            ],
            ..Default::default()
        };
        let edits = BookEdits {
            file_hash: "hash".into(),
            toc_ops: vec![epubpress_core::TocOp::Rename {
                chapter_key: "chapter_b".into(),
                title: "Renamed".into(),
            }],
            ..Default::default()
        };
        let apply_report = apply_edits(&mut baseline, &edits);
        assert_eq!(apply_report.applied, 1);
        let prepared = PreparedBook {
            file_hash: "hash".into(),
            original: Arc::new(BookIR::default()),
            baseline: Arc::new(BookIR::default()),
            book: baseline,
            toc: Vec::new(),
            apply_report,
            recook_report: Arc::new(run_recook_pipeline(
                &mut BookIR::default(),
                &RecookRules::default(),
            )),
            edits,
        };
        let (export, toc) = prepare_export(&prepared).expect("prepare export");
        assert_eq!(export.chapters.len(), 2);
        assert_eq!(export.chapters[1].id, "chapter_b");
        assert_eq!(toc[1].title, "Renamed");
    }

    #[test]
    fn exported_book_with_text_edits_passes_epubveri() {
        let dir = tempdir().expect("tempdir");
        let path = dir.path().join("sample.txt");
        sample_book(&path);
        let mut cache = RecookCache::default();
        let mut prepared = prepare_book(
            &path,
            &RecookRules::default(),
            &BookEdits::default(),
            &mut cache,
        )
        .expect("prepare");
        let anchor = prepared
            .baseline
            .chapters
            .iter()
            .enumerate()
            .find_map(|(chapter_index, chapter)| {
                chapter
                    .blocks
                    .iter()
                    .enumerate()
                    .find_map(|(block_index, block)| {
                        matches!(block, Block::Paragraph { .. }).then_some(BlockAnchor {
                            chapter_ordinal: chapter_index,
                            block_ordinal: block_index,
                            fingerprint: block_fingerprint(block),
                        })
                    })
            })
            .expect("paragraph anchor");
        let edits = BookEdits {
            file_hash: prepared.file_hash.clone(),
            block_edits: vec![BlockEdit::Replace {
                anchor,
                new_markup: "Edited EPUB paragraph.".into(),
            }],
            ..Default::default()
        };
        prepared.apply_edits(&edits);
        let (book, toc) = prepare_export(&prepared).expect("prepare export");
        let output = dir.path().join("edited.epub");
        package_and_validate_epub(
            &book,
            &toc,
            &PackageOptions {
                theme: ThemeId::Vintage,
                enable_drop_cap: false,
                include_inline_toc_page: false,
                font_files: Vec::new(),
            },
            &output,
        )
        .expect("package edited EPUB");
        run_epubveri(&output).expect("epubveri");
    }

    #[test]
    fn manual_toc_keeps_logical_nav_and_splits_physical_chapters_below_150_kib() {
        let long_chapter = epubpress_core::Chapter {
            id: "manual-long".into(),
            title: "Edited Long Chapter".into(),
            blocks: (0..50)
                .map(|index| Block::Paragraph {
                    id: format!("p-{index}"),
                    html_inline: format!("{index} {}", "A".repeat(3500)),
                })
                .collect(),
        };
        let second_chapter = epubpress_core::Chapter {
            id: "manual-next".into(),
            title: "Edited Next Chapter".into(),
            blocks: vec![Block::Paragraph {
                id: "next".into(),
                html_inline: "The next chapter starts here.".into(),
            }],
        };
        let edits = BookEdits {
            file_hash: "manual-book-hash".into(),
            toc_ops: vec![epubpress_core::TocOp::Rename {
                chapter_key: "manual-long".into(),
                title: "Edited Long Chapter".into(),
            }],
            ..Default::default()
        };
        let mut book = BookIR {
            metadata: epubpress_core::BookMetadata {
                title: "Manual TOC".into(),
                ..Default::default()
            },
            chapters: vec![long_chapter, second_chapter],
            ..Default::default()
        };
        let apply_report = apply_edits(&mut book, &edits);
        let prepared = PreparedBook {
            file_hash: edits.file_hash.clone(),
            original: Arc::new(BookIR::default()),
            baseline: Arc::new(book.clone()),
            toc: chapter_toc(&book),
            book,
            apply_report,
            recook_report: Arc::new(run_recook_pipeline(
                &mut BookIR::default(),
                &RecookRules::default(),
            )),
            edits,
        };
        let (book, toc) = prepare_export(&prepared).expect("split manual export");
        assert_eq!(
            book.chapters.len(),
            3,
            "long chapter split into two XHTML files"
        );
        assert_eq!(
            toc.len(),
            2,
            "continuation file stays out of the logical TOC"
        );
        assert_eq!(toc[0].title, "Edited Long Chapter");
        assert_eq!(toc[0].href, "chapter_01.xhtml");
        assert_eq!(toc[1].title, "Edited Next Chapter");
        assert_eq!(toc[1].href, "chapter_03.xhtml");

        let dir = tempdir().expect("tempdir");
        let output = dir.path().join("manual.epub");
        package_and_validate_epub(
            &book,
            &toc,
            &PackageOptions {
                theme: ThemeId::Vintage,
                enable_drop_cap: false,
                include_inline_toc_page: false,
                font_files: Vec::new(),
            },
            &output,
        )
        .expect("package");
        run_epubveri(&output).expect("epubveri");

        let mut archive =
            zip::ZipArchive::new(fs::File::open(output).expect("open EPUB")).expect("read EPUB");
        let mut physical_chapter_count = 0;
        for index in 0..archive.len() {
            let file = archive.by_index(index).expect("ZIP entry");
            if file.name().starts_with("OEBPS/chapter_") && file.name().ends_with(".xhtml") {
                physical_chapter_count += 1;
                assert!(file.size() <= 150 * 1024, "{} exceeds 150 KiB", file.name());
            }
        }
        assert_eq!(physical_chapter_count, 3);

        let mut nav = String::new();
        archive
            .by_name("OEBPS/nav.xhtml")
            .expect("nav")
            .read_to_string(&mut nav)
            .expect("read nav");
        let mut ncx = String::new();
        archive
            .by_name("OEBPS/toc.ncx")
            .expect("NCX")
            .read_to_string(&mut ncx)
            .expect("read NCX");
        for contents in [&nav, &ncx] {
            assert!(contents.contains("Edited Long Chapter"));
            assert!(contents.contains("Edited Next Chapter"));
            assert!(contents.contains("chapter_01.xhtml"));
            assert!(contents.contains("chapter_03.xhtml"));
            assert!(!contents.contains("continuation"));
        }
    }
}
