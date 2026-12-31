//! Định nghĩa CLI bằng `clap` (agents.md mục 18: `chat`, `serve`, `auth`).

use std::path::{Path, PathBuf};

use bean_types::config::DEFAULT_CONFIG_FILE;
use clap::{Args, Parser, Subcommand};

/// Trợ lý AI cá nhân tự host: một binary Rust (CLI + web + Telegram).
#[derive(Debug, Parser)]
#[command(name = "bean", version, about, long_about = None)]
pub struct Cli {
    /// Config file. Defaults to ./bean.toml, ~/.bean/bean.toml, then ~/.config/bean/bean.toml.
    #[arg(long, global = true, env = "BEAN_CONFIG", value_name = "FILE")]
    pub config: Option<PathBuf>,

    /// Lệnh cần chạy.
    #[command(subcommand)]
    pub command: Command,
}

/// Các lệnh con.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// REPL trên terminal (không cần web, không cần Node).
    Chat(ChatArgs),

    /// Chạy MỘT prompt không tương tác rồi thoát — tương đương `claude -p`, dùng
    /// cho script/CI. Stdout chỉ chứa câu trả lời cuối (hoặc JSON với `--json`);
    /// tiến trình tool in ra stderr. Không có terminal tương tác thì mọi xác nhận
    /// hành động nguy hiểm bị TỰ TỪ CHỐI (fail-safe) — script không duyệt được mù.
    Run(RunArgs),

    /// Chạy web + Telegram trong một tiến trình.
    Serve(ServeArgs),

    /// Tiện ích xác thực cho giao diện web.
    Auth(AuthArgs),

    /// Chạy Bean ở chế độ **MCP server read-only** (M25) cho Cline/Cursor/OpenCode…
    Mcp(McpArgs),
    Secret(SecretCommand),
    Config(ConfigCommand),

    /// Kiểm tra sức khoẻ cấu hình: quyền file, key sai chỗ, slot bị env che, proxy
    /// (K29), tiến trình/port (K27), sandbox Docker, Chrome snap — không bao giờ in
    /// giá trị secret. Mã thoát: 0 ok, 1 lỗi, 2 cảnh báo.
    Doctor {
        /// Thử request tối thiểu tới LLM/voice/Telegram/web search (tốn một call nhỏ,
        /// opt-in).
        #[arg(long)]
        online: bool,
    },

    /// Cài đặt tương tác ban đầu (idempotent): nhà cung cấp + key, mật khẩu web,
    /// Telegram, tìm kiếm web, giọng nói; mỗi bước có thể bỏ qua.
    Setup,

    /// Chọn nhà cung cấp/mô hình tương tác, lưu vào `settings-state.json` (cùng nơi
    /// với giao diện web) và áp dụng khi khởi động lại Bean.
    Model,

    /// Kiểm tra và cài bản mới từ GitHub Releases (M30): tải/cài bản mới đúng nền
    /// tảng, xác minh SHA256, ghi đè binary an toàn rồi tự restart qua
    /// `scripts/beanctl` (D23). Chỉ nhận bản stable; check tay, không phone-home.
    Update {
        /// Chỉ kiểm tra có bản mới, không tải hay cài.
        #[arg(long)]
        check: bool,

        /// Sau khi cài xong KHÔNG tự restart Bean.
        #[arg(long)]
        no_restart: bool,
    },

    /// Chạy bộ eval đo chất lượng agent (crate `bean-eval`): task TOML trong
    /// `evals/tasks/`, ghi metrics JSONL + trajectory để so sánh trước/sau khi
    /// tối ưu. Mọi run nằm trong thư mục tạm — không đụng dữ liệu thật.
    Eval(EvalArgs),

    /// Backup `data.dir` thành một file `.tar.gz` nhất quán (kèm `pg_dump` khi
    /// backend là PostgreSQL) — chạy được khi Bean đang serve, không cần dừng.
    /// Restore: giải nén vào thư mục `data.dir` MỚI rồi trỏ cấu hình về đó
    /// (README "Logging, backup").
    Backup {
        /// File `.tar.gz` đầu ra (mặc định `bean-backup-<thời-gian>.tar.gz` ở thư
        /// mục hiện tại).
        dest: Option<PathBuf>,

        /// Không đóng gói `secrets.env` — dùng khi archive mang ra khỏi máy.
        #[arg(long)]
        no_secrets: bool,
    },
}

/// Tham số của `eval`.
#[derive(Debug, Args)]
pub struct EvalArgs {
    /// Lệnh con của `eval`.
    #[command(subcommand)]
    pub command: EvalCommand,
}

/// Lệnh con của `eval`.
#[derive(Debug, Subcommand)]
pub enum EvalCommand {
    /// Chạy các task eval và ghi metrics + trajectory.
    Run {
        /// Thư mục chứa task TOML.
        #[arg(long, value_name = "DIR", default_value = "evals/tasks")]
        tasks: PathBuf,

        /// Chỉ chạy task có id này (lặp được).
        #[arg(long, value_name = "ID")]
        only: Option<String>,

        /// fake (kịch bản) | real (provider thật, key từ env) — mặc định tự theo task.
        #[arg(long, value_name = "MODE")]
        provider: Option<String>,

        /// Thư mục ghi metrics.jsonl + trajectory/.
        #[arg(long, value_name = "DIR", default_value = "evals/out")]
        out: PathBuf,
    },

    /// Đọc file metrics JSONL và in báo cáo tổng hợp ra stdout.
    Report {
        /// File metrics JSONL.
        file: PathBuf,
    },

    /// Xem lại quỹ đạo một run (`trajectory/<task_id>.json`) dạng text dễ đọc —
    /// trả lời câu hỏi vì sao model chọn sai tool mà không phải đọc JSON thô.
    Trajectory {
        /// File trajectory JSON do `bean eval run` ghi.
        file: PathBuf,
    },
}

/// Tham số của `mcp`.
#[derive(Debug, Args)]
pub struct McpArgs {
    /// Lệnh con của `mcp`.
    #[command(subcommand)]
    pub command: McpCommand,
}

/// Các lệnh con của `mcp`.
#[derive(Debug, Subcommand)]
pub enum McpCommand {
    /// Chạy MCP server. Mặc định `stdio` (Bean cùng máy với IDE);
    /// `--http` dùng streamable-HTTP/SSE (Bean chạy remote, sau reverse proxy).
    Serve {
        /// Dùng transport streamable-HTTP thay vì stdio.
        #[arg(long)]
        http: bool,
    },
}

/// Tham số của `run` (one-shot).
#[derive(Debug, Args)]
pub struct RunArgs {
    /// Prompt gửi cho agent.
    #[arg(short = 'p', long, value_name = "TEXT")]
    pub prompt: String,

    /// Tạo session CLI mới thay vì nối tiếp session mặc định
    /// (mặc định `channel = "cli"`, `chat_id = "local"` — các lần chạy liên tiếp
    /// cùng một hội thoại, giống `--continue`).
    #[arg(long)]
    pub new: bool,

    /// In kết quả dạng JSON `{ok, session_id, run_id, final, error}` — cho script.
    #[arg(long)]
    pub json: bool,

    /// Dùng kịch bản JSON làm provider giả thay vì gọi API thật (như `chat`).
    #[arg(long, value_name = "FILE")]
    pub fake_llm: Option<PathBuf>,

    /// Ghi đè thư mục workspace (`[agent] workspace`).
    #[arg(long, value_name = "DIR")]
    pub workspace: Option<PathBuf>,

    /// (D30) Chạy lượt này ở plan mode: chặn tool ghi đến khi kế hoạch được
    /// duyệt qua `request_plan_approval`.
    #[arg(long)]
    pub plan: bool,
}

/// Tham số của `chat`.
#[derive(Debug, Args)]
pub struct ChatArgs {
    /// Dùng kịch bản JSON làm provider giả thay vì gọi API thật.
    #[arg(long, value_name = "FILE")]
    pub fake_llm: Option<PathBuf>,

    /// Ghi đè thư mục workspace (`[agent] workspace`) — tiện cho demo/test.
    #[arg(long, value_name = "DIR")]
    pub workspace: Option<PathBuf>,
}

/// Tham số của `serve`.
#[derive(Debug, Args)]
pub struct ServeArgs {
    /// Dùng kịch bản JSON làm provider giả (dùng cho test end-to-end).
    #[arg(long, value_name = "FILE")]
    pub fake_llm: Option<PathBuf>,
}

/// Tham số của `auth`.
#[derive(Debug, Args)]
pub struct AuthArgs {
    /// Lệnh con của `auth`.
    #[command(subcommand)]
    pub command: AuthCommand,
}

/// Các lệnh con của `auth`.
#[derive(Debug, Subcommand)]
pub enum AuthCommand {
    /// Đặt mật khẩu cho giao diện web (lưu hash argon2id vào `data.dir/auth.toml`).
    SetPassword,

    /// Quản lý token của client MCP (M25): `add` / `list` / `revoke`.
    McpToken(McpTokenArgs),
}

/// Tham số của `auth mcp-token`.
#[derive(Debug, Args)]
pub struct McpTokenArgs {
    /// Lệnh con của `mcp-token`.
    #[command(subcommand)]
    pub command: McpTokenCommand,
}

/// Quản lý kho secret thống nhất `data.dir/secrets.env` (M29).
#[derive(Debug, Args)]
pub struct SecretCommand {
    #[command(subcommand)]
    pub command: SecretCommandAction,
}

#[derive(Debug, Subcommand)]
pub enum SecretCommandAction {
    /// Nhập ẩn API key vào kho secret.
    Set {
        /// Tên slot secret (ví dụ ANTHROPIC_API_KEY).
        name: String,
        /// Đọc giá trị từ stdin thay vì nhập ẩn từ terminal.
        #[arg(long)]
        stdin: bool,
    },
    /// Liệt kê các slot secret và trạng thái.
    List,
    /// Xoá một secret khỏi kho.
    Unset {
        /// Tên slot secret.
        name: String,
    },
}

/// Quản lý bảng thiết lập thống nhất (M29).
#[derive(Debug, Args)]
pub struct ConfigCommand {
    #[command(subcommand)]
    pub command: ConfigCommandAction,
}

#[derive(Debug, Subcommand)]
pub enum ConfigCommandAction {
    /// Di chuyển key mặc định từ bean.toml vào secrets.env.
    MigrateSecrets {
        /// Áp dụng thay đổi ngay (mặc định chỉ xem trước).
        #[arg(long)]
        apply: bool,
        /// Đọc key từ file ~/.config/bean/env thay vì nhập tay.
        #[arg(long)]
        from_env_file: Option<PathBuf>,
    },
    /// Liệt kê bảng thiết lập.
    List,
    /// Xem giá trị một khoá.
    Get {
        /// Đường dẫn khoá (ví dụ agent.timezone).
        key: String,
        /// Print only the effective value for scripts.
        #[arg(long)]
        raw: bool,
    },
    /// Ghi giá trị một khoá (chỉ tầng A).
    Set {
        /// Đường dẫn khoá.
        key: String,
        /// Giá trị mới.
        value: String,
    },
    /// Xoá ghi đè một khoá (về mặc định).
    Unset {
        /// Đường dẫn khoá.
        key: String,
    },
}

/// Các lệnh con của `auth mcp-token`.
#[derive(Debug, Subcommand)]
pub enum McpTokenCommand {
    /// Cấp token mới cho một client (in token thô **một lần duy nhất**).
    Add {
        /// Tên client, phải có trong `[[mcp_clients]]`.
        name: String,
    },
    /// Liệt kê client đã được cấp token.
    List,
    /// Thu hồi token của một client.
    Revoke {
        /// Tên client cần thu hồi.
        name: String,
    },
}

impl Cli {
    /// Explicit config wins over local, home and legacy locations.
    #[must_use]
    pub fn config_path(&self) -> Option<PathBuf> {
        resolve_config_path(
            self.config.as_deref(),
            Path::new(DEFAULT_CONFIG_FILE),
            home_dir().as_deref(),
        )
    }
}

/// Hàm thuần để test được: `local` là ứng viên CWD (`./bean.toml` trong
/// production, đường dẫn tuyệt đối trong test). `--config` được trả về nguyên
/// trạng thái kể cả khi file chưa tồn tại — lỗi "không tìm thấy" do loader báo.
fn resolve_config_path(
    explicit: Option<&Path>,
    local: &Path,
    home: Option<&Path>,
) -> Option<PathBuf> {
    if let Some(path) = explicit {
        return Some(path.to_path_buf());
    }
    if local.is_file() {
        return Some(local.to_path_buf());
    }
    let home = home?;
    [home.join(".bean"), home.join(".config/bean")]
        .into_iter()
        .map(|dir| dir.join(DEFAULT_CONFIG_FILE))
        .find(|candidate| candidate.is_file())
}

/// Thư mục home: `HOME` trên Unix, `USERPROFILE` trên Windows (host mode D22.x).
fn home_dir() -> Option<PathBuf> {
    let key = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    std::env::var_os(key)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::*;

    #[test]
    fn explicit_config_precedes_all_candidates() {
        let temp = tempfile::tempdir().unwrap();
        let found = resolve_config_path(
            Some(Path::new("/duong/dan/tuy-chon.toml")),
            &temp.path().join(DEFAULT_CONFIG_FILE),
            Some(temp.path()),
        );
        assert_eq!(
            found.as_deref(),
            Some(Path::new("/duong/dan/tuy-chon.toml"))
        );
    }

    #[test]
    fn local_config_precedes_home_config() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().join("home");
        let global = home.join(".config/bean");
        std::fs::create_dir_all(&global).unwrap();
        std::fs::write(global.join(DEFAULT_CONFIG_FILE), "[data]\ndir='x'").unwrap();

        let local = temp.path().join("local");
        std::fs::create_dir_all(&local).unwrap();
        std::fs::write(local.join(DEFAULT_CONFIG_FILE), "[data]\ndir='y'").unwrap();

        let found = resolve_config_path(None, &local.join(DEFAULT_CONFIG_FILE), Some(&home));
        assert_eq!(
            found.as_deref(),
            Some(local.join(DEFAULT_CONFIG_FILE).as_path())
        );

        // Legacy home location still works when no local file exists.
        std::fs::remove_file(local.join(DEFAULT_CONFIG_FILE)).unwrap();
        let found = resolve_config_path(None, &local.join(DEFAULT_CONFIG_FILE), Some(&home));
        assert_eq!(
            found.as_deref(),
            Some(global.join(DEFAULT_CONFIG_FILE).as_path())
        );
        let canonical = home.join(".bean");
        std::fs::create_dir_all(&canonical).unwrap();
        let path = canonical.join(DEFAULT_CONFIG_FILE);
        std::fs::write(&path, "").unwrap();
        assert_eq!(
            resolve_config_path(None, &local.join(DEFAULT_CONFIG_FILE), Some(&home)),
            Some(path)
        );
    }

    #[test]
    fn no_config_candidates_returns_none() {
        let temp = tempfile::tempdir().unwrap();
        let found = resolve_config_path(
            None,
            &temp.path().join(DEFAULT_CONFIG_FILE),
            Some(temp.path()),
        );
        assert_eq!(found, None);
        // Không có HOME cũng vậy.
        let found = resolve_config_path(None, &temp.path().join(DEFAULT_CONFIG_FILE), None);
        assert_eq!(found, None);
    }
}
