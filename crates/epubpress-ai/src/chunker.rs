#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextChunk {
    pub unit_index: u32,
    pub overlap_context: String,
    pub paragraphs: Vec<(String, String)>,
    pub estimated_input_tokens: usize,
}

/// Ước lượng token an toàn cho tiếng Việt (~1.7 token / từ).
pub fn estimate_vn_tokens(text: &str) -> usize {
    let words = text.split_whitespace().count();
    ((words as f64) * 1.7).ceil() as usize
}

/// Lấy 2–3 câu cuối làm ngữ cảnh tham khảo (chỉ đọc) cho cụm tiếp theo.
pub fn extract_last_sentences(text: &str, count: usize) -> String {
    let mut parts: Vec<&str> = text
        .split_inclusive(['.', '?', '!', '…'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if parts.len() > count {
        parts = parts.split_off(parts.len() - count);
    }
    parts.join(" ")
}

/// Cắt văn bản theo ranh giới `<p>` với ngân sách cứng `hard_cap_tokens` (mặc định 800).
pub fn build_micro_batches(
    paragraphs: &[(String, String)],
    hard_cap_tokens: usize,
) -> Vec<TextChunk> {
    let cap = hard_cap_tokens.max(100);
    let mut chunks = Vec::new();
    let mut cur_paras: Vec<(String, String)> = Vec::new();
    let mut cur_tokens = 0usize;
    let mut prev_tail = String::new();

    for (pid, text) in paragraphs {
        let p_tokens = estimate_vn_tokens(text).max(1);
        if !cur_paras.is_empty() && cur_tokens + p_tokens > cap {
            let joined = cur_paras
                .iter()
                .map(|(_, t)| t.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            chunks.push(TextChunk {
                unit_index: chunks.len() as u32,
                overlap_context: prev_tail,
                paragraphs: std::mem::take(&mut cur_paras),
                estimated_input_tokens: cur_tokens,
            });
            prev_tail = extract_last_sentences(&joined, 3);
            cur_tokens = 0;
        }
        cur_paras.push((pid.clone(), text.clone()));
        cur_tokens += p_tokens;
    }

    if !cur_paras.is_empty() {
        chunks.push(TextChunk {
            unit_index: chunks.len() as u32,
            overlap_context: prev_tail,
            paragraphs: cur_paras,
            estimated_input_tokens: cur_tokens,
        });
    }

    chunks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunker_respects_800_token_hard_cap_and_overlap() {
        let paras: Vec<(String, String)> = (1..=30)
            .map(|i| {
                (
                    format!("p_{i}"),
                    format!("Đây là câu số một của đoạn {i}. Đây là câu số hai để kiểm tra độ dài. Đây là câu ba kết thúc đoạn."),
                )
            })
            .collect();
        let chunks = build_micro_batches(&paras, 800);
        assert!(chunks.len() >= 2);
        for c in &chunks {
            assert!(c.estimated_input_tokens <= 800);
        }
        assert!(chunks[0].overlap_context.is_empty());
        assert!(!chunks[1].overlap_context.is_empty());
    }
}
