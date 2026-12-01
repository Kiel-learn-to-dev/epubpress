use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::book_ir::{Block, BookIR, Chapter};
use crate::hasher::compute_bytes_sha256;
use crate::text_utils::ends_with_sentence_punct;
use crate::unicode::normalize_nfc;

mod markup;
pub use markup::{html_plain_text, html_to_markup, markup_to_html};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlockAnchor {
    pub chapter_ordinal: usize,
    pub block_ordinal: usize,
    pub fingerprint: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum BlockEdit {
    Replace {
        anchor: BlockAnchor,
        new_markup: String,
    },
    Delete {
        anchor: BlockAnchor,
    },
    InsertAfter {
        anchor: BlockAnchor,
        new_markup: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineBreakDecision {
    pub previous: BlockAnchor,
    pub next: BlockAnchor,
    pub join: bool,
}

/// The ID of a chapter in the Re-cook snapshot.
pub type ChapterKey = String;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TocOp {
    Rename {
        chapter_key: ChapterKey,
        title: String,
    },
    MergeWithPrevious {
        chapter_key: ChapterKey,
    },
    Delete {
        chapter_key: ChapterKey,
    },
    Move {
        chapter_key: ChapterKey,
        to_index: usize,
    },
    SplitAt {
        anchor: BlockAnchor,
        new_title: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct BookEdits {
    pub file_hash: String,
    pub toc_ops: Vec<TocOp>,
    pub block_edits: Vec<BlockEdit>,
    #[serde(default)]
    pub line_break_decisions: Vec<LineBreakDecision>,
}

/// Maps a displayed block back to the original Re-cook snapshot or its insertion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BlockOrigin {
    Base { chapter: usize, block: usize },
    Inserted { edit_index: usize },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ApplyReport {
    pub applied: usize,
    pub orphaned_toc_ops: Vec<TocOp>,
    pub orphaned_block_edits: Vec<BlockEdit>,
    pub orphaned_toc_indices: Vec<usize>,
    pub orphaned_block_indices: Vec<usize>,
    pub block_origins: Vec<Vec<BlockOrigin>>,
    pub replacements: Vec<(BlockOrigin, usize)>,
    pub joined_origins: Vec<(BlockOrigin, BlockOrigin)>,
}

#[derive(Debug, Clone)]
pub struct EditHistory {
    states: Vec<BookEdits>,
    cursor: usize,
}

impl EditHistory {
    const MAX_UNDO_STEPS: usize = 200;

    pub fn new(initial: BookEdits) -> Self {
        Self {
            states: vec![initial],
            cursor: 0,
        }
    }
    pub fn current(&self) -> &BookEdits {
        &self.states[self.cursor]
    }
    pub fn can_undo(&self) -> bool {
        self.cursor > 0
    }
    pub fn can_redo(&self) -> bool {
        self.cursor + 1 < self.states.len()
    }
    pub fn commit(&mut self, edits: BookEdits) {
        self.states.truncate(self.cursor + 1);
        self.states.push(edits);
        if self.states.len() > Self::MAX_UNDO_STEPS + 1 {
            self.states.remove(0);
        }
        self.cursor = self.states.len() - 1;
    }
    pub fn undo(&mut self) -> Option<&BookEdits> {
        if !self.can_undo() {
            None
        } else {
            self.cursor -= 1;
            Some(self.current())
        }
    }
    pub fn redo(&mut self) -> Option<&BookEdits> {
        if !self.can_redo() {
            None
        } else {
            self.cursor += 1;
            Some(self.current())
        }
    }
}

pub fn block_fingerprint(block: &Block) -> String {
    let text = match block {
        Block::Heading { text, .. } => text.clone(),
        Block::Paragraph { html_inline, .. } => html_plain_text(html_inline),
        Block::Blockquote { paragraphs } => paragraphs
            .iter()
            .map(|text| html_plain_text(text))
            .collect::<Vec<_>>()
            .join(" "),
        Block::Verse { lines } => lines.join(" "),
        Block::List { items, .. } => items
            .iter()
            .map(|text| html_plain_text(text))
            .collect::<Vec<_>>()
            .join(" "),
        Block::Table { headers, rows } => headers
            .iter()
            .chain(rows.iter().flatten())
            .cloned()
            .collect::<Vec<_>>()
            .join(" "),
        Block::Figure { caption, alt, .. } => {
            format!("{} {}", alt, caption.as_deref().unwrap_or_default())
        }
        Block::SceneBreak => String::new(),
    };
    let normalized = normalize_nfc(&text.split_whitespace().collect::<Vec<_>>().join(" "));
    compute_bytes_sha256(normalized.as_bytes())
}

fn locate_block(book: &BookIR, anchor: &BlockAnchor) -> Option<(usize, usize)> {
    let chapter = book.chapters.get(anchor.chapter_ordinal)?;
    let mut matches = chapter
        .blocks
        .iter()
        .enumerate()
        .filter(|(_, b)| block_fingerprint(b) == anchor.fingerprint)
        .map(|(block, _)| block);
    let first = matches.next()?;
    let block = match matches.next() {
        None => first,
        Some(second) => std::iter::once(first)
            .chain(std::iter::once(second))
            .chain(matches)
            .find(|&block| block == anchor.block_ordinal)?,
    };
    Some((anchor.chapter_ordinal, block))
}

fn block_id(block: &Block) -> Option<&str> {
    match block {
        Block::Heading { id, .. } | Block::Paragraph { id, .. } => Some(id),
        _ => None,
    }
}

fn replace_text_block(block: &mut Block, markup: &str) -> bool {
    let html = markup_to_html(&normalize_nfc(markup));
    match block {
        Block::Paragraph { html_inline, .. } => *html_inline = html,
        Block::Heading { text, .. } => *text = html_plain_text(&html),
        _ => return false,
    }
    true
}

type BlockPosition = (usize, usize);

fn current_position(
    positions: &[Vec<BlockOrigin>],
    target: BlockPosition,
) -> Option<BlockPosition> {
    let origin = BlockOrigin::Base {
        chapter: target.0,
        block: target.1,
    };
    positions.iter().enumerate().find_map(|(chapter, blocks)| {
        blocks
            .iter()
            .position(|block| *block == origin)
            .map(|block| (chapter, block))
    })
}

fn reserve_id(ids: &mut HashSet<String>, base: String) -> String {
    if ids.insert(base.clone()) {
        return base;
    }
    for suffix in 2.. {
        let candidate = format!("{base}-{suffix}");
        if ids.insert(candidate.clone()) {
            return candidate;
        }
    }
    unreachable!("all suffixes are in use")
}

/// Apply TOC operations before block operations. Block edits are anchored to the
/// input snapshot, so moving a chapter or deleting a block cannot retarget an edit.
pub fn apply_edits(book: &mut BookIR, edits: &BookEdits) -> ApplyReport {
    let mut report = ApplyReport::default();
    let mut positions: Vec<Vec<_>> = book
        .chapters
        .iter()
        .enumerate()
        .map(|(chapter, value)| {
            (0..value.blocks.len())
                .map(|block| BlockOrigin::Base { chapter, block })
                .collect()
        })
        .collect();
    let mut ids: HashSet<_> = book
        .chapters
        .iter()
        .flat_map(|chapter| {
            std::iter::once(chapter.id.clone()).chain(
                chapter
                    .blocks
                    .iter()
                    .filter_map(block_id)
                    .map(str::to_owned),
            )
        })
        .chain(book.footnotes.iter().map(|note| note.id.clone()))
        .collect();

    let block_targets: Vec<_> = edits
        .block_edits
        .iter()
        .map(|edit| {
            let anchor = match edit {
                BlockEdit::Replace { anchor, .. }
                | BlockEdit::Delete { anchor }
                | BlockEdit::InsertAfter { anchor, .. } => anchor,
            };
            locate_block(book, anchor)
        })
        .collect();
    let mut line_break_targets: Vec<_> = edits
        .line_break_decisions
        .iter()
        .enumerate()
        .map(|(index, decision)| {
            (index,
                locate_block(book, &decision.previous),
                locate_block(book, &decision.next),
            )
        })
        .collect();
    line_break_targets.sort_by_key(|(_, previous, _)| {
        std::cmp::Reverse(previous.unwrap_or((0, 0)))
    });
    let split_targets: Vec<_> = edits
        .toc_ops
        .iter()
        .map(|op| match op {
            TocOp::SplitAt { anchor, .. } => locate_block(book, anchor),
            _ => None,
        })
        .collect();

    for (index, (op, target)) in edits.toc_ops.iter().zip(split_targets).enumerate() {
        if apply_toc_op(book, &mut positions, &mut ids, op, target) {
            report.applied += 1;
        } else {
            report.orphaned_toc_ops.push(op.clone());
            report.orphaned_toc_indices.push(index);
        }
    }

    for (index, (edit, target)) in edits.block_edits.iter().zip(block_targets).enumerate() {
        let Some((chapter, block)) = target.and_then(|target| current_position(&positions, target))
        else {
            report.orphaned_block_edits.push(edit.clone());
            report.orphaned_block_indices.push(index);
            continue;
        };

        let blocks = &mut book.chapters[chapter].blocks;
        match edit {
            BlockEdit::Replace { new_markup, .. } => {
                if !replace_text_block(&mut blocks[block], new_markup) {
                    report.orphaned_block_edits.push(edit.clone());
                    report.orphaned_block_indices.push(index);
                    continue;
                }
                report.replacements.push((positions[chapter][block], index));
            }
            BlockEdit::Delete { .. } => {
                blocks.remove(block);
                positions[chapter].remove(block);
            }
            BlockEdit::InsertAfter { new_markup, .. } => {
                let (original_chapter, original_block) = target.expect("resolved original block");
                let id = reserve_id(
                    &mut ids,
                    format!("edit-{original_chapter}-{original_block}"),
                );
                blocks.insert(
                    block + 1,
                    Block::Paragraph {
                        id,
                        html_inline: markup_to_html(&normalize_nfc(new_markup)),
                    },
                );
                positions[chapter].insert(block + 1, BlockOrigin::Inserted { edit_index: index });
            }
        }

        report.applied += 1;
    }

    for (decision_index, previous_target, next_target) in line_break_targets {
        let decision = &edits.line_break_decisions[decision_index];
        if !decision.join {
            continue;
        }
        let (Some(previous_target), Some(next_target)) = (previous_target, next_target) else {
            continue;
        };
        let (Some((chapter, previous)), Some((next_chapter, next))) = (
            current_position(&positions, previous_target),
            current_position(&positions, next_target),
        ) else {
            continue;
        };
        if chapter != next_chapter || next != previous + 1 {
            continue;
        }
        let Some(Block::Paragraph { html_inline: next_html, .. }) =
            book.chapters[chapter].blocks.get(next)
        else {
            continue;
        };
        let next_html = next_html.clone();
        let Some(Block::Paragraph { html_inline: previous_html, .. }) =
            book.chapters[chapter].blocks.get_mut(previous)
        else {
            continue;
        };
        if !previous_html.chars().last().is_some_and(char::is_whitespace) {
            previous_html.push(' ');
        }
        previous_html.push_str(next_html.trim_start());
        let previous_origin = positions[chapter][previous];
        let next_origin = positions[chapter][next];
        report.joined_origins.push((next_origin, previous_origin));
        book.chapters[chapter].blocks.remove(next);
        positions[chapter].remove(next);
        report.applied += 1;
    }
    report.block_origins = positions;
    report
}

/// Return adjacent paragraph boundaries that look like PDF line wraps.
pub fn suspected_line_breaks(book: &BookIR) -> Vec<(BlockAnchor, BlockAnchor)> {
    let mut candidates = Vec::new();
    for (chapter_ordinal, chapter) in book.chapters.iter().enumerate() {
        for (block_ordinal, pair) in chapter.blocks.windows(2).enumerate() {
            if !is_suspected_line_break(&pair[0], &pair[1]) {
                continue;
            }
            let previous_block = &chapter.blocks[block_ordinal];
            let next_block = &chapter.blocks[block_ordinal + 1];
            candidates.push((
                BlockAnchor { chapter_ordinal, block_ordinal, fingerprint: block_fingerprint(previous_block) },
                BlockAnchor { chapter_ordinal, block_ordinal: block_ordinal + 1, fingerprint: block_fingerprint(next_block) },
            ));
        }
    }
    candidates
}

pub fn is_suspected_line_break(previous: &Block, next: &Block) -> bool {
    let (Block::Paragraph { html_inline: previous, .. }, Block::Paragraph { html_inline: next, .. }) =
        (previous, next)
    else {
        return false;
    };
    let previous_text = html_plain_text(previous);
    if ends_with_sentence_punct(&previous_text) {
        return false;
    }
    let next_text = html_plain_text(next);
    let Some(previous_word) = previous_text.split_whitespace().last() else {
        return false;
    };
    let Some(next_word) = next_text.split_whitespace().next() else {
        return false;
    };
    let all_lowercase = |word: &str| {
        let mut saw_letter = false;
        for character in word.chars().filter(|character| character.is_alphabetic()) {
            saw_letter = true;
            if !character.is_lowercase() {
                return false;
            }
        }
        saw_letter
    };
    all_lowercase(previous_word) && all_lowercase(next_word)
}

fn apply_toc_op(
    book: &mut BookIR,
    positions: &mut Vec<Vec<BlockOrigin>>,
    ids: &mut HashSet<String>,
    op: &TocOp,
    split_target: Option<BlockPosition>,
) -> bool {
    let key = match op {
        TocOp::Rename { chapter_key, .. }
        | TocOp::Move { chapter_key, .. }
        | TocOp::MergeWithPrevious { chapter_key }
        | TocOp::Delete { chapter_key } => chapter_key,
        TocOp::SplitAt { new_title, .. } => {
            let Some((chapter, block)) =
                split_target.and_then(|target| current_position(positions, target))
            else {
                return false;
            };
            if block + 1 == book.chapters[chapter].blocks.len() {
                return false;
            }
            let new_blocks = book.chapters[chapter].blocks.split_off(block + 1);
            let new_positions = positions[chapter].split_off(block + 1);
            let id = reserve_id(
                ids,
                format!("{}-split-{}", book.chapters[chapter].id, block + 1),
            );
            book.chapters.insert(
                chapter + 1,
                Chapter {
                    id,
                    title: normalize_nfc(new_title),
                    blocks: new_blocks,
                },
            );
            positions.insert(chapter + 1, new_positions);
            return true;
        }
    };

    let mut matching_chapters = book
        .chapters
        .iter()
        .enumerate()
        .filter(|(_, chapter)| &chapter.id == key);
    let Some((chapter, _)) = matching_chapters.next() else {
        return false;
    };
    if matching_chapters.next().is_some() {
        return false;
    }
    match op {
        TocOp::Rename { title, .. } => book.chapters[chapter].title = normalize_nfc(title),
        TocOp::Move { to_index, .. } if *to_index < book.chapters.len() => {
            let moved = book.chapters.remove(chapter);
            book.chapters.insert(*to_index, moved);
            let moved_positions = positions.remove(chapter);
            positions.insert(*to_index, moved_positions);
        }
        TocOp::MergeWithPrevious { .. } | TocOp::Delete { .. } if chapter > 0 => {
            let removed = book.chapters.remove(chapter);
            book.chapters[chapter - 1].blocks.extend(removed.blocks);
            let removed_positions = positions.remove(chapter);
            positions[chapter - 1].extend(removed_positions);
        }
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::book_ir::{BookMetadata, Chapter};
    fn book(blocks: Vec<Block>) -> BookIR {
        BookIR {
            metadata: BookMetadata::default(),
            chapters: vec![Chapter {
                id: "c1".into(),
                title: "One".into(),
                blocks,
            }],
            ..Default::default()
        }
    }
    fn p(id: &str, text: &str) -> Block {
        Block::Paragraph {
            id: id.into(),
            html_inline: text.into(),
        }
    }
    #[test]
    fn edits_roundtrip_markup_preserves_italic_bold() {
        assert_eq!(
            markup_to_html("*lean* **bold** <sup>1</sup>"),
            "<em>lean</em> <strong>bold</strong> <sup>1</sup>"
        );
        let rendered = "<em>nghiêng</em> <strong>đậm</strong> <sub>2</sub>";
        assert_eq!(markup_to_html(&html_to_markup(rendered)), rendered);
        assert_eq!(
            markup_to_html("<script>alert(1)</script>"),
            "&lt;script&gt;alert(1)&lt;/script&gt;"
        );
    }

    #[test]
    fn suspects_lowercase_boundary_but_skips_sentence_end_and_capitalized_next_word() {
        let book = book(vec![
            p("one", "<em>hôm nay</em> trời"),
            p("two", "đẹp và mát"),
            p("three", "Ngày mai."),
            p("four", "trời nắng."),
            p("five", "sáng sớm"),
            p("six", "Nắng lên."),
            p("seven", "nước Việt"),
            p("eight", "nam."),
        ]);
        let candidates = suspected_line_breaks(&book);
        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].0.block_ordinal, 0);
        assert_eq!(candidates[0].1.block_ordinal, 1);
    }

    #[test]
    fn reviewed_line_break_joins_keep_inline_markup_and_support_chains() {
        let mut book = book(vec![
            p("one", "<em>hôm nay</em> trời"),
            p("two", "đẹp và"),
            p("three", "mát mẻ."),
        ]);
        let candidates = suspected_line_breaks(&book);
        assert_eq!(candidates.len(), 2);
        let edits = BookEdits {
            line_break_decisions: candidates
                .into_iter()
                .map(|(previous, next)| LineBreakDecision { previous, next, join: true })
                .collect(),
            ..Default::default()
        };
        let report = apply_edits(&mut book, &edits);
        assert_eq!(report.applied, 2);
        assert_eq!(
            report.joined_origins,
            vec![
                (BlockOrigin::Base { chapter: 0, block: 2 }, BlockOrigin::Base { chapter: 0, block: 1 }),
                (BlockOrigin::Base { chapter: 0, block: 1 }, BlockOrigin::Base { chapter: 0, block: 0 }),
            ]
        );
        assert_eq!(book.chapters[0].blocks.len(), 1);
        assert!(matches!(
            &book.chapters[0].blocks[0],
            Block::Paragraph { html_inline, .. }
                if html_inline == "<em>hôm nay</em> trời đẹp và mát mẻ."
        ));
    }
    #[test]
    fn anchor_survives_reflow_by_fingerprint() {
        let mut b = book(vec![p("old", "<em>Keep me</em>"), p("x", "other")]);
        let a = BlockAnchor {
            chapter_ordinal: 0,
            block_ordinal: 1,
            fingerprint: block_fingerprint(&p("new", "Keep me")),
        };
        let report = apply_edits(
            &mut b,
            &BookEdits {
                file_hash: String::new(),
                toc_ops: vec![],
                block_edits: vec![BlockEdit::Replace {
                    anchor: a,
                    new_markup: "**saved**".into(),
                }],
                line_break_decisions: vec![],
            },
        );
        assert_eq!(report.applied, 1);
        assert!(
            matches!(&b.chapters[0].blocks[0], Block::Paragraph { html_inline, .. } if html_inline == "<strong>saved</strong>")
        );
    }
    #[test]
    fn orphaned_edit_is_reported_not_dropped() {
        let a = BlockAnchor {
            chapter_ordinal: 0,
            block_ordinal: 0,
            fingerprint: "bad".into(),
        };
        let e = BookEdits {
            file_hash: "x".into(),
            toc_ops: vec![],
            block_edits: vec![BlockEdit::Delete { anchor: a }],
            line_break_decisions: vec![],
        };
        assert_eq!(
            apply_edits(&mut book(vec![p("x", "y")]), &e).orphaned_block_edits,
            e.block_edits
        );
    }

    #[test]
    fn toc_move_keeps_duplicate_block_ids_scoped_to_their_chapter() {
        let mut b = book(vec![p("same-id", "same text")]);
        b.chapters.push(Chapter {
            id: "c2".into(),
            title: "Two".into(),
            blocks: vec![p("same-id", "same text")],
        });
        let anchor = BlockAnchor {
            chapter_ordinal: 0,
            block_ordinal: 0,
            fingerprint: block_fingerprint(&b.chapters[0].blocks[0]),
        };
        let edits = BookEdits {
            file_hash: String::new(),
            toc_ops: vec![TocOp::Move {
                chapter_key: "c1".into(),
                to_index: 1,
            }],
            block_edits: vec![BlockEdit::Replace {
                anchor,
                new_markup: "changed".into(),
            }],
            line_break_decisions: vec![],
        };
        let report = apply_edits(&mut b, &edits);
        assert_eq!(report.applied, 2);
        assert!(
            matches!(&b.chapters[0].blocks[0], Block::Paragraph { html_inline, .. } if html_inline == "same text")
        );
        assert!(
            matches!(&b.chapters[1].blocks[0], Block::Paragraph { html_inline, .. } if html_inline == "changed")
        );
    }
    #[test]
    fn split_and_merge_keep_original_targets_and_report_repeated_delete() {
        let mut book = book(vec![p("same", "keep <i>format</i>"), p("same", "edit me")]);
        book.chapters.push(Chapter {
            id: "c2".into(),
            title: "Two".into(),
            blocks: vec![p("same", "delete me"), p("same", "delete me")],
        });
        let anchor = |chapter_ordinal: usize, block_ordinal: usize| BlockAnchor {
            chapter_ordinal,
            block_ordinal,
            fingerprint: block_fingerprint(&book.chapters[chapter_ordinal].blocks[block_ordinal]),
        };
        let delete = BlockEdit::Delete {
            anchor: anchor(1, 0),
        };
        let edits = BookEdits {
            toc_ops: vec![
                TocOp::SplitAt {
                    anchor: anchor(0, 0),
                    new_title: "Split".into(),
                },
                TocOp::MergeWithPrevious {
                    chapter_key: "c2".into(),
                },
            ],
            block_edits: vec![
                BlockEdit::Replace {
                    anchor: anchor(0, 1),
                    new_markup: "**updated**".into(),
                },
                delete.clone(),
                delete.clone(),
            ],
            ..Default::default()
        };

        let report = apply_edits(&mut book, &edits);
        assert_eq!(report.applied, 4);
        assert_eq!(report.orphaned_block_edits, vec![delete]);
        assert_eq!(
            book.chapters[0].blocks,
            vec![p("same", "keep <i>format</i>")]
        );
        assert_eq!(
            book.chapters[1].blocks,
            vec![
                p("same", "<strong>updated</strong>"),
                p("same", "delete me")
            ]
        );
    }

    #[test]
    fn rename_delete_and_insert_preserve_content_and_unique_ids() {
        let mut book = book(vec![p("start", "A"), p("edit-0-0", "B")]);
        book.chapters.push(Chapter {
            id: "c2".into(),
            title: "Two".into(),
            blocks: vec![p("end", "C")],
        });
        let edits = BookEdits {
            toc_ops: vec![
                TocOp::Rename {
                    chapter_key: "c1".into(),
                    title: "E\u{302}\u{301}".into(),
                },
                TocOp::Delete {
                    chapter_key: "c2".into(),
                },
            ],
            block_edits: vec![BlockEdit::InsertAfter {
                anchor: BlockAnchor {
                    chapter_ordinal: 0,
                    block_ordinal: 0,
                    fingerprint: block_fingerprint(&p("unused", "A")),
                },
                new_markup: "*new*".into(),
            }],
            ..Default::default()
        };
        assert_eq!(apply_edits(&mut book, &edits).applied, 3);
        assert_eq!(book.chapters.len(), 1);
        assert_eq!(book.chapters[0].title, "\u{1ebe}");
        assert_eq!(
            book.chapters[0].blocks,
            vec![
                p("start", "A"),
                p("edit-0-0-2", "<em>new</em>"),
                p("edit-0-0", "B"),
                p("end", "C")
            ]
        );
    }

    #[test]
    fn history_retains_200_undo_steps_and_discards_redo_on_commit() {
        let mut history = EditHistory::new(BookEdits::default());
        for step in 1..=201 {
            history.commit(BookEdits {
                file_hash: step.to_string(),
                ..Default::default()
            });
        }
        assert_eq!(
            std::iter::from_fn(|| history.undo().map(|_| ())).count(),
            200
        );
        assert_eq!(history.current().file_hash, "1");
        history.commit(BookEdits::default());
        assert!(history.redo().is_none());
    }

    #[test]
    fn undo_redo_restores_exact_state() {
        let first = BookEdits::default();
        let second = BookEdits {
            file_hash: "x".into(),
            ..Default::default()
        };
        let mut h = EditHistory::new(first);
        h.commit(second.clone());
        assert_eq!(h.undo(), Some(&BookEdits::default()));
        assert_eq!(h.redo(), Some(&second));
    }
}
