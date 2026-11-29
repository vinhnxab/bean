//! Hook pre/post tool use (`[[hooks]]`) — lệnh do người dùng cấu hình, chạy trên host.
//!
//! # Thiết kế (đã duyệt)
//!
//! * Hook là lệnh viết trong `bean.toml` — tin cậy **ngang cấu hình**, tự chạy không
//!   confirm kể cả với tool `Safe`; đổi lại mọi lần chạy đều ghi audit.
//! * Chống injection: dữ liệu call (tên tool, args JSON) truyền qua **stdin JSON**,
//!   không bao giờ qua argv.
//! * **Pre-hook** (exit 2 = chặn tool; mã khác 0/spawn lỗi/timeout = chỉ cảnh báo,
//!   tool vẫn chạy — fail-open). **Post-hook**: stdout nối vào tool result với nhãn
//!   `[hook]`, cắt ở 2.000 ký tự ranh giới UTF-8.
//! * cwd = workspace root của project; môi trường kế thừa tiến trình Bean.
//! * Matcher là regex tên tool; lỗi biên dịch ⇒ warn + bỏ qua entry (fail-open,
//!   kiểu skills loader), không làm hỏng khởi động.
//!
//! Hook chạy **nội tuyến** trong `run_tool_call` nên nhóm tool `Safe` song song vẫn
//! đúng — mỗi task tự spawn tiến trình hook của mình, runner bất biến (`Arc` bên
//! trong, `regex::Regex` là `Sync`).

use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use bean_types::config::{HookEntry, HookPhase};
use regex::Regex;
use serde::Serialize;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

/// Trần ký tự stdout post-hook nối vào tool result (cắt an toàn UTF-8).
const MAX_HOOK_OUTPUT_CHARS: usize = 2_000;
/// Trần ký tự stderr dùng làm lý do chặn/cảnh báo.
const MAX_HOOK_REASON_CHARS: usize = 500;

/// Dữ liệu truyền cho hook qua stdin — một JSON object duy nhất.
#[derive(Serialize)]
pub(crate) struct HookPayload<'a> {
    /// Tên tool bị gọi.
    pub tool: &'a str,
    /// Phiên hội thoại.
    pub session_id: i64,
    /// Project profile của lượt.
    pub project: &'a str,
    /// Tham số tool call. Hook là code tin cậy ngang cấu hình nên truyền nguyên bản.
    pub args: &'a serde_json::Value,
    /// Chỉ post-hook: tool chạy thành công không.
    pub ok: Option<bool>,
    /// Chỉ post-hook: output của tool **sau khi đã cắt** ở 20.000 ký tự.
    pub output: Option<&'a str>,
}

/// Kết quả **một hook** đã chạy — để ghi audit mỗi hook một entry.
#[derive(Debug, Clone)]
pub(crate) struct HookRun {
    /// Matcher hiển thị (`*` khi cấu hình rỗng = khớp mọi tool).
    pub matcher: String,
    /// `allow` (thoát 0) | `deny` (pre-hook thoát 2, chặn tool) | `warn` (mã khác,
    /// spawn lỗi, timeout — fail-open).
    pub decision: &'static str,
    /// stderr của hook / mô tả lỗi khi `warn`; lý do chặn khi `deny`.
    pub error: Option<String>,
}

/// Kết quả tổng hợp của một phase (pre hoặc post) trên **tất cả** hook khớp.
#[derive(Debug, Default)]
pub(crate) struct HookPhaseOutcome {
    /// Chỉ pre-hook: có hook nào yêu cầu chặn tool call.
    pub blocked: bool,
    /// Lý do chặn (stderr của hook chặn) — cho tool result.
    pub block_reason: String,
    /// Chỉ post-hook: stdout gộp của các hook khớp — nối vào tool result.
    pub stdout: String,
    /// Kết quả từng hook (theo thứ tự cấu hình).
    pub runs: Vec<HookRun>,
}

#[derive(Debug)]
struct CompiledHook {
    phase: HookPhase,
    /// `None` = khớp mọi tool (matcher rỗng trong cấu hình).
    matcher: Option<Regex>,
    matcher_display: String,
    command: String,
    timeout: Duration,
}

/// Runner biên dịch sẵn matcher từ cấu hình — dựng **một lần mỗi run**, dùng chung
/// giữa các task tool song song (bất biến, `Arc` bên trong).
#[derive(Debug, Clone, Default)]
pub(crate) struct HookRunner {
    entries: Arc<Vec<CompiledHook>>,
}

impl HookRunner {
    /// Biên dịch matcher từ cấu hình; entry matcher lỗi bị bỏ qua kèm cảnh báo.
    #[must_use]
    pub fn from_config(entries: &[HookEntry]) -> Self {
        let mut compiled = Vec::new();
        for entry in entries {
            let trimmed = entry.matcher.trim();
            let matcher = if trimmed.is_empty() {
                None
            } else {
                match Regex::new(trimmed) {
                    Ok(regex) => Some(regex),
                    Err(error) => {
                        tracing::warn!(
                            matcher = %entry.matcher,
                            %error,
                            "bỏ qua hook vì matcher không phải regex hợp lệ"
                        );
                        continue;
                    }
                }
            };
            // validate() đã chặn khoảng hợp lệ; kẹp lại là phòng hờ cho Config dựng tay.
            let seconds = entry
                .timeout_seconds
                .clamp(1, bean_types::config::MAX_HOOK_TIMEOUT_SECONDS);
            compiled.push(CompiledHook {
                phase: entry.phase,
                matcher,
                matcher_display: if trimmed.is_empty() {
                    "*".to_string()
                } else {
                    trimmed.to_string()
                },
                command: entry.command.clone(),
                timeout: Duration::from_secs(u64::from(seconds)),
            });
        }
        Self {
            entries: Arc::new(compiled),
        }
    }

    /// Không có hook nào ⇒ caller bỏ qua hoàn toàn, không sinh tiến trình.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Chạy mọi hook `pre` khớp tool; chặn khi **bất kỳ** hook nào thoát mã 2.
    pub(crate) async fn run_pre(&self, payload: &HookPayload<'_>, cwd: &Path) -> HookPhaseOutcome {
        self.run_phase(HookPhase::Pre, payload, cwd).await
    }

    /// Chạy mọi hook `post` khớp tool; stdout gộp lại để nối vào tool result.
    pub(crate) async fn run_post(&self, payload: &HookPayload<'_>, cwd: &Path) -> HookPhaseOutcome {
        self.run_phase(HookPhase::Post, payload, cwd).await
    }

    async fn run_phase(
        &self,
        phase: HookPhase,
        payload: &HookPayload<'_>,
        cwd: &Path,
    ) -> HookPhaseOutcome {
        let mut outcome = HookPhaseOutcome::default();
        for hook in self.entries.iter().filter(|hook| hook.phase == phase) {
            if let Some(matcher) = &hook.matcher
                && !matcher.is_match(payload.tool)
            {
                continue;
            }
            let result = spawn_hook(hook, payload, cwd).await;
            if result.decision == "deny" && !outcome.blocked {
                outcome.blocked = true;
                outcome.block_reason = result
                    .error
                    .clone()
                    .unwrap_or_else(|| "hook từ chối (thoát mã 2) không kèm lý do".to_string());
            }
            if phase == HookPhase::Post && !result.stdout.is_empty() {
                if outcome.stdout.is_empty() {
                    outcome.stdout = result.stdout;
                } else {
                    outcome.stdout.push('\n');
                    outcome.stdout.push_str(&result.stdout);
                }
            }
            outcome.runs.push(HookRun {
                matcher: hook.matcher_display.clone(),
                decision: result.decision,
                error: result.error,
            });
        }
        outcome
    }
}

/// Kết quả thô của một tiến trình hook.
struct SpawnedHook {
    decision: &'static str,
    error: Option<String>,
    stdout: String,
}

async fn spawn_hook(hook: &CompiledHook, payload: &HookPayload<'_>, cwd: &Path) -> SpawnedHook {
    // Hợp đồng stdin: pre-hook chỉ nhận {hook, tool, session_id, project, args};
    // post-hook **thêm** ok + output (đã cắt). Không nhét `null` cho trường không áp dụng.
    let mut body = serde_json::json!({
        "hook": match hook.phase {
            HookPhase::Pre => "pre",
            HookPhase::Post => "post",
        },
        "tool": payload.tool,
        "session_id": payload.session_id,
        "project": payload.project,
        "args": payload.args,
    });
    if let Some(ok) = payload.ok {
        body["ok"] = serde_json::json!(ok);
    }
    if let Some(output) = payload.output {
        body["output"] = serde_json::json!(output);
    }
    let body = body.to_string();

    let mut command = shell_command(&hook.command);
    command
        .current_dir(cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        // Timeout/huỷ giữa chừng phải giết hẳn tiến trình hook, không để lại tiến trình mồ côi.
        .kill_on_drop(true);

    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            tracing::warn!(
                command = %hook.command,
                %error,
                "hook không chạy được — bỏ qua (fail-open)"
            );
            return SpawnedHook {
                decision: "warn",
                error: Some(format!("hook không chạy được: {error}")),
                stdout: String::new(),
            };
        }
    };

    // Ghi stdin trong task riêng rồi drop để hook thấy EOF: payload có thể lớn hơn
    // bộ đệm pipe (output tool tới 20.000 ký tự) mà hook không nhất thiết đọc stdin —
    // ghi inline sẽ deadlock.
    if let Some(mut stdin) = child.stdin.take() {
        tokio::spawn(async move {
            let _ = stdin.write_all(body.as_bytes()).await;
            // `stdin` bị drop ở đây ⇒ đóng pipe, hook đọc tới EOF.
        });
    }

    // Timeout: drop future ⇒ drop `Child` ⇒ kill_on_drop giết tiến trình.
    let output = match tokio::time::timeout(hook.timeout, child.wait_with_output()).await {
        Ok(Ok(output)) => output,
        Ok(Err(error)) => {
            tracing::warn!(command = %hook.command, %error, "hook lỗi I/O — bỏ qua (fail-open)");
            return SpawnedHook {
                decision: "warn",
                error: Some(format!("hook lỗi I/O: {error}")),
                stdout: String::new(),
            };
        }
        Err(_) => {
            tracing::warn!(
                command = %hook.command,
                timeout_seconds = hook.timeout.as_secs(),
                "hook hết thời gian cho phép — bỏ qua (fail-open)"
            );
            return SpawnedHook {
                decision: "warn",
                error: Some(format!(
                    "hook hết thời gian cho phép ({} giây)",
                    hook.timeout.as_secs()
                )),
                stdout: String::new(),
            };
        }
    };

    let stderr = truncate_chars(
        &String::from_utf8_lossy(&output.stderr),
        MAX_HOOK_REASON_CHARS,
    );
    let stdout = truncate_chars(
        &String::from_utf8_lossy(&output.stdout),
        MAX_HOOK_OUTPUT_CHARS,
    );
    let exit = output.status.code();

    match exit {
        Some(0) => SpawnedHook {
            decision: "allow",
            error: None,
            stdout,
        },
        // Quy ước Claude Code: pre-hook thoát mã 2 = chặn hành động, stderr là lý do
        // hiển thị cho model. Post-hook không có ngữ nghĩa chặn ⇒ coi như cảnh báo.
        Some(2) if hook.phase == HookPhase::Pre => SpawnedHook {
            decision: "deny",
            error: Some(stderr),
            stdout: String::new(),
        },
        Some(code) => {
            tracing::warn!(
                command = %hook.command,
                exit = code,
                stderr = %stderr,
                "hook thoát mã khác 0 — chỉ cảnh báo, tool vẫn chạy"
            );
            SpawnedHook {
                decision: "warn",
                error: Some(format!("hook thoát mã {code}: {stderr}")),
                stdout,
            }
        }
        // Bị tín hiệu giết (không có exit code) — hành xử như warn.
        None => {
            tracing::warn!(command = %hook.command, "hook bị tín hiệu kết thúc — chỉ cảnh báo");
            SpawnedHook {
                decision: "warn",
                error: Some("hook bị tín hiệu kết thúc (không có exit code)".to_string()),
                stdout,
            }
        }
    }
}

/// `sh -c` (Unix) / `cmd /C` (Windows) — cùng quy ước host mode của sandbox (D22.x).
fn shell_command(command: &str) -> Command {
    #[cfg(unix)]
    {
        let mut cmd = Command::new("sh");
        cmd.arg("-c").arg(command);
        cmd
    }
    #[cfg(windows)]
    {
        let mut cmd = Command::new("cmd");
        cmd.arg("/C").arg(command);
        cmd
    }
}

/// Cắt theo **ký tự** tại ranh giới UTF-8 (không cắt theo byte tuỳ ý — mục 22.9).
fn truncate_chars(text: &str, max: usize) -> String {
    let total = text.chars().count();
    if total <= max {
        return text.to_string();
    }
    let mut result: String = text.chars().take(max).collect();
    result.push_str(&format!("[đã cắt {} ký tự]", total - max));
    result
}

/// Cắt stdout post-hook trước khi nối vào tool result (2.000 ký tự, UTF-8 an toàn).
pub(crate) fn truncate_hook_output(text: &str) -> String {
    truncate_chars(text, MAX_HOOK_OUTPUT_CHARS)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use serde_json::json;

    fn entry(phase: HookPhase, matcher: &str, command: &str) -> HookEntry {
        HookEntry {
            phase,
            matcher: matcher.to_string(),
            command: command.to_string(),
            timeout_seconds: 5,
        }
    }

    fn payload<'a>(tool: &'a str, args: &'a serde_json::Value) -> HookPayload<'a> {
        HookPayload {
            tool,
            session_id: 7,
            project: "default",
            args,
            ok: None,
            output: None,
        }
    }

    #[tokio::test]
    async fn pre_blocks_on_exit_2_with_stderr_reason() {
        let runner = HookRunner::from_config(&[entry(
            HookPhase::Pre,
            "",
            "echo 'không cho phép ghi file này' >&2; exit 2",
        )]);
        let args = json!({});
        let cwd = tempfile::tempdir().unwrap();
        let outcome = runner
            .run_pre(&payload("write_file", &args), cwd.path())
            .await;
        assert!(outcome.blocked);
        assert!(outcome.block_reason.contains("không cho phép ghi file này"));
        assert_eq!(outcome.runs.len(), 1);
        assert_eq!(outcome.runs[0].decision, "deny");
    }

    #[tokio::test]
    async fn pre_warns_on_other_nonzero_exit_and_fails_open() {
        let runner =
            HookRunner::from_config(&[entry(HookPhase::Pre, "", "echo 'cảnh báo' >&2; exit 1")]);
        let args = json!({});
        let cwd = tempfile::tempdir().unwrap();
        let outcome = runner
            .run_pre(&payload("write_file", &args), cwd.path())
            .await;
        assert!(!outcome.blocked);
        assert_eq!(outcome.runs[0].decision, "warn");
        assert!(
            outcome.runs[0]
                .error
                .as_deref()
                .unwrap_or("")
                .contains("cảnh báo")
        );
    }

    #[tokio::test]
    async fn pre_allow_on_exit_0() {
        let runner = HookRunner::from_config(&[entry(HookPhase::Pre, "", "exit 0")]);
        let args = json!({});
        let cwd = tempfile::tempdir().unwrap();
        let outcome = runner
            .run_pre(&payload("read_file", &args), cwd.path())
            .await;
        assert!(!outcome.blocked);
        assert_eq!(outcome.runs[0].decision, "allow");
        assert!(outcome.runs[0].error.is_none());
    }

    #[tokio::test]
    async fn pre_timeout_warns_and_does_not_block() {
        let mut late = entry(HookPhase::Pre, "", "sleep 5");
        late.timeout_seconds = 1;
        let runner = HookRunner::from_config(&[late]);
        let args = json!({});
        let cwd = tempfile::tempdir().unwrap();
        let outcome = runner.run_pre(&payload("probe", &args), cwd.path()).await;
        assert!(!outcome.blocked);
        assert_eq!(outcome.runs[0].decision, "warn");
        assert!(
            outcome.runs[0]
                .error
                .as_deref()
                .unwrap_or("")
                .contains("hết thời gian")
        );
    }

    #[tokio::test]
    async fn matcher_filters_by_tool_name() {
        let runner = HookRunner::from_config(&[entry(
            HookPhase::Pre,
            "write_file|edit_file",
            "echo 'đã chạy' > hook-ran.txt",
        )]);
        let args = json!({});
        let cwd = tempfile::tempdir().unwrap();
        // Tool không khớp matcher ⇒ hook không chạy, không có file.
        let outcome = runner
            .run_pre(&payload("read_file", &args), cwd.path())
            .await;
        assert!(outcome.runs.is_empty());
        assert!(!cwd.path().join("hook-ran.txt").exists());
        // Tool khớp ⇒ hook chạy trong cwd = workspace root.
        let outcome = runner
            .run_pre(&payload("edit_file", &args), cwd.path())
            .await;
        assert_eq!(outcome.runs.len(), 1);
        assert!(cwd.path().join("hook-ran.txt").exists());
    }

    #[tokio::test]
    async fn invalid_matcher_is_skipped_fail_open() {
        let runner = HookRunner::from_config(&[
            entry(HookPhase::Pre, "(không-đóng", "exit 2"),
            entry(HookPhase::Pre, "", "exit 0"),
        ]);
        assert!(!runner.is_empty());
        let args = json!({});
        let cwd = tempfile::tempdir().unwrap();
        let outcome = runner.run_pre(&payload("probe", &args), cwd.path()).await;
        // Entry regex lỗi bị bỏ qua; entry còn lại chạy bình thường.
        assert!(!outcome.blocked);
        assert_eq!(outcome.runs.len(), 1);
    }

    #[tokio::test]
    async fn stdin_payload_has_contract_fields() {
        let runner = HookRunner::from_config(&[entry(HookPhase::Pre, "", "cat > payload.json")]);
        let args = json!({"path": "a.md", "content": "nội dung"});
        let cwd = tempfile::tempdir().unwrap();
        runner
            .run_pre(&payload("write_file", &args), cwd.path())
            .await;
        let raw = std::fs::read_to_string(cwd.path().join("payload.json")).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(parsed["hook"], "pre");
        assert_eq!(parsed["tool"], "write_file");
        assert_eq!(parsed["session_id"], 7);
        assert_eq!(parsed["project"], "default");
        assert_eq!(parsed["args"]["path"], "a.md");
        assert!(parsed.get("ok").is_none());
        assert!(parsed.get("output").is_none());
    }

    #[tokio::test]
    async fn post_stdout_is_merged_and_payload_has_ok_output() {
        let runner = HookRunner::from_config(&[entry(
            HookPhase::Post,
            "probe",
            "cat > post.json && echo 'lint: ok'",
        )]);
        let args = json!({});
        let cwd = tempfile::tempdir().unwrap();
        let mut hook_payload = payload("probe", &args);
        hook_payload.ok = Some(true);
        hook_payload.output = Some("ok-probe");
        let outcome = runner.run_post(&hook_payload, cwd.path()).await;
        assert!(!outcome.blocked);
        assert_eq!(outcome.stdout.trim(), "lint: ok");
        let raw = std::fs::read_to_string(cwd.path().join("post.json")).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(parsed["hook"], "post");
        assert_eq!(parsed["ok"], true);
        assert_eq!(parsed["output"], "ok-probe");
    }

    #[tokio::test]
    async fn post_long_stdout_is_truncated_at_char_boundary() {
        let runner =
            HookRunner::from_config(&[entry(HookPhase::Post, "", "printf 'ệ%.0s' $(seq 1 3000)")]);
        let args = json!({});
        let cwd = tempfile::tempdir().unwrap();
        let outcome = runner.run_post(&payload("probe", &args), cwd.path()).await;
        let merged = truncate_hook_output(&outcome.stdout);
        // 'ệ' là ký tự 2 byte: cắt theo ký tự không được sinh chuỗi UTF-8 hỏng.
        let count = merged.chars().count();
        assert!(count <= MAX_HOOK_OUTPUT_CHARS + "[đã cắt 1000 ký tự]".len());
        assert!(merged.contains("[đã cắt"));
        assert!(std::str::from_utf8(merged.as_bytes()).is_ok());
    }

    #[test]
    fn empty_config_produces_empty_runner() {
        let runner = HookRunner::from_config(&[]);
        assert!(runner.is_empty());
    }
}
