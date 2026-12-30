//! `bean serve` — chạy web và Telegram qua cùng một Router.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use bean_channels::TelegramChannel;
use bean_core::{Channel, Router, RouterDeps, Scheduler};
use bean_marketing::run_post_queue_worker;
use bean_skills::SkillCatalog;
use bean_types::Config;
use bean_web::{
    AuthService, ProcessRestart, RebindHandle, WebChannel, WebState, WebStateDeps,
    run_web_supervisor,
};
use tokio::net::TcpListener;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::cli::{ChatArgs, ServeArgs};

/// Handle restart in-process (M31): handler HTTP gửi tín hiệu qua kênh này,
/// select-loop của [`run`] nhận rồi đi hết đường graceful shutdown trước khi
/// [`exec_self`] thay tiến trình bằng bản binary mới.
struct ServeRestart(mpsc::UnboundedSender<()>);

impl ProcessRestart for ServeRestart {
    fn request(&self) -> bool {
        self.0.send(()).is_ok()
    }
}

/// Chạy các kênh được bật trong cấu hình trên một Router/store chung.
pub async fn run(args: &ServeArgs, config_path: Option<&Path>) -> Result<()> {
    // `mut`: build_provider áp trạng thái provider đã persist vào config (hot-swap).
    let mut config = Config::load_or_default(config_path).context("nạp cấu hình thất bại")?;
    let web_enabled = config.web.enabled;
    let telegram_enabled = config.telegram.enabled;
    // Migration từ file cũ (nếu có) trước khi áp state gộp.
    let data_dir = crate::runtime::expand_tilde(&config.data.dir);
    let _migrated = bean_types::config::SettingsState::migrate_from_legacy(&data_dir);
    let _voice_applied = bean_types::config::apply_persisted_settings_state(&mut config, &data_dir);
    // M31: boot thành công nghĩa là bản vừa cài (nếu có) đã lên — marker
    // "chờ restart để update" hết ý nghĩa, xoá để banner UI tự biến mất.
    bean_update::clear_pending_marker(&data_dir);
    if !web_enabled && !telegram_enabled {
        bail!("không có kênh nào được bật: bật web.enabled hoặc telegram.enabled");
    }
    if web_enabled && !config.web.bind.ip().is_loopback() {
        if !config.web.allow_remote {
            bail!(
                "web.bind ngoài loopback yêu cầu [web].allow_remote = true; nếu public, phải đặt sau reverse proxy TLS/Tailscale/VPN"
            );
        }
        tracing::warn!(
            bind = %config.web.bind,
            origin = %config.web.public_origin,
            "web đang bind ngoài loopback; phải đặt sau reverse proxy TLS/Tailscale/VPN"
        );
    }
    tracing::info!(
        provider = config.llm.provider.as_str(),
        model = %config.llm.model,
        web_enabled,
        telegram_enabled,
        "khởi động Bean"
    );

    std::fs::create_dir_all(&config.agent.workspace).with_context(|| {
        format!(
            "không tạo được workspace {}",
            config.agent.workspace.display()
        )
    })?;
    std::fs::create_dir_all(&config.data.dir)
        .with_context(|| format!("không tạo được data.dir {}", config.data.dir.display()))?;

    // M32: store PostgreSQL (khi `[data].postgres_url_env` resolve được) hoặc SQLite
    // fallback — vá tool_call dang dở nằm trong `chat::open_store` (chỉ sqlite).
    // M39: lấy kèm DbPool để sampler phần cứng dùng chung pool của tiến trình.
    let (store_dyn, db_pool) = crate::runtime::open_store_with_pool(&config).await?;
    // M29: kho secret thống nhất — mọi key resolve theo env > secrets.env (D19.3).
    let secret_store = crate::runtime::secret_store(&config);
    let secrets_snapshot = crate::runtime::secret_snapshot(&secret_store);
    let get_secret = bean_settings::env_first_lookup(secrets_snapshot.as_ref());
    let auth = if web_enabled {
        Some(AuthService::load(&config, store_dyn.clone()).context(
            "web chưa được bật: chạy `bean auth set-password` trước (auth.toml phải là argon2id, 0600)",
        )?)
    } else {
        None
    };

    let chat_args = ChatArgs {
        fake_llm: args.fake_llm.clone(),
        workspace: None,
    };
    // Snapshot `[llm]` gốc TRƯỚC khi build_provider áp trạng thái persist (profile "default").
    let default_profile = config.llm.as_profile();
    // Fail-fast: serve là daemon — cấu hình hỏng phải chết ngay lúc boot, không degraded.
    let built = crate::runtime::build_provider(chat_args.fake_llm.as_deref(), &mut config, false)?;
    let provider = built.provider;
    let web_search_api_key = built.web_search_api_key;
    let telegram_token = config
        .resolve_telegram_token_with(&get_secret)
        .context("đọc TELEGRAM_BOT_TOKEN thất bại")?;
    let user_skills_root = crate::runtime::expand_tilde(&config.data.dir).join("skills");
    let project_skills_root = std::path::PathBuf::from("skills");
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

    // Build speech provider trước Router
    let voice_key = if config.voice.enabled {
        config
            .resolve_voice_api_key_with(&get_secret)
            .context("đọc voice API key thất bại")?
    } else {
        config.resolve_voice_api_key_lenient_with(&get_secret)
    };
    let speech = match bean_speech::build_speech(&config, voice_key) {
        Ok(speech) => speech,
        Err(error) if !config.voice.enabled => {
            tracing::warn!(
                error = %error,
                "voice khai báo trong bean.toml nhưng chưa đủ cấu hình — UI sẽ hiện 'chưa cấu hình'"
            );
            None
        }
        Err(error) => {
            return Err(anyhow::anyhow!(error.to_string())).context("khởi tạo voice thất bại");
        }
    };

    // D22.5b: cell mode sandbox — sender đi vào WebState (POST host-mode swap nóng),
    // receiver đi vào tool `run_shell` (đọc mỗi lượt gọi).
    let (sandbox_mode_tx, sandbox_mode_rx) =
        tokio::sync::watch::channel(config.security.sandbox.mode);
    let built = crate::registry::build_registry(
        &config,
        store_dyn.clone(),
        Some(db_pool.clone()),
        skills.clone(),
        web_search_api_key,
        sandbox_mode_rx,
    )
    .await?;
    let mcp = built.mcp;
    let browser_session = built.browser.clone();
    let workspace = built.registry.workspace_opt();
    let registry = Arc::new(built.registry);
    let audit = crate::runtime::build_audit(&config);
    // Đường persist cài đặt runtime (hot-swap): `data.dir/settings-state.json`.
    let llm_state_path = Some(bean_types::config::settings_state_path(
        &crate::runtime::expand_tilde(&config.data.dir),
    ));
    let router = Arc::new(Router::with_options(
        RouterDeps {
            config: config.clone(),
            store: store_dyn.clone(),
            registry,
            llm: provider,
            audit: audit.clone(),
            skills_index,
            skills: Some(skills.clone()),
            llm_state_path,
            default_profile,
            // `bean serve` biết đường config gốc → bật CRUD provider profile từ UI.
            config_path: config_path.map(std::path::Path::to_path_buf),
            speech: speech.clone(),
            checkpoints: built.checkpoints.clone(),
        },
        bean_core::RouterOptions {
            secrets: Some(secret_store),
            confirm_timeout: std::time::Duration::from_secs(
                config.security.confirm_timeout_seconds,
            ),
            ..bean_core::RouterOptions::default()
        },
    ));
    // Nguồn provider/model runtime của tool `system_status` trỏ vào Router vừa dựng.
    let _ = built.router_slot.set(Arc::clone(&router));
    let shutdown = CancellationToken::new();
    // (M39) Sampler phần cứng nền: đo /proc + /sys + chương trình ngoài (argv cố định),
    // ghi `hw_samples`, đánh giá rule cảnh báo, cập nhật handle cho tool + REST.
    // Dừng êm theo token shutdown; task không cần giữ — drop `SamplerTask` không dừng task.
    let mut hardware_shared: Option<bean_hardware::HardwareShared> = None;
    if let Some(handle) = built.hardware_handle.clone() {
        let sink = router.alert_sink_to(
            &config.hardware.alerts.alert_channel,
            &config.hardware.alerts.alert_chat_id,
        );
        let task = bean_hardware::spawn(bean_hardware::SamplerDeps {
            config: config.hardware.clone(),
            pool: db_pool.clone(),
            handle,
            sink,
            audit: audit.clone(),
            clock: Arc::new(bean_hardware::clock::SystemClock),
            cancel: shutdown.clone(),
        });
        hardware_shared = Some(bean_hardware::HardwareShared::from_task(
            &task,
            db_pool.clone(),
        ));
    }
    // (Hardening M41, D38.9) Nhắc hạn công nợ nền — pattern sampler M39. Chỉ spawn
    // khi `[finance.reminders]` đủ channel + chat_id (fail-closed, mặc định tắt).
    if config.finance.reminders.enabled() {
        let sink = router.alert_sink_to(
            &config.finance.reminders.channel,
            &config.finance.reminders.chat_id,
        );
        let today_tz = config.agent.timezone.clone();
        let _finance_reminders_task = bean_finance::finance_reminders(bean_finance::ReminderDeps {
            store: Arc::clone(&store_dyn),
            sink,
            today: Arc::new(move || bean_types::time::today_date_in(&today_tz)),
            interval: std::time::Duration::from_secs(24 * 60 * 60),
            days_ahead: config.finance.reminders.days_ahead,
            cancel: shutdown.clone(),
        });
    }
    // (M43, D40) Nhắc follow-up khách hàng nền — khuôn nhắc hạn công nợ. Chỉ
    // spawn khi `[crm.reminders]` đủ channel + chat_id (fail-closed, mặc định tắt).
    if config.crm.reminders.enabled() {
        let sink =
            router.alert_sink_to(&config.crm.reminders.channel, &config.crm.reminders.chat_id);
        let today_tz = config.agent.timezone.clone();
        let _crm_followup_task = bean_crm::crm_followup_reminders(bean_crm::FollowupDeps {
            store: Arc::clone(&store_dyn),
            sink,
            today: Arc::new(move || bean_types::time::today_date_in(&today_tz)),
            interval: std::time::Duration::from_secs(24 * 60 * 60),
            days_ahead: config.crm.reminders.days_ahead,
            cancel: shutdown.clone(),
        });
    }
    let scheduler = Arc::new(
        Scheduler::new(
            store_dyn.clone(),
            router.clone(),
            config.agent.timezone.clone(),
        )
        .context("không khởi tạo được scheduler")?,
    );

    // M31: kênh restart in-process — handler `POST /api/system/restart` gửi vào
    // đây, select-loop dưới nhận rồi đi đường graceful shutdown + exec lại.
    let (restart_tx, mut restart_rx) = mpsc::unbounded_channel::<()>();
    let restart_handle: Arc<dyn ProcessRestart> = Arc::new(ServeRestart(restart_tx));

    let mut web_parts = None;
    let mut push_state = None;
    if web_enabled {
        // D21.7: supervisor sở hữu listener web — LAN toggle từ UI áp dụng lúc nóng
        // qua `RebindHandle` mà không cần restart tiến trình.
        let (rebind_tx, rebind_rx) = mpsc::channel(4);
        let state = WebState::new(WebStateDeps {
            config: config.clone(),
            store: store_dyn.clone(),
            router: router.clone(),
            auth: auth.context("web thiếu auth service")?,
            audit: audit.clone(),
            skills: skills.clone(),
            workspace: workspace.clone(),
            speech,
            rebind: Arc::new(RebindHandle::new(rebind_tx)),
            restart: restart_handle.clone(),
            os_auth: Arc::new(bean_security::RealOsAuth),
            sandbox_mode: Arc::new(sandbox_mode_tx),
        })?
        .with_hardware(hardware_shared)
        // (M52/D52.1) REST creator-info TikTok dùng đúng PublishClient đã cấu hình.
        .with_marketing(built.publish_client.clone());
        let channel = Arc::new(WebChannel::new(state.notifications.clone()));
        router
            .register_channel(channel)
            .context("đăng ký WebChannel thất bại")?;
        // Web Push (VAPID): dispatcher push thông báo khi tab đã đóng — cần state
        // (router events, store, ws_active_count) nên clone trước khi state vào
        // `web_parts`; spawn sau khi `shutdown` được tạo (dưới đây).
        push_state = Some(state.clone());
        let listener = TcpListener::bind(config.web.bind)
            .await
            .with_context(|| format!("không bind được {}", config.web.bind))?;
        let local_addr = listener
            .local_addr()
            .context("đọc địa chỉ listener thất bại")?;
        tracing::info!(%local_addr, "Bean web đang lắng nghe");
        let initial_listen = state.web_listen.borrow().clone();
        web_parts = Some((state, listener, initial_listen, rebind_rx));
    }

    let mut telegram = None;
    if let Some(token) = telegram_token {
        let channel = Arc::new(TelegramChannel::new(token, config.telegram.clone()));
        router
            .register_channel(channel.clone())
            .context("đăng ký TelegramChannel thất bại")?;
        telegram = Some(channel);
    }
    router
        .start_outbox_worker()
        .context("không khởi động được worker outbox")?;

    if let Some(push_state) = push_state {
        tokio::spawn(bean_web::push::run_push_dispatcher(
            push_state,
            shutdown.clone(),
        ));
    }
    let scheduler_shutdown = shutdown.clone();
    let mut scheduler_task = tokio::spawn(async move {
        scheduler.run(scheduler_shutdown).await;
    });
    // M37 Phase 3: worker hàng đợi đăng bài mạng xã hội — chỉ spawn khi marketing bật
    // và PublishClient đã được cấu hình.
    let mut queue_worker_task: Option<tokio::task::JoinHandle<()>> = None;
    if let Some(client) = built.publish_client.as_ref() {
        let store = store_dyn.clone();
        let client = Arc::clone(client);
        let queue_router = router.clone();
        let queue_shutdown = shutdown.clone();
        queue_worker_task = Some(tokio::spawn(async move {
            run_post_queue_worker(store, client, queue_router, queue_shutdown).await;
        }));
    }
    let web_shutdown = shutdown.clone();
    let telegram_shutdown = shutdown.clone();
    let telegram_router = router.clone();
    let web_future = async move {
        match web_parts {
            Some((state, listener, initial, rx)) => {
                run_web_supervisor(state, (listener, initial), rx, web_shutdown)
                    .await
                    .context("supervisor web dừng lỗi")
            }
            None => std::future::pending::<Result<()>>().await,
        }
    };
    let telegram_future = async move {
        match telegram {
            Some(telegram) => telegram.run(telegram_router, telegram_shutdown).await,
            None => std::future::pending::<Result<()>>().await,
        }
    };
    tokio::pin!(web_future);
    tokio::pin!(telegram_future);
    #[derive(Clone, Copy)]
    enum FirstExit {
        Signal,
        Web,
        Telegram,
        /// M31: restart được yêu cầu từ UI (`POST /api/system/restart`).
        Restart,
    }
    let (first_exit, result) = tokio::select! {
        signal = wait_for_shutdown_signal() => {
            match signal {
                Ok(signal) => {
                    tracing::info!(signal, "nhận tín hiệu dừng êm");
                    (FirstExit::Signal, Ok(()))
                }
                Err(error) => {
                    tracing::error!(%error, "không lắng nghe được tín hiệu dừng");
                    (FirstExit::Signal, Err(error))
                }
            }
        }
        result = &mut web_future => (FirstExit::Web, result),
        result = &mut telegram_future => (FirstExit::Telegram, result),
        // M31: restart từ UI — đợi một nhịp cho response 202 kịp nhả rồi mới
        // tắt êm. `mpsc::recv` cancel-safe nên nhánh này không mất tín hiệu.
        _ = restart_rx.recv() => {
            tokio::time::sleep(Duration::from_millis(500)).await;
            (FirstExit::Restart, Ok(()))
        }
    };
    shutdown.cancel();
    router.shutdown();
    let grace = Duration::from_secs(20);
    if web_enabled && !matches!(first_exit, FirstExit::Web) {
        match tokio::time::timeout(grace, &mut web_future).await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => tracing::warn!(%error, "web dừng lỗi trong graceful shutdown"),
            Err(_) => tracing::warn!("web chưa đóng trong 20s; tiếp tục shutdown"),
        }
    }
    if telegram_enabled && !matches!(first_exit, FirstExit::Telegram) {
        match tokio::time::timeout(grace, &mut telegram_future).await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => tracing::warn!(%error, "Telegram dừng lỗi trong graceful shutdown"),
            Err(_) => tracing::warn!("Telegram chưa đóng trong 20s; tiếp tục shutdown"),
        }
    }
    match tokio::time::timeout(grace, &mut scheduler_task).await {
        Ok(Ok(())) => {}
        Ok(Err(error)) => tracing::warn!(%error, "scheduler worker kết thúc lỗi"),
        Err(_) => {
            scheduler_task.abort();
            tracing::warn!("scheduler chưa đóng trong 20s; đã abort worker");
        }
    }
    if let Some(mut queue_task) = queue_worker_task.take() {
        match tokio::time::timeout(Duration::from_secs(10), &mut queue_task).await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => tracing::warn!(%error, "queue worker kết thúc lỗi"),
            Err(_) => {
                queue_task.abort();
                tracing::warn!("queue worker chưa đóng trong 10s; đã abort");
            }
        }
    }
    if tokio::time::timeout(Duration::from_secs(5), mcp.close())
        .await
        .is_err()
    {
        tracing::warn!("MCP chưa đóng trong 5s; tiến trình sẽ reap child khi drop");
    }
    // (M26) Tắt Chrome con — lớp dọn số 1/4. Có trần 5 giây vì `kill` chờ tiến trình
    // kết thúc; quá trỉ thì chỉ log, còn lớp `reap_orphans` ở lần khởi động kế tiếp
    // sẽ dọn phần còn sót.
    if let Some(session) = &browser_session
        && tokio::time::timeout(Duration::from_secs(5), session.shutdown())
            .await
            .is_err()
    {
        tracing::warn!("Chrome chưa tắt trong 5s; sẽ được dọn ở lần khởi động kế tiếp");
    }
    if matches!(first_exit, FirstExit::Restart) {
        // M31: thay tiến trình bằng chính nó với argv gốc — chạy được cả dưới
        // systemd lẫn nohup (xem `restart.rs`). exec thất bại → trả lỗi để thoát
        // nonzero: systemd `Restart=always` sẽ nối lại, môi trường không
        // supervisor thì người dùng start tay theo hướng dẫn in ra.
        if let Err(error) = exec_self() {
            tracing::error!(error = ?error, "exec lại binary thất bại sau restart");
            return Err(error);
        }
    }
    result
}

/// Thay tiến trình hiện tại bằng chính nó với argv gốc (M31, chỉ Unix).
///
/// `CommandExt::exec` không bao giờ trả về khi thành công — hàm chỉ trả `Err`
/// khi exec thất bại. CWD, environ và stdout/stderr được giữ nguyên, nên đường
/// dẫn config tương đối và log (journald / `bean.log`) vẫn đúng như cũ.
#[cfg(unix)]
fn exec_self() -> anyhow::Result<()> {
    use std::os::unix::process::CommandExt;
    let exe = std::env::current_exe().context("không đọc được đường dẫn binary đang chạy")?;
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    tracing::info!(exe = %exe.display(), "exec lại binary cho restart (M31)");
    let error = std::process::Command::new(&exe).args(args).exec();
    Err(error).with_context(|| format!("exec lại {} thất bại", exe.display()))
}

/// Thay tiến trình bằng chính nó — chưa hỗ trợ trên nền tảng này (M31).
#[cfg(not(unix))]
fn exec_self() -> anyhow::Result<()> {
    bail!(
        "restart tự động chưa hỗ trợ trên nền tảng này — hãy khởi động lại Bean theo cách bạn vẫn chạy"
    )
}

async fn wait_for_shutdown_signal() -> Result<&'static str> {
    #[cfg(unix)]
    {
        let mut terminate =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
                .context("không lắng nghe được SIGTERM")?;
        tokio::select! {
            result = tokio::signal::ctrl_c() => {
                result.context("không lắng nghe được SIGINT")?;
                Ok("SIGINT")
            }
            signal = terminate.recv() => {
                signal.context("stream SIGTERM đã đóng")?;
                Ok("SIGTERM")
            }
        }
    }
    #[cfg(not(unix))]
    {
        tokio::signal::ctrl_c()
            .await
            .context("không lắng nghe được Ctrl-C")?;
        Ok("SIGINT")
    }
}
