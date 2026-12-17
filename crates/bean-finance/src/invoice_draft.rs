//! Tool `finance_invoice_draft` — nhập **hóa đơn** đầu vào/đầu ra vào sổ (M41).
//!
//! # Bất biến
//!
//! * **`Confirm` + tag `finance-write`** — nhập chứng từ là dữ liệu pháp lý lưu
//!   trữ ≥ 10 năm (NĐ 123/2020 + TT 78/2021); người dùng xác nhận từng lượt.
//! * Bean **không phát hành** hóa đơn điện tử (D38.8) — tool chỉ ghi nhận chứng
//!   từ đã có thật vào sổ theo hóa đơn giấy/điện tử đối tác phát hành.
//! * Validate (MST 10/13 số, VAT 0/5/8/10, `total = net + vat`, trùng chứng từ)
//!   nằm ở **store** — lỗi trả nguyên văn cho model tự sửa.
//! * Trùng (kind, symbol, number) bị từ chối: một hóa đơn chỉ nhập một lần.

use std::borrow::Cow;
use std::sync::Arc;

use bean_memory::{NewFinanceInvoice, Store};
use bean_tools::{Tool, ToolAccess, ToolCtx, ToolError};
use bean_types::config::FINANCE_WRITE_TAG;
use bean_types::{Risk, ToolSpec};
use schemars::JsonSchema;
use serde::Deserialize;

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FinanceInvoiceDraftParams {
    /// `buy` = hóa đơn đầu vào (mua), `sell` = hóa đơn đầu ra (bán).
    pub kind: String,
    /// Ký hiệu hóa đơn trên chứng từ, ví dụ `C22TAA` (NĐ 123/2020).
    pub symbol: String,
    /// Số hóa đơn trên chứng từ, ví dụ `0001234`.
    pub number: String,
    /// Mã số thuế đối tác: 10 chữ số, hoặc 13 (kèm mã phụ).
    pub partner_tax_id: String,
    /// Tên đối tác trên hóa đơn.
    pub partner_name: String,
    /// Ngày hóa đơn `YYYY-MM-DD`.
    pub issue_date: String,
    /// Đồng tiền trên hóa đơn: `VND` hoặc `USD`.
    pub currency: String,
    /// Tiền trước thuế ở **đơn vị nhỏ nhất** (VND → đồng, USD → cent).
    pub net_minor: i64,
    /// Mức thuế GTGT (%): chỉ nhận 0, 5, 8, 10 theo luật VN hiện hành.
    pub vat_rate_pct: i32,
    /// TỔNG SỐ đã in trên hóa đơn (đơn vị nhỏ nhất) — store kiểm
    /// `total == net + vat`, số lệch là bị từ chối.
    pub total_minor: i64,
    /// Hạn thanh toán `YYYY-MM-DD` — bỏ trống nếu hóa đơn không ghi.
    #[serde(default)]
    pub due_date: String,
    /// Diễn giải nội dung hóa đơn (tối đa 500 ký tự).
    #[serde(default)]
    pub description: String,
}

/// Dựng tool `finance_invoice_draft`.
#[must_use]
pub fn finance_invoice_draft(store: Arc<dyn Store>) -> Arc<dyn Tool> {
    let spec = ToolSpec::new(
        "finance_invoice_draft",
        "Nhập MỘT hóa đơn đầu vào (buy) hoặc đầu ra (sell) đã có thật vào sổ kế toán — Bean \
         không phát hành hóa đơn, chỉ ghi nhận chứng từ. Cần đủ: ký hiệu + số trên hóa đơn, \
         MST đối tác (10/13 số), ngày, tiền tệ, tiền trước thuế, mức VAT (0/5/8/10) và tổng \
         số đã in. Trùng ký hiệu+số bị từ chối. Bản ghi chờ người dùng duyệt qua UI.",
        serde_json::json!({
            "type": "object",
            "properties": {
                "kind": {
                    "type": "string",
                    "enum": ["buy", "sell"],
                    "description": "buy = đầu vào (mua), sell = đầu ra (bán)."
                },
                "symbol": {
                    "type": "string",
                    "description": "Ký hiệu hóa đơn trên chứng từ, ví dụ C22TAA."
                },
                "number": {
                    "type": "string",
                    "description": "Số hóa đơn trên chứng từ, ví dụ 0001234."
                },
                "partner_tax_id": {
                    "type": "string",
                    "description": "MST đối tác: 10 hoặc 13 chữ số."
                },
                "partner_name": {
                    "type": "string",
                    "description": "Tên đối tác trên hóa đơn."
                },
                "issue_date": {
                    "type": "string",
                    "description": "Ngày hóa đơn YYYY-MM-DD."
                },
                "currency": {
                    "type": "string",
                    "enum": ["VND", "USD"],
                    "description": "Đồng tiền trên hóa đơn."
                },
                "net_minor": {
                    "type": "integer",
                    "description": "Tiền trước thuế, đơn vị nhỏ nhất (VND: đồng, USD: cent)."
                },
                "vat_rate_pct": {
                    "type": "integer",
                    "enum": [0, 5, 8, 10],
                    "description": "Mức thuế GTGT (%)."
                },
                "total_minor": {
                    "type": "integer",
                    "description": "Tổng số đã in trên hóa đơn (đơn vị nhỏ nhất) — phải bằng net + vat."
                },
                "due_date": {
                    "type": "string",
                    "description": "Hạn thanh toán YYYY-MM-DD, bỏ trống nếu không ghi."
                },
                "description": {
                    "type": "string",
                    "description": "Diễn giải nội dung, tối đa 500 ký tự."
                }
            },
            "required": ["kind", "symbol", "number", "partner_tax_id", "partner_name",
                         "issue_date", "currency", "net_minor", "vat_rate_pct", "total_minor"],
            "additionalProperties": false
        }),
    );
    Arc::new(FinanceInvoiceDraftTool { store, spec })
}

struct FinanceInvoiceDraftTool {
    store: Arc<dyn Store>,
    spec: ToolSpec,
}

#[async_trait::async_trait]
impl Tool for FinanceInvoiceDraftTool {
    fn spec(&self) -> ToolSpec {
        self.spec.clone()
    }

    fn risk(&self, _args: &serde_json::Value) -> Risk {
        Risk::Confirm
    }

    /// (M41) Chỉ role giữ tag `finance-write` mới thấy/gọi.
    fn access(&self) -> ToolAccess<'_> {
        ToolAccess {
            required_tags: Cow::Borrowed(&[FINANCE_WRITE_TAG]),
            ..ToolAccess::default()
        }
    }

    /// Dữ liệu do agent tự tạo — không bọc `<untrusted_content>`.
    fn marks_untrusted(&self) -> bool {
        false
    }

    async fn call(&self, ctx: &ToolCtx, args: serde_json::Value) -> Result<String, ToolError> {
        let params: FinanceInvoiceDraftParams =
            bean_tools::typed::deserialize_params(args, &self.spec.parameters)
                .map_err(|err| ToolError::InvalidArgs(err.to_string()))?;
        let invoice = NewFinanceInvoice {
            kind: params.kind.trim().to_ascii_lowercase(),
            symbol: params.symbol,
            number: params.number,
            partner_tax_id: params.partner_tax_id,
            partner_name: params.partner_name,
            issue_date: params.issue_date.trim().to_string(),
            currency: params.currency.trim().to_uppercase(),
            net_minor: params.net_minor,
            vat_rate_pct: params.vat_rate_pct,
            total_minor: params.total_minor,
            due_date: params.due_date.trim().to_string(),
            description: params.description,
        };
        let created_by = format!("agent:s{}", ctx.session);
        let record = self
            .store
            .create_finance_invoice(&invoice, &created_by)
            .await
            .map_err(|err| ToolError::Internal(err.to_string()))?;
        let kind_label = if record.kind == "buy" {
            "đầu vào (mua)"
        } else {
            "đầu ra (bán)"
        };
        Ok(format!(
            "Đã nhập hóa đơn {} id={} — số {}/{} {}, MST {}, ngày {}, net {} {}, VAT {}% \
             ({} {}), tổng {} {}. Trạng thái: chưa thanh toán, chờ đối chiếu thanh toán \
             qua UI (màn Kế toán).",
            kind_label,
            record.id,
            record.symbol,
            record.number,
            record.currency,
            record.partner_tax_id,
            record.issue_date,
            record.net_minor,
            record.currency,
            record.vat_rate_pct,
            record.vat_minor,
            record.currency,
            record.total_minor,
            record.currency
        ))
    }
}
