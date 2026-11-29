use crate::chunker::TextChunk;

/// Lọc động chỉ giữ những tên riêng/thuật ngữ thực sự xuất hiện trong cụm hiện tại.
pub fn filter_terms_for_chunk(all_terms: &[String], chunk: &TextChunk) -> Vec<String> {
    let combined = chunk
        .paragraphs
        .iter()
        .map(|(_, t)| t.to_lowercase())
        .collect::<Vec<_>>()
        .join(" ");

    all_terms
        .iter()
        .filter(|term| {
            let needle = term.trim().to_lowercase();
            !needle.is_empty() && combined.contains(&needle)
        })
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_only_present_terms() {
        let chunk = TextChunk {
            unit_index: 0,
            overlap_context: String::new(),
            paragraphs: vec![("p1".into(), "Máy Boox Savi 6S chạy FastFlowLM.".into())],
            estimated_input_tokens: 20,
        };
        let all = vec![
            "Boox Savi 6S".into(),
            "Kindle Scribe".into(),
            "FastFlowLM".into(),
        ];
        assert_eq!(
            filter_terms_for_chunk(&all, &chunk),
            vec!["Boox Savi 6S", "FastFlowLM"]
        );
    }
}
