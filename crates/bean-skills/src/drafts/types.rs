//! Types và constants cho skill draft system.

use serde::{Deserialize, Serialize};

pub(super) const DRAFT_METADATA_FILE: &str = "metadata.json";
pub(super) const DRAFT_STATE_FILE: &str = ".state.json";
pub(super) const MAX_REASON_CHARS: usize = 500;
pub(super) const MAX_METADATA_BYTES: usize = 250_000;

/// Draft tạo skill mới hay sửa một skill đã được nạp trong run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkillDraftKind {
    /// Đề xuất skill mới.
    New,
    /// Đề xuất sửa skill đã tồn tại.
    Update,
}

impl SkillDraftKind {
    /// Chuỗi ổn định cho REST.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::New => "new",
            Self::Update => "update",
        }
    }
}

/// Trạng thái quyết định của draft.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkillDraftStatus {
    /// Đang chờ người dùng duyệt.
    Pending,
    /// Đã kích hoạt.
    Approved,
    /// Người dùng đã bỏ.
    Rejected,
}

impl SkillDraftStatus {
    /// Chuỗi ổn định cho REST.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Approved => "approved",
            Self::Rejected => "rejected",
        }
    }
}

/// Dữ liệu core để tạo một draft.
///
/// Serialize/Deserialize để lưu đề xuất reflection ở **trạng thái chờ** trong state
/// của catalog (K16 phương án (b)): reflection chạy xong chỉ lưu candidate bền qua
/// restart, draft thực sự được tạo lúc thăng hạng ở đầu lượt kế tiếp.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewSkillDraft {
    /// Tên skill mới hoặc skill cần sửa.
    pub name: String,
    /// Kiểu đề xuất.
    pub kind: SkillDraftKind,
    /// Description được đề xuất cho skill mới hoặc bản sửa.
    pub description: String,
    /// Body markdown không gồm frontmatter.
    pub body: String,
    /// Lý do ngắn để người dùng quyết định.
    pub reason: String,
    /// Session tạo ra đề xuất.
    pub source_session_id: i64,
    /// Channel nhận thông báo.
    pub source_channel: String,
    /// Chat ID nhận thông báo.
    pub source_chat_id: String,
    /// Timestamp RFC3339 UTC.
    pub created_at: String,
}

/// Snapshot một draft để REST hiển thị.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillDraft {
    /// ID ngẫu nhiên.
    pub id: String,
    /// Tên skill.
    pub name: String,
    /// Loại đề xuất.
    pub kind: SkillDraftKind,
    /// Description được parse từ SKILL.md hợp lệ.
    pub description: String,
    /// Nội dung đầy đủ với skill mới, unified diff với skill sửa.
    pub content: String,
    /// Lý do reflection đưa ra.
    pub reason: String,
    /// Trạng thái hiện tại.
    pub status: SkillDraftStatus,
    /// Timestamp tạo.
    pub created_at: String,
    pub(crate) proposed_content: String,
    pub(crate) base_content: Option<String>,
    pub(crate) source_session_id: i64,
    pub(crate) source_channel: String,
    pub(crate) source_chat_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct DraftMetadata {
    pub(super) version: u8,
    pub(super) id: String,
    pub(super) name: String,
    pub(super) kind: SkillDraftKind,
    pub(super) reason: String,
    pub(super) created_at: String,
    pub(super) base_content: Option<String>,
    pub(super) source_session_id: i64,
    pub(super) source_channel: String,
    pub(super) source_chat_id: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct DraftState {
    pub(super) last_proposed_at: Option<String>,
    /// (K16 phương án (b)) Đề xuất reflection đang chờ lượt kế tiếp xác nhận không
    /// tiêu cực rồi mới thành draft. `#[serde(default)]` để state cũ (chỉ có
    /// `last_proposed_at`) vẫn đọc được — bền qua restart cùng file `.state.json`.
    pub(super) pending: Vec<NewSkillDraft>,
}

pub(super) struct DraftInner {
    pub(super) operation: std::sync::Mutex<()>,
    pub(super) state: std::sync::Mutex<DraftState>,
    pub(super) state_error: std::sync::Mutex<Option<String>>,
}

/// Kết quả duyệt/bỏ một draft.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillDraftDecision {
    /// ID vừa xử lý.
    pub id: String,
    /// Tên skill.
    pub name: String,
    /// Trạng thái mới.
    pub status: SkillDraftStatus,
}

/// Kiểm tra draft ID có định dạng hợp lệ (draft_ + 32 hex chars): chống path traversal/injection.
#[must_use]
pub fn is_valid_draft_id(value: &str) -> bool {
    value.starts_with("draft_")
        && value.len() == 38
        && value[6..].chars().all(|ch| ch.is_ascii_hexdigit())
}
