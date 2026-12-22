//! `bean chat` — REPL trên terminal và chế độ pipe stdin.

mod input;
mod render;
mod types;

pub use self::render::parse_decision;

use std::collections::BTreeSet;
use std::io::IsTerminal;
use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result};
use bean_core::{Channel, Decision, Incoming, Router};
use bean_tools::ToolRegistry;
use bean_types::{Outbound, RunEvent, RunId};
use rustyline::DefaultEditor;
use rustyline::error::ReadlineError;
use tokio_util::sync::CancellationToken;

use crate::cli::ChatArgs;
use crate::runtime::build_core;

use self::input::{read_interactive_line, read_piped_line, read_piped_lines};
use self::render::{event_run_id, render_event};
use self::types::{CliChannel, CliEventAction};

/// Chạy REPL.
///
/// # Errors
/// Lỗi khi nạp cấu hình/kịch bản/secret, hoặc khi không mở được terminal.
pub async fn run(args: &ChatArgs, config_path: Option<&Path>) -> Result<()> {
    let core = build_core(
        args.fake_llm.as_deref(),
        args.workspace.as_deref(),
        config_path,
        true,
    )
    .await?;
    let piped = if std::io::stdin().is_terminal() {
        None
    } else {
        Some(read_piped_lines().await?)
    };
    let channel = Arc::new(CliChannel::new(piped, core.untrusted_tools.clone()));
    if let Err(error) = core.router.register_channel(channel.clone()) {
        core.mcp.close().await;
        return Err(error).context("đăng ký CLI channel thất bại");
    }

    println!(
        "bean chat — provider: {}. Gõ /exit hoặc Ctrl-D để thoát.",
        core.provider_name
    );
    println!("workspace: {}", core.workspace);
    if let Some(reason) = &core.degraded_reason {
        println!("⚠  CẢNH BÁO: {reason}");
        println!(
            "   Lượt chat sẽ lỗi cho tới khi cấu hình xong; slash command không cần model vẫn dùng được."
        );
    }
    let run_result = channel
        .run(core.router.clone(), CancellationToken::new())
        .await;
    core.router.shutdown();
    core.mcp.close().await;
    if let Some(session) = &core.browser {
        session.shutdown().await;
    }
    run_result.context("CLI channel dừng lỗi")
}

/// Tên các tool khai báo trả nội dung từ nguồn ngoài lõi (mục 15.4).
pub(crate) fn untrusted_tool_names(registry: &ToolRegistry) -> BTreeSet<String> {
    registry
        .names()
        .into_iter()
        .filter(|name| {
            registry
                .get(name)
                .is_some_and(|tool| tool.marks_untrusted())
        })
        .collect()
}

pub(crate) fn event_run_id_public(event: &RunEvent) -> &RunId {
    event_run_id(event)
}

#[async_trait::async_trait]
impl bean_core::Channel for CliChannel {
    fn name(&self) -> &'static str {
        "cli"
    }

    async fn run(&self, router: Arc<Router>, shutdown: CancellationToken) -> anyhow::Result<()> {
        match &self.piped {
            Some(lines) => run_piped(router, lines.clone(), shutdown, &self.untrusted_tools).await,
            None => run_interactive(router, shutdown, &self.untrusted_tools).await,
        }
    }

    async fn send(&self, _chat_id: &str, out: Outbound) -> anyhow::Result<()> {
        println!("[thông báo] {}", out.text);
        Ok(())
    }
}

async fn run_interactive(
    router: Arc<Router>,
    shutdown: CancellationToken,
    untrusted_tools: &BTreeSet<String>,
) -> Result<()> {
    let mut editor = DefaultEditor::new().context("không khởi tạo được terminal")?;
    let mut events = router.events();
    let mut active: Option<RunId> = None;

    'repl: loop {
        if active.is_none() {
            match read_interactive_line(&mut editor)? {
                Some(line) => {
                    let text = line.trim();
                    if text.is_empty() {
                        continue;
                    }
                    if matches!(text, "/exit" | "/quit") {
                        break;
                    }
                    let run = router
                        .submit(Incoming::new("cli", "local", "cli:local", text))
                        .await
                        .context("Router từ chối input CLI")?;
                    active = Some(run);
                    continue;
                }
                None => break,
            }
        }

        let Some(run) = active.as_ref() else {
            continue;
        };
        let event = tokio::select! {
            _ = shutdown.cancelled() => {
                router.cancel("cli", "local").await;
                break 'repl;
            }
            signal = tokio::signal::ctrl_c() => {
                if signal.is_ok() {
                    println!("(Ctrl-C) đang dừng run");
                    router.cancel("cli", "local").await;
                    continue;
                }
                eprintln!("không lắng nghe được Ctrl-C");
                break 'repl;
            }
            event = router.recv_event(&mut events) => {
                match event {
                    Some(event) => event,
                    None => break 'repl,
                }
            }
        };
        match render_event(event, run, untrusted_tools, &mut std::io::stdout()) {
            CliEventAction::Ignore => {}
            CliEventAction::Done => active = None,
            CliEventAction::Confirm {
                id,
                prompt,
                allow_session,
                allow_project,
            } => {
                println!("[xác nhận] {prompt}");
                let suffix = if allow_session && allow_project {
                    "y/n/s/p"
                } else if allow_session {
                    "y/n/s"
                } else {
                    "y/n"
                };
                match editor.readline(&format!("Cho phép? ({suffix}): ")) {
                    Ok(answer) => {
                        let decision = parse_decision(&answer, allow_session, allow_project);
                        if let Err(error) = router.resolve_confirm(&id, decision, "cli:local").await
                        {
                            eprintln!("không resolve confirm: {error}");
                        }
                    }
                    Err(ReadlineError::Interrupted) => {
                        router.cancel("cli", "local").await;
                    }
                    Err(ReadlineError::Eof) => {
                        let _ = router
                            .resolve_confirm(&id, Decision::Deny, "cli:local")
                            .await;
                    }
                    Err(error) => {
                        eprintln!("lỗi đọc xác nhận: {error}");
                        let _ = router
                            .resolve_confirm(&id, Decision::Deny, "cli:local")
                            .await;
                    }
                }
            }
        }
    }
    router.cancel("cli", "local").await;
    Ok(())
}

async fn run_piped(
    router: Arc<Router>,
    lines: types::SharedLines,
    shutdown: CancellationToken,
    untrusted_tools: &BTreeSet<String>,
) -> Result<()> {
    let mut events = router.events();
    let mut active: Option<RunId> = None;

    'pipe: loop {
        if active.is_none() {
            if let Some(text) = read_piped_line(&lines).await {
                if matches!(text.trim(), "/exit" | "/quit") {
                    break;
                }
                let run = router
                    .submit(Incoming::new("cli", "local", "cli:local", &text))
                    .await
                    .context("Router từ chối input CLI")?;
                active = Some(run);
                continue;
            } else {
                break;
            }
        }

        let Some(run) = active.as_ref() else {
            continue;
        };
        let event = tokio::select! {
            _ = shutdown.cancelled() => break 'pipe,
            event = router.recv_event(&mut events) => {
                match event {
                    Some(event) => event,
                    None => break 'pipe,
                }
            }
        };
        match render_event(event, run, untrusted_tools, &mut std::io::stdout()) {
            CliEventAction::Ignore => {}
            CliEventAction::Done => active = None,
            CliEventAction::Confirm {
                id,
                prompt,
                allow_session,
                allow_project,
            } => {
                println!("[xác nhận] {prompt}");
                if let Some(answer) = read_piped_line(&lines).await {
                    let decision = parse_decision(&answer, allow_session, allow_project);
                    if let Err(error) = router.resolve_confirm(&id, decision, "cli:local").await {
                        eprintln!("không resolve confirm: {error}");
                    }
                } else {
                    let _ = router
                        .resolve_confirm(&id, Decision::Deny, "cli:local")
                        .await;
                }
            }
        }
    }
    router.cancel("cli", "local").await;
    Ok(())
}
