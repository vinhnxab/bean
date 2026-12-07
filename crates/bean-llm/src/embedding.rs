//! Sinh vector nhúng cho hybrid search pgvector (M34, D31.x).
//!
//! # Trait [`Embedder`] (DIP)
//!
//! `bean-memory` chỉ phụ thuộc trait này — client HTTP cụ thể nằm ở đây (cùng crate
//! với [`LlmProvider`], vì cũng là hợp đồng "gọi ra ngoài máy"). Lỗi nhúng **không
//! bao giờ được phép làm hỏng run**: người gọi (store) dùng best-effort — ghi nhớ/
//! tin nhắn vẫn lưu với embedding NULL, search tự quay về FTS.
//!
//! # [`NimEmbedder`]
//!
//! NVIDIA NIM là endpoint `/embeddings` OpenAI-compat duy nhất trong số các profile
//! đang có (OpenRouter/AMD chỉ có chat — kiểm chứng 2026-12-07). Khác OpenAI thuần:
//! model asymmetric **bắt buộc** kèm `input_type` (`query` cho câu tìm kiếm,
//! `passage` cho dữ liệu lưu) — thiếu là 400.

use std::time::Duration;

use async_trait::async_trait;
use secrecy::{ExposeSecret, SecretString};

use crate::LlmError;
use crate::http;

/// Timeout một lượt gọi embeddings — nhúng là thao tác ngắn (model nhỏ, input đã cắt),
/// không cần trần 1800s của chat.
const EMBEDDING_TIMEOUT: Duration = Duration::from_secs(60);

/// Loại dữ liệu được nhúng — model asymmetric của NIM yêu cầu tách bạch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmbedKind {
    /// Câu truy vấn tìm kiếm.
    Query,
    /// Ghi nhớ/tin nhắn được lưu để tra cứu sau.
    Passage,
}

impl EmbedKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Query => "query",
            Self::Passage => "passage",
        }
    }
}

/// Hợp đồng sinh vector nhúng — cài đặt cụ thể: [`NimEmbedder`], fake trong test.
#[async_trait]
pub trait Embedder: Send + Sync {
    /// Số chiều vector mà provider trả về — phải khớp cột `vector(N)` trong DB
    /// (mismatch là lỗi lúc INSERT, khó đọc; khai báo tường minh để probe sớm).
    fn dimensions(&self) -> u32;

    /// Nhúng một loạt text (kết quả đúng thứ tự đầu vào).
    ///
    /// # Errors
    /// [`LlmError`] khi HTTP lỗi / không parse được. Người gọi quyết định
    /// best-effort hay dừng — trong Bean hiện tại luôn là best-effort.
    async fn embed(&self, kind: EmbedKind, texts: &[String]) -> Result<Vec<Vec<f32>>, LlmError>;
}

/// Client embeddings của NVIDIA NIM (`POST {base_url}/embeddings`).
pub struct NimEmbedder {
    endpoint: String,
    api_key: Option<SecretString>,
    api_key_env: String,
    model: String,
    dimensions: u32,
    client: reqwest::Client,
}

impl std::fmt::Debug for NimEmbedder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NimEmbedder")
            .field("endpoint", &self.endpoint)
            .field("model", &self.model)
            .field("dimensions", &self.dimensions)
            .field("api_key", &self.api_key.as_ref().map(|_| "<redacted>"))
            .finish_non_exhaustive()
    }
}

impl NimEmbedder {
    /// Dựng client từ `[embedding]`. Key rỗng coi như chưa đặt — probe sẽ báo
    /// lỗi đầu tiên khi nhúng (best-effort, không làm sập boot).
    ///
    /// # Errors
    /// [`LlmError::Config`] khi client dựng được (hiếm: lỗi TLS backend).
    pub fn new(
        api_key: Option<SecretString>,
        api_key_env: &str,
        base_url: &str,
        model: &str,
        dimensions: u32,
    ) -> Result<Self, LlmError> {
        Ok(Self {
            endpoint: format!("{}/embeddings", base_url.trim_end_matches('/')),
            api_key: api_key.filter(|k| !k.expose_secret().trim().is_empty()),
            api_key_env: api_key_env.to_string(),
            model: model.to_string(),
            dimensions,
            client: http::build_client(EMBEDDING_TIMEOUT)?,
        })
    }

    async fn post(&self, body: serde_json::Value) -> Result<serde_json::Value, LlmError> {
        let mut request = self.client.post(&self.endpoint).json(&body);
        if let Some(key) = &self.api_key {
            request = request.bearer_auth(key.expose_secret());
        }
        let response = request.send().await.map_err(http::to_transport_error)?;
        let status = response.status();
        if !status.is_success() {
            let body = response.text().await.unwrap_or_default();
            let body = http::truncate_body(&body);
            // 401/403 khi chưa có key thường khiến người dùng không hiểu đường —
            // kèm tên biến env của `[embedding]` (mục 15.6) để biết đặt vào đâu.
            if matches!(status.as_u16(), 401 | 403) && self.api_key.is_none() {
                return Err(LlmError::HttpStatus {
                    status: status.as_u16(),
                    body: format!(
                        "{body} — chưa có API key embedding: đặt biến `{}` (mục 15.6)",
                        self.api_key_env
                    ),
                });
            }
            return Err(LlmError::HttpStatus {
                status: status.as_u16(),
                body,
            });
        }
        response
            .json()
            .await
            .map_err(|err| LlmError::Decode(format!("phản hồi embeddings không phải JSON: {err}")))
    }
}

#[async_trait]
impl Embedder for NimEmbedder {
    fn dimensions(&self) -> u32 {
        self.dimensions
    }

    async fn embed(&self, kind: EmbedKind, texts: &[String]) -> Result<Vec<Vec<f32>>, LlmError> {
        if texts.is_empty() {
            return Ok(Vec::new());
        }
        let body = serde_json::json!({
            "input": texts,
            "model": self.model,
            // NIM asymmetric bắt buộc: `query` khi tìm, `passage` khi lưu.
            "input_type": kind.as_str(),
            "encoding_format": "float",
        });
        let value = self.post(body).await?;
        let data = value
            .get("data")
            .and_then(serde_json::Value::as_array)
            .ok_or_else(|| LlmError::Decode("phản hồi embeddings thiếu `data`".to_string()))?;
        let mut vectors = Vec::with_capacity(data.len());
        for item in data {
            let index = item
                .get("index")
                .and_then(serde_json::Value::as_u64)
                .ok_or_else(|| LlmError::Decode("phần tử `data` thiếu `index`".to_string()))?
                as usize;
            let embedding: Vec<f32> =
                serde_json::from_value(item.get("embedding").cloned().ok_or_else(|| {
                    LlmError::Decode(format!("phần tử {index} thiếu `embedding`"))
                })?)
                .map_err(|err| LlmError::Decode(format!("embedding không phải mảng số: {err}")))?;
            if embedding.is_empty() {
                return Err(LlmError::Decode(format!(
                    "embedding của phần tử {index} rỗng"
                )));
            }
            if vectors.len() <= index {
                vectors.resize(index + 1, Vec::new());
            }
            vectors[index] = embedding;
        }
        if vectors.len() != texts.len() {
            return Err(LlmError::Decode(format!(
                "những {} phần tử nhưng nhận {} vector",
                texts.len(),
                vectors.len()
            )));
        }
        Ok(vectors)
    }
}
