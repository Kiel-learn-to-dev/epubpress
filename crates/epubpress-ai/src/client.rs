use std::sync::Arc;
use std::time::Duration;

use serde::Deserialize;
use serde_json::json;
use tokio::sync::Semaphore;

use crate::error::AiError;

const REQUEST_TIMEOUT_SECS: u64 = 120;
const MAX_RETRIES: usize = 2;

#[derive(Clone)]
pub struct FlmClient {
    base_url: String,
    http: reqwest::Client,
    semaphore: Arc<Semaphore>,
}

#[derive(Deserialize)]
struct ModelsResp {
    data: Vec<ModelItem>,
}

#[derive(Deserialize)]
struct ModelItem {
    id: String,
}

#[derive(Deserialize)]
struct ChatResp {
    choices: Vec<ChatChoice>,
}

#[derive(Deserialize)]
struct ChatChoice {
    message: ChatMessage,
}

#[derive(Deserialize)]
struct ChatMessage {
    content: Option<String>,
}

impl FlmClient {
    pub fn new(base_url: impl Into<String>) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(REQUEST_TIMEOUT_SECS))
            .build()
            .expect("build reqwest client");
        Self {
            base_url: base_url.into().trim_end_matches('/').to_string(),
            http,
            semaphore: Arc::new(Semaphore::new(1)), // concurrency = 1 cho NPU XDNA 2
        }
    }

    pub async fn list_models(&self) -> Result<Vec<String>, AiError> {
        let url = format!("{}/models", self.base_url);
        let resp = self.http.get(&url).send().await?;
        let status = resp.status();
        if !status.is_success() {
            return Err(AiError::ServerError(
                status.as_u16(),
                resp.text().await.unwrap_or_default(),
            ));
        }
        let parsed: ModelsResp = resp.json().await?;
        Ok(parsed.data.into_iter().map(|m| m.id).collect())
    }

    pub async fn chat_completion(
        &self,
        model: &str,
        system_prompt: &str,
        user_prompt: &str,
    ) -> Result<String, AiError> {
        let payload = json!({
            "model": model,
            "temperature": 0.05,
            "top_p": 0.9,
            "stream": false,
            "think": false,
            "messages": [
                { "role": "system", "content": system_prompt },
                { "role": "user", "content": user_prompt }
            ]
        });
        self.send_chat_with_retry(payload).await
    }

    /// Gửi 1 trang ảnh base64 stateless sang VLM (FastFlowLM) để OCR sang Markdown (Phase 6 v2).
    pub async fn vision_ocr_page(
        &self,
        model: &str,
        image_base64: &str,
    ) -> Result<String, AiError> {
        let payload = json!({
            "model": model,
            "temperature": 0.05,
            "top_p": 0.9,
            "stream": false,
            "think": false,
            "messages": [
                {
                    "role": "system",
                    "content": "Chuyển ảnh trang tài liệu sang Markdown sạch, giữ đúng tiêu đề, bảng biểu và dấu tiếng Việt. Chỉ trả về nội dung Markdown."
                },
                {
                    "role": "user",
                    "content": [
                        { "type": "text", "text": "OCR trang này sang Markdown:" },
                        { "type": "image_url", "image_url": { "url": format!("data:image/jpeg;base64,{image_base64}") } }
                    ]
                }
            ]
        });
        self.send_chat_with_retry(payload).await
    }

    async fn send_chat_with_retry(&self, payload: serde_json::Value) -> Result<String, AiError> {
        let _permit = self.semaphore.acquire().await.expect("semaphore open");
        let url = format!("{}/chat/completions", self.base_url);

        let mut last_err = None;
        for attempt in 0..=MAX_RETRIES {
            match self.http.post(&url).json(&payload).send().await {
                Ok(resp) if resp.status().is_success() => {
                    let parsed: ChatResp = resp.json().await?;
                    let content = parsed
                        .choices
                        .into_iter()
                        .next()
                        .and_then(|c| c.message.content)
                        .ok_or(AiError::EmptyResponse)?;
                    return Ok(content);
                }
                Ok(resp) => {
                    let code = resp.status().as_u16();
                    let body = resp.text().await.unwrap_or_default();
                    last_err = Some(AiError::ServerError(code, body));
                }
                Err(e) => {
                    last_err = Some(AiError::Http(e));
                }
            }
            if attempt < MAX_RETRIES {
                tokio::time::sleep(Duration::from_millis(200 * (attempt as u64 + 1))).await;
            }
        }
        Err(last_err.unwrap_or(AiError::EmptyResponse))
    }
}

#[cfg(test)]
mod tests {
    use wiremock::matchers::{body_partial_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::*;

    #[tokio::test]
    async fn flm_list_models_and_explicit_params() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/models"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "data": [{"id": "gemma3:4b"}]
            })))
            .mount(&server)
            .await;

        Mock::given(method("POST"))
            .and(path("/chat/completions"))
            .and(body_partial_json(json!({
                "temperature": 0.05,
                "top_p": 0.9,
                "stream": false,
                "think": false
            })))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "choices": [{"message": {"content": "OK"}}]
            })))
            .mount(&server)
            .await;

        let client = FlmClient::new(server.uri());
        assert_eq!(client.list_models().await.unwrap(), vec!["gemma3:4b"]);
        assert_eq!(
            client
                .chat_completion("gemma3:4b", "sys", "usr")
                .await
                .unwrap(),
            "OK"
        );
    }
}
