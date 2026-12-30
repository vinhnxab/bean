//! Giao tiếp giữa vòng lặp agent và kênh nhập/xuất (CLI, web, Telegram).
//!
//! `RunIo` là trait do **Router** sở hữu (D1.2), agent loop gọi nó để đưa tin nhắn
//! ra, phát sự kiện tiến trình và yêu cầu xác nhận. Mỗi run có `RouterIo` riêng nên
//! subscriber rớt không làm thay đổi vòng đời run.

use std::time::Duration;

use bean_types::{PlanStep, Risk};
use tokio_util::sync::CancellationToken;

/// Quyết định của người dùng khi agent yêu cầu xác nhận.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// Cho phép thực hiện hành động lần này.
    Allow,
    /// Cho phép thực hiện trong toàn phiên (chỉ dùng được với tool `Confirm`, không phải
    /// `Dangerous` — agents.md mục 7.2).
    AllowInSession,
    /// Cho phép **bền vững** cho cả project (D32): tool `Confirm` được lưu DB
    /// `project_tool_allows`, các lượt sau — kể cả lượt khác, agent con, sau restart —
    /// không phải hỏi lại. Chỉ hiện cho tool `Confirm`; deny-list và `Dangerous` luôn
    /// hỏi lại (rào chắn giữ nguyên), run nền (scheduler) không được hưởng.
    AllowInProject,
    /// Từ chối hành động.
    Deny,
}

/// Một lời xin xác nhận từ vòng lặp tới [`RunIo::confirm`] (S5).
///
/// Gom tham số thành struct: thêm trường mới (như `role`) không phải sửa chữ ký của
/// trait cùng mọi impl — cùng lý do với `ConfirmRequest` phía Router.
pub struct ConfirmAsk<'a> {
    /// Id tool call đang xin duyệt (RouterIo tự sinh `confirm_id` riêng nên thường bỏ qua).
    pub id: &'a str,
    /// Tên tool bị chặn.
    pub tool: &'a str,
    /// Mức rủi ro của hành động.
    pub risk: Risk,
    /// Nội dung hành động hiển thị cho người duyệt.
    pub prompt: &'a str,
    /// Có được hiện tuỳ chọn "cho phép trong phiên" không.
    pub allow_in_session: bool,
    /// Có được hiện tuỳ chọn "Luôn cho phép (project)" không (D32). Điều kiện giống
    /// `allow_in_session` (chỉ tool `Confirm`, không khớp deny-list) — nhưng **không**
    /// bị untrusted vô hiệu: nếu bị thì dev lượt nào cũng đọc file → vẫn hỏi liên tục,
    /// tính năng vô dụng (quyết định thiết kế D32). Rào chắn deny-list/Dangerous giữ nguyên.
    pub allow_in_project: bool,
    /// Thời gian chờ (thường 300s).
    pub timeout: Duration,
    /// Role của run xin duyệt (`permissions.role`); `None` khi RBAC tắt. HUB dùng nó
    /// gắn thẻ duyệt về đúng agent con. Wrapper Io (ví dụ Io của agent con) có thể
    /// ghi đè bằng role khai báo của mình — với agent con, role luôn là tên
    /// `[[roles]]` hợp lệ nên được ghi đè kể cả khi RBAC tắt.
    pub role: Option<&'a str>,
    /// (D50.1) Giải thích một dòng do model viết cho thẻ xác nhận — đã tách khỏi args
    /// ở `run_tool_call`. `None` khi model không viết; chỉ để hiển thị, không phải rào chắn.
    pub purpose: Option<&'a str>,
}

/// Giao diện nhập/xuất của vòng lặp agent.
#[async_trait::async_trait]
pub trait RunIo: Send + Sync + 'static {
    /// Hiển thị văn bản cho người dùng (tin nhắn streaming, final answer...).
    fn on_text(&self, text: &str);

    /// Nhận một phần văn bản. `index` đếm lại từ 0 cho mỗi lượt gọi LLM; client dùng
    /// `index == 0` để thay snapshot cũ thay vì nối vào text của bước trước.
    fn on_text_delta(&self, delta: &str, _index: u32, _reset: bool) {
        self.on_text(delta);
    }

    /// Nhận một phần văn bản suy luận (reasoning/thinking) của model.
    ///
    /// Suy luận chỉ hiển thị live cho người dùng đợi bớt sốt ruột — không bao giờ
    /// nằm trong câu trả lời cuối. Mặc định no-op: kênh không có khung thinking
    /// (CLI, Telegram) không phải quan tâm; kênh web cài đè để phát sự kiện riêng.
    fn on_reasoning_delta(&self, _delta: &str, _index: u32, _reset: bool) {}

    /// Thông báo bắt đầu chạy tool.
    fn on_tool_start(&self, id: &str, tool: &str, risk: Risk, summary: &str, args: &str);

    /// Thông báo kết quả tool.
    fn on_tool_end(&self, id: &str, tool: &str, ok: bool, output: &str);

    /// Kế hoạch bước của lượt vừa được model cập nhật (D25, tool `update_plan`).
    ///
    /// Mặc định no-op: kênh không có khung hiển thị kế hoạch (CLI) không phải
    /// quan tâm; kênh web cài đè để phát `RunEvent::Plan`.
    fn on_plan(&self, _steps: &[PlanStep]) {}

    /// Yêu cầu xác nhận trước hành động (tham số gom trong [`ConfirmAsk`]).
    /// Trả về `None` nếu hết thời gian chờ, `Some(Decision)` nếu người dùng phản hồi.
    async fn confirm(&self, ask: ConfirmAsk<'_>) -> Option<Decision>;

    /// Actor đã trả lời confirm gần nhất; adapter thường trả `None`.
    fn decision_actor(&self) -> Option<String> {
        None
    }

    /// `true` khi run do scheduler gọi tự động, không có người xác nhận.
    ///
    /// Mặc định `false` để các adapter/run cũ giữ nguyên hành vi interactive.
    fn is_background(&self) -> bool {
        false
    }

    /// Tool Confirm/Dangerous được scheduler cho phép tự động hay không.
    fn background_tool_allowed(&self, _tool: &str) -> bool {
        false
    }

    /// Agent con theo `role` vừa bắt đầu chạy (S5). HUB dùng tín hiệu này để hiện
    /// node của agent con ở trạng thái `Working` — run của agent con không nằm trong
    /// hàng đợi của Router nên không thể suy ra từ danh sách run đang chạy.
    /// Mặc định no-op: Io không nối với Router (test, CLI thuần) không phải quan tâm.
    fn on_subagent_start(&self, _role: &str) {}

    /// Agent con theo `role` vừa kết thúc (mọi nhánh: xong, lỗi, huỷ). Được gọi qua
    /// guard `Drop` nên phải đồng bộ, không `async`.
    fn on_subagent_end(&self, _role: &str) {}

    /// Nhận `CancellationToken` để kiểm tra huỷ giữa chừng (adapter có thể ignore nếu
    /// không hỗ trợ huỷ — ví dụ web không huỷ khi đóng tab).
    fn cancel_token(&self) -> &CancellationToken;
}
