//! Kiểu dữ liệu sổ kế toán (M41) — tách khỏi [`super::types`] để mỗi domain
//! có ranh giới đọc riêng; được re-export ngược qua `types` nên đường import
//! `crate::store::FinanceX` không đổi.
//!
//! Tiền tệ (D38.2): mọi số tiền là số nguyên ở đơn vị nhỏ nhất của đồng tiền
//! (VND → đồng, USD → cent — xem `bean_types::config::finance_minor_exponent`).
//! Tỷ giá là số nguyên scale 10^4 (`FINANCE_FX_SCALE`). `amount_base_minor` LUÔN
//! ở tiền chức năng VND và được **lưu cứng** ngay lúc tạo dòng sổ — sửa tỷ giá
//! sau này không đổi lịch sử (IAS 21; test chặn hồi quy).

use serde::Serialize;

use super::types::StoreError;

/// Loại tài khoản trong danh mục (theo bảng cân đối kế toán, map được sang IFRS).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FinanceAccountKind {
    /// Tài sản (TK 1: tiền, phải thu, TSCĐ…).
    Asset,
    /// Nợ phải trả (TK 3: phải trả người bán, thuế…).
    Liability,
    /// Vốn chủ sở hữu (TK 4).
    Equity,
    /// Doanh thu (TK 5, 7).
    Revenue,
    /// Chi phí (TK 6, 8).
    Expense,
}

impl FinanceAccountKind {
    /// Giá trị lưu trong cột `kind` — khớp migration `fin_accounts`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Asset => "asset",
            Self::Liability => "liability",
            Self::Equity => "equity",
            Self::Revenue => "revenue",
            Self::Expense => "expense",
        }
    }

    /// Parse giá trị raw từ DB; giá trị lạ là lỗi — danh mục do admin quản,
    /// dữ liệu lạ phải lộ ra thay vì bị im lặng quy về một loại.
    ///
    /// # Errors
    /// Thông điệp tiếng Việt khi chuỗi không khớp bất kỳ loại nào.
    pub fn parse(raw: &str) -> Result<Self, StoreError> {
        match raw {
            "asset" => Ok(Self::Asset),
            "liability" => Ok(Self::Liability),
            "equity" => Ok(Self::Equity),
            "revenue" => Ok(Self::Revenue),
            "expense" => Ok(Self::Expense),
            other => Err(StoreError::Validation(format!(
                "loại tài khoản kế toán lạ: `{other}`"
            ))),
        }
    }
}

/// Dữ liệu đầu vào khi tạo/sửa một tài khoản trong danh mục.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewFinanceAccount {
    /// Số hiệu TK, ví dụ `111`, `131` (2–6 chữ số, validate ở tầng gọi).
    pub code: String,
    /// Tên tài khoản.
    pub name: String,
    /// Loại tài khoản.
    pub kind: FinanceAccountKind,
    /// TK cấp trên; rỗng = cấp 1.
    pub parent_code: String,
    /// Map sang chart IFRS (ví dụ `Cash`, `AccountsReceivable`); rỗng = chưa map.
    pub ifrs_map: String,
}

/// Một tài khoản trong danh mục kế toán.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FinanceAccount {
    pub code: String,
    pub name: String,
    pub kind: FinanceAccountKind,
    pub parent_code: String,
    pub ifrs_map: String,
    /// Tắt = không nhận bút toán mới (không xoá — sổ là dữ liệu pháp lý).
    pub active: bool,
    /// RFC3339 UTC.
    pub created_at: String,
}

/// Trạng thái một kỳ kế toán (`YYYY-MM`): mở nhận bút toán, đã chốt thì khoá.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FinancePeriodStatus {
    Open,
    Closed,
}

impl FinancePeriodStatus {
    /// Giá trị lưu trong cột `status` — khớp migration `fin_periods`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Closed => "closed",
        }
    }

    /// Parse giá trị raw từ DB; giá trị lạ quy về `Closed` — an toàn nhất:
    /// kỳ không rõ trạng thái thì không nhận bút toán mới.
    #[must_use]
    pub fn from_str_raw(raw: &str) -> Self {
        match raw {
            "open" => Self::Open,
            _ => Self::Closed,
        }
    }
}

/// Một kỳ kế toán.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FinancePeriod {
    /// `YYYY-MM`.
    pub period: String,
    pub status: FinancePeriodStatus,
}

/// Một tỷ giá đã ghi (D38.2): số VND cho 1 đơn vị `currency`, đã nhân 10^4.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FinanceFxRate {
    pub currency: String,
    /// Ngày chứng từ `YYYY-MM-DD` — tỷ giá áp theo ngày, không phải "mới nhất".
    pub rate_date: String,
    pub rate_scaled: i64,
    /// RFC3339 UTC.
    pub created_at: String,
}

/// Bên của một dòng bút toán: Nợ hoặc Có — một dòng chỉ thuộc một bên.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum JournalSide {
    Debit,
    Credit,
}

impl JournalSide {
    /// Giá trị lưu trong cột `side` — khớp migration `fin_journal_lines`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Debit => "debit",
            Self::Credit => "credit",
        }
    }

    /// Parse giá trị raw từ DB; giá trị lạ là lỗi dữ liệu.
    ///
    /// # Errors
    /// Thông điệp tiếng Việt khi chuỗi không phải `debit`/`credit`.
    pub fn parse(raw: &str) -> Result<Self, StoreError> {
        match raw {
            "debit" => Ok(Self::Debit),
            "credit" => Ok(Self::Credit),
            other => Err(StoreError::Validation(format!(
                "bên bút toán lạ: `{other}` (chỉ nhận debit/credit)"
            ))),
        }
    }
}

/// Trạng thái vòng đời bút toán (D38.3): `draft → posted`, posted là bất biến.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FinanceEntryStatus {
    /// Nháp — agent tạo được, chưa vào sổ cái.
    Draft,
    /// Đã duyệt vào sổ: chỉ người thật qua REST step-up mới tạo được trạng thái này.
    Posted,
}

impl FinanceEntryStatus {
    /// Giá trị lưu trong cột `status` — khớp migration `fin_journal_entries`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::Posted => "posted",
        }
    }

    /// Parse giá trị raw từ DB; giá trị lạ quy về `Draft` — an toàn nhất:
    /// bản ghi không rõ trạng thái thì không bao giờ tính vào sổ cái.
    #[must_use]
    pub fn from_str_raw(raw: &str) -> Self {
        match raw {
            "posted" => Self::Posted,
            _ => Self::Draft,
        }
    }
}

/// Dòng bút toán đầu vào khi tạo nháp. `amount_minor` LUÔN dương — bên
/// Nợ/Có do [`JournalSide`] quyết định, không phải dấu số.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewJournalLine {
    pub account_code: String,
    pub currency: String,
    pub amount_minor: i64,
    pub side: JournalSide,
}

/// Bút toán đầu vào khi tạo nháp — bất biến cân Nợ/Có kiểm ở **tầng store**
/// (nguồn chân lý duy nhất, cả tool lẫn REST đều đi qua đây).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewJournalEntry {
    /// Ngày chứng từ `YYYY-MM-DD` — period suy từ đây.
    pub entry_date: String,
    pub description: String,
    /// Nguồn tạo: `agent` | `ui` | `billing-cron` — ghi nguyên văn vào audit.
    pub source: String,
    pub lines: Vec<NewJournalLine>,
}

/// Một dòng bút toán đã lưu.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FinanceJournalLine {
    pub id: i64,
    pub entry_id: i64,
    pub account_code: String,
    pub currency: String,
    /// Luôn dương ở đơn vị nhỏ nhất của `currency`.
    pub amount_minor: i64,
    pub side: JournalSide,
    /// Tỷ giá đã áp lúc tạo (scale 10^4); VND là 10_000.
    pub rate_scaled: i64,
    /// Quy VND lưu cứng — bất biến với mọi thay đổi tỷ giá sau này.
    pub amount_base_minor: i64,
}

/// Một bút toán đã lưu kèm đầy đủ các dòng.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FinanceJournalEntry {
    pub id: i64,
    /// `YYYY-MM-DD`.
    pub entry_date: String,
    /// `YYYY-MM`.
    pub period: String,
    pub description: String,
    pub status: FinanceEntryStatus,
    pub created_by: String,
    /// Rỗng khi còn nháp.
    pub approved_by: String,
    /// Rỗng khi còn nháp (RFC3339 UTC).
    pub approved_at: String,
    pub source: String,
    /// RFC3339 UTC.
    pub created_at: String,
    pub lines: Vec<FinanceJournalLine>,
}

/// Trạng thái hóa đơn trong sổ: chưa thanh toán / đã trả / huỷ (bị sai số,
/// điều chỉnh bằng hóa đơn thay thế — bản gốc vẫn giữ).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FinanceInvoiceStatus {
    Unpaid,
    Paid,
    Void,
}

impl FinanceInvoiceStatus {
    /// Giá trị lưu trong cột `status` — khớp migration `fin_invoices`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unpaid => "unpaid",
            Self::Paid => "paid",
            Self::Void => "void",
        }
    }

    /// Parse giá trị raw từ DB; giá trị lạ quy về `Unpaid` — an toàn nhất:
    /// hóa đơn không rõ trạng thái thì vẫn nằm trong phải thu/phải trả.
    #[must_use]
    pub fn from_str_raw(raw: &str) -> Self {
        match raw {
            "paid" => Self::Paid,
            "void" => Self::Void,
            _ => Self::Unpaid,
        }
    }
}

/// Hóa đơn đầu vào (mua) / đầu ra (bán) đã lưu — chứng từ, không phải phát hành
/// (Bean không phát hành hóa đơn điện tử, D38.8).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FinanceInvoice {
    pub id: i64,
    /// `buy` = đầu vào, `sell` = đầu ra.
    pub kind: String,
    pub symbol: String,
    pub number: String,
    /// MST đối tác (10 hoặc 13 số, validate ở tầng store).
    pub partner_tax_id: String,
    pub partner_name: String,
    /// `YYYY-MM-DD`.
    pub issue_date: String,
    pub currency: String,
    /// Tiền trước thuế (minor units, ≥ 0).
    pub net_minor: i64,
    /// Mức thuế GTGT hợp lệ: 0/5/8/10 (%).
    pub vat_rate_pct: i32,
    pub vat_minor: i64,
    pub total_minor: i64,
    /// `YYYY-MM-DD`, rỗng = không ghi.
    pub due_date: String,
    pub status: FinanceInvoiceStatus,
    pub description: String,
    pub created_by: String,
    /// RFC3339 UTC.
    pub created_at: String,
}

/// Hóa đơn đầu vào khi nhập sổ — validate ở tầng store: MST, mức thuế,
/// `total = net + vat`, trùng (kind, symbol, number).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewFinanceInvoice {
    pub kind: String,
    pub symbol: String,
    pub number: String,
    pub partner_tax_id: String,
    pub partner_name: String,
    pub issue_date: String,
    pub currency: String,
    pub net_minor: i64,
    pub vat_rate_pct: i32,
    /// Tổng số đã in trên hóa đơn — store kiểm `total == net + vat`, không tự tính
    /// (số lệch giữa chứng từ và tính toán phải lộ ra, không nuốt im lặng).
    pub total_minor: i64,
    pub due_date: String,
    pub description: String,
}

/// Một dòng cân đối số phát sinh: tổng Nợ/Có quy VND của một tài khoản trong kỳ.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FinanceReportRow {
    pub account_code: String,
    pub account_name: String,
    pub kind: FinanceAccountKind,
    pub debit_base_minor: i64,
    pub credit_base_minor: i64,
}

/// Báo cáo lãi/lỗ một kỳ (từ bút toán đã đăng): doanh thu − chi phí.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FinancePnl {
    pub period: String,
    /// Tổng doanh thu (minor units VND, số dư Có của TK doanh thu).
    pub revenue_base_minor: i64,
    /// Tổng chi phí (minor units VND, số dư Nợ của TK chi phí).
    pub expense_base_minor: i64,
    /// Doanh thu − chi phí.
    pub profit_base_minor: i64,
}

/// Ngân sách một kỳ so với thực tế đã đăng — `amount = 0` và `actual = 0`
/// nghĩa là chưa phát sinh, phân biệt bằng việc hàng có tồn tại hay không.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FinanceBudgetVsActual {
    pub period: String,
    pub account_code: String,
    pub account_name: String,
    /// Hạn mức ngân sách (minor units VND).
    pub budget_base_minor: i64,
    /// Thực tế đã đăng (chi phí: tổng Nợ; doanh thu: tổng Có).
    pub actual_base_minor: i64,
}
