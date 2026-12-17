//! Hóa đơn đầu vào/đầu ra — bảng `fin_invoices` (M41). Hàm tự do nhận `&DbPool`;
//! facade `q_finance.rs` delegate.
//!
//! Chứng từ chỉ nhập một lần (UNIQUE kind+symbol+number); store TỰ TÍNH thuế từ
//! net × mức rồi kiểm tổng tiền — số lệch phải lộ ra, không nuốt im lặng (D38.4).

use bean_db::DbPool;
use sqlx::Row;

use super::q_finance_rows::invoice_from_row;
use crate::store::finance_rules::{
    DESCRIPTION_MAX, SYMBOL_MAX, expected_vat, validate_currency, validate_date, validate_tax_id,
    validate_vat_rate,
};
use crate::store::shared::now_rfc3339;
use crate::store::types::{FinanceInvoice, FinanceInvoiceStatus, NewFinanceInvoice, StoreError};

pub(super) async fn list_finance_invoices(
    pool: &DbPool,
    limit: u32,
) -> Result<Vec<FinanceInvoice>, StoreError> {
    let rows = sqlx::query(
        "SELECT id, kind, symbol, number, partner_tax_id, partner_name, issue_date, currency, \
         net_minor, vat_rate_pct, vat_minor, total_minor, due_date, status, description, \
         created_by, created_at FROM fin_invoices \
         ORDER BY id DESC LIMIT $1",
    )
    .bind(i64::from(limit))
    .fetch_all(pool)
    .await?;
    Ok(rows.iter().map(invoice_from_row).collect())
}

pub(super) async fn create_finance_invoice(
    pool: &DbPool,
    invoice: &NewFinanceInvoice,
    created_by: &str,
) -> Result<FinanceInvoice, StoreError> {
    // Validate giống bản memory từng dòng một — cùng luật, cùng thông điệp.
    let kind = invoice.kind.trim().to_ascii_lowercase();
    if kind != "buy" && kind != "sell" {
        return Err(StoreError::Validation(
            "loại hóa đơn chỉ nhận `buy` (đầu vào) hoặc `sell` (đầu ra)".into(),
        ));
    }
    let symbol = invoice.symbol.trim();
    let number = invoice.number.trim();
    if symbol.is_empty() || symbol.chars().count() > SYMBOL_MAX {
        return Err(StoreError::Validation(
            "ký hiệu hóa đơn không được rỗng hoặc quá 32 ký tự".into(),
        ));
    }
    if number.is_empty() || number.chars().count() > SYMBOL_MAX {
        return Err(StoreError::Validation(
            "số hóa đơn không được rỗng hoặc quá 32 ký tự".into(),
        ));
    }
    let tax_id = validate_tax_id(&invoice.partner_tax_id)?;
    let issue_date = validate_date(&invoice.issue_date, "ngày hóa đơn")?;
    let due_date = if invoice.due_date.trim().is_empty() {
        String::new()
    } else {
        validate_date(&invoice.due_date, "hạn thanh toán")?
    };
    validate_currency(&invoice.currency)?;
    validate_vat_rate(invoice.vat_rate_pct)?;
    if invoice.net_minor < 0 || invoice.total_minor < 0 {
        return Err(StoreError::Validation(
            "số tiền hóa đơn không được âm".into(),
        ));
    }
    let vat_minor = expected_vat(invoice.net_minor, invoice.vat_rate_pct);
    if invoice.total_minor != invoice.net_minor + vat_minor {
        return Err(StoreError::Validation(format!(
            "tổng tiền không khớp: net {} + thuế GTGT {}% (={}) ≠ tổng {}",
            invoice.net_minor, invoice.vat_rate_pct, vat_minor, invoice.total_minor
        )));
    }
    if invoice.description.chars().count() > DESCRIPTION_MAX {
        return Err(StoreError::Validation(
            "diễn giải hóa đơn quá 500 ký tự".into(),
        ));
    }
    let duplicate = sqlx::query(
        "SELECT 1 AS one FROM fin_invoices WHERE kind = $1 AND symbol = $2 AND number = $3",
    )
    .bind(&kind)
    .bind(symbol)
    .bind(number)
    .fetch_optional(pool)
    .await?;
    if duplicate.is_some() {
        return Err(StoreError::Validation(format!(
            "hóa đơn {kind} {symbol}-{number} đã có trong sổ — không nhập trùng"
        )));
    }

    let row = sqlx::query(
        "INSERT INTO fin_invoices \
         (kind, symbol, number, partner_tax_id, partner_name, issue_date, currency, \
          net_minor, vat_rate_pct, vat_minor, total_minor, due_date, status, description, \
          created_by, created_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, 'unpaid', $13, $14, $15) \
         RETURNING id, created_at",
    )
    .bind(&kind)
    .bind(symbol)
    .bind(number)
    .bind(&tax_id)
    .bind(invoice.partner_name.trim())
    .bind(&issue_date)
    .bind(invoice.currency.trim())
    .bind(invoice.net_minor)
    .bind(invoice.vat_rate_pct)
    .bind(vat_minor)
    .bind(invoice.total_minor)
    .bind(&due_date)
    .bind(invoice.description.trim())
    .bind(created_by)
    .bind(now_rfc3339())
    .fetch_one(pool)
    .await?;

    Ok(FinanceInvoice {
        id: row.get("id"),
        kind,
        symbol: symbol.to_string(),
        number: number.to_string(),
        partner_tax_id: tax_id,
        partner_name: invoice.partner_name.trim().to_string(),
        issue_date,
        currency: invoice.currency.trim().to_string(),
        net_minor: invoice.net_minor,
        vat_rate_pct: invoice.vat_rate_pct,
        vat_minor,
        total_minor: invoice.total_minor,
        due_date,
        status: FinanceInvoiceStatus::Unpaid,
        description: invoice.description.trim().to_string(),
        created_by: created_by.to_string(),
        created_at: row.get("created_at"),
    })
}

pub(super) async fn set_finance_invoice_status(
    pool: &DbPool,
    id: i64,
    status: FinanceInvoiceStatus,
) -> Result<bool, StoreError> {
    let changed = sqlx::query("UPDATE fin_invoices SET status = $2 WHERE id = $1")
        .bind(id)
        .bind(status.as_str())
        .execute(pool)
        .await?
        .rows_affected();
    Ok(changed > 0)
}
