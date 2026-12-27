//! Handler REST sổ kế toán (M41, D38) — draft do agent/UI tạo, **đăng sổ là hành
//! động của người dùng** qua step-up mật khẩu.
//!
//! # Ranh giới bảo mật
//!
//! * Đọc (`GET`): tag RBAC `finance-read` — sổ là dữ liệu pháp lý, không phải
//!   dữ liệu công khai của phiên; RBAC tắt thì mọi user trong `allowed_users`
//!   xem được (nhất quán `hardware-read`, M39).
//! * Ghi nháp (`POST` bút toán/hóa đơn/budget, `PATCH` trạng thái hóa đơn): tag
//!   `finance-write` — cùng tag với tool `finance_entry_draft`; draft chưa vào
//!   sổ cái nên không cần step-up.
//! * **Đăng sổ** (`POST /api/finance/entries/{id}/approve`) và chốt kỳ: **admin +
//!   step-up mật khẩu** (D19.5, D38.3) — con đường duy nhất `draft → posted`;
//!   agent không có tool nào tạo được trạng thái `posted`. Kết quả được ghi audit.
//! * Danh mục tài khoản, tỷ giá: admin (không step-up) — danh mục là cấu hình
//!   nghiệp vụ, không phải chuyển sổ.
//! * Bean **không phát hành hóa đơn điện tử** (D38.8) — `/api/finance/invoices`
//!   chỉ là sổ chứng từ đầu vào/đầu ra.

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum_extra::extract::cookie::CookieJar;
use bean_memory::{
    FinanceBudgetVsActual, FinanceEntryStatus, FinanceInvoiceStatus, FinanceJournalEntry,
    FinanceReportRow, JournalSide, NewFinanceInvoice, NewJournalEntry, NewJournalLine, StoreError,
};
use bean_types::config::{FINANCE_READ_TAG, FINANCE_WRITE_TAG};

use crate::api_types::{
    FinanceAgingItemDto, FinanceAgingResponse, FinanceAgingTotalsDto, FinanceBudgetVsActualDto,
    FinanceEntriesListResponse, FinanceEntriesQuery, FinanceEntryDecisionRequest,
    FinanceEntryDecisionResponse, FinanceEntryDto, FinanceInvoiceCreateRequest, FinanceInvoiceDto,
    FinanceInvoiceStatusRequest, FinanceInvoiceStatusResponse, FinanceInvoicesListResponse,
    FinancePnlDto, FinanceReportQuery, FinanceReportResponse, FinanceReportRowDto,
};

use super::rest_settings::{peer_ip, require_admin, step_up};
use super::{ApiFailure, ApiResult, WebState, require_user};

// ─────────────────────────── helpers chung ───────────────────────────

/// RBAC tag — RBAC tắt thì mọi user trong `allowed_users` được phép (mẫu
/// `require_hardware_tag`, M39).
pub(super) fn require_finance_tag(
    state: &WebState,
    user_id: &str,
    tag: &'static str,
) -> Result<(), ApiFailure> {
    let permissions = state.config.permissions_for(user_id);
    if !permissions.allows(&[tag], &[]) {
        return Err(ApiFailure::new(
            StatusCode::FORBIDDEN,
            "finance_tag_required",
            format!("cần tag `{tag}` để thao tác sổ kế toán"),
        ));
    }
    Ok(())
}

/// Lỗi nghiệp vụ của store là **lỗi của người dùng** — trả nguyên văn message
/// tiếng Việt với 422 để UI hiện đúng lý do (kỳ chốt, lệch Nợ/Có, hóa đơn
/// trùng…); lỗi kỹ thuật thì 500 gọn, không rò chi tiết.
pub(super) fn map_store_error(error: StoreError) -> ApiFailure {
    match error {
        StoreError::Validation(message) => {
            ApiFailure::new(StatusCode::UNPROCESSABLE_ENTITY, "invalid_value", message)
        }
        other => {
            tracing::warn!(error = %other, "lỗi store khi thao tác sổ kế toán");
            ApiFailure::internal()
        }
    }
}

fn side_from_str(raw: &str) -> Result<JournalSide, ApiFailure> {
    JournalSide::parse(raw).map_err(|_| {
        ApiFailure::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_side",
            format!("bên bút toán lạ: `{raw}` — chỉ nhận debit (Nợ) / credit (Có)"),
        )
    })
}

fn entry_status_from_str(raw: &str) -> Result<FinanceEntryStatus, ApiFailure> {
    match raw {
        "draft" => Ok(FinanceEntryStatus::Draft),
        "posted" => Ok(FinanceEntryStatus::Posted),
        other => Err(ApiFailure::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_status",
            format!("trạng thái bút toán lạ: `{other}` — chỉ nhận draft / posted"),
        )),
    }
}

fn invoice_status_from_str(raw: &str) -> Result<FinanceInvoiceStatus, ApiFailure> {
    match raw {
        "unpaid" => Ok(FinanceInvoiceStatus::Unpaid),
        "paid" => Ok(FinanceInvoiceStatus::Paid),
        "void" => Ok(FinanceInvoiceStatus::Void),
        other => Err(ApiFailure::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_status",
            format!("trạng thái hóa đơn lạ: `{other}` — chỉ nhận unpaid / paid / void"),
        )),
    }
}

/// Audit mutation sổ — chi tiết chỉ chứa định danh (id/mã TK), không số tiền
/// đầy đủ của payload (số nằm trong sổ, audit chỉ cần vết).
pub(super) fn record_finance_audit(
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
        tracing::warn!(error = %error, "không ghi được audit kế toán");
    }
}

// ─────────────────── mapping store → DTO (máy móc) ───────────────────

#[must_use]
fn entry_dto(entry: FinanceJournalEntry) -> FinanceEntryDto {
    FinanceEntryDto {
        id: entry.id,
        entry_date: entry.entry_date,
        period: entry.period,
        description: entry.description,
        status: entry.status.as_str().to_string(),
        created_by: entry.created_by,
        approved_by: entry.approved_by,
        approved_at: entry.approved_at,
        source: entry.source,
        created_at: entry.created_at,
        lines: entry
            .lines
            .into_iter()
            .map(|line| crate::api_types::FinanceEntryLineDto {
                id: line.id,
                entry_id: line.entry_id,
                account_code: line.account_code,
                currency: line.currency,
                amount_minor: line.amount_minor,
                side: line.side.as_str().to_string(),
                rate_scaled: line.rate_scaled,
                amount_base_minor: line.amount_base_minor,
            })
            .collect(),
    }
}

#[must_use]
fn invoice_dto(invoice: bean_memory::FinanceInvoice) -> FinanceInvoiceDto {
    FinanceInvoiceDto {
        id: invoice.id,
        kind: invoice.kind,
        symbol: invoice.symbol,
        number: invoice.number,
        partner_tax_id: invoice.partner_tax_id,
        partner_name: invoice.partner_name,
        issue_date: invoice.issue_date,
        currency: invoice.currency,
        net_minor: invoice.net_minor,
        vat_rate_pct: invoice.vat_rate_pct,
        vat_minor: invoice.vat_minor,
        total_minor: invoice.total_minor,
        due_date: invoice.due_date,
        status: invoice.status.as_str().to_string(),
        description: invoice.description,
        created_by: invoice.created_by,
        created_at: invoice.created_at,
    }
}

#[must_use]
fn report_row_dto(row: FinanceReportRow) -> FinanceReportRowDto {
    FinanceReportRowDto {
        account_code: row.account_code,
        account_name: row.account_name,
        kind: row.kind.as_str().to_string(),
        debit_base_minor: row.debit_base_minor,
        credit_base_minor: row.credit_base_minor,
    }
}

#[must_use]
fn budget_dto(row: FinanceBudgetVsActual) -> FinanceBudgetVsActualDto {
    FinanceBudgetVsActualDto {
        period: row.period,
        account_code: row.account_code,
        account_name: row.account_name,
        budget_base_minor: row.budget_base_minor,
        actual_base_minor: row.actual_base_minor,
    }
}

// ─────────────────────── sổ nhật ký ───────────────────────

/// `GET /api/finance/entries?status=&limit=` — bút toán, mới nhất trước.
pub(super) async fn finance_entries_list(
    State(state): State<WebState>,
    jar: CookieJar,
    Query(query): Query<FinanceEntriesQuery>,
) -> ApiResult<Json<FinanceEntriesListResponse>> {
    let user_id = require_user(&state, &jar).await?;
    require_finance_tag(&state, &user_id, FINANCE_READ_TAG)?;
    let status = match query.status.as_deref() {
        None | Some("") => None,
        Some(raw) => Some(entry_status_from_str(raw)?),
    };
    let limit = query.limit.unwrap_or(100).clamp(1, 500);
    let entries = state
        .store
        .list_finance_entries(status, limit)
        .await
        .map_err(map_store_error)?;
    Ok(Json(FinanceEntriesListResponse {
        entries: entries.into_iter().map(entry_dto).collect(),
    }))
}

/// `POST /api/finance/entries` — tạo bút toán NHÁP (tag `finance-write`, chưa
/// vào sổ cái). Bất biến cân Nợ/Có + tỷ giá kiểm ở tầng store (D38.4) — lỗi
/// nghiệp vụ trả 422 với thông điệp tiếng Việt để UI hiện trực tiếp.
pub(super) async fn finance_entry_draft(
    State(state): State<WebState>,
    jar: CookieJar,
    Json(request): Json<crate::api_types::FinanceEntryDraftRequest>,
) -> ApiResult<Json<FinanceEntryDto>> {
    let user_id = require_user(&state, &jar).await?;
    require_finance_tag(&state, &user_id, FINANCE_WRITE_TAG)?;
    if request.lines.len() < 2 {
        return Err(ApiFailure::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_lines",
            "bút toán cần ít nhất 2 dòng (một Nợ, một Có)",
        ));
    }
    let mut lines = Vec::with_capacity(request.lines.len());
    for line in &request.lines {
        lines.push(NewJournalLine {
            account_code: line.account_code.trim().to_string(),
            currency: line.currency.trim().to_uppercase(),
            amount_minor: line.amount_minor,
            side: side_from_str(&line.side)?,
        });
    }
    let entry = NewJournalEntry {
        entry_date: request.entry_date.trim().to_string(),
        description: request.description.trim().to_string(),
        source: "ui".to_string(),
        lines,
    };
    let created = state
        .store
        .create_finance_entry_draft(&entry, &format!("ui:{user_id}"))
        .await
        .map_err(map_store_error)?;
    Ok(Json(entry_dto(created)))
}

/// `POST /api/finance/entries/{id}/approve` — **đăng sổ**: admin + step-up
/// (D38.3), con đường duy nhất `draft → posted`, ghi audit. Kỳ đã chốt bị
/// từ chối ở tầng store.
pub(super) async fn finance_entry_approve(
    State(state): State<WebState>,
    peer: Option<axum::Extension<axum::extract::connect_info::ConnectInfo<std::net::SocketAddr>>>,
    jar: CookieJar,
    Path(id): Path<i64>,
    Json(request): Json<FinanceEntryDecisionRequest>,
) -> ApiResult<Json<FinanceEntryDecisionResponse>> {
    let user_id = require_user(&state, &jar).await?;
    require_admin(&state, &user_id)?;
    step_up(&state, &request.password, peer_ip(&peer))?;
    let posted = state
        .store
        .approve_finance_entry(id, &user_id)
        .await
        .map_err(map_store_error)?;
    if let Some(audit) = state.audit.as_ref() {
        record_finance_audit(
            audit,
            &user_id,
            "finance.entry.approve",
            &serde_json::json!({ "entry_id": id }),
        );
    }
    Ok(Json(FinanceEntryDecisionResponse {
        updated: posted,
        status: if posted {
            FinanceEntryStatus::Posted.as_str().to_string()
        } else {
            String::new()
        },
    }))
}

/// `POST /api/finance/entries/{id}/reject` — bỏ bút toán nháp (xoá hẳn, cascade
/// dòng): admin + step-up. Posted không có đường xoá — sai thì bút toán đảo.
pub(super) async fn finance_entry_reject(
    State(state): State<WebState>,
    peer: Option<axum::Extension<axum::extract::connect_info::ConnectInfo<std::net::SocketAddr>>>,
    jar: CookieJar,
    Path(id): Path<i64>,
    Json(request): Json<FinanceEntryDecisionRequest>,
) -> ApiResult<Json<FinanceEntryDecisionResponse>> {
    let user_id = require_user(&state, &jar).await?;
    require_admin(&state, &user_id)?;
    step_up(&state, &request.password, peer_ip(&peer))?;
    let rejected = state
        .store
        .reject_finance_entry(id)
        .await
        .map_err(map_store_error)?;
    if let Some(audit) = state.audit.as_ref() {
        record_finance_audit(
            audit,
            &user_id,
            "finance.entry.reject",
            &serde_json::json!({ "entry_id": id }),
        );
    }
    Ok(Json(FinanceEntryDecisionResponse {
        updated: rejected,
        status: String::new(),
    }))
}

// ─────────────────── hóa đơn đầu vào / đầu ra ───────────────────

/// `GET /api/finance/invoices?limit=` — sổ hóa đơn, mới nhất trước.
pub(super) async fn finance_invoices_list(
    State(state): State<WebState>,
    jar: CookieJar,
    Query(query): Query<crate::api_types::FinanceInvoicesQuery>,
) -> ApiResult<Json<FinanceInvoicesListResponse>> {
    let user_id = require_user(&state, &jar).await?;
    require_finance_tag(&state, &user_id, FINANCE_READ_TAG)?;
    let limit = query.limit.unwrap_or(100).clamp(1, 500);
    let invoices = state
        .store
        .list_finance_invoices(limit)
        .await
        .map_err(map_store_error)?;
    Ok(Json(FinanceInvoicesListResponse {
        invoices: invoices.into_iter().map(invoice_dto).collect(),
    }))
}

/// `POST /api/finance/invoices` — nhập một hóa đơn (tag `finance-write`). Lưu sổ
/// chứng từ; Bean không phát hành hóa đơn điện tử (D38.8).
pub(super) async fn finance_invoice_create(
    State(state): State<WebState>,
    jar: CookieJar,
    Json(request): Json<FinanceInvoiceCreateRequest>,
) -> ApiResult<Json<FinanceInvoiceDto>> {
    let user_id = require_user(&state, &jar).await?;
    require_finance_tag(&state, &user_id, FINANCE_WRITE_TAG)?;
    let invoice = NewFinanceInvoice {
        kind: request.kind.trim().to_string(),
        symbol: request.symbol.trim().to_string(),
        number: request.number.trim().to_string(),
        partner_tax_id: request.partner_tax_id.trim().to_string(),
        partner_name: request.partner_name.trim().to_string(),
        issue_date: request.issue_date.trim().to_string(),
        currency: request.currency.trim().to_uppercase(),
        net_minor: request.net_minor,
        vat_rate_pct: request.vat_rate_pct,
        total_minor: request.total_minor,
        due_date: request.due_date.trim().to_string(),
        description: request.description.trim().to_string(),
    };
    let created = state
        .store
        .create_finance_invoice(&invoice, &format!("ui:{user_id}"))
        .await
        .map_err(map_store_error)?;
    Ok(Json(invoice_dto(created)))
}

/// `PATCH /api/finance/invoices/{id}` — đổi trạng thái thanh toán (tag
/// `finance-write`); `void` chỉ đánh dấu — hóa đơn gốc vẫn giữ (luật lưu trữ).
pub(super) async fn finance_invoice_set_status(
    State(state): State<WebState>,
    jar: CookieJar,
    Path(id): Path<i64>,
    Json(request): Json<FinanceInvoiceStatusRequest>,
) -> ApiResult<Json<FinanceInvoiceStatusResponse>> {
    let user_id = require_user(&state, &jar).await?;
    require_finance_tag(&state, &user_id, FINANCE_WRITE_TAG)?;
    let status = invoice_status_from_str(&request.status)?;
    let updated = state
        .store
        .set_finance_invoice_status(id, status)
        .await
        .map_err(map_store_error)?;
    Ok(Json(FinanceInvoiceStatusResponse { updated }))
}

// ─────────────────── báo cáo ───────────────────

/// `GET /api/finance/reports/{kind}?period=` — chỉ tính bút toán **đã đăng**;
/// draft không bao giờ vào báo cáo (nguồn chân lý là sổ cái).
pub(super) async fn finance_report(
    State(state): State<WebState>,
    jar: CookieJar,
    Path(kind): Path<String>,
    Query(query): Query<FinanceReportQuery>,
) -> ApiResult<Json<FinanceReportResponse>> {
    let user_id = require_user(&state, &jar).await?;
    require_finance_tag(&state, &user_id, FINANCE_READ_TAG)?;
    let period = query.period.trim().to_string();
    let response = match kind.as_str() {
        "trial_balance" => {
            let rows = state
                .store
                .finance_trial_balance(&period)
                .await
                .map_err(map_store_error)?;
            FinanceReportResponse {
                kind,
                period,
                rows: rows.into_iter().map(report_row_dto).collect(),
                pnl: None,
                budget: Vec::new(),
            }
        }
        "pnl" => {
            let pnl = state
                .store
                .finance_pnl(&period)
                .await
                .map_err(map_store_error)?;
            FinanceReportResponse {
                kind,
                period,
                rows: Vec::new(),
                pnl: Some(FinancePnlDto {
                    period: pnl.period,
                    revenue_base_minor: pnl.revenue_base_minor,
                    expense_base_minor: pnl.expense_base_minor,
                    profit_base_minor: pnl.profit_base_minor,
                }),
                budget: Vec::new(),
            }
        }
        "budget" => {
            let rows = state
                .store
                .finance_budget_vs_actual(&period)
                .await
                .map_err(map_store_error)?;
            FinanceReportResponse {
                kind,
                period,
                rows: Vec::new(),
                pnl: None,
                budget: rows.into_iter().map(budget_dto).collect(),
            }
        }
        other => {
            return Err(ApiFailure::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "unknown_report",
                format!("loại báo cáo lạ: `{other}` — hợp lệ: trial_balance, pnl, budget"),
            ));
        }
    };
    Ok(Json(response))
}

/// `GET /api/finance/aging` — công nợ phải thu/phải trả (hardening M41, D38.9).
/// Chỉ tính hóa đơn unpaid; quy VND theo tỷ giá ngày phát sinh; không lưu DB —
/// tính lại mỗi lần gọi qua cùng hàm thuần `compute_aging` của tool agent.
pub(super) async fn finance_aging(
    State(state): State<WebState>,
    jar: CookieJar,
) -> ApiResult<Json<FinanceAgingResponse>> {
    let user_id = require_user(&state, &jar).await?;
    require_finance_tag(&state, &user_id, FINANCE_READ_TAG)?;
    let invoices = state
        .store
        .list_finance_invoices(500)
        .await
        .map_err(map_store_error)?;
    let fx_map = bean_finance::aging_fx_map(state.store.as_ref(), &invoices)
        .await
        .map_err(map_store_error)?;
    let as_of_date = bean_types::time::today_date_in(&state.config.agent.timezone);
    let report =
        bean_finance::compute_aging(&invoices, as_of_date, &|currency: &str, date: &str| {
            fx_map
                .get(&(currency.to_string(), date.to_string()))
                .copied()
        });
    Ok(Json(FinanceAgingResponse {
        as_of: report.as_of,
        items: report
            .items
            .into_iter()
            .map(|item| FinanceAgingItemDto {
                invoice_id: item.invoice_id,
                side: item.side.to_string(),
                partner_name: item.partner_name,
                symbol: item.symbol,
                number: item.number,
                issue_date: item.issue_date,
                due_date: item.due_date,
                currency: item.currency,
                total_minor: item.total_minor,
                days_overdue: item.days_overdue,
                bucket: item.bucket.to_string(),
                total_base_minor: item.total_base_minor,
            })
            .collect(),
        totals: report
            .totals
            .into_iter()
            .map(|t| FinanceAgingTotalsDto {
                side: t.side.to_string(),
                currency: t.currency,
                count: t.count,
                total_minor: t.total_minor,
                total_base_minor: t.total_base_minor,
            })
            .collect(),
        missing_fx: report.missing_fx,
    }))
}

// Danh mục tài khoản, ngân sách, tỷ giá và kỳ kế toán nằm ở
// `rest_finance_catalog.rs` — tách để giữ trần dòng của test kiến trúc; các
// handler ở đây (entries/invoices/reports) là phần sổ.
