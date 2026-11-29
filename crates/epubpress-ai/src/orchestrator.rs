use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use epubpress_core::{Block, BookIR, CheckpointDb, JobStatus, UnitStatus, UnitType};

use crate::chunker::{build_micro_batches, extract_last_sentences};
use crate::client::FlmClient;
use crate::error::AiError;
use crate::guardrail::evaluate_ai_response;
use crate::prompt::{build_proofread_user_prompt, PROOFREAD_SYSTEM_PROMPT};
use crate::protected_terms::filter_terms_for_chunk;

pub async fn run_ai_proofread_with_checkpoint(
    db: &CheckpointDb,
    file_hash: &str,
    ir: &mut BookIR,
    client: &FlmClient,
    model: &str,
    cancel_flag: Arc<AtomicBool>,
    on_progress: impl Fn(u32, u32, u32) + Send + Sync,
) -> Result<(), AiError> {
    let mut paragraphs: Vec<(String, String)> = Vec::new();
    for ch in &ir.chapters {
        for block in &ch.blocks {
            if let Block::Paragraph { id, html_inline } = block {
                paragraphs.push((id.clone(), html_inline.clone()));
            }
        }
    }

    let chunks = build_micro_batches(&paragraphs, 800);
    let total_units = chunks.len() as u32;
    let sources: Vec<(u32, String)> = chunks
        .iter()
        .map(|c| {
            (
                c.unit_index,
                serde_json::to_string(&c.paragraphs).unwrap_or_default(),
            )
        })
        .collect();
    db.init_units(file_hash, UnitType::EpubChunk, &sources)?;
    db.update_job_status(file_hash, JobStatus::Running, None)?;

    let pending = db.get_pending_units(file_hash)?;
    let mut done_count = total_units.saturating_sub(pending.len() as u32);
    let mut flagged_count = db.get_flagged_units(file_hash)?.len() as u32;
    let mut prev_overlap = String::new();

    for unit in pending {
        if cancel_flag.load(Ordering::Relaxed) {
            db.update_job_status(file_hash, JobStatus::Paused, None)?;
            return Ok(());
        }

        let Some(chunk) = chunks.get(unit.unit_index as usize) else {
            continue;
        };
        let mut active_chunk = chunk.clone();
        if !prev_overlap.is_empty() {
            active_chunk.overlap_context = prev_overlap.clone();
        }
        let terms = filter_terms_for_chunk(&ir.protected_terms, &active_chunk);
        let user_prompt = build_proofread_user_prompt(&active_chunk, &terms);

        let raw = client
            .chat_completion(model, PROOFREAD_SYSTEM_PROMPT, &user_prompt)
            .await
            .unwrap_or_default();
        let audits = evaluate_ai_response(&active_chunk.paragraphs, &raw, 0.15);

        let flagged_ids: Vec<String> = audits
            .iter()
            .filter(|a| a.needs_review)
            .map(|a| a.p_id.clone())
            .collect();
        let max_diff = audits.iter().map(|a| a.diff_ratio).fold(0.0f64, f64::max);
        let status = if flagged_ids.is_empty() {
            UnitStatus::Done
        } else {
            flagged_count += 1;
            UnitStatus::Flagged
        };

        let out_pairs: Vec<(String, String)> = audits
            .iter()
            .map(|a| (a.p_id.clone(), a.final_text.clone()))
            .collect();
        let joined = out_pairs
            .iter()
            .map(|(_, t)| t.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        prev_overlap = extract_last_sentences(&joined, 3);

        db.save_unit_result(
            file_hash,
            unit.unit_index,
            status,
            &serde_json::to_string(&out_pairs)?,
            max_diff,
            &flagged_ids,
        )?;
        done_count += 1;
        db.update_job_progress(file_hash, done_count, flagged_count)?;
        on_progress(done_count, total_units, flagged_count);
    }

    // Áp dụng toàn bộ kết quả từ SQLite lên BookIR
    let mut final_map: HashMap<String, String> = HashMap::new();
    for u in db.get_all_units_ordered(file_hash)? {
        if let Some(out) = u.output_text {
            if let Ok(pairs) = serde_json::from_str::<Vec<(String, String)>>(&out) {
                for (pid, txt) in pairs {
                    final_map.insert(pid, txt);
                }
            }
        }
    }
    for ch in &mut ir.chapters {
        for block in &mut ch.blocks {
            if let Block::Paragraph { id, html_inline } = block {
                if let Some(updated) = final_map.get(id) {
                    *html_inline = updated.clone();
                }
            }
        }
    }

    db.update_job_status(file_hash, JobStatus::Completed, None)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use epubpress_core::{Chapter, JobRecord};
    use serde_json::json;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::*;

    #[tokio::test]
    async fn ai_orchestrator_runs_and_completes_with_mock_server() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/chat/completions"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "choices": [{
                    "message": {
                        "content": r#"{"items":[{"p_id":"p1","text":"Xin chào Việt Nam."}]}"#
                    }
                }]
            })))
            .mount(&server)
            .await;

        let db = CheckpointDb::open_in_memory().unwrap();
        db.upsert_job(&JobRecord {
            file_hash: "h1".into(),
            file_path: "a.epub".into(),
            file_name: "a.epub".into(),
            source_format: "epub".into(),
            pipeline_mode: "recook_ai".into(),
            status: JobStatus::Queued,
            total_units: 1,
            done_units: 0,
            flagged_units: 0,
            preset_json: "{}".into(),
            output_path: None,
            error_message: None,
            created_at: 1,
            updated_at: 1,
        })
        .unwrap();

        let mut ir = BookIR {
            chapters: vec![Chapter {
                id: "c1".into(),
                title: "C1".into(),
                blocks: vec![Block::Paragraph {
                    id: "p1".into(),
                    html_inline: "Xin chao Việt Nam.".into(),
                }],
            }],
            ..Default::default()
        };

        let client = FlmClient::new(server.uri());
        run_ai_proofread_with_checkpoint(
            &db,
            "h1",
            &mut ir,
            &client,
            "gemma3:4b",
            Arc::new(AtomicBool::new(false)),
            |_, _, _| {},
        )
        .await
        .unwrap();

        assert_eq!(
            ir.chapters[0].blocks[0],
            Block::Paragraph {
                id: "p1".into(),
                html_inline: "Xin chào Việt Nam.".into(),
            }
        );
        assert_eq!(
            db.get_job("h1").unwrap().unwrap().status,
            JobStatus::Completed
        );
    }
}
