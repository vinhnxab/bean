//! Section `[agent]`, `[roles]`, `[projects]`, `[data]`.

use std::collections::{BTreeMap, BTreeSet};

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::router::AgentRelation;

use super::*;

/// `[agent]`.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct AgentConfig {
    /// Thư mục làm việc của agent (mọi thao tác file bị jail trong đây).
    pub workspace: PathBuf,
    /// Tên agent hiển thị trong prompt và log.
    pub agent_name: String,
    /// Trần số bước của một run (agents.md mục 6).
    pub max_steps: u32,
    /// Ngân sách token cho context gửi model (mục 8.2, 8.3).
    pub context_budget_tokens: u32,
    /// Múi giờ IANA dùng để parse cron và hiển thị phía server (mục 14, D5.8).
    pub timezone: String,
    /// Lớp kiểm tra thứ hai ở lõi, ngoài allowlist của từng kênh (mục 10).
    pub allowed_users: Vec<String>,
    /// Chạy song song các tool `Risk::Safe` liên tiếp trong cùng một lượt model
    /// (lộ trình chất lượng mục 5a). Tool `Confirm`/`Dangerous` vẫn tuần tự —
    /// mỗi xác nhận phải hiện riêng cho người dùng.
    pub parallel_safe_tools: bool,
    /// (D50.1) Ngôn ngữ hệ thống: model viết trường `purpose` của tool call theo
    /// ngôn ngữ này. `None` = tự theo ngôn ngữ model đang trả lời người dùng.
    /// Chỉ nhận `"vi"` | `"en"` — serde từ chối giá trị khác lúc parse.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<AgentLanguage>,
    /// Map `user_id` (`telegram:<id>`, `web:admin`, `cli:local`) → tên role (M21.3).
    ///
    /// User **không** có trong map này dùng role mặc định
    /// [`NO_ACCESS_ROLE`](crate::NO_ACCESS_ROLE) — deny-all, an toàn theo mặc định.
    ///
    /// RBAC chỉ **bật** khi map này khác rỗng; để trống thì mọi user trong `allowed_users`
    /// giữ hành vi cũ (thấy mọi tool) để không phá cài đặt một-người-dùng (D10.3).
    pub user_roles: BTreeMap<String, String>,
}

impl Default for AgentConfig {
    fn default() -> Self {
        Self {
            workspace: PathBuf::from("./workspace"),
            agent_name: "Bean".to_string(),
            max_steps: 25,
            context_budget_tokens: 100_000,
            timezone: "Asia/Ho_Chi_Minh".to_string(),
            allowed_users: vec!["web:admin".to_string(), "cli:local".to_string()],
            parallel_safe_tools: true,
            language: None,
            user_roles: BTreeMap::new(),
        }
    }
}

/// (D50.1) Ngôn ngữ hệ thống của Bean.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentLanguage {
    /// Tiếng Việt — ngôn ngữ mặc định của UI (mục 12.1).
    #[default]
    Vi,
    /// Tiếng Anh.
    En,
}

impl AgentLanguage {
    /// Tên ngôn ngữ bằng tiếng Anh, dùng trong system prompt (prompt viết tiếng Anh).
    #[must_use]
    pub fn prompt_name(self) -> &'static str {
        match self {
            Self::Vi => "Vietnamese",
            Self::En => "English",
        }
    }
}

/// Một role trong bảng `[[roles]]` (M21.2).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RoleConfig {
    /// Tên role, khớp giá trị trong `agent.user_roles`.
    pub name: String,
    /// Các tag mà role được cấp. Tag `"*"` nghĩa là **mọi** quyền.
    #[serde(default)]
    pub tool_tags: Vec<String>,
    /// Tag **cấm** cứng cho role này; config sai thì `validate()` báo lỗi (M21.6).
    ///
    /// Dùng cho nguyên tắc four-eyes: role `qa` khai báo
    /// `forbid_tags = ["dev-write"]` nên **không thể** lỡ tay cấp quyền ghi code cho role
    /// review — kiểm tra ở tầng code, không dựa vào model tự kiểm tra.
    #[serde(default)]
    pub forbid_tags: Vec<String>,
    /// **Danh sách trắng tag**: role này chỉ thấy tool mang ít nhất một tag trong đây.
    ///
    /// Mặc định **rỗng ⇒ không áp dụng** (mọi role đã cấp quyền đều thấy tool untagged) —
    /// nên thêm trường này không đổi hành vi của cấu hình cũ nào.
    ///
    /// Cơ chế này sinh ra ở M24 để **tách domain**: role `marketing` phải thấy
    /// `web_fetch`/`web_search` mà **không** thấy `write_file`/`run_shell`/tool `infra-*`.
    /// Không thể làm bằng `tool_tags` vì gắn tag vào một tool untagged sẽ *giấu nó khỏi mọi
    /// role khác* — hồi quy cho các cài đặt đang chạy (D15.1).
    #[serde(default)]
    pub allowed_tool_tags: Vec<String>,
    /// Ghi đè `agent.context_budget_tokens` cho riêng role này (M21.7).
    #[serde(default)]
    pub context_budget_tokens: Option<u32>,
    /// Ghi đè `security.daily_token_budget` cho riêng role này (M21.7).
    #[serde(default)]
    pub daily_token_budget: Option<u64>,
    /// Model chuyên trách cho role này (M40, D37): tên `[[llm.providers]]` hoặc
    /// `"default"` = `[llm]` ngầm định. `None` ⇒ dùng provider toàn cục như trước.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    /// Model chuyên trách cho role này (M40, D37). `None` ⇒ model mặc định của
    /// profile. Phải nằm trong `allowed_models` của profile — validate ở khởi động.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

impl RoleConfig {
    /// Tập tag đã chuẩn hoá (loại khoảng trắng thừa, bỏ tag rỗng).
    #[must_use]
    pub fn tag_set(&self) -> BTreeSet<String> {
        self.tool_tags
            .iter()
            .map(|tag| tag.trim().to_string())
            .filter(|tag| !tag.is_empty())
            .collect()
    }

    /// Tập `allowed_tool_tags` đã chuẩn hoá (danh sách trắng tách domain — M24).
    #[must_use]
    pub fn allowed_tag_set(&self) -> BTreeSet<String> {
        self.allowed_tool_tags
            .iter()
            .map(|tag| tag.trim().to_string())
            .filter(|tag| !tag.is_empty())
            .collect()
    }

    /// Quan hệ kiến trúc của role này với Manager, **suy ra từ tag được cấp**.
    ///
    /// # Vì sao suy ra từ tag chứ không khớp tên role
    ///
    /// Tên role (`developer`, `qa`, …) là lựa chọn của người cấu hình; cấu hình
    /// hoàn toàn hợp lệ có thể đặt tên khác (`dev`, `reviewer`). Nếu UI hardcode
    /// theo tên, một bản triển khai đổi tên sẽ **vẽ sai kiến trúc** mà không có
    /// ai báo lỗi — kiểu hỏng âm thầm nguy hiểm nhất.
    ///
    /// Tag thì ngược lại: nó là hợp đồng RBAC đã được kiểm ở tầng code
    /// (`validate_rbac`), và sửa đổi tên role không đổi được hành vi. Suy ra từ
    /// tag nên sơ đồ luôn mô tả đúng hệ thống đang chạy.
    ///
    /// Thứ tự ưu tiên có chủ đích:
    ///
    /// 1. `infra-scan` hoặc `direct-to-user` → [`AgentRelation::AlertsDirectly`].
    ///    `infra-scan` là kênh D14.11: cảnh báo mức cao đi thẳng tới người quản trị,
    ///    **không qua Manager**. `direct-to-user` (M42, D39.6) là tag kiến trúc chung:
    ///    role trực trật làm việc **qua người quản trị** (pháp lý, bảo mật) — cùng
    ///    hàng nét đứt trên sơ đồ. Kiểm trước vì vai trò trực trật thường *cũng* đọc
    ///    hạ tầng.
    /// 2. Có `test-run` nhưng **không** có tag ghi → [`AgentRelation::Reviews`].
    ///    Đây chính là định nghĩa four-eyes ở tầng dữ liệu: agent review được
    ///    đọc **và chạy được kiểm chứng** (test) nhưng không có quyền sửa, nên
    ///    nó không thể tự duyệt thứ nó đang review. `qa` rơi vào nhánh này vì
    ///    `validate_rbac` đã chặn việc nó giữ `dev-write`.
    ///
    ///    Đổi từ "dev-read/test-run" sang chỉ `test-run` (2026-12-19): role chỉ
    ///    đọc không chạy test (designer: `dev-read` + `memory-read` +
    ///    `infra-read`) là người làm việc, không phải người duyệt — xếp cùng
    ///    hàng review với qa khiến sơ đồ sai nghĩa. Đọc code không đủ để review
    ///    độc lập; phải chạy được kiểm chứng mới đủ tư cách four-eyes.
    /// 3. Chỉ đọc + có `infra-read` hoặc `billing-read` →
    ///    [`AgentRelation::Observes`] (D43.6): hàm kiểm soát độc lập — vận hành
    ///    production (`ops`), giám sát hệ thống (`monitor`), soi chi phí
    ///    (tài chính). Nhận việc từ Manager bằng đường thường, cùng hàng hiển
    ///    thị với `Reviews` nhưng không vẽ nét đôi duyệt việc.
    /// 4. Còn lại → [`AgentRelation::Manages`].
    ///
    /// [`AgentRelation`]: crate::router::AgentRelation
    #[must_use]
    pub fn relation(&self) -> AgentRelation {
        let tags = self.tag_set();
        if tags.contains(INFRA_SCAN_TAG) || tags.contains(DIRECT_TO_USER_TAG) {
            return AgentRelation::AlertsDirectly;
        }
        let can_write = tags.contains(DEV_WRITE_TAG);
        let verifies = tags.contains(TEST_RUN_TAG);
        if !can_write && verifies {
            return AgentRelation::Reviews;
        }
        let watches = tags.contains(INFRA_READ_TAG) || tags.contains(BILLING_TAG);
        if !can_write && watches {
            return AgentRelation::Observes;
        }
        AgentRelation::Manages
    }
}

/// Một project profile trong `[[projects]]` (M21.1).
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectConfig {
    /// Tên project (kebab-case), dùng làm khoá chọn project khi mở phiên.
    pub name: String,
    /// Workspace riêng của project; mọi thao tác file của project bị jail trong đây.
    pub workspace: PathBuf,
}

/// `[data]`.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct DataConfig {
    /// Nơi chứa `secrets.env`, audit log, `auth.toml`, cluster PG `pg/`.
    pub dir: PathBuf,
    /// M33: tên biến môi trường chứa PostgreSQL URL (ví dụ
    /// `postgresql://bean:<pw>@127.0.0.1:5434/bean`). Resolve theo thứ tự ưu tiên
    /// secret chuẩn: biến môi trường tiến trình > `secrets.env`. `serve`/`chat`/`mcp`
    /// dùng [`bean_memory::PostgresStore`] và **từ chối chạy** khi không đặt (M33:
    /// PostgreSQL là store duy nhất — fail-closed, không còn fallback).
    /// Mặc định `BEAN_PG_URL`; URL chứa mật khẩu nên chỉ nằm trong `secrets.env`.
    pub postgres_url_env: String,
}

impl Default for DataConfig {
    fn default() -> Self {
        Self {
            dir: PathBuf::from("~/.bean"),
            postgres_url_env: "BEAN_PG_URL".to_string(),
        }
    }
}
