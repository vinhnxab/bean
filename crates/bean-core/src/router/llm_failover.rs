//! Thông báo failover LLM cho người dùng (M48, D48.2).
//!
//! Khi [`bean_llm::FailoverProvider`] rời một candidate sang candidate dự phòng
//! (429/5xx/mạng sau khi hết retry, hoặc 401/403), hook được gọi đồng bộ. Hook
//! **không block** đường LLM: chỉ `tokio::spawn` việc giao tin rồi trả ngay.
//!
//! Đích nhận tin: mọi session **đang có run active** — provider là tài nguyên dùng
//! chung (cả role chuyên trách lẫn toàn cục), một lần failover ảnh hưởng mọi run
//! đang chạy nên mỗi `(channel, chat_id)` nhận đúng một tin (khử trùng theo cặp).
//! Không có run active (failover chỉ chạm reflection sau run) ⇒ chỉ log, không gửi.
//!
//! Chống spam: cùng một cặp `from→to` chỉ thông báo một lần trong khoảng cooldown
//! (dùng [`crate::clock::Clock`] inject — test không cần sleep). Việc failover lặp
//! lại vẫn diễn ra bình thường, chỉ có **tin nhắn** được nén lại.

use std::collections::HashMap;
use std::sync::{Arc, Weak};

use bean_llm::FailoverEvent;
use bean_types::{Message, Outbound, OutboundKind};

use super::*;

/// Khoảng cách tối thiểu giữa hai tin thông báo cho cùng một cặp `from→to` (giây).
const FAILOVER_NOTIFY_COOLDOWN_SECS: i64 = 300;

/// Dòng tiêu đề session chứa thông báo failover — tái dùng session hiện có của
/// `(channel, chat_id)` khi còn, chỉ dùng khi phải tạo mới.
const FAILOVER_SESSION_TITLE: &str = "Hệ thống";

/// Trạng thái cooldown thông báo failover — key `"{from}→{to}"` → lần gửi gần nhất.
pub(super) type FailoverNotifyLog = HashMap<String, chrono::DateTime<chrono::Utc>>;

/// Hook gắn vào [`bean_llm::FailoverProvider`]: spawn việc giao tin rồi trả ngay.
///
/// Bắt `Weak` thay vì `Arc` để không tạo vòng tham chiếu `Router → provider → hook
/// → Router`; Router đã drop (tiến trình tắt) thì chỉ còn log tracing.
pub(super) fn failover_hook(inner: &Weak<RouterInner>) -> bean_llm::FailoverHook {
    let inner = Weak::clone(inner);
    Arc::new(move |event| {
        let Some(inner) = inner.upgrade() else {
            tracing::debug!(from = %event.from, to = %event.to, "Router đã tắt — bỏ thông báo failover");
            return;
        };
        tokio::spawn(deliver_failover_notice(inner, event));
    })
}

/// Kiểm tra và đánh dấu cooldown cho cặp `from→to` tại mốc `now`.
///
/// Trả `true` nếu được phép gửi (ngoài cooldown); khi đó mốc gửi mới đã được ghi.
/// Lock poison chỉ làm mất một tin thông báo, không ảnh hưởng run.
fn failover_notify_allowed(log: &Mutex<FailoverNotifyLog>, clock: &dyn Clock, key: &str) -> bool {
    let now = clock.now();
    let Ok(mut log) = log.lock() else {
        return false;
    };
    if let Some(last) = log.get(key)
        && (now - *last) < chrono::Duration::seconds(FAILOVER_NOTIFY_COOLDOWN_SECS)
    {
        return false;
    }
    log.insert(key.to_string(), now);
    true
}

/// Giao tin failover tới mọi session đang có run active.
pub(super) async fn deliver_failover_notice(inner: Arc<RouterInner>, event: FailoverEvent) {
    let key = format!("{}→{}", event.from, event.to);
    if !failover_notify_allowed(&inner.failover_notify_at, inner.clock.as_ref(), &key) {
        tracing::debug!(%key, "failover lặp trong cooldown — không gửi thêm tin");
        return;
    }
    let targets = failover_targets(&inner).await;
    if targets.is_empty() {
        tracing::info!(
            from = %event.from,
            to = %event.to,
            "failover ngoài run active — chỉ log, không gửi tin"
        );
        return;
    }
    let text = format!(
        "⚙️ Provider LLM `{}` lỗi ({}) — đã chuyển sang dự phòng `{}`; công việc tiếp tục chạy.",
        event.from, event.error, event.to
    );
    for (channel, chat_id) in targets {
        if let Err(error) = send_failover_message(&inner, &channel, &chat_id, &text).await {
            tracing::warn!(
                channel = %channel,
                error = %error,
                "gửi thông báo failover lỗi (đã qua outbox nếu kênh còn đăng ký)"
            );
        }
    }
}

/// Danh sách `(channel, chat_id)` của mọi run đang chạy — khử trùng theo cặp.
async fn failover_targets(inner: &Arc<RouterInner>) -> Vec<(String, String)> {
    let running = lock(&inner.state)
        .map(|state| state.queue.running())
        .unwrap_or_default();
    let mut targets: Vec<(String, String)> = Vec::new();
    for info in running {
        let Ok(Some(session)) = inner.store.session_info(info.session_id).await else {
            continue;
        };
        let pair = (session.channel.clone(), session.chat_id.clone());
        if !targets.contains(&pair) {
            targets.push(pair);
        }
    }
    targets
}

/// Lưu message vào session của cặp kênh rồi gửi qua `Router::notify` — cùng đường
/// với [`alert::RouterAlertSink`], lỗi gửi rơi vào outbox và được thử lại.
async fn send_failover_message(
    inner: &Arc<RouterInner>,
    channel: &str,
    chat_id: &str,
    text: &str,
) -> Result<(), RouterError> {
    let session = inner
        .store
        .ensure_session(channel, chat_id, FAILOVER_SESSION_TITLE)
        .await?;
    let message_id = inner
        .store
        .append(
            session,
            Message::assistant(Some(text.to_string()), Vec::new()),
        )
        .await?;
    Router {
        inner: Arc::clone(inner),
    }
    .notify(
        channel,
        chat_id,
        Outbound {
            session_id: session,
            message_id,
            text: text.to_string(),
            kind: OutboundKind::Notification,
            action: None,
        },
    )
    .await
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
    use super::*;
    use crate::clock::FixedClock;

    fn log() -> Mutex<FailoverNotifyLog> {
        Mutex::new(HashMap::new())
    }

    #[test]
    fn first_call_allowed_then_cooldown_blocks() {
        let log = log();
        let clock = FixedClock::new(chrono::Utc::now());
        assert!(failover_notify_allowed(&log, &clock, "a→b"));
        assert!(
            !failover_notify_allowed(&log, &clock, "a→b"),
            "trong cooldown phải chặn"
        );
        assert!(
            failover_notify_allowed(&log, &clock, "b→a"),
            "cặp khác phải có cooldown riêng"
        );
    }

    #[test]
    fn cooldown_expires_with_injected_clock() {
        let log = log();
        let clock = FixedClock::new(chrono::Utc::now());
        assert!(failover_notify_allowed(&log, &clock, "a→b"));
        clock.advance(std::time::Duration::from_secs(
            u64::try_from(FAILOVER_NOTIFY_COOLDOWN_SECS - 1).unwrap_or(299),
        ));
        assert!(!failover_notify_allowed(&log, &clock, "a→b"));
        clock.advance(std::time::Duration::from_secs(1));
        assert!(
            failover_notify_allowed(&log, &clock, "a→b"),
            "hết cooldown phải cho gửi lại"
        );
    }
}

#[cfg(test)]
mod notify_tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
    use std::sync::Arc;
    use std::time::Duration;

    use anyhow::Result as AnyResult;
    use async_trait::async_trait;
    use bean_llm::{ChatRequest, LlmError, LlmProvider};
    use bean_security::CapWorkspace;
    use bean_tools::ToolRegistry;
    use bean_types::config::LlmProviderKind;
    use bean_types::{LlmResponse, Outbound};
    use tokio_util::sync::CancellationToken;

    use super::*;
    use crate::router::Channel;
    use crate::store::MemoryStore;

    /// Provider luôn trả 429 — mô phỏng model `:free` bị throttle kéo dài.
    #[derive(Debug)]
    struct AlwaysThrottled;

    #[async_trait]
    impl LlmProvider for AlwaysThrottled {
        async fn chat(&self, _req: ChatRequest<'_>) -> Result<LlmResponse, LlmError> {
            Err(LlmError::HttpStatus {
                status: 429,
                body: "throttle test".into(),
            })
        }

        fn name(&self) -> &'static str {
            "throttle-always"
        }
    }

    /// Kênh ghi nhận mọi outbound để test khẳng định tin tới đích.
    struct RecordingChannel {
        sent: std::sync::Mutex<Vec<Outbound>>,
    }

    #[async_trait]
    impl Channel for RecordingChannel {
        fn name(&self) -> &'static str {
            "cli"
        }

        async fn run(&self, _router: Arc<Router>, shutdown: CancellationToken) -> AnyResult<()> {
            shutdown.cancelled().await;
            Ok(())
        }

        async fn send(&self, _chat_id: &str, out: Outbound) -> AnyResult<()> {
            self.sent.lock().unwrap().push(out);
            Ok(())
        }
    }

    /// Router với `[llm]` openai_compat tự host (fallback dựng được không cần mạng)
    /// và `fallback_profiles = ["default"]` — admit bọc primary bằng chuỗi failover.
    fn router_with_throttled_primary() -> (tempfile::TempDir, Arc<Router>) {
        let mut config = Config::default();
        config.agent.allowed_users.push("cli:local".to_string());
        config.llm.provider = LlmProviderKind::OpenAiCompat;
        config.llm.model = "main-model".to_string();
        config.llm.base_url = Some("http://127.0.0.1:9/v1".to_string());
        config.llm.api_key_env = String::new();
        config.llm.fallback_profiles = vec!["default".to_string()];
        let temp = tempfile::tempdir().unwrap();
        let workspace = Arc::new(CapWorkspace::open(temp.path().to_path_buf()).unwrap());
        let router = Arc::new(Router::with_options(
            RouterDeps {
                config_path: None,
                speech: None,
                default_profile: config.llm.as_profile(),
                config,
                store: Arc::new(MemoryStore::new()),
                registry: Arc::new(ToolRegistry::with_workspace(workspace)),
                llm: Arc::new(AlwaysThrottled),
                audit: None,
                skills_index: String::new(),
                skills: None,
                llm_state_path: None,
                checkpoints: None,
            },
            RouterOptions::default(),
        ));
        (temp, router)
    }

    /// (M48/D48.2) Failover trong lúc run đang chạy ⇒ tin thông báo tới kênh của
    /// session đó qua `Router::notify`, đúng kind `Notification` và nêu from/to.
    #[tokio::test]
    async fn failover_notice_reaches_channel_of_running_run() {
        let (_temp, router) = router_with_throttled_primary();
        let channel = Arc::new(RecordingChannel {
            sent: std::sync::Mutex::new(Vec::new()),
        });
        router.register_channel(channel.clone()).unwrap();

        router
            .submit(Incoming::new("cli", "local", "cli:local", "xin chào"))
            .await
            .unwrap();

        // Primary 429 ngay ⇒ hook bắn; fallback (openai_compat trỏ cổng 9) retry
        // hết ~7-9s rồi run chết — tin thông báo phải xuất hiện trước/sau đó đều được.
        let mut sent = Vec::new();
        for _ in 0..200 {
            sent = channel.sent.lock().unwrap().clone();
            if !sent.is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        assert_eq!(sent.len(), 1, "đúng 1 tin thông báo failover");
        let out = &sent[0];
        assert_eq!(out.kind, OutboundKind::Notification);
        assert!(out.text.contains("⚙️ Provider LLM"), "{}", out.text);
        assert!(out.text.contains("throttle-always"), "{}", out.text);
        assert!(out.text.contains("openai_compat"), "{}", out.text);
        assert!(out.text.contains("đã chuyển sang dự phòng"), "{}", out.text);
        // Tin phải được ghi vào session DB (nguồn sự thật cho UI sau khi nối lại).
        let store = router.inner.store.clone();
        let session = store
            .find_active_session("cli", "local")
            .await
            .unwrap()
            .expect("session phải tồn tại");
        let messages = store.list_messages(session, None, 50).await.unwrap();
        assert!(
            messages.iter().any(|stored| {
                stored
                    .message
                    .text
                    .as_deref()
                    .unwrap_or_default()
                    .contains("⚙️ Provider LLM")
            }),
            "tin phải nằm trong lịch sử session"
        );
    }
}
