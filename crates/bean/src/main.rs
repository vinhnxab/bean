//! Bean — binary duy nhất (agents.md mục 4).
//!
//! Các lệnh: `chat` (REPL trên terminal), `run` (one-shot kiểu `claude -p` cho
//! script/CI), `serve` (web + Telegram), `auth` (tiện ích xác thực), `mcp` (MCP
//! server read-only cho agent khác), `secret` + `config` (M29: kho secret thống
//! nhất và migrate key), `doctor` (M29: kiểm tra sức khoẻ cấu hình).
#![forbid(unsafe_code)]

mod auth;
mod backup;
mod chat_cli;
mod cli;
mod config_cmd;
mod doctor;
mod eval_cmd;
mod mcp;
mod oneshot;
mod registry;
mod runtime;
mod secret;
mod serve;
mod setup;
// Nguồn snapshot thật cho tool `system_status` — cần Store + Router nên nằm ở bin.
mod status_source;
mod update;

use std::io::IsTerminal;

use clap::Parser;
use cli::{Cli, Command};
use update::UpdateArgs;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    // Chế độ log chọn TRƯỚC khi init: `bean chat` gõ trực tiếp trên terminal là
    // giao diện cho người — log boot phải im; các lệnh còn lại (run/serve/mcp/e2e)
    // chạy cho máy thì giữ log đầy đủ. Pipe `echo … | bean chat` vẫn tính là máy.
    let interactive = matches!(cli.command, Command::Chat(_)) && std::io::stdin().is_terminal();
    init_tracing(interactive);

    let cli = Cli::parse();
    let config_path = cli.config_path();

    match cli.command {
        Command::Chat(args) => chat_cli::run(&args, config_path.as_deref()).await,
        Command::Run(args) => oneshot::run(&args, config_path.as_deref()).await,
        Command::Serve(args) => serve::run(&args, config_path.as_deref()).await,
        Command::Auth(args) => auth::run(&args, config_path.as_deref()).await,
        Command::Mcp(args) => mcp::run(args.command, config_path.as_deref()).await,
        Command::Secret(args) => secret::run(&args.command, config_path.as_deref()),
        Command::Config(args) => config_cmd::run(&args.command, config_path.as_deref()),
        Command::Doctor { online } => {
            let exit_code = doctor::run(online, config_path.as_deref()).await?;
            if exit_code != 0 {
                std::process::exit(exit_code);
            }
            Ok(())
        }
        Command::Setup => setup::run_setup(config_path.as_deref()).await,
        Command::Model => setup::run_model(config_path.as_deref()).await,
        Command::Backup { dest, no_secrets } => {
            backup::run(
                &backup::BackupArgs { dest, no_secrets },
                config_path.as_deref(),
            )
            .await
        }
        // M30: `bean update` không nạp Config đầy đủ — nguồn phát hành là hằng
        // số (D23.1); `config_path` chỉ dùng đọc tối thiểu `[data].dir` cho
        // marker "chờ restart" (M31).
        Command::Update { check, no_restart } => {
            update::run(&UpdateArgs { check, no_restart }, config_path.as_deref()).await
        }
        // Eval: không cần `bean.toml` — runner tự dựng Config mặc định + ghi đè
        // theo task, mọi run nằm trong thư mục tạm (bean-eval).
        Command::Eval(args) => {
            let exit_code = eval_cmd::run(&args).await?;
            if exit_code != 0 {
                std::process::exit(exit_code);
            }
            Ok(())
        }
    }
}

/// Khởi tạo logging; log ghi ra **stderr**, không phải stdout. Đây không phải sở
/// thích: ở `mcp serve` (stdio) thì stdout **chính là** kênh JSON-RPC — một dòng log
/// trộn vào đó khiến client không đọc được phản hồi nào. Tương tự, stdout của `chat`
/// là nơi hiển thị cho người dùng nên log cũng không được chen vào đó.
///
/// Hai chế độ mặc định (`RUST_LOG` đặt tường minh thì luôn thắng):
/// * cho **máy** (run/serve/mcp/chat qua pipe): `warn,bean=info`, JSON có cấu trúc
///   để systemd/journalctl thu thập ổn định (mặc định cũ, không đổi);
/// * cho **người** (`bean chat` trên TTY): chỉ `warn`, định dạng gọn — 10+ dòng
///   JSON boot (provider/store/MCP/sandbox) trước banner là nhiễu thuần túy cho
///   người gõ lệnh; muốn điều tra thì `RUST_LOG=debug bean chat`.
fn init_tracing(interactive: bool) {
    use tracing_subscriber::EnvFilter;
    // `RUST_LOG` đặt tường minh (kể cả rỗng) ⇒ người dùng tự chủ hoàn toàn.
    let explicit = std::env::var("RUST_LOG").ok();
    let filter = match &explicit {
        Some(spec) => EnvFilter::new(spec.clone()),
        None if interactive => EnvFilter::new("warn"),
        None => EnvFilter::new("warn,bean=info"),
    };
    // Secret không được ghi bằng `%Debug`/`%?`; các error đã đi qua redaction ở lớp ghi.
    let subscriber = tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_target(false)
        .with_env_filter(filter);
    if interactive && explicit.is_none() {
        let _ = subscriber.compact().try_init();
    } else {
        let _ = subscriber.json().try_init();
    }
}
