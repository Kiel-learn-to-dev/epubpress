use std::collections::HashMap;

use epubpress_core::normalize_nfc;
use serde::Deserialize;

#[derive(Debug, Clone, PartialEq)]
pub struct ParagraphAudit {
    pub p_id: String,
    pub final_text: String,
    pub ai_suggested_text: Option<String>,
    pub diff_ratio: f64,
    pub needs_review: bool,
}

#[derive(Deserialize)]
struct AiOutputEnvelope {
    items: Vec<AiOutputItem>,
}

#[derive(Deserialize)]
struct AiOutputItem {
    p_id: String,
    text: String,
}

/// Map JSON 1-1 theo `p_id`, đo Levenshtein từng đoạn `<p>`.
/// Nếu JSON gãy, thiếu `p_id`, hoặc `diff > max_diff_ratio` (0.15) → giữ nguyên bản gốc & gắn cờ vàng.
pub fn evaluate_ai_response(
    original_paragraphs: &[(String, String)],
    raw_ai_output: &str,
    max_diff_ratio: f64,
) -> Vec<ParagraphAudit> {
    let cleaned = strip_json_fences(raw_ai_output);
    let parsed_map: HashMap<String, String> = serde_json::from_str::<AiOutputEnvelope>(cleaned)
        .map(|env| {
            env.items
                .into_iter()
                .map(|item| (item.p_id, normalize_nfc(&item.text)))
                .collect()
        })
        .unwrap_or_default();

    original_paragraphs
        .iter()
        .map(|(pid, orig)| {
            let orig_nfc = normalize_nfc(orig);
            match parsed_map.get(pid) {
                Some(edited) => {
                    let sim = strsim::normalized_levenshtein(&orig_nfc, edited);
                    let diff = (1.0 - sim).clamp(0.0, 1.0);
                    if diff > max_diff_ratio {
                        ParagraphAudit {
                            p_id: pid.clone(),
                            final_text: orig_nfc,
                            ai_suggested_text: Some(edited.clone()),
                            diff_ratio: diff,
                            needs_review: true,
                        }
                    } else {
                        ParagraphAudit {
                            p_id: pid.clone(),
                            final_text: edited.clone(),
                            ai_suggested_text: Some(edited.clone()),
                            diff_ratio: diff,
                            needs_review: false,
                        }
                    }
                }
                None => ParagraphAudit {
                    p_id: pid.clone(),
                    final_text: orig_nfc,
                    ai_suggested_text: None,
                    diff_ratio: 1.0,
                    needs_review: true,
                },
            }
        })
        .collect()
}

fn strip_json_fences(raw: &str) -> &str {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("```json") {
        rest.trim_end_matches("```").trim()
    } else if let Some(rest) = trimmed.strip_prefix("```") {
        rest.trim_end_matches("```").trim()
    } else {
        trimmed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guardrail_accepts_minor_fix_and_flags_hallucination() {
        let orig = vec![
            ("p1".into(), "Hôm nay trờ rất đẹp và trong lành.".into()),
            ("p2".into(), "Tôi đi học mỗi sáng.".into()),
        ];
        let ai_json = r#"```json
        {"items":[
            {"p_id":"p1","text":"Hôm nay trời rất đẹp và trong lành."},
            {"p_id":"p2","text":"Một câu hoàn toàn bịa đặt khác hẳn bản gốc ban đầu."}
        ]}
        ```"#;
        let audits = evaluate_ai_response(&orig, ai_json, 0.15);
        assert!(!audits[0].needs_review);
        assert_eq!(audits[0].final_text, "Hôm nay trời rất đẹp và trong lành.");
        assert!(audits[1].needs_review);
        assert_eq!(audits[1].final_text, "Tôi đi học mỗi sáng.");
    }

    #[test]
    fn guardrail_handles_broken_json_without_panicking() {
        let orig = vec![("p1".into(), "Nguyên bản.".into())];
        let audits = evaluate_ai_response(&orig, "{broken json", 0.15);
        assert!(audits[0].needs_review);
        assert_eq!(audits[0].final_text, "Nguyên bản.");
    }
}
