//! Gọi LLM cho **tác vụ phụ** (compaction, reflection) — `small_model` trước, lỗi thì
//! lùi về model chính.
//!
//! Vì sao không giao cho [`FailoverProvider`]: [`should_failover`] cố tình **không**
//! failover 404 — model override không tồn tại trên provider là lỗi cấu hình, chuyển
//! provider chỉ che bug (doc module `failover`). Nhưng với tác vụ phụ, cái giá của
//! việc "giữ tín hiệu lỗi" quá đắt: compaction là best-effort nên thất bại lặp lại
//! không bao giờ báo về người dùng — lịch sử phình vô hạn, chỉ báo context của UI kẹt
//! ở 0% đỏ và mỗi run phải dựng ngữ cảnh đầy mãi (đã xảy ra thật khi đổi profile
//! provider mà quên đổi `llm.small_model`). Tác vụ phụ không cần model rẻ "bằng mọi
//! giá": chạy tạm model chính vẫn **đúng**, chỉ tốn hơn.
//!
//! `small_model` trùng model chính thì bỏ qua lần gọi đầu — không thử rồi fallback
//! gọi lại đúng một model nào cũng chết, tốn gấp đôi chuỗi retry cho cùng kết quả.

use crate::{ChatRequest, LlmError, LlmProvider, LlmResponse};

/// Gọi một lượt chat cho tác vụ phụ: thử `small_model` (khi có và khác model chính),
/// bất kỳ lỗi nào — kể cả 404 model không tồn tại — thì lùi về `main_model`.
///
/// # Errors
/// Trả [`LlmError`] của lần gọi **model chính** khi cả hai đường đều hỏng.
pub async fn chat_aux_or_main(
    llm: &dyn LlmProvider,
    request: ChatRequest<'_>,
    small_model: Option<&str>,
    main_model: &str,
) -> Result<LlmResponse, LlmError> {
    let small = small_model
        .map(str::trim)
        .filter(|model| !model.is_empty() && *model != main_model);
    let Some(small) = small else {
        return llm.chat_with_model(request, main_model).await;
    };
    match llm.chat_with_model(request, small).await {
        Ok(response) => Ok(response),
        Err(error) => {
            tracing::warn!(
                small_model = small,
                error = %error,
                "Small model failed, using primary model for auxiliary task"
            );
            llm.chat_with_model(request, main_model).await
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use std::sync::Mutex;

    use async_trait::async_trait;
    use bean_types::{Message, StopReason, Usage};

    use super::chat_aux_or_main;
    use crate::{ChatRequest, LlmError, LlmProvider};

    /// Provider ghi lại đường gọi (`chat_with_model:<model>`) và chết 404 cho model
    /// được chỉ định — giả lập `small_model` không tồn tại trên endpoint.
    #[derive(Debug)]
    struct ModelScript {
        fail_model: Option<String>,
        path: Mutex<Vec<String>>,
    }

    impl ModelScript {
        fn failing(fail_model: &str) -> Self {
            Self {
                fail_model: Some(fail_model.to_string()),
                path: Mutex::new(Vec::new()),
            }
        }

        fn healthy() -> Self {
            Self {
                fail_model: None,
                path: Mutex::new(Vec::new()),
            }
        }
    }

    fn ok_response() -> bean_types::LlmResponse {
        bean_types::LlmResponse {
            text: Some("ok".into()),
            tool_calls: vec![],
            stop: StopReason::EndTurn,
            usage: Usage {
                input_tokens: 1,
                output_tokens: 1,
            },
        }
    }

    #[async_trait]
    impl LlmProvider for ModelScript {
        async fn chat(&self, _req: ChatRequest<'_>) -> Result<bean_types::LlmResponse, LlmError> {
            self.path.lock().unwrap().push("chat".into());
            Ok(ok_response())
        }

        async fn chat_with_model(
            &self,
            _req: ChatRequest<'_>,
            model: &str,
        ) -> Result<bean_types::LlmResponse, LlmError> {
            self.path
                .lock()
                .unwrap()
                .push(format!("with_model:{model}"));
            if self.fail_model.as_deref() == Some(model) {
                return Err(LlmError::HttpStatus {
                    status: 404,
                    body: "model không tồn tại".into(),
                });
            }
            Ok(ok_response())
        }

        fn name(&self) -> &'static str {
            "model-script"
        }
    }

    fn request() -> ChatRequest<'static> {
        // Leak cố ý trong test: slice 'static dùng vài chục lần gọi, không dọn cũng
        // không ảnh hưởng gì (cùng pattern với test failover).
        let messages: &'static [Message] = Box::leak(Box::new([Message::user(String::from("hi"))]));
        ChatRequest {
            system: "",
            messages,
            tools: &[],
            max_tokens: 16,
        }
    }

    #[tokio::test]
    async fn healthy_small_model_is_used_directly() {
        let llm = ModelScript::healthy();
        let response = chat_aux_or_main(&llm, request(), Some("re-che"), "re-chinh")
            .await
            .expect("small_model khoẻ phải thành công");
        assert_eq!(response.text.as_deref(), Some("ok"));
        assert_eq!(*llm.path.lock().unwrap(), ["with_model:re-che"]);
    }

    #[tokio::test]
    async fn dead_small_model_falls_back_to_main() {
        let llm = ModelScript::failing("re-che");
        let response = chat_aux_or_main(&llm, request(), Some("re-che"), "re-chinh")
            .await
            .expect("fallback model chính phải thành công");
        assert_eq!(response.text.as_deref(), Some("ok"));
        assert_eq!(
            *llm.path.lock().unwrap(),
            ["with_model:re-che", "with_model:re-chinh"]
        );
    }

    #[tokio::test]
    async fn none_small_model_goes_straight_to_main() {
        let llm = ModelScript::healthy();
        chat_aux_or_main(&llm, request(), None, "re-chinh")
            .await
            .expect("model chính phải thành công");
        assert_eq!(*llm.path.lock().unwrap(), ["with_model:re-chinh"]);
    }

    #[tokio::test]
    async fn small_model_equal_to_main_skips_doomed_first_call() {
        let llm = ModelScript::failing("re-chinh");
        let error = chat_aux_or_main(&llm, request(), Some("re-chinh"), "re-chinh")
            .await
            .expect_err("model chết là chết, không gọi lại chính nó");
        assert!(matches!(error, LlmError::HttpStatus { status: 404, .. }));
        // Chỉ đúng MỘT lần gọi — không lãng phí chuỗi retry thứ hai cho cùng model.
        assert_eq!(*llm.path.lock().unwrap(), ["with_model:re-chinh"]);
    }

    #[tokio::test]
    async fn both_models_failing_returns_main_error() {
        #[derive(Debug)]
        struct AlwaysDead;
        #[async_trait]
        impl LlmProvider for AlwaysDead {
            async fn chat(
                &self,
                _req: ChatRequest<'_>,
            ) -> Result<bean_types::LlmResponse, LlmError> {
                Err(LlmError::HttpStatus {
                    status: 503,
                    body: "chết".into(),
                })
            }
            fn name(&self) -> &'static str {
                "always-dead"
            }
        }
        let error = chat_aux_or_main(&AlwaysDead, request(), Some("re-che"), "re-chinh")
            .await
            .expect_err("hết đường phải trả lỗi của model chính");
        assert!(matches!(error, LlmError::HttpStatus { status: 503, .. }));
    }
}
