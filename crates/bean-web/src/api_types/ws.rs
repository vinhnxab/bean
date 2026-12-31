use serde::{Deserialize, Serialize};
use ts_rs::TS;

// ---------------------------------------------------------------------------
// Workspace editor — đọc/ghi file workspace cho UI (đi qua path jail)
// ---------------------------------------------------------------------------

/// Danh sách file workspace cho file tree của editor.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct WorkspaceFileListResponse {
    /// Đường dẫn tương đối của file (dấu `/`, đã sort). Bỏ cây `.git/`.
    pub files: Vec<String>,
    /// `true` khi danh sách bị cắt ở trần server — tree không đầy đủ.
    pub truncated: bool,
}

/// Query đọc một file workspace.
#[derive(Debug, Clone, Deserialize, TS)]
#[ts(export)]
pub struct WorkspaceFileQuery {
    /// Đường dẫn tương đối trong workspace (ví dụ `src/main.rs`).
    pub path: String,
}

/// Nội dung một file workspace.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct WorkspaceFileResponse {
    /// Đường dẫn tương đối đã chuẩn hoá.
    pub path: String,
    /// Nội dung văn bản (UTF-8); file nhị phân bị từ chối ở tầng handler.
    pub content: String,
    /// `true` khi file dài hơn trần đọc — `content` chỉ là phần đầu.
    pub truncated: bool,
    /// Kích thước file trên đĩa (byte) — để UI nói "đang xem N KB".
    pub size: u64,
}

/// Request ghi file workspace từ editor.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct WorkspaceFileWriteRequest {
    /// Đường dẫn tương đối trong workspace.
    pub path: String,
    /// Nội dung văn bản mới (ghi đè toàn file).
    pub content: String,
}

/// Response sau khi ghi file workspace.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct WorkspaceFileWriteResponse {
    /// Đường dẫn đã ghi.
    pub path: String,
    /// Số byte đã ghi đĩa.
    pub size: u64,
}

/// Mức rủi ro wire.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum RiskDto {
    Safe,
    Confirm,
    Dangerous,
}

/// Quyết định xác nhận.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum DecisionDto {
    Allow,
    AllowInSession,
    /// (D32) "Luôn cho phép (project)" — lưu `project_tool_allows`, bền vững qua restart.
    AllowInProject,
    Deny,
}

/// Trạng thái sống của agent, ánh xạ từ `bean_types::AgentStatus`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AgentStatusDto {
    /// Rảnh.
    Idle,
    /// Đang chạy.
    Working,
    /// Đang chờ người dùng duyệt.
    AwaitingYou,
}

/// Quan hệ kiến trúc với Manager, ánh xạ từ `bean_types::AgentRelation`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AgentRelationDto {
    /// Manager điều phối.
    Manages,
    /// Review kiểu four-eyes, không tự duyệt.
    Reviews,
    /// Hàm kiểm soát độc lập: quan sát/kiểm chứng, nhận việc bằng đường thường (D43.6).
    Observes,
    /// Cảnh báo thẳng tới người quản trị, không qua Manager.
    AlertsDirectly,
}

/// Báo cáo chuẩn hoá `{status, summary, risks}` của một agent.
///
/// Đây là **báo cáo đã chuẩn hoá**, không phải dữ liệu thô: UI không có
/// đường nào để đọc log hay output tool của agent con.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct AgentReportDto {
    /// Tên role.
    pub role: String,
    /// Trạng thái sống.
    pub status: AgentStatusDto,
    /// Một dòng tóm tắt.
    pub summary: String,
    /// Rủi ro đang mở.
    pub risks: Vec<String>,
    /// Quan hệ với Manager để UI vẽ đúng hình học.
    pub relation: AgentRelationDto,
}

/// Danh sách agent đã được lọc theo RBAC của người gọi.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct AgentListResponse {
    /// Các agent mà vai trò của người gọi được phép thấy.
    pub agents: Vec<AgentReportDto>,
    /// Vai trò đã resolve của người gọi, để UI giải thích vì sao chỉ thấy phần này.
    pub viewer_role: String,
}

/// Run đang chạy trong snapshot.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct RunningInfo {
    pub session_id: i64,
    pub run_id: String,
    /// Role sở hữu run; `null` khi RBAC tắt.
    pub role: Option<String>,
    /// Kế hoạch bước mới nhất của run (D25); rỗng khi model chưa gọi `update_plan`.
    pub plan: Vec<PlanStepDto>,
}

/// Một bước kế hoạch (D25). Snapshot ghi đè toàn bộ — client thay danh sách cũ.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PlanStepDto {
    pub title: String,
    pub status: PlanStepStatusDto,
}

/// Trạng thái một bước kế hoạch (D25).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum PlanStepStatusDto {
    Pending,
    InProgress,
    Done,
}

impl PlanStepDto {
    /// Quy đổi từ kiểu lõi — một chỗ duy nhất để không lệch từ vựng serde.
    pub(crate) fn from_core(step: bean_types::PlanStep) -> Self {
        Self {
            title: step.title,
            status: match step.status {
                bean_types::PlanStepStatus::Pending => PlanStepStatusDto::Pending,
                bean_types::PlanStepStatus::InProgress => PlanStepStatusDto::InProgress,
                bean_types::PlanStepStatus::Done => PlanStepStatusDto::Done,
            },
        }
    }
}

/// Confirm đang chờ trong snapshot.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PendingConfirm {
    /// Server time when approval was requested.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub requested_at: Option<String>,
    pub confirm_id: String,
    pub session_id: i64,
    pub run_id: String,
    pub prompt: String,
    pub risk: RiskDto,
    pub allow_session_option: bool,
    /// (D32) Có được hiện nút "Luôn cho phép (project)" không.
    pub allow_project_option: bool,
    pub timeout_seconds: u32,
    /// Role của agent đang chờ duyệt; `null` khi RBAC tắt.
    pub role: Option<String>,
    /// (D50.1) Giải thích một dòng do model viết cho thẻ xác nhận, theo ngôn ngữ
    /// hệ thống. Chỉ để hiển thị; `null`/vắng khi model không viết.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub purpose: Option<String>,
}

/// Ảnh đính kèm `ClientMsg::Start` (gửi ảnh từ chat).
///
/// Client đã downscale về JPEG (cạnh dài ~1568px) và mã hoá base64; `sha256` do
/// client tính nhưng server **không tin** — server giải mã lại và tự tính lại hash
/// trước khi dựng [`bean_types::ImageBlock`] (audit cần tham chiếu đúng byte thật).
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct ImageDto {
    /// MIME — chỉ nhận `image/png` \| `image/jpeg` \| `image/webp`.
    pub media_type: String,
    /// Ảnh đã mã hoá base64 (chuỗi thuần, không có prefix `data:`).
    pub data: String,
}

/// Message client gửi lên WebSocket.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum ClientMsg {
    Start {
        session_id: i64,
        text: String,
        /// (M27) Lượt bắt nguồn từ nút mic push-to-talk — Router sẽ giới hạn Safe-only.
        #[serde(default)]
        voice: bool,
        /// Ảnh đính kèm tin nhắn (gửi ảnh từ chat); bỏ qua khi gửi thuần chữ.
        #[serde(default)]
        #[ts(optional)]
        image: Option<ImageDto>,
        /// (D30) Chạy lượt này ở plan mode: chặn tool ghi đến khi kế hoạch được
        /// duyệt qua `request_plan_approval`.
        #[serde(default)]
        plan_mode: bool,
    },
    Cancel {
        session_id: i64,
    },
    Confirm {
        confirm_id: String,
        decision: DecisionDto,
    },
    Ping,
}

/// Message server gửi qua WebSocket.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum ServerMsg {
    Sync {
        running: Vec<RunningInfo>,
        pending_confirms: Vec<PendingConfirm>,
    },
    Queued {
        session_id: i64,
        run_id: String,
        position: u32,
    },
    Text {
        session_id: i64,
        run_id: String,
        text: String,
    },
    TextDelta {
        session_id: i64,
        run_id: String,
        text: String,
        index: u32,
        reset: bool,
    },
    /// Văn bản suy luận (reasoning/thinking) đang chạy — chỉ hiển thị live,
    /// không nằm trong câu trả lời cuối.
    ReasoningDelta {
        session_id: i64,
        run_id: String,
        text: String,
        index: u32,
        reset: bool,
    },
    ToolStart {
        session_id: i64,
        run_id: String,
        id: String,
        tool: String,
        summary: String,
        args_preview: String,
    },
    ToolEnd {
        session_id: i64,
        run_id: String,
        id: String,
        ok: bool,
        output_preview: String,
    },
    /// (D25) Kế hoạch bước của lượt vừa được model cập nhật. Snapshot ghi đè —
    /// client thay toàn bộ danh sách bước của run.
    Plan {
        session_id: i64,
        run_id: String,
        steps: Vec<PlanStepDto>,
    },
    ConfirmRequest {
        /// Server time when approval was requested.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        requested_at: Option<String>,
        session_id: i64,
        run_id: String,
        confirm_id: String,
        prompt: String,
        risk: RiskDto,
        allow_session_option: bool,
        /// (D32) Có được hiện nút "Luôn cho phép (project)" không.
        allow_project_option: bool,
        timeout_seconds: u32,
        /// Role của agent đang chờ duyệt; `null` khi RBAC tắt.
        role: Option<String>,
        /// (D50.1) Giải thích một dòng do model viết cho thẻ xác nhận.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        purpose: Option<String>,
    },
    ConfirmResolved {
        confirm_id: String,
        outcome: String,
    },
    Final {
        session_id: i64,
        run_id: String,
        message_id: i64,
        /// (M27) Văn bản câu trả lời cuối — client dùng để gọi TTS khi lượt là voice.
        text: String,
    },
    /// (M27) Voice response: audio base64 encoded.
    VoiceResponse {
        session_id: i64,
        run_id: String,
        /// Audio base64 encoded.
        audio_base64: String,
        /// MIME type của audio (ví dụ `audio/mpeg`, `audio/wav`).
        mime: String,
    },
    Error {
        session_id: Option<i64>,
        run_id: Option<String>,
        code: String,
        message: String,
    },
    Notification {
        session_id: i64,
        message_id: i64,
    },
    Pong,
}
