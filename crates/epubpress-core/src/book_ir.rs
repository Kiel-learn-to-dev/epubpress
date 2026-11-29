use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct BookIR {
    pub metadata: BookMetadata,
    pub cover: Option<ImageAsset>,
    pub chapters: Vec<Chapter>,
    pub footnotes: Vec<Footnote>,
    pub assets: Vec<ImageAsset>,
    pub protected_terms: Vec<String>,
    pub stripped_artifacts: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BookMetadata {
    pub title: String,
    pub subtitle: Option<String>,
    pub authors: Vec<String>,
    pub language: String,
    pub publisher: Option<String>,
    pub series: Option<String>,
}

impl Default for BookMetadata {
    fn default() -> Self {
        Self {
            title: String::new(),
            subtitle: None,
            authors: Vec::new(),
            language: "vi".to_string(),
            publisher: None,
            series: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Chapter {
    pub id: String,
    pub title: String,
    pub blocks: Vec<Block>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Block {
    Heading {
        level: u8,
        text: String,
        id: String,
    },
    Paragraph {
        id: String,
        html_inline: String,
    },
    Blockquote {
        paragraphs: Vec<String>,
    },
    Verse {
        lines: Vec<String>,
    },
    List {
        ordered: bool,
        items: Vec<String>,
    },
    Table {
        headers: Vec<String>,
        rows: Vec<Vec<String>>,
    },
    Figure {
        asset_id: String,
        caption: Option<String>,
        alt: String,
    },
    SceneBreak,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Footnote {
    pub id: String,
    pub label: String,
    pub content_html: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImageAsset {
    pub id: String,
    pub media_type: String,
    pub data: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub sha256: String,
    pub excluded: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn book_ir_json_roundtrip() {
        let sample = BookIR {
            metadata: BookMetadata {
                title: "Sách Mẫu Tiếng Việt".to_string(),
                subtitle: Some("Bản kiểm thử".to_string()),
                authors: vec!["Nguyễn Văn A".to_string()],
                language: "vi".to_string(),
                publisher: Some("NXB Mẫu".to_string()),
                series: Some("Tuyển tập 1".to_string()),
            },
            cover: Some(ImageAsset {
                id: "cover".to_string(),
                media_type: "image/jpeg".to_string(),
                data: vec![0xFF, 0xD8, 0xFF],
                width: 758,
                height: 1024,
                sha256: "abc123".to_string(),
                excluded: false,
            }),
            chapters: vec![Chapter {
                id: "ch1".to_string(),
                title: "Chương 1".to_string(),
                blocks: vec![
                    Block::Heading {
                        level: 1,
                        text: "Mở đầu".to_string(),
                        id: "h1".to_string(),
                    },
                    Block::Paragraph {
                        id: "p1".to_string(),
                        html_inline: "Xin <strong>chào</strong> <em>thế giới</em>.".to_string(),
                    },
                    Block::Blockquote {
                        paragraphs: vec!["Trích dẫn hay.".to_string()],
                    },
                    Block::Verse {
                        lines: vec!["Trăm năm trong cõi người ta".to_string()],
                    },
                    Block::List {
                        ordered: true,
                        items: vec!["Mục một".to_string(), "Mục hai".to_string()],
                    },
                    Block::Table {
                        headers: vec!["Cột A".to_string(), "Cột B".to_string()],
                        rows: vec![vec!["1".to_string(), "2".to_string()]],
                    },
                    Block::Figure {
                        asset_id: "img1".to_string(),
                        caption: Some("Hình 1".to_string()),
                        alt: "Minh họa".to_string(),
                    },
                    Block::SceneBreak,
                ],
            }],
            footnotes: vec![Footnote {
                id: "fn1".to_string(),
                label: "1".to_string(),
                content_html: "Chú thích số 1.".to_string(),
            }],
            assets: vec![ImageAsset {
                id: "img1".to_string(),
                media_type: "image/png".to_string(),
                data: vec![0x89, 0x50, 0x4E, 0x47],
                width: 400,
                height: 300,
                sha256: "def456".to_string(),
                excluded: false,
            }],
            protected_terms: vec!["Boox Savi 6S".to_string()],
            stripped_artifacts: vec!["Trang 1".to_string()],
        };

        let json = serde_json::to_string(&sample).expect("serialize BookIR");
        let restored: BookIR = serde_json::from_str(&json).expect("deserialize BookIR");
        assert_eq!(sample, restored);
    }
}
