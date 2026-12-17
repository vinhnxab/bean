//! Báo cáo sổ cái — cân đối số phát sinh, lãi/lỗ, ngân sách so thực tế (M41).
//! Chỉ bút toán **đã đăng** (`posted`) vào báo cáo; hàm tự do nhận `&DbPool`;
//! facade `q_finance.rs` delegate.

use bean_db::DbPool;
use sqlx::Row;

use crate::store::finance_rules::{
    actual_from_rows, pnl_from_rows, validate_account_code, validate_period,
};
use crate::store::types::{
    FinanceAccountKind, FinanceBudgetVsActual, FinancePnl, FinanceReportRow, StoreError,
};

/// Cân đối số phát sinh một kỳ, theo tài khoản, chỉ từ bút toán đã đăng.
pub(super) async fn finance_trial_balance(
    pool: &DbPool,
    period: &str,
) -> Result<Vec<FinanceReportRow>, StoreError> {
    let period = validate_period(period)?;
    // SUM cast BIGINT vì SUM(BIGINT) của PostgreSQL trả NUMERIC mà sqlx không
    // map sang i64.
    let rows = sqlx::query(
        "SELECT l.account_code, \
         CAST(COALESCE(SUM(CASE WHEN l.side = 'debit' THEN l.amount_base_minor ELSE 0 END), 0) \
              AS BIGINT) AS debit_base, \
         CAST(COALESCE(SUM(CASE WHEN l.side = 'credit' THEN l.amount_base_minor ELSE 0 END), 0) \
              AS BIGINT) AS credit_base \
         FROM fin_journal_lines l \
         JOIN fin_journal_entries e ON e.id = l.entry_id \
         WHERE e.period = $1 AND e.status = 'posted' \
         GROUP BY l.account_code ORDER BY l.account_code",
    )
    .bind(&period)
    .fetch_all(pool)
    .await?;
    // Danh mục nạp một lần để gắn tên + loại; tài khoản lạ (đã xoá tay khỏi danh
    // mục) giữ tên rỗng + Asset như bản memory.
    let accounts = super::q_finance_accounts::list_finance_accounts(pool).await?;
    let find = |code: &str| accounts.iter().find(|account| account.code == code);
    Ok(rows
        .iter()
        .map(|row| {
            let code = row.get::<String, _>("account_code");
            let account = find(&code);
            FinanceReportRow {
                account_name: account.map_or_else(String::new, |a| a.name.clone()),
                kind: account.map_or(FinanceAccountKind::Asset, |a| a.kind),
                account_code: code,
                debit_base_minor: row.get("debit_base"),
                credit_base_minor: row.get("credit_base"),
            }
        })
        .collect())
}

/// Lãi/lỗ một kỳ (doanh thu − chi phí) — quy tắc gộp dùng chung `pnl_from_rows`.
pub(super) async fn finance_pnl(pool: &DbPool, period: &str) -> Result<FinancePnl, StoreError> {
    let rows = finance_trial_balance(pool, period).await?;
    Ok(pnl_from_rows(period, &rows))
}

pub(super) async fn set_finance_budget(
    pool: &DbPool,
    period: &str,
    account_code: &str,
    amount_base_minor: i64,
) -> Result<(), StoreError> {
    let period = validate_period(period)?;
    let code = validate_account_code(account_code)?;
    let exists = sqlx::query("SELECT 1 AS one FROM fin_accounts WHERE code = $1")
        .bind(&code)
        .fetch_optional(pool)
        .await?;
    if exists.is_none() {
        return Err(StoreError::Validation(format!(
            "tài khoản `{code}` chưa có trong danh mục"
        )));
    }
    if amount_base_minor < 0 {
        return Err(StoreError::Validation("ngân sách không được âm".into()));
    }
    sqlx::query(
        "INSERT INTO fin_budgets (period, account_code, amount_base_minor) \
         VALUES ($1, $2, $3) \
         ON CONFLICT (period, account_code) DO UPDATE SET amount_base_minor = $3",
    )
    .bind(&period)
    .bind(&code)
    .bind(amount_base_minor)
    .execute(pool)
    .await?;
    Ok(())
}

pub(super) async fn finance_budget_vs_actual(
    pool: &DbPool,
    period: &str,
) -> Result<Vec<FinanceBudgetVsActual>, StoreError> {
    let period = validate_period(period)?;
    let rows = finance_trial_balance(pool, &period).await?;
    let budgets = sqlx::query(
        "SELECT account_code, amount_base_minor FROM fin_budgets \
         WHERE period = $1 ORDER BY account_code",
    )
    .bind(&period)
    .fetch_all(pool)
    .await?;
    let accounts = super::q_finance_accounts::list_finance_accounts(pool).await?;
    Ok(budgets
        .iter()
        .map(|row| {
            let code = row.get::<String, _>("account_code");
            let account = accounts.iter().find(|a| a.code == code);
            let actual = actual_from_rows(&code, &rows);
            FinanceBudgetVsActual {
                period: period.clone(),
                account_code: code,
                account_name: account.map_or_else(String::new, |a| a.name.clone()),
                budget_base_minor: row.get("amount_base_minor"),
                actual_base_minor: actual,
            }
        })
        .collect())
}
