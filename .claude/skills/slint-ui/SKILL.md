---
name: slint-ui
description: Checklist for writing or changing Slint UI (.slint) in this repo. Use whenever adding or editing buttons, labels, cards, lists, or layouts, to avoid clipped text, borders touching text, overlapping cards and missing labels.
---

# Slint UI rules (EpubPress)

Past bugs this prevents: button border touching text, "Trước"/"Sau" labels disappearing, review cards overlapping.

## Buttons (`Btn` in `app/ui/widgets.slint`)
- NEVER hard-code `width:` on a text button. An explicit width overrides `min-width`, so the label gets clipped or elided to nothing. Let `Btn` size itself: `min-width = label.preferred-width + 24px` (12px padding each side).
- A fixed `width:` is only acceptable for single-glyph icon buttons (`−`, `+`, `×`), and only if the glyph clearly fits.
- Any change to `Btn` padding or sizing: grep every `Btn {` that sets `width:` and fix those first (`grep -rnE "Btn \{[^}]*width:" app/ui`).
- Vietnamese labels are longer and have tall diacritics: keep button `height >= 30px`, never rely on a width tuned for English text.
- Check disabled, hover and focus states: text must stay readable (contrast), border must not hide the text.

## Text and wrapping
- Slint layouts do NOT do height-for-width: a `wrap: word-wrap` Text inside a VerticalLayout gets a wrong height and siblings overlap.
- So in lists/cards: give wrapped Text an explicit `height` and `overflow: elide`, give the card a fixed `height`, and truncate long text in Rust (head/tail chars with "…"). Do not use `min-height` on a card to "make room".
- Single-line text in a narrow slot: `overflow: elide`.

## Layout
- Use `HorizontalLayout` with `spacing`, and `Rectangle { horizontal-stretch: 1; }` as a spacer. Avoid absolute `x`/`width` math for content.
- Dynamic-height rows cannot go in `ListView`; use `ScrollView` + `VerticalLayout` with fixed-height rows.
- Test at the narrow panel width (the preview column shrinks with the window), not just the wide one.

## Verify before saying "done"
1. `cargo build -p epubpress` (Slint compile errors show up here).
2. Run `target/debug/epubpress.exe`, open the changed tab with real data (long Vietnamese paragraphs), and look at: button text vs border, wrapped text vs card edge, overlapping cards, disabled buttons.
3. Say explicitly if the UI was not actually viewed.
