//! `bean run` — chạy MỘT prompt không tương tác rồi thoát (tương đương `claude -p`).
//!
//! Dành cho script/CI/pipe: **stdout chỉ chứa câu trả lời cuối** (hoặc JSON với
//! `--json`), tiến trình tool và ghi chú xác nhận in ra **stderr**. Chạy xong thoát
//! ngay — không REPL.
//!
//! Xác nhận hành động (`Confirm`/`Dangerous`):
//! * có TTY → hỏi y/n như REPL;
//! * không TTY → **tự TỪ CHỐI** (fail-safe): script không thể duyệt hành động nguy
//!   hiểm mà người dùng không nhìn thấy. Lỗi từ chối trở thành tool result để vòng
//!   lặp tiếp tục và model tự báo cáo, đúng quy tắc "lỗi tool không hỏng run".
//!
//! Session: mặc định nối tiếp hội thoại CLI (`channel = "cli"`, `chat_id = "local"`)
//! nên các lần `run` liên tiếp nhớ nhau qua lịch sử SQLite; `--new` tách phiên riêng.

use std::io::IsTerminal;
use std::path::Path;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, anyhow};
use bean_core::{Decision, Incoming, Router};
use bean_types::{RunEvent, SessionId};
use rustyline::DefaultEditor;
use rustyline::error::ReadlineError;

use crate::chat_cli::{event_run_id_public as event_run_id, parse_decision};
use crate::runtime::{CliCore, build_core};

/// Kết quả một lượt one-shot.
struct Outcome {
    session_id: SessionId,
    run_id: String,
    final_text: Option<String>,
    error: Option<String>,
    /// Run bị huỷ bởi Ctrl-C — thoát với mã 130, không coi là lỗi run.
    cancelled: bool,
}

/// Chạy một prompt rồi thoát.
///
/// # Errors
/// Lỗi dựng hệ thống (config/registry/store) hoặc run không trả về kết quả.
pub async fn run(args: &crate::cli::RunArgs, config_path: Option<&Path>) -> Result<()> {
    // `degraded_ok = false`: one-shot cho script/CI phải fail-fast khi cấu hình
    // hỏng — không có REPl để người dùng kịp sửa, lỗi muộn chỉ rối hơn.
    let core = build_core(
        args.fake_llm.as_deref(),
        args.workspace.as_deref(),
        config_path,
        false,
    )
    .await?;

    let outcome = drive(&core, args).await;

    // Dọn tài nguyên TRƯỚC khi in kết quả/thoát — thứ tự như `chat::run`:
    // shutdown Router → đóng MCP → tắt Chrome con (M26).
    core.router.shutdown();
    core.mcp.close().await;
    if let Some(session) = &core.browser {
        session.shutdown().await;
    }

    let outcome = match outcome {
        Ok(outcome) => outcome,
        Err(error) => return Err(error),
    };

    if args.json {
        let payload = serde_json::json!({
            "ok": outcome.error.is_none() && !outcome.cancelled,
            "session_id": outcome.session_id,
            "run_id": outcome.run_id,
            "final": outcome.final_text.unwrap_or_default(),
            "error": outcome.error,
        });
        println!("{payload}");
        if outcome.cancelled {
            std::process::exit(130);
        }
        if outcome.error.is_some() {
            std::process::exit(1);
        }
        return Ok(());
    }

    if outcome.cancelled {
        eprintln!("(Ctrl-C) đã dừng run");
        std::process::exit(130);
    }
    if let Some(error) = outcome.error {
        eprintln!("lỗi: {error}");
        std::process::exit(1);
    }
    if let Some(text) = outcome.final_text {
        // Chỉ câu trả lời cuối trên stdout — script pipe được ra nơi khác.
        println!("{text}");
    }
    Ok(())
}

/// Submit prompt rồi đi theo sự kiện của run tới khi `Final`/`Error`.
async fn drive(core: &CliCore, args: &crate::cli::RunArgs) -> Result<Outcome> {
    let router: &Arc<Router> = &core.router;
    let interactive = std::io::stdin().is_terminal();
    let chat_id: String = if args.new {
        // Id khó trùng mà không cần thêm dependency: nanoseconds since epoch.
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        format!("oneshot-{nanos}")
    } else {
        "local".to_string()
    };

    let run_id = router
        .submit(Incoming::new("cli", &chat_id, "cli:local", &args.prompt).with_plan_mode(args.plan))
        .await
        .context("Router từ chối input CLI")?;

    let mut events = router.events();
    loop {
        let event = tokio::select! {
            signal = tokio::signal::ctrl_c() => {
                if signal.is_err() {
                    eprintln!("không lắng nghe được Ctrl-C");
                }
                router.cancel("cli", &chat_id).await;
                return Ok(Outcome {
                    session_id: SessionId::new(0),
                    run_id: run_id.to_string(),
                    final_text: None,
                    error: None,
                    cancelled: true,
                });
            }
            event = router.recv_event(&mut events) => match event {
                Some(event) => event,
                None => return Err(anyhow!("kênh sự kiện Router đóng trước khi run kết thúc")),
            },
        };
        if event_run_id(&event) != &run_id {
            continue;
        }
        match event {
            RunEvent::Final {
                session_id, text, ..
            } => {
                return Ok(Outcome {
                    session_id,
                    run_id: run_id.to_string(),
                    final_text: Some(text),
                    error: None,
                    cancelled: false,
                });
            }
            RunEvent::Error {
                session_id,
                message,
                ..
            } => {
                return Ok(Outcome {
                    session_id,
                    run_id: run_id.to_string(),
                    final_text: None,
                    error: Some(message),
                    cancelled: false,
                });
            }
            RunEvent::ConfirmRequest {
                confirm_id,
                prompt,
                allow_session_option,
                allow_project_option,
                ..
            } => {
                let decision = ask_confirm(
                    interactive,
                    &prompt,
                    allow_session_option,
                    allow_project_option,
                );
                if let Err(error) = router
                    .resolve_confirm(confirm_id.as_str(), decision, "cli:local")
                    .await
                {
                    eprintln!("không resolve confirm: {error}");
                }
            }
            // Tiến trình ghi stderr để stdout giữ sạch cho câu trả lời cuối.
            RunEvent::ToolStart { tool, summary, .. } => {
                eprintln!("[tool] {tool}: {summary}");
            }
            RunEvent::ToolEnd { tool, ok, .. } => {
                eprintln!("[tool] {tool}: {}", if ok { "xong" } else { "lỗi" });
            }
            RunEvent::Plan { steps, .. } => {
                eprintln!("[kế hoạch] {} bước", steps.len());
            }
            RunEvent::Queued { position, .. } => {
                eprintln!("[queued] vị trí {position}");
            }
            // Text/TextDelta/ReasoningDelta/ConfirmResolved: một-shot chỉ quan tâm
            // kết quả cuối; in text giữa chừng sẽ làm stdout/stderr nhiễu.
            _ => {}
        }
    }
}

/// Quyết định cho một yêu cầu xác nhận ở chế độ one-shot.
fn ask_confirm(
    interactive: bool,
    prompt: &str,
    allow_session: bool,
    allow_project: bool,
) -> Decision {
    if !interactive {
        eprintln!("[xác nhận] tự TỪ CHỐI (không có terminal tương tác): {prompt}");
        return Decision::Deny;
    }
    eprintln!("[xác nhận] {prompt}");
    let suffix = if allow_session && allow_project {
        "y/n/s/p"
    } else if allow_session {
        "y/n/s"
    } else {
        "y/n"
    };
    let mut editor = match DefaultEditor::new() {
        Ok(editor) => editor,
        Err(error) => {
            eprintln!("không khởi tạo được terminal: {error} — tự TỪ CHỐI");
            return Decision::Deny;
        }
    };
    match editor.readline(&format!("Cho phép? ({suffix}): ")) {
        Ok(answer) => parse_decision(&answer, allow_session, allow_project),
        Err(ReadlineError::Interrupted) => Decision::Deny,
        Err(_) => Decision::Deny,
    }
}
