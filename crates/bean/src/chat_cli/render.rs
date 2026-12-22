//! Event rendering — hiển thị RunEvent ra terminal.

use std::collections::BTreeSet;
use std::io::Write;

use bean_tools::strip_terminal_escapes;
use bean_types::{ConfirmOutcome, RunEvent, RunId};

use super::types::CliEventAction;

/// Trần ký tự hiển thị cho preview tham số tool trên CLI — lõi đã cắt 2.000 ký tự
/// cho model, nhưng terminal chỉ cần đủ nhận ra tool đang làm gì.
const ARGS_PREVIEW_LIMIT: usize = 160;

/// Ghi chú thay cho cặp tag `<untrusted_content>` khi **hiển thị** trên CLI: người
/// dùng vẫn thấy rõ đây là dữ liệu tool từ nguồn ngoài lõi (không phải lời của
/// Bean) nhưng không phải đọc XML thô. DB/giọng model giữ nguyên bản bọc — chỉ là
/// lớp view của CLI.
const UNTRUSTED_NOTE: &str = "— nội dung không tin cậy, do tool trả về từ nguồn ngoài lõi —";

pub(super) fn event_run_id(event: &RunEvent) -> &RunId {
    match event {
        RunEvent::Queued { run_id, .. }
        | RunEvent::Text { run_id, .. }
        | RunEvent::TextDelta { run_id, .. }
        | RunEvent::ReasoningDelta { run_id, .. }
        | RunEvent::ToolStart { run_id, .. }
        | RunEvent::ToolEnd { run_id, .. }
        | RunEvent::Plan { run_id, .. }
        | RunEvent::ConfirmRequest { run_id, .. }
        | RunEvent::ConfirmResolved { run_id, .. }
        | RunEvent::Final { run_id, .. }
        | RunEvent::VoiceResponse { run_id, .. }
        | RunEvent::Error { run_id, .. } => run_id,
    }
}

/// Cắt chuỗi hiển thị ở **ranh giới ký tự UTF-8** (mục 22.9 — cắt theo byte tuỳ ý
/// sẽ panic với tiếng Việt/emoji), thêm dấu `…` khi bị cắt.
fn clip_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let cut: String = text.chars().take(max).collect();
    format!("{cut}…")
}

#[must_use]
fn display_tool_preview(preview: &str) -> String {
    let trimmed = preview.trim();
    if trimmed.starts_with(bean_tools::untrusted::OPEN_TAG)
        && trimmed.ends_with(bean_tools::untrusted::CLOSE_TAG)
    {
        let inner = trimmed
            .strip_prefix(bean_tools::untrusted::OPEN_TAG)
            .and_then(|rest| rest.strip_suffix(bean_tools::untrusted::CLOSE_TAG))
            .unwrap_or("")
            .trim();
        return format!("{UNTRUSTED_NOTE}\n{inner}");
    }
    preview.to_string()
}

/// Render một sự kiện của run đang theo dõi ra `out`.
///
/// Nhận `&mut dyn Write` thay vì gọi `println!` trực tiếp để **test được trên buffer
/// thật** (S2) — không có cách nào assert "đã in ra terminal" mà không cần terminal thật.
pub(super) fn render_event(
    event: RunEvent,
    expected: &RunId,
    untrusted_tools: &BTreeSet<String>,
    out: &mut dyn Write,
) -> CliEventAction {
    if event_run_id(&event) != expected {
        return CliEventAction::Ignore;
    }
    match event {
        RunEvent::Queued { position, .. } => {
            let _ = writeln!(out, "[queued] vị trí {position}");
            CliEventAction::Ignore
        }
        RunEvent::Text { text, .. } => {
            let _ = write!(out, "{text}");
            CliEventAction::Ignore
        }
        RunEvent::TextDelta { .. } => CliEventAction::Ignore,
        RunEvent::ReasoningDelta { .. } => CliEventAction::Ignore,
        RunEvent::ToolStart {
            tool,
            summary,
            args_preview,
            ..
        } => {
            let head = if summary.is_empty() || summary == tool {
                format!("[tool] {tool}")
            } else {
                format!("[tool] {tool} — {summary}")
            };
            let args = args_preview.trim();
            if args.is_empty() {
                let _ = writeln!(out, "{head}");
            } else {
                let _ = writeln!(out, "{head} ({})", clip_chars(args, ARGS_PREVIEW_LIMIT));
            }
            CliEventAction::Ignore
        }
        RunEvent::ToolEnd {
            tool,
            ok,
            output_preview,
            ..
        } => {
            let preview = if untrusted_tools.contains(&tool) {
                strip_terminal_escapes(&output_preview)
            } else {
                output_preview
            };
            if ok {
                let _ = writeln!(out, "[tool] {tool}: OK");
                if !preview.is_empty() {
                    let _ = writeln!(out, "{}", display_tool_preview(&preview));
                }
            } else {
                let _ = writeln!(
                    out,
                    "[tool] {tool}: LỖI — {}",
                    display_tool_preview(&preview)
                );
            }
            CliEventAction::Ignore
        }
        RunEvent::ConfirmRequest {
            confirm_id,
            prompt,
            allow_session_option,
            allow_project_option,
            ..
        } => CliEventAction::Confirm {
            id: confirm_id.to_string(),
            prompt,
            allow_session: allow_session_option,
            allow_project: allow_project_option,
        },
        RunEvent::ConfirmResolved { outcome, .. } => {
            let text = match outcome {
                ConfirmOutcome::Allowed => "Đã cho phép",
                ConfirmOutcome::Denied => "Từ chối",
                ConfirmOutcome::Expired => "Hết hạn",
            };
            let _ = writeln!(out, "[xác nhận] {text}");
            CliEventAction::Ignore
        }
        RunEvent::Final { text, .. } => {
            if !text.is_empty() {
                let _ = writeln!(out, "{text}");
            }
            CliEventAction::Done
        }
        RunEvent::VoiceResponse { .. } => CliEventAction::Ignore,
        RunEvent::Plan { .. } => CliEventAction::Ignore,
        RunEvent::Error { code, message, .. } => {
            let _ = writeln!(std::io::stderr(), "lỗi agent ({code}): {message}");
            CliEventAction::Done
        }
    }
}

pub fn parse_decision(
    answer: &str,
    allow_session: bool,
    allow_project: bool,
) -> bean_core::Decision {
    match answer.trim().to_lowercase().as_str() {
        "y" | "yes" => bean_core::Decision::Allow,
        "s" | "session" | "allow-in-session" if allow_session => {
            bean_core::Decision::AllowInSession
        }
        "p" | "project" | "allow-in-project" if allow_project => {
            bean_core::Decision::AllowInProject
        }
        _ => bean_core::Decision::Deny,
    }
}
