//! `FinanceStore` của [`MemoryStore`] — sổ kế toán M41, tách khỏi `memory.rs`
//! cùng mẫu với `memory_social.rs`.
//!
//! Ngữ nghĩa phải **khớp bản PostgreSQL** (`postgres/q_finance.rs`): mọi validate
//! đi qua [`super::finance_rules`] (một nguồn chân lý cho cả hai bản), tính
//! `amount_base_minor` qua cùng hàm `base_minor_for`. Test dùng chung trong
//! `tests/finance.rs` chính là ràng buộc này.

use std::collections::BTreeMap;

use bean_types::config::{FINANCE_BASE_CURRENCY, FINANCE_FX_SCALE};

use super::finance_rules::{
    DESCRIPTION_MAX, NAME_MAX, SYMBOL_MAX, actual_from_rows, check_balanced, compute_entry_lines,
    expected_vat, pnl_from_rows, validate_account_code, validate_currency, validate_date,
    validate_period, validate_tax_id, validate_vat_rate,
};
use super::memory::MemoryStore;
use super::shared::now_rfc3339;
use super::types::{
    FinanceAccount, FinanceAccountKind, FinanceBudgetVsActual, FinanceEntryStatus, FinanceInvoice,
    FinanceInvoiceStatus, FinanceJournalEntry, FinanceJournalLine, FinancePeriod,
    FinancePeriodStatus, FinancePnl, FinanceReportRow, JournalSide, NewFinanceAccount,
    NewFinanceInvoice, NewJournalEntry, StoreError,
};
use crate::traits::traits::FinanceStore;

#[async_trait::async_trait]
impl FinanceStore for MemoryStore {
    async fn list_finance_accounts(&self) -> Result<Vec<FinanceAccount>, StoreError> {
        let map = self.finance_accounts.read().await;
        Ok(map.values().cloned().collect())
    }

    async fn upsert_finance_account(&self, account: &NewFinanceAccount) -> Result<(), StoreError> {
        let code = validate_account_code(&account.code)?;
        let name = account.name.trim();
        if name.is_empty() || name.chars().count() > NAME_MAX {
            return Err(StoreError::Validation(
                "tên tài khoản không được rỗng hoặc quá 200 ký tự".into(),
            ));
        }
        let parent = if account.parent_code.trim().is_empty() {
            String::new()
        } else {
            validate_account_code(&account.parent_code)?
        };
        let mut map = self.finance_accounts.write().await;
        if !parent.is_empty() && !map.contains_key(&parent) {
            return Err(StoreError::Validation(format!(
                "tài khoản cha `{parent}` chưa có trong danh mục"
            )));
        }
        let created_at = map
            .get(&code)
            .map_or_else(now_rfc3339, |existing| existing.created_at.clone());
        let active = map.get(&code).is_none_or(|existing| existing.active);
        let record = FinanceAccount {
            code: code.clone(),
            name: name.to_string(),
            kind: account.kind,
            parent_code: parent,
            ifrs_map: account.ifrs_map.trim().to_string(),
            active,
            created_at,
        };
        map.insert(code, record);
        Ok(())
    }

    async fn set_finance_account_active(
        &self,
        code: &str,
        active: bool,
    ) -> Result<bool, StoreError> {
        let mut map = self.finance_accounts.write().await;
        match map.get_mut(code) {
            Some(account) => {
                account.active = active;
                Ok(true)
            }
            None => Ok(false),
        }
    }

    async fn list_finance_periods(&self) -> Result<Vec<FinancePeriod>, StoreError> {
        let map = self.finance_periods.read().await;
        Ok(map
            .iter()
            .map(|(period, status)| FinancePeriod {
                period: period.clone(),
                status: *status,
            })
            .collect())
    }

    async fn close_finance_period(&self, period: &str) -> Result<bool, StoreError> {
        let mut map = self.finance_periods.write().await;
        match map.get_mut(period) {
            Some(status @ FinancePeriodStatus::Open) => {
                *status = FinancePeriodStatus::Closed;
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    async fn set_finance_fx_rate(
        &self,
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
        self.finance_fx_rates
            .write()
            .await
            .insert((currency.trim().to_string(), date), rate_scaled);
        Ok(())
    }

    async fn get_finance_fx_rate(
        &self,
        currency: &str,
        rate_date: &str,
    ) -> Result<Option<i64>, StoreError> {
        if currency.trim() == FINANCE_BASE_CURRENCY {
            return Ok(Some(FINANCE_FX_SCALE));
        }
        Ok(self
            .finance_fx_rates
            .read()
            .await
            .get(&(currency.trim().to_string(), rate_date.trim().to_string()))
            .copied())
    }

    async fn create_finance_entry_draft(
        &self,
        entry: &NewJournalEntry,
        created_by: &str,
    ) -> Result<FinanceJournalEntry, StoreError> {
        let date = validate_date(&entry.entry_date, "ngày chứng từ")?;
        let period = date[..7].to_string();
        let description = entry.description.trim();
        if description.chars().count() > DESCRIPTION_MAX {
            return Err(StoreError::Validation(
                "diễn giải bút toán quá 500 ký tự".into(),
            ));
        }

        // Kỳ mới xuất hiện tự nhiên là `open` — kỳ chưa từng thấy chưa thể "đã chốt".
        {
            let mut periods = self.finance_periods.write().await;
            periods
                .entry(period.clone())
                .or_insert(FinancePeriodStatus::Open);
            if periods.get(&period).copied() == Some(FinancePeriodStatus::Closed) {
                return Err(StoreError::Validation(format!(
                    "kỳ {period} đã chốt — không nhận bút toán mới"
                )));
            }
        }

        // Validate + tính base qua luật dùng chung (một nguồn cho cả hai bản).
        let computed = {
            let accounts = self.finance_accounts.read().await;
            let fx = self.finance_fx_rates.read().await;
            compute_entry_lines(
                entry,
                &date,
                &mut |currency, day| Ok(fx.get(&(currency.to_string(), day.to_string())).copied()),
                &mut |code| {
                    Ok(accounts
                        .get(code)
                        .map_or((false, false), |a| (true, a.active)))
                },
            )?
        };
        check_balanced(&computed)?;

        let id = {
            let mut next = self.next_finance_entry_id.write().await;
            let id = *next;
            *next += 1;
            id
        };
        let mut line_id = self.next_finance_line_id.write().await;
        let lines: Vec<FinanceJournalLine> = computed
            .iter()
            .map(|computed_line| {
                let lid = *line_id;
                *line_id += 1;
                FinanceJournalLine {
                    id: i64::try_from(lid).unwrap_or(i64::MAX),
                    entry_id: i64::from(u32::try_from(id).unwrap_or(u32::MAX)),
                    account_code: computed_line.line.account_code.clone(),
                    currency: computed_line.line.currency.clone(),
                    amount_minor: computed_line.line.amount_minor,
                    side: computed_line.line.side,
                    // Lưu đúng tỷ giá đã dùng tính base ở vòng trên.
                    rate_scaled: computed_line.rate_scaled,
                    amount_base_minor: computed_line.amount_base_minor,
                }
            })
            .collect();
        drop(line_id);

        let record = FinanceJournalEntry {
            id: i64::try_from(id).unwrap_or(i64::MAX),
            entry_date: date,
            period,
            description: description.to_string(),
            status: FinanceEntryStatus::Draft,
            created_by: created_by.to_string(),
            approved_by: String::new(),
            approved_at: String::new(),
            source: entry.source.trim().to_string(),
            created_at: now_rfc3339(),
            lines,
        };
        self.finance_entries.write().await.insert(0, record.clone());
        Ok(record)
    }

    async fn list_finance_entries(
        &self,
        status: Option<FinanceEntryStatus>,
        limit: u32,
    ) -> Result<Vec<FinanceJournalEntry>, StoreError> {
        let entries = self.finance_entries.read().await;
        let take = usize::try_from(limit).unwrap_or(usize::MAX);
        Ok(entries
            .iter()
            .filter(|entry| status.is_none_or(|want| entry.status == want))
            .take(take)
            .cloned()
            .collect())
    }

    async fn approve_finance_entry(&self, id: i64, approved_by: &str) -> Result<bool, StoreError> {
        let mut entries = self.finance_entries.write().await;
        let Some(entry) = entries.iter_mut().find(|entry| entry.id == id) else {
            return Ok(false);
        };
        if entry.status == FinanceEntryStatus::Posted {
            return Ok(false);
        }
        // Duyệt chỉ hiệu lực khi kỳ còn mở — chốt kỳ là khoá ghi tuyệt đối.
        let periods = self.finance_periods.read().await;
        if periods.get(&entry.period).copied() == Some(FinancePeriodStatus::Closed) {
            return Err(StoreError::Validation(format!(
                "kỳ {} đã chốt — không duyệt được bút toán vào kỳ này",
                entry.period
            )));
        }
        drop(periods);
        entry.status = FinanceEntryStatus::Posted;
        entry.approved_by = approved_by.to_string();
        entry.approved_at = now_rfc3339();
        Ok(true)
    }

    async fn reject_finance_entry(&self, id: i64) -> Result<bool, StoreError> {
        let mut entries = self.finance_entries.write().await;
        let Some(position) = entries
            .iter()
            .position(|entry| entry.id == id && entry.status == FinanceEntryStatus::Draft)
        else {
            return Ok(false);
        };
        entries.remove(position);
        Ok(true)
    }

    async fn list_finance_invoices(&self, limit: u32) -> Result<Vec<FinanceInvoice>, StoreError> {
        let invoices = self.finance_invoices.read().await;
        let take = usize::try_from(limit).unwrap_or(usize::MAX);
        Ok(invoices.iter().take(take).cloned().collect())
    }

    async fn create_finance_invoice(
        &self,
        invoice: &NewFinanceInvoice,
        created_by: &str,
    ) -> Result<FinanceInvoice, StoreError> {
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
        // Exponent của đồng tiền chỉ dùng khi UI định dạng; store chỉ kiểm hợp lệ.
        validate_currency(&invoice.currency)?;
        validate_vat_rate(invoice.vat_rate_pct)?;
        if invoice.net_minor < 0 || invoice.total_minor < 0 {
            return Err(StoreError::Validation(
                "số tiền hóa đơn không được âm".into(),
            ));
        }
        // `NewFinanceInvoice` không mang vat: store TỰ TÍNH từ net × mức thuế
        // (làm tròn nửa lên) rồi kiểm tổng tiền — số lệch giữa chứng từ và tính
        // toán phải lộ ra, không nuốt im lặng (D38.4).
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

        let mut invoices = self.finance_invoices.write().await;
        if invoices.iter().any(|existing| {
            existing.kind == kind && existing.symbol == symbol && existing.number == number
        }) {
            return Err(StoreError::Validation(format!(
                "hóa đơn {kind} {symbol}-{number} đã có trong sổ — không nhập trùng"
            )));
        }
        let id = {
            let mut next = self.next_finance_invoice_id.write().await;
            let id = *next;
            *next += 1;
            id
        };
        let record = FinanceInvoice {
            id: i64::try_from(id).unwrap_or(i64::MAX),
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
            created_at: now_rfc3339(),
        };
        invoices.insert(0, record.clone());
        Ok(record)
    }

    async fn set_finance_invoice_status(
        &self,
        id: i64,
        status: FinanceInvoiceStatus,
    ) -> Result<bool, StoreError> {
        let mut invoices = self.finance_invoices.write().await;
        match invoices.iter_mut().find(|invoice| invoice.id == id) {
            Some(invoice) => {
                invoice.status = status;
                Ok(true)
            }
            None => Ok(false),
        }
    }

    async fn finance_trial_balance(
        &self,
        period: &str,
    ) -> Result<Vec<FinanceReportRow>, StoreError> {
        let period = validate_period(period)?;
        let entries = self.finance_entries.read().await;
        let accounts = self.finance_accounts.read().await;
        let mut totals: BTreeMap<String, (i64, i64)> = BTreeMap::new();
        for entry in entries
            .iter()
            .filter(|entry| entry.period == period && entry.status == FinanceEntryStatus::Posted)
        {
            for line in &entry.lines {
                let slot = totals.entry(line.account_code.clone()).or_insert((0, 0));
                match line.side {
                    JournalSide::Debit => slot.0 += line.amount_base_minor,
                    JournalSide::Credit => slot.1 += line.amount_base_minor,
                }
            }
        }
        Ok(totals
            .into_iter()
            .map(|(code, (debit, credit))| {
                let account = accounts.get(&code);
                FinanceReportRow {
                    account_name: account.map_or_else(String::new, |a| a.name.clone()),
                    kind: account.map_or(FinanceAccountKind::Asset, |a| a.kind),
                    account_code: code,
                    debit_base_minor: debit,
                    credit_base_minor: credit,
                }
            })
            .collect())
    }

    async fn finance_pnl(&self, period: &str) -> Result<FinancePnl, StoreError> {
        let rows = FinanceStore::finance_trial_balance(self, period).await?;
        Ok(pnl_from_rows(period, &rows))
    }

    async fn set_finance_budget(
        &self,
        period: &str,
        account_code: &str,
        amount_base_minor: i64,
    ) -> Result<(), StoreError> {
        let period = validate_period(period)?;
        let code = validate_account_code(account_code)?;
        {
            let accounts = self.finance_accounts.read().await;
            if !accounts.contains_key(&code) {
                return Err(StoreError::Validation(format!(
                    "tài khoản `{code}` chưa có trong danh mục"
                )));
            }
        }
        if amount_base_minor < 0 {
            return Err(StoreError::Validation("ngân sách không được âm".into()));
        }
        self.finance_budgets
            .write()
            .await
            .insert((period, code), amount_base_minor);
        Ok(())
    }

    async fn finance_budget_vs_actual(
        &self,
        period: &str,
    ) -> Result<Vec<FinanceBudgetVsActual>, StoreError> {
        let period = validate_period(period)?;
        let budgets = self.finance_budgets.read().await;
        let accounts = self.finance_accounts.read().await;
        let rows = FinanceStore::finance_trial_balance(self, &period).await?;
        Ok(budgets
            .iter()
            .filter(|((budget_period, _), _)| budget_period == &period)
            .map(|((_, code), amount)| {
                let account = accounts.get(code);
                FinanceBudgetVsActual {
                    period: period.clone(),
                    account_code: code.clone(),
                    account_name: account.map_or_else(String::new, |a| a.name.clone()),
                    budget_base_minor: *amount,
                    actual_base_minor: actual_from_rows(code, &rows),
                }
            })
            .collect())
    }
}
