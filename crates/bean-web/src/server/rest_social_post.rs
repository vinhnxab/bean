//! REST hàng đợi bài đăng mạng xã hội (M37 Phase 3).
//!
//! Routes:
//! - `GET /api/social/posts` — liệt kê toàn bộ bài (mọi phiên đã đăng nhập).
//! - `POST /api/social/posts` — tạo bài mới (draft; admin + step-up).
//! - `PATCH /api/social/posts/:id` — sửa bài (chỉ draft/failed; admin + step-up).
//! - `POST /api/social/posts/:id/approve` — duyệt bài (draft/failed → queued; admin + step-up).
//! - `DELETE /api/social/posts/:id` — xoá bài (admin + step-up).
//!
//! Token/Không có secret nào trong payload — bài chỉ chứa văn bản do admin/agent nhập.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum_extra::extract::cookie::CookieJar;
use bean_marketing::TiktokPostOptions;
use bean_memory::{NewSocialPost, SocialPost, SocialPostPatch, SocialPostStatus};

use super::rest_settings::{peer_ip, require_admin, required_audit, step_up};
use super::{ApiFailure, ApiResult, WebState, require_user};
use crate::api_types::{
    SocialPostApproveRequest, SocialPostCreateRequest, SocialPostDeleteResponse, SocialPostDto,
    SocialPostUpdateRequest, SocialPostsListResponse,
};
use crate::server::rest_social::record_social_audit;

/// Số ký tự tối đa cho nội dung bài (khớp với tool `social_post_schedule`).
const POST_TEXT_MAX: usize = 2_000;
const POST_TITLE_MAX: usize = 200;
const POST_FILE_PATH_MAX: usize = 300;

/// (D52.1) Validate đường media tương đối workspace — cùng ràng buộc với tool
/// `social_post_schedule`: tương đối, không `..`, không ký tự điều khiển.
/// `None`/rỗng ⇒ `None` (text-only); lỗi ⇒ 422 kèm mã `invalid_file_path`.
fn validated_media_path(raw: Option<&str>) -> Result<Option<String>, ApiFailure> {
    let Some(raw) = raw.map(str::trim).filter(|p| !p.is_empty()) else {
        return Ok(None);
    };
    if raw.chars().count() > POST_FILE_PATH_MAX {
        return Err(ApiFailure::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_file_path",
            format!("file_path dài quá {POST_FILE_PATH_MAX} ký tự"),
        ));
    }
    if raw.starts_with('/') || std::path::Path::new(raw).is_absolute() {
        return Err(ApiFailure::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_file_path",
            "file_path phải là đường dẫn tương đối trong workspace",
        ));
    }
    if raw.split('/').any(|part| part == "..") {
        return Err(ApiFailure::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_file_path",
            "file_path không được chứa `..`",
        ));
    }
    if raw.chars().any(char::is_control) {
        return Err(ApiFailure::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_file_path",
            "file_path chứa ký tự điều khiển",
        ));
    }
    Ok(Some(raw.to_string()))
}

/// (D52.1) Validate lựa chọn TikTok: `None`/`{}`/`null` ⇒ `None` (mặc định an
/// toàn); sai field hoặc `privacy_level` lạ ⇒ 422 `invalid_tiktok_options`.
fn validated_tiktok_options(
    raw: Option<&serde_json::Value>,
) -> Result<Option<TiktokPostOptions>, ApiFailure> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    TiktokPostOptions::from_json(raw).map_err(|detail| {
        ApiFailure::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_tiktok_options",
            detail,
        )
    })
}

/// (D52.1) Serialize lựa chọn TikTok để lưu DB: `None` ⇒ `{}` (mặc định an toàn).
fn tiktok_options_json(options: Option<&TiktokPostOptions>) -> serde_json::Value {
    options.map_or_else(
        || serde_json::json!({}),
        |options| serde_json::to_value(options).unwrap_or_else(|_| serde_json::json!({})),
    )
}

/// `GET /api/social/posts` — toàn bộ bài đăng (không secret, mọi phiên đã đăng nhập xem được).
pub(super) async fn social_posts_list(
    State(state): State<WebState>,
    jar: CookieJar,
) -> ApiResult<Json<SocialPostsListResponse>> {
    require_user(&state, &jar).await?;
    let posts = state
        .store
        .list_social_posts()
        .await
        .map_err(|_| ApiFailure::internal())?;
    Ok(Json(SocialPostsListResponse {
        posts: posts
            .into_iter()
            .map(|post| SocialPostDto {
                id: post.id,
                account_id: post.account_id,
                text: post.text,
                title: Some(post.title),
                status: post.status.as_str().to_string(),
                scheduled_at: post.scheduled_at,
                published_at: post.published_at,
                platform_post_id: (!post.platform_post_id.is_empty())
                    .then_some(post.platform_post_id),
                error: (!post.error.is_empty()).then_some(post.error),
                file_path: (!post.file_path.is_empty()).then_some(post.file_path),
                tiktok_options: Some(post.tiktok_options),
                created_at: post.created_at,
                updated_at: post.updated_at,
            })
            .collect(),
    }))
}

/// `POST /api/social/posts` — tạo bài mới (admin + step-up).
pub(super) async fn social_post_create(
    State(state): State<WebState>,
    peer: Option<axum::Extension<axum::extract::connect_info::ConnectInfo<std::net::SocketAddr>>>,
    jar: CookieJar,
    Json(request): Json<SocialPostCreateRequest>,
) -> ApiResult<Json<SocialPostDto>> {
    let user_id = require_user(&state, &jar).await?;
    require_admin(&state, &user_id)?;
    step_up(&state, &request.password, peer_ip(&peer))?;

    let text = request.text.trim().to_string();
    if text.is_empty() || text.chars().count() > POST_TEXT_MAX {
        return Err(ApiFailure::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_text",
            format!("nội dung bài không được rỗng và tối đa {POST_TEXT_MAX} ký tự"),
        ));
    }
    if let Some(title) = &request.title
        && title.chars().count() > POST_TITLE_MAX
    {
        return Err(ApiFailure::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_title",
            format!("tiêu đề tối đa {POST_TITLE_MAX} ký tự"),
        ));
    }

    // Validate scheduled_at RFC3339 UTC.
    let _now = bean_memory::canonical_utc(&request.scheduled_at).map_err(|e| {
        ApiFailure::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_scheduled_at",
            format!("scheduled_at không hợp lệ: {e}"),
        )
    })?;

    let file_path = validated_media_path(request.file_path.as_deref())?;
    let tiktok_options = validated_tiktok_options(request.tiktok_options.as_ref())?;

    let new_post = NewSocialPost {
        account_id: request.account_id,
        text,
        title: request.title.clone().unwrap_or_default(),
        scheduled_at: request.scheduled_at.clone(),
        file_path: file_path.clone().unwrap_or_default(),
        tiktok_options: tiktok_options_json(tiktok_options.as_ref()),
        session_id: None,
        chat_id: None,
    };
    let post = state
        .store
        .create_social_post(&new_post)
        .await
        .map_err(|_| ApiFailure::internal())?;

    let audit = required_audit(&state)?;
    record_social_audit(
        &audit,
        &user_id,
        "social.post.create",
        &serde_json::json!({ "post_id": post.id, "account_id": post.account_id }),
    );

    Ok(Json(post_to_dto(post)))
}

/// `PATCH /api/social/posts/:id` — sửa bài đăng (chỉ `draft`/`failed`; admin + step-up).
///
/// Bài `queued` đã được ủy quyền đăng và `published` đã đăng thật — sửa nội dung
/// sẽ sai lệch với thế giới ngoài nên bị chặn rõ ràng (409).
pub(super) async fn social_post_update(
    State(state): State<WebState>,
    peer: Option<axum::Extension<axum::extract::connect_info::ConnectInfo<std::net::SocketAddr>>>,
    jar: CookieJar,
    Path(id): Path<i64>,
    Json(request): Json<SocialPostUpdateRequest>,
) -> ApiResult<Json<SocialPostDto>> {
    let user_id = require_user(&state, &jar).await?;
    require_admin(&state, &user_id)?;
    step_up(&state, &request.password, peer_ip(&peer))?;

    let text = request.text.as_deref().map(str::trim).map(str::to_string);
    if let Some(text) = &text
        && (text.is_empty() || text.chars().count() > POST_TEXT_MAX)
    {
        return Err(ApiFailure::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_text",
            format!("nội dung bài không được rỗng và tối đa {POST_TEXT_MAX} ký tự"),
        ));
    }
    if let Some(title) = &request.title
        && title.chars().count() > POST_TITLE_MAX
    {
        return Err(ApiFailure::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_title",
            format!("tiêu đề tối đa {POST_TITLE_MAX} ký tự"),
        ));
    }
    let scheduled_at = match &request.scheduled_at {
        Some(value) => Some(bean_memory::canonical_utc(value).map_err(|e| {
            ApiFailure::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "invalid_scheduled_at",
                format!("scheduled_at không hợp lệ: {e}"),
            )
        })?),
        None => None,
    };

    let posts = state
        .store
        .list_social_posts()
        .await
        .map_err(|_| ApiFailure::internal())?;
    let existing = posts
        .iter()
        .find(|p| p.id == id)
        .ok_or_else(|| {
            ApiFailure::new(
                StatusCode::NOT_FOUND,
                "post_not_found",
                "không có bài đăng với id này",
            )
        })?
        .clone();
    if !matches!(
        existing.status,
        SocialPostStatus::Draft | SocialPostStatus::Failed
    ) {
        return Err(ApiFailure::new(
            StatusCode::CONFLICT,
            "post_not_editable",
            format!(
                "bài đang ở trạng thái `{}` — chỉ bài nháp hoặc bài lỗi mới sửa được",
                existing.status.as_str()
            ),
        ));
    }

    let file_path = validated_media_path(request.file_path.as_deref())?;
    let tiktok_options = validated_tiktok_options(request.tiktok_options.as_ref())?;
    let patch = SocialPostPatch {
        account_id: request.account_id,
        title: request.title,
        text,
        scheduled_at,
        file_path,
        tiktok_options: tiktok_options.map(|o| tiktok_options_json(Some(&o))),
    };
    let updated = state
        .store
        .update_social_post(id, &patch)
        .await
        .map_err(|_| ApiFailure::internal())?;
    if !updated {
        // Đổi trạng thái song song giữa lúc kiểm tra và lúc UPDATE — coi như
        // bài không còn sửa được nữa.
        return Err(ApiFailure::new(
            StatusCode::CONFLICT,
            "post_not_editable",
            "bài vừa đổi trạng thái — không còn sửa được",
        ));
    }

    let audit = required_audit(&state)?;
    record_social_audit(
        &audit,
        &user_id,
        "social.post.update",
        &serde_json::json!({ "post_id": id, "account_id": patch.account_id }),
    );

    let posts = state
        .store
        .list_social_posts()
        .await
        .map_err(|_| ApiFailure::internal())?;
    let post = posts
        .into_iter()
        .find(|p| p.id == id)
        .ok_or_else(ApiFailure::internal)?;
    Ok(Json(post_to_dto(post)))
}

/// `POST /api/social/posts/:id/approve` — duyệt bài (admin + step-up).
pub(super) async fn social_post_approve(
    State(state): State<WebState>,
    peer: Option<axum::Extension<axum::extract::connect_info::ConnectInfo<std::net::SocketAddr>>>,
    jar: CookieJar,
    Path(id): Path<i64>,
    Json(request): Json<SocialPostApproveRequest>,
) -> ApiResult<Json<SocialPostDto>> {
    let user_id = require_user(&state, &jar).await?;
    require_admin(&state, &user_id)?;
    step_up(&state, &request.password, peer_ip(&peer))?;

    let updated = state
        .store
        .approve_social_post(id)
        .await
        .map_err(|_| ApiFailure::internal())?;
    if !updated {
        return Err(ApiFailure::new(
            StatusCode::NOT_FOUND,
            "post_not_found",
            "không có bài đăng với id này hoặc bài không ở trạng thái draft/failed",
        ));
    }

    let audit = required_audit(&state)?;
    record_social_audit(
        &audit,
        &user_id,
        "social.post.approve",
        &serde_json::json!({ "post_id": id }),
    );

    let posts = state
        .store
        .list_social_posts()
        .await
        .map_err(|_| ApiFailure::internal())?;
    let post = posts
        .into_iter()
        .find(|p| p.id == id)
        .ok_or_else(ApiFailure::internal)?;
    Ok(Json(post_to_dto(post)))
}

/// `DELETE /api/social/posts/:id` — xoá bài (admin + step-up).
pub(super) async fn social_post_delete(
    State(state): State<WebState>,
    peer: Option<axum::Extension<axum::extract::connect_info::ConnectInfo<std::net::SocketAddr>>>,
    jar: CookieJar,
    Path(id): Path<i64>,
    Json(request): Json<SocialPostApproveRequest>,
) -> ApiResult<Json<SocialPostDeleteResponse>> {
    let user_id = require_user(&state, &jar).await?;
    require_admin(&state, &user_id)?;
    step_up(&state, &request.password, peer_ip(&peer))?;

    let posts = state
        .store
        .list_social_posts()
        .await
        .map_err(|_| ApiFailure::internal())?;
    let Some(existing) = posts.iter().find(|p| p.id == id) else {
        return Err(ApiFailure::new(
            StatusCode::NOT_FOUND,
            "post_not_found",
            "không có bài đăng với id này",
        ));
    };

    let deleted = state
        .store
        .delete_social_post(id)
        .await
        .map_err(|_| ApiFailure::internal())?;
    if !deleted {
        return Err(ApiFailure::new(
            StatusCode::NOT_FOUND,
            "post_not_found",
            "không có bài đăng với id này",
        ));
    }

    let audit = required_audit(&state)?;
    record_social_audit(
        &audit,
        &user_id,
        "social.post.delete",
        &serde_json::json!({ "post_id": id, "account_id": existing.account_id }),
    );

    Ok(Json(SocialPostDeleteResponse { ok: true }))
}

/// Map `SocialPost` từ store → DTO cho client.
fn post_to_dto(post: SocialPost) -> SocialPostDto {
    SocialPostDto {
        id: post.id,
        account_id: post.account_id,
        text: post.text,
        title: Some(post.title),
        status: post.status.as_str().to_string(),
        scheduled_at: post.scheduled_at,
        published_at: post.published_at,
        platform_post_id: (!post.platform_post_id.is_empty()).then_some(post.platform_post_id),
        error: (!post.error.is_empty()).then_some(post.error),
        file_path: (!post.file_path.is_empty()).then_some(post.file_path),
        tiktok_options: Some(post.tiktok_options),
        created_at: post.created_at,
        updated_at: post.updated_at,
    }
}
