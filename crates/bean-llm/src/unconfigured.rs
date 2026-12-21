//! Provider thay thế khi cấu hình LLM chưa dùng được (thiếu API key, sai `[llm]`).
//!
//! `bean chat` dựng REPL **trước** khi cần LLM: thiếu key không được chặn người dùng
//! gõ slash command (`/model`, `/tasks`, `/skills` — không cần model nào). Provider này
//! giữ chỗ cho Router: khởi động thành công, nhưng mọi lượt gọi model thật trả
//! [`LlmError::Config`] với đúng nguyên nhân đã capture lúc boot. `bean run`/`serve`
//! (script/daemon) vẫn fail-fast — không dùng provider này.

use async_trait::async_trait;

use crate::error::LlmError;
use crate::{ChatRequest, LlmProvider, LlmResponse};

/// Provider "chưa cấu hình": giữ nguyên nhân lỗi từ lúc boot, trả lại trên mỗi lượt chat.
#[derive(Debug)]
pub struct UnconfiguredProvider {
    /// Nguyên nhân cấu hình thất bại (đã redact — không chứa giá trị secret).
    reason: String,
}

impl UnconfiguredProvider {
    /// Lưu nguyên nhân (`thiếu biến môi trường ANTHROPIC_API_KEY`…).
    #[must_use]
    pub fn new(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
        }
    }

    /// Nguyên nhân đã lưu — banner `bean chat` dùng để cảnh báo ngay từ đầu.
    #[must_use]
    pub fn reason(&self) -> &str {
        &self.reason
    }
}

#[async_trait]
impl LlmProvider for UnconfiguredProvider {
    async fn chat(&self, _req: ChatRequest<'_>) -> Result<LlmResponse, LlmError> {
        Err(LlmError::Config(format!(
            "provider LLM chưa cấu hình ({}) — sửa xong khởi động lại bean; \
             các slash command không cần model vẫn dùng được",
            self.reason
        )))
    }

    fn name(&self) -> &'static str {
        "chưa-cấu-hình"
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::*;

    #[tokio::test]
    async fn chat_returns_captured_config_error() {
        let provider = UnconfiguredProvider::new("thiếu biến môi trường ANTHROPIC_API_KEY");
        let request = ChatRequest {
            system: "s",
            messages: &[],
            tools: &[],
            max_tokens: 16,
        };
        let error = provider.chat(request).await.expect_err("phải lỗi Config");
        let text = error.to_string();
        assert!(text.contains("chưa cấu hình"), "{text}");
        assert!(text.contains("ANTHROPIC_API_KEY"), "{text}");
        assert!(!error.is_retryable(), "lỗi cấu hình không được retry");
        assert_eq!(provider.name(), "chưa-cấu-hình");
        assert_eq!(provider.reason(), "thiếu biến môi trường ANTHROPIC_API_KEY");
    }
}
