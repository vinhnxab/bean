//! Công cụ hàng đợi bài đăng mạng xã hội (M37 Phase 3).
//!
//! - `social_posts_list` (Safe, tag `marketing-read`): liệt kê toàn bộ bài trong hàng đợi.
//! - `social_post_schedule` (Confirm, tag `marketing-draft`): tạo bài mới ở trạng thái draft.

use std::borrow::Cow;
use std::sync::Arc;

use bean_memory::{NewSocialPost, canonical_utc};
use bean_tools::{Tool, ToolAccess, ToolCtx, ToolError};
use bean_types::rbac::{MARKETING_DRAFT_TAG, MARKETING_READ_TAG};
use bean_types::{Risk, ToolSpec};
use schemars::JsonSchema;
use serde::Deserialize;

const MAX_TEXT_CHARS: usize = 2_000;
const MAX_TITLE_CHARS: usize = 200;
const MAX_FILE_PATH_CHARS: usize = 300;

/// (D52.1) Kiểm tra đường dẫn media tương đối workspace do agent/UI cung cấp:
/// tương đối, không `..`, không ký tự điều khiển. Trả về bản đã trim.
fn validate_media_path(raw: &str) -> Result<String, ToolError> {
    let path = raw.trim();
    if path.is_empty() {
        return Err(ToolError::InvalidArgs("file_path không được rỗng".into()));
    }
    if path.chars().count() > MAX_FILE_PATH_CHARS {
        return Err(ToolError::InvalidArgs(format!(
            "file_path dài quá {MAX_FILE_PATH_CHARS} ký tự"
        )));
    }
    if path.starts_with('/') || std::path::Path::new(path).is_absolute() {
        return Err(ToolError::InvalidArgs(
            "file_path phải là đường dẫn tương đối trong workspace".into(),
        ));
    }
    if path.split('/').any(|part| part == "..") {
        return Err(ToolError::InvalidArgs(
            "file_path không được chứa `..`".into(),
        ));
    }
    if path.chars().any(char::is_control) {
        return Err(ToolError::InvalidArgs(
            "file_path chứa ký tự điều khiển".into(),
        ));
    }
    Ok(path.to_string())
}

// ─────────────────────────────────────────────────────────────────────────────
// social_posts_list (Safe)
// ─────────────────────────────────────────────────────────────────────────────

/// Tham số của `social_posts_list` — không có gì cả.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SocialPostsListParams {}

/// Dựng tool `social_posts_list`.
#[must_use]
pub fn social_posts_list(store: Arc<dyn bean_memory::Store>) -> Arc<dyn Tool> {
    let spec = ToolSpec::new(
        "social_posts_list",
        "Liệt kê các bài đăng mạng xã hội đã lên lịch (draft/queued/published/failed) \
         kèm thời gian đăng dự kiến và trạng thái. Dùng để theo dõi hàng đợi trước \
         khi duyệt qua `social_post_approve` trên UI Marketing.",
        serde_json::json!({
            "type": "object",
            "properties": {},
            "required": [],
            "additionalProperties": false
        }),
    );
    Arc::new(SocialPostsListTool { store, spec })
}

struct SocialPostsListTool {
    store: Arc<dyn bean_memory::Store>,
    spec: ToolSpec,
}

#[async_trait::async_trait]
impl Tool for SocialPostsListTool {
    fn spec(&self) -> ToolSpec {
        self.spec.clone()
    }

    fn risk(&self, _args: &serde_json::Value) -> Risk {
        Risk::Safe
    }

    /// (M37) Chỉ role giữ tag `marketing-read` mới thấy/gọi tool này.
    fn access(&self) -> ToolAccess<'_> {
        ToolAccess {
            required_tags: Cow::Borrowed(&[MARKETING_READ_TAG]),
            ..ToolAccess::default()
        }
    }

    /// Dữ liệu nội bộ (admin nhập qua UI) — không bọc `<untrusted_content>`.
    fn marks_untrusted(&self) -> bool {
        false
    }

    async fn call(&self, _ctx: &ToolCtx, args: serde_json::Value) -> Result<String, ToolError> {
        let _: SocialPostsListParams =
            bean_tools::typed::deserialize_params(args, &self.spec.parameters)
                .map_err(|err| ToolError::InvalidArgs(err.to_string()))?;
        let posts = self
            .store
            .list_social_posts()
            .await
            .map_err(|err| ToolError::Internal(err.to_string()))?;
        if posts.is_empty() {
            return Ok("Hàng đợi đăng bài đang trống.".to_string());
        }
        let mut lines = Vec::with_capacity(posts.len() + 1);
        lines.push(format!("Hàng đợi đăng bài ({} bài):", posts.len()));
        for post in posts {
            lines.push(format!(
                "- [id={}] {} status={} scheduled={} account={}",
                post.id,
                post.title,
                post.status.as_str(),
                post.scheduled_at,
                post.account_id
            ));
        }
        Ok(lines.join("\n"))
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// social_post_schedule (Confirm)
// ─────────────────────────────────────────────────────────────────────────────

/// Tham số của `social_post_schedule`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SocialPostScheduleParams {
    /// ID tài khoản mạng xã hội (lấy từ `social_accounts_list`).
    pub account_id: i64,
    /// Nội dung bài đăng.
    pub text: String,
    /// Tiêu đề tuỳ chọn (hiển thị trong UI, không gửi đến nền tảng trừ khi preset hỗ trợ).
    #[serde(default)]
    pub title: Option<String>,
    /// Thời gian đăng dự kiến, định dạng RFC3339 UTC (ví dụ "2026-12-15T09:00:00Z").
    /// Nếu ở quá khứ, bài sẽ được đăng ngay khi worker ticks lần tiếp theo.
    pub scheduled_at: String,
    /// (D52.1) Đường dẫn media tương đối workspace — bắt buộc với nền tảng chỉ nhận
    /// video (TikTok); bỏ trống để đăng text thuần.
    #[serde(default)]
    pub file_path: Option<String>,
}

/// Dựng tool `social_post_schedule`.
#[must_use]
pub fn social_post_schedule(store: Arc<dyn bean_memory::Store>) -> Arc<dyn Tool> {
    let spec = ToolSpec::new(
        "social_post_schedule",
        "Tạo bài đăng mạng xã hội mới và thêm vào hàng đợi. Bài bắt đầu ở trạng thái \
         `draft`, chỉ được đăng thật sau khi admin duyệt qua UI (nút Duyệt) và worker \
         hết hạn phát đến. Không tự động đăng, không auto-retry khi thất bại.",
        serde_json::json!({
            "type": "object",
            "properties": {
                "account_id": {
                    "type": "integer",
                    "description": "ID tài khoản mạng xã hội (lấy từ social_accounts_list)."
                },
                "text": {
                    "type": "string",
                    "description": "Nội dung bài đăng (tối đa 2000 ký tự)."
                },
                "title": {
                    "type": "string",
                    "description": "Tiêu đề tuỳ chọn, hiển thị trong UI hàng đợi.",
                    "maxLength": 200
                },
                "scheduled_at": {
                    "type": "string",
                    "description": "Thời gian đăng dự kiến, RFC3339 UTC (ví dụ 2026-12-15T09:00:00Z)."
                },
                "file_path": {
                    "type": "string",
                    "description": "Đường dẫn video/ảnh tương đối workspace (bắt buộc với TikTok)."
                }
            },
            "required": ["account_id", "text", "scheduled_at"],
            "additionalProperties": false
        }),
    );
    Arc::new(SocialPostScheduleTool { store, spec })
}

struct SocialPostScheduleTool {
    store: Arc<dyn bean_memory::Store>,
    spec: ToolSpec,
}

#[async_trait::async_trait]
impl Tool for SocialPostScheduleTool {
    fn spec(&self) -> ToolSpec {
        self.spec.clone()
    }

    fn risk(&self, _args: &serde_json::Value) -> Risk {
        Risk::Confirm
    }

    /// (M37) Chỉ role giữ tag `marketing-draft` mới thấy/gọi tool này.
    fn access(&self) -> ToolAccess<'_> {
        ToolAccess {
            required_tags: Cow::Borrowed(&[MARKETING_DRAFT_TAG]),
            ..ToolAccess::default()
        }
    }

    /// Bản nháp là nội dung do agent tự soạn — không bọc `<untrusted_content>`.
    fn marks_untrusted(&self) -> bool {
        false
    }

    async fn call(&self, ctx: &ToolCtx, args: serde_json::Value) -> Result<String, ToolError> {
        let params: SocialPostScheduleParams =
            bean_tools::typed::deserialize_params(args, &self.spec.parameters)
                .map_err(|err| ToolError::InvalidArgs(err.to_string()))?;

        if params.text.trim().is_empty() {
            return Err(ToolError::InvalidArgs("text không được rỗng".into()));
        }
        if params.text.chars().count() > MAX_TEXT_CHARS {
            return Err(ToolError::InvalidArgs(format!(
                "text dài quá {MAX_TEXT_CHARS} ký tự"
            )));
        }
        if let Some(title) = &params.title
            && title.chars().count() > MAX_TITLE_CHARS
        {
            return Err(ToolError::InvalidArgs(format!(
                "title dài quá {MAX_TITLE_CHARS} ký tự"
            )));
        }
        // Validate scheduled_at là RFC3339 UTC hợp lệ.
        let _ = canonical_utc(&params.scheduled_at)
            .map_err(|e| ToolError::InvalidArgs(format!("scheduled_at không hợp lệ: {e}")))?;
        let file_path = match &params.file_path {
            Some(raw) => Some(validate_media_path(raw)?),
            None => None,
        };

        // Lấy chat_id của phiên để worker sau này biết gửi thông báo đăng thành
        // công/thất bại về đúng kênh (Router::notify, mục 10 AGENTS.md).
        let (session_id, chat_id) = match self.store.session_info(ctx.session).await {
            Ok(Some(info)) => (Some(info.id.get()), Some(info.chat_id)),
            Ok(None) | Err(_) => (None, None),
        };

        let new_post = NewSocialPost {
            account_id: params.account_id,
            text: params.text.trim().to_string(),
            title: params.title.clone().unwrap_or_default(),
            scheduled_at: params.scheduled_at.clone(),
            file_path: file_path.unwrap_or_default(),
            tiktok_options: serde_json::json!({}),
            session_id,
            chat_id,
        };
        let post = self
            .store
            .create_social_post(&new_post)
            .await
            .map_err(|err| ToolError::Internal(err.to_string()))?;
        Ok(format!(
            "Đã tạo bài đăng [id={}] ở trạng thái draft, lên lịch vào {}. \
             Hãy nhờ admin duyệt qua UI Marketing (tab Hàng đợi) trước khi đăng thật.",
            post.id, post.scheduled_at
        ))
    }
}
