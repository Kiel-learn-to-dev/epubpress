use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use epubpress_core::{Block, BookEdits, TocOp};
use epubpress_epub::prepare_book;
use slint::{
    CloseRequestResponse, ComponentHandle, ModelRc, SharedString, Timer, TimerMode, VecModel,
};

use crate::controller::{summarize_report, QueueState};
use crate::edit_controller::{editable_markup, EditSession};
use crate::{
    lock_state, rules_from_ui, EditIssue, ImageRow, LineBreakRow, MainWindow, ReaderBlock,
    ReaderChapter, TocRow,
};

fn model<T: Clone + 'static>(rows: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(rows))
}

fn index(value: i32) -> Option<usize> {
    usize::try_from(value).ok()
}

pub fn flush(state: &mut QueueState) -> Result<(), String> {
    if let Some(editor) = state.editor.as_mut() {
        editor.save(state.edit_db.as_deref())?;
    }
    Ok(())
}

pub fn clear(ui: &MainWindow) {
    ui.set_reader_chapters(model(Vec::new()));
    ui.set_reader_chapter_titles(model(Vec::new()));
    ui.set_reader_blocks(model(Vec::new()));
    ui.set_edit_issues(model(Vec::new()));
    ui.set_line_break_candidates(model(Vec::new()));
    ui.set_joined_line_breaks(model(Vec::new()));
    ui.set_selected_chapter(-1);
    ui.set_editor_block_index(-1);
    ui.set_editor_enabled(false);
    ui.set_can_undo_edit(false);
    ui.set_can_redo_edit(false);
    ui.set_reader_loading(false);
    ui.set_reader_status(SharedString::new());
}

pub fn load_preview(
    ui: &MainWindow,
    state: &Arc<Mutex<QueueState>>,
    handle: &tokio::runtime::Handle,
    row: i32,
) {
    let Some(row_index) = index(row) else { return };
    let (item, generation, cache, edit_db, current_edits, selected_key) = {
        let mut state = lock_state(state);
        let Some(item) = state.items.get(row_index).cloned() else {
            return;
        };
        let same_book = state
            .editor
            .as_ref()
            .is_some_and(|editor| editor.edits().file_hash == item.file_hash);
        if !same_book {
            if let Err(error) = flush(&mut state) {
                ui.set_reader_status(error.into());
                return;
            }
            state.editor = None;
            clear(ui);
        }
        let current_edits = state.editor.as_ref().map(|editor| editor.edits().clone());
        let selected_key = state
            .editor
            .as_ref()
            .and_then(|editor| selected_key(ui, editor));
        state.preview_generation += 1;
        (
            item,
            state.preview_generation,
            Arc::clone(&state.recook_cache),
            state.edit_db.clone(),
            current_edits,
            selected_key,
        )
    };

    ui.set_selected_queue_index(row);
    ui.set_preview_loading(true);
    ui.set_reader_loading(true);
    ui.set_editor_block_index(-1);
    let rules = rules_from_ui(ui);
    let window = ui.as_weak();
    let state = Arc::clone(state);

    handle.spawn(async move {
        let hash = item.file_hash.clone();
        let result = tokio::task::spawn_blocking(move || {
            let edits = match (current_edits, edit_db) {
                (Some(edits), _) => edits,
                (_, Some(db)) => db
                    .load_book_edits(&hash)
                    .map_err(|error| error.to_string())?
                    .unwrap_or_else(|| BookEdits {
                        file_hash: hash,
                        ..BookEdits::default()
                    }),
                _ => BookEdits {
                    file_hash: hash,
                    ..BookEdits::default()
                },
            };
            let prepared = prepare_book(&item.path, &rules, &edits, &mut lock_state(&cache))
                .map_err(|error| error.to_string())?;
            if prepared.file_hash != edits.file_hash {
                return Err("Tệp sách đã thay đổi. Hãy thêm lại tệp vào hàng đợi.".into());
            }
            Ok::<_, String>((prepared, edits, item.excluded_assets))
        })
        .await
        .map_err(|error| error.to_string())
        .and_then(|result| result);
        let _ = slint::invoke_from_event_loop(move || {
            let Some(ui) = window.upgrade() else { return };
            let mut state = lock_state(&state);
            if state.preview_generation != generation {
                return;
            }
            ui.set_preview_loading(false);
            ui.set_reader_loading(false);
            match result {
                Ok((prepared, edits, excluded)) => {
                    if let Some(editor) = state.editor.as_mut() {
                        editor.reload(prepared);
                    } else {
                        state.editor = Some(EditSession::new(prepared, edits));
                    }
                    let editor = state.editor.as_ref().expect("editor just loaded");
                    let book = &editor.prepared.book;
                    ui.set_preview_title(book.metadata.title.as_str().into());
                    ui.set_image_rows(model(
                        book.assets
                            .iter()
                            .map(|asset| ImageRow {
                                id: asset.id.as_str().into(),
                                label: format!("{} ({}×{})", asset.id, asset.width, asset.height)
                                    .into(),
                                excluded: asset.excluded || excluded.contains(&asset.id),
                            })
                            .collect(),
                    ));
                    if state.edit_db.is_none() {
                        ui.set_reader_status("Kho lưu bản sửa chưa sẵn sàng.".into());
                    } else if !editor.dirty {
                        ui.set_reader_status(SharedString::new());
                    }
                    sync_book(&ui, editor, selected_key.as_deref(), 0);
                }
                Err(error) => {
                    if let Err(save_error) = flush(&mut state) {
                        ui.set_reader_status(format!("{error} · {save_error}").into());
                        return;
                    }
                    state.editor = None;
                    clear(&ui);
                    ui.set_preview_title("Không đọc được sách".into());
                    ui.set_preview_before(error.as_str().into());
                    ui.set_preview_after(error.as_str().into());
                    ui.set_reader_status(error.into());
                    ui.set_recook_summary(SharedString::new());
                    ui.set_toc_rows(model(Vec::new()));
                    ui.set_image_rows(model(Vec::new()));
                }
            }
        });
    });
}

fn selected_key(ui: &MainWindow, session: &EditSession) -> Option<String> {
    session.chapter_key(index(ui.get_selected_chapter())?)
}

fn display_html(html: &str) -> String {
    epubpress_core::html_plain_text(
        &html
            .replace("<br />", "\n")
            .replace("<br/>", "\n")
            .replace("<br>", "\n"),
    )
}

fn block_text(block: &Block) -> (&'static str, String) {
    match block {
        Block::Heading { text, .. } => ("heading", text.clone()),
        Block::Paragraph { html_inline, .. } => ("paragraph", display_html(html_inline)),
        Block::Blockquote { paragraphs } => (
            "quote",
            paragraphs
                .iter()
                .map(|text| display_html(text))
                .collect::<Vec<_>>()
                .join("\n"),
        ),
        Block::Verse { lines } => ("verse", lines.join("\n")),
        Block::List { ordered, items } => (
            "list",
            items
                .iter()
                .enumerate()
                .map(|(index, item)| {
                    let item = display_html(item);
                    if *ordered {
                        format!("{}. {item}", index + 1)
                    } else {
                        format!("• {item}")
                    }
                })
                .collect::<Vec<_>>()
                .join("\n"),
        ),
        Block::Table { headers, rows } => (
            "table",
            std::iter::once(headers)
                .chain(rows)
                .map(|row| row.join("  |  "))
                .collect::<Vec<_>>()
                .join("\n"),
        ),
        Block::Figure { caption, alt, .. } => {
            ("figure", caption.as_deref().unwrap_or(alt).to_owned())
        }
        Block::SceneBreak => ("break", "⁂".into()),
    }
}

fn sync_chapter(ui: &MainWindow, session: &EditSession, chapter: usize) {
    let prepared = &session.prepared;
    let chapter = chapter.min(prepared.book.chapters.len().saturating_sub(1));
    let edited = prepared.book.chapters.get(chapter);
    let source = edited
        .and_then(|current| {
            prepared
                .original
                .chapters
                .iter()
                .find(|original| original.id == current.id)
        })
        .or_else(|| prepared.original.chapters.get(chapter));
    let original = ui.get_show_before_for_test();
    let active = if original { source } else { edited };
    ui.set_selected_chapter(edited.map_or(-1, |_| chapter as i32));
    ui.set_editor_block_index(-1);
    ui.set_reader_blocks(model(
        active
            .into_iter()
            .flat_map(|chapter| &chapter.blocks)
            .enumerate()
            .map(|(block_index, block)| {
                let (kind, text) = block_text(block);
                ReaderBlock {
                    id: block_index.to_string().into(),
                    kind: kind.into(),
                    text: text.into(),
                    editable: !original
                        && matches!(block, Block::Paragraph { .. } | Block::Heading { .. }),
                    edited: !original
                        && session
                            .origin(chapter, block_index)
                            .is_some_and(|origin| session.has_edit(origin)),
                }
            })
            .collect(),
    ));
    let snippet = |chapter: Option<&epubpress_core::Chapter>| {
        chapter
            .into_iter()
            .flat_map(|chapter| &chapter.blocks)
            .take(8)
            .map(|block| block_text(block).1)
            .collect::<Vec<_>>()
            .join("\n\n")
    };
    ui.set_preview_before(snippet(source).into());
    ui.set_preview_after(snippet(edited).into());
}

fn sync_book(ui: &MainWindow, session: &EditSession, preferred_key: Option<&str>, fallback: usize) {
    ui.set_recook_summary(summarize_report(&session.prepared).into());
    let chapters = &session.prepared.book.chapters;
    let selected = preferred_key
        .and_then(|key| chapters.iter().position(|chapter| chapter.id == key))
        .unwrap_or(fallback);
    ui.set_reader_chapter_titles(model(
        chapters
            .iter()
            .map(|chapter| chapter.title.as_str().into())
            .collect(),
    ));
    ui.set_reader_chapters(model(
        chapters
            .iter()
            .map(|chapter| ReaderChapter {
                id: chapter.id.as_str().into(),
                title: chapter.title.as_str().into(),
            })
            .collect(),
    ));
    ui.set_toc_rows(model(
        chapters
            .iter()
            .map(|chapter| TocRow {
                id: chapter.id.as_str().into(),
                title: chapter.title.as_str().into(),
                ai_suggested: false,
                user_edited: session.edits().toc_ops.iter().any(|op| match op {
                    TocOp::Rename { chapter_key, .. } | TocOp::Move { chapter_key, .. } => {
                        chapter_key == &chapter.id
                    }
                    _ => false,
                }) || !session
                    .prepared
                    .baseline
                    .chapters
                    .iter()
                    .any(|base| base.id == chapter.id),
            })
            .collect(),
    ));
    let report = &session.prepared.apply_report;
    let issues = report
        .orphaned_toc_ops
        .iter()
        .map(|op| match op {
            TocOp::Rename { title, .. } => format!("Đổi tên thành «{title}»"),
            TocOp::SplitAt { new_title, .. } => format!("Tách chương «{new_title}»"),
            TocOp::Move { .. } => "Di chuyển chương".into(),
            TocOp::Delete { .. } => "Xóa chương".into(),
            TocOp::MergeWithPrevious { .. } => "Gộp chương".into(),
        })
        .chain(report.orphaned_block_edits.iter().map(|edit| match edit {
            epubpress_core::BlockEdit::Replace { new_markup, .. } => {
                format!("Sửa đoạn: {new_markup}")
            }
            epubpress_core::BlockEdit::InsertAfter { new_markup, .. } => {
                format!("Chèn đoạn: {new_markup}")
            }
            epubpress_core::BlockEdit::Delete { .. } => "Xóa đoạn".into(),
        }));
    ui.set_edit_issues(model(
        issues
            .enumerate()
            .map(|(index, message)| EditIssue {
                index: index as i32,
                message: message.into(),
            })
            .collect(),
    ));
    let line_break_candidates = if ui.get_rule_reflow() {
        session.line_break_candidates()
    } else {
        Vec::new()
    };
    ui.set_line_break_candidates(model(
        line_break_candidates
            .into_iter()
            .enumerate()
            .map(|(index, (_, chapter, previous, next))| LineBreakRow {
                index: index as i32,
                chapter: chapter.into(),
                previous: previous.into(),
                next: next.into(),
            })
            .collect(),
    ));
    ui.set_joined_line_breaks(model(
        session
            .joined_line_breaks()
            .into_iter()
            .map(|(index, chapter, previous, next)| LineBreakRow {
                index: index as i32,
                chapter: chapter.into(),
                previous: previous.into(),
                next: next.into(),
            })
            .collect(),
    ));
    ui.set_can_undo_edit(session.can_undo());
    ui.set_can_redo_edit(session.can_redo());
    sync_chapter(ui, session, selected);
}

struct ReaderActions {
    window: slint::Weak<MainWindow>,
    state: Arc<Mutex<QueueState>>,
    timer: Timer,
}

impl ReaderActions {
    fn select(&self, chapter: i32) {
        let Some(ui) = self.window.upgrade() else {
            return;
        };
        if let Some(editor) = lock_state(&self.state).editor.as_ref() {
            sync_chapter(&ui, editor, index(chapter).unwrap_or_default());
        }
    }

    fn mutate(&self, update: impl FnOnce(&mut EditSession, usize)) {
        let Some(ui) = self.window.upgrade() else {
            return;
        };
        if ui.get_reader_loading() || ui.get_show_before_for_test() {
            return;
        }
        let mut state = lock_state(&self.state);
        if state.edit_db.is_none() {
            ui.set_reader_status("Kho lưu bản sửa chưa sẵn sàng.".into());
            return;
        }
        let Some(editor) = state.editor.as_mut() else {
            return;
        };
        let chapter = index(ui.get_selected_chapter()).unwrap_or_default();
        let key = editor.chapter_key(chapter);
        update(editor, chapter);
        sync_book(&ui, editor, key.as_deref(), chapter);
        if editor.dirty {
            ui.set_reader_status("Đang lưu bản sửa…".into());
            let state = Arc::clone(&self.state);
            let window = self.window.clone();
            self.timer.start(
                TimerMode::SingleShot,
                Duration::from_millis(500),
                move || {
                    let result = flush(&mut lock_state(&state));
                    if let Some(ui) = window.upgrade() {
                        let status = match result {
                            Ok(()) => "Đã lưu bản sửa".into(),
                            Err(error) => format!("Lỗi lưu bản sửa · {error}"),
                        };
                        ui.set_reader_status(status.into());
                    }
                },
            );
        }
    }
}

pub fn wire_reader(ui: &MainWindow, state: &Arc<Mutex<QueueState>>) {
    let actions = Rc::new(ReaderActions {
        window: ui.as_weak(),
        state: Arc::clone(state),
        timer: Timer::default(),
    });
    let close_state = Arc::clone(state);
    let window = ui.as_weak();
    ui.window()
        .on_close_requested(move || match flush(&mut lock_state(&close_state)) {
            Ok(()) => CloseRequestResponse::HideWindow,
            Err(error) => {
                if let Some(ui) = window.upgrade() {
                    ui.set_reader_status(error.into());
                }
                CloseRequestResponse::KeepWindowShown
            }
        });

    macro_rules! wire {
        ($name:ident, |$this:ident $(, $arg:ident)*| $body:expr) => {{
            let $this = Rc::clone(&actions);
            ui.$name(move |$($arg),*| $body);
        }};
    }

    wire!(on_select_reader_chapter, |a, chapter| a.select(chapter));
    wire!(on_reader_previous, |a| {
        if let Some(ui) = a.window.upgrade() {
            a.select(ui.get_selected_chapter() - 1);
        }
    });
    wire!(on_reader_next, |a| {
        if let Some(ui) = a.window.upgrade() {
            a.select(ui.get_selected_chapter() + 1);
        }
    });
    wire!(on_reader_toggle_original, |a, original| {
        if let Some(ui) = a.window.upgrade() {
            ui.set_show_before_for_test(original);
            a.select(ui.get_selected_chapter());
        }
    });
    wire!(on_edit_mode_changed, |a, enabled| {
        if let Some(ui) = a.window.upgrade() {
            ui.set_editor_enabled(enabled);
            if !enabled {
                ui.set_editor_block_index(-1);
            }
        }
    });
    wire!(on_begin_block_edit, |a, block| {
        let Some(ui) = a.window.upgrade() else { return };
        let (Some(chapter), Some(block_index)) = (index(ui.get_selected_chapter()), index(block))
        else {
            return;
        };
        let state = lock_state(&a.state);
        let value = state.editor.as_ref().and_then(|editor| {
            editor
                .prepared
                .book
                .chapters
                .get(chapter)?
                .blocks
                .get(block_index)
                .and_then(editable_markup)
        });
        if let Some(value) = value {
            ui.set_editor_text(value.into());
            ui.set_editor_block_index(block);
        }
    });
    wire!(on_cancel_block_edit, |a| {
        if let Some(ui) = a.window.upgrade() {
            ui.set_editor_block_index(-1);
        }
    });
    wire!(on_commit_block_edit, |a, block, value| a.mutate(
        |editor, chapter| {
            if let Some(origin) = index(block).and_then(|block| editor.origin(chapter, block)) {
                editor.replace(origin, value.to_string());
            }
        }
    ));
    wire!(on_reset_block, |a, block| a.mutate(|editor, chapter| {
        if let Some(origin) = index(block).and_then(|block| editor.origin(chapter, block)) {
            editor.remove_block(origin, true);
        }
    }));
    wire!(on_delete_block, |a, block| a.mutate(|editor, chapter| {
        if let Some(origin) = index(block).and_then(|block| editor.origin(chapter, block)) {
            editor.remove_block(origin, false);
        }
    }));
    wire!(on_insert_after, |a, block, value| a.mutate(
        |editor, chapter| {
            if let Some(origin) = index(block).and_then(|block| editor.origin(chapter, block)) {
                editor.insert(origin, value.to_string());
            }
        }
    ));
    wire!(on_split_chapter, |a, block| a.mutate(|editor, chapter| {
        if let Some(anchor) = index(block)
            .and_then(|block| editor.origin(chapter, block))
            .and_then(|origin| editor.anchor(origin))
        {
            let title = &editor.prepared.book.chapters[chapter].title;
            editor.toc(TocOp::SplitAt {
                anchor,
                new_title: format!("{title} (tiếp)"),
            });
        }
    }));
    wire!(on_undo_edit, |a| a
        .mutate(|editor, _| editor.history_step(false)));
    wire!(on_redo_edit, |a| a
        .mutate(|editor, _| editor.history_step(true)));
    wire!(on_reset_book, |a| a.mutate(|editor, _| editor.change(
        |edits| {
            edits.toc_ops.clear();
            edits.block_edits.clear();
        }
    )));
    wire!(on_toc_rename, |a, row, title| a.mutate(|editor, _| {
        if let Some(chapter_key) = index(row).and_then(|row| editor.chapter_key(row)) {
            editor.toc(TocOp::Rename {
                chapter_key,
                title: title.to_string(),
            });
        }
    }));
    wire!(on_toc_merge_previous, |a, row| a.mutate(|editor, _| {
        if let Some(chapter_key) = index(row)
            .filter(|&row| row > 0)
            .and_then(|row| editor.chapter_key(row))
        {
            editor.toc(TocOp::MergeWithPrevious { chapter_key });
        }
    }));
    wire!(on_toc_delete, |a, row| a.mutate(|editor, _| {
        if let Some(chapter_key) = index(row)
            .filter(|&row| row > 0)
            .and_then(|row| editor.chapter_key(row))
        {
            editor.toc(TocOp::Delete { chapter_key });
        }
    }));
    wire!(on_toc_move, |a, row, destination| a.mutate(|editor, _| {
        if let (Some(chapter_key), Some(to_index)) = (
            index(row).and_then(|row| editor.chapter_key(row)),
            index(destination),
        ) {
            editor.toc(TocOp::Move {
                chapter_key,
                to_index,
            });
        }
    }));
    wire!(on_issue_drop, |a, issue| a.mutate(|editor, _| {
        if let Some(issue) = index(issue) {
            editor.issue(issue, None);
        }
    }));
    wire!(on_review_line_break, |a, candidate, join| a.mutate(|editor, _| {
        if let Some(candidate) = index(candidate) {
            editor.decide_line_break(candidate, join);
        }
    }));
    wire!(on_unjoin_line_break, |a, decision| a.mutate(|editor, _| {
        if let Some(decision) = index(decision) {
            editor.unjoin_line_break(decision);
        }
    }));
    wire!(on_issue_reapply, |a, issue, block| a.mutate(
        |editor, chapter| {
            if let (Some(issue), Some(block)) = (index(issue), index(block)) {
                editor.issue(issue, Some((chapter, block)));
            }
        }
    ));
}

pub fn persisted_edits(
    db: Option<&epubpress_core::CheckpointDb>,
    file_hash: String,
) -> Result<BookEdits, String> {
    if let Some(db) = db {
        if let Some(edits) = db
            .load_book_edits(&file_hash)
            .map_err(|error| error.to_string())?
        {
            return Ok(edits);
        }
    }
    Ok(BookEdits {
        file_hash,
        ..BookEdits::default()
    })
}
