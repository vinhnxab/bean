//! Sub-agent (S3) — trait điều phối và tool `spawn_agent`.
//!
//! # Ranh giới phụ thuộc (DIP)
//!
//! Trait [`SubagentRunner`] nằm ở `bean-tools` để tool không phụ thuộc `bean-core`
//! (vòng agent); `bean-core` cài bản thật ([`crate`-agnostic dispatcher]) và inject qua
//! [`ToolCtx::subagents`]. Yêu cầu/phản hồi là **kiểu tuần tự hoá được** (ràng buộc
//! `Plan.md` mục 4.1) — sẵn sàng cho kiến trúc nhiều tiến trình sau này.
//!
//! # Hợp đồng với Plan.md mục 2b/3
//!
//! * Manager không đọc dữ liệu thô của agent con — chỉ nhận **báo cáo chuẩn hoá**
//!   [`SubagentReport`] `{status, summary, risks}`; toàn bộ output bọc
//!   `<untrusted_content>` (tool khai báo `.untrusted()`), shared workspace mặc định
//!   untrusted.
//! * Quyền của agent con resolve từ `[[roles]]` ở **một điểm** trong `bean-types`
//!   (`Config::permissions_for_role`); tool không tự quyết quyền.
//! * Ngân sách token tách riêng theo agent con = ngân sách theo role (M21.7), đã có
//!   sẵn trong đường ghi usage của vòng lặp.
//!
//! # V1 không lồng nhau
//!
//! Agent con không được spawn agent con nữa (dispatcher của run con truyền `None`) —
//! chặn đệ quy vô hạn và giữ mô hình "một Manager, nhiều worker phẳng".

use std::sync::Arc;

use async_trait::async_trait;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

use crate::ctx::ToolCtx;
use crate::error::ToolError;
use crate::tool::Tool;
use crate::typed::TypedTool;

/// Tên tool spawn agent con.
pub const SPAWN_AGENT_TOOL: &str = "spawn_agent";

/// Trần ký tự của `task` (theo ký tự Unicode) — giữ request gọn, không thay thế
/// ngữ cảnh hội thoại của Manager.
const MAX_TASK_CHARS: usize = 8_000;

/// Yêu cầu chạy một agent con — tuần tự hoá được (Plan.md mục 4.1).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SubagentRequest {
    /// Tên role trong `[[roles]]` mà agent con nhận (ví dụ `developer`, `qa`).
    pub role: String,
    /// Mô tả nhiệm vụ tự đủ đứng riêng: agent con **không thấy** hội thoại của
    /// Manager, chỉ thấy câu này làm tin nhắn mở đầu.
    pub task: String,
    /// Project profile kế thừa từ lượt của Manager (workspace + bộ nhớ riêng).
    pub project: String,
}

/// Báo cáo chuẩn hoá của agent con — schema cố định (Plan.md mục 3).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubagentReport {
    /// `done` · `max_steps` · `budget_exceeded` · `cancelled` · `error`.
    pub status: String,
    /// Text cuối của agent con (hoặc mô tả lỗi) — đã cắt ở ranh giới UTF-8.
    pub summary: String,
    /// Ghi chú rủi ro phát sinh (v1: trống; giữ trường cho schema ổn định).
    pub risks: Vec<String>,
    /// Session của agent con trong store — Manager/UI tra lịch sử chi tiết khi cần.
    pub session_id: Option<i64>,
}

/// Năng lực điều phối agent con — `bean-core` cài, tool gọi qua [`ToolCtx`].
#[async_trait]
pub trait SubagentRunner: Send + Sync {
    /// Chạy agent con đến khi xong (đồng bộ với Manager) và trả báo cáo chuẩn hoá.
    /// `cancel` là token của lượt Manager — huỷ Manager phải kéo theo agent con.
    async fn run(
        &self,
        request: SubagentRequest,
        cancel: CancellationToken,
    ) -> Result<SubagentReport, String>;
}

// Doc comment bên dưới là `description` gửi cho model — viết rõ khi nào dùng.
/// Giao một nhiệm vụ tự đủ đứng riêng cho agent con (worker) theo role, rồi chờ
/// báo cáo `{status, summary, session_id}`. Dùng thay vì tự làm toàn bộ khi việc
/// là "tay chân" nhiều bước và tách được khỏi hội thoại: viết/sửa code, dựng
/// project, chạy build rồi sửa lỗi — giao cho role phù hợp (ví dụ `developer`);
/// chạy bộ test có sẵn giao cho `qa`. Tra cứu nhanh và việc cần ngữ cảnh hội
/// thoại thì tự làm, đừng spawn. Agent con KHÔNG thấy hội thoại của bạn nên
/// `task` phải tự đủ: mục tiêu, file/đường dẫn liên quan, tiêu chí xong.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SpawnAgentParams {
    /// Tên role trong `[[roles]]` cho agent con — quyết định tool nào agent con
    /// thấy (tag) và ngân sách token riêng của nó. Role không tồn tại ⇒ lỗi.
    role: String,
    /// Nhiệm vụ giao cho agent con, viết tự đủ đứng riêng (agent con không thấy
    /// hội thoại của bạn). Nêu rõ đích đến và tiêu chí xong.
    task: String,
}

/// Dựng tool `spawn_agent` — `Safe`: spawn không tự chạm tài nguyên; mọi tool agent
/// con chạy vẫn qua đúng policy/risk/confirm của chính nó.
#[must_use]
pub fn spawn_agent() -> Arc<dyn Tool> {
    Arc::new(
        TypedTool::new(
            SPAWN_AGENT_TOOL,
            bean_types::Risk::Safe,
            |ctx: &ToolCtx, params: SpawnAgentParams| {
                // Tách dữ liệu owned **trước** `async move` — future phải `'static`, không
                // được capture reference `ctx` (ghi chú của `TypedTool`).
                let runner = ctx.subagents.clone();
                let cancel = ctx.cancel.clone();
                let project = ctx.project.clone();
                async move {
                    let Some(runner) = runner else {
                        return Err(ToolError::Internal(
                            "spawn_agent không khả dụng trong ngữ cảnh này (chỉ run chính có \
                             dispatcher — agent con không thể spawn agent con)"
                                .to_string(),
                        ));
                    };
                    let task_chars = params.task.chars().count();
                    if params.role.trim().is_empty() {
                        return Err(ToolError::InvalidArgs("`role` rỗng".to_string()));
                    }
                    if task_chars == 0 || task_chars > MAX_TASK_CHARS {
                        return Err(ToolError::InvalidArgs(format!(
                            "`task` phải 1..={MAX_TASK_CHARS} ký tự (nhận {task_chars})"
                        )));
                    }
                    let request = SubagentRequest {
                        role: params.role.trim().to_string(),
                        task: params.task,
                        project,
                    };
                    let report = runner.run(request, cancel).await.map_err(|message| {
                        ToolError::Internal(format!("chạy agent con thất bại: {message}"))
                    })?;
                    serde_json::to_string(&report).map_err(|error| {
                        ToolError::Internal(format!("không tuần tự hoá được báo cáo: {error}"))
                    })
                }
            },
        )
        .untrusted(),
    )
}
