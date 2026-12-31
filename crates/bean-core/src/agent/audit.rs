//! Ghi audit của vòng lặp agent (mục 15.8) — tách khỏi `tool_call` vì đây là
//! observability dùng chung cho **cả** đường tool chính lẫn đường hook.

use std::sync::Arc;

use bean_security::audit::{AuditEntry, AuditLog, entry_now};

/// Ghi một bản ghi audit — lỗi được log cảnh báo và **không** làm hỏng vòng lặp
/// (audit là observability, không phải rào cản an ninh — mục 15.8).
pub(super) fn record_audit(log: Option<&Arc<AuditLog>>, entry: &AuditEntry) {
    if let Some(log) = log
        && let Err(err) = log.record(entry)
    {
        tracing::warn!("Failed to write audit log: {err}");
    }
}

/// Ghi audit cho **một lần chạy hook** — entry riêng với `tool = hook_pre|hook_post`,
/// `decided_by = "hook:<matcher>"`. `ok` nghĩa là hook tự hoàn thành vai trò:
/// `allow`/`deny` đều là hành vi đúng của hook, chỉ `warn` (mã khác 0, spawn lỗi,
/// timeout) mới tính là hook không hoàn thành.
pub(super) fn record_hook_audit(
    log: Option<&Arc<AuditLog>>,
    session_id: i64,
    channel: &str,
    phase_tool: &'static str,
    tool: &str,
    run: &super::hooks::HookRun,
) {
    let mut entry = entry_now(
        session_id,
        channel,
        phase_tool,
        &serde_json::json!({"tool": tool, "matcher": run.matcher}),
    );
    entry.decision = run.decision;
    entry.decided_by = format!("hook:{}", run.matcher);
    entry.ok = Some(run.decision != "warn");
    entry.error = run.error.clone();
    record_audit(log, &entry);
}
