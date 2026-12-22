//! Types và constants cho CLI chat.

use std::collections::{BTreeSet, VecDeque};
use std::sync::Arc;

pub(super) const PROMPT: &str = "bạn> ";

/// Hàng đợi stdin cho chế độ pipe; confirm và lượt user dùng chung một nguồn.
pub(super) type SharedLines = Arc<tokio::sync::Mutex<VecDeque<String>>>;

pub(super) struct CliChannel {
    pub(super) piped: Option<SharedLines>,
    /// Tên các tool trả **nội dung ngoài lõi** (S2).
    ///
    /// Lấy từ chính khai báo `Tool::marks_untrusted()` (D9.1) nên không có danh sách tool
    /// riêng cho CLI — thêm tool mới tự động được lọc, không phải sửa hai nơi.
    pub(super) untrusted_tools: BTreeSet<String>,
}

impl CliChannel {
    pub(super) fn new(piped: Option<SharedLines>, untrusted_tools: BTreeSet<String>) -> Self {
        Self {
            piped,
            untrusted_tools,
        }
    }
}

pub(super) enum CliEventAction {
    Confirm {
        id: String,
        prompt: String,
        allow_session: bool,
        allow_project: bool,
    },
    Done,
    Ignore,
}
