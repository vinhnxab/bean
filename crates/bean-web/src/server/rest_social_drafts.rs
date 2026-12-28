//! Handler REST: bản nháp marketing do agent lưu trong workspace (M24).
//!
//! # Vì sao endpoint này tồn tại
//!
//! Tool `marketing_draft` ghi file `drafts/<name>.md` trong workspace — đường
//! "nháp ghi file" tách biệt hoàn toàn với hàng đợi đăng (`social_posts`, DB).
//! Trước M48 nháp chỉ tồn tại trên đĩa: người dùng mở trang Marketing không
//! thấy gì, phải hỏi agent. Endpoint này đọc nháp trực tiếp từ workspace để UI
//! hiển thị tự động; việc đưa vào hàng đợi vẫn là hành động của người dùng
//! (tạo post draft → duyệt) — nháp không bao giờ tự đăng.
//!
//! # Ranh giới bảo mật
//!
//! Chỉ **đọc**, mọi I/O qua [`bean_tools::WorkspaceFs`] (path jail `cap-std`,
//! mục 15.1). Tên nháp bị chặn theo cùng ràng buộc khi tool tạo ra nó
//! (chữ/số ASCII, `-`, `_`) nên không có đường `..` hay `/` nào đi qua được —
//! tên lạ trả 404 thay vì 422 để không lộ cấu trúc thư mục.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum_extra::extract::cookie::CookieJar;

use crate::api_types::{
    SocialDraftContentResponse, SocialDraftsListResponse, SocialWorkspaceDraftDto,
};

use super::{ApiFailure, ApiResult, WebState, require_user};

/// Trần byte khi đọc một bản nháp — trần ghi của `marketing_draft` là 20.000
/// ký tự; chừa dư cho nháp sửa tay qua editor. Vượt bị cắt kèm cờ `truncated`.
const MAX_DRAFT_BYTES: u64 = 64 * 1024;

/// Tên nháp hợp lệ: khớp `validate_title` của `marketing_draft` — chữ/số ASCII,
/// `-`, `_`, tối đa 80 byte. Mọi ký tự khác (kể cả `/`, `..`, Unicode) từ chối.
fn valid_draft_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 80
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Map [`bean_tools::ToolError`] sang lỗi HTTP ổn định — cùng quy ước editor
/// workspace (`rest_workspace::file_error`).
fn draft_error(error: bean_tools::ToolError) -> ApiFailure {
    match error {
        bean_tools::ToolError::NotFound(path) => ApiFailure::new(
            StatusCode::NOT_FOUND,
            "file_not_found",
            format!("không tìm thấy `{path}`"),
        ),
        bean_tools::ToolError::NotInWorkspace(path) => ApiFailure::new(
            StatusCode::FORBIDDEN,
            "not_in_workspace",
            format!("`{path}` nằm ngoài workspace"),
        ),
        bean_tools::ToolError::InvalidData(path) => ApiFailure::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "binary_file",
            format!("`{path}` không phải văn bản UTF-8"),
        ),
        _ => ApiFailure::internal(),
    }
}

/// `GET /api/social/drafts` — danh sách nháp `drafts/*.md` trong workspace.
///
/// Thư mục `drafts/` chưa tồn tại (agent chưa lưu nháp nào) là trạng thái
/// bình thường → trả danh sách rỗng, không phải lỗi.
pub(super) async fn list_social_drafts(
    State(state): State<WebState>,
    jar: CookieJar,
) -> ApiResult<Json<SocialDraftsListResponse>> {
    let _ = require_user(&state, &jar).await?;
    let workspace = state.workspace.as_ref().ok_or_else(ApiFailure::internal)?;
    let entries = tokio::task::spawn_blocking({
        let workspace = workspace.clone();
        move || workspace.list_dir("drafts")
    })
    .await
    .map_err(|_| ApiFailure::internal())?
    .or_else(|error| match error {
        bean_tools::ToolError::NotFound(_) => Ok(Vec::new()),
        other => Err(other),
    })
    .map_err(draft_error)?;
    let mut drafts: Vec<SocialWorkspaceDraftDto> = entries
        .into_iter()
        .filter(|entry| !entry.is_dir && entry.name.ends_with(".md"))
        .map(|entry| SocialWorkspaceDraftDto {
            name: entry.name.trim_end_matches(".md").to_string(),
            size_bytes: entry.size,
        })
        .collect();
    drafts.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(Json(SocialDraftsListResponse { drafts }))
}

/// `GET /api/social/drafts/:name` — nội dung văn bản của một bản nháp.
pub(super) async fn get_social_draft(
    State(state): State<WebState>,
    jar: CookieJar,
    Path(name): Path<String>,
) -> ApiResult<Json<SocialDraftContentResponse>> {
    let _ = require_user(&state, &jar).await?;
    if !valid_draft_name(&name) {
        return Err(ApiFailure::not_found());
    }
    let workspace = state.workspace.as_ref().ok_or_else(ApiFailure::internal)?;
    // Đọc dư 1 byte để phân biệt "đúng bằng trần" với "bị cắt" — file dài
    // đúng `MAX_DRAFT_BYTES` không được báo `truncated` sai (kỹ thuật giống
    // `list_workspace_files`).
    let mut bytes = tokio::task::spawn_blocking({
        let name = name.clone();
        let workspace = workspace.clone();
        move || workspace.read_range(&format!("drafts/{name}.md"), 0, MAX_DRAFT_BYTES + 1)
    })
    .await
    .map_err(|_| ApiFailure::internal())?
    .map_err(draft_error)?;
    let truncated = bytes.len() as u64 > MAX_DRAFT_BYTES;
    bytes.truncate(MAX_DRAFT_BYTES as usize);
    // Cắt giữa ký tự UTF-8 nhiều byte là khả dĩ khi `truncated` — chỉ lúc đó
    // mới đọc lossy; nháp nguyên vẹn phải là UTF-8 chuẩn (422 nếu không).
    let content = if truncated {
        String::from_utf8_lossy(&bytes).into_owned()
    } else {
        String::from_utf8(bytes).map_err(|_| {
            ApiFailure::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "binary_file",
                format!("`{name}` không phải văn bản UTF-8"),
            )
        })?
    };
    Ok(Json(SocialDraftContentResponse {
        name,
        content,
        truncated,
    }))
}
