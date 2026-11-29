//! Đường thực thi của một tool call: gọi tool qua registry và chụp checkpoint lượt.

use std::sync::Arc;

use bean_security::checkpoint::{CheckpointError, CheckpointStore, RunCheckpoint};
use bean_tools::{ToolCtx, ToolError, ToolOutput};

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
