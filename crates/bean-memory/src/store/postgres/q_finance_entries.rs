//! Bút toán nhật ký — bảng `fin_journal_entries` + `fin_journal_lines` (M41).
//! Hàm tự do nhận `&DbPool`; facade `q_finance.rs` delegate.
//!
//! Bất biến: bút toán + dòng ghi trong **một transaction**; `amount_base_minor`
//! tính một lần qua luật dùng chung rồi lưu cứng; duyệt khoá hàng (`FOR UPDATE`)
//! nên hai người duyệt song song chỉ một người thắng; posted không có đường xoá.

use std::collections::HashMap;

use bean_db::DbPool;
use sqlx::Row;

use super::q_finance_rows::{entry_from_row, line_from_row};
use crate::store::finance_rules::{DESCRIPTION_MAX, check_balanced, compute_entry_lines};
use crate::store::shared::now_rfc3339;
use crate::store::types::{
    FinanceEntryStatus, FinanceJournalEntry, FinanceJournalLine, FinancePeriodStatus,
    NewJournalEntry, StoreError,
};

pub(super) async fn create_finance_entry_draft(
    pool: &DbPool,
    entry: &NewJournalEntry,
    created_by: &str,
) -> Result<FinanceJournalEntry, StoreError> {
    let date = crate::store::finance_rules::validate_date(&entry.entry_date, "ngày chứng từ")?;
    let period = date[..7].to_string();
    let description = entry.description.trim();
    if description.chars().count() > DESCRIPTION_MAX {
        return Err(StoreError::Validation(
            "diễn giải bút toán quá 500 ký tự".into(),
        ));
    }

    // Kỳ mới xuất hiện tự nhiên là `open`; kỳ đã chốt chặn ghi mới.
    sqlx::query(
        "INSERT INTO fin_periods (period, status) VALUES ($1, 'open') \
         ON CONFLICT (period) DO NOTHING",
    )
    .bind(&period)
    .execute(pool)
    .await?;
    let period_row = sqlx::query("SELECT status FROM fin_periods WHERE period = $1")
        .bind(&period)
        .fetch_one(pool)
        .await?;
    if FinancePeriodStatus::from_str_raw(period_row.get::<String, _>("status").as_str())
        == FinancePeriodStatus::Closed
    {
        return Err(StoreError::Validation(format!(
            "kỳ {period} đã chốt — không nhận bút toán mới"
        )));
    }

    // Lấy trước bảng tra (danh mục + tỷ giá ngày chứng từ) rồi đưa vào luật dùng
    // chung qua closure đồng bộ — compute_entry_lines giữ nguyên chữ ký cho cả
    // hai bản cài đặt (bản memory tra map trong bộ nhớ cùng kiểu chữ ký).
    let accounts: HashMap<String, bool> = sqlx::query("SELECT code, active FROM fin_accounts")
        .fetch_all(pool)
        .await?
        .iter()
        .map(|row| {
            (
                row.get::<String, _>("code"),
                row.get::<i32, _>("active") != 0,
            )
        })
        .collect();
    let fx: HashMap<String, i64> =
        sqlx::query("SELECT currency, rate_scaled FROM fin_fx_rates WHERE rate_date = $1")
            .bind(&date)
            .fetch_all(pool)
            .await?
            .iter()
            .map(|row| {
                (
                    row.get::<String, _>("currency"),
                    row.get::<i64, _>("rate_scaled"),
                )
            })
            .collect();

    let computed = compute_entry_lines(
        entry,
        &date,
        &mut |currency, _day| Ok(fx.get(currency).copied()),
        &mut |code| Ok(accounts.get(code).map_or((false, false), |a| (true, *a))),
    )?;
    check_balanced(&computed)?;

    // Bút toán + dòng trong MỘT transaction — không bao giờ có nửa bản ghi.
    let mut tx = pool.begin().await?;
    let entry_row = sqlx::query(
        "INSERT INTO fin_journal_entries \
         (entry_date, period, description, status, created_by, approved_by, approved_at, \
          source, created_at) \
         VALUES ($1, $2, $3, 'draft', $4, '', '', $5, $6) \
         RETURNING id, created_at",
    )
    .bind(&date)
    .bind(&period)
    .bind(description)
    .bind(created_by)
    .bind(entry.source.trim())
    .bind(now_rfc3339())
    .fetch_one(&mut *tx)
    .await?;
    let entry_id: i64 = entry_row.get("id");
    let created_at: String = entry_row.get("created_at");

    let mut lines = Vec::with_capacity(computed.len());
    for computed_line in &computed {
        let line_row = sqlx::query(
            "INSERT INTO fin_journal_lines \
             (entry_id, account_code, currency, amount_minor, side, rate_scaled, \
              amount_base_minor) \
             VALUES ($1, $2, $3, $4, $5, $6, $7) RETURNING id",
        )
        .bind(entry_id)
        .bind(&computed_line.line.account_code)
        .bind(&computed_line.line.currency)
        .bind(computed_line.line.amount_minor)
        .bind(computed_line.line.side.as_str())
        .bind(computed_line.rate_scaled)
        .bind(computed_line.amount_base_minor)
        .fetch_one(&mut *tx)
        .await?;
        lines.push(FinanceJournalLine {
            id: line_row.get("id"),
            entry_id,
            account_code: computed_line.line.account_code.clone(),
            currency: computed_line.line.currency.clone(),
            amount_minor: computed_line.line.amount_minor,
            side: computed_line.line.side,
            rate_scaled: computed_line.rate_scaled,
            amount_base_minor: computed_line.amount_base_minor,
        });
    }
    tx.commit().await?;

    Ok(FinanceJournalEntry {
        id: entry_id,
        entry_date: date,
        period,
        description: description.to_string(),
        status: FinanceEntryStatus::Draft,
        created_by: created_by.to_string(),
        approved_by: String::new(),
        approved_at: String::new(),
        source: entry.source.trim().to_string(),
        created_at,
        lines,
    })
}

pub(super) async fn list_finance_entries(
    pool: &DbPool,
    status: Option<FinanceEntryStatus>,
    limit: u32,
) -> Result<Vec<FinanceJournalEntry>, StoreError> {
    // Mới nhất trước như bản memory (insert(0) + take(limit)).
    let entries = if let Some(status) = status {
        sqlx::query(
            "SELECT id, entry_date, period, description, status, created_by, approved_by, \
             approved_at, source, created_at FROM fin_journal_entries \
             WHERE status = $1 ORDER BY id DESC LIMIT $2",
        )
        .bind(status.as_str())
        .bind(i64::from(limit))
        .fetch_all(pool)
        .await?
    } else {
        sqlx::query(
            "SELECT id, entry_date, period, description, status, created_by, approved_by, \
             approved_at, source, created_at FROM fin_journal_entries \
             ORDER BY id DESC LIMIT $1",
        )
        .bind(i64::from(limit))
        .fetch_all(pool)
        .await?
    };
    // N+1 dòng: limit chặn trên (mặc định vài chục), giữ literal tĩnh — chấp nhận
    // được và đơn giản hơn SQL động với IN (…).
    let mut result = Vec::with_capacity(entries.len());
    for row in &entries {
        let mut record = entry_from_row(row);
        let line_rows = sqlx::query(
            "SELECT id, entry_id, account_code, currency, amount_minor, side, rate_scaled, \
             amount_base_minor FROM fin_journal_lines WHERE entry_id = $1 ORDER BY id",
        )
        .bind(record.id)
        .fetch_all(pool)
        .await?;
        for line_row in &line_rows {
            record.lines.push(line_from_row(line_row)?);
        }
        result.push(record);
    }
    Ok(result)
}

pub(super) async fn approve_finance_entry(
    pool: &DbPool,
    id: i64,
    approved_by: &str,
) -> Result<bool, StoreError> {
    // Khoá hàng trong transaction: đọc trạng thái + kỳ, rồi cập nhật — hai người
    // duyệt song song chỉ một người thắng, kỳ chốt không bị lọt.
    let mut tx = pool.begin().await?;
    let Some(row) =
        sqlx::query("SELECT period, status FROM fin_journal_entries WHERE id = $1 FOR UPDATE")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?
    else {
        return Ok(false);
    };
    if FinanceEntryStatus::from_str_raw(row.get::<String, _>("status").as_str())
        == FinanceEntryStatus::Posted
    {
        return Ok(false);
    }
    let period = row.get::<String, _>("period");
    let period_closed = sqlx::query("SELECT status FROM fin_periods WHERE period = $1")
        .bind(&period)
        .fetch_optional(&mut *tx)
        .await?
        .is_some_and(|row| {
            FinancePeriodStatus::from_str_raw(row.get::<String, _>("status").as_str())
                == FinancePeriodStatus::Closed
        });
    if period_closed {
        return Err(StoreError::Validation(format!(
            "kỳ {period} đã chốt — không duyệt được bút toán vào kỳ này"
        )));
    }
    let changed = sqlx::query(
        "UPDATE fin_journal_entries \
         SET status = 'posted', approved_by = $2, approved_at = $3 \
         WHERE id = $1 AND status = 'draft'",
    )
    .bind(id)
    .bind(approved_by)
    .bind(now_rfc3339())
    .execute(&mut *tx)
    .await?
    .rows_affected();
    tx.commit().await?;
    Ok(changed > 0)
}

pub(super) async fn reject_finance_entry(pool: &DbPool, id: i64) -> Result<bool, StoreError> {
    // Chỉ nháp được bỏ; posted không có đường xoá (sai thì bút toán đảo).
    // CASCADE xoá dòng kèm theo.
    let changed = sqlx::query("DELETE FROM fin_journal_entries WHERE id = $1 AND status = 'draft'")
        .bind(id)
        .execute(pool)
        .await?
        .rows_affected();
    Ok(changed > 0)
}
