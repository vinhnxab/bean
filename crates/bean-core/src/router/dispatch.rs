//! Phát tin ra kênh: `notify`, outbox worker và `emit` sự kiện cho mọi
//! subscriber WebSocket/CLI/Telegram.

use super::*;

impl Router {
    /// Gửi outbound; lỗi/channel chưa đăng ký sẽ vào outbox.
    pub async fn notify(
        &self,
        channel: &str,
        chat_id: &str,
        out: Outbound,
    ) -> Result<(), RouterError> {
        let adapter = read_lock(&self.inner.channels)?.get(channel).cloned();
        let mut delivered = false;
        if let Some(adapter) = adapter {
            match adapter.send(chat_id, out.clone()).await {
                Ok(()) => delivered = true,
                Err(error) => {
                    tracing::warn!(channel, error = %error, "Outbound delivery failed, saving to outbox");
                }
            }
        }
        if !delivered {
            let now = bean_types::time::rfc3339(self.inner.clock.now());
            self.inner
                .store
                .enqueue_outbound(channel, chat_id, &out, &now)
                .await?;
        }
        Ok(())
    }

    /// Dựng [`AlertSink`] gửi cảnh báo M23 tới kênh chính, hoặc `None` nếu chưa cấu hình.
    ///
    /// Trả `None` khi `alert_channel`/`alert_chat_id` trống — đó là cấu hình "không gửi
    /// cảnh báo trực tiếp", và `Config::validate` đã chặn trạng thái bật nửa chừng.
    #[must_use]
    pub fn alert_sink(&self) -> Option<Arc<dyn AlertSink>> {
        let config = read_lock(&self.inner.config).ok()?;
        let channel = config.security_scan.alert_channel.trim();
        let chat_id = config.security_scan.alert_chat_id.trim();
        self.alert_sink_to(channel, chat_id)
    }

    /// Dựng [`AlertSink`] gửi tới một cặp channel/chat_id bất kỳ (M39: cảnh báo
    /// phần cứng dùng `[hardware.alerts]` riêng, không chung `[security_scan]`).
    ///
    /// Trả `None` khi một trong hai trường trống — caller tự quyết định "không gửi".
    #[must_use]
    pub fn alert_sink_to(&self, channel: &str, chat_id: &str) -> Option<Arc<dyn AlertSink>> {
        let channel = channel.trim();
        let chat_id = chat_id.trim();
        if channel.is_empty() || chat_id.is_empty() {
            return None;
        }
        Some(Arc::new(RouterAlertSink::new(
            Arc::new(self.clone()),
            channel.to_string(),
            chat_id.to_string(),
        )))
    }

    /// Khởi động worker retry outbox đúng một lần.
    ///
    /// Giao việc cho [`outbox::OutboxWorker`] — Router không còn ôm logic retry outbox.
    pub fn start_outbox_worker(self: &Arc<Self>) -> Result<(), RouterError> {
        Arc::new(outbox::OutboxWorker::new(&self.inner)).start()
    }

    /// Xử lý một batch outbox đến hạn (public để test không phụ thuộc wall clock).
    ///
    /// Giao việc cho [`outbox::OutboxWorker`].
    pub async fn process_outbox_once(&self) -> Result<usize, RouterError> {
        outbox::OutboxWorker::new(&self.inner).process_once().await
    }
}

impl Router {
    pub(super) fn emit(&self, event: RunEvent) {
        let _ = self.inner.events.send(event);
    }

    /// Lưu kế hoạch bước mới nhất của run (D25) rồi phát sự kiện.
    ///
    /// Phải lưu **trước** khi phát: client nối lại giữa chừng lấy kế hoạch từ
    /// `Sync` (`running[].plan`), không phải từ các sự kiện đã mất. Kế hoạch chỉ
    /// là trạng thái sống — biến mất cùng [`ActiveRun`] khi run kết thúc.
    pub(super) fn set_plan(&self, run_id: &RunId, session_id: SessionId, steps: Vec<PlanStep>) {
        if let Ok(mut state) = lock(&self.inner.state) {
            state.queue.set_plan(run_id, steps.clone());
        }
        self.emit(RunEvent::Plan {
            session_id,
            run_id: run_id.clone(),
            steps,
        });
    }

    pub(super) fn emit_error(&self, queued: &QueuedRun, code: &str, message: &str) {
        self.emit(RunEvent::Error {
            session_id: queued.session_id,
            run_id: queued.run_id.clone(),
            code: code.into(),
            message: message.into(),
        });
    }

    /// Ghi nhận agent con theo `role` bắt đầu chạy (S5). Đếm **số lượng** (một Manager
    /// có thể spawn nhiều agent con cùng role); HUB chỉ cần “> 0” để hiện `Working`.
    /// Lock lỗi (poisoned) chỉ làm mất một tín hiệu hiển thị, không ảnh hưởng run.
    pub(super) fn subagent_begin(&self, role: &str) {
        if let Ok(mut state) = lock(&self.inner.state) {
            *state.subagent_active.entry(role.to_string()).or_insert(0) += 1;
        }
    }

    /// Ghi nhận agent con theo `role` kết thúc. Được gọi qua guard `Drop` nên phải
    /// không `panic`: `saturating_sub` + xoá khoá khi về 0 giữ bảng luôn cân bằng dù
    /// `subagent_begin` bị mất (lock lỗi) hay gọi nhiều lần.
    pub(super) fn subagent_end(&self, role: &str) {
        if let Ok(mut state) = lock(&self.inner.state)
            && let Some(count) = state.subagent_active.get_mut(role)
        {
            *count = count.saturating_sub(1);
            if *count == 0 {
                state.subagent_active.remove(role);
            }
        }
    }
}
