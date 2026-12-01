//! Safe conversion between the editor's small inline markup and XHTML.

use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

pub fn markup_to_html(markup: &str) -> String {
    let mut output = String::with_capacity(markup.len());
    let mut raw_tag_stack = Vec::new();
    let mut format_depth = 0usize;
    let inline_source = format!(
        "x{}",
        markup.replace("\r\n", "\n").replace(['\r', '\n'], "<br />")
    );
    for event in Parser::new_ext(&inline_source, Options::empty()) {
        match event {
            Event::Start(Tag::Emphasis) => {
                output.push_str("<em>");
                format_depth += 1;
            }
            Event::End(TagEnd::Emphasis) => {
                close_raw_tags(&mut output, &mut raw_tag_stack, format_depth);
                output.push_str("</em>");
                format_depth -= 1;
            }
            Event::Start(Tag::Strong) => {
                output.push_str("<strong>");
                format_depth += 1;
            }
            Event::End(TagEnd::Strong) => {
                close_raw_tags(&mut output, &mut raw_tag_stack, format_depth);
                output.push_str("</strong>");
                format_depth -= 1;
            }
            Event::Text(text) | Event::Code(text) => push_escaped(&mut output, &text),
            Event::InlineHtml(raw) | Event::Html(raw) => {
                append_allowed_html(&mut output, &raw, &mut raw_tag_stack, format_depth);
            }
            Event::SoftBreak | Event::HardBreak => output.push_str("<br />"),
            Event::Rule => output.push_str("<hr />"),
            Event::Start(Tag::Paragraph)
            | Event::End(TagEnd::Paragraph)
            | Event::Start(Tag::Heading { .. })
            | Event::End(TagEnd::Heading(_))
            | Event::Start(Tag::BlockQuote(_))
            | Event::End(TagEnd::BlockQuote(_))
            | Event::Start(Tag::List(_))
            | Event::End(TagEnd::List(_))
            | Event::Start(Tag::Item)
            | Event::End(TagEnd::Item)
            | Event::Start(Tag::Link { .. })
            | Event::End(TagEnd::Link)
            | Event::Start(Tag::Image { .. })
            | Event::End(TagEnd::Image)
            | Event::FootnoteReference(_)
            | Event::TaskListMarker(_) => {}
            _ => {}
        }
    }
    close_raw_tags(&mut output, &mut raw_tag_stack, 0);
    output.strip_prefix('x').unwrap_or(&output).to_owned()
}

fn close_raw_tags(output: &mut String, stack: &mut Vec<(&'static str, usize)>, depth: usize) {
    while let Some(&(tag, opened_depth)) = stack.last() {
        if opened_depth < depth {
            break;
        }
        stack.pop();
        output.push_str(&format!("</{tag}>"));
    }
}

pub fn html_to_markup(html: &str) -> String {
    let mut output = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(start) = rest.find('<') {
        output.push_str(&escape_markup_text(&decode_entities(&rest[..start])));
        let after_open = &rest[start + 1..];
        if let Some(end) = after_open.find('>') {
            let raw_tag = &after_open[..end];
            match parse_allowed_tag(raw_tag) {
                Some(AllowedTag::Open("em")) | Some(AllowedTag::Open("i")) => output.push('*'),
                Some(AllowedTag::Close("em")) | Some(AllowedTag::Close("i")) => output.push('*'),
                Some(AllowedTag::Open("strong")) | Some(AllowedTag::Open("b")) => {
                    output.push_str("**")
                }
                Some(AllowedTag::Close("strong")) | Some(AllowedTag::Close("b")) => {
                    output.push_str("**")
                }
                Some(AllowedTag::Open(tag)) => output.push_str(&format!("<{tag}>")),
                Some(AllowedTag::Close(tag)) => output.push_str(&format!("</{tag}>")),
                None if is_line_break(raw_tag) => output.push('\n'),
                None => {
                    output.push_str("&lt;");
                    output.push_str(&escape_markup_text(&decode_entities(raw_tag)));
                    output.push_str("&gt;");
                }
            }
            rest = &after_open[end + 1..];
        } else {
            output.push_str("&lt;");
            output.push_str(&escape_markup_text(&decode_entities(after_open)));
            return output;
        }
    }
    output.push_str(&escape_markup_text(&decode_entities(rest)));
    output
}

/// Return visible text from inline XHTML while ignoring its tags.
pub fn html_plain_text(html: &str) -> String {
    let mut text = String::with_capacity(html.len());
    let mut in_tag = false;
    for ch in html.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => text.push(ch),
            _ => {}
        }
    }
    decode_entities(&text)
}

fn push_escaped(output: &mut String, text: &str) {
    for ch in text.chars() {
        match ch {
            '&' => output.push_str("&amp;"),
            '<' => output.push_str("&lt;"),
            '>' => output.push_str("&gt;"),
            _ => output.push(ch),
        }
    }
}

fn escape_markup_text(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    for ch in text.chars() {
        if matches!(ch, '*' | '_' | '`' | '[' | ']' | '\\') {
            output.push('\\');
        }
        output.push(ch);
    }
    output
}

#[derive(Clone, Copy)]
enum AllowedTag<'a> {
    Open(&'a str),
    Close(&'a str),
}

fn is_line_break(tag: &str) -> bool {
    tag.trim()
        .trim_end_matches('/')
        .trim_end()
        .eq_ignore_ascii_case("br")
}

fn parse_allowed_tag(raw: &str) -> Option<AllowedTag<'static>> {
    let tag = raw.trim();
    let (closing, name) = if let Some(name) = tag.strip_prefix('/') {
        (true, name.trim())
    } else {
        (false, tag)
    };
    let canonical = match name.to_ascii_lowercase().as_str() {
        "em" | "i" => "em",
        "strong" | "b" => "strong",
        "sup" => "sup",
        "sub" => "sub",
        _ => return None,
    };
    Some(if closing {
        AllowedTag::Close(canonical)
    } else {
        AllowedTag::Open(canonical)
    })
}

fn append_allowed_html(
    output: &mut String,
    raw: &str,
    stack: &mut Vec<(&'static str, usize)>,
    format_depth: usize,
) {
    let mut rest: &str = raw;
    while let Some(start) = rest.find('<') {
        push_escaped(output, &decode_entities(&rest[..start]));
        let after_open = &rest[start + 1..];
        let Some(end) = after_open.find('>') else {
            push_escaped(output, "<");
            push_escaped(output, after_open);
            return;
        };
        let tag_text = &after_open[..end];
        if is_line_break(tag_text) {
            output.push_str("<br />");
        } else if let Some(tag) = parse_allowed_tag(tag_text) {
            match tag {
                AllowedTag::Open(name @ ("sup" | "sub")) => {
                    stack.push((name, format_depth));
                    output.push_str(&format!("<{name}>"));
                }
                AllowedTag::Close(name @ ("sup" | "sub"))
                    if stack.last() == Some(&(name, format_depth)) =>
                {
                    stack.pop();
                    output.push_str(&format!("</{name}>"));
                }
                _ => {
                    push_escaped(output, &rest[start..start + end + 2]);
                }
            }
        } else {
            push_escaped(output, &rest[start..start + end + 2]);
        }
        rest = &after_open[end + 1..];
    }
    push_escaped(output, &decode_entities(rest));
}

fn decode_entities(value: &str) -> String {
    let mut output = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(start) = rest.find('&') {
        output.push_str(&rest[..start]);
        let after_amp = &rest[start + 1..];
        let Some(end) = after_amp.find(';') else {
            output.push('&');
            rest = after_amp;
            continue;
        };
        let entity = &after_amp[..end];
        if let Some(decoded) = decode_entity(entity) {
            output.push(decoded);
        } else {
            output.push('&');
            output.push_str(entity);
            output.push(';');
        }
        rest = &after_amp[end + 1..];
    }
    output.push_str(rest);
    output
}

fn decode_entity(entity: &str) -> Option<char> {
    match entity {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" | "#39" => Some('\''),
        "nbsp" => Some('\u{00a0}'),
        _ if entity.starts_with("#x") || entity.starts_with("#X") => {
            u32::from_str_radix(&entity[2..], 16)
                .ok()
                .and_then(char::from_u32)
        }
        _ if entity.starts_with('#') => entity[1..].parse::<u32>().ok().and_then(char::from_u32),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_emphasis_and_escaped_markers_render_safely() {
        assert_eq!(
            markup_to_html("**bold *italic* and \\*literal\\***"),
            "<strong>bold <em>italic</em> and *literal*</strong>"
        );
    }

    #[test]
    fn emphasis_round_trips_and_entities_decode_once() {
        let html = "<em>lean</em> <strong>đậm &amp; rõ</strong>";
        assert_eq!(markup_to_html(&html_to_markup(html)), html);
        assert_eq!(markup_to_html("A &amp; B &#x1F600;"), "A &amp; B 😀");
    }

    #[test]
    fn only_balanced_superscript_and_subscript_tags_pass_through() {
        assert_eq!(
            markup_to_html("x<sup>2</sup> + H<sub>2</sub>O"),
            "x<sup>2</sup> + H<sub>2</sub>O"
        );
        assert_eq!(
            markup_to_html("</sup><script>x</script>"),
            "&lt;/sup&gt;&lt;script&gt;x&lt;/script&gt;"
        );
        assert_eq!(markup_to_html("<sup>open"), "<sup>open</sup>");
        assert_eq!(
            markup_to_html("<sup>**cross</sup>ed**"),
            "<sup><strong>cross&lt;/sup&gt;ed</strong></sup>"
        );
        assert_eq!(
            markup_to_html("**bold <sup>open**"),
            "<strong>bold <sup>open</sup></strong>"
        );
    }

    #[test]
    fn editor_lines_keep_heading_list_and_link_text() {
        assert_eq!(
            markup_to_html("# Heading\n- Giá\n[link](https://example.com)"),
            "# Heading<br />- Giá<br />link"
        );
    }

    #[test]
    fn editable_line_breaks_roundtrip() {
        let html = "Dòng một<br />Dòng hai<br /><br />Dòng bốn";
        let markup = html_to_markup(html);
        assert_eq!(markup, "Dòng một\nDòng hai\n\nDòng bốn");
        assert_eq!(markup_to_html(&markup), html);
    }

    #[test]
    fn html_plain_text_decodes_entities_after_removing_tags() {
        assert_eq!(
            html_plain_text("<em>A&nbsp;&amp; &#x1F600;</em>"),
            "A\u{00a0}& 😀"
        );
    }
}
