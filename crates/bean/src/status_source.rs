//! Nguồn snapshot thật cho tool `system_status` (`bean_tools::system_status`).
//!
//! Nằm ở bin `bean` vì cần `Arc<dyn Store>` (usage theo ngày) và `Router`
//! (provider/model runtime — cùng nguồn sự thật với `/model`, mục 10). `Router`
//! được lắp **sau** registry nên được truyền qua [`OnceLock`]: khoảng hở lúc khởi
//! động thì fallback về cấu hình tĩnh thay vì lỗi.

use std::sync::{Arc, OnceLock};
use std::time::Instant;

use async_trait::async_trait;
use bean_core::{Router, Store};
use bean_tools::{SystemSnapshot, SystemStatusSource};

/// Dựng nguồn snapshot thật: usage từ store, provider/model từ Router (slot lấp sau
/// khi Router dựng xong), cấu hình tĩnh từ `Config`, uptime từ `Instant` khởi động.
pub(crate) fn system_status_source(
    store: Arc<dyn Store>,
    config: &bean_types::Config,
    started_at: Instant,
    router_slot: Arc<OnceLock<Arc<Router>>>,
) -> Arc<dyn SystemStatusSource> {
    Arc::new(LiveSource {
        store,
        config: config.clone(),
        started_at,
        router_slot,
    })
}

struct LiveSource {
    store: Arc<dyn Store>,
    config: bean_types::Config,
    started_at: Instant,
    router_slot: Arc<OnceLock<Arc<Router>>>,
}

#[async_trait]
impl SystemStatusSource for LiveSource {
    async fn snapshot(&self) -> Result<SystemSnapshot, String> {
        let today = bean_types::time::today_in(&self.config.agent.timezone);
        let usage = self
            .store
            .usage(&today)
            .await
            .map_err(|error| format!("không đọc được usage theo ngày từ store: {error}"))?;
        let (provider, model) = self.provider_model();
        Ok(SystemSnapshot {
            version: env!("CARGO_PKG_VERSION").to_string(),
            provider,
            model,
            uptime_seconds: self.started_at.elapsed().as_secs(),
            tokens_used_today: u64::from(usage.total()),
            daily_token_budget: self.config.security.daily_token_budget,
            channels: self.channels(),
            max_steps: self.config.agent.max_steps,
        })
    }
}

impl LiveSource {
    /// Provider/model từ nguồn sự thật runtime (Router); Router chưa lắp hoặc đọc
    /// lỗi thì dùng cấu hình tĩnh — snapshot phải luôn dựng được, không fail cứng.
    fn provider_model(&self) -> (String, String) {
        let fallback = || {
            (
                self.config.llm.provider.as_str().to_string(),
                self.config.llm.model.clone(),
            )
        };
        match self.router_slot.get() {
            Some(router) => match router.llm_config() {
                Ok(runtime) => (runtime.provider.as_str().to_string(), runtime.model),
                Err(_) => fallback(),
            },
            None => fallback(),
        }
    }

    /// Kênh đang cấu hình (`web`, `telegram`) — nguồn tĩnh, đủ cho báo cáo vận hành.
    fn channels(&self) -> Vec<String> {
        let mut channels = Vec::new();
        if self.config.web.enabled {
            channels.push("web".to_string());
        }
        if self.config.telegram.enabled {
            channels.push("telegram".to_string());
        }
        channels
    }
}
