//! Nội dung **thẻ xác nhận** (mục 12.1.4): những gì người dùng đọc trước khi bấm
//! Duyệt/Từ chối.
//!
//! Tách khỏi `tool_call` vì đây là trách nhiệm dựng văn bản trình bày, không phải
//! điều phối thực thi — và module dưới `src/agent/` có trần 600 dòng
//! (tests/architecture.rs). Hai nguồn làm giàu thẻ:
//!
//! * **D27** — tool tự mô tả thay đổi qua [`bean_tools::Tool::confirm_details`]
//!   (diff của `write_file`/`edit_file`, cảnh báo `old` không khớp duy nhất),
//!   **thay thế** preview `k=v` khi đo được để content không hiện hai lần;
//! * **D26** — với `rollback_workspace`, danh sách thay đổi thật sẽ bị hoàn tác.

use super::*;
use crate::agent::audit::record_audit;
use crate::run_io::{ConfirmAsk, Decision, RunIo};
use crate::store::Store;
use tokio_util::sync::CancellationToken;

/// Hành động sau khi xử lý quyết định policy/confirm.
pub enum ConfirmAction {
    /// Tool được phép chạy — luồng tiếp tục đến checkpoint và thực thi.
    Continue,
    /// Tool đã bị từ chối/hết hạn/huỷ — đã ghi message kết quả và on_tool_end,
    /// caller cần `return Ok(())`.
    Stop,
}

/// Ngữ cảnh truyền vào [`handle_policy_decision`] — gom tham số để tránh quá
/// nhiều đối số hàm (clippy::too_many_arguments).
pub(crate) struct PolicyDecisionCtx<'a> {
    pub call: &'a ToolCall,
    pub tool: Option<&'a dyn bean_tools::Tool>,
    pub workspace: &'a dyn bean_tools::WorkspaceFs,
    pub state: &'a TurnState,
    pub session_policy: &'a SessionPolicy,
    pub store: &'a dyn Store,
    pub session: bean_types::SessionId,
    pub project: &'a str,
    pub io: &'a dyn RunIo,
    pub cancel: &'a CancellationToken,
    /// (D50.1) Giải thích một dòng do model viết cho thẻ xác nhận.
    pub purpose: Option<String>,
    pub args_preview: &'a str,
    pub audit_log: Option<&'a Arc<AuditLog>>,
    pub untrusted_seen: bool,
    pub rbac_role: Option<&'a str>,
}

/// Xử lý quyết định `PolicyDecision` (Allowed / NeedsConfirm) cho một tool call:
/// - Nếu `Allowed`: ghi risk note nếu tool không Safe, audit là allow.
/// - Nếu `NeedsConfirm`: hỏi người dùng qua `io.confirm`, xử lý Allow/Deny/
///   AllowInSession/AllowInProject, ghi risk note, audit, message kết quả.
///
/// Trả về `ConfirmAction::Stop` khi caller phải `return Ok(())` từ `run_tool_call`.
pub(super) async fn handle_policy_decision(
    decision: PolicyDecision,
    project_allowed: bool,
    risk: Risk,
    ctx: PolicyDecisionCtx<'_>,
    audit: &mut bean_security::audit::AuditEntry,
) -> Result<ConfirmAction, AgentError> {
    let PolicyDecisionCtx {
        call,
        tool,
        workspace,
        state,
        session_policy,
        store,
        session,
        project,
        io,
        cancel,
        purpose,
        args_preview,
        audit_log,
        untrusted_seen,
        rbac_role,
        ..
    } = ctx;

    match decision {
        PolicyDecision::Allowed => {
            audit.decision = "allow";
            audit.decided_by = if project_allowed {
                "project_allow"
            } else {
                "policy"
            }
            .into();
            if risk != Risk::Safe {
                state
                    .push_risk_note(format!(
                        "tool `{}` ({risk:?}) được phép ({})",
                        call.name, audit.decided_by
                    ))
                    .await;
            }
            Ok(ConfirmAction::Continue)
        }
        PolicyDecision::NeedsConfirm { allow_in_session } => {
            if cancel.is_cancelled() {
                append_run_message(
                    store,
                    session,
                    &state.transcript,
                    Message::tool_error(call.id.clone(), CANCELLED_MSG.to_string()),
                )
                .await?;
                io.on_tool_end(&call.id, &call.name, false, CANCELLED_MSG);
                audit.decision = "deny";
                audit.decided_by = "cancelled".into();
                record_audit(audit_log, audit);
                return Ok(ConfirmAction::Stop);
            }
            let prompt = build_confirm_prompt(
                tool,
                workspace,
                call,
                args_preview,
                state.checkpoint.lock().await.clone(),
            )
            .await;
            let allow_in_project = project_allow::eligible(risk, &call.name, &call.args);
            let replied = if io.is_background() && untrusted_seen {
                Some(Decision::Deny)
            } else {
                io.confirm(ConfirmAsk {
                    id: &call.id,
                    tool: &call.name,
                    risk,
                    prompt: &prompt,
                    allow_in_session,
                    allow_in_project,
                    timeout: CONFIRM_TIMEOUT,
                    role: rbac_role,
                    purpose: purpose.as_deref(),
                })
                .await
            };
            let actor = io.decision_actor();
            match replied {
                Some(Decision::Allow) => {
                    audit.decision = "allow";
                    audit.decided_by = actor.unwrap_or_else(|| "user".into());
                    if risk != Risk::Safe {
                        state
                            .push_risk_note(format!(
                                "tool `{}` ({risk:?}) được người dùng duyệt",
                                call.name
                            ))
                            .await;
                    }
                    Ok(ConfirmAction::Continue)
                }
                Some(Decision::AllowInSession) if allow_in_session => {
                    session_policy.allow(&call.name);
                    audit.decision = "allow_in_session";
                    audit.decided_by = actor.unwrap_or_else(|| "user".into());
                    if risk != Risk::Safe {
                        state
                            .push_risk_note(format!(
                                "tool `{}` ({risk:?}) được người dùng duyệt (trong phiên)",
                                call.name
                            ))
                            .await;
                    }
                    Ok(ConfirmAction::Continue)
                }
                Some(Decision::AllowInProject) if allow_in_project => {
                    let by = actor.unwrap_or_else(|| "user".into());
                    session_policy.allow(&call.name);
                    let (label, decided_by) =
                        project_allow::persist(store, project, &call.name, &by).await;
                    audit.decision = label;
                    audit.decided_by = decided_by;
                    if risk != Risk::Safe {
                        state
                            .push_risk_note(format!(
                                "tool `{}` ({risk:?}) được người dùng duyệt (dự án)",
                                call.name
                            ))
                            .await;
                    }
                    Ok(ConfirmAction::Continue)
                }
                Some(Decision::AllowInSession)
                | Some(Decision::AllowInProject)
                | Some(Decision::Deny) => {
                    if risk != Risk::Safe {
                        state
                            .push_risk_note(format!(
                                "tool `{}` ({risk:?}) bị người dùng từ chối",
                                call.name
                            ))
                            .await;
                    }
                    audit.decision = "deny";
                    audit.decided_by = actor.unwrap_or_else(|| "user".into());
                    record_audit(audit_log, audit);
                    let message = "Người dùng đã từ chối hành động này.".to_string();
                    append_run_message(
                        store,
                        session,
                        &state.transcript,
                        Message::tool_error(call.id.clone(), message.clone()),
                    )
                    .await?;
                    io.on_tool_end(&call.id, &call.name, false, &message);
                    Ok(ConfirmAction::Stop)
                }
                None => {
                    if risk != Risk::Safe {
                        let reason = if cancel.is_cancelled() {
                            "bị huỷ"
                        } else {
                            "hết thời gian chờ"
                        };
                        state
                            .push_risk_note(format!("tool `{}` ({risk:?}) bị {reason}", call.name))
                            .await;
                    }
                    let message = if cancel.is_cancelled() {
                        CANCELLED_MSG.to_string()
                    } else {
                        "Hết thời gian chờ xác nhận — hành động bị từ chối.".to_string()
                    };
                    audit.decision = "deny";
                    record_audit(audit_log, audit);
                    append_run_message(
                        store,
                        session,
                        &state.transcript,
                        Message::tool_error(call.id.clone(), message.clone()),
                    )
                    .await?;
                    io.on_tool_end(&call.id, &call.name, false, &message);
                    Ok(ConfirmAction::Stop)
                }
            }
        }
    }
}

/// Dựng prompt xác nhận cho một tool call.
///
/// `tool` là tool đã tra từ registry (có thể `None` khi tool không tồn tại — khi đó
/// chỉ còn preview); `checkpoint` là handle clone từ `TurnState` tại thời điểm hỏi
/// (chỉ rollback dùng). Đo trên `workspace` **hiện tại** — file có thể đã khác từ lúc
/// model sinh args.
pub(super) async fn build_confirm_prompt(
    tool: Option<&dyn bean_tools::Tool>,
    workspace: &dyn bean_tools::WorkspaceFs,
    call: &ToolCall,
    args_preview: &str,
    checkpoint: Option<Arc<RunCheckpoint>>,
) -> String {
    let deny_note = deny_list_reason(&call.name, &call.args)
        .map(|reason| format!("\n[cảnh báo deny-list] {}", reason.label))
        .unwrap_or_default();
    let mut prompt = match tool.and_then(|tool| tool.confirm_details(workspace, &call.args)) {
        Some(details) => format!("{} {details}{deny_note}", call.name),
        None => format!("{} {}{deny_note}", call.name, args_preview),
    };
    // (D26) Thẻ xác nhận của rollback hiển thị **danh sách thay đổi thật** đo tại
    // thời điểm hỏi — model không thể che giấu những gì sẽ bị hoàn tác.
    if call.name == bean_tools::ROLLBACK_TOOL
        && let Some(handle) = checkpoint
    {
        match handle.changes(workspace.root()).await {
            Ok(changes) if changes.is_empty() => {
                prompt.push_str("\n\nKhông có thay đổi nào kể từ checkpoint.");
            }
            Ok(changes) => {
                prompt.push_str(&format!(
                    "\n\nSẽ hoàn tác về {}:\n{}",
                    handle.label(),
                    changes.summary()
                ));
            }
            Err(error) => {
                prompt.push_str(&format!("\n\nKhông so sánh được thay đổi: {error}"));
            }
        }
    }
    prompt
}
