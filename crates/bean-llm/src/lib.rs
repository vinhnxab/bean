//! # bean-llm
//!
//! Trait [`LlmProvider`] và các cài đặt provider (agents.md mục 5, 21).
//!
//! * **M1**: trait + [`FakeProvider`].
//! * **M2**: [`AnthropicProvider`] (Messages API) và [`OpenAiCompatProvider`] (Chat
//!   Completions) — tự viết trên `reqwest 0.13` + `serde`, kèm [`retry_with_backoff`]
//!   và `wiremock` cho test.
//! * **M17**: thêm `chat_stream` trả `Stream<Item = LlmDelta>` (streaming token qua WebSocket).
//!
//! Mọi cài đặt phải chuyển đổi `Message` ⇄ định dạng riêng của API, gồm cả cặp
//! `tool_use`/`tool_result` và cờ `is_error`.
//!
//! Nguyên tắc (xem `docs/decisions.md` D6.1): mỗi lượt `chat` phát đúng **một** HTTP
//! request; retry/backoff nằm ở [`retry_with_backoff`] để test đo đếm được và M17 không
//! phải nhân bản logic.
#![forbid(unsafe_code)]

mod anthropic;
mod aux_model;
mod embedding;
mod error;
mod factory;
mod failover;
mod fake;
mod http;
mod openai_compat;
mod retry;
mod schema;
mod stream;
mod unconfigured;

pub use anthropic::AnthropicProvider;
pub use aux_model::chat_aux_or_main;
pub use embedding::{EmbedKind, Embedder, NimEmbedder};
pub use error::LlmError;
pub use factory::{build_fallback_providers, build_provider};
pub use failover::{FailoverEvent, FailoverHook, FailoverProvider, should_failover};
pub use fake::{FakeProvider, FakeScript};
pub use http::truncate_body;
pub use openai_compat::OpenAiCompatProvider;
pub use retry::{MAX_RETRIES, retry_with_backoff};
pub use unconfigured::UnconfiguredProvider;

// Hàm wire (dựng body / parse phản hồi) re-export để test tích hợp và để đọc trực tiếp
// không cần phải qua `Provider` (các module là private).
pub use anthropic::{
    build_request_body as build_anthropic_body, parse_response as parse_anthropic_response,
};
pub use openai_compat::builder::{
    build_request_body as build_openai_body, ensure_non_empty as ensure_openai_non_empty,
};
pub use openai_compat::parser::parse_response as parse_openai_response;

use std::fmt;
use std::pin::Pin;

use async_trait::async_trait;
use bean_types::{LlmDelta, LlmResponse, Message, ToolSpec};
use futures_core::Stream;

/// Yêu cầu gửi tới provider cho một lượt gọi (agents.md mục 5).
#[derive(Debug, Clone, Copy)]
pub struct ChatRequest<'a> {
    /// System prompt (đã dựng ở `bean-core::agent::prompt`).
    pub system: &'a str,
    /// Lịch sử hội thoại trong ngân sách token, đã cắt ở ranh giới an toàn.
    pub messages: &'a [Message],
    /// Tool được phép gọi trong lượt này.
    pub tools: &'a [ToolSpec],
    /// Trần token cho phần sinh ra.
    pub max_tokens: u32,
}

/// Stream delta do provider sở hữu; mỗi item có thể lỗi nếu kết nối giữa chừng hỏng.
pub type LlmStream = Pin<Box<dyn Stream<Item = Result<LlmDelta, LlmError>> + Send + 'static>>;

/// Nhà cung cấp LLM.
///
/// `Debug` là bắt buộc để mọi chỗ giữ `Arc<dyn LlmProvider>` đều in được mà **không lộ
/// secret** (mỗi cài đặt tự bảo đảm `Debug` đã che API key — agents.md mục 15.6).
#[async_trait]
pub trait LlmProvider: Send + Sync + fmt::Debug {
    /// Thực hiện một lượt chat **không** streaming.
    ///
    /// # Errors
    /// Trả [`LlmError`] khi mạng/cấu hình/parse lỗi. Lỗi tool **không** đi qua đường này
    /// (nó được biến thành message `Tool` với `is_error = true` trong agent loop).
    async fn chat(&self, req: ChatRequest<'_>) -> Result<LlmResponse, LlmError>;

    /// Thực hiện một lượt chat streaming.
    ///
    /// Mặc định gom một response non-stream thành các delta tối thiểu. Provider HTTP M17
    /// override để đọc SSE; provider/test cũ chỉ implement [`LlmProvider::chat`] vẫn chạy.
    ///
    /// # Errors
    /// Giống [`LlmProvider::chat`].
    async fn chat_stream(&self, req: ChatRequest<'_>) -> Result<LlmStream, LlmError> {
        let response = self.chat(req).await?;
        Ok(response_to_stream(response))
    }

    /// Chat bằng model override cho request này. Mặc định giữ provider hiện tại;
    /// provider HTTP override để `/model` áp dụng cho run kế tiếp.
    ///
    /// # Errors
    /// Giống [`LlmProvider::chat`].
    async fn chat_with_model(
        &self,
        req: ChatRequest<'_>,
        _model: &str,
    ) -> Result<LlmResponse, LlmError> {
        self.chat(req).await
    }

    /// Chat streaming bằng model override cho request này.
    ///
    /// # Errors
    /// Giống [`LlmProvider::chat_stream`].
    async fn chat_stream_with_model(
        &self,
        req: ChatRequest<'_>,
        model: &str,
    ) -> Result<LlmStream, LlmError> {
        if model.is_empty() {
            return self.chat_stream(req).await;
        }
        let response = self.chat_with_model(req, model).await?;
        Ok(response_to_stream(response))
    }

    /// Đếm token input chính xác cho một context, nếu provider có API đếm (M44, D41).
    ///
    /// Dùng cho quyết định compaction (70% ngân sách) thay cho ước lượng `chars/4`
    /// (agents.md mục 8.2) — với tiếng Việt, ước lượng `chars/4` thường lệch đáng kể.
    /// Mặc định trả [`LlmError::Unsupported`]: caller phải fallback về ước lượng
    /// (fail-open). API đếm của Anthropic miễn phí và không sinh completion.
    ///
    /// # Errors
    /// [`LlmError::Unsupported`] khi provider không có API đếm; lỗi mạng/HTTP khác
    /// giống [`LlmProvider::chat`].
    async fn count_tokens(
        &self,
        system: &str,
        messages: &[Message],
        tools: &[ToolSpec],
    ) -> Result<u64, LlmError> {
        let _ = (system, messages, tools);
        Err(LlmError::Unsupported(
            "provider không có API đếm token".to_string(),
        ))
    }

    /// Tên provider, dùng cho log và `/api/status`.
    fn name(&self) -> &'static str;
}

fn response_to_stream(response: LlmResponse) -> LlmStream {
    use futures_util::stream;

    let mut deltas = Vec::new();
    if let Some(text) = response.text.filter(|text| !text.is_empty()) {
        deltas.push(Ok(LlmDelta::Text { text }));
    }
    for (index, call) in response.tool_calls.into_iter().enumerate() {
        deltas.push(Ok(LlmDelta::ToolCall(bean_types::LlmToolCallDelta {
            index,
            id: Some(call.id),
            name: Some(call.name),
            arguments_delta: Some(call.args.to_string()),
        })));
    }
    deltas.push(Ok(LlmDelta::Usage {
        usage: response.usage,
    }));
    deltas.push(Ok(LlmDelta::Stop {
        reason: response.stop,
    }));
    Box::pin(stream::iter(deltas))
}
