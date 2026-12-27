//! Handler REST sổ hồ sơ pháp lý (M42, D39) — draft do agent/UI tạo, **duyệt
//! `draft → active` là hành động của người dùng** qua step-up mật khẩu.
//!
//! # Ranh giới bảo mật
//!
//! * Đọc (`GET`): tag RBAC `legal-read` — hồ sơ pháp lý là dữ liệu nhạy cảm
//!   của công ty; RBAC tắt thì mọi user trong `allowed_users` xem được (nhất
//!   quán `finance-read`, M41).
//! * Ghi nháp (`POST` hồ sơ) và đánh dấu kết vòng đời (`PATCH`): tag
//!   `legal-draft` — cùng tag với tool `legal_doc_draft`; draft chưa có hiệu
//!   lực nên không cần step-up. `PATCH` chỉ nhận `expired`/`terminated` trên
//!   hồ sơ đang hiệu lực — không có đường xoá (D39.4).
//! * **Duyệt hồ sơ** (`POST /api/legal/documents/{id}/approve`): **admin +
//!   step-up mật khẩu** (D19.5, D39.3) — con đường duy nhất `draft → active`;
//!   agent không có tool nào duyệt được. Kết quả được ghi audit.
//! * Hạn kê khai và kiểm chứng từ chỉ ĐỌC (tag `legal-read`); tính hạn là
//!   thuần lịch qua `bean_legal::deadlines_for` (D39.2), kiểm chứng từ là
//!   kiểm **hình thức** — không thay được cơ quan thuế (D39.5).

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum_extra::extract::cookie::CookieJar;
use bean_memory::{LegalDocKind, LegalDocStatus, NewLegalDocument};
use bean_types::config::{LEGAL_DRAFT_TAG, LEGAL_READ_TAG};

use crate::api_types::{
    LegalCheckInvoicesQuery, LegalCheckInvoicesResponse, LegalDeadlineDto, LegalDeadlinesQuery,
    LegalDeadlinesResponse, LegalDocumentApproveRequest, LegalDocumentApproveResponse,
    LegalDocumentCreateRequest, LegalDocumentDto, LegalDocumentStatusRequest,
    LegalDocumentStatusResponse, LegalDocumentsListResponse, LegalDocumentsQuery,
    LegalInvoiceIssueDto,
};

use super::rest_finance::map_store_error;
use super::rest_settings::{peer_ip, require_admin, step_up};
use super::{ApiFailure, ApiResult, WebState, require_user};

// ─────────────────────────── helpers chung ───────────────────────────

/// RBAC tag — RBAC tắt thì mọi user trong `allowed_users` được phép (mẫu
/// `require_finance_tag`, M41).
fn require_legal_tag(state: &WebState, user_id: &str, tag: &'static str) -> Result<(), ApiFailure> {
    let permissions = state.config.permissions_for(user_id);
    if !permissions.allows(&[tag], &[]) {
        return Err(ApiFailure::new(
            StatusCode::FORBIDDEN,
            "legal_tag_required",
            format!("cần tag `{tag}` để thao tác sổ hồ sơ pháp lý"),
        ));
    }
    Ok(())
}

/// Audit mutation hồ sơ — chi tiết chỉ chứa định danh (id/loại), không nội
/// dung văn bản (văn bản nằm trong sổ, audit chỉ cần vết).
fn record_legal_audit(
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
        tracing::warn!(error = %error, "không ghi được audit pháp lý");
    }
}

fn kind_from_str(raw: &str) -> Result<LegalDocKind, ApiFailure> {
    LegalDocKind::parse(raw).map_err(|_| {
        ApiFailure::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_kind",
            format!("loại hồ sơ lạ: `{raw}` — chỉ nhận contract / license / minutes / other"),
        )
    })
}

fn status_from_str(raw: &str) -> Result<LegalDocStatus, ApiFailure> {
    LegalDocStatus::parse(raw).map_err(|_| {
        ApiFailure::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_status",
            format!(
                "trạng thái hồ sơ lạ: `{raw}` — chỉ nhận draft / active / expired / terminated"
            ),
        )
    })
}

// ─────────────────── mapping store → DTO (máy móc) ───────────────────

#[must_use]
fn document_dto(doc: bean_memory::LegalDocument) -> LegalDocumentDto {
    LegalDocumentDto {
        id: doc.id,
        kind: doc.kind.as_str().to_string(),
        title: doc.title,
        number: doc.number,
        counterparty: doc.counterparty,
        signed_date: doc.signed_date,
        effective_date: doc.effective_date,
        expiry_date: doc.expiry_date,
        status: doc.status.as_str().to_string(),
        file_path: doc.file_path,
        notes: doc.notes,
        created_by: doc.created_by,
        approved_by: doc.approved_by,
        approved_at: doc.approved_at,
        created_at: doc.created_at,
    }
}

// ─────────────────────── sổ hồ sơ pháp lý ───────────────────────

/// `GET /api/legal/documents?kind=&status=&limit=` — sổ hồ sơ, id tăng dần.
pub(super) async fn legal_documents_list(
    State(state): State<WebState>,
    jar: CookieJar,
    Query(query): Query<LegalDocumentsQuery>,
) -> ApiResult<Json<LegalDocumentsListResponse>> {
    let user_id = require_user(&state, &jar).await?;
    require_legal_tag(&state, &user_id, LEGAL_READ_TAG)?;
    let kind = match query.kind.as_deref() {
        None | Some("") => None,
        Some(raw) => Some(kind_from_str(raw)?),
    };
    let status = match query.status.as_deref() {
        None | Some("") => None,
        Some(raw) => Some(status_from_str(raw)?),
    };
    let limit = query.limit.unwrap_or(100).clamp(1, 500);
    let documents = state
        .store
        .list_legal_documents(kind, status, limit)
        .await
        .map_err(map_store_error)?;
    Ok(Json(LegalDocumentsListResponse {
        documents: documents.into_iter().map(document_dto).collect(),
    }))
}

/// `POST /api/legal/documents` — tạo hồ sơ NHÁP (tag `legal-draft`). Validate
/// nghiệp vụ ở tầng store (D39.3) — lỗi trả 422 với thông điệp tiếng Việt.
pub(super) async fn legal_document_create(
    State(state): State<WebState>,
    jar: CookieJar,
    Json(request): Json<LegalDocumentCreateRequest>,
) -> ApiResult<Json<LegalDocumentDto>> {
    let user_id = require_user(&state, &jar).await?;
    require_legal_tag(&state, &user_id, LEGAL_DRAFT_TAG)?;
    let doc = NewLegalDocument {
        kind: kind_from_str(request.kind.trim())?,
        title: request.title.trim().to_string(),
        number: request.number.trim().to_string(),
        counterparty: request.counterparty.trim().to_string(),
        signed_date: request.signed_date.trim().to_string(),
        effective_date: request.effective_date.trim().to_string(),
        expiry_date: request.expiry_date.trim().to_string(),
        file_path: request.file_path.trim().to_string(),
        notes: request.notes.trim().to_string(),
    };
    let created = state
        .store
        .create_legal_document(&doc, &format!("ui:{user_id}"))
        .await
        .map_err(map_store_error)?;
    Ok(Json(document_dto(created)))
}

/// `POST /api/legal/documents/{id}/approve` — **duyệt hồ sơ**: admin + step-up
/// (D39.3), con đường duy nhất `draft → active`, ghi audit. Idempotent: duyệt
/// lần hai trả `updated = false`, không ghi đè người duyệt.
pub(super) async fn legal_document_approve(
    State(state): State<WebState>,
    peer: Option<axum::Extension<axum::extract::connect_info::ConnectInfo<std::net::SocketAddr>>>,
    jar: CookieJar,
    Path(id): Path<i64>,
    Json(request): Json<LegalDocumentApproveRequest>,
) -> ApiResult<Json<LegalDocumentApproveResponse>> {
    let user_id = require_user(&state, &jar).await?;
    require_admin(&state, &user_id)?;
    step_up(&state, &request.password, peer_ip(&peer))?;
    let approved = state
        .store
        .approve_legal_document(id, &user_id)
        .await
        .map_err(map_store_error)?;
    if let Some(audit) = state.audit.as_ref() {
        record_legal_audit(
            audit,
            &user_id,
            "legal.doc.approve",
            &serde_json::json!({ "document_id": id }),
        );
    }
    Ok(Json(LegalDocumentApproveResponse { updated: approved }))
}

/// `PATCH /api/legal/documents/{id}` — đánh dấu kết vòng đời (tag
/// `legal-draft`): chỉ hồ sơ ĐANG hiệu lực nhận `expired`/`terminated`; trạng
/// thái khác bị từ chối 422 — không quay ngược vòng đời, không xoá (D39.4).
pub(super) async fn legal_document_status(
    State(state): State<WebState>,
    jar: CookieJar,
    Path(id): Path<i64>,
    Json(request): Json<LegalDocumentStatusRequest>,
) -> ApiResult<Json<LegalDocumentStatusResponse>> {
    let user_id = require_user(&state, &jar).await?;
    require_legal_tag(&state, &user_id, LEGAL_DRAFT_TAG)?;
    let status = status_from_str(request.status.trim())?;
    let updated = state
        .store
        .set_legal_document_status(id, status)
        .await
        .map_err(map_store_error)?;
    Ok(Json(LegalDocumentStatusResponse { updated }))
}

// ─────────────────── hạn kê khai + kiểm chứng từ ───────────────────

/// `GET /api/legal/deadlines?as_of=` — hạn kê khai/nộp thuế sắp tới, tăng dần
/// theo hạn. Thuần lịch (`bean_legal::deadlines_for`, D39.2) — không đụng sổ.
pub(super) async fn legal_deadlines(
    State(state): State<WebState>,
    jar: CookieJar,
    Query(query): Query<LegalDeadlinesQuery>,
) -> ApiResult<Json<LegalDeadlinesResponse>> {
    let user_id = require_user(&state, &jar).await?;
    require_legal_tag(&state, &user_id, LEGAL_READ_TAG)?;
    let as_of = match query.as_of.as_deref() {
        None | Some("") => bean_types::time::today_date_in(&state.config.agent.timezone),
        Some(raw) => chrono::NaiveDate::parse_from_str(raw, "%Y-%m-%d").map_err(|_| {
            ApiFailure::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "invalid_date",
                format!("as_of không hợp lệ: `{raw}` (cần định dạng YYYY-MM-DD)"),
            )
        })?,
    };
    let deadlines = bean_legal::deadlines_for(as_of)
        .into_iter()
        .map(|deadline| {
            let days_left = chrono::NaiveDate::parse_from_str(&deadline.due_date, "%Y-%m-%d")
                .map_or(0, |due| (due - as_of).num_days());
            LegalDeadlineDto {
                obligation: deadline.name.to_string(),
                period: deadline.period,
                due_date: deadline.due_date,
                days_left,
                legal_basis: deadline.legal_basis.to_string(),
            }
        })
        .collect();
    Ok(Json(LegalDeadlinesResponse {
        as_of: as_of.to_string(),
        deadlines,
    }))
}

/// `GET /api/legal/check/invoices?limit=` — đối chiếu hình thức hóa đơn sổ kế
/// toán với NĐ 123/2020 + TT 78/2021 (D39.5). Logic dùng chung
/// `bean_legal::invoice_form_issues` với tool `legal_check_invoice`.
pub(super) async fn legal_check_invoices(
    State(state): State<WebState>,
    jar: CookieJar,
    Query(query): Query<LegalCheckInvoicesQuery>,
) -> ApiResult<Json<LegalCheckInvoicesResponse>> {
    let user_id = require_user(&state, &jar).await?;
    require_legal_tag(&state, &user_id, LEGAL_READ_TAG)?;
    let limit = query.limit.unwrap_or(50).clamp(1, 200);
    let invoices = state
        .store
        .list_finance_invoices(limit)
        .await
        .map_err(map_store_error)?;
    let issues: Vec<LegalInvoiceIssueDto> = invoices
        .iter()
        .filter_map(|invoice| {
            let problems = bean_legal::invoice_form_issues(invoice);
            (!problems.is_empty()).then_some(LegalInvoiceIssueDto {
                invoice_id: invoice.id,
                problems,
            })
        })
        .collect();
    let checked = invoices.len();
    let ok_count = checked - issues.len();
    Ok(Json(LegalCheckInvoicesResponse {
        checked,
        ok_count,
        issues,
    }))
}
