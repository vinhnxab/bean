//! Xử lý stream LLM: [`StreamResponseBuilder`] lắp ráp deltas, [`Agent::fetch_stream_response`]
//! retry giữa dòng và failover qua provider dự phòng.

use super::{Agent, AgentError};
use crate::run_io::RunIo;
use bean_llm::LlmError;
use bean_types::{LlmDelta, LlmResponse, StopReason, ToolCall, Usage};
use futures_util::StreamExt;

/// Trần **byte** text ghép từ delta (OOM 2026-12-27: mọi đường tích lũy phải có
/// trần — provider/endpoint lỗi có thể đổ delta vô hạn). 512KB ≈ 128k token,/// vượt mọi `max_tokens` hợp lệ nên chỉ endpoint bất thường mới chạm.
const MAX_TEXT_BYTES: usize = 512 * 1024;
/// Trần **byte** arguments tích luỹ của **một** tool call.
const MAX_TOOL_ARGS_BYTES: usize = 256 * 1024;

#[derive(Debug, Default)]
pub(crate) struct StreamResponseBuilder {
    text: String,
    text_overflow: bool,
    text_delta_index: u32,
    emitted_text: bool,
    emitted_reasoning: bool,
    reasoning_delta_index: u32,
    tool_calls: std::collections::BTreeMap<usize, PendingToolCall>,
    stop: Option<StopReason>,
    usage: Usage,
}

/// Một tool call đang được ghép từ delta — kèm cờ trần arguments.
#[derive(Debug, Default)]
struct PendingToolCall {
    id: Option<String>,
    name: Option<String>,
    arguments: String,
    args_overflow: bool,
}

impl StreamResponseBuilder {
    pub(crate) fn push(&mut self, delta: LlmDelta, io: &dyn RunIo) {
        match delta {
            LlmDelta::Text { text } => {
                io.on_text_delta(&text, self.text_delta_index, !self.emitted_text);
                self.emitted_text = true;
                self.text_delta_index = self.text_delta_index.saturating_add(1);
                if self.text.len().saturating_add(text.len()) > MAX_TEXT_BYTES {
                    // Vẫn emit live cho người dùng thấy, nhưng không tích luỹ thêm.
                    self.text_overflow = true;
                } else {
                    self.text.push_str(&text);
                }
            }
            LlmDelta::Reasoning { text } => {
                // Chỉ hiển thị live — không ghép vào `text` để câu trả lời cuối
                // không lẫn suy luận của model.
                io.on_reasoning_delta(&text, self.reasoning_delta_index, !self.emitted_reasoning);
                self.emitted_reasoning = true;
                self.reasoning_delta_index = self.reasoning_delta_index.saturating_add(1);
            }
            LlmDelta::ToolCall(call) => {
                let entry = self.tool_calls.entry(call.index).or_default();
                if call.id.is_some() {
                    entry.id = call.id;
                }
                if call.name.is_some() {
                    entry.name = call.name;
                }
                if let Some(arguments) = call.arguments_delta {
                    if entry.arguments.len().saturating_add(arguments.len()) > MAX_TOOL_ARGS_BYTES {
                        entry.args_overflow = true;
                    } else {
                        entry.arguments.push_str(&arguments);
                    }
                }
            }
            LlmDelta::Stop { reason } => self.stop = Some(reason),
            LlmDelta::Usage { usage } => self.usage = usage,
        }
    }

    pub(crate) fn finish(self) -> Result<LlmResponse, AgentError> {
        if self.text_overflow {
            return Err(AgentError::Llm(format!(
                "provider stream vượt trần {MAX_TEXT_BYTES} byte text — từ chối kết quả để tránh phình bộ nhớ/context"
            )));
        }
        if self.tool_calls.values().any(|call| call.args_overflow) {
            return Err(AgentError::Llm(format!(
                "arguments của tool call stream vượt trần {MAX_TOOL_ARGS_BYTES} byte — từ chối kết quả"
            )));
        }
        // Một số endpoint OpenAI-compatible (OpenRouter, vLLM cũ…) kết thúc stream bằng
        // `[DONE]` mà không bao giờ gửi `finish_reason`. Đã nhận được text/tool call thì
        // nội dung đó đáng tin hơn việc huỷ cả lượt — chỉ coi là lỗi khi stream trống rỗng.
        let stop = match self.stop {
            Some(stop) => stop,
            None if !self.text.is_empty() || !self.tool_calls.is_empty() => {
                tracing::warn!(
                    "provider streaming kết thúc không có finish_reason — coi như kết thúc bình thường"
                );
                StopReason::Other
            }
            None => {
                return Err(AgentError::Llm(
                    "provider streaming kết thúc mà không có stop reason".to_string(),
                ));
            }
        };
        let mut tool_calls = Vec::with_capacity(self.tool_calls.len());
        for (index, call) in self.tool_calls {
            let PendingToolCall {
                id,
                name,
                arguments,
                ..
            } = call;
            let id = id.ok_or_else(|| {
                AgentError::Llm(format!("tool call stream index {index} thiếu id"))
            })?;
            let name = name.ok_or_else(|| {
                AgentError::Llm(format!("tool call stream index {index} thiếu name"))
            })?;
            let args = if arguments.trim().is_empty() {
                serde_json::json!({})
            } else {
                serde_json::from_str(&arguments).map_err(|error| {
                    AgentError::Llm(format!(
                        "arguments của tool call stream index {index} không phải JSON hợp lệ: {error}"
                    ))
                })?
            };
            tool_calls.push(ToolCall::new(id, name, args));
        }
        Ok(LlmResponse {
            text: (!self.text.is_empty()).then_some(self.text),
            tool_calls,
            stop,
            usage: self.usage,
        })
    }
}

impl<'a> Agent<'a> {
    /// Lấy một phản hồi LLM hoàn chỉnh từ stream, với **retry giữa dòng** và
    /// **failover qua provider dự phòng** (nếu `llm` được bọc bởi `FailoverProvider`).
    ///
    /// Khi stream ngừng giữa chừng (mạng rớt, provider đóng băng…), emit `reset`
    /// để UI xóa phần hiển thị đang phần, rồi thử lại cùng provider.
    /// Hết lượt retry ⇒ gọi lại `chat_stream_with_model` (FailoverProvider sẽ thử
    /// primary rồi các dự phòng). Mỗi lần attempts được log để đo endpoint nào ổn.
    pub(crate) async fn fetch_stream_response(
        &self,
        step: u32,
        req: bean_llm::ChatRequest<'_>,
        model: &str,
        io: &dyn RunIo,
        cancel: &tokio_util::sync::CancellationToken,
    ) -> Result<LlmResponse, AgentError> {
        // Mở kết nối stream 1 lần (provider tự retry nội bộ đối với 429/5xx/mạng).
        // Không retry ở tầng stream khi mở kết nối: provider đã hết lượt thì thêm
        // retry ở đây sẽ nhân số request (ví dụ 500 → 4 request provider × 3 lần
        // stream = 12). Chỉ retry khi lỗi **giữa dòng** (sau khi đã nhận được ≥1 delta).
        let mut stream = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err(AgentError::Cancelled),
            s = self.llm.chat_stream_with_model(req, model) => s?,
        };

        io.on_text_delta("", 0, true);
        io.on_reasoning_delta("", 0, true);

        const MAX_STREAM_RETRIES: u32 = 2;
        let mut last_error: Option<LlmError> = None;
        let mut delta_index: u32 = 0;
        for attempt in 0..=MAX_STREAM_RETRIES {
            if attempt > 0 {
                io.on_text_delta("", delta_index, true);
                io.on_reasoning_delta("", delta_index, true);
                delta_index += 1;
                let delay = std::time::Duration::from_millis(500 * (1u64 << (attempt - 1)));
                tokio::time::sleep(delay).await;
            }

            let step_started = std::time::Instant::now();
            let mut first_delta_at: Option<std::time::Duration> = None;
            let mut streamed = StreamResponseBuilder {
                text_delta_index: if attempt == 0 { 1 } else { delta_index + 1 },
                emitted_text: true,
                ..StreamResponseBuilder::default()
            };

            let mut stream_ok = false;
            loop {
                let item = tokio::select! {
                    biased;
                    _ = cancel.cancelled() => return Err(AgentError::Cancelled),
                    item = stream.next() => item,
                };
                match item {
                    Some(Ok(delta)) => {
                        if first_delta_at.is_none() {
                            first_delta_at = Some(step_started.elapsed());
                        }
                        streamed.push(delta, io);
                    }
                    Some(Err(error)) => {
                        let is_retryable = error.is_retryable();
                        let error_str = error.to_string();
                        last_error = Some(error);
                        if attempt < MAX_STREAM_RETRIES && is_retryable {
                            tracing::warn!(
                                step,
                                provider = self.llm.name(),
                                attempt = attempt + 1,
                                total = MAX_STREAM_RETRIES + 1,
                                elapsed_ms = step_started.elapsed().as_millis() as u64,
                                ttft_ms = first_delta_at.map_or(0, |d| d.as_millis() as u64),
                                error = %error_str,
                                "loi giua dong khi nhan stream provider — thu lai"
                            );
                            break;
                        }
                        tracing::warn!(
                            step,
                            provider = self.llm.name(),
                            attempt = attempt + 1,
                            total = MAX_STREAM_RETRIES + 1,
                            elapsed_ms = step_started.elapsed().as_millis() as u64,
                            ttft_ms = first_delta_at.map_or(0, |d| d.as_millis() as u64),
                            error = %error_str,
                            "loi giua dong khi nhan stream provider — het luot retry"
                        );
                        return Err(AgentError::Llm(error_str));
                    }
                    None => {
                        stream_ok = true;
                        break;
                    }
                }
            }

            if stream_ok {
                let resp = streamed.finish()?;
                tracing::info!(
                    step,
                    input_tokens = resp.usage.input_tokens,
                    output_tokens = resp.usage.output_tokens,
                    ttft_ms = first_delta_at.map_or(0, |d| d.as_millis() as u64),
                    total_ms = step_started.elapsed().as_millis() as u64,
                    "llm buoc xong"
                );
                return Ok(resp);
            }
        }

        let Some(last_error) = last_error else {
            return Err(AgentError::Llm(
                "hết retry stream mà không có lỗi lưu lại".to_string(),
            ));
        };
        Err(last_error.into())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use crate::run_io::{ConfirmAsk, Decision};
    use bean_types::Risk;
    use tokio_util::sync::CancellationToken;

    struct NoopIo(CancellationToken);

    #[async_trait::async_trait]
    impl RunIo for NoopIo {
        fn on_text(&self, _text: &str) {}
        fn on_tool_start(&self, _id: &str, _tool: &str, _risk: Risk, _summary: &str, _args: &str) {}
        fn on_tool_end(&self, _id: &str, _tool: &str, _ok: bool, _output: &str) {}
        async fn confirm(&self, _ask: ConfirmAsk<'_>) -> Option<Decision> {
            None
        }
        fn cancel_token(&self) -> &tokio_util::sync::CancellationToken {
            &self.0
        }
    }

    fn push_text(builder: &mut StreamResponseBuilder, text: &str) {
        let io = NoopIo(tokio_util::sync::CancellationToken::new());
        builder.push(
            LlmDelta::Text {
                text: text.to_string(),
            },
            &io,
        );
    }

    /// Stream kết thúc không `finish_reason` nhưng đã có text: coi như kết thúc bình
    /// thường (OpenRouter/vLLM cũ quên `finish_reason`) thay vì huỷ cả lượt.
    #[test]
    fn finish_without_stop_reason_falls_back_to_other_when_text_present() {
        let mut builder = StreamResponseBuilder::default();
        push_text(&mut builder, "xin chào");
        let response = builder.finish().expect("phải kết thúc được lượt");
        assert_eq!(response.text.as_deref(), Some("xin chào"));
        assert_eq!(response.stop, StopReason::Other);
        assert!(response.tool_calls.is_empty());
    }

    /// Tool call hoàn chỉnh mà thiếu `finish_reason` cũng được giữ; arguments dở dang
    /// sẽ lỗi JSON với thông điệp rõ ràng ở bước parse.
    #[test]
    fn finish_without_stop_reason_keeps_complete_tool_call() {
        let io = NoopIo(tokio_util::sync::CancellationToken::new());
        let mut builder = StreamResponseBuilder::default();
        builder.push(
            LlmDelta::ToolCall(bean_types::LlmToolCallDelta {
                index: 0,
                id: Some("call_1".to_string()),
                name: Some("read_file".to_string()),
                arguments_delta: Some(r#"{"path":"a.txt"}"#.to_string()),
            }),
            &io,
        );
        let response = builder.finish().expect("phải kết thúc được lượt");
        assert_eq!(response.stop, StopReason::Other);
        assert_eq!(response.tool_calls.len(), 1);
        assert_eq!(response.tool_calls[0].name, "read_file");
    }

    /// Stream trống rỗng (không text, không tool call, không stop) vẫn là lỗi thật —
    /// thường là provider hỏng (rate limit, bị cắt ngay từ đầu).
    #[test]
    fn finish_without_any_content_is_an_error() {
        let builder = StreamResponseBuilder::default();
        let error = builder.finish().unwrap_err();
        assert!(
            error
                .to_string()
                .contains("provider streaming kết thúc mà không có stop reason"),
            "{error}"
        );
    }
}

#[cfg(test)]
mod stream_cap_tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use crate::run_io::{ConfirmAsk, Decision};
    use bean_types::Risk;
    use tokio_util::sync::CancellationToken;

    /// RunIo no-op — builder chỉ cần một io để đẩy delta hiển thị.
    struct SilentIo(CancellationToken);

    impl SilentIo {
        fn new() -> Self {
            Self(CancellationToken::new())
        }
    }

    #[async_trait::async_trait]
    impl RunIo for SilentIo {
        fn on_text(&self, _text: &str) {}
        fn on_tool_start(&self, _id: &str, _tool: &str, _risk: Risk, _summary: &str, _args: &str) {}
        fn on_tool_end(&self, _id: &str, _tool: &str, _ok: bool, _output: &str) {}
        async fn confirm(&self, _ask: ConfirmAsk<'_>) -> Option<Decision> {
            None
        }
        fn cancel_token(&self) -> &CancellationToken {
            &self.0
        }
    }

    fn text_delta(text: &str) -> LlmDelta {
        LlmDelta::Text {
            text: text.to_string(),
        }
    }

    /// OOM 2026-12-27: provider/endpoint lỗi có thể đổ delta vô hạn — text tích
    /// luỹ vượt trần phải bị từ chối rõ ràng ở `finish`, không phình RAM/context.
    #[test]
    fn text_vuot_tran_bi_tu_choi() {
        let io = SilentIo::new();
        let mut builder = StreamResponseBuilder::default();
        let chunk = "x".repeat(1024);
        for _ in 0..(MAX_TEXT_BYTES / 1024 + 8) {
            builder.push(text_delta(&chunk), &io);
        }
        builder.push(
            LlmDelta::Stop {
                reason: StopReason::EndTurn,
            },
            &io,
        );
        let error = builder.finish().unwrap_err();
        assert!(error.to_string().contains("trần"), "{error}");
    }

    #[test]
    fn tool_args_vuot_tran_bi_tu_choi() {
        let io = SilentIo::new();
        let mut builder = StreamResponseBuilder::default();
        let chunk = "y".repeat(1024);
        for _ in 0..(MAX_TOOL_ARGS_BYTES / 1024 + 8) {
            builder.push(
                LlmDelta::ToolCall(bean_types::LlmToolCallDelta {
                    index: 0,
                    id: Some("call-1".into()),
                    name: Some("probe".into()),
                    arguments_delta: Some(chunk.clone()),
                }),
                &io,
            );
        }
        builder.push(
            LlmDelta::Stop {
                reason: StopReason::ToolUse,
            },
            &io,
        );
        let error = builder.finish().unwrap_err();
        assert!(error.to_string().contains("arguments"), "{error}");
    }

    /// Ghép nhỏ hơn trần vẫn hoạt động bình thường (không đổi hành vi cũ).
    #[test]
    fn ghep_delta_duoi_tran_van_ok() {
        let io = SilentIo::new();
        let mut builder = StreamResponseBuilder::default();
        builder.push(text_delta("xin "), &io);
        builder.push(
            LlmDelta::ToolCall(bean_types::LlmToolCallDelta {
                index: 0,
                id: Some("call-1".into()),
                name: Some("probe".into()),
                arguments_delta: Some(r#"{"path":"a.md"}"#.into()),
            }),
            &io,
        );
        builder.push(text_delta("chào"), &io);
        builder.push(
            LlmDelta::Stop {
                reason: StopReason::ToolUse,
            },
            &io,
        );
        let response = builder.finish().unwrap();
        assert_eq!(response.text.as_deref(), Some("xin chào"));
        assert_eq!(response.tool_calls.len(), 1);
        assert_eq!(response.tool_calls[0].name, "probe");
    }
}
