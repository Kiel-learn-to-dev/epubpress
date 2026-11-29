use epubpress_core::{Block, BookIR};
use lol_html::html_content::Element;
use lol_html::{element, rewrite_str, RewriteStrSettings};

/// Lột sạch thẻ `<span>`, `<div>`, `<font>`, thuộc tính `style`, `class="calibre*"`, màu cứng;
/// chỉ giữ whitelist inline ngữ nghĩa: `em`, `strong`, `code`, `sup`, `sub`, `a` (noteref).
pub fn nuclear_strip_inline_html(raw_html: &str) -> String {
    let settings = RewriteStrSettings::new().append_element_content_handler(element!(
        "*",
        |el: &mut Element| {
            let tag = el.tag_name().to_lowercase();
            match tag.as_str() {
                "i" | "em" => {
                    el.set_tag_name("em")?;
                    clear_attrs(el);
                }
                "b" | "strong" => {
                    el.set_tag_name("strong")?;
                    clear_attrs(el);
                }
                "code" | "sup" | "sub" => clear_attrs(el),
                "a" => {
                    let href = el.get_attribute("href");
                    let is_noteref = el
                        .get_attribute("epub:type")
                        .map(|v| v.contains("noteref"))
                        .unwrap_or(false);
                    clear_attrs(el);
                    match href {
                        Some(h) => {
                            if is_noteref {
                                el.set_attribute("epub:type", "noteref")?;
                            }
                            el.set_attribute("href", &h)?;
                        }
                        None => el.remove_and_keep_content(),
                    }
                }
                "script" | "style" => el.remove(),
                _ => el.remove_and_keep_content(),
            }
            Ok(())
        }
    ));
    match rewrite_str(raw_html, settings) {
        Ok(out) => out.trim().to_string(),
        Err(_) => epubpress_core::strip_html_tags(raw_html).trim().to_string(),
    }
}

fn clear_attrs(el: &mut Element) {
    let names: Vec<String> = el.attributes().iter().map(|a| a.name()).collect();
    for n in names {
        el.remove_attribute(&n);
    }
}
pub fn apply_nuclear_strip(ir: &mut BookIR) {
    for ch in &mut ir.chapters {
        for block in &mut ch.blocks {
            if let Block::Paragraph { html_inline, .. } = block {
                *html_inline = nuclear_strip_inline_html(html_inline);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nuclear_strip_removes_calibre_junk_keeps_semantic() {
        // Hợp đồng gốc của plan: tên test nuclear_strip_removes_calibre_junk_but_keeps_semantic_tags
        assert_eq!(
            nuclear_strip_inline_html(
                r#"<font color="red">A</font> <a name="x">b</a> <a href="n1" epub:type="noteref" class="c">1</a> <i style="x">i</i> <b>b</b>"#
            ),
            r#"A b <a epub:type="noteref" href="n1">1</a> <em>i</em> <strong>b</strong>"#
        );
        assert_eq!(
            nuclear_strip_inline_html(r#"<span title="a>b">x</span>"#),
            "x"
        );
        let dirty = r#"<span class="calibre4" style="color:#000;position:absolute">Xin <strong>chào</strong> <em>bạn</em></span>"#;
        assert_eq!(
            nuclear_strip_inline_html(dirty),
            "Xin <strong>chào</strong> <em>bạn</em>"
        );
    }
}
