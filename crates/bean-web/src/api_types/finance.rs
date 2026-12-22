use serde::{Deserialize, Serialize};
use ts_rs::TS;

// ---------------------------------------------------------------------------
// M41 — Sổ kế toán (D38): REST mirror các kiểu của `bean-memory` sang TS.
// Tiền tệ: `*_minor` là số nguyên ở đơn vị nhỏ nhất (VND → đồng, USD → cent);
// `*_base_minor` luôn VND (tiền chức năng); `rate_scaled` = tỷ giá × 10⁴.
// Agent chỉ tạo được `draft` — `approve` chỉ qua REST admin + step-up (D38.3).
// ---------------------------------------------------------------------------

/// Một tài khoản trong danh mục kế toán.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct FinanceAccountDto {
    /// Số hiệu TK (`111`, `131`…).
    pub code: String,
    pub name: String,
    /// `asset` | `liability` | `equity` | `revenue` | `expense`.
    pub kind: String,
    /// TK cấp trên; rỗng = cấp 1.
    pub parent_code: String,
    /// Map sang chart IFRS; rỗng = chưa map.
    pub ifrs_map: String,
    /// Tắt = không nhận bút toán mới (không có đường xoá).
    pub active: bool,
    /// RFC3339 UTC.
    pub created_at: String,
}

/// `GET /api/finance/accounts` — danh mục, sort theo mã.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct FinanceAccountsListResponse {
    pub accounts: Vec<FinanceAccountDto>,
}

/// `PUT /api/finance/accounts` — thêm/sửa một tài khoản (UPSERT theo mã).
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct FinanceAccountUpsertRequest {
    /// Số hiệu TK, 2–6 chữ số.
    pub code: String,
    /// Tên tài khoản, 1..=200 ký tự.
    pub name: String,
    /// `asset` | `liability` | `equity` | `revenue` | `expense`.
    pub kind: String,
    /// TK cấp trên; rỗng = cấp 1.
    #[serde(default)]
    pub parent_code: String,
    /// Map sang chart IFRS; rỗng = chưa map.
    #[serde(default)]
    pub ifrs_map: String,
}

/// `PUT /api/finance/accounts/{code}/active` — bật/tắt nhận bút toán của TK.
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct FinanceAccountActiveRequest {
    pub active: bool,
}

/// Kết quả bật/tắt tài khoản.
#[derive(Debug, Clone, Copy, Serialize, TS)]
#[ts(export)]
pub struct FinanceAccountActiveResponse {
    /// `false` khi mã không tồn tại.
    pub updated: bool,
}

/// Một dòng bút toán đã lưu.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct FinanceEntryLineDto {
    pub id: i64,
    pub entry_id: i64,
    pub account_code: String,
    /// Tiền gốc của dòng (`VND` | `USD`).
    pub currency: String,
    /// Luôn dương ở đơn vị nhỏ nhất của `currency`.
    pub amount_minor: i64,
    /// `debit` (Nợ) | `credit` (Có).
    pub side: String,
    /// Tỷ giá đã áp lúc tạo (× 10⁴); VND là 10_000.
    pub rate_scaled: i64,
    /// Quy VND lưu cứng — bất biến với mọi thay đổi tỷ giá sau này.
    pub amount_base_minor: i64,
}

/// Một bút toán kèm đầy đủ các dòng.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct FinanceEntryDto {
    pub id: i64,
    /// Ngày chứng từ `YYYY-MM-DD`.
    pub entry_date: String,
    /// Kỳ `YYYY-MM` (suy từ ngày).
    pub period: String,
    pub description: String,
    /// `draft` | `posted`.
    pub status: String,
    /// `agent:s<id>` | `ui:<user>` | nguồn cron.
    pub created_by: String,
    /// Rỗng khi còn nháp.
    pub approved_by: String,
    /// RFC3339 UTC; rỗng khi còn nháp.
    pub approved_at: String,
    pub source: String,
    /// RFC3339 UTC.
    pub created_at: String,
    pub lines: Vec<FinanceEntryLineDto>,
}

/// `GET /api/finance/entries?status=&limit=` — sổ nhật ký, mới nhất trước.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct FinanceEntriesListResponse {
    pub entries: Vec<FinanceEntryDto>,
}

/// Query của `GET /api/finance/entries`.
#[derive(Debug, Clone, Default, Deserialize, TS)]
#[ts(export)]
pub struct FinanceEntriesQuery {
    /// Lọc trạng thái: `draft` | `posted`; bỏ trống = tất cả.
    #[serde(default)]
    #[ts(optional)]
    pub status: Option<String>,
    /// Số bút toán tối đa (1..=500, mặc định 100).
    #[serde(default)]
    #[ts(optional)]
    pub limit: Option<u32>,
}

/// Dòng bút toán đầu vào khi tạo nháp từ UI.
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct FinanceEntryLineRequest {
    pub account_code: String,
    /// `VND` | `USD`.
    pub currency: String,
    /// Luôn dương; bên Nợ/Có do `side` quyết định.
    pub amount_minor: i64,
    /// `debit` | `credit`.
    pub side: String,
}

/// `POST /api/finance/entries` — tạo bút toán NHÁP (chưa vào sổ cái). Bất biến
/// cân Nợ/Có kiểm ở tầng store theo `amount_base_minor` (D38.4) — người dùng
/// phải ghi tỷ giá ngày chứng từ trước khi nhập dòng ngoại tệ.
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct FinanceEntryDraftRequest {
    /// Ngày chứng từ `YYYY-MM-DD` — kỳ suy từ đây.
    pub entry_date: String,
    /// Diễn giải, 1..=500 ký tự.
    pub description: String,
    /// Ít nhất 2 dòng; tổng Nợ = tổng Có theo quy VND.
    pub lines: Vec<FinanceEntryLineRequest>,
}

/// `POST /api/finance/entries/{id}/approve` \| `reject` — step-up mật khẩu (D38.3:
/// con đường duy nhất draft → posted; posted không thể reject, sai thì bút toán đảo).
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct FinanceEntryDecisionRequest {
    /// Mật khẩu hiện tại để xác minh step-up (D19.5).
    pub password: String,
}

/// Kết quả duyệt/bỏ một bút toán.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct FinanceEntryDecisionResponse {
    /// `false` khi id không tồn tại hoặc đã posted (với reject).
    pub updated: bool,
    /// Trạng thái sau quyết định; rỗng khi không đổi được.
    pub status: String,
}

/// Một hóa đơn đầu vào (mua) / đầu ra (bán) — chứng từ lưu sổ, không phát hành (D38.8).
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct FinanceInvoiceDto {
    pub id: i64,
    /// `buy` = đầu vào, `sell` = đầu ra.
    pub kind: String,
    /// Ký hiệu hóa đơn (NĐ 123/2020).
    pub symbol: String,
    /// Số hóa đơn.
    pub number: String,
    /// MST đối tác (10 hoặc 13 số).
    pub partner_tax_id: String,
    pub partner_name: String,
    /// Ngày phát hành `YYYY-MM-DD`.
    pub issue_date: String,
    pub currency: String,
    /// Tiền trước thuế (minor units, ≥ 0).
    pub net_minor: i64,
    /// Mức thuế GTGT: 0/5/8/10 (%).
    pub vat_rate_pct: i32,
    /// Thuế GTGT (store tự tính từ mức thuế, D38.4).
    pub vat_minor: i64,
    /// Tổng số đã in trên hóa đơn — store kiểm `total == net + vat`.
    pub total_minor: i64,
    /// Hạn thanh toán; rỗng = không ghi.
    pub due_date: String,
    /// `unpaid` | `paid` | `void`.
    pub status: String,
    pub description: String,
    pub created_by: String,
    /// RFC3339 UTC.
    pub created_at: String,
}

/// Tham số `GET /api/finance/invoices?limit=`.
#[derive(Debug, Clone, Deserialize, TS)]
#[ts(export)]
pub struct FinanceInvoicesQuery {
    /// Số hóa đơn tối đa (1..=500, mặc định 100).
    #[serde(default)]
    #[ts(optional)]
    pub limit: Option<u32>,
}

/// `GET /api/finance/invoices?limit=` — sổ hóa đơn, mới nhất trước.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct FinanceInvoicesListResponse {
    pub invoices: Vec<FinanceInvoiceDto>,
}

/// `POST /api/finance/invoices` — nhập một hóa đơn. Trùng (kind, symbol, number)
/// bị từ chối; Bean không phát hành hóa đơn điện tử (D38.8).
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct FinanceInvoiceCreateRequest {
    /// `buy` (đầu vào) | `sell` (đầu ra).
    pub kind: String,
    /// Ký hiệu hóa đơn, 1..=20 ký tự.
    pub symbol: String,
    /// Số hóa đơn, 1..=20 ký tự.
    pub number: String,
    /// MST đối tác (10 hoặc 13 số).
    pub partner_tax_id: String,
    /// Tên đối tác, 1..=200 ký tự.
    pub partner_name: String,
    /// Ngày phát hành `YYYY-MM-DD`.
    pub issue_date: String,
    /// `VND` | `USD`.
    pub currency: String,
    /// Tiền trước thuế (minor units, ≥ 0).
    pub net_minor: i64,
    /// Mức thuế GTGT: 0/5/8/10.
    pub vat_rate_pct: i32,
    /// Tổng số đã in trên hóa đơn — phải đúng `net + vat`, không tự tính thay.
    pub total_minor: i64,
    /// Hạn thanh toán `YYYY-MM-DD`; rỗng = không ghi.
    #[serde(default)]
    pub due_date: String,
    /// Diễn giải, tối đa 500 ký tự.
    #[serde(default)]
    pub description: String,
}

/// `PATCH /api/finance/invoices/{id}` — đổi trạng thái thanh toán.
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct FinanceInvoiceStatusRequest {
    /// `unpaid` | `paid` | `void` (huỷ phải dùng hóa đơn thay thế, bản gốc giữ).
    pub status: String,
}

/// Kết quả đổi trạng thái hóa đơn.
#[derive(Debug, Clone, Copy, Serialize, TS)]
#[ts(export)]
pub struct FinanceInvoiceStatusResponse {
    /// `false` khi id không tồn tại.
    pub updated: bool,
}

/// Một dòng cân đối số phát sinh (chỉ bút toán đã đăng).
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct FinanceReportRowDto {
    pub account_code: String,
    pub account_name: String,
    /// `asset` | `liability` | `equity` | `revenue` | `expense`.
    pub kind: String,
    /// Tổng Nợ quy VND trong kỳ.
    pub debit_base_minor: i64,
    /// Tổng Có quy VND trong kỳ.
    pub credit_base_minor: i64,
}

/// Lãi/lỗ một kỳ (doanh thu − chi phí, quy VND).
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct FinancePnlDto {
    pub period: String,
    pub revenue_base_minor: i64,
    pub expense_base_minor: i64,
    pub profit_base_minor: i64,
}

/// Ngân sách một kỳ so với thực tế đã đăng.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct FinanceBudgetVsActualDto {
    pub period: String,
    pub account_code: String,
    pub account_name: String,
    /// Hạn mức (minor units VND).
    pub budget_base_minor: i64,
    /// Thực tế đã đăng (chi phí: tổng Nợ; doanh thu: tổng Có).
    pub actual_base_minor: i64,
}

/// Một khoản công nợ chưa thanh toán (hardening M41, D38.9) — một hóa đơn unpaid.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct FinanceAgingItemDto {
    pub invoice_id: i64,
    /// `ar` (phải thu — hóa đơn bán) | `ap` (phải trả — hóa đơn mua).
    pub side: String,
    pub partner_name: String,
    pub symbol: String,
    pub number: String,
    /// `YYYY-MM-DD`.
    pub issue_date: String,
    /// `YYYY-MM-DD`; rỗng = không ghi hạn trên chứng từ (nhóm `no_due`).
    pub due_date: String,
    pub currency: String,
    pub total_minor: i64,
    /// Số ngày quá hạn tính tới mốc; `null` = chưa đến hạn hoặc không có hạn.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub days_overdue: Option<i64>,
    /// `not_due` | `d1_30` | `d31_60` | `d61_90` | `d90p` | `no_due`.
    pub bucket: String,
    /// Quy VND theo tỷ giá ngày phát sinh; `null` = thiếu tỷ giá — không bịa.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub total_base_minor: Option<i64>,
}

/// Tổng một phía (AR hoặc AP) theo một đồng tiền.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct FinanceAgingTotalsDto {
    pub side: String,
    pub currency: String,
    pub count: u32,
    pub total_minor: i64,
    /// Tổng phần quy được sang VND (các khoản thiếu tỷ giá không nằm trong đây).
    pub total_base_minor: i64,
}

/// `GET /api/finance/aging` — công nợ phải thu/phải trả tại một mốc. Chỉ tính
/// hóa đơn unpaid (paid/void không vào); không lưu DB, tính lại mỗi lần gọi.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct FinanceAgingResponse {
    /// Mốc tính, `YYYY-MM-DD`.
    pub as_of: String,
    /// Hóa đơn unpaid, cũ nhất trước (theo hạn, không hạn xếp sau).
    pub items: Vec<FinanceAgingItemDto>,
    pub totals: Vec<FinanceAgingTotalsDto>,
    /// Mô tả các khoản không quy được sang VND vì thiếu tỷ giá ngày phát sinh.
    pub missing_fx: Vec<String>,
}

/// `GET /api/finance/reports/{kind}?period=` — kind: `trial_balance` | `pnl` |
/// `budget`. Mỗi kind chỉ điền đúng phần của nó; các phần khác rỗng.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct FinanceReportResponse {
    pub kind: String,
    pub period: String,
    /// Chỉ `trial_balance`.
    pub rows: Vec<FinanceReportRowDto>,
    /// Chỉ `pnl`.
    pub pnl: Option<FinancePnlDto>,
    /// Chỉ `budget`.
    pub budget: Vec<FinanceBudgetVsActualDto>,
}

/// Query của `GET /api/finance/reports/{kind}`.
#[derive(Debug, Clone, Deserialize, TS)]
#[ts(export)]
pub struct FinanceReportQuery {
    /// Kỳ báo cáo `YYYY-MM`.
    pub period: String,
}

/// `PUT /api/finance/budgets` — ghi hạn mức ngân sách một kỳ/tài khoản (UPSERT).
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct FinanceBudgetPutRequest {
    /// Kỳ `YYYY-MM`.
    pub period: String,
    pub account_code: String,
    /// Hạn mức (minor units VND, ≥ 0).
    pub amount_base_minor: i64,
}

/// Kết quả ghi hạn mức.
#[derive(Debug, Clone, Copy, Serialize, TS)]
#[ts(export)]
pub struct FinanceBudgetPutResponse {
    pub ok: bool,
}

/// Một tỷ giá đã ghi (D38.2): số VND cho 1 đơn vị `currency`, đã nhân 10⁴
/// (26.000 VND/USD → 260_000_000).
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct FinanceFxRateDto {
    /// `USD` — tỷ giá của tiền chức năng VND là vô nghĩa, bị từ chối.
    pub currency: String,
    /// Ngày chứng từ `YYYY-MM-DD` — tỷ giá áp theo ngày.
    pub rate_date: String,
    pub rate_scaled: i64,
    /// RFC3339 UTC.
    pub created_at: String,
}

/// `GET /api/finance/fx?currency=&date=` — tra tỷ giá một ngày (tự hoán ngày gần nhất).
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct FinanceFxRateResponse {
    /// `None` khi chưa ghi tỷ giá nào cho ngày đó — bút toán ngoại tệ sẽ bị từ chối.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub rate: Option<FinanceFxRateDto>,
}

/// Query của `GET /api/finance/fx`.
#[derive(Debug, Clone, Deserialize, TS)]
#[ts(export)]
pub struct FinanceFxRateQuery {
    /// Mã tiền tệ (`USD`); `VND` trả 10_000 (1.0).
    pub currency: String,
    /// Ngày `YYYY-MM-DD`.
    pub date: String,
}

/// `PUT /api/finance/fx` — ghi tỷ giá một ngày (UPSERT, admin).
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct FinanceFxRatePutRequest {
    /// Mã tiền tệ, phải khác `VND`.
    pub currency: String,
    /// Ngày chứng từ `YYYY-MM-DD`.
    pub rate_date: String,
    /// Tỷ giá × 10⁴ (26.000 VND/USD → 260_000_000), > 0.
    pub rate_scaled: i64,
}

/// Kết quả ghi tỷ giá.
#[derive(Debug, Clone, Copy, Serialize, TS)]
#[ts(export)]
pub struct FinanceFxRatePutResponse {
    pub ok: bool,
}

/// Một kỳ kế toán.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct FinancePeriodDto {
    /// `YYYY-MM`.
    pub period: String,
    /// `open` | `closed`.
    pub status: String,
}

/// `GET /api/finance/periods` — danh sách kỳ, tăng dần.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct FinancePeriodsListResponse {
    pub periods: Vec<FinancePeriodDto>,
}

/// Kết quả chốt kỳ.
#[derive(Debug, Clone, Copy, Serialize, TS)]
#[ts(export)]
pub struct FinancePeriodCloseResponse {
    /// `false` khi kỳ không tồn tại hoặc đã chốt.
    pub closed: bool,
}
