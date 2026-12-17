//! Tool `finance_report` — đọc báo cáo sổ, read-only (M41).
//!
//! # Bất biến
//!
//! * **`Safe`** — chỉ đọc store, không đụng file, không ra mạng. Rủi ro nằm ở
//!   *rò dữ liệu tài chính*, xử lý bằng RBAC tag `finance-read` thay vì xác nhận.
//! * Chỉ bút toán **đã đăng** vào báo cáo — số nháp agent vừa tạo không bịa vào
//!   sổ cái, tránh model tưởng số nháp là số chính thức.
//! * `marks_untrusted = false` — dữ liệu nội bộ do chính sổ sinh ra.

use std::borrow::Cow;
use std::sync::Arc;

use bean_memory::Store;
use bean_tools::{Tool, ToolAccess, ToolCtx, ToolError};
use bean_types::config::FINANCE_READ_TAG;
use bean_types::{Risk, ToolSpec};
use schemars::JsonSchema;
use serde::Deserialize;

/// Loại báo cáo agent có thể xin.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FinanceReportParams {
    /// Loại báo cáo: `trial_balance` (cân đối số phát sinh), `pnl` (lãi/lỗ),
    /// `budget` (ngân sách so thực tế).
    pub kind: String,
    /// Kỳ báo cáo, định dạng `YYYY-MM`, ví dụ `2026-12`.
    pub period: String,
}

/// Dựng tool `finance_report`.
#[must_use]
pub fn finance_report(store: Arc<dyn Store>) -> Arc<dyn Tool> {
    let spec = ToolSpec::new(
        "finance_report",
        "Đọc báo cáo kế toán của sổ theo kỳ (chỉ tính bút toán ĐÃ ĐỆ TRÌNH — draft không tính). \
         kind: `trial_balance` = cân đối số phát sinh theo tài khoản; `pnl` = doanh thu/chi phí/\
         lãi; `budget` = ngân sách so với thực tế. Mọi số tiền quy VND.",
        serde_json::json!({
            "type": "object",
            "properties": {
                "kind": {
                    "type": "string",
                    "enum": ["trial_balance", "pnl", "budget"],
                    "description": "Loại báo cáo cần xem."
                },
                "period": {
                    "type": "string",
                    "description": "Kỳ báo cáo YYYY-MM, ví dụ '2026-12'."
                }
            },
            "required": ["kind", "period"],
            "additionalProperties": false
        }),
    );
    Arc::new(FinanceReportTool { store, spec })
}

struct FinanceReportTool {
    store: Arc<dyn Store>,
    spec: ToolSpec,
}

/// Định dạng số tiền minor units kèm chú thích đơn vị cho model.
fn money(minor: i64) -> String {
    format!("{minor} VND (minor units — VND: đồng)")
}

#[async_trait::async_trait]
impl Tool for FinanceReportTool {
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

    /// Dữ liệu nội bộ từ sổ — không bọc `<untrusted_content>`.
    fn marks_untrusted(&self) -> bool {
        false
    }

    async fn call(&self, _ctx: &ToolCtx, args: serde_json::Value) -> Result<String, ToolError> {
        let params: FinanceReportParams =
            bean_tools::typed::deserialize_params(args, &self.spec.parameters)
                .map_err(|err| ToolError::InvalidArgs(err.to_string()))?;
        match params.kind.as_str() {
            "trial_balance" => {
                let rows = self
                    .store
                    .finance_trial_balance(&params.period)
                    .await
                    .map_err(|err| ToolError::Internal(err.to_string()))?;
                if rows.is_empty() {
                    return Ok(format!(
                        "Kỳ {} chưa có bút toán nào đã đăng vào sổ cái.",
                        params.period
                    ));
                }
                let mut out = Vec::with_capacity(rows.len() + 2);
                out.push(format!(
                    "Cân đối số phát sinh kỳ {} (VND, chỉ bút toán đã đăng):",
                    params.period
                ));
                for row in &rows {
                    out.push(format!(
                        "- TK {} ({}): Nợ {} / Có {}",
                        row.account_code,
                        row.account_name,
                        money(row.debit_base_minor),
                        money(row.credit_base_minor)
                    ));
                }
                Ok(out.join("\n"))
            }
            "pnl" => {
                let pnl = self
                    .store
                    .finance_pnl(&params.period)
                    .await
                    .map_err(|err| ToolError::Internal(err.to_string()))?;
                Ok(format!(
                    "Kết quả kinh doanh kỳ {}:\n- Doanh thu: {}\n- Chi phí: {}\n- Lãi: {}",
                    pnl.period,
                    money(pnl.revenue_base_minor),
                    money(pnl.expense_base_minor),
                    money(pnl.profit_base_minor)
                ))
            }
            "budget" => {
                let rows = self
                    .store
                    .finance_budget_vs_actual(&params.period)
                    .await
                    .map_err(|err| ToolError::Internal(err.to_string()))?;
                if rows.is_empty() {
                    return Ok(format!(
                        "Kỳ {} chưa đặt hạn mức ngân sách nào — nhờ admin ghi hạn mức qua \
                         UI (màn Kế toán) trước khi đối chiếu.",
                        params.period
                    ));
                }
                let mut out = Vec::with_capacity(rows.len() + 2);
                out.push(format!("Ngân sách so thực tế kỳ {} (VND):", params.period));
                for row in &rows {
                    let over = row.actual_base_minor > row.budget_base_minor;
                    out.push(format!(
                        "- TK {} ({}): ngân sách {} / thực tế {}{}",
                        row.account_code,
                        row.account_name,
                        money(row.budget_base_minor),
                        money(row.actual_base_minor),
                        if over { " — VƯỢT NGÂN SÁCH" } else { "" }
                    ));
                }
                Ok(out.join("\n"))
            }
            other => Err(ToolError::InvalidArgs(format!(
                "kind không hợp lệ: `{other}` (chỉ nhận trial_balance / pnl / budget)"
            ))),
        }
    }
}
