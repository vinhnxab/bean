//! Thực thi một tool call: xác định rủi ro, xin xác nhận, chạy, cắt output,
//! ghi audit và trả về `Message` kết quả (`Agent::run_tool_call`).

use super::audit::{record_audit, record_hook_audit};
use super::confirm::build_confirm_prompt;
use super::exec::ExecResult;
use super::exec::ensure_run_checkpoint;
use super::hooks::{HookPayload, truncate_hook_output};
use super::output::{args_preview, hash_args, truncate_output};
use super::*;

impl<'a> Agent<'a> {
    /// Chạy **một** tool call: chặn RBAC ở tầng thực thi, xin xác nhận theo policy,
    /// thực thi (timeout), cắt output, ghi transcript + audit và cập nhật [`TurnState`].
    ///
    /// Rút khỏi [`Agent::run`] để vòng lặp chỉ còn phần điều phối. Nhánh "bỏ qua lời
    /// gọi này" từng là `continue` trong thân cũ, nay là `return Ok(())` — cùng ngữ nghĩa
    /// vì caller vẫn xử lý các tool call còn lại của lượt.
    ///
    /// # Errors
    /// [`AgentError`] chỉ khi ghi transcript vào store lỗi; lỗi của bản thân tool được
    /// hoá thành tool result `is_error` (agents.md mục 6) chứ không `Err`.
    pub(super) async fn run_tool_call(
        &self,
        turn: &Turn<'_>,
        state: &TurnState,
        session_policy: &SessionPolicy,
        call: &ToolCall,
    ) -> Result<(), AgentError> {
        let store = self.store;
        let registry = self.registry;
        let config = self.config;
        let audit_log = self.audit.clone();
        let alerts = self.alerts.clone();
        let session = turn.session;
        let io = &turn.io;
        let cancel = &turn.cancel;
        let channel = turn.channel;
        let permissions = turn.permissions;
        let project = turn.project;

        // (M21.5) **Chốt chặn thứ hai ở tầng thực thi.** Lọc ở `specs_visible_to` đã ngăn
        // model *thấy* tool ngoài quyền, nhưng `args` là JSON không tin cậy: nội dung
        // untrusted (mục 15.4) hoặc model bị ảo giác vẫn có thể bịa ra tên tool. Dùng
        // **cùng** `RolePermissions` và **cùng** hàm `allows` ⇒ không thể lệch nhau
        // giữa lúc lọc payload và lúc chạy, và không có logic RBAC thứ hai rải rác.
        if !registry.allows(&call.name, permissions) {
            let message = format!(
                "Bạn không có quyền (`{}`) gọi tool `{}`.",
                permissions.role, call.name
            );
            tracing::warn!(
                tool = %call.name,
                role = %permissions.role,
                "từ chối tool call ngoài quyền của role"
            );
            append_run_message(
                store,
                session,
                &state.transcript,
                Message::tool_error(call.id.clone(), message.clone()),
            )
            .await?;
            io.on_tool_start(&call.id, &call.name, Risk::Dangerous, &call.name, "");
            io.on_tool_end(&call.id, &call.name, false, &message);
            return Ok(());
        }

        // (Runtime toggle) Chốt chặn thứ ba: tool bị quản trị viên tắt qua UI. `specs()`
        // đã ẩn tool khỏi payload model, nhưng `args` là JSON không tin cậy và tool có
        // thể bị tắt giữa chừng một lượt đang chạy — model phải đọc được thông báo rõ
        // ràng để tự đổi cách thay vì gọi lại lệnh vừa chặn (agents.md mục 6).
        if registry.is_disabled(&call.name) {
            let message = format!(
                "Tool `{}` đã bị tắt bởi quản trị viên. Hãy làm nhiệm vụ theo cách khác, \
                 không thử gọi lại tool này.",
                call.name
            );
            tracing::warn!(tool = %call.name, "chặn tool call bị tắt runtime");
            append_run_message(
                store,
                session,
                &state.transcript,
                Message::tool_error(call.id.clone(), message.clone()),
            )
            .await?;
            io.on_tool_start(&call.id, &call.name, Risk::Dangerous, &call.name, "");
            io.on_tool_end(&call.id, &call.name, false, &message);
            return Ok(());
        }

        let tool = registry.get(&call.name);
        let risk = tool
            .as_deref()
            .map_or(bean_types::Risk::Safe, |tool| tool.risk(&call.args));

        // (M27) Lượt voice (`safe_only`) chỉ được chạy tool `Risk::Safe`. Đây là chốt chặn
        // ở tầng thực thi dùng **cùng** struct `RolePermissions` mà Router đã resolve —
        // model không thể gọi gián tiếp tool nguy hiểm dù ảo giác sinh ra tên tool (args
        // là JSON không tin cậy). Không hỏi xác nhận: lượt giọng nói không có kênh trực
        // quan để duyệt, nên thay vì treo chờ thì chặn và báo model rõ ràng.
        if permissions.safe_only && risk != Risk::Safe {
            let message = format!(
                "Lượt này bắt nguồn từ giọng nói (voice) nên chỉ được chạy tool an toàn (Safe). \
                 Tool `{}` có mức rủi ro cao hơn và đã bị chặn. Hãy dùng tool đọc/tra cứu hoặc \
                 hỏi người dùng gõ thay vì nói.",
                call.name
            );
            tracing::warn!(tool = %call.name, role = %permissions.role, "chặn tool nguy hiểm trong lượt voice (safe_only)");
            append_run_message(
                store,
                session,
                &state.transcript,
                Message::tool_error(call.id.clone(), message.clone()),
            )
            .await?;
            io.on_tool_start(&call.id, &call.name, risk, &call.name, "");
            io.on_tool_end(&call.id, &call.name, false, &message);
            return Ok(());
        }

        // (D30) Plan mode — chốt chặn kế hoạch: interception lời xin duyệt + gate
        // tool ghi khi kế hoạch chưa được duyệt (chi tiết `agent/plan_gate`).
        if self
            .intercept_plan_approval(turn, state, call, risk)
            .await?
        {
            return Ok(());
        }
        if self.enforce_plan_gate(turn, state, call, risk).await? {
            return Ok(());
        }

        let args_preview = args_preview(&call.args);
        io.on_tool_start(&call.id, &call.name, risk, &call.name, &args_preview);

        // (D25/D30) Kế hoạch bước: phát sự kiện **trước khi** tool chạy để UI cập
        // nhật tức thì; đồng thời ghi lại kế hoạch gần nhất — `request_plan_approval`
        // dựng prompt từ đây, không tin tham số model gửi kèm lời xin duyệt
        // (chi tiết `agent/plan_gate::record_plan`).
        super::plan_gate::record_plan(io.as_ref(), state, call).await;

        if cancel.is_cancelled() {
            append_run_message(
                store,
                session,
                &state.transcript,
                Message::tool_error(call.id.clone(), CANCELLED_MSG),
            )
            .await?;
            io.on_tool_end(&call.id, &call.name, false, CANCELLED_MSG);
            return Ok(());
        }

        // (M21.1) Workspace của **project profile** của lượt này; rơi về workspace
        // chung khi project không có thư mục riêng. Nhờ vậy `MEMORY.md`/`USER.md` và
        // mọi thao tác file của hai project không lẫn nhau.
        let workspace = match registry.workspace_for(project) {
            Some(workspace) => workspace,
            None => {
                let message = format!("registry thiếu workspace cho project `{project}`");
                append_run_message(
                    store,
                    session,
                    &state.transcript,
                    Message::tool_error(call.id.clone(), message.clone()),
                )
                .await?;
                io.on_tool_end(&call.id, &call.name, false, &message);
                return Ok(());
            }
        };
        let ctx = ToolCtx {
            workspace,
            session,
            cancel: io.cancel_token().clone(),
            untrusted_seen: state.untrusted_seen.clone(),
            project: project.to_string(),
            alerts: alerts.clone(),
            checkpoint: state.checkpoint.lock().await.clone().map(|handle| {
                let handle: Arc<dyn bean_tools::WorkspaceCheckpoint> = handle;
                handle
            }),
            subagents: self.subagents.clone(),
        };

        let args_hash = hash_args(&call.args);
        let key = (call.name.clone(), args_hash);
        // Khoá chùm ngắn, không giữ qua `.await`: găng chống lặp chỉ đọc hai map rồi thoát.
        let repeat_guard_tripped = {
            let counts = state.failure_counts.lock().await;
            let consecutive = state.consecutive_same_failure.lock().await;
            counts.get(&key).copied().unwrap_or(0) >= 2 && consecutive.as_ref() == Some(&key)
        };
        if repeat_guard_tripped {
            let hint = format!(
                "Tool `{}` với cùng tham số đã thất bại 2 lần liên tiếp. Hãy thử cách khác.",
                call.name
            );
            append_run_message(
                store,
                session,
                &state.transcript,
                Message::tool_error(call.id.clone(), hint.clone()),
            )
            .await?;
            io.on_tool_end(&call.id, &call.name, false, &hint);
            *state.repeated_tool.lock().await = Some(call.name.clone());
            return Ok(());
        }

        // (Hooks) Pre-hook chạy TRƯỚC `decide()`: tool bị hook chặn thì người dùng không
        // bị hỏi xác nhận vô ích — cùng triết lý các chốt RBAC/disable/safe_only phía
        // trên. Hook là lệnh người dùng viết trong bean.toml (tin cậy ngang cấu hình)
        // nên tự chạy không confirm; dữ liệu call đi qua stdin JSON, không bao giờ qua
        // argv. Mã khác 0/spawn lỗi/timeout chỉ là cảnh báo — tool vẫn chạy (fail-open).
        if !self.hooks.is_empty() {
            let payload = HookPayload {
                tool: &call.name,
                session_id: session.get(),
                project,
                args: &call.args,
                ok: None,
                output: None,
            };
            let pre = self.hooks.run_pre(&payload, ctx.workspace.root()).await;
            for run in &pre.runs {
                record_hook_audit(
                    audit_log.as_ref(),
                    session.get(),
                    channel,
                    "hook_pre",
                    &call.name,
                    run,
                );
            }
            if pre.blocked {
                let reason = if pre.block_reason.is_empty() {
                    "hook từ chối hành động này".to_string()
                } else {
                    pre.block_reason.clone()
                };
                tracing::warn!(tool = %call.name, reason = %reason, "pre-hook chặn tool call");
                // Entry chính của tool: deny bởi hook (mục 15.8) — riêng phần entry của
                // từng hook đã ghi phía trên.
                let mut audit = entry_now(session.get(), channel, &call.name, &call.args);
                audit.decision = "deny";
                audit.decided_by = "hook".into();
                audit.ok = Some(false);
                audit.error = Some(reason.chars().take(300).collect());
                record_audit(audit_log.as_ref(), &audit);
                // Hook chặn là một thất bại của call: cộng sổ chống lặp (mục 6) để sau
                // 2 lần bị chặn giống nhau model nhận gợi ý đổi cách.
                let mut counts = state.failure_counts.lock().await;
                let count = counts.entry(key.clone()).or_insert(0);
                *count = count.saturating_add(1);
                *state.consecutive_same_failure.lock().await = Some(key.clone());
                let failed_twice = *count >= 2;
                drop(counts);
                let message = if failed_twice {
                    format!(
                        "Tool `{}` bị chặn bởi hook cấu hình (pre-hook): {reason}\
                         \n[Gợi ý] Hai lần gọi giống nhau đều bị hook chặn — hãy thử cách khác.",
                        call.name
                    )
                } else {
                    format!(
                        "Tool `{}` bị chặn bởi hook cấu hình (pre-hook): {reason}",
                        call.name
                    )
                };
                append_run_message(
                    store,
                    session,
                    &state.transcript,
                    Message::tool_error(call.id.clone(), message.clone()),
                )
                .await?;
                io.on_tool_end(&call.id, &call.name, false, &message);
                return Ok(());
            }
            for run in pre.runs.iter().filter(|run| run.decision == "warn") {
                tracing::warn!(
                    tool = %call.name,
                    matcher = %run.matcher,
                    error = ?run.error,
                    "pre-hook cảnh báo — tool vẫn chạy"
                );
            }
        }

        let untrusted = state.untrusted_seen.load(Ordering::SeqCst);
        let base_decision = decide(&call.name, risk, &call.args, untrusted, session_policy);
        // (D32) "Luôn cho phép (project)": tool `Confirm` đã được duyệt bền vững cho
        // project thì không hỏi lại — chi tiết `agent/project_allow` (rào chắn deny-list,
        // Dangerous và run nền giữ nguyên; sinh sóng qua untrusted là trade-off đã duyệt).
        let (decision, project_allowed) = project_allow::resolve(
            store,
            project,
            &call.name,
            risk,
            &call.args,
            base_decision,
            io.is_background(),
        )
        .await;

        // Kết quả ghi audit cho lời gọi này (mục 15.8) — điền dần rồi ghi DUY NHẤT
        // một lần ở cuối khối (trừ nhánh deny `continue` — ghi ngay trong nhánh).
        let mut audit = entry_now(session.get(), channel, &call.name, &call.args);
        match decision {
            PolicyDecision::Allowed => {
                audit.decision = "allow";
                audit.decided_by = if project_allowed {
                    "project_allow"
                } else {
                    "policy"
                }
                .into();
            }
            PolicyDecision::NeedsConfirm { allow_in_session } => {
                if cancel.is_cancelled() {
                    append_run_message(
                        store,
                        session,
                        &state.transcript,
                        Message::tool_error(call.id.clone(), CANCELLED_MSG),
                    )
                    .await?;
                    io.on_tool_end(&call.id, &call.name, false, CANCELLED_MSG);
                    audit.decision = "deny";
                    audit.decided_by = "cancelled".into();
                    record_audit(audit_log.as_ref(), &audit);
                    return Ok(());
                }
                let prompt = build_confirm_prompt(
                    tool.as_deref(),
                    ctx.workspace.as_ref(),
                    call,
                    &args_preview,
                    state.checkpoint.lock().await.clone(),
                )
                .await;
                // (D32) Hiện tuỳ chọn "Luôn cho phép (project)" — điều kiện chi tiết
                // `agent/project_allow::eligible`.
                let allow_in_project = project_allow::eligible(risk, &call.name, &call.args);
                let replied = if io.is_background() && untrusted {
                    Some(Decision::Deny)
                } else {
                    // (S5) Role của run xin duyệt: vòng lặp biết chính xác qua
                    // `permissions.role` — nguồn đúng hơn tra lại từ hàng đợi (khiến
                    // confirm của agent con bị gắn nhầm về role của Manager). RBAC tắt
                    // ⇒ `None`, giữ nguyên hành vi cũ (role chỉ là nhãn HUB).
                    let role = config.rbac_enabled().then_some(permissions.role.as_str());
                    io.confirm(ConfirmAsk {
                        id: &call.id,
                        tool: &call.name,
                        risk,
                        prompt: &prompt,
                        allow_in_session,
                        allow_in_project,
                        timeout: CONFIRM_TIMEOUT,
                        role,
                    })
                    .await
                };
                let actor = io.decision_actor();
                match replied {
                    Some(Decision::Allow) => {
                        audit.decision = "allow";
                        audit.decided_by = actor.unwrap_or_else(|| "user".into());
                    }
                    Some(Decision::AllowInSession) if allow_in_session => {
                        session_policy.allow(&call.name);
                        audit.decision = "allow_in_session";
                        audit.decided_by = actor.unwrap_or_else(|| "user".into());
                    }
                    Some(Decision::AllowInProject) if allow_in_project => {
                        let by = actor.unwrap_or_else(|| "user".into());
                        // (D32) Cho phép luôn cho project: lưu DB (bền vững qua restart,
                        // chia sẻ mọi user/agent con cùng project) + allow-in-session
                        // cho phiên hiện tại để không tra DB lại trong lượt đang chạy.
                        session_policy.allow(&call.name);
                        let (label, decided_by) =
                            project_allow::persist(store, project, &call.name, &by).await;
                        audit.decision = label;
                        audit.decided_by = decided_by;
                    }
                    Some(Decision::AllowInSession)
                    | Some(Decision::AllowInProject)
                    | Some(Decision::Deny) => {
                        audit.decision = "deny";
                        audit.decided_by = actor.unwrap_or_else(|| "user".into());
                        record_audit(audit_log.as_ref(), &audit);
                        let message = "Người dùng đã từ chối hành động này.".to_string();
                        append_run_message(
                            store,
                            session,
                            &state.transcript,
                            Message::tool_error(call.id.clone(), message.clone()),
                        )
                        .await?;
                        io.on_tool_end(&call.id, &call.name, false, &message);
                        return Ok(());
                    }
                    None => {
                        let message = if cancel.is_cancelled() {
                            audit.decided_by = "cancelled".into();
                            CANCELLED_MSG.to_string()
                        } else {
                            audit.decided_by = "timeout".into();
                            "Hết thời gian chờ xác nhận — hành động bị từ chối.".to_string()
                        };
                        audit.decision = "deny";
                        record_audit(audit_log.as_ref(), &audit);
                        append_run_message(
                            store,
                            session,
                            &state.transcript,
                            Message::tool_error(call.id.clone(), message.clone()),
                        )
                        .await?;
                        io.on_tool_end(&call.id, &call.name, false, &message);
                        return Ok(());
                    }
                }
            }
        }

        // (D26) Checkpoint workspace: chụp **một lần** cho mỗi lượt, trước tool đầu
        // tiên có mức rủi ro cao hơn `Safe` (điểm này chỉ đạt khi policy cho phép
        // hoặc người dùng đã duyệt). Riêng `rollback_workspace` KHÔNG kích hoạt chụp
        // (nó đọc checkpoint có sẵn; lượt chưa có gì thay đổi thì nó tự trả lỗi).
        // Lỗi chụp ⇒ TỪ CHỐI tool call — an toàn trước tiện nghi: không bao giờ ghi
        // file mà không có điểm hoàn tác khi tính năng đang bật. Model nhận lỗi rõ
        // ràng và báo người dùng, lịch sử giữ cặp hợp lệ.
        if risk != Risk::Safe && call.name != bean_tools::ROLLBACK_TOOL {
            match ensure_run_checkpoint(self.checkpoints.as_ref(), state, &ctx.workspace).await {
                Ok(Some(handle)) => {
                    *state.checkpoint.lock().await = Some(handle);
                }
                Ok(None) => {}
                Err(error) => {
                    let message = format!(
                        "Không tạo được checkpoint workspace trước khi chạy tool `{}`: {error}. \
                         Tool không được chạy vì an toàn. Hãy báo người dùng và dừng các hành động ghi.",
                        call.name
                    );
                    tracing::warn!(
                        tool = %call.name,
                        session = session.get(),
                        "từ chối tool ghi vì không chụp được checkpoint"
                    );
                    append_run_message(
                        store,
                        session,
                        &state.transcript,
                        Message::tool_error(call.id.clone(), message.clone()),
                    )
                    .await?;
                    io.on_tool_end(&call.id, &call.name, false, &message);
                    return Ok(());
                }
            }
        }

        // Chạy tool, đua với huỷ (mục 6) và timeout — chi tiết `agent/exec`:
        // trần riêng cho `spawn_agent` (S3), chuẩn hoá kết quả, giữ cặp hợp lệ khi
        // bị huỷ giữa chừng. Ghi DB diễn ra SAU khi select hoàn tất nên không bị
        // cắt giữa lúc ghi (cancel-safety của `select!`, mục 22.10).
        let exec_result = exec::run_with_timeout(
            registry,
            &ctx,
            call,
            config.security.tool_timeout_seconds,
            cancel,
        )
        .await;
        let ExecResult {
            ok,
            output,
            image: image_block,
            cancelled,
            ..
        } = exec_result;

        // Ảnh KHÔNG đi qua `truncate_output`: cắt theo ký tự một chuỗi base64 sẽ
        // sinh PNG hỏng. Trần byte đã do tool áp (`[browser].max_image_bytes`).
        let mut output = truncate_output(&output);
        // Audit **không** bao giờ ghi base64 (mục 15.8): chỉ ghi tham chiếu.
        if let Some(image) = image_block.as_ref() {
            audit.artifact = Some(format!(
                "image:{}:{}:{} bytes",
                image.media_type,
                image.sha256,
                image.data.len()
            ));
        }
        // (M4, mục 15.4) Bật cờ untrusted cho cả lượt khi tool trả nội dung ngoài lõi:
        // mọi confirm Confirm/Dangerous SAU đây sẽ hỏi lại, không "trong phiên".
        //
        // Có hai lớp, cùng dùng để không lệ thuộc vào một quy ước ngầm:
        // 1. `Tool::marks_untrusted()` — khai báo tường minh của tool. Đây là lớp
        //    chính: tool mới quên bọc sẽ bị test hồi quy bắt, không hỏng âm thầm.
        // 2. `contains_untrusted_block` — lưới an toàn cho output thực sự mang thẻ
        //    (kể cả tool tự bọc tay như `web_fetch`, hoặc lỗi từ MCP đã bọc sẵn).
        let marks_untrusted = registry
            .get(&call.name)
            .is_some_and(|tool| tool.marks_untrusted());
        if marks_untrusted || contains_untrusted_block(&output) {
            state.untrusted_seen.store(true, Ordering::SeqCst);
        }
        // Audit kết quả thực thi (mục 15.8) — lỗi ghi chỉ là cảnh báo, không làm hỏng run.
        audit.ok = Some(ok);
        if !ok {
            audit.error = Some(output.chars().take(300).collect());
        }
        record_audit(audit_log.as_ref(), &audit);

        // (Hooks) Post-hook: chạy sau khi tool hoàn tất (kể cả tool lỗi/hết thời gian);
        // bỏ qua khi lượt bị huỷ — tool chưa hoàn thành thì không có gì hậu xử lý.
        // Stdout nối vào tool result với nhãn `[hook]`, cắt ở 2.000 ký tự ranh giới
        // UTF-8, đặt TRƯỚC phần `[Gợi ý]` chống lặp để gợi ý luôn đứng cuối result.
        if !cancelled && !self.hooks.is_empty() {
            let payload = HookPayload {
                tool: &call.name,
                session_id: session.get(),
                project,
                args: &call.args,
                ok: Some(ok),
                output: Some(output.as_str()),
            };
            let post = self.hooks.run_post(&payload, ctx.workspace.root()).await;
            for run in &post.runs {
                record_hook_audit(
                    audit_log.as_ref(),
                    session.get(),
                    channel,
                    "hook_post",
                    &call.name,
                    run,
                );
            }
            let stdout = post.stdout.trim_end().to_string();
            if !stdout.is_empty() {
                output.push_str(&format!("\n[hook] {}", truncate_hook_output(&stdout)));
            }
        }
        // Cập nhật sổ chống lặp (mục 6). Trong nhóm song song, các task hoàn tất
        // theo thứ tự không xác định nên thứ tự cập nhật hai map này cũng vậy —
        // hành vi chặn lặp vẫn đúng cho các lượt **sau** nhóm; số thất bại cộng dồn
        // nguyên xác (saturating) nên không mất dữ liệu.
        //
        // Lượt bị **huỷ** không cộng sổ: đó là quyết định của người dùng, không phải
        // lỗi của model — cộng vào sẽ khiến hai call giống nhau bị huỷ song song
        // (lộ trình mục 5a) tính là "thất bại 2 lần" và gắn gợi ý sai vào result huỷ.
        let failed_twice = if cancelled {
            false
        } else if !ok {
            let mut counts = state.failure_counts.lock().await;
            let count = counts.entry(key.clone()).or_insert(0);
            *count = count.saturating_add(1);
            *state.consecutive_same_failure.lock().await = Some(key);
            *count >= 2
        } else {
            *state.consecutive_same_failure.lock().await = None;
            false
        };
        let output = if failed_twice {
            // Chèn gợi ý ngay trong tool result sau 2 lần thất bại giống nhau (mục 6).
            format!("{output}\n[Gợi ý] Hai lần gọi giống nhau đều thất bại — hãy thử cách khác.")
        } else {
            output
        };
        // (M26) Tool trả **ảnh** dùng `Message::tool_with_image`: caption vẫn
        // đi qua đường cắt ký tự như mọi tool, còn ảnh đi kèm nguyên vẹn.
        let result_message = match (ok, image_block) {
            (true, Some(image)) => Message::tool_with_image(call.id.clone(), output.clone(), image),
            (true, None) => Message::tool(call.id.clone(), output.clone()),
            (false, _) => Message::tool_error(call.id.clone(), output.clone()),
        };
        append_run_message(store, session, &state.transcript, result_message).await?;
        if ok
            && call.name == "load_skill"
            && let Some(name) = call.args.get("name").and_then(serde_json::Value::as_str)
        {
            state.loaded_skills.lock().await.insert(name.to_string());
        }
        io.on_tool_end(&call.id, &call.name, ok, &output);
        if cancelled {
            return Ok(());
        }
        Ok(())
    }
}
