//! Danh mục tài khoản, kỳ kế toán và tỷ giá — bảng `fin_accounts`, `fin_periods`,
//! `fin_fx_rates` (M41). Hàm tự do nhận `&DbPool`; facade `q_finance.rs` delegate.
//!
//! Luật validate đi qua [`crate::store::finance_rules`] — cùng nguồn với bản
//! in-memory, test contract canh trên cả hai.

use bean_db::DbPool;
use bean_types::config::{FINANCE_BASE_CURRENCY, FINANCE_FX_SCALE};
use sqlx::Row;

use super::q_finance_rows::account_from_row;
use crate::store::finance_rules::{validate_account_code, validate_currency, validate_date};
use crate::store::shared::now_rfc3339;
use crate::store::types::{
    FinanceAccount, FinancePeriod, FinancePeriodStatus, NewFinanceAccount, StoreError,
};

pub(super) async fn list_finance_accounts(
    pool: &DbPool,
) -> Result<Vec<FinanceAccount>, StoreError> {
    let rows = sqlx::query(
        "SELECT code, name, kind, parent_code, ifrs_map, active, created_at \
         FROM fin_accounts ORDER BY code",
    )
    .fetch_all(pool)
    .await?;
    rows.iter().map(account_from_row).collect()
}

pub(super) async fn upsert_finance_account(
    pool: &DbPool,
    account: &NewFinanceAccount,
) -> Result<(), StoreError> {
    // Validate giống bản memory — cùng luật, cùng thông điệp.
    let code = validate_account_code(&account.code)?;
    let name = account.name.trim();
    if name.is_empty() || name.chars().count() > 200 {
        return Err(StoreError::Validation(
            "tên tài khoản không được rỗng hoặc quá 200 ký tự".into(),
        ));
    }
    let parent = if account.parent_code.trim().is_empty() {
        String::new()
    } else {
        validate_account_code(&account.parent_code)?
    };
    if !parent.is_empty() {
        let parent_exists = sqlx::query("SELECT 1 AS one FROM fin_accounts WHERE code = $1")
            .bind(&parent)
            .fetch_optional(pool)
            .await?;
        if parent_exists.is_none() {
            return Err(StoreError::Validation(format!(
                "tài khoản cha `{parent}` chưa có trong danh mục"
            )));
        }
    }
    // UPSERT giữ nguyên `active` và `created_at` của bản ghi cũ — sửa danh mục
    // không được âm thầm bật lại tài khoản đã tắt.
    sqlx::query(
        "INSERT INTO fin_accounts (code, name, kind, parent_code, ifrs_map, active, created_at) \
         VALUES ($1, $2, $3, $4, $5, 1, $6) \
         ON CONFLICT (code) DO UPDATE \
         SET name = $2, kind = $3, parent_code = $4, ifrs_map = $5",
    )
    .bind(&code)
    .bind(name)
    .bind(account.kind.as_str())
    .bind(&parent)
    .bind(account.ifrs_map.trim())
    .bind(now_rfc3339())
    .execute(pool)
    .await?;
    Ok(())
}

pub(super) async fn set_finance_account_active(
    pool: &DbPool,
    code: &str,
    active: bool,
) -> Result<bool, StoreError> {
    let changed = sqlx::query("UPDATE fin_accounts SET active = $2 WHERE code = $1")
        .bind(code)
        .bind(i32::from(active))
        .execute(pool)
        .await?
        .rows_affected();
    Ok(changed > 0)
}

pub(super) async fn list_finance_periods(pool: &DbPool) -> Result<Vec<FinancePeriod>, StoreError> {
    let rows = sqlx::query("SELECT period, status FROM fin_periods ORDER BY period")
        .fetch_all(pool)
        .await?;
    Ok(rows
        .iter()
        .map(|row| FinancePeriod {
            period: row.get("period"),
            status: FinancePeriodStatus::from_str_raw(row.get::<String, _>("status").as_str()),
        })
        .collect())
}

pub(super) async fn close_finance_period(pool: &DbPool, period: &str) -> Result<bool, StoreError> {
    let changed = sqlx::query(
        "UPDATE fin_periods SET status = 'closed' \
         WHERE period = $1 AND status = 'open'",
    )
    .bind(period)
    .execute(pool)
    .await?
    .rows_affected();
    Ok(changed > 0)
}

pub(super) async fn set_finance_fx_rate(
    pool: &DbPool,
    currency: &str,
    rate_date: &str,
    rate_scaled: i64,
) -> Result<(), StoreError> {
    if currency.trim() == FINANCE_BASE_CURRENCY {
        return Err(StoreError::Validation(format!(
            "không ghi tỷ giá cho tiền chức năng {FINANCE_BASE_CURRENCY}"
        )));
    }
    validate_currency(currency)?;
    let date = validate_date(rate_date, "ngày tỷ giá")?;
    if rate_scaled <= 0 {
        return Err(StoreError::Validation(
            "tỷ giá phải là số dương (đã scale 10^4)".into(),
        ));
    }
    sqlx::query(
        "INSERT INTO fin_fx_rates (currency, rate_date, rate_scaled, created_at) \
         VALUES ($1, $2, $3, $4) \
         ON CONFLICT (currency, rate_date) DO UPDATE SET rate_scaled = $3",
    )
    .bind(currency.trim())
    .bind(&date)
    .bind(rate_scaled)
    .bind(now_rfc3339())
    .execute(pool)
    .await?;
    Ok(())
}

pub(super) async fn get_finance_fx_rate(
    pool: &DbPool,
    currency: &str,
    rate_date: &str,
) -> Result<Option<i64>, StoreError> {
    if currency.trim() == FINANCE_BASE_CURRENCY {
        return Ok(Some(FINANCE_FX_SCALE));
    }
    let row =
        sqlx::query("SELECT rate_scaled FROM fin_fx_rates WHERE currency = $1 AND rate_date = $2")
            .bind(currency.trim())
            .bind(rate_date.trim())
            .fetch_optional(pool)
            .await?;
    Ok(row.map(|row| row.get::<i64, _>("rate_scaled")))
}
