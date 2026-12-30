//! (D30) Plan mode: chặn tool ghi đến khi người dùng duyệt kế hoạch.
//!
//! Ba mảnh tách khỏi [`super::tool_call`] để file thực thi không phình:
//! 1. **Interception** `request_plan_approval` — vòng lặp chặn **trước** khi tool
//!    chạy và hỏi người dùng qua cơ chế confirm sẵn có (`io.confirm` ⇒ thẻ xác
//!    nhận UI/CLI/Telegram như mọi hành động).
//! 2. **Gate** — mọi tool `Risk != Safe` bị từ chối (không hỏi confirm) khi kế
//!    hoạch chưa được duyệt; fail-closed cùng triết lý chốt `safe_only` (M27).
//! 3. **Ghi kế hoạch gần nhất** khi model gọi `update_plan` hợp lệ — prompt xin
//!    duyệt dựng từ đây, không tin tham số model gửi kèm lời xin duyệt.
//!
//! Đều chạy qua cùng đường audit và tool result để lịch sử giữ cặp
//! `tool_use`/`tool_result` hợp lệ (mục 6).

use super::audit::record_audit;
use super::*;

impl<'a> Agent<'a> {
    /// Chặn [`bean_tools::builtin::plan::APPROVAL_TOOL`] trước luồng thực thi
    /// thường. Trả `true` khi lời gọi này đã được xử lý xong (tool result đã
    /// ghi), caller chỉ cần thoát khỏi tool call hiện tại.
    ///
    /// # Errors
    /// [`AgentError`] chỉ khi ghi transcript vào store lỗi.
    pub(super) async fn intercept_plan_approval(
        &self,
        turn: &Turn<'_>,
        state: &TurnState,
        call: &ToolCall,
        risk: bean_types::Risk,
    ) -> Result<bool, AgentError> {
        if call.name != bean_tools::builtin::plan::APPROVAL_TOOL {
            return Ok(false);
        }
        self.handle_plan_approval(turn, state, call, risk).await?;
        Ok(true)
    }

    /// Gate plan mode: tool `Risk != Safe` bị từ chối TRƯỚC khi chạy (kể cả
    /// không hỏi confirm) cho đến khi người dùng duyệt kế hoạch. Trả `true` khi
    /// đã chặn và ghi tool result lỗi.
    ///
    /// # Errors
    /// [`AgentError`] chỉ khi ghi transcript vào store lỗi.
    pub(super) async fn enforce_plan_gate(
        &self,
        turn: &Turn<'_>,
        state: &TurnState,
        call: &ToolCall,
        risk: bean_types::Risk,
    ) -> Result<bool, AgentError> {
        let permissions = turn.permissions;
        if !permissions.plan_mode
            || risk == bean_types::Risk::Safe
            || state.plan_approved.load(Ordering::SeqCst)
        {
            return Ok(false);
        }
        let message = format!(
            "PLAN MODE: hành động ghi bị chặn đến khi người dùng duyệt kế hoạch. \
             Tool `{}` có mức rủi ro cao hơn Safe nên không chạy được. \
             Hãy nghiên cứu bằng tool đọc, cập nhật kế hoạch bằng `update_plan`, \
             rồi gọi `request_plan_approval` để xin duyệt.",
            call.name
        );
        tracing::info!(tool = %call.name, role = %permissions.role, "chặn tool ghi trong plan mode");
        let mut audit = entry_now(turn.session.get(), turn.channel, &call.name, &call.args);
        audit.decision = "deny";
        audit.decided_by = "policy".into();
        record_audit(self.audit.as_ref(), &audit);
        append_run_message(
            self.store,
            turn.session,
            &state.transcript,
            Message::tool_error(call.id.clone(), message.clone()),
        )
        .await?;
        turn.io.on_tool_end(&call.id, &call.name, false, &message);
        Ok(true)
    }

    /// Xử lý `request_plan_approval` trong plan mode: hỏi người dùng duyệt kế
    /// hoạch qua cơ chế confirm sẵn có, duyệt thì mở khóa tool ghi **trong lượt
    /// này**. Ngoài plan mode tool này vô nghĩa — trả lỗi rõ để model không dùng
    /// nó như một cánh cửa xác nhận tuỳ tiện (fail-closed).
    ///
    /// Tách khỏi [`super::tool_call`] vì đây là luồng quyết định riêng (không
    /// thực thi tool) — nhưng vẫn đi qua cùng đường audit và tool result.
    ///
    /// # Errors
    /// [`AgentError`] chỉ khi ghi transcript vào store lỗi.
    async fn handle_plan_approval(
        &self,
        turn: &Turn<'_>,
        state: &TurnState,
        call: &ToolCall,
        risk: bean_types::Risk,
    ) -> Result<(), AgentError> {
        let store = self.store;
        let io = &turn.io;
        let permissions = turn.permissions;
        let cancel = &turn.cancel;
        io.on_tool_start(&call.id, &call.name, risk, &call.name, "");
        let mut audit = entry_now(turn.session.get(), turn.channel, &call.name, &call.args);

        // Ngoài plan mode tool này vô nghĩa — trả lỗi rõ để model không dùng nó
        // như một cánh cửa xác nhận tuỳ tiện (fail-closed).
        if !permissions.plan_mode {
            let message = "`request_plan_approval` chỉ có tác dụng trong plan mode. \
                Nếu nhiệm vụ cần ghi file/chạy lệnh, hãy làm trực tiếp — \
                hành động sẽ đi qua xác nhận như bình thường."
                .to_string();
            tracing::info!("request_plan_approval ngoài plan mode — trả lỗi cho model");
            audit.decision = "deny";
            audit.decided_by = "policy".into();
            record_audit(self.audit.as_ref(), &audit);
            append_run_message(
                store,
                turn.session,
                &state.transcript,
                Message::tool_error(call.id.clone(), message.clone()),
            )
            .await?;
            io.on_tool_end(&call.id, &call.name, false, &message);
            return Ok(());
        }

        let prompt = bean_tools::builtin::plan::build_approval_prompt(Some(
            state.last_plan.lock().await.as_slice(),
        ));
        let role = self
            .config
            .rbac_enabled()
            .then_some(permissions.role.as_str());
        let replied = io
            .confirm(ConfirmAsk {
                id: &call.id,
                tool: &call.name,
                risk,
                prompt: &prompt,
                // Duyệt kế hoạch là quyết định một lần cho lượt — không có tuỳ chọn
                // "cho phép cả phiên": phiên sau phải lập kế hoạch và xin duyệt lại.
                allow_in_session: false,
                // Cũng không có tuỳ chọn project (D32): duyệt kế hoạch là việc một lượt,
                // project-allow chỉ dành cho tool `Confirm` lặp lại nhiều lần.
                allow_in_project: false,
                timeout: CONFIRM_TIMEOUT,
                role,
                // Duyệt kế hoạch có thẻ riêng (PlanCard) — không dùng purpose của tool.
                purpose: None,
            })
            .await;
        let actor = io.decision_actor();
        match replied {
            Some(Decision::Allow) => {
                state.plan_approved.store(true, Ordering::SeqCst);
                audit.decision = "allow";
                audit.decided_by = actor.unwrap_or_else(|| "user".into());
                record_audit(self.audit.as_ref(), &audit);
                let message = "Người dùng đã DUYỆT kế hoạch. Bây giờ có thể thực hiện \
                    các bước — mỗi tool ghi vẫn xin xác nhận như bình thường."
                    .to_string();
                append_run_message(
                    store,
                    turn.session,
                    &state.transcript,
                    Message::tool(call.id.clone(), message.clone()),
                )
                .await?;
                io.on_tool_end(&call.id, &call.name, true, &message);
            }
            Some(Decision::AllowInSession)
            | Some(Decision::AllowInProject)
            | Some(Decision::Deny) => {
                audit.decision = "deny";
                audit.decided_by = actor.unwrap_or_else(|| "user".into());
                record_audit(self.audit.as_ref(), &audit);
                let message = "Người dùng đã TỪ CHỐI kế hoạch. Hãy hỏi họ muốn điều \
                    chỉnh gì, sửa kế hoạch bằng `update_plan`, rồi gọi \
                    `request_plan_approval` lại.";
                append_run_message(
                    store,
                    turn.session,
                    &state.transcript,
                    Message::tool_error(call.id.clone(), message.to_string()),
                )
                .await?;
                io.on_tool_end(&call.id, &call.name, false, message);
            }
            None => {
                // Hết thời gian chờ hoặc bị huỷ ⇒ từ chối (fail-closed) như confirm thường.
                let (message, by) = if cancel.is_cancelled() {
                    (CANCELLED_MSG.to_string(), "cancelled")
                } else {
                    (
                        "Hết thời gian chờ duyệt kế hoạch — coi như bị từ chối. \
                         Hãy hỏi lại người dùng."
                            .to_string(),
                        "timeout",
                    )
                };
                audit.decision = "deny";
                audit.decided_by = by.into();
                record_audit(self.audit.as_ref(), &audit);
                append_run_message(
                    store,
                    turn.session,
                    &state.transcript,
                    Message::tool_error(call.id.clone(), message.clone()),
                )
                .await?;
                io.on_tool_end(&call.id, &call.name, false, &message);
            }
        }
        Ok(())
    }
}

/// (D30) Ghi lại kế hoạch gần nhất khi model gọi `update_plan` hợp lệ, rồi phát
/// sự kiện cho UI. `args` là JSON không tin cậy: chỉ ghi khi khớp schema và ràng
/// buộc; sai thì tool trả lỗi rõ ràng cho model tự sửa, không phát kế hoạch sai.
pub(super) async fn record_plan(io: &dyn RunIo, state: &TurnState, call: &ToolCall) {
    if call.name != bean_tools::builtin::plan::PLAN_TOOL {
        return;
    }
    let Some(steps) = bean_tools::builtin::plan::parse_plan_steps(&call.args) else {
        return;
    };
    *state.last_plan.lock().await = steps.clone();
    io.on_plan(&steps);
}
