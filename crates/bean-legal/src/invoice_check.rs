//! Tool `legal_check_invoice` — đối chiếu hình thức hóa đơn với NĐ 123/2020
//! và TT 78/2021 (M42).
//!
//! # Bất biến
//!
//! * **`Safe` + tag `legal-read`** — chỉ đọc hóa đơn từ sổ, không ghi, không
//!   mạng. Dữ liệu đã qua validate nghiệp vụ của store M41; tool kiểm **lại
//!   hình thức theo khung pháp lý** để phát hiện lệch, không sửa gì.
//! * Kiểm chỉ **hình thức** (MST 10/13 số, ngày phát hành, mức thuế, tổng
//!   tiền, trường bắt buộc) — KHÔNG thay được cơ quan thuế; output luôn nói
//!   rõ kết luận tham khảo, không phải quyết định thuế.
//! * `marks_untrusted = false` — dữ liệu nội bộ do chính sổ sinh ra.

use std::borrow::Cow;
use std::sync::Arc;

use bean_memory::Store;
use bean_tools::{Tool, ToolAccess, ToolCtx, ToolError};
use bean_types::config::LEGAL_READ_TAG;
use bean_types::{Risk, ToolSpec};
use chrono::NaiveDate;
use schemars::JsonSchema;
use serde::Deserialize;

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LegalCheckInvoiceParams {
    /// Số hóa đơn gần nhất cần kiểm (mặc định 50, tối đa 200).
    #[serde(default)]
    pub limit: Option<u32>,
}

/// Dựng tool `legal_check_invoice`.
#[must_use]
pub fn legal_check_invoice(store: Arc<dyn Store>) -> Arc<dyn Tool> {
    let spec = ToolSpec::new(
        "legal_check_invoice",
        "Kiểm tra HÌNH THỨC hóa đơn đã nhập sổ theo NĐ 123/2020/NĐ-CP và TT 78/2021: mã số \
         thuế 10/13 chữ số, ngày phát hành hợp lệ, mức thuế GTGT 0/5/8/10%, tổng tiền = tiền \
         trước thuế + thuế, đủ trường bắt buộc. Trả danh sách hóa đơn có vấn đề kèm mô tả. \
         Kết luận chỉ mang tính tham khảo — không thay được cơ quan thuế.",
        serde_json::json!({
            "type": "object",
            "properties": {
                "limit": {
                    "type": "integer",
                    "description": "Số hóa đơn gần nhất cần kiểm, tối đa 200. Bỏ trống = 50."
                }
            },
            "required": [],
            "additionalProperties": false
        }),
    );
    Arc::new(LegalCheckInvoiceTool { store, spec })
}

struct LegalCheckInvoiceTool {
    store: Arc<dyn Store>,
    spec: ToolSpec,
}

/// MST doanh nghiệp 10 chữ số hoặc 13 (10 + mã phụ 3 số), chỉ chữ số.
fn tax_id_ok(tax_id: &str) -> bool {
    (tax_id.len() == 10 || tax_id.len() == 13) && tax_id.chars().all(|c| c.is_ascii_digit())
}

/// Các vấn đề hình thức của MỘT hóa đơn; rỗng = đạt. Dùng chung bởi tool
/// `legal_check_invoice` và REST `GET /api/legal/check/invoices` (một nguồn
/// chân lý).
#[must_use]
pub fn invoice_form_issues(invoice: &bean_memory::FinanceInvoice) -> Vec<String> {
    let mut issues = Vec::new();
    if invoice.symbol.trim().is_empty() {
        issues.push("thiếu ký hiệu hóa đơn".into());
    }
    if invoice.number.trim().is_empty() {
        issues.push("thiếu số hóa đơn".into());
    }
    if invoice.partner_name.trim().is_empty() {
        issues.push("thiếu tên người bán/người mua".into());
    }
    if invoice.currency.trim().is_empty() {
        issues.push("thiếu đồng tiền".into());
    }
    if !tax_id_ok(invoice.partner_tax_id.trim()) {
        issues.push(format!(
            "mã số thuế `{}` không đúng hình thức 10/13 chữ số",
            invoice.partner_tax_id.trim()
        ));
    }
    if NaiveDate::parse_from_str(invoice.issue_date.trim(), "%Y-%m-%d").is_err() {
        issues.push(format!(
            "ngày phát hành `{}` không hợp lệ (cần YYYY-MM-DD)",
            invoice.issue_date.trim()
        ));
    }
    if !matches!(invoice.vat_rate_pct, 0 | 5 | 8 | 10) {
        issues.push(format!(
            "mức thuế GTGT {}% không hợp lệ (0/5/8/10)",
            invoice.vat_rate_pct
        ));
    }
    if invoice.total_minor != invoice.net_minor + invoice.vat_minor {
        issues.push(format!(
            "tổng tiền {} ≠ tiền trước thuế {} + thuế {}",
            invoice.total_minor, invoice.net_minor, invoice.vat_minor
        ));
    }
    issues
}

#[async_trait::async_trait]
impl Tool for LegalCheckInvoiceTool {
    fn spec(&self) -> ToolSpec {
        self.spec.clone()
    }

    fn risk(&self, _args: &serde_json::Value) -> Risk {
        Risk::Safe
    }

    /// (M42) Chỉ role giữ tag `legal-read` mới thấy/gọi tool này.
    fn access(&self) -> ToolAccess<'_> {
        ToolAccess {
            required_tags: Cow::Borrowed(&[LEGAL_READ_TAG]),
            ..ToolAccess::default()
        }
    }

    /// Dữ liệu nội bộ từ sổ — không bọc `<untrusted_content>`.
    fn marks_untrusted(&self) -> bool {
        false
    }

    async fn call(&self, _ctx: &ToolCtx, args: serde_json::Value) -> Result<String, ToolError> {
        let params: LegalCheckInvoiceParams =
            bean_tools::typed::deserialize_params(args, &self.spec.parameters)
                .map_err(|err| ToolError::InvalidArgs(err.to_string()))?;
        let limit = params.limit.unwrap_or(50).min(200);
        let invoices = self
            .store
            .list_finance_invoices(limit)
            .await
            .map_err(|err| ToolError::Internal(err.to_string()))?;
        if invoices.is_empty() {
            return Ok("Sổ chưa có hóa đơn nào để kiểm tra.".into());
        }
        let mut flagged: Vec<(i64, Vec<String>)> = Vec::new();
        for invoice in &invoices {
            let issues = invoice_form_issues(invoice);
            if !issues.is_empty() {
                flagged.push((invoice.id, issues));
            }
        }
        let ok_count = invoices.len() - flagged.len();
        if flagged.is_empty() {
            return Ok(format!(
                "Đã kiểm hình thức {} hóa đơn theo NĐ 123/2020 + TT 78/2021: tất cả ĐẠT. \
                 Kết luận tham khảo — không thay được cơ quan thuế.",
                invoices.len()
            ));
        }
        let mut out = format!(
            "Đã kiểm hình thức {} hóa đơn theo NĐ 123/2020 + TT 78/2021: {} đạt, {} có vấn đề \
             (kết luận tham khảo — không thay được cơ quan thuế). Hóa đơn có vấn đề:",
            invoices.len(),
            ok_count,
            flagged.len()
        );
        for (id, issues) in &flagged {
            out.push_str(&format!("\n- hóa đơn #{id}: {}.", issues.join("; ")));
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
    use super::tax_id_ok;

    #[test]
    fn tax_id_accepts_10_and_13_digits_only() {
        assert!(tax_id_ok("0123456789"));
        assert!(tax_id_ok("0123456789001"));
        assert!(!tax_id_ok("012345678")); // 9 số
        assert!(!tax_id_ok("01234567890")); // 11 số
        assert!(!tax_id_ok("01234567-9")); // có ký tự lạ
        assert!(!tax_id_ok(""));
    }
}
