//! Đường thực thi của một tool call: gọi tool qua registry, timeout/huỷ và chụp
//! checkpoint lượt.

use std::sync::Arc;
use std::time::Duration;

use bean_security::checkpoint::{CheckpointError, CheckpointStore, RunCheckpoint};
use bean_tools::{ToolCtx, ToolError, ToolOutput};
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;

use super::CANCELLED_MSG;

pub(super) async fn execute_tool(
    registry: &bean_tools::ToolRegistry,
    ctx: &ToolCtx,
    call: &bean_types::ToolCall,
) -> Result<ToolOutput, ToolError> {
    let tool = registry
        .get(&call.name)
        .ok_or_else(|| ToolError::NotFound(call.name.clone()))?;
    // (M26) `call_rich` mặc định gọi `call`, nên tool cũ không đổi hành vi.
    tool.call_rich(ctx, call.args.clone()).await
}

/// Kết quả thực thi một tool call đã qua timeout/huỷ.
pub(super) enum ExecOutcome {
    Done(Result<ToolOutput, ToolError>),
    Timeout,
    Cancelled,
}

/// Kết quả đã chuẩn hoá của một tool call: ok/output/ảnh và cờ bị huỷ.
pub(super) struct ExecResult {
    pub ok: bool,
    pub output: String,
    pub image: Option<bean_types::ImageBlock>,
    pub cancelled: bool,
}

/// Chạy tool, đua với huỷ (mục 6) và timeout (mục 22.10: ghi DB diễn ra SAU khi
/// select hoàn tất nên không bị cắt giữa lúc ghi).
///
/// (S3) Agent con là một vòng LLM nhiều bước — không thể gói trong trần 60s của một
/// tool thường, nên `spawn_agent` có trần riêng 20× tool timeout (vẫn bị đua với
/// huỷ của run Manager bên dưới).
pub(super) async fn run_with_timeout(
    registry: &bean_tools::ToolRegistry,
    ctx: &ToolCtx,
    call: &bean_types::ToolCall,
    timeout_seconds: u64,
    cancel: &CancellationToken,
) -> ExecResult {
    let timeout_secs = if call.name == bean_tools::SPAWN_AGENT_TOOL {
        timeout_seconds.saturating_mul(20).max(60)
    } else {
        timeout_seconds
    };
    let exec = timeout(
        Duration::from_secs(timeout_secs),
        execute_tool(registry, ctx, call),
    );
    let outcome = tokio::select! {
        biased;
        _ = cancel.cancelled() => ExecOutcome::Cancelled,
        r = exec => match r {
            Ok(inner) => ExecOutcome::Done(inner),
            Err(_) => ExecOutcome::Timeout,
        },
    };
    let (ok, output, image, cancelled) = match outcome {
        ExecOutcome::Done(Ok(ToolOutput::Image { caption, image })) => {
            (true, caption, Some(image), false)
        }
        ExecOutcome::Done(Ok(ToolOutput::Text(text))) => (true, text, None, false),
        ExecOutcome::Done(Err(e)) => (
            false,
            format!("Lỗi tool `{}`: {}", call.name, e),
            None,
            false,
        ),
        ExecOutcome::Timeout => (
            false,
            format!(
                "Tool `{}` hết thời gian cho phép ({} giây).",
                call.name, timeout_secs
            ),
            None,
            false,
        ),
        ExecOutcome::Cancelled => (false, CANCELLED_MSG.to_string(), None, true),
    };
    ExecResult {
        ok,
        output,
        image,
        cancelled,
    }
}

/// (D26) Chụp checkpoint workspace cho lượt — **một lần duy nhất**, trước tool có
/// rủi ro đầu tiên. Trả `Ok(None)` khi tính năng tắt hoặc lượt đã có checkpoint.
///
/// Không đua: tool `Confirm`/`Dangerous` luôn chạy trong đoạn tuần tự (mục 5a chỉ
/// ghép nhóm call `Safe`), nên “kiểm rồi chụp” giữa hai lượt gọi tool là an toàn.
pub(super) async fn ensure_run_checkpoint(
    checkpoints: Option<&Arc<CheckpointStore>>,
    state: &super::TurnState,
    workspace: &Arc<dyn bean_tools::WorkspaceFs>,
) -> Result<Option<Arc<RunCheckpoint>>, CheckpointError> {
    let Some(store) = checkpoints else {
        return Ok(None);
    };
    if state.checkpoint.lock().await.is_some() {
        return Ok(None);
    }
    let root = workspace.root().to_path_buf();
    store.capture(&root).await.map(Some)
}
