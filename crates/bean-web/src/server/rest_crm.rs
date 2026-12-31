//! Handler REST danh bạ CRM (M43, D40) — đọc theo truy vấn, ghi là hành động
//! **người dùng** (archive) qua step-up mật khẩu.
//!
//! # Ranh giới bảo mật
//!
//! * Đọc (`GET`): tag RBAC `crm-read` — danh bạ khách là dữ liệu nhạy cảm;
//!   RBAC tắt thì mọi user trong `allowed_users` xem được (nhất quán
//!   `finance-read`/`legal-read`). **Không có endpoint liệt kê toàn bộ danh
//!   bạ khi thiếu truy vấn** —REST tool tool: `q` bắt buộc khác rỗng,
//!   bất biến D40 chống bulk-read.
//! * **Lưu trữ liên hệ** (`POST /api/crm/contacts/{id}/archive`): **admin +
//!   step-up mật khẩu** (D19.5, khuôn D39.3) — kết quả ghi audit. KHÔNG có
//!   đường xoá nào ở bất kỳ tầng nào (D40).
//! * `GET /api/crm/followups` — việc tiếp theo đến hạn trong N ngày, khuôn
//!   tab công nợ M41.

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum_extra::extract::cookie::CookieJar;
use bean_types::config::{CRM_READ_TAG, CRM_WRITE_TAG};

use crate::api_types::{
    CrmArchiveRequest, CrmArchiveResponse, CrmContactDto, CrmContactsListResponse,
    CrmContactsQuery, CrmFollowupDto, CrmFollowupsQuery, CrmFollowupsResponse, CrmTouchDto,
    CrmTouchesResponse,
};

use super::rest_finance::map_store_error;
use super::rest_settings::{peer_ip, require_admin, step_up};
use super::{ApiFailure, ApiResult, WebState, require_user};

// ─────────────────────────── helpers chung ───────────────────────────

/// RBAC tag — RBAC tắt thì mọi user trong `allowed_users` được phép (mẫu
/// `require_finance_tag`, M41).
fn require_crm_tag(state: &WebState, user_id: &str, tag: &'static str) -> Result<(), ApiFailure> {
    let permissions = state.config.permissions_for(user_id);
    if !permissions.allows(&[tag], &[]) {
        return Err(ApiFailure::new(
            StatusCode::FORBIDDEN,
            "crm_tag_required",
            format!("cần tag `{tag}` để thao tác danh bạ CRM"),
        ));
    }
    Ok(())
}

/// Audit mutation CRM — chi tiết chỉ chứa định danh (id), không nội dung
/// khách (PII tối thiểu, D40).
fn record_crm_audit(
    audit: &bean_security::AuditLog,
    user_id: &str,
    event: &'static str,
    details: &serde_json::Value,
) {
    let mut entry = bean_security::entry_now(0, "web", event, details);
    entry.ok = Some(true);
    entry.decision = "allow";
    entry.decided_by = user_id.to_string();
    if let Err(error) = audit.record(&entry) {
        tracing::warn!(error = %error, "Failed to audit CRM action");
    }
}

// ─────────────────── mapping store → DTO (máy móc) ───────────────────

#[must_use]
fn contact_dto(contact: bean_memory::CrmContact) -> CrmContactDto {
    CrmContactDto {
        id: contact.id,
        name: contact.name,
        company: contact.company,
        email: contact.email,
        phone: contact.phone,
        status: contact.status.as_str().to_string(),
        notes: contact.notes,
        created_by: contact.created_by,
        created_at: contact.created_at,
    }
}

#[must_use]
fn touch_dto(touch: bean_memory::CrmTouch) -> CrmTouchDto {
    CrmTouchDto {
        id: touch.id,
        contact_id: touch.contact_id,
        summary: touch.summary,
        next_action: touch.next_action,
        next_action_date: touch.next_action_date,
        created_by: touch.created_by,
        created_at: touch.created_at,
    }
}

// ─────────────────────────── danh bạ ───────────────────────────

/// `GET /api/crm/contacts?q=&include_archived=&limit=` — tra theo truy vấn.
/// `q` bắt buộc khác rỗng: bất biến D40 không có cách liệt kê toàn bộ danh bạ.
pub(super) async fn crm_contacts_list(
    State(state): State<WebState>,
    jar: CookieJar,
    Query(query): Query<CrmContactsQuery>,
) -> ApiResult<Json<CrmContactsListResponse>> {
    let user_id = require_user(&state, &jar).await?;
    require_crm_tag(&state, &user_id, CRM_READ_TAG)?;
    let q = query.q.unwrap_or_default().trim().to_string();
    if q.is_empty() {
        return Err(ApiFailure::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "query_required",
            "cần từ khóa tra (q) — danh bạ không hỗ trợ đọc toàn bộ (D40)",
        ));
    }
    let limit = query.limit.unwrap_or(20).clamp(1, 100);
    let contacts = state
        .store
        .list_crm_contacts(Some(&q), query.include_archived.unwrap_or(false), limit)
        .await
        .map_err(map_store_error)?;
    Ok(Json(CrmContactsListResponse {
        contacts: contacts.into_iter().map(contact_dto).collect(),
    }))
}

/// `GET /api/crm/contacts/{id}/touches` — lịch sử tiếp xúc, mới nhất trước.
pub(super) async fn crm_touches_list(
    State(state): State<WebState>,
    jar: CookieJar,
    Path(id): Path<i64>,
) -> ApiResult<Json<CrmTouchesResponse>> {
    let user_id = require_user(&state, &jar).await?;
    require_crm_tag(&state, &user_id, CRM_READ_TAG)?;
    let contact = state
        .store
        .get_crm_contact(id)
        .await
        .map_err(map_store_error)?;
    let Some(contact) = contact else {
        return Err(ApiFailure::new(
            StatusCode::NOT_FOUND,
            "contact_not_found",
            format!("không có liên hệ CRM #{id}"),
        ));
    };
    let touches = state
        .store
        .list_crm_touches(id, 100)
        .await
        .map_err(map_store_error)?;
    Ok(Json(CrmTouchesResponse {
        contact: contact_dto(contact),
        touches: touches.into_iter().map(touch_dto).collect(),
    }))
}

/// `GET /api/crm/followups?days=&limit=` — việc tiếp theo đến hạn trong N
/// ngày tới (hoặc đã trễ), khuôn tab công nợ M41.
pub(super) async fn crm_followups(
    State(state): State<WebState>,
    jar: CookieJar,
    Query(query): Query<CrmFollowupsQuery>,
) -> ApiResult<Json<CrmFollowupsResponse>> {
    let user_id = require_user(&state, &jar).await?;
    require_crm_tag(&state, &user_id, CRM_READ_TAG)?;
    let days = query.days.unwrap_or(7).clamp(0, 90);
    let as_of = bean_types::time::today_date_in(&state.config.agent.timezone).to_string();
    let pairs = state
        .store
        .crm_followups_due(&as_of, days, 100)
        .await
        .map_err(map_store_error)?;
    let followups = pairs
        .into_iter()
        .map(|(contact, touch)| CrmFollowupDto {
            contact: contact_dto(contact),
            touch: touch_dto(touch),
        })
        .collect();
    Ok(Json(CrmFollowupsResponse { followups }))
}

/// `POST /api/crm/contacts/{id}/archive` — **lưu trữ liên hệ**: admin +
/// step-up (khuôn D39.3), ghi audit. Idempotent: archive lần hai trả
/// `updated = false`. KHÔNG có đường xoá (D40).
pub(super) async fn crm_contact_archive(
    State(state): State<WebState>,
    peer: Option<axum::Extension<axum::extract::connect_info::ConnectInfo<std::net::SocketAddr>>>,
    jar: CookieJar,
    Path(id): Path<i64>,
    Json(request): Json<CrmArchiveRequest>,
) -> ApiResult<Json<CrmArchiveResponse>> {
    let user_id = require_user(&state, &jar).await?;
    require_crm_tag(&state, &user_id, CRM_WRITE_TAG)?;
    require_admin(&state, &user_id)?;
    step_up(&state, &request.password, peer_ip(&peer))?;
    let updated = state
        .store
        .archive_crm_contact(id)
        .await
        .map_err(map_store_error)?;
    if updated && let Some(audit) = state.audit.as_ref() {
        record_crm_audit(
            audit,
            &user_id,
            "crm.contact.archive",
            &serde_json::json!({ "contact_id": id }),
        );
    }
    Ok(Json(CrmArchiveResponse { updated }))
}
