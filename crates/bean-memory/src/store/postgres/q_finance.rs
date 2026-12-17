//! Sổ kế toán (M41) — facade `impl FinanceStore for PostgresStore`.
//!
//! Trait impl phải nằm trọn trong một block nên mỗi method ở đây chỉ là
//! delegation mỏng 1–2 dòng gọi hàm tự do nhận `&DbPool` — SQL thật nằm ở các
//! file nhóm nghiệp vụ (trần 300 dòng/query file của test kiến trúc vẫn giữ
//! được), mirror pattern `q_bw.rs`:
//!
//! ```text
//! q_finance.rs            facade: impl FinanceStore (delegation)
//! ├─ q_finance_accounts.rs  danh mục, kỳ, tỷ giá
//! ├─ q_finance_entries.rs   bút toán nháp/posted
//! ├─ q_finance_invoices.rs  hóa đơn đầu vào/đầu ra
//! ├─ q_finance_reports.rs   cân đối, lãi/lỗ, ngân sách
//! └─ q_finance_rows.rs      map hàng → kiểu domain
//! ```
//!
//! Ngữ nghĩa phải **khớp bản in-memory** (`memory_finance.rs`): mọi validate đi
//! qua [`crate::store::finance_rules`] — một nguồn chân lý cho cả hai bản, nên
//! không thể có "bản memory nhận bút toán lệch còn PostgreSQL từ chối" (hay
//! ngược lại). Hợp đồng này được test contract trong `tests/finance.rs` canh.

use async_trait::async_trait;

use super::PostgresStore;
use super::q_finance_accounts;
use super::q_finance_entries;
use super::q_finance_invoices;
use super::q_finance_reports;
use crate::store::types::{
    FinanceAccount, FinanceBudgetVsActual, FinanceEntryStatus, FinanceInvoice,
    FinanceInvoiceStatus, FinanceJournalEntry, FinancePeriod, FinancePnl, FinanceReportRow,
    NewFinanceAccount, NewFinanceInvoice, NewJournalEntry, StoreError,
};
use crate::traits::traits::FinanceStore;

#[async_trait]
impl FinanceStore for PostgresStore {
    async fn list_finance_accounts(&self) -> Result<Vec<FinanceAccount>, StoreError> {
        q_finance_accounts::list_finance_accounts(&self.pool).await
    }

    async fn upsert_finance_account(&self, account: &NewFinanceAccount) -> Result<(), StoreError> {
        q_finance_accounts::upsert_finance_account(&self.pool, account).await
    }

    async fn set_finance_account_active(
        &self,
        code: &str,
        active: bool,
    ) -> Result<bool, StoreError> {
        q_finance_accounts::set_finance_account_active(&self.pool, code, active).await
    }

    async fn list_finance_periods(&self) -> Result<Vec<FinancePeriod>, StoreError> {
        q_finance_accounts::list_finance_periods(&self.pool).await
    }

    async fn close_finance_period(&self, period: &str) -> Result<bool, StoreError> {
        q_finance_accounts::close_finance_period(&self.pool, period).await
    }

    async fn set_finance_fx_rate(
        &self,
        currency: &str,
        rate_date: &str,
        rate_scaled: i64,
    ) -> Result<(), StoreError> {
        q_finance_accounts::set_finance_fx_rate(&self.pool, currency, rate_date, rate_scaled).await
    }

    async fn get_finance_fx_rate(
        &self,
        currency: &str,
        rate_date: &str,
    ) -> Result<Option<i64>, StoreError> {
        q_finance_accounts::get_finance_fx_rate(&self.pool, currency, rate_date).await
    }

    async fn create_finance_entry_draft(
        &self,
        entry: &NewJournalEntry,
        created_by: &str,
    ) -> Result<FinanceJournalEntry, StoreError> {
        q_finance_entries::create_finance_entry_draft(&self.pool, entry, created_by).await
    }

    async fn list_finance_entries(
        &self,
        status: Option<FinanceEntryStatus>,
        limit: u32,
    ) -> Result<Vec<FinanceJournalEntry>, StoreError> {
        q_finance_entries::list_finance_entries(&self.pool, status, limit).await
    }

    async fn approve_finance_entry(&self, id: i64, approved_by: &str) -> Result<bool, StoreError> {
        q_finance_entries::approve_finance_entry(&self.pool, id, approved_by).await
    }

    async fn reject_finance_entry(&self, id: i64) -> Result<bool, StoreError> {
        q_finance_entries::reject_finance_entry(&self.pool, id).await
    }

    async fn list_finance_invoices(&self, limit: u32) -> Result<Vec<FinanceInvoice>, StoreError> {
        q_finance_invoices::list_finance_invoices(&self.pool, limit).await
    }

    async fn create_finance_invoice(
        &self,
        invoice: &NewFinanceInvoice,
        created_by: &str,
    ) -> Result<FinanceInvoice, StoreError> {
        q_finance_invoices::create_finance_invoice(&self.pool, invoice, created_by).await
    }

    async fn set_finance_invoice_status(
        &self,
        id: i64,
        status: FinanceInvoiceStatus,
    ) -> Result<bool, StoreError> {
        q_finance_invoices::set_finance_invoice_status(&self.pool, id, status).await
    }

    async fn finance_trial_balance(
        &self,
        period: &str,
    ) -> Result<Vec<FinanceReportRow>, StoreError> {
        q_finance_reports::finance_trial_balance(&self.pool, period).await
    }

    async fn finance_pnl(&self, period: &str) -> Result<FinancePnl, StoreError> {
        q_finance_reports::finance_pnl(&self.pool, period).await
    }

    async fn set_finance_budget(
        &self,
        period: &str,
        account_code: &str,
        amount_base_minor: i64,
    ) -> Result<(), StoreError> {
        q_finance_reports::set_finance_budget(&self.pool, period, account_code, amount_base_minor)
            .await
    }

    async fn finance_budget_vs_actual(
        &self,
        period: &str,
    ) -> Result<Vec<FinanceBudgetVsActual>, StoreError> {
        q_finance_reports::finance_budget_vs_actual(&self.pool, period).await
    }
}
