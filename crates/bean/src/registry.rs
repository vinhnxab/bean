//! Đăng ký toàn bộ built-in tools và MCP servers vào [`ToolRegistry`].

use std::sync::Arc;

use anyhow::{Context, Result};
use bean_billing::{BillingClient, billing_read_cost};
use bean_core::{Router, Store, SystemClock, memory_tools, schedule_tools, work_tools};
use bean_marketing::{
    PublishClient, marketing_draft, marketing_publish, social_accounts_list, social_post_schedule,
    social_posts_list,
};
use bean_memory::ToolOverride;
use bean_qa::{SuiteCatalog, qa_test};
use bean_scan::{ScanScope, ScannerCmd, security_scan};
use bean_security::{
    CapWorkspace, SafeHttpClient, Sandbox, run_shell_for_projects, shell_bg_tools, web_fetch,
    web_search,
};
use bean_skills::{SkillCatalog, skill_tools};
use bean_streamer::{live_control, live_status, streamer_control, streamer_status};
use bean_tools::{Tool, ToolRegistry, builtin::memory_query, mcp::McpRuntime, mcp::McpTimeouts};
use bean_types::Config;
use secrecy::SecretString;

use crate::runtime::{expand_tilde, secret_snapshot, secret_store};

/// Registry tool và các kết nối cần shutdown cùng tiến trình.
pub(crate) struct BuiltRegistry {
    /// Registry dùng bởi Router.
    pub(crate) registry: ToolRegistry,
    /// Connection MCP để đóng tường minh khi `chat`/`serve` kết thúc.
    pub(crate) mcp: McpRuntime,
    /// Quản lý tiến trình Chrome (M26) — `None` khi `[browser].enabled = false`.
    ///
    /// Giữ `Arc` để `chat`/`serve` gọi [`SessionManager::shutdown`] khi thoát, đảm
    /// bảo không bỏ quên tiến trình Chrome con.
    pub(crate) browser: Option<Arc<bean_browser::SessionManager>>,
    /// Kho checkpoint workspace (D26); `None` khi `[security.checkpoint].enabled = false`.
    /// Router cầm để truyền vào mỗi lượt; tool `rollback_workspace` đọc qua `ToolCtx`.
    pub(crate) checkpoints: Option<Arc<bean_security::checkpoint::CheckpointStore>>,
    /// Slot lấp `Router` sau khi dựng xong — nguồn provider/model runtime của tool
    /// `system_status`. Caller (`chat`/`serve`/`mcp`) set ngay sau khi tạo Router.
    pub(crate) router_slot: Arc<std::sync::OnceLock<Arc<Router>>>,
    /// Client xuất bản Marketing (M37 Phase 3). `Some` khi `[marketing].enabled`;
    /// `serve.rs` dùng để spawn worker hàng đợi đăng bài.
    pub(crate) publish_client: Option<Arc<PublishClient>>,
    /// Snapshot phần cứng (M39). `Some` khi `[hardware].enabled` — tool
    /// `hardware_status` đọc qua handle; `serve.rs` dùng để spawn sampler nền
    /// và truyền vào WebState cho REST.
    pub(crate) hardware_handle: Option<bean_hardware::HardwareHandle>,
}

/// Xây registry tool từ cấu hình — tự tạo `agent.workspace` nếu chưa tồn tại (mục 4).
/// Path jail bằng `CapWorkspace`; MCP stdio nạp ở M14 và lỗi từng server không chặn startup.
pub(crate) async fn build_registry(
    config: &Config,
    store: Arc<dyn Store>,
    db_pool: Option<bean_db::DbPool>,
    skills: SkillCatalog,
    web_search_api_key: Option<SecretString>,
    sandbox_mode: tokio::sync::watch::Receiver<bean_types::config::SandboxMode>,
) -> Result<BuiltRegistry> {
    std::fs::create_dir_all(&config.agent.workspace).with_context(|| {
        format!(
            "không tạo được workspace {}",
            config.agent.workspace.display()
        )
    })?;
    let ws =
        CapWorkspace::open(config.agent.workspace.clone()).context("không mở được workspace")?;
    let ws: Arc<dyn bean_tools::WorkspaceFs> = Arc::new(ws);
    let mut registry = ToolRegistry::with_workspace(ws);

    // (M21.1) Workspace riêng cho từng project profile. Mỗi project có `MEMORY.md`/
    // `USER.md`/thư mục làm việc riêng ⇒ hai project không lẫn bộ nhớ hay ghi đè file
    // của nhau. Project `default` dùng sẵn `agent.workspace` nên không cần khai ở đây.
    let mut project_sandboxes: std::collections::BTreeMap<String, Arc<Sandbox>> =
        std::collections::BTreeMap::new();
    for profile in config.project_profiles() {
        if profile.name == bean_types::config::DEFAULT_PROJECT {
            continue;
        }
        std::fs::create_dir_all(&profile.workspace).with_context(|| {
            format!(
                "không tạo được workspace của project `{}` tại {}",
                profile.name,
                profile.workspace.display()
            )
        })?;
        let project_ws = CapWorkspace::open(profile.workspace.clone())
            .with_context(|| format!("không mở được workspace của project `{}`", profile.name))?;
        registry.set_project_workspace(&profile.name, Arc::new(project_ws));
        project_sandboxes.insert(
            profile.name.clone(),
            Arc::new(Sandbox::new(
                config.security.sandbox.clone(),
                profile.workspace.clone(),
            )),
        );
    }
    // (Runtime toggle 2 chiều) Mọi nhóm tool builtin **luôn được đăng ký**; `[tools].enabled`
    // chỉ là **seed**: nhóm không có trong danh sách ⇒ tool khởi động ở trạng thái TẮT
    // (vẫn hiện trong màn Tools để bật lại, hot-swap không cần restart). Override đã lưu
    // trong `tool_overrides` (UI) thắng seed. Domain đặc biệt (billing/qa/marketing/
    // security_scan/browser) vẫn đăng ký theo flag riêng — cần credential/flag mới có nghĩa.
    let enabled_groups = &config.tools.enabled;
    let mut seed_disabled: Vec<String> = Vec::new();
    register_group(
        &mut registry,
        bean_tools::builtin::file_tools(),
        "files",
        enabled_groups,
        &mut seed_disabled,
        "file",
    )?;
    // (M45, D42) Git chỉ đọc — luôn Safe, thay run_shell cho status/diff hằng ngày.
    register_group(
        &mut registry,
        bean_tools::builtin::git_tools(),
        "git",
        enabled_groups,
        &mut seed_disabled,
        "git",
    )?;

    let sandbox = Arc::new(Sandbox::new(
        config.security.sandbox.clone(),
        config.agent.workspace.clone(),
    ));
    // run_shell + bộ background shell dùng chung một nhóm "shell": cùng risk policy
    // (docker Safe khi network=false, host whitelist Q8) nên bật/tắt theo nhóm.
    let mut shell_tools = vec![run_shell_for_projects(
        Arc::clone(&sandbox),
        project_sandboxes.clone(),
        sandbox_mode.clone(),
    )];
    shell_tools.extend(shell_bg_tools(
        Arc::clone(&sandbox),
        project_sandboxes,
        sandbox_mode,
    ));
    register_group(
        &mut registry,
        shell_tools,
        "shell",
        enabled_groups,
        &mut seed_disabled,
        "run_shell",
    )?;

    let client = Arc::new(
        SafeHttpClient::new().context("không dựng được HTTP client an toàn cho web tools")?,
    );
    register_group(
        &mut registry,
        vec![web_fetch(client)],
        "web",
        enabled_groups,
        &mut seed_disabled,
        "web_fetch",
    )?;
    let search = web_search(&config.tools.web_search, web_search_api_key)?;
    register_group(
        &mut registry,
        vec![search],
        "web",
        enabled_groups,
        &mut seed_disabled,
        "web_search",
    )?;
    // (M25) `memory_query` là tool chỉ đọc, tách khỏi `memory_save`/`memory_search`:
    // đây là tool duy nhất về bộ nhớ được expose qua MCP server, và nó không chạm
    // database nên vẫn dùng được khi chưa cấu hình store.
    let mut memory_all = memory_tools(store.clone());
    memory_all.push(memory_query());
    register_group(
        &mut registry,
        memory_all,
        "memory",
        enabled_groups,
        &mut seed_disabled,
        "memory",
    )?;

    register_group(
        &mut registry,
        skill_tools(skills),
        "skills",
        enabled_groups,
        &mut seed_disabled,
        "skill",
    )?;

    // (Bean World) Bảng công việc Project → Task → Note dùng chung người thật + agent:
    // một nguồn sự thật nằm ở store. `work_project_create` là Confirm, còn lại Safe.
    register_group(
        &mut registry,
        work_tools(store.clone()),
        "work",
        enabled_groups,
        &mut seed_disabled,
        "work",
    )?;

    // (M41) Domain kế toán: báo cáo đọc + bút toán/hóa đơn ghi NHÁP. Luôn đăng ký
    // (không cần credential, dữ liệu nằm trong store); visibility do RBAC tag
    // finance-read / finance-write quyết định. Duyệt đăng sổ không có tool — chỉ
    // người thật qua REST step-up (D38.3).
    register_group(
        &mut registry,
        vec![
            bean_finance::finance_report(Arc::clone(&store)),
            bean_finance::finance_aging(Arc::clone(&store)),
            bean_finance::finance_entry_draft(Arc::clone(&store)),
            bean_finance::finance_invoice_draft(Arc::clone(&store)),
        ],
        bean_types::config::FINANCE_TOOL_GROUP,
        enabled_groups,
        &mut seed_disabled,
        "finance",
    )?;

    // (M42) Domain pháp lý: hạn kê khai + kiểm chứng từ (đọc) + hồ sơ pháp lý
    // ghi NHÁP. Luôn đăng ký (không cần credential); visibility do RBAC tag
    // legal-read / legal-draft quyết định. Duyệt hồ sơ draft → active không có
    // tool — chỉ người thật qua REST step-up (D39.3).
    register_group(
        &mut registry,
        vec![
            bean_legal::legal_deadlines(),
            bean_legal::legal_check_invoice(Arc::clone(&store)),
            bean_legal::legal_doc_draft(Arc::clone(&store)),
        ],
        bean_types::config::LEGAL_TOOL_GROUP,
        enabled_groups,
        &mut seed_disabled,
        "legal",
    )?;

    // (M43, D40) Domain CRM giai đoạn 1: tra danh bạ (đọc) + ghi lần tiếp xúc /
    // lưu trữ liên hệ (xác nhận từng lượt). Luôn đăng ký (dữ liệu nằm trong
    // store); visibility do RBAC tag crm-read / crm-write quyết định. Bất biến
    // D40: không tool liệt kê toàn bộ danh bạ, không tool xoá, không tool gửi
    // ra ngoài.
    register_group(
        &mut registry,
        vec![
            bean_crm::crm_lookup(Arc::clone(&store)),
            bean_crm::crm_log_touch(Arc::clone(&store)),
            bean_crm::crm_archive_contact(Arc::clone(&store)),
        ],
        bean_types::config::CRM_TOOL_GROUP,
        enabled_groups,
        &mut seed_disabled,
        "crm",
    )?;

    // (D25) `update_plan` — cơ chế lập kế hoạch của chính vòng lặp, đăng ký **luần**
    // (không thuộc nhóm `[tools].enabled`): kế hoạch là bộ phận của agent chứ không
    // phải nhóm khả năng cho phép bật/tắt như files/web. Safe, không chạm tài nguyên.
    registry
        .register(bean_tools::builtin::plan::tool())
        .context("đăng ký tool update_plan thất bại")?;

    // (D30) `request_plan_approval` — nút duyệt kế hoạch của plan mode, đăng ký
    // **luôn** như update_plan: Safe (vòng lặp chặn trước và tự hỏi người dùng qua
    // cơ chế confirm), ngoài plan mode thì trả lỗi rõ ràng cho model.
    registry
        .register(bean_tools::builtin::plan::approval_tool())
        .context("đăng ký tool request_plan_approval thất bại")?;

    // (S3) `spawn_agent` — cửa vào duy nhất cho Manager giao việc agent con. Đăng ký
    // **luôn** như update_plan: dispatch là bộ phận của agent; quyền và ngân sách của
    // agent con do `[[roles]]` quyết định, tool không tự quyết. Role không tồn tại ⇒
    // dispatcher trả báo cáo lỗi (fail-closed) nên đăng ký vô hại khi RBAC tắt.
    registry
        .register(bean_tools::subagent::spawn_agent())
        .context("đăng ký tool spawn_agent thất bại")?;

    // (D26) Checkpoint workspace: kho snapshot + tool hoàn tác, chỉ khi bật. Tool
    // KHÔNG cầm store — nó đọc checkpoint của lượt qua `ToolCtx`; store đi vào Router
    // để agent loop chụp trước tool có rủi ro đầu tiên của lượt.
    let checkpoints = if config.security.checkpoint.enabled {
        let store = Arc::new(bean_security::checkpoint::CheckpointStore::new(
            expand_tilde(&config.data.dir).join("checkpoints"),
            &config.security.checkpoint,
        ));
        registry
            .register(bean_tools::builtin::rollback_workspace())
            .context("đăng ký tool rollback_workspace thất bại")?;
        Some(store)
    } else {
        None
    };

    register_group(
        &mut registry,
        schedule_tools(
            store.clone(),
            config.agent.timezone.clone(),
            Arc::new(SystemClock),
        ),
        "schedule",
        enabled_groups,
        &mut seed_disabled,
        "scheduler",
    )?;
    // (D-new) `system_status` — snapshot trạng thái của chính Bean (uptime/token/kênh),
    // đăng ký **vô điều kiện** như update_plan: Safe, chỉ đọc, không chạm tài nguyên;
    // ai thấy tool do RBAC tag `infra-read` quyết định (M22). Router dựng SAU registry
    // nên truyền qua slot, caller lấp ngay khi có Router.
    let router_slot: Arc<std::sync::OnceLock<Arc<Router>>> = Arc::new(std::sync::OnceLock::new());
    let status_source = crate::status_source::system_status_source(
        store.clone(),
        config,
        std::time::Instant::now(),
        Arc::clone(&router_slot),
    );
    registry
        .register(bean_tools::system_status(status_source))
        .context("đăng ký tool system_status thất bại")?;

    // (M22a) Domain tài chính read-only. Chỉ đăng ký khi `billing.enabled` **và** nhóm tool
    // `billing` bật; credential đọc từ biến môi trường riêng (validate đã chặn dùng chung).
    if config.billing.enabled && config.tools.enabled.iter().any(|g| g == "billing") {
        let store = secret_store(config);
        let snapshot = secret_snapshot(&store);
        let get_secret = bean_settings::env_first_lookup(snapshot.as_ref());
        let billing_key = config
            .resolve_billing_key_with(&get_secret)
            .context("đọc credential billing thất bại")?;
        let client = BillingClient::new(&config.billing, billing_key);
        let configured = client.is_configured();
        if !configured {
            tracing::warn!(
                "billing đang bật nhưng thiếu [billing].base_url hoặc biến credential — \
                 tool sẽ chạy ở chế độ stub, KHÔNG gọi được nhà cung cấp cloud"
            );
        }
        registry
            .register(billing_read_cost(Arc::new(client), configured))
            .context("đăng ký tool billing thất bại")?;
    }
    // (M23) Domain quét bảo mật. Chỉ đăng ký khi `security_scan.enabled`; scope lấy từ
    // `[[infra_scope]]` (rỗng ⇒ mọi lần quét bị từ chối ở tầng code, xem D14.1).
    if config.security_scan.enabled {
        let scope = ScanScope::from_config(&config.infra_scope);
        if scope.is_empty() {
            tracing::warn!(
                "security_scan đang bật nhưng [[infra_scope]] rỗng — MỌI lần quét sẽ bị từ chối. \
                 Thêm target vào bean.toml trước khi dùng."
            );
        }
        // Sandbox RIÊNG cho scanner: khác hẳn `[security.sandbox]` của run_shell vì scanner
        // bắt buộc phải có mạng để tới target (D14.3).
        let scan_sandbox = Arc::new(Sandbox::new(
            config.security_scan.sandbox.to_sandbox_config(),
            config.agent.workspace.clone(),
        ));
        registry
            .register(security_scan(scope, scan_sandbox, ScannerCmd::default()))
            .context("đăng ký tool security_scan thất bại")?;
    }
    // (M27) Domain QA: chạy test suite đã khai báo, workspace mount READ-ONLY. Chỉ đăng ký
    // khi `qa.enabled` **và** nhóm tool `qa` bật; `[[qa.suites]]` rỗng ⇒ tool tồn tại nhưng
    // từ chối mọi lần gọi (fail-closed, y hệt D14.1 của M23).
    if config.qa.enabled
        && config
            .tools
            .enabled
            .iter()
            .any(|group| group == bean_types::config::QA_TOOL_GROUP)
    {
        let catalog = SuiteCatalog::from_config(&config.qa.suites);
        if catalog.is_empty() {
            tracing::warn!(
                "[qa].enabled = true nhưng [[qa.suites]] rỗng — MỌI lần chạy test sẽ bị từ \
                 chối. Khai báo suite trong bean.toml trước khi giao việc cho vai trò qa."
            );
        }
        // Sandbox RIÊNG cho runner test: mount `:ro` + cache ra /tmp (khác hẳn
        // `[security.sandbox]` của run_shell — xem `run_argv_readonly`). `to_sandbox_config()`
        // cứng chế độ docker: xem D17.7.
        let qa_sandbox = Arc::new(Sandbox::new(
            config.qa.sandbox.to_sandbox_config(),
            config.agent.workspace.clone(),
        ));
        registry
            .register(qa_test(catalog, qa_sandbox))
            .context("đăng ký tool qa_test thất bại")?;
    }
    // (M35) Domain streamer: điều khiển dịch vụ relay RTSP→WebRTC cho camera qua
    // `streamerctl`. Chỉ đăng ký khi `[streamer].enabled` **và** nhóm tool `streamer`
    // bật; RBAC tag `streamer-control` quyết định role nào thấy (it-security,
    // security-scan, admin). Lỗi cấu hình đã bị validate() chặn lúc nạp.
    if config.streamer.enabled
        && config
            .tools
            .enabled
            .iter()
            .any(|group| group == bean_types::config::STREAMER_TOOL_GROUP)
    {
        registry
            .register(streamer_status(&config.streamer))
            .context("đăng ký tool streamer_status thất bại")?;
        registry
            .register(streamer_control(&config.streamer))
            .context("đăng ký tool streamer_control thất bại")?;
    }
    // (M36) Livestream. Các tool chỉ xuất hiện khi cấu hình live bật và nhóm `live`
    // được bật; RBAC tag LIVE_TAG quyết định role nào thấy được.
    if config.live.enabled
        && config
            .tools
            .enabled
            .iter()
            .any(|group| group == bean_types::config::LIVE_TOOL_GROUP)
    {
        registry
            .register(live_status(&config.live).context("tạo live_status thất bại")?)
            .context("đăng ký live_status thất bại")?;
        registry
            .register(live_control(&config.live).context("tạo live_control thất bại")?)
            .context("đăng ký live_control thất bại")?;
    }
    // (M24) Domain marketing. Chỉ đăng ký khi `marketing.enabled`; credential đọc từ
    // biến môi trường RIÊNG (validate chặn dùng chung với LLM/search/Telegram).
    let mut publish_client: Option<Arc<PublishClient>> = None;
    if config.marketing.enabled {
        // Tên riêng để không che `store: Arc<dyn Store>` của tham số hàm —
        // `social_accounts_list` cần store dữ liệu, không phải kho secret.
        let marketing_secrets = secret_store(config);
        let snapshot = secret_snapshot(&marketing_secrets);
        let get_secret = bean_settings::env_first_lookup(snapshot.as_ref());
        let key = config
            .resolve_marketing_key_with(&get_secret)
            .context("đọc credential marketing thất bại")?;
        let secrets_path = marketing_secrets.path().to_path_buf();
        let client = PublishClient::new(&config.marketing, key)
            // (M37) Sổ tài khoản: token resolve từng lần gọi theo thứ tự
            // env > secrets.env (D19.3) — token thêm qua UI sau khi bean start
            // vẫn được dùng ngay, không cache trong client.
            .with_accounts(
                store.clone(),
                Arc::new(move |name: &str| {
                    if let Ok(value) = std::env::var(name)
                        && !value.trim().is_empty()
                    {
                        return Some(SecretString::from(value));
                    }
                    bean_settings::SecretStore::new(secrets_path.clone())
                        .snapshot()
                        .ok()
                        .and_then(|snapshot| snapshot.get(name))
                }),
            );
        if !client.is_configured() {
            tracing::warn!(
                "marketing đang bật nhưng chưa có cấu hình [marketing] và sổ tài khoản đang trống — \
                 marketing_publish sẽ ở CHẾ ĐỘ STUB, KHÔNG đăng được gì"
            );
        }
        // Chia sẻ cùng một PublishClient giữa tool `marketing_publish` và worker hàng đợi
        // (M37 Phase 3). `PublishClient: Clone` — các bên giữ bản sao độc lập nhưng chung
        // cùng `Arc<dyn BearerPoster>` bên trong qua trường `http`.
        publish_client = Some(Arc::new(client.clone()));
        let client_inner = client;
        registry
            .register(marketing_publish(client_inner))
            .context("đăng ký tool marketing_publish thất bại")?;
        registry
            .register(marketing_draft())
            .context("đăng ký tool marketing_draft thất bại")?;
        // (M37) Sổ tài khoản mạng xã hội — chỉ đọc; `account_id` trong output
        // là khoá publish theo tài khoản ở Phase 2.
        registry
            .register(social_accounts_list(store.clone()))
            .context("đăng ký tool social_accounts_list thất bại")?;
        // (M37 Phase 3) Hàng đợi bài đăng: tạo bài (draft) và liệt kê hàng đợi.
        registry
            .register(social_post_schedule(store.clone()))
            .context("đăng ký tool social_post_schedule thất bại")?;
        registry
            .register(social_posts_list(store.clone()))
            .context("đăng ký tool social_posts_list thất bại")?;
    }
    // (M26) Domain browser nội bộ — nói thẳng CDP, không qua MCP/npm. Chỉ đăng ký
    // khi BẬT `browser.enabled` **và** nhóm tool `browser` bật; Chrome không được
    // khởi động lúc build registry, chỉ lúc tool đầu tiên thật sự được gọi.
    let mut browser_session = None;
    if config.browser.enabled {
        if config
            .tools
            .enabled
            .iter()
            .any(|group| group == bean_types::config::BROWSER_TOOL_GROUP)
        {
            let data_dir = expand_tilde(&config.data.dir);
            let (tools, session) = bean_browser::build_tools(&config.browser, &data_dir);
            for tool in tools {
                registry
                    .register(tool)
                    .context("đăng ký tool browser thất bại")?;
            }
            browser_session = Some(session);
        } else {
            tracing::warn!(
                "[browser].enabled = true nhưng [tools].enabled chưa có \"browser\" — \
                 không đăng ký tool browser"
            );
        }
    }
    // (M39) Phần cứng — chỉ đọc. Tool `hardware_status` đọc snapshot mới nhất từ
    // handle; sampler nền (serve.rs) ghi vào đó. Handle cũng đi vào BuiltRegistry
    // để `serve` spawn sampler và truyền vào WebState cho REST.
    // `bean chat`/`bean run`/`mcp serve` không chạy sampler — khi handle rỗng,
    // CompositeSource đọc fallback mẫu mới nhất từ bảng hw_samples (cùng pool của
    // tiến trình) để tool không trả mãi "chưa có mẫu đo" dù serve vẫn ghi DB.
    let mut hardware_handle: Option<bean_hardware::HardwareHandle> = None;
    if config.hardware.enabled {
        let handle: bean_hardware::HardwareHandle = Arc::new(std::sync::RwLock::new(None));
        let hw_store = db_pool.map(bean_hardware::store::HwStore::new);
        let source: Arc<dyn bean_hardware::tool::HardwareSource> = Arc::new(
            bean_hardware::tool::CompositeSource::new(Some(handle.clone()), hw_store),
        );
        for tool in bean_hardware::tool::tools(source) {
            registry
                .register(tool)
                .context("đăng ký tool hardware_status thất bại")?;
        }
        hardware_handle = Some(handle);
    }
    // MCP server con chạy với env sạch (`env_clear`) — biến `inherit_env` resolve
    // theo D19.3: env tiến trình > `secrets.env` (cùng kho với key LLM/Tavily/
    // Telegram), nên key MCP không cần file env thứ hai. Chỉ biến server đó liệt kê
    // tường minh được hỏi, không có đường moi cả kho secret.
    let mcp_secrets = secret_snapshot(&secret_store(config));
    let mcp_lookup = bean_tools::mcp::SecretLookup::new(move |name| {
        bean_settings::env_first_lookup(mcp_secrets.as_ref())(name)
    });
    let mcp = McpRuntime::with_secret_lookup(mcp_lookup)
        .load_with_timeouts(&config.mcp_servers, &mut registry, McpTimeouts::default())
        .await;
    // (Runtime toggle) Trạng thái khởi động: seed từ `[tools].enabled` trước, rồi
    // override đã lưu trong `tool_overrides` **thắng** — hành động mới nhất trên UI
    // là ý cuối cùng. Áp SAU khi mọi registration xong (kể cả MCP đăng ký muộn).
    for name in &seed_disabled {
        registry.set_tool_enabled(name, false);
    }
    let overrides = store
        .tool_overrides()
        .await
        .context("nạp tool_overrides từ store thất bại")?;
    for ToolOverride { name, enabled } in overrides {
        registry.set_tool_enabled(&name, enabled);
    }
    if !seed_disabled.is_empty() {
        tracing::info!(
            tools = %seed_disabled.join(", "),
            "tool khởi động ở trạng thái tắt theo [tools].enabled (bật lại được từ màn Tools)"
        );
    }
    Ok(BuiltRegistry {
        registry,
        mcp,
        browser: browser_session,
        checkpoints,
        router_slot,
        publish_client,
        hardware_handle,
    })
}

/// Đăng ký một nhóm tool builtin và ghi tên tool vào `seed_disabled` khi nhóm không
/// có trong `[tools].enabled` — tool vẫn tồn tại trong registry nhưng khởi động ở
/// trạng thái TẮT, hiện trong màn Tools để bật lại (hot-swap, không cần restart).
pub(crate) fn register_group(
    registry: &mut ToolRegistry,
    tools: Vec<Arc<dyn Tool>>,
    group: &str,
    enabled_groups: &[String],
    seed_disabled: &mut Vec<String>,
    label: &str,
) -> Result<()> {
    if !enabled_groups.iter().any(|enabled| enabled == group) {
        seed_disabled.extend(tools.iter().map(|tool| tool.spec().name.clone()));
    }
    for tool in tools {
        registry
            .register(tool)
            .with_context(|| format!("đăng ký tool {label} thất bại"))?;
    }
    Ok(())
}
