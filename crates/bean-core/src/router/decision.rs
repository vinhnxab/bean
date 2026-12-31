//! Quyết định của người dùng: giải quyết confirm (allow/session/deny) và
//! duyệt/từ chối skill nháp (agents.md mục 9 + 10).

use super::*;
use crate::store::ConfirmLogEntry;

impl Router {
    /// Duyệt skill nháp sau khi actor đã xác thực ở lớp channel.
    ///
    /// Phân quyền `actor` là việc của `Router` (danh tính người gọi); phần catalog và
    /// đồng bộ index thuộc [`SkillCoordinator`].
    pub async fn approve_draft(
        &self,
        id: &str,
        actor: &str,
    ) -> Result<SkillDraftDecision, RouterError> {
        let result = if let Err(error) = self.authorize_actor(actor) {
            Err(error)
        } else {
            self.inner.skills.approve_draft(id).await
        };
        self.audit_draft_decision("skill_draft_approve", "allow", id, actor, &result);
        result
    }

    /// Bỏ skill nháp; không reload vì không có skill nào được kích hoạt.
    pub async fn reject_draft(
        &self,
        id: &str,
        actor: &str,
    ) -> Result<SkillDraftDecision, RouterError> {
        let result = if let Err(error) = self.authorize_actor(actor) {
            Err(error)
        } else {
            self.inner.skills.reject_draft(id).await
        };
        self.audit_draft_decision("skill_draft_reject", "deny", id, actor, &result);
        result
    }

    /// K19: quyết định duyệt/bỏ skill nháp phải còn dấu vết bền (actor, thời điểm,
    /// draft nào, thành công hay lỗi) — cùng định dạng JSONL tool call, dù quyết định
    /// đến từ web hay Telegram (`/approve <id>`, `/reject <id>`). Lỗi ghi chỉ cảnh báo,
    /// không làm hỏng quyết định; draft sau khi bị bỏ bị xoá khỏi `_drafts` nên dòng
    /// audit này là bằng chứng duy nhất còn lại.
    fn audit_draft_decision(
        &self,
        event: &'static str,
        outcome: &'static str,
        draft_id: &str,
        actor: &str,
        result: &Result<SkillDraftDecision, RouterError>,
    ) {
        let Some(log) = &self.inner.audit else {
            return;
        };
        let args = match result {
            Ok(decided) => serde_json::json!({
                "draft_id": draft_id,
                "name": decided.name,
                "status": decided.status.as_str(),
            }),
            Err(_) => serde_json::json!({ "draft_id": draft_id }),
        };
        let channel = actor.split(':').next().unwrap_or(actor);
        let mut entry = bean_security::entry_now(0, channel, event, &args);
        entry.ok = Some(result.is_ok());
        entry.decision = outcome;
        entry.decided_by = actor.to_string();
        entry.error = result.as_ref().err().map(ToString::to_string);
        if let Err(error) = log.record(&entry) {
            tracing::warn!(error = %error, "Failed to audit draft decision");
        }
    }

    pub(super) fn authorize_actor(&self, actor: &str) -> Result<(), RouterError> {
        let config = read_lock(&self.inner.config)?;
        if config
            .agent
            .allowed_users
            .iter()
            .any(|allowed| allowed == actor)
        {
            Ok(())
        } else {
            Err(RouterError::Forbidden(actor.to_string()))
        }
    }

    /// Phản hồi hợp lệ đầu tiên thắng; response sau trả `ConfirmNotFound`.
    ///
    /// Quy tắc "ai thắng trước / đúng `actor` / chỉ `Confirm` mới được cho phép trong
    /// phiên" nằm ở [`ConfirmRegistry`]; ở đây chỉ trả quyết định về `RunIo` đang chờ
    /// và phát sự kiện ra ngoài.
    pub async fn resolve_confirm(
        &self,
        confirm_id: &str,
        decision: Decision,
        actor: &str,
    ) -> Result<(), RouterError> {
        let id = ConfirmId::new(confirm_id);
        let resolved = {
            let mut state = lock(&self.inner.state)?;
            ConfirmRegistry::resolve(&mut state, &id, decision, actor)?
        };
        resolved
            .sender
            .send(Confirmation {
                decision,
                actor: actor.to_string(),
            })
            .map_err(|_| RouterError::ConfirmNotFound)?;
        // S4: quyết định confirm phải còn dấu vết bền để thẻ duyệt hiện lại trong
        // lịch sử phiên (nguồn sự thật là DB, không phải WS). Lỗi ghi chỉ cảnh báo —
        // quyết định đã trả cho run rồi, không thể thu hồi.
        let entry = ConfirmLogEntry {
            session_id: resolved.closed.session_id,
            run_id: resolved.closed.run_id.as_str().to_string(),
            confirm_id: resolved.closed.confirm_id.as_str().to_string(),
            tool: resolved.closed.tool,
            risk: risk_str(resolved.closed.risk).to_string(),
            prompt: resolved.closed.prompt,
            outcome: match decision {
                Decision::Allow | Decision::AllowInSession | Decision::AllowInProject => "allowed",
                Decision::Deny => "denied",
            }
            .to_string(),
            decided_by: actor.to_string(),
            role: resolved.closed.role.unwrap_or_default(),
            created_at: resolved.closed.requested_at,
            resolved_at: bean_types::time::rfc3339(self.inner.clock.now()),
        };
        if let Err(error) = self.inner.store.record_confirm(&entry).await {
            tracing::warn!(error = %error, confirm_id = %entry.confirm_id, "Failed to write confirmation log");
        }
        self.emit(RunEvent::ConfirmResolved {
            session_id: resolved.session_id,
            run_id: resolved.run_id,
            confirm_id: id,
            outcome: match decision {
                Decision::Allow | Decision::AllowInSession | Decision::AllowInProject => {
                    ConfirmOutcome::Allowed
                }
                Decision::Deny => ConfirmOutcome::Denied,
            },
        });
        Ok(())
    }

    /// Đăng ký một yêu cầu xác nhận và phát `RunEvent::ConfirmRequest`.
    ///
    /// Nhận [`ConfirmRequest`] thay vì 7 đối số rời rạc: cấu trúc này đã dùng để gọi
    /// [`ConfirmRegistry::begin`], truyền xuyên suốt giúp không lệch định nghĩa và bỏ
    /// được `#[allow(clippy::too_many_arguments)]` trần.
    ///
    /// # Errors
    /// [`RouterError::Random`] khi OS không cấp được entropy cho `confirm_id`.
    pub(super) fn begin_confirm(
        &self,
        request: ConfirmRequest,
    ) -> Result<(ConfirmId, oneshot::Receiver<Confirmation>), RouterError> {
        let (receiver, announce) = {
            let mut state = lock(&self.inner.state)?;
            let now = bean_types::time::rfc3339(self.inner.clock.now());
            ConfirmRegistry::begin(
                &mut state,
                self.inner.options.confirm_timeout,
                &now,
                request,
            )?
        };
        // Phát đúng những gì đã lưu trong sổ (`timeout`, `role`) — không tính lại,
        // nếu lệch thì UI đếm ngược và HUB gắn agent sẽ sai.
        self.emit(RunEvent::ConfirmRequest {
            requested_at: announce.requested_at,
            session_id: announce.session_id,
            run_id: announce.run_id,
            confirm_id: announce.confirm_id.clone(),
            prompt: announce.prompt,
            risk: announce.risk,
            allow_session_option: announce.allow_session_option,
            allow_project_option: announce.allow_project_option,
            timeout_seconds: announce.timeout_seconds,
            role: announce.role,
            purpose: announce.purpose,
        });
        Ok((announce.confirm_id, receiver))
    }

    pub(super) async fn expire_confirm(
        &self,
        confirm_id: &ConfirmId,
        outcome: ConfirmOutcome,
    ) -> bool {
        let removed = lock(&self.inner.state)
            .ok()
            .and_then(|mut state| ConfirmRegistry::expire(&mut state, confirm_id));
        let Some(closed) = removed else {
            return false;
        };
        let entry = ConfirmLogEntry {
            session_id: closed.session_id,
            run_id: closed.run_id.as_str().to_string(),
            confirm_id: closed.confirm_id.as_str().to_string(),
            tool: closed.tool,
            risk: risk_str(closed.risk).to_string(),
            prompt: closed.prompt,
            outcome: match outcome {
                ConfirmOutcome::Expired => "expired",
                ConfirmOutcome::Allowed | ConfirmOutcome::Denied => "denied",
            }
            .to_string(),
            // Không có ai quyết định — hệ thống tự hết hạn/huỷ.
            decided_by: String::new(),
            role: closed.role.unwrap_or_default(),
            created_at: closed.requested_at,
            resolved_at: bean_types::time::rfc3339(self.inner.clock.now()),
        };
        if let Err(error) = self.inner.store.record_confirm(&entry).await {
            tracing::warn!(error = %error, confirm_id = %entry.confirm_id, "Failed to log expired confirmation");
        }
        self.emit(RunEvent::ConfirmResolved {
            session_id: closed.session_id,
            run_id: closed.run_id,
            confirm_id: confirm_id.clone(),
            outcome,
        });
        true
    }
}

/// Mức rủi ro → chuỗi lưu trong `confirm_log` (serde snake_case của `Risk`).
pub(super) fn risk_str(risk: Risk) -> &'static str {
    match risk {
        Risk::Safe => "safe",
        Risk::Confirm => "confirm",
        Risk::Dangerous => "dangerous",
    }
}
