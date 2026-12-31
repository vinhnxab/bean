//! Vòng lặp chính: [`Agent::run`] gom text/tool-call từng bước, chống lặp,
//! giới hạn ngân sách và kết thúc lượt bằng thông báo (`finish_with_notice`).
//! Phân loại/nhóm tool song song nằm ở `parallel`.

use super::parallel::{ToolSegment, partition_tool_calls};
use super::*;

impl<'a> Agent<'a> {
    /// Chạy vòng lặp agent cho đúng một lượt người dùng (agents.md mục 6).
    ///
    /// Nhận [`Turn`] (dữ liệu riêng của lượt); phụ thuộc dài hạn đã nằm trong `self`.
    ///
    /// # Errors
    /// [`AgentError`] khi store/provider lỗi, khi run bị huỷ, hoặc chống-lặp kích hoạt.
    pub async fn run(&self, turn: Turn<'_>) -> Result<RunOutcome, AgentError> {
        // `turn` **không** destructure: `run_tool_call` cần mượn `&turn` cho từng tool
        // call, nên `turn` phải còn nguyên. Các thành phần dùng ngay ở đây được
        // ràng buộc thành biến cục bộ (phần còn lại của thân hàm giữ nguyên).
        let session = turn.session;
        let permissions = turn.permissions;
        let project = turn.project;
        let io = &turn.io;
        let cancel = &turn.cancel;
        let store = self.store;
        let registry = self.registry;
        let llm = self.llm;
        let config = self.config;
        let skills_index = self.skills_index;
        // (M5/D8.10) System prompt chỉ đi qua `ChatRequest.system` — **không** nhân bản nó
        // thành message `User` (M3 từng làm vậy: tốn token gấp đôi cho phần system và dễ
        // bị model hiểu nhầm là câu lệnh của người dùng). Giữ `turn_input` để dựng lỡ
        // trường hợp lịch sử rỗng.
        let turn_input = turn.user_text.clone();
        let turn_image = turn.user_image.clone();
        // Mọi biến `&mut` của lượt gom ở `TurnState` — kể cả cờ `untrusted_seen`
        // dùng chung cho MỌI tool trong lượt (mục 15.4).
        let mut state = TurnState::default();
        append_run_message(
            store,
            session,
            &state.transcript,
            match turn_image.clone() {
                Some(image) => Message::user_with_image(turn_input.clone(), image),
                None => Message::user(turn_input.clone()),
            },
        )
        .await?;
        match store.compact(session, llm, config).await {
            Ok(()) => {}
            Err(StoreError::BudgetExceeded { used, limit }) => {
                return finish_with_notice(FinishNoticeCtx {
                    store,
                    session,
                    transcript: state.take_transcript().await,
                    text: budget_notice(used, limit),
                    ended: EndReason::BudgetExceeded,
                    tool_call_count: state.tool_call_count,
                    loaded_skills: state.loaded_skills_snapshot().await,
                    risks: state.risk_notes_snapshot().await,
                })
                .await;
            }
            Err(error) => return Err(error.into()),
        }
        // Session policy dùng chung; không truyền vào thì mỗi lượt hỏi lại (an toàn mặc định).
        let local_session_policy;
        let session_policy: &SessionPolicy = match turn.session_policy.as_ref() {
            Some(p) => p.as_ref(),
            None => {
                local_session_policy = SessionPolicy::new();
                &local_session_policy
            }
        };

        // (S3) Hướng dẫn điều phối chỉ chèn khi run này có dispatcher (Manager của
        // Router) và `[[roles]]` khai báo role — run test/CLI/MCP và run agent con
        // (`subagents: None`) không thấy khối này vì `spawn_agent` ở đó vô dụng.
        let subagent_roles: Vec<String> = if self.subagents.is_some() {
            config.roles.iter().map(|role| role.name.clone()).collect()
        } else {
            Vec::new()
        };
        for step in 0..config.agent.max_steps {
            // (M5, mục 8.2) Dựng context: system prompt + MEMORY.md/USER.md + summary của phiên
            // + lịch sử vừa ngân sách token, cắt ở ranh giới an toàn (không tách cặp tool).
            //
            // (M21.1) `MEMORY.md`/`USER.md` đọc từ workspace **của project**, và (M21.7) ngân
            // sách context lấy theo role nên role có thể có context budget riêng.
            let workspace = registry.workspace_for(project);
            let ctx = crate::context::build_for_project(
                store,
                config,
                session,
                crate::context::BuildContextOptions {
                    workspace: workspace.as_deref(),
                    skills_index,
                    context_budget: config.context_budget_for(permissions),
                    role: &permissions.role,
                    voice: permissions.safe_only,
                    plan_mode: permissions.plan_mode,
                    subagent_roles: &subagent_roles,
                },
            )
            .await?;
            let system = ctx.system;
            // (K1, `D9.7`) Phiên đã compact ⇒ context mang `sessions.summary`, tức dữ liệu
            // tổng hợp từ lịch sử có thể chứa nội dung không tin cậy. Bật cờ **ngay từ đầu
            // lượt** để mọi tool `Confirm` trở lên phải hỏi lại ngay cả khi lượt này không
            // chạy tool đọc nội dung nào (mục 15.4 yêu cầu hai điều kiện kèm nhau: bọc thẻ
            // VÀ bật cờ — bọc thẻ một mình chỉ là soft control).
            if ctx.summary_present {
                state.untrusted_seen.store(true, Ordering::SeqCst);
            }
            let mut messages = ctx.messages;
            if messages.is_empty() {
                // Provider (Anthropic) từ chối `messages: []`. Sau `append` ở trên lịch sử
                // không bao giờ rỗng — đây chỉ là lưới an toàn, không phải đường đi bình thường.
                messages.push(match turn_image.clone() {
                    Some(image) => Message::user_with_image(turn_input.clone(), image),
                    None => Message::user(turn_input.clone()),
                });
            }

            let usage_day = bean_types::time::today_in(&config.agent.timezone);
            // (M21.7) Hai ngân sách độc lập: **tổng** toàn instance (mục 15.9) và **riêng role**
            // này. Nhờ vậy Developer chạy vòng lặp dài không ăn hết hạn mức khiến
            // Monitor/Security-scan không chạy được job định kỳ.
            let role_budget = config.daily_budget_for(permissions);
            for budget_error in [
                ensure_daily_budget(store, &usage_day, config.security.daily_token_budget).await,
                ensure_role_daily_budget(store, &usage_day, permissions.usage_scope(), role_budget)
                    .await,
            ] {
                match budget_error {
                    Ok(()) => {}
                    Err(StoreError::BudgetExceeded { used, limit }) => {
                        return finish_with_notice(FinishNoticeCtx {
                            store,
                            session,
                            transcript: state.take_transcript().await,
                            text: budget_notice(used, limit),
                            ended: EndReason::BudgetExceeded,
                            tool_call_count: state.tool_call_count,
                            loaded_skills: state.loaded_skills_snapshot().await,
                            risks: state.risk_notes_snapshot().await,
                        })
                        .await;
                    }
                    Err(error) => return Err(error.into()),
                }
            }
            // (Lộ trình mục 5b) Ngân sách riêng theo model: phân biệt hạn mức của từng
            // model/provider để một model không ăn hết ngân sách của mọi model khác.
            // None tắt (backward compatible).
            if let Some(model_budget) = config.llm.model_daily_token_budget
                && let Err(StoreError::BudgetExceeded { used, limit }) =
                    ensure_daily_budget_for_model(
                        store,
                        &usage_day,
                        &config.llm.model,
                        model_budget,
                    )
                    .await
            {
                return finish_with_notice(FinishNoticeCtx {
                    store,
                    session,
                    transcript: state.take_transcript().await,
                    text: budget_notice(used, limit),
                    ended: EndReason::BudgetExceeded,
                    tool_call_count: state.tool_call_count,
                    loaded_skills: state.loaded_skills_snapshot().await,
                    risks: state.risk_notes_snapshot().await,
                })
                .await;
            }
            // (M21.5) **Lọc danh sách tool TRƯỚC khi dựng request tới LLM** — không lọc sau khi
            // model đã "chọn" tool. Model không thấy tool ngoài quyền của role nên không thể gọi
            // nhầm, và cũng không bị dắt vào hướng dẫn bằng schema của tool bị cấm.
            let mut tool_specs: Vec<ToolSpec> = registry.specs_visible_to(permissions);
            if self.subagents.is_none() {
                tool_specs.retain(|spec| spec.name != "spawn_agent");
            }
            let req = bean_llm::ChatRequest {
                system: &system,
                messages: &messages,
                tools: &tool_specs,
                max_tokens: config.llm.max_tokens,
            };
            let resp = self
                .fetch_stream_response(step, req, &config.llm.model, io.as_ref(), cancel)
                .await?;

            // Ghi vào cả số tổng, số riêng role và số riêng model (M21.7 + lộ trình 5b).
            record_usage(store, &usage_day, resp.usage).await?;
            record_usage_for_model(store, &usage_day, &config.llm.model, resp.usage).await?;
            let role_usage =
                record_usage_for_role(store, &usage_day, permissions.usage_scope(), resp.usage)
                    .await?;
            let used = u64::from(role_usage.total());
            if used > role_budget {
                return finish_with_notice(FinishNoticeCtx {
                    store,
                    session,
                    transcript: state.take_transcript().await,
                    text: budget_notice(used, role_budget),
                    ended: EndReason::BudgetExceeded,
                    tool_call_count: state.tool_call_count,
                    loaded_skills: state.loaded_skills_snapshot().await,
                    risks: state.risk_notes_snapshot().await,
                })
                .await;
            }
            let is_final = resp.tool_calls.is_empty();
            let final_text = resp.text.clone().unwrap_or_default();

            // Provider kết thúc lượt mà **không trả về chữ nào**. Trước đây `unwrap_or_default()`
            // biến nó thành chuỗi rỗng: UI hiện một dòng assistant rỗng, người dùng thấy màn
            // hình trống và không có cách nào đoán lý do. Nguyên nhân điển hình là model
            // reasoning dùng hết `llm.max_tokens` cho `reasoning` rồi `content: null`
            // (đo thật: `nvidia/nemotron-3-super-120b-a12b:free` với `max_tokens = 2048` trả
            // `finish_reason: length` + `content: null`; nâng lên 16384 thì trả lời bình thường).
            //
            // Không ghi message rỗng vào DB: thay bằng thông báo nêu đúng nguyên nhân, để vừa
            // cho người đọc biết, vừa cho lượt sau của model biết phải làm gì.
            if is_final && final_text.trim().is_empty() {
                return finish_with_notice(FinishNoticeCtx {
                    store,
                    session,
                    transcript: state.take_transcript().await,
                    text: empty_response_notice(resp.stop),
                    ended: EndReason::EmptyResponse,
                    tool_call_count: state.tool_call_count,
                    loaded_skills: state.loaded_skills_snapshot().await,
                    risks: state.risk_notes_snapshot().await,
                })
                .await;
            }

            let assistant_message = Message::from_response(&resp);
            let message_id =
                append_run_message(store, session, &state.transcript, assistant_message).await?;

            if is_final {
                return Ok(RunOutcome {
                    text: final_text,
                    message_id: Some(message_id),
                    ended: EndReason::Final,
                    tool_call_count: state.tool_call_count,
                    loaded_skills: state.loaded_skills_snapshot().await.into_iter().collect(),
                    risks: state.risk_notes_snapshot().await,
                    transcript: state.take_transcript().await,
                    audio_base64: None,
                    mime: None,
                });
            }
            // Text "suy nghĩ" của model khi vẫn còn gọi tool đã được phát theo từng delta
            // trong vòng stream; không phát lại toàn bộ để tránh UI nhân đôi văn bản.

            *state.repeated_tool.lock().await = None;
            // (Lộ trình mục 5a) Các tool `Safe` **liên tiếp** chạy song song (chặn
            // trần `MAX_PARALLEL_TOOL_CALLS`); tool `Confirm`/`Dangerous` luôn tuần tự
            // — mỗi xác nhận phải hiện riêng, hai thẻ confirm song song là UX tệ và
            // càng nhiều đường ghi trạng thái càng khó kiểm soát.
            for segment in
                partition_tool_calls(&resp.tool_calls, registry, config.agent.parallel_safe_tools)
            {
                match segment {
                    ToolSegment::Single(call) => {
                        state.tool_call_count = state.tool_call_count.saturating_add(1);
                        self.run_tool_call(&turn, &state, session_policy, call)
                            .await?;
                    }
                    ToolSegment::Parallel(calls) => {
                        for _ in &calls {
                            state.tool_call_count = state.tool_call_count.saturating_add(1);
                        }
                        self.run_tool_group(&turn, &state, session_policy, &calls)
                            .await?;
                    }
                }
            }
            if cancel.is_cancelled() {
                return Err(AgentError::Cancelled);
            }
            if let Some(tool) = state.repeated_tool.lock().await.take() {
                return Err(AgentError::RepeatFailure(tool));
            }
        }

        let text = format!(
            "Đã dừng sau {} bước: đã đạt giới hạn số bước. Hãy nói tiếp nếu muốn tôi tiếp tục.",
            config.agent.max_steps
        );
        finish_with_notice(FinishNoticeCtx {
            store,
            session,
            transcript: state.take_transcript().await,
            text,
            ended: EndReason::MaxSteps,
            tool_call_count: state.tool_call_count,
            loaded_skills: state.loaded_skills_snapshot().await,
            risks: state.risk_notes_snapshot().await,
        })
        .await
    }
}

/// Ngữ cảnh kết thúc lượt kèm thông báo — gom tham số của [`finish_with_notice`]
/// để tránh quá nhiều đối số hàm (clippy::too_many_arguments).
struct FinishNoticeCtx<'a> {
    store: &'a dyn Store,
    session: bean_types::SessionId,
    transcript: Vec<Message>,
    text: String,
    ended: EndReason,
    tool_call_count: usize,
    loaded_skills: BTreeSet<String>,
    risks: Vec<String>,
}

async fn finish_with_notice(ctx: FinishNoticeCtx<'_>) -> Result<RunOutcome, AgentError> {
    let FinishNoticeCtx {
        store,
        session,
        mut transcript,
        text,
        ended,
        tool_call_count,
        loaded_skills,
        risks,
    } = ctx;
    // finish_with_notice sở hữu Vec riêng (đã take từ TurnState) nên ghi trực tiếp;
    // helper `append_run_message` chỉ nhận khoá transcript của TurnState.
    let message = Message::assistant(Some(text.clone()), Vec::new());
    let message_id = store.append(session, message.clone()).await?;
    transcript.push(message);
    Ok(RunOutcome {
        text,
        message_id: Some(message_id),
        ended,
        tool_call_count,
        loaded_skills: loaded_skills.into_iter().collect(),
        risks,
        transcript,
        audio_base64: None,
        mime: None,
    })
}

fn budget_notice(used: u64, limit: u64) -> String {
    format!(
        "Đã dừng: ngân sách token/ngày đã đạt {used}/{limit} token. Hãy tiếp tục vào ngày mới hoặc tăng `security.daily_token_budget`."
    )
}

/// Thông báo khi provider kết thúc lượt mà không trả về chữ nào.
///
/// Tách nhánh `MaxTokens` vì đó là nguyên nhân đo được và **hành động sửa được**:
/// model reasoning dùng hết ngân sách token cho phần `reasoning` nên `content` về
/// `null`. Nói rõ cách sửa tốt hơn nhiều so với trả chuỗi rỗng.
fn empty_response_notice(stop: StopReason) -> String {
    match stop {
        StopReason::MaxTokens => {
            "Model đã dùng hết `llm.max_tokens` cho phần suy luận nội bộ và chưa kịp \
             trả lời (provider báo `finish_reason: length`, nội dung rỗng). Hãy tăng \
             `llm.max_tokens` trong `bean.toml`, hoặc đổi sang model không suy luận dài. \
             Yêu cầu của bạn chưa được xử lý — hãy gửi lại sau khi đổi cấu hình."
                .to_string()
        }
        _ => "Model kết thúc lượt mà không trả về nội dung nào (không phải lỗi xác thực \
             hay hết ngân sách). Yêu cầu của bạn chưa được xử lý — hãy thử lại, hoặc đổi \
             model trong `bean.toml` nếu tình trạng này lặp lại."
            .to_string(),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use crate::agent::stream::StreamResponseBuilder;
    use bean_types::LlmDelta;

    struct NoopIo(tokio_util::sync::CancellationToken);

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
