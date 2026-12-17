//! Tầng đọc hàng cho nhóm sổ kế toán (M41) — mirror `q_social_rows.rs`: sqlx 0.9
//! cần SQL literal tĩnh nên cột SELECT định nghĩa sẵn bằng macro; hàm `*_from_row`
//! map một `PgRow` sang kiểu domain. `q_finance*.rs` dùng chung.

use sqlx::Row;
use sqlx::postgres::PgRow;

use crate::store::types::{
    FinanceAccount, FinanceAccountKind, FinanceEntryStatus, FinanceInvoice, FinanceInvoiceStatus,
    FinanceJournalEntry, FinanceJournalLine, JournalSide, StoreError,
};

/// Map một hàng `fin_accounts` → [`FinanceAccount`]; `kind` lạ là lỗi dữ liệu —
/// danh mục do admin quản, phải lộ ra thay vì quy im lặng.
pub(super) fn account_from_row(row: &PgRow) -> Result<FinanceAccount, StoreError> {
    Ok(FinanceAccount {
        code: row.get("code"),
        name: row.get("name"),
        kind: FinanceAccountKind::parse(row.get::<String, _>("kind").as_str())?,
        parent_code: row.get("parent_code"),
        ifrs_map: row.get("ifrs_map"),
        active: row.get::<i32, _>("active") != 0,
        created_at: row.get("created_at"),
    })
}

/// Map một hàng `fin_journal_lines` → [`FinanceJournalLine`]; `side` lạ là lỗi
/// dữ liệu (cột có CHECK, chỉ xảy ra khi schema bị đổi tay).
pub(super) fn line_from_row(row: &PgRow) -> Result<FinanceJournalLine, StoreError> {
    Ok(FinanceJournalLine {
        id: row.get("id"),
        entry_id: row.get("entry_id"),
        account_code: row.get("account_code"),
        currency: row.get("currency"),
        amount_minor: row.get("amount_minor"),
        side: JournalSide::parse(row.get::<String, _>("side").as_str())?,
        rate_scaled: row.get("rate_scaled"),
        amount_base_minor: row.get("amount_base_minor"),
    })
}

/// Map một hàng `fin_journal_entries` (chưa kèm dòng) → [`FinanceJournalEntry`].
pub(super) fn entry_from_row(row: &PgRow) -> FinanceJournalEntry {
    FinanceJournalEntry {
        id: row.get("id"),
        entry_date: row.get("entry_date"),
        period: row.get("period"),
        description: row.get("description"),
        status: FinanceEntryStatus::from_str_raw(row.get::<String, _>("status").as_str()),
        created_by: row.get("created_by"),
        approved_by: row.get("approved_by"),
        approved_at: row.get("approved_at"),
        source: row.get("source"),
        created_at: row.get("created_at"),
        lines: Vec::new(),
    }
}

/// Map một hàng `fin_invoices` → [`FinanceInvoice`] (infallible: mọi cột NOT NULL
/// có CHECK, `status` lạ quy về `Unpaid` như bản memory).
pub(super) fn invoice_from_row(row: &PgRow) -> FinanceInvoice {
    FinanceInvoice {
        id: row.get("id"),
        kind: row.get("kind"),
        symbol: row.get("symbol"),
        number: row.get("number"),
        partner_tax_id: row.get("partner_tax_id"),
        partner_name: row.get("partner_name"),
        issue_date: row.get("issue_date"),
        currency: row.get("currency"),
        net_minor: row.get("net_minor"),
        vat_rate_pct: row.get("vat_rate_pct"),
        vat_minor: row.get("vat_minor"),
        total_minor: row.get("total_minor"),
        due_date: row.get("due_date"),
        status: FinanceInvoiceStatus::from_str_raw(row.get::<String, _>("status").as_str()),
        description: row.get("description"),
        created_by: row.get("created_by"),
        created_at: row.get("created_at"),
    }
}
