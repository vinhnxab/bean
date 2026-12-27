//! Tool `finance_aging` + hàm thuần `compute_aging` — báo cáo công nợ AR/AP
//! từ sổ hóa đơn (hardening M41, D38.9).
//!
//! # Bất biến
//!
//! * **`Safe`** — chỉ đọc store, không đổi trạng thái hóa đơn nào: trả tiền đi
//!   qua bút toán nháp `finance-write` → người dùng đăng (D38.3).
//! * **Báo cáo suy dẫn, không lưu DB** — tính điểm trong thời gian từ `as_of`
//!   (mẫu D39.2): chạy lại luôn ra cùng kết quả, không có bản sao lạc hậu.
//! * Quy VND dùng tỷ giá **ngày phát sinh hóa đơn**; thiếu tỷ giá thì khoản đó
//!   KHÔNG quy đổi và được liệt kê trong `missing_fx` — không tự bịa tỷ giá.
//! * `marks_untrusted = false` — dữ liệu nội bộ do chính sổ sinh ra.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::Arc;

use bean_memory::{FinanceInvoice, FinanceInvoiceStatus, Store, base_minor_for};
use bean_tools::{Tool, ToolAccess, ToolCtx, ToolError};
use bean_types::config::{FINANCE_BASE_CURRENCY, FINANCE_READ_TAG, finance_minor_exponent};
use bean_types::{Risk, ToolSpec};
use chrono::NaiveDate;
use serde::Deserialize;

/// Phải thu — hóa đơn đầu ra (`sell`) chưa thanh toán.
pub const SIDE_AR: &str = "ar";
/// Phải trả — hóa đơn đầu vào (`buy`) chưa thanh toán.
pub const SIDE_AP: &str = "ap";

pub const BUCKET_NOT_DUE: &str = "not_due";
pub const BUCKET_D1_30: &str = "d1_30";
pub const BUCKET_D31_60: &str = "d31_60";
pub const BUCKET_D61_90: &str = "d61_90";
pub const BUCKET_D90P: &str = "d90p";
pub const BUCKET_NO_DUE: &str = "no_due";

/// Một khoản công nợ chưa thanh toán — một hóa đơn unpaid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgingItem {
    pub invoice_id: i64,
    /// `ar` (phải thu, hóa đơn bán) | `ap` (phải trả, hóa đơn mua).
    pub side: &'static str,
    pub partner_name: String,
    pub symbol: String,
    pub number: String,
    /// `YYYY-MM-DD`.
    pub issue_date: String,
    /// `YYYY-MM-DD`, rỗng = không ghi hạn trên chứng từ.
    pub due_date: String,
    pub currency: String,
    pub total_minor: i64,
    /// Số ngày quá hạn tính tới `as_of`; `None` = chưa đến hạn hoặc không có hạn.
    pub days_overdue: Option<i64>,
    /// Nhóm ageing (`not_due`/`d1_30`/`d31_60`/`d61_90`/`d90p`/`no_due`).
    pub bucket: &'static str,
    /// Quy VND theo tỷ giá ngày phát sinh; `None` = thiếu tỷ giá — không bịa.
    pub total_base_minor: Option<i64>,
}

/// Tổng một phía (AR hoặc AP) theo một đồng tiền.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgingSideTotals {
    pub side: &'static str,
    pub currency: String,
    pub count: u32,
    pub total_minor: i64,
    /// Tổng phần quy được sang VND (các khoản thiếu tỷ giá không nằm trong đây).
    pub total_base_minor: i64,
}

/// Báo cáo công nợ đầy đủ tại một mốc `as_of`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgingReport {
    /// `YYYY-MM-DD`.
    pub as_of: String,
    /// Hóa đơn unpaid, cũ nhất trước (theo hạn, không hạn xếp sau).
    pub items: Vec<AgingItem>,
    pub totals: Vec<AgingSideTotals>,
    /// `(symbol/number, đối tác)` của các khoản không quy được sang VND vì thiếu
    /// tỷ giá ngày phát sinh — báo cáo phải lộ ra, không nuốt im lặng.
    pub missing_fx: Vec<String>,
}

/// Bucket theo số ngày quá hạn; `None` (không có hạn trên chứng từ) vào
/// `no_due` — một khoản không biết hạn thì không thể "quá hạn", nhưng cũng
/// không được nuốt vào "chưa đến hạn" khiến người đọc tưởng an toàn.
fn bucket_for(due_date: &str, as_of: NaiveDate) -> (&'static str, Option<i64>) {
    let Some(due) = NaiveDate::parse_from_str(due_date, "%Y-%m-%d").ok() else {
        return (BUCKET_NO_DUE, None);
    };
    let days = (as_of - due).num_days();
    if days <= 0 {
        (BUCKET_NOT_DUE, None)
    } else if days <= 30 {
        (BUCKET_D1_30, Some(days))
    } else if days <= 60 {
        (BUCKET_D31_60, Some(days))
    } else if days <= 90 {
        (BUCKET_D61_90, Some(days))
    } else {
        (BUCKET_D90P, Some(days))
    }
}

/// Dựng báo cáo công nợ từ danh sách hóa đơn — **hàm thuần**, một nguồn chân lý
/// cho cả tool agent lẫn REST (mẫu `deadlines_for` của M42). Tra tỷ giá qua
/// `fx(currency, issue_date)` (trả `rate_scaled`); VND luôn quy trực tiếp.
#[must_use]
pub fn compute_aging(
    invoices: &[FinanceInvoice],
    as_of: NaiveDate,
    fx: &dyn Fn(&str, &str) -> Option<i64>,
) -> AgingReport {
    let mut items: Vec<AgingItem> = Vec::new();
    let mut missing_fx: Vec<String> = Vec::new();

    for inv in invoices {
        if inv.status != FinanceInvoiceStatus::Unpaid {
            continue;
        }
        let side: &str = if inv.kind == "sell" { SIDE_AR } else { SIDE_AP };
        let (bucket, days_overdue) = bucket_for(&inv.due_date, as_of);
        let total_base_minor = if inv.currency == FINANCE_BASE_CURRENCY {
            Some(inv.total_minor)
        } else {
            match fx(&inv.currency, &inv.issue_date) {
                Some(rate) => {
                    // Cùng công thức với sổ (finance_rules::base_minor_for) —
                    // một nguồn chân lý, tính cả minor exponent của tiền gốc.
                    let exponent = finance_minor_exponent(&inv.currency).unwrap_or(0);
                    Some(base_minor_for(exponent, inv.total_minor, rate))
                }
                None => {
                    missing_fx.push(format!(
                        "{}/{} ({}) — {} {}",
                        inv.symbol, inv.number, inv.partner_name, inv.total_minor, inv.currency
                    ));
                    None
                }
            }
        };
        items.push(AgingItem {
            invoice_id: inv.id,
            side,
            partner_name: inv.partner_name.clone(),
            symbol: inv.symbol.clone(),
            number: inv.number.clone(),
            issue_date: inv.issue_date.clone(),
            due_date: inv.due_date.clone(),
            currency: inv.currency.clone(),
            total_minor: inv.total_minor,
            days_overdue,
            bucket,
            total_base_minor,
        });
    }

    // Cũ nhất trước: hạn tăng dần, hóa đơn không hạn xếp sau (theo id).
    items.sort_by(|a, b| {
        let a_key = if a.due_date.is_empty() {
            "9999-12-31"
        } else {
            a.due_date.as_str()
        };
        let b_key = if b.due_date.is_empty() {
            "9999-12-31"
        } else {
            b.due_date.as_str()
        };
        (a_key, a.invoice_id).cmp(&(b_key, b.invoice_id))
    });

    let mut totals: Vec<AgingSideTotals> = Vec::new();
    for item in &items {
        let Some(base) = item.total_base_minor else {
            continue;
        };
        match totals
            .iter_mut()
            .find(|t| t.side == item.side && t.currency == item.currency)
        {
            Some(t) => {
                t.count += 1;
                t.total_minor += item.total_minor;
                t.total_base_minor += base;
            }
            None => totals.push(AgingSideTotals {
                side: item.side,
                currency: item.currency.clone(),
                count: 1,
                total_minor: item.total_minor,
                total_base_minor: base,
            }),
        }
    }

    AgingReport {
        as_of: as_of.format("%Y-%m-%d").to_string(),
        items,
        totals,
        missing_fx,
    }
}

/// Định dạng số tiền kèm tiền tệ rõ ràng để model không nhầm đơn vị.
fn money(currency: &str, minor: i64) -> String {
    match currency {
        "VND" => format!("{minor} VND (đồng)"),
        "USD" => format!("{minor} USD (cent)"),
        other => format!("{minor} {other} (minor units)"),
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct FinanceAgingParams {
    /// Mốc tính công nợ `YYYY-MM-DD`; bỏ trống = hôm nay.
    #[serde(default)]
    as_of: Option<String>,
}

/// Tra tỷ giá cho mọi (currency, issue_date) cần thiết — gom về một map để
/// `compute_aging` giữ thuần. VND không cần tra. **Dùng chung cho tool agent
/// lẫn REST** — một nguồn chân lý.
pub async fn aging_fx_map(
    store: &dyn Store,
    invoices: &[FinanceInvoice],
) -> Result<HashMap<(String, String), i64>, bean_memory::StoreError> {
    let mut keys: Vec<(String, String)> = Vec::new();
    for inv in invoices {
        if inv.status == FinanceInvoiceStatus::Unpaid
            && inv.currency != FINANCE_BASE_CURRENCY
            && !keys.contains(&(inv.currency.clone(), inv.issue_date.clone()))
        {
            keys.push((inv.currency.clone(), inv.issue_date.clone()));
        }
    }
    let mut map = HashMap::with_capacity(keys.len());
    for (currency, date) in keys {
        if let Some(rate) = store.get_finance_fx_rate(&currency, &date).await? {
            map.insert((currency, date), rate);
        }
    }
    Ok(map)
}

/// Dựng tool `finance_aging` (Safe, tag `finance-read`).
#[must_use]
pub fn finance_aging(store: Arc<dyn Store>) -> Arc<dyn Tool> {
    let spec = ToolSpec::new(
        "finance_aging",
        "Xem công nợ PHẢI THU (ar — hóa đơn bán chưa được trả) và PHẢI TRẢ (ap — hóa đơn mua \
         chưa trả) tính tới một ngày. Chỉ ĐỌC — không đổi được trạng thái hóa đơn qua tool này; \
         ghi tiền đã thu/trả phải tạo bút toán nháp (finance_entry_draft) rồi nhờ admin đăng sổ. \
         Kèm danh sách hóa đơn quá hạn và nhóm ageing (1-30/31-60/61-90/>90 ngày).",
        serde_json::json!({
            "type": "object",
            "properties": {
                "as_of": {
                    "type": "string",
                    "description": "Mốc tính công nợ YYYY-MM-DD. Bỏ trống = hôm nay."
                }
            },
            "required": [],
            "additionalProperties": false
        }),
    );
    Arc::new(FinanceAgingTool { store, spec })
}

struct FinanceAgingTool {
    store: Arc<dyn Store>,
    spec: ToolSpec,
}

#[async_trait::async_trait]
impl Tool for FinanceAgingTool {
    fn spec(&self) -> ToolSpec {
        self.spec.clone()
    }

    fn risk(&self, _args: &serde_json::Value) -> Risk {
        Risk::Safe
    }

    /// (M41) Chỉ role giữ tag `finance-read` mới thấy/gọi tool này.
    fn access(&self) -> ToolAccess<'_> {
        ToolAccess {
            required_tags: Cow::Borrowed(&[FINANCE_READ_TAG]),
            ..ToolAccess::default()
        }
    }

    fn marks_untrusted(&self) -> bool {
        false
    }

    async fn call(&self, ctx: &ToolCtx, args: serde_json::Value) -> Result<String, ToolError> {
        let params: FinanceAgingParams =
            bean_tools::typed::deserialize_params(args, &self.spec.parameters)
                .map_err(|err| ToolError::InvalidArgs(err.to_string()))?;
        let as_of = match params.as_of.as_deref() {
            Some(raw) if !raw.trim().is_empty() => {
                NaiveDate::parse_from_str(raw.trim(), "%Y-%m-%d").map_err(|_| {
                    ToolError::InvalidArgs(format!(
                        "as_of không hợp lệ: `{}` (định dạng YYYY-MM-DD)",
                        raw.trim()
                    ))
                })?
            }
            // (M47) "Hôm nay" là ngày của người dùng theo múi giờ cấu hình.
            _ => bean_types::time::today_date_in(&ctx.timezone),
        };

        let invoices = self
            .store
            .list_finance_invoices(500)
            .await
            .map_err(|err| ToolError::Internal(err.to_string()))?;
        let unpaid: Vec<FinanceInvoice> = invoices
            .iter()
            .filter(|inv| inv.status == FinanceInvoiceStatus::Unpaid)
            .cloned()
            .collect();
        let fx_map = aging_fx_map(self.store.as_ref(), &invoices)
            .await
            .map_err(|err| ToolError::Internal(err.to_string()))?;
        let report = compute_aging(&invoices, as_of, &|currency: &str, date: &str| {
            fx_map
                .get(&(currency.to_string(), date.to_string()))
                .copied()
        });

        if unpaid.is_empty() {
            return Ok(format!(
                "Đến {}: sổ không còn hóa đơn nào chưa thanh toán — phải thu/phải trả đều đã khớp.",
                report.as_of
            ));
        }

        let mut out = Vec::new();
        out.push(format!(
            "Công nợ đến {} (chỉ hóa đơn CHƯA thanh toán):",
            report.as_of
        ));
        for side_label in [
            (SIDE_AR, "PHẢI THU (hóa đơn bán chờ khách trả)"),
            (SIDE_AP, "PHẢI TRẢ (hóa đơn mua chờ mình trả)"),
        ] {
            let side_items: Vec<&AgingItem> = report
                .items
                .iter()
                .filter(|item| item.side == side_label.0)
                .collect();
            if side_items.is_empty() {
                out.push(format!("\n{}: không có khoản nào.", side_label.1));
                continue;
            }
            out.push(format!("\n{}: {} khoản", side_label.1, side_items.len()));
            for item in side_items {
                let overdue = match item.days_overdue {
                    Some(days) => format!(" — QUÁ HẠN {days} ngày"),
                    None => String::new(),
                };
                let due_note = if item.due_date.is_empty() {
                    "hạn: không ghi trên chứng từ".to_string()
                } else {
                    format!("đến hạn {}", item.due_date)
                };
                out.push(format!(
                    "- {} {} ({}): {} [{}, {}]{overdue}",
                    item.symbol,
                    item.number,
                    item.partner_name,
                    money(&item.currency, item.total_minor),
                    item.bucket,
                    due_note,
                ));
            }
            let side_totals: Vec<&AgingSideTotals> = report
                .totals
                .iter()
                .filter(|t| t.side == side_label.0)
                .collect();
            for t in side_totals {
                let base = t.total_base_minor;
                out.push(format!(
                    "Tổng {}: {} — quy VND (tỷ giá ngày phát sinh): {base} VND",
                    t.currency,
                    money(&t.currency, t.total_minor),
                ));
            }
        }
        if !report.missing_fx.is_empty() {
            out.push(
                "\nCHÚ Ý — các khoản chưa quy được sang VND vì thiếu tỷ giá ngày phát sinh \
                 (nhờ admin nhập tỷ giá qua màn Kế toán → Danh mục/FX):"
                    .to_string(),
            );
            for note in &report.missing_fx {
                out.push(format!("- {note}"));
            }
        }
        Ok(out.join("\n"))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
    use super::*;
    use bean_memory::MemoryStore;
    use bean_security::CapWorkspace;
    use std::sync::atomic::AtomicBool;
    use tokio_util::sync::CancellationToken;

    /// (M47) Khi `as_of` bỏ trống, mốc công nợ phải là ngày của người dùng theo
    /// múi giờ trong `ToolCtx`, không phải ngày UTC. Dùng Kiritimati (UTC+14):
    /// phần lớn ngày UTC, ngày ở đây trước UTC một ngày — tool hardcode UTC sẽ lộ.
    #[tokio::test]
    async fn empty_as_of_uses_ctx_timezone_not_utc() {
        let dir = tempfile::tempdir().unwrap();
        let ws = Arc::new(CapWorkspace::open(dir.path().to_path_buf()).unwrap());
        let ctx = ToolCtx::for_project(
            ws,
            bean_types::SessionId::new(1),
            CancellationToken::new(),
            Arc::new(AtomicBool::new(false)),
        )
        .with_timezone("Pacific/Kiritimati");
        let tool = finance_aging(Arc::new(MemoryStore::new()));
        let out = tool
            .call(&ctx, serde_json::json!({"as_of": ""}))
            .await
            .unwrap();
        // Chấp nhận cả ngày tính trước lẫn sau lệnh gọi — đề phòng UTC vừa lật ngày
        // giữa hai điểm lấy mốc; ngoài khoảnh khắc đó, hardcode UTC sẽ fail.
        let before = bean_types::time::today_date_in("Pacific/Kiritimati").to_string();
        let after = bean_types::time::today_date_in("Pacific/Kiritimati").to_string();
        assert!(
            out.contains(&before) || out.contains(&after),
            "output phải chứa ngày theo múi giờ ctx ({before}): {out}"
        );
    }
}
