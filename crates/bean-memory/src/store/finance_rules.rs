//! Luật nghiệp vụ kế toán dùng chung **cả hai** bản cài đặt `Store` (M41).
//!
//! Mọi bất biến của sổ được kiểm ở **một** chỗ này — `memory_finance.rs` và
//! `postgres/q_finance.rs` đều đi qua đây, nên không thể có trạng thái "bản
//! in-memory nhận bút toán lệch còn PostgreSQL từ chối" (hay ngược lại). Đó
//! là hợp đồng mà test contract trong `tests/finance.rs` canh trên cả hai bản.

use bean_types::config::{
    FINANCE_BASE_CURRENCY, FINANCE_CURRENCIES, FINANCE_FX_SCALE, finance_minor_exponent,
};

use super::types::{
    FinanceAccountKind, FinancePnl, FinanceReportRow, JournalSide, NewJournalEntry, NewJournalLine,
    StoreError,
};

/// Trần ký tự metadata — chặn rác, không phải giới hạn nghiệp vụ.
pub(super) const DESCRIPTION_MAX: usize = 500;
pub(super) const NAME_MAX: usize = 200;
pub(super) const SYMBOL_MAX: usize = 32;
/// Trần số dòng một bút toán — quá nhiều dòng là dấu hiệu nhồi nhét.
pub(super) const ENTRY_LINES_MAX: usize = 100;

/// Kiểm định dạng `YYYY-MM-DD`; trả ngày đã trim.
pub(super) fn validate_date(raw: &str, field: &str) -> Result<String, StoreError> {
    let trimmed = raw.trim();
    if chrono::NaiveDate::parse_from_str(trimmed, "%Y-%m-%d").is_err() {
        return Err(StoreError::Validation(format!(
            "{field} không hợp lệ: `{raw}` (cần định dạng YYYY-MM-DD)"
        )));
    }
    Ok(trimmed.to_string())
}

/// Kiểm định dạng kỳ `YYYY-MM`.
pub(super) fn validate_period(raw: &str) -> Result<String, StoreError> {
    let trimmed = raw.trim();
    let chars: Vec<char> = trimmed.chars().collect();
    let valid = chars.len() == 7
        && chars[0..4].iter().all(char::is_ascii_digit)
        && chars[4] == '-'
        && chars[5..7].iter().all(char::is_ascii_digit)
        && (1..=12).contains(&trimmed[5..7].parse::<u32>().unwrap_or(0));
    if !valid {
        return Err(StoreError::Validation(format!(
            "kỳ không hợp lệ: `{raw}` (cần định dạng YYYY-MM)"
        )));
    }
    Ok(trimmed.to_string())
}

/// Kiểm mã tiền tệ thuộc `FINANCE_CURRENCIES`; trả số chữ số thập phân của
/// đơn vị nhỏ nhất (VND → 0, USD → 2).
pub(super) fn validate_currency(raw: &str) -> Result<u32, StoreError> {
    finance_minor_exponent(raw.trim()).ok_or_else(|| {
        StoreError::Validation(format!(
            "tiền tệ không hợp lệ: `{raw}` (chỉ nhận: {})",
            FINANCE_CURRENCIES.join(", ")
        ))
    })
}

/// Chuẩn hoá và kiểm mã số thuế Việt Nam: 10 số (doanh nghiệp) hoặc 13 số
/// (kèm mã phụ). Dấu gạch ngang/khoảng trắng được bỏ khi đếm.
pub(super) fn validate_tax_id(raw: &str) -> Result<String, StoreError> {
    let digits: String = raw.chars().filter(char::is_ascii_digit).collect();
    if digits.len() != 10 && digits.len() != 13 {
        return Err(StoreError::Validation(format!(
            "mã số thuế không hợp lệ: `{raw}` (cần 10 hoặc 13 chữ số)"
        )));
    }
    Ok(digits)
}

/// Kiểm mã tài khoản: 2–6 chữ số (dải số hiệu theo Thông tư 200).
pub(super) fn validate_account_code(raw: &str) -> Result<String, StoreError> {
    let code = raw.trim();
    let ok =
        (2..=6).contains(&code.chars().count()) && code.chars().all(|c: char| c.is_ascii_digit());
    if !ok {
        return Err(StoreError::Validation(format!(
            "mã tài khoản không hợp lệ: `{raw}` (cần 2–6 chữ số)"
        )));
    }
    Ok(code.to_string())
}

/// Thuế GTGT hợp lệ theo luật VN hiện hành: 0%, 5%, 8%, 10%.
pub(super) fn validate_vat_rate(pct: i32) -> Result<i32, StoreError> {
    if matches!(pct, 0 | 5 | 8 | 10) {
        Ok(pct)
    } else {
        Err(StoreError::Validation(format!(
            "mức thuế GTGT không hợp lệ: {pct}% (chỉ nhận 0/5/8/10)"
        )))
    }
}

/// Tính thuế GTGT từ tiền trước thuế: làm tròn nửa lên ở đơn vị nhỏ nhất.
#[must_use]
pub(super) fn expected_vat(net_minor: i64, rate_pct: i32) -> i64 {
    let product = i128::from(net_minor) * i128::from(rate_pct) + 50;
    i64::try_from(product / 100).unwrap_or(i64::MAX)
}

/// Quy một số tiền ở `currency` về tiền chức năng VND (D38.2).
///
/// Công thức: `base = amount_minor × rate_scaled / 10^(exponent + 4)` — vì
/// `amount_minor` đếm theo đơn vị nhỏ nhất (10^exponent = 1 đơn vị tiền) và
/// `rate_scaled` là tỷ giá × 10^4. VND (exponent 0, rate 10_000) là đồng nhất
/// đương nhiên. Làm tròn nửa lên; trung gian qua `i128` để không tràn `i64`.
///
/// `pub` cho domain kế toán đọc sổ tự quy đổi cùng công thức (aging D38.9) —
/// công thức quy đổi phải có MỘT nguồn chân lý, không được mỗi nơi một phép.
#[must_use]
pub fn base_minor_for(currency_exponent: u32, amount_minor: i64, rate_scaled: i64) -> i64 {
    let divisor = 10_i128
        .checked_pow(currency_exponent + 4)
        .unwrap_or(i128::MAX);
    let product = i128::from(amount_minor) * i128::from(rate_scaled);
    let rounded = (product + divisor / 2) / divisor;
    // Số tiền luôn dương theo bất biến schema (CHECK > 0); kết quả cũng dương
    // nên cast về i64 an toàn với mọi số tiền thực tế.
    i64::try_from(rounded).unwrap_or(i64::MAX)
}

/// Một dòng đã tính `rate_scaled` + `amount_base_minor`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ComputedLine {
    pub line: NewJournalLine,
    pub rate_scaled: i64,
    pub amount_base_minor: i64,
}

/// Tra tỷ giá cho một đồng tiền/ngày đã kiểm định dạng; `Ok(None)` = chưa ghi.
/// Bản cài đặt nào cũng phải tra qua đây để cả hai dùng chung một quy tắc.
/// Tham số là `&mut dyn` — closure của từng bản cài đặt coerce tự nhiên.
pub(super) type FxLookup<'a> = &'a mut dyn FnMut(&str, &str) -> Result<Option<i64>, StoreError>;
/// Tra trạng thái một tài khoản: `(tồn tại, đang bật)`.
pub(super) type AccountLookup<'a> = &'a mut dyn FnMut(&str) -> Result<(bool, bool), StoreError>;

/// Kiểm và tính toàn bộ dòng của một bút toán nháp — bước dùng chung trước
/// khi kiểm cân và ghi (D38.2/D38.3). Tỷ giá tra theo **ngày chứng từ**;
/// thiếu ⇒ từ chối (fail-closed), không tự đoán.
///
/// # Errors
/// `StoreError::Validation` với thông điệp nêu đúng dòng/số bị lỗi.
pub(super) fn compute_entry_lines(
    entry: &NewJournalEntry,
    entry_date: &str,
    fx: FxLookup<'_>,
    account: AccountLookup<'_>,
) -> Result<Vec<ComputedLine>, StoreError> {
    if entry.lines.is_empty() {
        return Err(StoreError::Validation(
            "bút toán phải có ít nhất một dòng".into(),
        ));
    }
    if entry.lines.len() > ENTRY_LINES_MAX {
        return Err(StoreError::Validation(
            "bút toán quá 100 dòng — tách thành nhiều bút toán".into(),
        ));
    }
    let mut computed = Vec::with_capacity(entry.lines.len());
    for line in &entry.lines {
        let code = line.account_code.trim();
        let (exists, active) = account(code)?;
        if !exists {
            return Err(StoreError::Validation(format!(
                "tài khoản `{code}` chưa có trong danh mục"
            )));
        }
        if !active {
            return Err(StoreError::Validation(format!(
                "tài khoản `{code}` đã tắt — không nhận bút toán mới"
            )));
        }
        let exponent = validate_currency(&line.currency)?;
        if line.amount_minor <= 0 {
            return Err(StoreError::Validation(
                "số tiền dòng sổ phải dương (bên Nợ/Có do trường side quyết định)".into(),
            ));
        }
        let rate_scaled = if line.currency.trim() == FINANCE_BASE_CURRENCY {
            FINANCE_FX_SCALE
        } else {
            fx(line.currency.trim(), entry_date)?.ok_or_else(|| {
                StoreError::Validation(format!(
                    "chưa có tỷ giá {} ngày {entry_date} — ghi tỷ giá trước khi tạo bút toán",
                    line.currency
                ))
            })?
        };
        let amount_base_minor = base_minor_for(exponent, line.amount_minor, rate_scaled);
        computed.push(ComputedLine {
            line: NewJournalLine {
                account_code: code.to_string(),
                currency: line.currency.trim().to_string(),
                amount_minor: line.amount_minor,
                side: line.side,
            },
            rate_scaled,
            amount_base_minor,
        });
    }
    Ok(computed)
}

/// Kiểm cân Nợ/Có theo tiền chức năng — bất biến số một của sổ (D38.3).
/// Thông báo nêu cả hai vế để người gọi tự sửa, không nuốt im lặng.
///
/// # Errors
/// `StoreError::Validation` khi tổng Nợ ≠ tổng Có.
pub(super) fn check_balanced(computed: &[ComputedLine]) -> Result<(), StoreError> {
    let debit: i64 = computed
        .iter()
        .filter(|c| c.line.side == JournalSide::Debit)
        .map(|c| c.amount_base_minor)
        .sum();
    let credit: i64 = computed
        .iter()
        .filter(|c| c.line.side == JournalSide::Credit)
        .map(|c| c.amount_base_minor)
        .sum();
    if debit != credit {
        return Err(StoreError::Validation(format!(
            "bút toán lệch: tổng Nợ {debit} ≠ tổng Có {credit} (VND) — sửa lại để cân"
        )));
    }
    Ok(())
}

/// Số thực tế đã đăng của một tài khoản trong kỳ (từ cân đối số phát sinh):
/// chi phí/tài sản là số dư Nợ, doanh thu/nợ/vốn là số dư Có. Dùng chung cho
/// ngân sách so thực tế của cả hai bản cài đặt.
pub(super) fn actual_from_rows(code: &str, rows: &[FinanceReportRow]) -> i64 {
    rows.iter()
        .find(|row| row.account_code == code)
        .map_or(0, |row| match row.kind {
            FinanceAccountKind::Asset | FinanceAccountKind::Expense => {
                row.debit_base_minor - row.credit_base_minor
            }
            FinanceAccountKind::Liability
            | FinanceAccountKind::Equity
            | FinanceAccountKind::Revenue => row.credit_base_minor - row.debit_base_minor,
        })
}

/// Lãi/lỗ một kỳ từ cân đối số phát sinh: doanh thu (số dư Có TK 5/7) − chi phí
/// (số dư Nợ TK 6/8). Quy tắc gộp dùng chung — một nguồn cho cả hai bản cài đặt.
pub(super) fn pnl_from_rows(period: &str, rows: &[FinanceReportRow]) -> FinancePnl {
    let mut revenue = 0_i64;
    let mut expense = 0_i64;
    for row in rows {
        match row.kind {
            FinanceAccountKind::Revenue => {
                revenue += row.credit_base_minor - row.debit_base_minor;
            }
            FinanceAccountKind::Expense => {
                expense += row.debit_base_minor - row.credit_base_minor;
            }
            FinanceAccountKind::Asset
            | FinanceAccountKind::Liability
            | FinanceAccountKind::Equity => {}
        }
    }
    FinancePnl {
        period: period.to_string(),
        revenue_base_minor: revenue,
        expense_base_minor: expense,
        profit_base_minor: revenue - expense,
    }
}
