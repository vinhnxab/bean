//! Composition root & runtime helpers dùng chung cho `chat`, `run`, `serve`, `mcp`, `auth`, `doctor`.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use bean_core::{PostgresStore, Router, RouterDeps, Store};
use bean_llm::{FakeProvider, LlmProvider, UnconfiguredProvider};
use bean_security::AuditLog;
use bean_skills::SkillCatalog;
use bean_tools::mcp::McpRuntime;
use bean_types::Config;
use secrecy::SecretString;

use crate::chat_cli::untrusted_tool_names;
use crate::registry::build_registry;

pub(crate) fn build_audit(config: &Config) -> Option<Arc<AuditLog>> {
    let audit_dir = expand_tilde(&config.data.dir).join("audit");
    match AuditLog::open(&audit_dir) {
        Ok(log) => Some(Arc::new(log)),
        Err(error) => {
            eprintln!(
                "cảnh báo: không mở được audit log ở {}: {error}",
                audit_dir.display()
            );
            None
        }
    }
}

/// Mở rộng `~` trong đường dẫn cấu hình bằng biến môi trường `HOME`.
pub(crate) fn expand_tilde(path: &Path) -> PathBuf {
    let s = path.to_string_lossy();
    if let Some(rest) = s.strip_prefix("~/")
        && let Ok(home) = std::env::var("HOME")
    {
        return PathBuf::from(home).join(rest);
    }
    path.to_path_buf()
}

/// M32/M33: mở store theo cấu hình — PostgreSQL qua `[data].postgres_url_env`
/// (thứ tự ưu tiên secret chuẩn: biến môi trường > `secrets.env`). `bean_db::init_pool`
/// tự chạy migration của `crates/bean-db/migrations/`. **Fail-closed** (M33): SQLite
/// đã bị xoá, URL không resolve được là lỗi khởi động rõ ràng, không còn fallback.
///
/// Log chỉ ghi backend + tên biến env, KHÔNG ghi URL (chứa mật khẩu).
///
/// Trả kèm `DbPool` (M39) để `serve` dùng chung cho sampler phần cứng — sampler
/// KHÔNG mở kết nối riêng (một pool duy nhất của tiến trình).
pub(crate) async fn open_store_with_pool(
    config: &Config,
) -> Result<(Arc<dyn Store>, bean_db::DbPool)> {
    let snapshot = secret_snapshot(&secret_store(config));
    let get_secret = bean_settings::env_first_lookup(snapshot.as_ref());
    let url_env = config.data.postgres_url_env.clone();
    let url = get_secret(&url_env).filter(|value| !value.trim().is_empty());
    let Some(url) = url else {
        bail!(
            "chưa cấu hình URL PostgreSQL — đặt biến {url_env} (mặc định đọc từ data.dir/secrets.env, xem `bean secret set {url_env}` hoặc scripts/setup-db.sh)"
        );
    };
    let pool = bean_db::init_pool(&url).await.with_context(|| {
        format!(
            "không kết nối được PostgreSQL qua {url_env} — kiểm tra cluster (scripts/setup-db.sh) và URL trong secrets.env"
        )
    })?;
    // Run bị ngắt (crash/kill giữa chừng) để lại `assistant(tool_calls)` thiếu tool
    // result — lần gọi API kế trên phiên đó sẽ 400 (mục 22.1). Vá NGAY sau khi mở
    // store, trước khi Router nhận run mới nên không có tranh chấp writer.
    let repaired = bean_memory::store::repair_interrupted_runs(&pool)
        .await
        .map_err(|error| anyhow::anyhow!(error.to_string()))
        .context("không khôi phục được run dang dở sau restart (postgres)")?;
    if repaired > 0 {
        tracing::info!(
            repaired,
            "đã chèn tool result tổng hợp cho tool_call bị ngắt lúc restart (postgres)"
        );
    }
    tracing::info!(backend = "postgres", env = %url_env, "mở store PostgreSQL (M33: store duy nhất)");
    // Clone cho sampler phần cứng (M39): store và sampler dùng chung pool.
    let mut store = PostgresStore::new(pool.clone());
    if config.embedding.enabled {
        let embedding = &config.embedding;
        let api_key = get_secret(&embedding.api_key_env).map(SecretString::from);
        match bean_llm::NimEmbedder::new(
            api_key,
            &embedding.api_key_env,
            &embedding.base_url,
            &embedding.model,
            embedding.dimensions,
        ) {
            Ok(embedder) => {
                tracing::info!(
                    model = %embedding.model,
                    dimensions = embedding.dimensions,
                    search_history = embedding.search_history,
                    "hybrid search pgvector bật (M34)"
                );
                store = store.with_embedding(
                    Arc::new(embedder),
                    embedding.dimensions,
                    embedding.max_text_chars,
                    embedding.search_history,
                );
            }
            Err(error) => {
                // Fail-open (D31.3): lỗi dựng embedder chỉ tắt hybrid search, không
                // chặn boot — search vẫn chạy FTS thuần.
                tracing::warn!(%error, "không dựng được embedder — hybrid search tắt");
            }
        }
    }
    Ok((Arc::new(store), pool))
}

/// Wrapper cho caller không cần pool (`auth.rs` — lệnh `bean auth mcp-token` chỉ
/// đọc/ghi bảng `mcp_clients`).
pub(crate) async fn open_store(config: &Config) -> Result<Arc<dyn Store>> {
    Ok(open_store_with_pool(config).await?.0)
}

/// Mọi thứ CLI dựng một lần cho `chat` (REPL) lẫn `run` (one-shot): config →
/// provider → store → registry → Router. Router **chưa** đăng ký channel — caller
/// tự đăng ký adapter phù hợp và chịu trách nhiệm shutdown (`router.shutdown()`,
/// `mcp.close()`, `browser.shutdown()`).
pub(crate) struct CliCore {
    pub(crate) router: Arc<Router>,
    pub(crate) mcp: McpRuntime,
    pub(crate) browser: Option<Arc<bean_browser::SessionManager>>,
    pub(crate) untrusted_tools: BTreeSet<String>,
    pub(crate) provider_name: String,
    pub(crate) workspace: String,
    /// `Some(reason)` khi provider không dựng được nhưng REPl vẫn mở (chế độ
    /// degraded của `bean chat`): slash command không cần model vẫn chạy, lượt
    /// chat thật sẽ lỗi với đúng nguyên nhân này.
    pub(crate) degraded_reason: Option<String>,
}

/// Dựng toàn bộ hệ thống CLI dùng chung cho `chat` và `run`.
///
/// # Errors
/// Lỗi nạp cấu hình, kịch bản `--fake-llm`, secret, store, registry hoặc outbox.
pub(crate) async fn build_core(
    fake_llm: Option<&Path>,
    workspace_override: Option<&Path>,
    config_path: Option<&Path>,
    degraded_ok: bool,
) -> Result<CliCore> {
    let mut config = Config::load_or_default(config_path).context("nạp cấu hình thất bại")?;
    if let Some(workspace) = workspace_override {
        config.agent.workspace = workspace.to_path_buf();
    }
    // Snapshot `[llm]` gốc TRƯỚC khi build_provider áp trạng thái persist — đây là
    // profile "default" của Router (switch về "default" = quay về bean.toml).
    let default_profile = config.llm.as_profile();
    let built_provider = build_provider(fake_llm, &mut config, degraded_ok)?;
    let (provider, web_search_api_key, degraded_reason) = (
        built_provider.provider,
        built_provider.web_search_api_key,
        built_provider.degraded_reason,
    );
    // Kèm DbPool (M39) để tool `hardware_status` đọc fallback từ bảng hw_samples
    // khi `bean chat`/`bean run` không chạy sampler.
    let (store, db_pool) = open_store_with_pool(&config).await?;
    let user_skills_root = expand_tilde(&config.data.dir).join("skills");
    let project_skills_root = PathBuf::from("skills");
    let skills = SkillCatalog::load_with_paths(
        &[project_skills_root.clone(), user_skills_root.clone()],
        user_skills_root,
        project_skills_root.join("_drafts"),
    );
    let skills_index = if config.tools.enabled.iter().any(|group| group == "skills") {
        skills.index()
    } else {
        String::new()
    };
    // D22.5b: watch cell chế độ sandbox hiện hành — CLI không swap (sender drop ngay,
    // receiver vẫn đọc được giá trị cuối); `serve` giữ sender để WebState hot-swap.
    let (sandbox_mode_tx, sandbox_mode_rx) =
        tokio::sync::watch::channel(config.security.sandbox.mode);
    drop(sandbox_mode_tx);
    let built = build_registry(
        &config,
        store.clone(),
        Some(db_pool),
        skills.clone(),
        web_search_api_key,
        sandbox_mode_rx,
    )
    .await?;
    let mcp = built.mcp;
    let built_browser = built.browser.clone();
    let registry = Arc::new(built.registry);
    // (S2) Gom danh sách tool trả nội dung ngoài lõi **trước** khi registry đi vào Router,
    // để CLI lọc escape khi in output. Nguồn duy nhất là `marks_untrusted()` (D9.1).
    let untrusted_tools = untrusted_tool_names(&registry);
    let audit = build_audit(&config);
    let workspace = config.agent.workspace.display().to_string();
    // Đường persist cài đặt runtime (hot-swap): `data.dir/settings-state.json`.
    let llm_state_path = Some(bean_types::config::settings_state_path(&expand_tilde(
        &config.data.dir,
    )));
    // M40 (D37.7 bổ sung): Router của CLI phải cầm khoá secret — provider ghim theo
    // role (`role_llm_effective`) dựng BÊN TRONG Router và resolve key qua
    // `options.secrets`; để `None` thì `bean chat`/`bean run` chỉ resolve được key
    // từ biến môi trường, provider role đọc `secrets.env` thất bại dù file có key.
    let secrets = secret_store(&config);
    let router = Arc::new(Router::with_options(
        RouterDeps {
            config,
            store,
            registry,
            llm: provider.clone(),
            audit,
            skills_index,
            skills: Some(skills),
            llm_state_path,
            default_profile,
            // CLI không biết đường config gốc — CRUD provider profile tắt (RAM only).
            config_path: None,
            speech: None, // CLI không cần voice
            checkpoints: built.checkpoints,
        },
        bean_core::RouterOptions {
            secrets: Some(secrets),
            ..bean_core::RouterOptions::default()
        },
    ));
    // Nguồn provider/model runtime của tool `system_status` trỏ vào Router vừa dựng.
    let _ = built.router_slot.set(Arc::clone(&router));
    router
        .start_outbox_worker()
        .context("không khởi động được worker outbox")?;

    Ok(CliCore {
        router,
        mcp,
        browser: built_browser,
        untrusted_tools,
        provider_name: provider.name().to_string(),
        workspace,
        degraded_reason,
    })
}

/// Kho secret của tiến trình: `data.dir/secrets.env` (M29). Nhiều instance trỏ cùng
/// đường dẫn là bình thường — ghi được bảo vệ bằng khoá file trong `SecretStore`.
pub(crate) fn secret_store(config: &Config) -> Arc<bean_settings::SecretStore> {
    Arc::new(bean_settings::SecretStore::new(
        expand_tilde(&config.data.dir).join("secrets.env"),
    ))
}

/// Đọc snapshot secret; file lỗi chỉ warn — resolve vẫn chạy với env.
pub(crate) fn secret_snapshot(
    store: &bean_settings::SecretStore,
) -> Option<bean_settings::SecretSnapshot> {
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

/// Kết quả dựng provider dùng chung cho `chat`/`run`/`serve`.
pub(crate) struct BuiltProvider {
    /// Provider thật, fake (`--fake-llm`) hoặc degraded (`UnconfiguredProvider`).
    pub(crate) provider: Arc<dyn LlmProvider>,
    /// Key web search (tuỳ chọn) — resolve cùng lượt với key LLM.
    pub(crate) web_search_api_key: Option<SecretString>,
    /// `Some(reason)` khi chuyển chế độ degraded (`allow_degraded = true`):
    /// REPL vẫn mở cho slash command, lượt chat thật sẽ lỗi với reason này.
    pub(crate) degraded_reason: Option<String>,
}

pub(crate) fn build_provider(
    fake_llm: Option<&Path>,
    config: &mut Config,
    allow_degraded: bool,
) -> Result<BuiltProvider> {
    let store = secret_store(config);
    let snapshot = secret_snapshot(&store);
    let get_secret = bean_settings::env_first_lookup(snapshot.as_ref());
    if let Some(path) = fake_llm {
        let provider =
            FakeProvider::from_json_path(path).context("nạp kịch bản --fake-llm thất bại")?;
        return Ok(BuiltProvider {
            provider: Arc::new(provider),
            web_search_api_key: config.resolve_web_search_api_key_with(&get_secret),
            degraded_reason: None,
        });
    }
    let data_dir = expand_tilde(&config.data.dir);
    // Migration từ file cũ (nếu có) trước khi áp state.
    let _migrated = bean_types::config::SettingsState::migrate_from_legacy(&data_dir);
    if bean_types::config::apply_persisted_settings_state(config, &data_dir) {
        tracing::info!(
            profile = %config.llm.active_profile_name(),
            model = %config.llm.model,
            "áp lựa chọn provider đã lưu từ phiên trước"
        );
    }
    // M29: env > secrets.env (D19.3) — closure nộp thẳng cho resolve_secrets_with.
    // Hai chỗ dựng provider thất bại đều có thể chuyển sang degraded (REPL vẫn mở);
    // `{error:#}` in cả chuỗi nguyên nhân (anyhow chain) — không chứa giá trị secret.
    let secrets = match config.resolve_secrets_with(get_secret) {
        Ok(secrets) => secrets,
        Err(error) => {
            let reason = format!("đọc secret thất bại: {error:#}");
            if allow_degraded {
                tracing::warn!(reason = %reason, "bean chat chuyển chế độ degraded");
                return Ok(BuiltProvider {
                    provider: Arc::new(UnconfiguredProvider::new(reason.clone())),
                    web_search_api_key: None,
                    degraded_reason: Some(reason),
                });
            }
            return Err(error).context("đọc secret (biến môi trường / secrets.env) thất bại");
        }
    };
    let web_search_api_key = secrets.web_search_api_key.clone();
    let primary = match bean_llm::build_provider(&config.llm, secrets.llm_api_key) {
        Ok(primary) => primary,
        Err(error) => {
            let reason = format!("dựng provider thất bại: {error:#}");
            if allow_degraded {
                tracing::warn!(reason = %reason, "bean chat chuyển chế độ degraded");
                return Ok(BuiltProvider {
                    provider: Arc::new(UnconfiguredProvider::new(reason.clone())),
                    web_search_api_key: None,
                    degraded_reason: Some(reason),
                });
            }
            return Err(error)
                .context("dựng provider LLM thất bại (kiểm tra [llm] trong bean.toml)");
        }
    };
    // Failover: key của profile dự phòng resolve cùng thứ tự D19.3, legacy `api_key`
    // bị bỏ qua (nhất quán với Router::resolve_profile_api_key). Lookup riêng vì
    // `get_secret` đã move vào `resolve_secrets_with`.
    let get_secret_fallback = bean_settings::env_first_lookup(snapshot.as_ref());
    let resolve_profile_key = |profile: &bean_types::config::LlmProfile| {
        if profile.api_key_env.trim().is_empty() {
            return None;
        }
        get_secret_fallback(&profile.api_key_env).map(SecretString::from)
    };
    let fallbacks = bean_llm::build_fallback_providers(&config.llm, &resolve_profile_key);
    let provider = bean_llm::FailoverProvider::attach(primary, fallbacks);
    Ok(BuiltProvider {
        provider,
        web_search_api_key,
        degraded_reason: None,
    })
}
