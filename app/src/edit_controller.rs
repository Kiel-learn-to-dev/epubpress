use std::collections::HashMap;

use epubpress_core::{
    block_fingerprint, Block, BlockAnchor, BlockEdit, BlockOrigin, BookEdits, CheckpointDb,
    EditHistory, LineBreakDecision, TocOp,
};
use epubpress_epub::PreparedBook;

pub struct EditSession {
    pub prepared: PreparedBook,
    history: EditHistory,
    pub dirty: bool,
}

impl EditSession {
    pub fn new(prepared: PreparedBook, edits: BookEdits) -> Self {
        Self {
            prepared,
            history: EditHistory::new(edits),
            dirty: false,
        }
    }

    pub fn edits(&self) -> &BookEdits {
        self.history.current()
    }

    pub fn reload(&mut self, mut prepared: PreparedBook) {
        prepared.apply_edits(self.edits());
        self.prepared = prepared;
    }

    pub fn change(&mut self, update: impl FnOnce(&mut BookEdits)) {
        let mut edits = self.edits().clone();
        update(&mut edits);
        if &edits != self.edits() {
            self.history.commit(edits);
            self.refresh();
        }
    }

    fn refresh(&mut self) {
        self.prepared.apply_edits(self.history.current());
        self.dirty = true;
    }

    pub fn history_step(&mut self, redo: bool) {
        let changed = if redo {
            self.history.redo()
        } else {
            self.history.undo()
        };
        if changed.is_some() {
            self.refresh();
        }
    }

    pub fn can_undo(&self) -> bool {
        self.history.can_undo()
    }
    pub fn can_redo(&self) -> bool {
        self.history.can_redo()
    }

    pub fn save(&mut self, db: Option<&CheckpointDb>) -> Result<(), String> {
        if self.dirty {
            let db = db.ok_or("Không mở được kho lưu bản sửa.")?;
            db.save_book_edits(self.edits())
                .map_err(|err| err.to_string())?;
            self.dirty = false;
        }
        Ok(())
    }

    pub fn origin(&self, chapter: usize, block: usize) -> Option<BlockOrigin> {
        self.prepared
            .apply_report
            .block_origins
            .get(chapter)?
            .get(block)
            .copied()
    }

    pub fn anchor(&self, origin: BlockOrigin) -> Option<BlockAnchor> {
        let BlockOrigin::Base { chapter, block } = origin else {
            return None;
        };
        let value = self
            .prepared
            .baseline
            .chapters
            .get(chapter)?
            .blocks
            .get(block)?;
        Some(BlockAnchor {
            chapter_ordinal: chapter,
            block_ordinal: block,
            fingerprint: block_fingerprint(value),
        })
    }

    fn replacement_indices(
        &self,
        origin: BlockOrigin,
    ) -> impl DoubleEndedIterator<Item = usize> + '_ {
        self.prepared
            .apply_report
            .replacements
            .iter()
            .filter_map(move |&(target, index)| (target == origin).then_some(index))
    }

    pub fn has_edit(&self, origin: BlockOrigin) -> bool {
        matches!(origin, BlockOrigin::Inserted { .. })
            || self.replacement_indices(origin).next().is_some()
    }

    pub fn replace(&mut self, origin: BlockOrigin, markup: String) {
        match origin {
            BlockOrigin::Inserted { edit_index } => self.change(|edits| {
                if let Some(BlockEdit::InsertAfter { new_markup, .. }) =
                    edits.block_edits.get_mut(edit_index)
                {
                    *new_markup = markup;
                }
            }),
            base => {
                let Some(anchor) = self.anchor(base) else {
                    return;
                };
                let replacement = self.replacement_indices(base).next_back();
                self.change(|edits| {
                    if let Some(BlockEdit::Replace { new_markup, .. }) =
                        replacement.and_then(|index| edits.block_edits.get_mut(index))
                    {
                        *new_markup = markup;
                    } else {
                        edits.block_edits.push(BlockEdit::Replace {
                            anchor,
                            new_markup: markup,
                        });
                    }
                });
            }
        }
    }

    pub fn remove_block(&mut self, origin: BlockOrigin, reset: bool) {
        match origin {
            BlockOrigin::Inserted { edit_index } => self.change(|edits| {
                edits.block_edits.remove(edit_index);
            }),
            base => {
                let Some(anchor) = self.anchor(base) else {
                    return;
                };
                let replacements: Vec<_> = self.replacement_indices(base).collect();
                self.change(|edits| {
                    for index in replacements.into_iter().rev() {
                        edits.block_edits.remove(index);
                    }
                    if !reset {
                        edits.block_edits.push(BlockEdit::Delete { anchor });
                    }
                });
            }
        }
    }

    pub fn insert(&mut self, origin: BlockOrigin, markup: String) {
        match origin {
            BlockOrigin::Inserted { edit_index } => self.change(|edits| {
                if let Some(BlockEdit::InsertAfter { anchor, .. }) =
                    edits.block_edits.get(edit_index)
                {
                    let anchor = anchor.clone();
                    edits.block_edits.insert(
                        edit_index,
                        BlockEdit::InsertAfter {
                            anchor,
                            new_markup: markup,
                        },
                    );
                }
            }),
            base => {
                let Some(anchor) = self.anchor(base) else {
                    return;
                };
                self.change(|edits| {
                    edits.block_edits.push(BlockEdit::InsertAfter {
                        anchor,
                        new_markup: markup,
                    })
                });
            }
        }
    }

    pub fn toc(&mut self, op: TocOp) {
        self.change(|edits| edits.toc_ops.push(op));
    }

    pub fn line_break_candidates(&self) -> Vec<(usize, String, String, String)> {
        self.unresolved_line_break_pairs()
            .into_iter()
            .filter_map(|(_, _, chapter_ordinal, previous_ordinal, next_ordinal)| {
                let chapter = self.prepared.book.chapters.get(chapter_ordinal)?;
                let previous_block = chapter.blocks.get(previous_ordinal)?;
                let next_block = chapter.blocks.get(next_ordinal)?;
                let previous_text = match previous_block {
                    Block::Paragraph { html_inline, .. } => epubpress_core::html_plain_text(html_inline),
                    _ => return None,
                };
                let next_text = match next_block {
                    Block::Paragraph { html_inline, .. } => epubpress_core::html_plain_text(html_inline),
                    _ => return None,
                };
                Some((
                    chapter_ordinal,
                    chapter.title.clone(),
                    tail_chars(&previous_text, 150),
                    head_chars(&next_text, 150),
                ))
            })
            .collect()
    }

    pub fn decide_line_break(&mut self, candidate_index: usize, join: bool) {
        let pair = self
            .unresolved_line_break_pairs()
            .into_iter()
            .nth(candidate_index);
        if let Some((previous, next, ..)) = pair {
            self.change(|edits| edits.line_break_decisions.push(LineBreakDecision {
                previous,
                next,
                join,
            }));
        }
    }

    /// Các chỗ đã nối: (chỉ số quyết định, tên chương, đuôi đoạn trước, đầu đoạn sau).
    pub fn joined_line_breaks(&self) -> Vec<(usize, String, String, String)> {
        let baseline = &self.prepared.baseline;
        let text = |anchor: &BlockAnchor| match baseline
            .chapters
            .get(anchor.chapter_ordinal)?
            .blocks
            .get(anchor.block_ordinal)?
        {
            Block::Paragraph { html_inline, .. } => {
                Some(epubpress_core::html_plain_text(html_inline))
            }
            _ => None,
        };
        self.edits()
            .line_break_decisions
            .iter()
            .enumerate()
            .filter(|(_, decision)| decision.join)
            .filter_map(|(index, decision)| {
                let chapter = baseline.chapters.get(decision.previous.chapter_ordinal)?;
                Some((
                    index,
                    chapter.title.clone(),
                    tail_chars(&text(&decision.previous)?, 150),
                    head_chars(&text(&decision.next)?, 150),
                ))
            })
            .collect()
    }

    /// Đổi một chỗ đã nối thành giữ xuống dòng.
    pub fn unjoin_line_break(&mut self, decision_index: usize) {
        self.change(|edits| {
            if let Some(decision) = edits.line_break_decisions.get_mut(decision_index) {
                decision.join = false;
            }
        });
    }

    /// Nối mọi chỗ nghi ngắt dòng chưa được duyệt, trong một bước hoàn tác.
    pub fn join_all_line_breaks(&mut self) -> usize {
        let pairs = self.unresolved_line_break_pairs();
        let count = pairs.len();
        if count > 0 {
            self.change(|edits| {
                edits.line_break_decisions.extend(pairs.into_iter().map(
                    |(previous, next, ..)| LineBreakDecision {
                        previous,
                        next,
                        join: true,
                    },
                ));
            });
        }
        count
    }

    fn unresolved_line_break_pairs(
        &self,
    ) -> Vec<(
        epubpress_core::BlockAnchor,
        epubpress_core::BlockAnchor,
        usize,
        usize,
        usize,
    )> {
        let positions: HashMap<_, _> = self
            .prepared
            .apply_report
            .block_origins
            .iter()
            .enumerate()
            .flat_map(|(chapter, origins)| {
                origins
                    .iter()
                    .enumerate()
                    .map(move |(block, origin)| (*origin, (chapter, block)))
            })
            .collect();
        let aliases: HashMap<_, _> = self
            .prepared
            .apply_report
            .joined_origins
            .iter()
            .copied()
            .collect();
        epubpress_core::suspected_line_breaks(&self.prepared.baseline)
            .into_iter()
            .filter(|(previous, next)| {
                !self.edits().line_break_decisions.iter().any(|decision| {
                    decision.previous == *previous && decision.next == *next
                })
            })
            .filter_map(|(previous, next)| {
                let resolve = |mut origin| {
                    for _ in 0..=aliases.len() {
                        let Some(&surviving) = aliases.get(&origin) else {
                            break;
                        };
                        origin = surviving;
                    }
                    origin
                };
                let previous_origin = resolve(BlockOrigin::Base {
                    chapter: previous.chapter_ordinal,
                    block: previous.block_ordinal,
                });
                let next_origin = resolve(BlockOrigin::Base {
                    chapter: next.chapter_ordinal,
                    block: next.block_ordinal,
                });
                let (Some(previous_position), Some(next_position)) =
                    (positions.get(&previous_origin), positions.get(&next_origin))
                else {
                    return None;
                };
                if previous_position.0 != next_position.0
                    || next_position.1 != previous_position.1 + 1
                {
                    return None;
                }
                let chapter = &self.prepared.book.chapters[previous_position.0];
                epubpress_core::is_suspected_line_break(
                    &chapter.blocks[previous_position.1],
                    &chapter.blocks[next_position.1],
                )
                .then_some((
                    previous,
                    next,
                    previous_position.0,
                    previous_position.1,
                    next_position.1,
                ))
            })
            .collect()
    }

    pub fn chapter_key(&self, chapter: usize) -> Option<String> {
        self.prepared
            .book
            .chapters
            .get(chapter)
            .map(|chapter| chapter.id.clone())
    }

    pub fn issue(&mut self, issue: usize, destination: Option<(usize, usize)>) {
        let report = &self.prepared.apply_report;
        if let Some(&index) = report.orphaned_toc_indices.get(issue) {
            let chapter_key = destination.and_then(|(chapter, _)| self.chapter_key(chapter));
            let anchor =
                destination.and_then(|(chapter, block)| self.anchor(self.origin(chapter, block)?));
            self.change(|edits| {
                if destination.is_none() {
                    edits.toc_ops.remove(index);
                    return;
                }
                match &mut edits.toc_ops[index] {
                    TocOp::SplitAt { anchor: old, .. } => {
                        if let Some(anchor) = anchor {
                            *old = anchor;
                        }
                    }
                    TocOp::Rename {
                        chapter_key: key, ..
                    }
                    | TocOp::Move {
                        chapter_key: key, ..
                    }
                    | TocOp::Delete { chapter_key: key }
                    | TocOp::MergeWithPrevious { chapter_key: key } => {
                        if let Some(chapter_key) = chapter_key {
                            *key = chapter_key;
                        }
                    }
                }
            });
        } else if let Some(&index) = report
            .orphaned_block_indices
            .get(issue - report.orphaned_toc_indices.len())
        {
            let anchor =
                destination.and_then(|(chapter, block)| self.anchor(self.origin(chapter, block)?));
            self.change(|edits| {
                if destination.is_none() {
                    edits.block_edits.remove(index);
                } else if let Some(anchor) = anchor {
                    match &mut edits.block_edits[index] {
                        BlockEdit::Replace { anchor: old, .. }
                        | BlockEdit::Delete { anchor: old }
                        | BlockEdit::InsertAfter { anchor: old, .. } => *old = anchor,
                    }
                }
            });
        }
    }
}

pub fn editable_markup(block: &Block) -> Option<String> {
    match block {
        Block::Paragraph { html_inline, .. } => Some(epubpress_core::html_to_markup(html_inline)),
        Block::Heading { text, .. } => Some(epubpress_core::html_to_markup(
            &epubpress_core::escape_xml(text),
        )),
        _ => None,
    }
}

/// Giữ `max` ký tự cuối của đoạn, thêm "…" nếu đã cắt.
fn tail_chars(text: &str, max: usize) -> String {
    let count = text.chars().count();
    if count <= max {
        return text.to_string();
    }
    let tail: String = text.chars().skip(count - max).collect();
    format!("…{}", tail.trim_start())
}

/// Giữ `max` ký tự đầu của đoạn, thêm "…" nếu đã cắt.
fn head_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let head: String = text.chars().take(max).collect();
    format!("{}…", head.trim_end())
}
