//! Handler REST **danh mục kế toán** (M41, tách khỏi `rest_finance.rs` để giữ
//! trần dòng của test kiến trúc): tài khoản, ngân sách, tỷ giá, kỳ kế toán.
//!
//! Ranh giới bảo mật (nhất quán doc của `rest_finance.rs`):
//! * Đọc (`GET`): tag `finance-read`.
//! * Ghi ngân sách: tag `finance-write` — chỉ là hạn mức, không phải sổ.
//! * Danh mục tài khoản, tỷ giá: admin (không step-up) — cấu hình nghiệp vụ,
//!   không phải chuyển sổ; sai tỷ giá vẫn quản trị vì làm sai quy VND của bút
//!   toán mới (D38.2).
//! * **Chốt kỳ**: admin + step-up mật khẩu — hành động một chiều như đăng sổ
//!   (D38.6); kỳ chốt chặn mọi ghi mới, không có API "mở lại kỳ".

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum_extra::extract::cookie::CookieJar;
use bean_memory::{FinanceAccountKind, FinancePeriod, FinancePeriodStatus, NewFinanceAccount};
use bean_types::config::{FINANCE_READ_TAG, FINANCE_WRITE_TAG};

use crate::api_types::{
    FinanceAccountActiveRequest, FinanceAccountActiveResponse, FinanceAccountDto,
    FinanceAccountUpsertRequest, FinanceAccountsListResponse, FinanceBudgetPutRequest,
    FinanceBudgetPutResponse, FinanceEntryDecisionRequest, FinanceFxRateDto,
    FinanceFxRatePutRequest, FinanceFxRatePutResponse, FinanceFxRateQuery, FinanceFxRateResponse,
    FinancePeriodCloseResponse, FinancePeriodDto, FinancePeriodsListResponse,
};

use super::rest_finance::{map_store_error, record_finance_audit, require_finance_tag};
use super::rest_settings::{peer_ip, require_admin, step_up};
use super::{ApiFailure, ApiResult, WebState, require_user};

fn kind_from_str(raw: &str) -> Result<FinanceAccountKind, ApiFailure> {
    match raw {
        "asset" => Ok(FinanceAccountKind::Asset),
        "liability" => Ok(FinanceAccountKind::Liability),
        "equity" => Ok(FinanceAccountKind::Equity),
        "revenue" => Ok(FinanceAccountKind::Revenue),
        "expense" => Ok(FinanceAccountKind::Expense),
        other => Err(ApiFailure::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_kind",
            format!(
                "loại tài khoản lạ: `{other}` — hợp lệ: asset, liability, equity, revenue, expense"
            ),
        )),
    }
}

#[must_use]
fn account_dto(account: bean_memory::FinanceAccount) -> FinanceAccountDto {
    FinanceAccountDto {
        code: account.code,
        name: account.name,
        kind: account.kind.as_str().to_string(),
        parent_code: account.parent_code,
        ifrs_map: account.ifrs_map,
        active: account.active,
        created_at: account.created_at,
    }
}

#[must_use]
fn period_dto(period: FinancePeriod) -> FinancePeriodDto {
    FinancePeriodDto {
        period: period.period,
        status: match period.status {
            FinancePeriodStatus::Open => "open",
            FinancePeriodStatus::Closed => "closed",
        }
        .to_string(),
    }
}

// ─────────────────── danh mục tài khoản ───────────────────

/// `GET /api/finance/accounts` — danh mục, sort theo mã (store đảm bảo).
pub(super) async fn finance_accounts_list(
    State(state): State<WebState>,
    jar: CookieJar,
) -> ApiResult<Json<FinanceAccountsListResponse>> {
    let user_id = require_user(&state, &jar).await?;
    require_finance_tag(&state, &user_id, FINANCE_READ_TAG)?;
    let accounts = state
        .store
        .list_finance_accounts()
        .await
        .map_err(map_store_error)?;
    Ok(Json(FinanceAccountsListResponse {
        accounts: accounts.into_iter().map(account_dto).collect(),
    }))
}

/// `PUT /api/finance/accounts` — thêm/sửa một tài khoản (admin). Không có đường
/// xoá — danh mục là dữ liệu pháp lý; tắt qua cờ `active`.
pub(super) async fn finance_account_upsert(
    State(state): State<WebState>,
    jar: CookieJar,
    Json(request): Json<FinanceAccountUpsertRequest>,
) -> ApiResult<Json<FinanceAccountsListResponse>> {
    let user_id = require_user(&state, &jar).await?;
    require_admin(&state, &user_id)?;
    let kind = kind_from_str(&request.kind)?;
    let account = NewFinanceAccount {
        code: request.code.trim().to_string(),
        name: request.name.trim().to_string(),
        kind,
        parent_code: request.parent_code.trim().to_string(),
        ifrs_map: request.ifrs_map.trim().to_string(),
    };
    state
        .store
        .upsert_finance_account(&account)
        .await
        .map_err(map_store_error)?;
    let accounts = state
        .store
        .list_finance_accounts()
        .await
        .map_err(map_store_error)?;
    Ok(Json(FinanceAccountsListResponse {
        accounts: accounts.into_iter().map(account_dto).collect(),
    }))
}

/// `PUT /api/finance/accounts/{code}/active` — bật/tắt nhận bút toán (admin).
pub(super) async fn finance_account_set_active(
    State(state): State<WebState>,
    jar: CookieJar,
    Path(code): Path<String>,
    Json(request): Json<FinanceAccountActiveRequest>,
) -> ApiResult<Json<FinanceAccountActiveResponse>> {
    let user_id = require_user(&state, &jar).await?;
    require_admin(&state, &user_id)?;
    let updated = state
        .store
        .set_finance_account_active(code.trim(), request.active)
        .await
        .map_err(map_store_error)?;
    Ok(Json(FinanceAccountActiveResponse { updated }))
}

// ─────────────────── ngân sách ───────────────────

/// `PUT /api/finance/budgets` — ghi hạn mức ngân sách một kỳ/tài khoản (UPSERT,
/// tag `finance-write`).
pub(super) async fn finance_budget_put(
    State(state): State<WebState>,
    jar: CookieJar,
    Json(request): Json<FinanceBudgetPutRequest>,
) -> ApiResult<Json<FinanceBudgetPutResponse>> {
    let user_id = require_user(&state, &jar).await?;
    require_finance_tag(&state, &user_id, FINANCE_WRITE_TAG)?;
    state
        .store
        .set_finance_budget(
            request.period.trim(),
            request.account_code.trim(),
            request.amount_base_minor,
        )
        .await
        .map_err(map_store_error)?;
    Ok(Json(FinanceBudgetPutResponse { ok: true }))
}

// ─────────────────── tỷ giá (D38.2) ───────────────────

/// `GET /api/finance/fx?currency=&date=` — tra tỷ giá một ngày; VND tự trả 10⁴
/// (1.0) từ tầng store.
pub(super) async fn finance_fx_get(
    State(state): State<WebState>,
    jar: CookieJar,
    Query(query): Query<FinanceFxRateQuery>,
) -> ApiResult<Json<FinanceFxRateResponse>> {
    let user_id = require_user(&state, &jar).await?;
    require_finance_tag(&state, &user_id, FINANCE_READ_TAG)?;
    let rate = state
        .store
        .get_finance_fx_rate(query.currency.trim(), query.date.trim())
        .await
        .map_err(map_store_error)?;
    Ok(Json(FinanceFxRateResponse {
        rate: rate.map(|rate_scaled| FinanceFxRateDto {
            currency: query.currency.trim().to_uppercase(),
            rate_date: query.date.trim().to_string(),
            rate_scaled,
            created_at: String::new(),
        }),
    }))
}

/// `PUT /api/finance/fx` — ghi tỷ giá một ngày (admin, UPSERT). Sai tỷ giá làm
/// sai quy VND của bút toán mới nên là thao tác quản trị.
pub(super) async fn finance_fx_put(
    State(state): State<WebState>,
    jar: CookieJar,
    Json(request): Json<FinanceFxRatePutRequest>,
) -> ApiResult<Json<FinanceFxRatePutResponse>> {
    let user_id = require_user(&state, &jar).await?;
    require_admin(&state, &user_id)?;
    state
        .store
        .set_finance_fx_rate(
            request.currency.trim().to_uppercase().as_str(),
            request.rate_date.trim(),
            request.rate_scaled,
        )
        .await
        .map_err(map_store_error)?;
    Ok(Json(FinanceFxRatePutResponse { ok: true }))
}

// ─────────────────── kỳ kế toán ───────────────────

/// `GET /api/finance/periods` — danh sách kỳ, tăng dần.
pub(super) async fn finance_periods_list(
    State(state): State<WebState>,
    jar: CookieJar,
) -> ApiResult<Json<FinancePeriodsListResponse>> {
    let user_id = require_user(&state, &jar).await?;
    require_finance_tag(&state, &user_id, FINANCE_READ_TAG)?;
    let periods = state
        .store
        .list_finance_periods()
        .await
        .map_err(map_store_error)?;
    Ok(Json(FinancePeriodsListResponse {
        periods: periods.into_iter().map(period_dto).collect(),
    }))
}

/// `POST /api/finance/periods/{period}/close` — chốt kỳ: admin + step-up mật
/// khẩu (hành động một chiều như đăng sổ — kỳ chốt chặn mọi ghi mới; bút toán
/// đã đăng vẫn đọc được cho báo cáo).
pub(super) async fn finance_period_close(
    State(state): State<WebState>,
    peer: Option<axum::Extension<axum::extract::connect_info::ConnectInfo<std::net::SocketAddr>>>,
    jar: CookieJar,
    Path(period): Path<String>,
    Json(request): Json<FinanceEntryDecisionRequest>,
) -> ApiResult<Json<FinancePeriodCloseResponse>> {
    let user_id = require_user(&state, &jar).await?;
    require_admin(&state, &user_id)?;
    step_up(&state, &request.password, peer_ip(&peer))?;
    let closed = state
        .store
        .close_finance_period(period.trim())
        .await
        .map_err(map_store_error)?;
    if let Some(audit) = state.audit.as_ref() {
        record_finance_audit(
            audit,
            &user_id,
            "finance.period.close",
            &serde_json::json!({ "period": period.trim() }),
        );
    }
    Ok(Json(FinancePeriodCloseResponse { closed }))
}
