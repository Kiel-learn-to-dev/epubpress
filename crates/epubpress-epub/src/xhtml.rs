use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use regex::Regex;

use epubpress_core::{escape_xml, Block, BookIR, Chapter};

use crate::toc_builder::TocEntry;

pub fn render_toc_page_xhtml(book_title: &str, entries: &[TocEntry]) -> String {
    let items: String = entries
        .iter()
        .map(|e| {
            format!(
                "    <li><a href=\"{}\">{}</a></li>\n",
                e.href,
                escape_xml(&e.title)
            )
        })
        .collect();
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<html xmlns="http://www.w3.org/1999/xhtml" xml:lang="vi" lang="vi">
<head>
  <title>Mục lục — {title}</title>
  <link rel="stylesheet" type="text/css" href="style.css"/>
</head>
<body>
  <h1>Mục lục</h1>
  <ol>
{items}  </ol>
</body>
</html>"#,
        title = escape_xml(book_title),
    )
}

pub fn render_cover_xhtml(cover_href: &str, title: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<html xmlns="http://www.w3.org/1999/xhtml" xml:lang="vi" lang="vi">
<head>
  <title>Bìa sách — {title}</title>
  <style>body {{ margin: 0; padding: 0; text-align: center; }} img {{ max-width: 100%; max-height: 100vh; }}</style>
</head>
<body>
  <figure><img src="{cover_href}" alt="{title}"/></figure>
</body>
</html>"#,
        title = escape_xml(title),
    )
}

pub fn render_titlepage_xhtml(ir: &BookIR) -> String {
    let authors = if ir.metadata.authors.is_empty() {
        String::new()
    } else {
        format!(
            "<p class=\"author\">{}</p>",
            escape_xml(&ir.metadata.authors.join(", "))
        )
    };
    let subtitle = ir
        .metadata
        .subtitle
        .as_ref()
        .map(|s| format!("<h2>{}</h2>", escape_xml(s)))
        .unwrap_or_default();
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<html xmlns="http://www.w3.org/1999/xhtml" xml:lang="vi" lang="vi">
<head>
  <title>{title}</title>
  <link rel="stylesheet" type="text/css" href="style.css"/>
</head>
<body>
  <h1>{title}</h1>
  {subtitle}
  {authors}
</body>
</html>"#,
        title = escape_xml(&ir.metadata.title),
    )
}

static NOTEREF_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r##"<a epub:type="noteref" href="#?([^"]*)">(.*?)</a>"##).expect("valid NOTEREF_RE")
});

/// Trỏ noteref về `endnotes.xhtml#id` (pop-up footnote EPUB 3); noteref mồ côi bị gỡ link, giữ chữ.
fn link_noterefs(html: &str, footnote_ids: &HashSet<String>) -> String {
    NOTEREF_RE
        .replace_all(html, |c: &regex::Captures<'_>| {
            let id = c[1].rsplit('#').next().unwrap_or("");
            if footnote_ids.contains(id) {
                format!(
                    r##"<a epub:type="noteref" href="endnotes.xhtml#{id}">{}</a>"##,
                    &c[2]
                )
            } else {
                c[2].to_string()
            }
        })
        .into_owned()
}

pub fn render_chapter_xhtml(
    ch: &Chapter,
    lang: &str,
    asset_hrefs: &HashMap<String, String>,
    footnote_ids: &HashSet<String>,
) -> String {
    let mut body = String::new();
    for block in &ch.blocks {
        match block {
            Block::Heading { level, text, id } => {
                let lvl = (*level).clamp(1, 6);
                body.push_str(&format!(
                    "  <h{lvl} id=\"{id}\">{}</h{lvl}>\n",
                    escape_xml(text)
                ));
            }
            Block::Paragraph { id, html_inline } => {
                body.push_str(&format!(
                    "  <p id=\"{id}\">{}</p>\n",
                    link_noterefs(html_inline, footnote_ids)
                ));
            }
            Block::Blockquote { paragraphs } => {
                body.push_str("  <blockquote>\n");
                for p in paragraphs {
                    body.push_str(&format!("    <p>{p}</p>\n"));
                }
                body.push_str("  </blockquote>\n");
            }
            Block::Verse { lines } => {
                body.push_str("  <div class=\"verse\">\n");
                for line in lines {
                    body.push_str(&format!("    <p>{}</p>\n", escape_xml(line)));
                }
                body.push_str("  </div>\n");
            }
            Block::List { ordered, items } => {
                let tag = if *ordered { "ol" } else { "ul" };
                body.push_str(&format!("  <{tag}>\n"));
                for item in items {
                    body.push_str(&format!("    <li>{item}</li>\n"));
                }
                body.push_str(&format!("  </{tag}>\n"));
            }
            Block::Table { headers, rows } => {
                body.push_str("  <table>\n");
                if !headers.is_empty() {
                    body.push_str("    <thead><tr>");
                    for h in headers {
                        body.push_str(&format!("<th>{}</th>", escape_xml(h)));
                    }
                    body.push_str("</tr></thead>\n");
                }
                body.push_str("    <tbody>\n");
                for row in rows {
                    body.push_str("      <tr>");
                    for cell in row {
                        body.push_str(&format!("<td>{}</td>", escape_xml(cell)));
                    }
                    body.push_str("</tr>\n");
                }
                body.push_str("    </tbody>\n  </table>\n");
            }
            Block::Figure {
                asset_id,
                caption,
                alt,
            } => {
                let href = asset_hrefs
                    .get(asset_id)
                    .map(String::as_str)
                    .unwrap_or("images/missing.jpg");
                body.push_str(&format!(
                    "  <figure><img src=\"{href}\" alt=\"{}\"/>",
                    escape_xml(alt)
                ));
                if let Some(cap) = caption {
                    body.push_str(&format!("<figcaption>{}</figcaption>", escape_xml(cap)));
                }
                body.push_str("</figure>\n");
            }
            Block::SceneBreak => {
                body.push_str("  <hr class=\"scene-break\"/>\n");
            }
        }
    }

    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops" xml:lang="{lang}" lang="{lang}">
<head>
  <title>{title}</title>
  <link rel="stylesheet" type="text/css" href="style.css"/>
</head>
<body>
{body}</body>
</html>"#,
        title = escape_xml(&ch.title),
    )
}

pub fn render_endnotes_xhtml(ir: &BookIR) -> String {
    let mut notes = String::new();
    for fn_item in &ir.footnotes {
        notes.push_str(&format!(
            "  <aside epub:type=\"footnote\" id=\"{}\"><p><strong>[{}]</strong> {}</p></aside>\n",
            fn_item.id,
            escape_xml(&fn_item.label),
            fn_item.content_html
        ));
    }
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops" xml:lang="vi" lang="vi">
<head>
  <title>Chú thích</title>
  <link rel="stylesheet" type="text/css" href="style.css"/>
</head>
<body>
  <h1>Chú thích</h1>
{notes}</body>
</html>"#
    )
}
