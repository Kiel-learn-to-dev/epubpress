use serde_json::json;

use crate::chunker::TextChunk;

/// System prompt siêu gọn (< 120 tokens) cố định để NPU tận dụng prefix cache.
pub const PROOFREAD_SYSTEM_PROMPT: &str = "\
Bạn là biên tập viên hiệu đính chính tả và dấu tiếng Việt. \
Chỉ sửa lỗi chính tả, lỗi OCR và dấu câu rõ ràng; KHÔNG viết lại câu, KHÔNG thêm bớt ý. \
Trả về duy nhất JSON: {\"items\":[{\"p_id\":\"...\",\"text\":\"...\"}]} khớp đủ mọi p_id.";

pub fn build_proofread_user_prompt(chunk: &TextChunk, active_terms: &[String]) -> String {
    let mut prompt = String::new();
    if !chunk.overlap_context.is_empty() {
        prompt.push_str("Ngữ cảnh tham khảo (CHỈ ĐỌC, không sửa, không lặp lại):\n");
        prompt.push_str(&chunk.overlap_context);
        prompt.push_str("\n\n");
    }
    if !active_terms.is_empty() {
        prompt.push_str("Thuật ngữ/tên riêng giữ nguyên, không tự sửa: ");
        prompt.push_str(&active_terms.join(", "));
        prompt.push_str("\n\n");
    }
    let items: Vec<_> = chunk
        .paragraphs
        .iter()
        .map(|(id, text)| json!({ "p_id": id, "text": text }))
        .collect();
    prompt.push_str("Hiệu đính JSON sau:\n");
    prompt.push_str(&serde_json::to_string(&json!({ "items": items })).unwrap_or_default());
    prompt
}
