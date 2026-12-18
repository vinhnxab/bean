//! Nhóm tool git chỉ đọc (M45, D42) — `git_status`, `git_diff`.
//!
//! # Vì sao tách nhóm
//!
//! Xem trạng thái/diff của repo là việc developer làm liên tục, nhưng hiện agent
//! phải đi qua `run_shell` (Confirm/Dangerous tùy sandbox) cho từng lệnh — vừa chậm
//! vừa mòn xác nhận của người dùng. Hai tool này cấp đường chỉ đọc **luôn Safe**:
//! argv cố định (không shell, không nội suy), cwd ghim tại workspace root, không có
//! flag ghi. Mọi thao tác git **ghi** (commit, push, checkout) vẫn phải qua
//! `run_shell` và giữ nguyên chính sách duyệt.
//!
//! # An toàn
//!
//! * argv dựng từ hằng + tham số đã validate; dấu `--` chặn path bị nhầm là flag.
//! * Output git là **nội dung repo không tin cậy** ⇒ bọc `<untrusted_content>` và
//!   bật cờ `untrusted_seen` như `read_file`/`grep` (mục 15.4).
//! * Output cắt tại ranh giới ký tự UTF-8 (mục 22.9).

use std::process::Stdio;
use std::sync::Arc;

use schemars::JsonSchema;
use serde::Deserialize;

use bean_types::Risk;

use crate::ctx::ToolCtx;
use crate::error::ToolError;
use crate::tool::Tool;
use crate::typed::TypedTool;

/// Trần ký tự output mỗi tool (trước trần 20.000 của agent loop — cắt sớm kèm gợi ý
/// đọc tiếp hữu ích hơn để agent loop cắt mù).
const MAX_OUTPUT_CHARS: usize = 20_000;

/// Trần ký tự stderr đưa vào thông báo lỗi.
const MAX_STDERR_CHARS: usize = 500;

/// Chạy `git` với argv cố định trong workspace, trả stdout sau khi cắt.
///
/// # Errors
/// [`ToolError::Io`] khi git thất bại (điển hình exit 128: workspace không phải git
/// repository) hoặc `spawn_blocking` lỗi; stderr được cắt ngắn đưa vào message.
fn run_git(ws_root: &std::path::Path, args: &[&str]) -> Result<String, ToolError> {
    let output = std::process::Command::new("git")
        .args(args)
        .current_dir(ws_root)
        .stdin(Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output()
        .map_err(|err| ToolError::Io(format!("không chạy được git: {err}")))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stderr = crate::text::truncate_chars(&stderr, MAX_STDERR_CHARS)
            .map_or_else(|| stderr.to_string(), |(kept, _)| kept.to_string());
        return Err(ToolError::Io(format!(
            "git {} thất bại: {stderr}. Workspace có phải git repository không?",
            args.first().copied().unwrap_or("")
        )));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Cắt output ở ranh giới ký tự, vượt trần thì kèm gợi ý đọc tiếp.
fn bound_output(text: String, hint: &str) -> String {
    match crate::text::truncate_chars(&text, MAX_OUTPUT_CHARS) {
        Some((kept, cut)) => format!("{kept}\n[đã cắt {cut} ký tự — {hint}]"),
        None => text,
    }
}

/// Tool xem trạng thái git (Safe).
///
/// **RBAC (M21.6):** yêu cầu tag `dev-read` — quyền quan sát dự án, không phải quyền
/// hành động. Output bọc untrusted: nội dung repo có thể chứa prompt injection.
///
/// **M45 (D42):** đường chỉ đọc thay cho `run_shell` cho từng lệnh `git status`.
pub fn git_status() -> Arc<dyn Tool> {
    Arc::new(
        TypedTool::new(
            "git_status",
            Risk::Safe,
            |ctx: &ToolCtx, _p: GitStatusParams| {
                let root = ctx.workspace.root().to_path_buf();
                async move {
                    let root2 = root.clone();
                    let text = tokio::task::spawn_blocking(move || {
                        run_git(&root2, &["status", "--porcelain=v1", "-b"])
                    })
                    .await
                    .map_err(|err| ToolError::Internal(err.to_string()))??;
                    Ok(bound_output(
                        text,
                        "dùng git_diff với `path` cụ thể để xem từng file",
                    ))
                }
            },
        )
        .requires_tags(["dev-read"])
        .untrusted(),
    )
}

/// Tham số của `git_status` — không có tham số nào.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
/// Xem trạng thái git của workspace: nhánh hiện tại và danh sách file đã sửa/staged
/// (dạng porcelain ngắn gọn). Chỉ đọc, không đổi gì. Muốn xem nội dung thay đổi:
/// dùng `git_diff`.
pub struct GitStatusParams {}

/// Tool xem diff git (Safe).
///
/// **RBAC (M21.6):** yêu cầu tag `dev-read` — xem [`git_status`]. Output bọc untrusted.
///
/// **M45 (D42):** chỉ đọc — không có flag ghi; `path` đã validate qua path jail và
/// được chặn bởi dấu `--` để không thể biến thành flag của git.
pub fn git_diff() -> Arc<dyn Tool> {
    Arc::new(
        TypedTool::new("git_diff", Risk::Safe, |ctx: &ToolCtx, p: GitDiffParams| {
            let ws = ctx.workspace.clone();
            let staged = p.staged;
            let path = p.path.clone();
            async move {
                // Dựng argv sở hữu (String) trước, chuyển sang &str ngay trước khi
                // spawn — tránh borrow &str lạc đề qua các bước validate.
                let mut argv: Vec<String> = vec!["diff".to_string()];
                if staged {
                    argv.push("--cached".to_string());
                }
                if let Some(rel) = path.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                    if rel.starts_with('-') {
                        return Err(ToolError::InvalidArgs(
                            "`path` không được bắt đầu bằng `-`".to_string(),
                        ));
                    }
                    // Path jail: chặn tuyệt đối, `..`, symlink thoát workspace (mục 15.1).
                    ws.resolve(rel)?;
                    // Dấu `--` chặn path bị git diễn giải thành flag.
                    argv.push("--".to_string());
                    argv.push(rel.to_string());
                }
                let root = ws.root().to_path_buf();
                // `spawn_blocking` đòi 'static: move `argv` vào closure rồi mới mượn.
                let text = tokio::task::spawn_blocking(move || {
                    let refs: Vec<&str> = argv.iter().map(String::as_str).collect();
                    run_git(&root, &refs)
                })
                .await
                .map_err(|err| ToolError::Internal(err.to_string()))??;
                Ok(bound_output(
                    text,
                    "gọi lại với `path` cụ thể để xem từng file",
                ))
            }
        })
        .requires_tags(["dev-read"])
        .untrusted(),
    )
}

/// Tham số của `git_diff`.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
/// Xem thay đổi chưa commit của workspace dưới dạng unified diff của git. Chỉ đọc.
pub struct GitDiffParams {
    /// `true` = diff vùng staged (index so với HEAD); `false` = working tree so với index (mặc định).
    #[serde(default)]
    pub staged: bool,
    /// Giới hạn diff vào file/thư mục này (tương đối với workspace); bỏ trống = toàn bộ.
    #[serde(default)]
    pub path: Option<String>,
}
