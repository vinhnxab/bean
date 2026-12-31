//! Vòng đời một run: `enqueue`, `spawn`, `execute`, `spawn_reflection`, `finish`
//! (agents.md mục 6 + 10). Hàng đợi theo session nằm ở [`queue`](super::queue).

use base64::Engine;

use super::decision::risk_str;
use super::*;
use crate::store::ConfirmLogEntry;

impl Router {
    pub(super) fn enqueue(&self, queued: QueuedRun) -> Result<(), RouterError> {
        let (start, position) = {
            let mut state = lock(&self.inner.state)?;
            match state.queue.enqueue(&queued) {
                Enqueued::Start => {
                    // "Cho phép tool trong phiên" chỉ tồn tại khi session có run thật.
                    state
                        .policies
                        .entry(queued.session_id)
                        .or_insert_with(|| Arc::new(SessionPolicy::new()));
                    (true, None)
                }
                Enqueued::Queued { position } => (false, Some(position)),
            }
        };
        if let Some(position) = position {
            self.emit(RunEvent::Queued {
                session_id: queued.session_id,
                run_id: queued.run_id.clone(),
                position,
            });
        }
        if start {
            self.spawn(queued);
        }
        Ok(())
    }

    pub(super) fn spawn(&self, queued: QueuedRun) {
        let router = self.clone();
        tokio::spawn(async move {
            router.execute(queued.clone()).await;
            router.finish(&queued.run_id, queued.session_id).await;
        });
    }

    /// Tên role hiển thị cho một user, dùng để gắn run/confirm về đúng agent.
    ///
    /// `None` khi RBAC tắt (`permissions_for` trả `unrestricted` với role `default`)
    /// — khi đó không có "agent con" nào để quy và HUB sẽ bỏ qua trạng thái theo agent,
    /// chỉ hiện phần Manager. Cố tình **không** trả `no-access`/`default` để tránh rò
    /// tên role nội bộ ra ngoài, và không ép đọc `RwLock` khi đang giữ khoá khác.
    pub(super) fn current_role(&self, incoming: &Incoming) -> Option<String> {
        let config = read_lock(&self.inner.config).ok()?;
        if !config.rbac_enabled() {
            return None;
        }
        let role = config.permissions_for(&incoming.user_id).role;
        if role == NO_ACCESS_ROLE || role == "default" {
            return None;
        }
        Some(role)
    }

    pub(super) async fn execute(&self, queued: QueuedRun) {
        let mut config = match read_lock(&self.inner.config) {
            Ok(config) => config.clone(),
            Err(error) => {
                self.emit_error(&queued, "router_state", &error.to_string());
                return;
            }
        };
        // (K16 phương án (b)) Đầu lượt kế tiếp của cùng phiên: thăng hạng đề xuất
        // reflection đang chờ — text lượt này không tiêu cực mới hiện draft + thông
        // báo. Slash command không qua `execute` nên không bao giờ thăng hạng.
        self.resolve_pending_promotion(&queued, &config).await;
        let policy = if queued.background_allowed_tools.is_some() {
            // Scheduler không dùng allow-in-session của một phiên tương tác.
            Arc::new(SessionPolicy::new())
        } else {
            lock(&self.inner.state)
                .ok()
                .and_then(|state| state.policies.get(&queued.session_id).cloned())
                .unwrap_or_else(|| Arc::new(SessionPolicy::new()))
        };
        let audit_channel = if queued.background_allowed_tools.is_some() {
            "scheduler"
        } else {
            &queued.incoming.channel
        };
        let io = Arc::new(RouterIo::new(
            Arc::downgrade(&self.inner),
            queued.session_id,
            queued.run_id.clone(),
            queued.incoming.user_id.clone(),
            queued.cancel.clone(),
            queued.background_allowed_tools.clone(),
        ));
        let skills_index = match self.inner.skills.index() {
            Ok(index) => index,
            Err(error) => {
                self.emit_error(&queued, "router_state", &error.to_string());
                return;
            }
        };
        // (M21.3) **Điểm quyết định RBAC duy nhất.** Router resolve role → `RolePermissions`
        // một lần mỗi run rồi truyền struct tuần tự hoá được xuống agent loop. Mọi lần lọc
        // tool (payload và tầng thực thi) đều dùng **cùng** struct này nên không thể lệch nhau,
        // và không logic RBAC nào nằm rải trong tool/role (ràng buộc `Plan.md` mục 4.3).
        let permissions: RolePermissions = config.permissions_for(&queued.incoming.user_id);
        // (M27) Lượt giọng nói push-to-talk chỉ được chạy tool `Risk::Safe`. Áp ở đúng
        // điểm resolve quyền duy nhất (M21.3) để cả lọc payload lẫn tầng thực thi dùng
        // chung một struct — không có logic RBAC thứ hai rải rác.
        let permissions = if queued.incoming.voice {
            permissions.restrict_to_safe_only()
        } else {
            permissions
        };
        // (D30) Plan mode: chặn tool ghi đến khi người dùng duyệt kế hoạch. Ràng buộc
        // bổ sung áp ở đúng điểm resolve quyền duy nhất (M21.3) — lọc payload và tầng
        // thực thi dùng chung struct này, agent con kế thừa qua dispatcher.
        let permissions = if queued.incoming.plan_mode {
            permissions.require_plan_approval()
        } else {
            permissions
        };
        // (M21.1) Project của lượt; `execute` chỉ chạy sau khi `submit` đã validate qua
        // `resolve_project`, nên ở đây dùng `unwrap_or(default)` là lưới an toàn.
        let project = queued
            .incoming
            .project
            .clone()
            .unwrap_or_else(|| bean_types::config::DEFAULT_PROJECT.to_string());
        tracing::debug!(
            run_id = %queued.run_id,
            user_id = %queued.incoming.user_id,
            role = %permissions.role,
            project = %project,
            "Resolving run permissions"
        );
        // Clone Arc khỏi RwLock ra local: borrow của `Arc<dyn LlmProvider>` sống đến
        // hết await (run_turn_outcome) mà không giữ read-lock qua `.await`.
        let llm = match read_lock(&self.inner.llm) {
            Ok(provider) => provider.clone(),
            Err(error) => {
                self.emit_error(&queued, "router_state", &error.to_string());
                return;
            }
        };
        // (M40/D37) Provider chuyên trách theo role: role khai `provider`/`model` trong
        // `[[roles]]` thì run này dùng provider đó thay vì provider toàn cục. Resolve
        // lỗi chỉ warn + fallback global — không bao giờ chặn run (D37.2). RBAC tắt ⇒
        // role "default" không có trong `[[roles]]` ⇒ giữ nguyên provider toàn cục.
        // Đổi cả `[llm]` của run theo profile của role (model/max_tokens/api_key_env)
        // để usage, ngân sách theo model và nhãn stream ghi đúng model đang chạy.
        use bean_types::config::AgentMode;
        let multi = match AgentMode::load(&config.data.dir) {
            Ok(mode) => mode == AgentMode::Multi,
            Err(error) => {
                tracing::warn!(%error, "Agent mode could not be read, using Single");
                false
            }
        };
        let llm = match multi
            .then(|| self.role_llm_effective(&config, &permissions.role))
            .flatten()
        {
            Some((provider, effective_llm)) => {
                tracing::info!(
                    run_id = %queued.run_id,
                    role = %permissions.role,
                    model = %effective_llm.model,
                    "Using role provider for run"
                );
                config.llm = effective_llm;
                provider
            }
            None => llm,
        };
        // (S3) Dispatcher sub-agent cho run này: snapshot config + io + cancel của
        // Manager. `None` (test/CLI/MCP) ⇒ `spawn_agent` trả lỗi rõ ràng.
        let subagents: Option<Arc<dyn bean_tools::SubagentRunner>> = multi.then(|| {
            let dispatcher: Arc<dyn bean_tools::SubagentRunner> = Arc::new(
                SubagentDispatcher::new(crate::agent::subagent::SubagentDispatcherParams {
                    store: self.inner.store.clone(),
                    llm: llm.clone(),
                    registry: self.inner.registry.clone(),
                    config: config.clone(),
                    audit: self.inner.audit.clone(),
                    skills_index: skills_index.clone(),
                    alerts: self.alert_sink(),
                    checkpoints: self.inner.checkpoints.clone(),
                    parent_io: io.clone(),
                    parent_chat_id: queued.incoming.chat_id.clone(),
                    plan_mode: permissions.plan_mode,
                    // (D32) Agent con dùng chung policy phiên với Manager — allow của
                    // người dùng không bị reset mỗi lần spawn.
                    parent_policy: policy.clone(),
                    max_concurrent_subagents: crate::agent::subagent::MAX_CONCURRENT_SUBAGENTS,
                    // (M40/D37) Agent con resolve provider theo role của chính nó khi được spawn.
                    role_llm: Some(Arc::new({
                        let router = self.clone();
                        move |config: &bean_types::config::Config, role: &str| {
                            router.role_llm_effective(config, role)
                        }
                    })),
                }),
            );
            dispatcher
        });
        let result = run_turn_outcome(RunTurnArgs {
            store: self.inner.store.as_ref(),
            registry: self.inner.registry.as_ref(),
            llm: llm.as_ref(),
            config: &config,
            session: queued.session_id,
            user_text: queued.incoming.text.clone(),
            user_image: queued.incoming.image.clone(),
            io,
            cancel: queued.cancel.clone(),
            session_policy: Some(policy),
            audit: self.inner.audit.clone(),
            channel: audit_channel,
            skills_index: &skills_index,
            permissions: &permissions,
            project: &project,
            alerts: self.alert_sink(),
            checkpoints: self.inner.checkpoints.clone(),
            subagents,
        })
        .await;
        match result {
            Ok(mut outcome) => {
                let should_reflect = outcome.ended == crate::agent::EndReason::Final
                    && outcome.tool_call_count
                        >= usize::try_from(config.learning.min_tool_calls).unwrap_or(usize::MAX);

                // Tổng hợp audio nếu voice enabled và có speech provider
                if queued.incoming.voice
                    && queued.server_speech.is_some()
                    && let Some(speech) = self.inner.speech.as_ref()
                {
                    match speech.synthesize(&outcome.text).await {
                        Ok(audio_output) => {
                            let audio_base64 =
                                base64::prelude::BASE64_STANDARD.encode(&audio_output.data);
                            outcome.audio_base64 = Some(audio_base64.clone());
                            outcome.mime = Some(audio_output.mime.clone());

                            self.emit(RunEvent::VoiceResponse {
                                session_id: queued.session_id,
                                run_id: queued.run_id.clone(),
                                audio_base64,
                                mime: audio_output.mime,
                            });
                        }
                        Err(error) => {
                            tracing::warn!(
                                run_id = %queued.run_id,
                                error = %error,
                                "TTS failed"
                            );
                        }
                    }
                }

                self.emit(RunEvent::Final {
                    session_id: queued.session_id,
                    run_id: queued.run_id.clone(),
                    text: outcome.text.clone(),
                    message_id: outcome.message_id,
                });
                if should_reflect {
                    let catalog = self.inner.skills.catalog().ok();
                    let now = self.inner.clock.now();
                    if let Some(reservation) =
                        self.inner
                            .learning_gate
                            .reserve(&config, catalog.as_ref(), now)
                    {
                        self.spawn_reflection(queued, config, outcome, reservation);
                    } else {
                        tracing::info!(
                            session_id = %queued.session_id,
                            "Reflection disabled or cooling down"
                        );
                    }
                }
            }
            Err(error) => {
                let code = error.code();
                // Run fail trước đây chỉ phát sự kiện UI, không có vết trong journal —
                // lỗi provider giữa chừng (timeout, cắt stream) không tra cứu được. Log
                // tại phễu duy nhất này để mọi run fail đều thấy được khi điều tra.
                tracing::warn!(
                    run_id = %queued.run_id,
                    session_id = %queued.session_id,
                    channel = %queued.incoming.channel,
                    code,
                    error = %error,
                    "Run failed"
                );
                self.emit_error(&queued, code, &error.to_string());
            }
        }
    }

    /// (K16 phương án (b)) Thăng hạng các đề xuất reflection đang chờ của phiên này.
    ///
    /// Reflection của lượt trước đã lưu candidate vào state của catalog (chưa tạo
    /// draft, chưa báo người dùng). Lượt kế tiếp bắt đầu mà text không tiêu cực ⇒
    /// tạo draft + thông báo; nếu tiêu cực ⇒ bỏ vĩnh viễn (audit còn dấu vết).
    ///
    /// Race đã biết: reflection của lượt trước có thể chưa kịp lưu candidate khi
    /// lượt này bắt đầu (provider chậm) — candidate khi đó chỉ chờ sang lượt kế tiếp
    /// nữa, không mất. Lỗi thăng hạng không bao giờ làm hỏng lượt người dùng.
    async fn resolve_pending_promotion(&self, queued: &QueuedRun, config: &Config) {
        if !config.learning.enabled {
            return;
        }
        let Ok(catalog) = self.inner.skills.catalog() else {
            return;
        };
        let session_id = queued.session_id;
        let proposals = match tokio::task::spawn_blocking(move || {
            catalog.take_pending_proposals(session_id.get())
        })
        .await
        {
            Ok(Ok(proposals)) => proposals,
            Ok(Err(error)) => {
                tracing::warn!(
                    error = %error,
                    "Cannot read pending reflection, retaining for next turn"
                );
                return;
            }
            Err(error) => {
                tracing::warn!(error = %error, "Pending proposal read task failed");
                return;
            }
        };
        if proposals.is_empty() {
            return;
        }
        if looks_like_complaint(&queued.incoming.text) {
            tracing::info!(
                session_id = %session_id,
                count = proposals.len(),
                "Negative feedback received, discarding pending proposal"
            );
            self.audit_learning_candidate_discard(queued, proposals.len());
            return;
        }
        for proposal in proposals {
            let name = proposal.name.clone();
            let promote_catalog = self.inner.skills.catalog().ok();
            let promoted = match promote_catalog {
                Some(promote_catalog) => {
                    tokio::task::spawn_blocking(move || promote_catalog.create_draft(proposal))
                        .await
                }
                None => {
                    tracing::warn!(skill = %name, "Catalog unavailable during promotion, dropping pending proposal");
                    continue;
                }
            };
            match promoted {
                Ok(Ok(draft)) => {
                    self.notify_skill_draft(
                        queued.session_id,
                        &queued.incoming.channel,
                        &queued.incoming.chat_id,
                        &queued.incoming.user_id,
                        &draft,
                    )
                    .await;
                }
                Ok(Err(error)) => {
                    tracing::warn!(
                        skill = %name,
                        error = %error,
                        "Invalid draft during promotion, dropping pending proposal"
                    );
                }
                Err(error) => {
                    tracing::warn!(error = %error, "Draft promotion task failed");
                }
            }
        }
    }

    /// K16+K19: việc bỏ đề xuất vì phản hồi tiêu cực phải còn dấu vết audit JSONL,
    /// cùng định dạng tool call với quyết định draft (`skill_draft_approve/reject`).
    fn audit_learning_candidate_discard(&self, queued: &QueuedRun, count: usize) {
        let Some(log) = &self.inner.audit else {
            return;
        };
        let args = serde_json::json!({
            "session_id": queued.session_id.get(),
            "count": count,
            "outcome": "discarded_complaint",
        });
        let entry = bean_security::entry_now(
            queued.session_id.get(),
            &queued.incoming.channel,
            "learning_candidate_discard",
            &args,
        );
        if let Err(error) = log.record(&entry) {
            tracing::warn!(error = %error, "Failed to audit discarded proposal");
        }
    }

    /// Lưu message + gửi thông báo skill nháp qua kênh của lượt — dùng chung cho
    /// đường thăng hạng K16 (điểm duy nhất thông báo draft).
    async fn notify_skill_draft(
        &self,
        session_id: SessionId,
        channel: &str,
        chat_id: &str,
        user_id: &str,
        draft: &SkillDraft,
    ) {
        let verb = match draft.kind {
            bean_skills::SkillDraftKind::New => "mới",
            bean_skills::SkillDraftKind::Update => "sửa",
        };
        let text = format!(
            "Đề xuất skill {verb} `{}` đã sẵn sàng để duyệt.\nLý do: {}\nDuyệt: /approve {} · Bỏ: /reject {}",
            draft.name, draft.reason, draft.id, draft.id
        );
        match self
            .inner
            .store
            .append(
                session_id,
                bean_types::Message::assistant(Some(text.clone()), Vec::new()),
            )
            .await
        {
            Ok(message_id) => {
                let outbound = bean_types::Outbound {
                    session_id,
                    message_id,
                    text,
                    kind: bean_types::OutboundKind::Notification,
                    action: Some(bean_types::OutboundAction::SkillDraft {
                        id: draft.id.clone(),
                        name: draft.name.clone(),
                        actor: user_id.to_string(),
                    }),
                };
                if let Err(error) = self.notify(channel, chat_id, outbound).await {
                    tracing::warn!(error = %error, "Failed to send skill draft notification");
                }
            }
            Err(error) => {
                tracing::warn!(error = %error, "Failed to save skill draft notification");
            }
        }
    }

    pub(super) fn spawn_reflection(
        &self,
        queued: QueuedRun,
        config: Config,
        outcome: RunOutcome,
        reservation: chrono::DateTime<chrono::Utc>,
    ) {
        let Some(catalog) = self.inner.skills.catalog().ok() else {
            self.inner.learning_gate.release(reservation);
            return;
        };
        let router = self.clone();
        let shutdown = self.inner.shutdown.clone();
        let created_at = bean_types::time::rfc3339(reservation);
        tokio::spawn(async move {
            // Snapshot provider ra local trước khi vào await — cùng pattern với `execute`.
            let llm = match read_lock(&router.inner.llm) {
                Ok(provider) => provider.clone(),
                Err(error) => {
                    tracing::warn!(error = %error, "Cannot access reflection provider");
                    router.inner.learning_gate.release(reservation);
                    return;
                }
            };
            let result = reflect(ReflectionArgs {
                store: router.inner.store.as_ref(),
                llm: llm.as_ref(),
                config: &config,
                transcript: &outcome.transcript,
                loaded_skills: &outcome.loaded_skills,
                session: queued.session_id,
                channel: &queued.incoming.channel,
                chat_id: &queued.incoming.chat_id,
                created_at: &created_at,
                cancel: shutdown,
            })
            .await;
            match result {
                // (K16 phương án (b)) Reflection chỉ sinh candidate — lưu vào trạng
                // thái chờ của catalog và GIỮ reservation (như khi create_draft cũ
                // thành công); draft thực sự được tạo + thông báo ở đầu lượt kế
                // tiếp của cùng phiên (resolve_pending_promotion).
                Ok(Some(proposal)) => {
                    let added =
                        tokio::task::spawn_blocking(move || catalog.add_pending_proposal(proposal))
                            .await;
                    match added {
                        Ok(Ok(())) => {
                            tracing::info!(
                                session_id = %queued.session_id,
                                "Saved pending reflection for promotion next turn"
                            );
                        }
                        Ok(Err(error)) => {
                            tracing::warn!(
                                error = %error,
                                "Failed to save pending proposal, releasing cooldown"
                            );
                            router.inner.learning_gate.release(reservation);
                        }
                        Err(error) => {
                            tracing::warn!(error = %error, "Pending proposal save task failed");
                            router.inner.learning_gate.release(reservation);
                        }
                    }
                }
                Ok(None) => router.inner.learning_gate.release(reservation),
                Err(error) => {
                    tracing::warn!(error = %error, "Reflection failed, main run completed");
                    router.inner.learning_gate.release(reservation);
                }
            }
        });
    }

    pub(super) async fn finish(&self, run_id: &RunId, session_id: SessionId) {
        let (next, positions, stale) = {
            let mut state = match lock(&self.inner.state) {
                Ok(state) => state,
                Err(_) => return,
            };
            // Confirm của run này trở nên vô nghĩa ⇒ gỡ và báo `Denied` cho UI.
            let stale = ConfirmRegistry::drop_for_run(&mut state, run_id);
            let Some(advanced) =
                state
                    .queue
                    .advance(run_id, session_id, self.inner.shutdown.is_cancelled())
            else {
                return;
            };
            (advanced.next, advanced.positions, stale)
        };
        for closed in stale {
            // S4: confirm bị gỡ khi run kết thúc coi như bị từ chối (không ai duyệt)
            // — vẫn ghi `confirm_log` để thẻ hiện "Từ chối" trong lịch sử phiên.
            let entry = ConfirmLogEntry {
                session_id: closed.session_id,
                run_id: closed.run_id.as_str().to_string(),
                confirm_id: closed.confirm_id.as_str().to_string(),
                tool: closed.tool,
                risk: risk_str(closed.risk).to_string(),
                prompt: closed.prompt,
                outcome: "denied".to_string(),
                decided_by: String::new(),
                role: closed.role.unwrap_or_default(),
                created_at: closed.requested_at,
                resolved_at: bean_types::time::rfc3339(self.inner.clock.now()),
            };
            if let Err(error) = self.inner.store.record_confirm(&entry).await {
                tracing::warn!(error = %error, confirm_id = %entry.confirm_id, "Failed to log confirmation at run end");
            }
            self.emit(RunEvent::ConfirmResolved {
                session_id: closed.session_id,
                run_id: closed.run_id,
                confirm_id: closed.confirm_id,
                outcome: ConfirmOutcome::Denied,
            });
        }
        for (run_id, position) in positions {
            self.emit(RunEvent::Queued {
                session_id,
                run_id,
                position,
            });
        }
        if let Some(next) = next {
            self.spawn(next);
        }
    }
}
