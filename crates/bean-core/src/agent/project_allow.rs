//! Allowlist "Luôn cho phép (project)" — quyết định xác nhận bền vững theo project
//! (D32, bảng `project_tool_allows`).
//!
//! # Vì sao tách khỏi `tool_call`
//!
//! Đây là một **trách nhiệm riêng**: tra/persist allowlist trong store. `tool_call.rs`
//! chỉ điều phối; mọi quy tắc của allowlist nằm ở đây để không rải rác và để file
//! điều phối không vượt trần 600 dòng (guardrail `tests/architecture.rs`).
//!
//! # Rào chắn (giữ nguyên như confirm thường)
//!
//! * **deny-list** — mẫu nguy hiểm (vd `rm -rf /`) luôn hỏi, không bao giờ vào allowlist;
//! * **`Dangerous`** — chỉ tool `Risk::Confirm` được phép;
//! * **run nền** (scheduler, mục 14) — không ai duyệt ban đầu nên không hưởng;
//! * **sinh sóng qua untrusted** (mục 15.4 bị vô hiệu cố ý): nếu project-allow cũng
//!   bị untrusted vô hiệu như session-allow thì dev lượt nào cũng đọc file trước khi
//!   ghi → vẫn hỏi liên tục, tính năng vô dụng. Trade-off này đã được người dùng
//!   phê duyệt khi thiết kế D32; bù lại checkpoint workspace vẫn chụp trước mọi ghi.

use bean_security::policy::{PolicyDecision, deny_list_reason};
use bean_types::Risk;

use crate::store::Store;

/// Tool call có đủ điều kiện vào allowlist project không (điều kiện hiển thị nút
/// "Luôn cho phép (project)" trên thẻ confirm và điều kiện tra DB).
///
/// Cùng điều kiện "cho phép trong phiên" (chỉ `Confirm`, không khớp deny-list) —
/// nhưng KHÔNG bị untrusted vô hiệu (xem đầu file).
pub(super) fn eligible(risk: Risk, tool: &str, args: &serde_json::Value) -> bool {
    risk == Risk::Confirm && deny_list_reason(tool, args).is_none()
}

/// Tra allowlist cho một tool call sắp chạy; trả về quyết định policy (có thể đã
/// được nâng thành `Allowed`) cùng cờ `project_allowed` để audit ghi đúng nguồn.
///
/// Lỗi store ⇒ **fail-closed**: hỏi xác nhận như thường thay vì chạy không duyệt.
pub(super) async fn resolve(
    store: &dyn Store,
    project: &str,
    tool: &str,
    risk: Risk,
    args: &serde_json::Value,
    decision: PolicyDecision,
    background: bool,
) -> (PolicyDecision, bool) {
    if !matches!(decision, PolicyDecision::NeedsConfirm { .. })
        || !eligible(risk, tool, args)
        || background
    {
        return (decision, false);
    }
    match store.project_tool_allowed(project, tool).await {
        Ok(true) => {
            tracing::info!(
                tool,
                project,
                "tool đã được allowlist cho project (D32) — bỏ qua confirm"
            );
            (PolicyDecision::Allowed, true)
        }
        Ok(false) => (decision, false),
        Err(error) => {
            tracing::warn!(
                error = %error,
                tool,
                "không tra được project-allow — hỏi xác nhận như thường"
            );
            (decision, false)
        }
    }
}

/// Lưu allowlist khi người dùng chọn "Luôn cho phép (project)" trên thẻ confirm.
///
/// Trả về nhãn audit (`allow_in_project` khi ghi DB thành công, `allow` khi chỉ
/// chạy được lần này) cùng actor đã chuẩn hoá. Lỗi ghi chỉ cảnh báo — hành động
/// lần này vẫn chạy (người dùng đã duyệt); lần sau sẽ hỏi lại.
pub(super) async fn persist(
    store: &dyn Store,
    project: &str,
    tool: &str,
    decided_by: &str,
) -> (&'static str, String) {
    match store
        .allow_tool_for_project(project, tool, decided_by)
        .await
    {
        Ok(()) => {
            tracing::info!(tool, project, "đã lưu allowlist project (D32)");
            ("allow_in_project", decided_by.to_string())
        }
        Err(error) => {
            tracing::warn!(
                error = %error,
                tool,
                "không ghi được project-allow — lần sau sẽ hỏi lại"
            );
            ("allow", decided_by.to_string())
        }
    }
}
