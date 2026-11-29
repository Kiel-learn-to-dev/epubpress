use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use epubpress_ai::FlmClient;
use epubpress_core::{CheckpointDb, UnitStatus, UnitType};
use tokio::sync::mpsc;

use crate::error::PdfError;

pub struct OcrPageInput {
    pub page_index: u32,
    pub grayscale_jpeg_bytes: Vec<u8>,
}

/// Worker VLM OCR dùng bounded channel `capacity = 4`, gọi FastFlowLM tuần tự 1 trang/request
/// và lưu kết quả Markdown từng trang vào SQLite (`unit_type = 'pdf_page'`).
pub async fn run_vlm_ocr_pages(
    db: &CheckpointDb,
    file_hash: &str,
    pages: Vec<OcrPageInput>,
    client: &FlmClient,
    model: &str,
) -> Result<Vec<String>, PdfError> {
    let sources: Vec<(u32, String)> = pages
        .iter()
        .map(|p| (p.page_index, format!("pdf_page_{}", p.page_index)))
        .collect();
    db.init_units(file_hash, UnitType::PdfPage, &sources)?;

    let pending_indices: std::collections::HashSet<u32> = db
        .get_pending_units(file_hash)?
        .into_iter()
        .map(|u| u.unit_index)
        .collect();

    let (tx, mut rx) = mpsc::channel::<OcrPageInput>(4);
    let producer = tokio::spawn(async move {
        for p in pages {
            if pending_indices.contains(&p.page_index) && tx.send(p).await.is_err() {
                break;
            }
        }
    });

    while let Some(page) = rx.recv().await {
        let b64 = STANDARD.encode(&page.grayscale_jpeg_bytes);
        let md = client.vision_ocr_page(model, &b64).await?;
        db.save_unit_result(file_hash, page.page_index, UnitStatus::Done, &md, 0.0, &[])?;
    }
    let _ = producer.await;

    let ordered = db.get_all_units_ordered(file_hash)?;
    Ok(ordered
        .into_iter()
        .map(|u| u.output_text.unwrap_or_default())
        .collect())
}
