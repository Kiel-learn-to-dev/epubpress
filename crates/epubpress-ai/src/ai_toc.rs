use epubpress_core::{Block, BookIR};
use serde::Deserialize;

use crate::client::FlmClient;
use crate::error::AiError;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct SuggestedChapterBreak {
    pub paragraph_id: String,
    pub suggested_title: String,
    pub level: u8,
}

#[derive(Deserialize)]
struct TocResp {
    breaks: Vec<SuggestedChapterBreak>,
}

/// Lớp 3A: Lọc ứng viên < 90 ký tự đứng độc lập không dấu chấm cuối, cắt batch tối đa 50 dòng/request.
pub async fn suggest_toc_layer_3a(
    client: &FlmClient,
    model: &str,
    ir: &BookIR,
) -> Result<Vec<SuggestedChapterBreak>, AiError> {
    let mut candidates: Vec<(String, String)> = Vec::new();
    for ch in &ir.chapters {
        for block in &ch.blocks {
            if let Block::Paragraph { id, html_inline } = block {
                let s = html_inline.trim();
                let len = s.chars().count();
                if len > 2
                    && len < 90
                    && !s.ends_with('.')
                    && !s.ends_with('?')
                    && !s.ends_with('!')
                {
                    candidates.push((id.clone(), s.to_string()));
                }
            }
        }
    }

    let mut all_breaks = Vec::new();
    for batch in candidates.chunks(50) {
        let lines = batch
            .iter()
            .map(|(id, text)| format!("{id}: {text}"))
            .collect::<Vec<_>>()
            .join("\n");
        let raw = client
            .chat_completion(
                model,
                "Chọn các dòng là tiêu đề chương. Trả về JSON: {\"breaks\":[{\"paragraph_id\":\"...\",\"suggested_title\":\"...\",\"level\":1}]}",
                &lines,
            )
            .await?;
        if let Ok(parsed) = serde_json::from_str::<TocResp>(raw.trim()) {
            all_breaks.extend(parsed.breaks);
        }
    }
    Ok(all_breaks)
}

/// Lớp 3B (Opt-in): Cắt theo cụm ~3.500 từ, trích ~250 từ đầu + ~100 từ cuối gửi sang FLM đặt tên chương.
pub async fn suggest_toc_layer_3b(
    client: &FlmClient,
    model: &str,
    ir: &BookIR,
) -> Result<Vec<SuggestedChapterBreak>, AiError> {
    let mut flat: Vec<(String, String)> = Vec::new();
    for ch in &ir.chapters {
        for block in &ch.blocks {
            if let Block::Paragraph { id, html_inline } = block {
                flat.push((id.clone(), html_inline.clone()));
            }
        }
    }

    let mut breaks = Vec::new();
    let mut word_acc = 0usize;
    let mut seg_start_id = String::new();
    let mut seg_words: Vec<String> = Vec::new();

    for (id, text) in flat {
        if seg_start_id.is_empty() {
            seg_start_id = id.clone();
        }
        let words: Vec<String> = text.split_whitespace().map(str::to_string).collect();
        word_acc += words.len();
        seg_words.extend(words);

        if word_acc >= 3500 {
            if let Some(title) = ask_segment_title(client, model, &seg_words).await? {
                breaks.push(SuggestedChapterBreak {
                    paragraph_id: std::mem::take(&mut seg_start_id),
                    suggested_title: format!("[AI đề xuất] {title}"),
                    level: 1,
                });
            }
            seg_words.clear();
            word_acc = 0;
        }
    }

    if !seg_words.is_empty() && !seg_start_id.is_empty() {
        if let Some(title) = ask_segment_title(client, model, &seg_words).await? {
            breaks.push(SuggestedChapterBreak {
                paragraph_id: seg_start_id,
                suggested_title: format!("[AI đề xuất] {title}"),
                level: 1,
            });
        }
    }

    Ok(breaks)
}

async fn ask_segment_title(
    client: &FlmClient,
    model: &str,
    words: &[String],
) -> Result<Option<String>, AiError> {
    let head = words
        .iter()
        .take(250)
        .cloned()
        .collect::<Vec<_>>()
        .join(" ");
    let tail = if words.len() > 250 {
        words
            .iter()
            .skip(words.len().saturating_sub(100))
            .cloned()
            .collect::<Vec<_>>()
            .join(" ")
    } else {
        String::new()
    };
    let prompt = format!("Đoạn đầu:\n{head}\n\nĐoạn cuối:\n{tail}");
    let title = client
        .chat_completion(
            model,
            "Đặt 1 tiêu đề chương tiếng Việt ngắn gọn (< 10 từ), chỉ trả về đúng tiêu đề.",
            &prompt,
        )
        .await?;
    let trimmed = title.trim().to_string();
    Ok((!trimmed.is_empty()).then_some(trimmed))
}
