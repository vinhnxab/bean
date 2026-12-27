//! Resolve API key profile, ghim provider theo role (M40/D37) kèm chuỗi failover
//! (M48/D48.1). CRUD lưu trữ `[[llm.providers]]` nằm ở `llm_providers_crud.rs`.

use super::*;
use secrecy::{ExposeSecret, SecretString};

use super::llm_providers_crud::api_key_hint;

impl Router {
    /// Snapshot secret hiện tại của tiến trình; `None` khi Router không được cấp
    /// khoá (test, `chat`, `mcp`) — resolve khi đó chỉ còn biến môi trường.
    /// File đọc lỗi chỉ warn: resolve vẫn chạy với env, không làm run chết.
    pub fn secret_snapshot(&self) -> Option<bean_settings::SecretSnapshot> {
        let store = self.inner.options.secrets.as_ref()?;
        match store.snapshot() {
            Ok(snapshot) => Some(snapshot),
            Err(error) => {
                tracing::warn!(
                    error = %error,
                    "không đọc được secrets.env — key chỉ resolve từ biến môi trường"
                );
                None
            }
        }
    }

    /// Kho secret của tiến trình; `None` khi không được cấp (test/`chat`).
    pub fn secret_store(&self) -> Option<&Arc<bean_settings::SecretStore>> {
        self.inner.options.secrets.as_ref()
    }

    /// Resolve API key của một profile theo thứ tự D19.3: env > `secrets.env` >
    /// chưa đặt. Trường `api_key` trong profile (legacy trước M29) **bị bỏ qua**.
    pub(crate) fn resolve_profile_api_key(
        &self,
        profile: &bean_types::config::LlmProfile,
    ) -> Option<SecretString> {
        let snapshot = self.secret_snapshot();
        let get_env = bean_settings::env_first_lookup(snapshot.as_ref());
        Self::resolve_key_with(profile, &get_env)
    }

    /// Lookup key của profile qua hàm đọc env tuỳ ý; tên rỗng = provider tự host,
    /// không cần key.
    fn resolve_key_with(
        profile: &bean_types::config::LlmProfile,
        get_env: &dyn Fn(&str) -> Option<String>,
    ) -> Option<SecretString> {
        if profile.api_key_env.trim().is_empty() {
            return None;
        }
        get_env(&profile.api_key_env).map(SecretString::from)
    }

    /// Gói provider vừa dựng với chuỗi dự phòng từ `[llm].fallback_profiles`
    /// (lộ trình "fallback provider"). Không cấu hình dự phòng ⇒ trả nguyên
    /// `primary` — hành vi y như trước khi có failover.
    pub(crate) fn attach_llm_failover(
        &self,
        config: &bean_types::config::LlmConfig,
        primary: Arc<dyn LlmProvider>,
    ) -> Arc<dyn LlmProvider> {
        let fallbacks = bean_llm::build_fallback_providers(config, &|profile| {
            self.resolve_profile_api_key(profile)
        });
        // (M48/D48.2) Mỗi lần chuyển candidate đều thông báo qua llm_failover.
        let hook = super::llm_failover::failover_hook(&Arc::downgrade(&self.inner));
        bean_llm::FailoverProvider::attach_with_hook(primary, fallbacks, Some(hook))
    }

    /// Cặp **(provider, `[llm]` hiệu lực)** cho run của `role` khi role khai
    /// `provider`/`model` trong `[[roles]]` (M40, D37). `None` ⇒ dùng provider
    /// toàn cục như trước.
    ///
    /// Trả config hiệu lực **cùng** provider là bắt buộc: chỉ thay provider mà giữ
    /// `[llm]` toàn cục thì usage/model-budget/stream-label ghi theo model sai và
    /// request gửi `max_tokens` của provider khác. `apply_profile` giữ nguyên
    /// `providers`/`small_model`/`fallback_profiles` nên run khác (kể cả agent con
    /// spawn sau đó) vẫn resolve được profile của mình từ config đã swap này.
    ///
    /// Lỗi dựng (thiếu key, profile biến mất sau khi config đổi runtime) **không**
    /// làm run chết: log warn rồi rơi về provider toàn cục — cùng tinh thần với
    /// failover, dự phòng không được phép chặn công việc.
    ///
    /// # D48.1 (sửa D37.3)
    ///
    /// Provider ghim theo role **có** gắn chuỗi failover từ `[llm].fallback_profiles`
    /// (M48). Ghim vẫn là ý định chính: model chuyên trách chạy trước, chỉ khi nó lỗi
    /// 429/5xx/mạng sau khi hết retry (hoặc 401/403) thì mới rơi sang dự phòng — run
    /// agent con không chết oan vì model `:free` bị throttle (ca thật BPOST
    /// 2026-12-27: developer chết 5 lần liên tiếp vì 429 >10 phút). Mỗi lần chuyển
    /// đều thông báo cho người dùng (D48.2).
    pub(crate) fn role_llm_effective(
        &self,
        config: &bean_types::config::Config,
        role: &str,
    ) -> Option<(Arc<dyn LlmProvider>, bean_types::config::LlmConfig)> {
        let role_config = config.role(role)?;
        let provider_name = role_config
            .provider
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty());
        let model_override = role_config
            .model
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty());
        if provider_name.is_none() && model_override.is_none() {
            return None;
        }
        let profile_name = provider_name.unwrap_or(bean_types::config::DEFAULT_PROFILE_NAME);
        let profile = if profile_name == bean_types::config::DEFAULT_PROFILE_NAME {
            Some(self.inner.default_profile.clone())
        } else {
            config.llm.profile(profile_name)
        };
        let Some(profile) = profile else {
            tracing::warn!(
                role,
                profile = profile_name,
                "role trỏ tới profile không tồn tại — dùng provider toàn cục"
            );
            return None;
        };
        let model = model_override.map_or_else(|| profile.model.clone(), str::to_string);
        if !profile
            .effective_allowed_models()
            .iter()
            .any(|allowed| allowed == &model)
        {
            tracing::warn!(
                role,
                profile = profile_name,
                model = %model,
                "role.model không nằm trong allowed_models của profile — dùng provider toàn cục"
            );
            return None;
        }
        let key = (profile_name.to_string(), model.clone());
        let mut candidate = config.llm.clone();
        candidate.apply_profile(&profile);
        candidate.model = model.clone();
        // `reasoning_effort` là trường toàn cục của `[llm]` (chỉ áp cho model chính của
        // Manager, xem D37.7). Profile ghim theo role KHÔNG khai báo trường này, nên
        // KHÔNG được kế thừa: model ollama/qwen2.5-coder không hỗ trợ thinking sẽ
        // nhận HTTP 400 "does not support thinking" và agent con role đó chết ngay
        // bước đầu, không ghi tool result, vòng lặp kết thúc bằng summary rỗng.
        candidate.reasoning_effort = None;
        if let Ok(cache) = read_lock(&self.inner.role_llms)
            && let Some(provider) = cache.get(&key)
        {
            return Some((provider.clone(), candidate));
        }
        let api_key = self.resolve_profile_api_key(&profile);
        let built = if let Some(factory) = self.inner.options.provider_factory.as_ref() {
            factory(&candidate, api_key)
        } else {
            bean_llm::build_provider(&candidate, api_key)
        };
        let provider = match built {
            Ok(provider) => self.attach_llm_failover(&candidate, provider),
            Err(error) => {
                tracing::warn!(
                    role,
                    profile = profile_name,
                    model = %model,
                    error = %error,
                    "không dựng được provider chuyên trách cho role — dùng provider toàn cục"
                );
                return None;
            }
        };
        if let Ok(mut cache) = write_lock(&self.inner.role_llms) {
            cache.insert(key, provider.clone());
        }
        Some((provider, candidate))
    }

    /// Danh sách profile có thể switch, kèm trạng thái key + active — đã khử secret.
    ///
    /// # Errors
    /// [`RouterError::StatePoisoned`] nếu không đọc được cấu hình.
    pub fn llm_profiles(&self) -> Result<Vec<LlmProfileInfo>, RouterError> {
        let config = read_lock(&self.inner.config)?;
        let active = config.llm.active_profile_name().to_string();
        let snapshot = self.secret_snapshot();
        let get_env = bean_settings::env_first_lookup(snapshot.as_ref());
        let mut out = Vec::new();
        // `default` là snapshot gốc, không phải `[llm]` hiện tại (đã có thể bị apply).
        let mut push = |profile: &bean_types::config::LlmProfile| {
            let resolved = Self::resolve_key_with(profile, &get_env);
            let key_configured = profile.api_key_env.trim().is_empty() || resolved.is_some();
            let api_key_hint = resolved
                .as_ref()
                .map(|key| api_key_hint(key.expose_secret()));
            out.push(LlmProfileInfo {
                name: profile.name.clone(),
                provider: profile.provider,
                model: profile.model.clone(),
                allowed_models: profile.effective_allowed_models(),
                base_url: profile.base_url.clone(),
                max_tokens: profile.max_tokens,
                api_key_env: profile.api_key_env.clone(),
                key_configured,
                api_key_hint,
                active: profile.name == active,
            });
        };
        push(&self.inner.default_profile);
        for profile in &config.llm.providers {
            if profile.name != bean_types::config::DEFAULT_PROFILE_NAME {
                push(profile);
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod role_failover_tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
    use std::sync::Arc;

    use bean_llm::{FakeProvider, LlmProvider};
    use bean_security::CapWorkspace;
    use bean_tools::ToolRegistry;
    use bean_types::config::{LlmProfile, RoleConfig};

    use super::*;
    use crate::store::MemoryStore;

    /// Config `[llm]` openai_compat tự host (dựng provider thật không cần mạng) với
    /// role `developer` ghim profile `test-profile` + model chuyên trách.
    fn config_role_pinned(with_fallback: bool) -> Config {
        let mut config = Config::default();
        config.agent.allowed_users.push("cli:local".to_string());
        config.llm.provider = LlmProviderKind::OpenAiCompat;
        config.llm.model = "main-model".to_string();
        config.llm.base_url = Some("http://127.0.0.1:9/v1".to_string());
        config.llm.api_key_env = String::new();
        config.llm.allowed_models = vec!["main-model".to_string()];
        if with_fallback {
            config.llm.fallback_profiles = vec!["default".to_string()];
        }
        config.llm.providers.push(LlmProfile {
            name: "test-profile".to_string(),
            provider: LlmProviderKind::OpenAiCompat,
            model: "pinned-model".to_string(),
            allowed_models: vec!["pinned-model".to_string()],
            api_key_env: String::new(),
            api_key: None,
            base_url: Some("http://127.0.0.1:9/v1".to_string()),
            max_tokens: 1024,
        });
        config.roles = vec![RoleConfig {
            name: "developer".to_string(),
            tool_tags: vec!["*".to_string()],
            forbid_tags: Vec::new(),
            allowed_tool_tags: Vec::new(),
            context_budget_tokens: None,
            daily_token_budget: None,
            provider: Some("test-profile".to_string()),
            model: Some("pinned-model".to_string()),
        }];
        config
    }

    fn router_with_factory(config: Config) -> (tempfile::TempDir, Router) {
        let temp = tempfile::tempdir().unwrap();
        let workspace = Arc::new(CapWorkspace::open(temp.path().to_path_buf()).unwrap());
        let mut registry = ToolRegistry::with_workspace(workspace);
        registry
            .register(bean_tools::subagent::spawn_agent())
            .unwrap();
        let options = RouterOptions {
            provider_factory: Some(Arc::new(|_candidate, _key| {
                Ok(Arc::new(FakeProvider::new(Vec::new())) as Arc<dyn LlmProvider>)
            })),
            ..RouterOptions::default()
        };
        let router = Router::with_options(
            RouterDeps {
                config_path: None,
                speech: None,
                default_profile: config.llm.as_profile(),
                config,
                store: Arc::new(MemoryStore::new()),
                registry: Arc::new(registry),
                llm: Arc::new(FakeProvider::new(Vec::new())),
                audit: None,
                skills_index: String::new(),
                skills: None,
                llm_state_path: None,
                checkpoints: None,
            },
            options,
        );
        (temp, router)
    }

    /// (M48/D48.1) Role ghim provider + có `fallback_profiles` ⇒ provider trả về là
    /// chuỗi failover (`name() == "failover"`), không phải provider thô.
    #[test]
    fn role_llm_effective_wraps_pinned_provider_in_failover() {
        let config = config_role_pinned(true);
        let (_temp, router) = router_with_factory(config.clone());
        let (provider, candidate) = router
            .role_llm_effective(&config, "developer")
            .expect("role ghim provider hợp lệ phải dựng được");
        assert_eq!(provider.name(), "failover");
        assert_eq!(candidate.model, "pinned-model");
        assert!(
            candidate.reasoning_effort.is_none(),
            "reasoning_effort toàn cục không được kế thừa sang profile role"
        );
    }

    /// Không cấu hình dự phòng ⇒ trả nguyên provider primary — hành vi y như
    /// trước M48 (failover tắt).
    #[test]
    fn role_llm_effective_without_fallbacks_keeps_bare_provider() {
        let config = config_role_pinned(false);
        let (_temp, router) = router_with_factory(config.clone());
        let (provider, _candidate) = router
            .role_llm_effective(&config, "developer")
            .expect("role ghim provider hợp lệ phải dựng được");
        assert_eq!(provider.name(), "fake");
    }

    /// Role trỏ profile không tồn tại ⇒ `None` (dùng provider toàn cục), không panic.
    #[test]
    fn role_llm_effective_unknown_profile_returns_none() {
        let mut config = config_role_pinned(false);
        config.roles[0].provider = Some("khong-ton-tai".to_string());
        let (_temp, router) = router_with_factory(config.clone());
        assert!(router.role_llm_effective(&config, "developer").is_none());
    }
}
