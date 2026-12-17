//! Tool `finance_entry_draft` — tạo **bút toán nháp** (M41).
//!
//! # Bất biến
//!
//! * **`Confirm` + tag `finance-write`** — ghi vào sổ là dữ liệu pháp lý; người
//!   dùng phải xác nhận từng lượt. Duyệt đăng sổ (draft → posted) KHÔNG nằm ở
//!   đây và không tồn tại dưới dạng tool (D38.3): agent tạo nháp, người thật
//!   duyệt qua REST step-up.
//! * Validate cân Nợ/Có, tỷ giá, danh mục... nằm ở **store** — tool không tự
//!   kiểm lại để luật chỉ có một nguồn; lỗi store trả về nguyên văn cho model
//!   tự sửa (mục 6: lỗi tool không làm hỏng vòng lặp).
//! * `created_by` ghi `agent:s<session>` — truy được nguồn gốc mọi bút toán.

use std::borrow::Cow;
use std::sync::Arc;

use bean_memory::{JournalSide, NewJournalEntry, NewJournalLine, Store};
use bean_tools::{Tool, ToolAccess, ToolCtx, ToolError};
use bean_types::config::FINANCE_WRITE_TAG;
use bean_types::{Risk, ToolSpec};
use schemars::JsonSchema;
use serde::Deserialize;

/// Một dòng Nợ/Có của bút toán nháp.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EntryLineParams {
    /// Số hiệu tài khoản theo Thông tư 200, ví dụ `111` (tiền mặt), `511`
    /// (doanh thu), `642` (chi phí quản lý). Phải có sẵn trong danh mục.
    pub account_code: String,
    /// Đồng tiền của dòng: `VND` hoặc `USD`.
    pub currency: String,
    /// Số tiền ở **đơn vị nhỏ nhất** của đồng tiền (VND → đồng, USD → cent):
    /// 10.500.000đ → `10500000`; 250.50 USD → `25050`. Luôn dương.
    pub amount_minor: i64,
    /// Bên sổ: `debit` (Nợ) hoặc `credit` (Có). Tổng Nợ phải bằng tổng Có.
    pub side: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FinanceEntryDraftParams {
    /// Ngày chứng từ `YYYY-MM-DD` — tỷ giá quy đổi áp theo NGÀY này.
    pub entry_date: String,
    /// Diễn giải ngắn gọn nội dung nghiệp vụ (tối đa 500 ký tự).
    pub description: String,
    /// Các dòng Nợ/Có (ít nhất 1 dòng, tối đa 100). Tổng Nợ = tổng Có sau khi
    /// quy VND theo tỷ giá ngày chứng từ — lệch là bị từ chối.
    pub lines: Vec<EntryLineParams>,
}

/// Dựng tool `finance_entry_draft`.
#[must_use]
pub fn finance_entry_draft(store: Arc<dyn Store>) -> Arc<dyn Tool> {
    let spec = ToolSpec::new(
        "finance_entry_draft",
        "Tạo BÚT TOÁN NHÁP vào sổ kế toán (ghi sổ kép). Bút toán chỉ là nháp — người dùng \
         phải duyệt qua giao diện thì mới vào sổ cái. Mỗi dòng cần: tài khoản theo Thông tư \
         200, tiền tệ (VND/USD), số tiền ở đơn vị nhỏ nhất (VND: đồng, USD: cent), bên \
         debit(Nợ)/credit(Có). Tổng Nợ phải bằng tổng Có sau quy VND.",
        serde_json::json!({
            "type": "object",
            "properties": {
                "entry_date": {
                    "type": "string",
                    "description": "Ngày chứng từ YYYY-MM-DD. USD cần tỷ giá đã ghi cho đúng ngày."
                },
                "description": {
                    "type": "string",
                    "description": "Diễn giải nội dung nghiệp vụ, tối đa 500 ký tự."
                },
                "lines": {
                    "type": "array",
                    "minItems": 1,
                    "items": {
                        "type": "object",
                        "properties": {
                            "account_code": {
                                "type": "string",
                                "description": "Số hiệu TK theo TT200, ví dụ 111, 511, 642."
                            },
                            "currency": {
                                "type": "string",
                                "enum": ["VND", "USD"],
                                "description": "Đồng tiền của dòng."
                            },
                            "amount_minor": {
                                "type": "integer",
                                "description": "Số tiền ở đơn vị nhỏ nhất, luôn dương (VND: đồng, USD: cent)."
                            },
                            "side": {
                                "type": "string",
                                "enum": ["debit", "credit"],
                                "description": "Bên sổ: debit = Nợ, credit = Có."
                            }
                        },
                        "required": ["account_code", "currency", "amount_minor", "side"],
                        "additionalProperties": false
                    },
                    "description": "Các dòng Nợ/Có — tổng Nợ phải bằng tổng Có."
                }
            },
            "required": ["entry_date", "description", "lines"],
            "additionalProperties": false
        }),
    );
    Arc::new(FinanceEntryDraftTool { store, spec })
}

struct FinanceEntryDraftTool {
    store: Arc<dyn Store>,
    spec: ToolSpec,
}

#[async_trait::async_trait]
impl Tool for FinanceEntryDraftTool {
    fn spec(&self) -> ToolSpec {
        self.spec.clone()
    }

    fn risk(&self, _args: &serde_json::Value) -> Risk {
        Risk::Confirm
    }

    /// (M41) Chỉ role giữ tag `finance-write` mới thấy/gọi; tag này bị
    /// `validate_rbac` chặn cấp cùng dev-write/infra-scan (tách biệt nghĩa vụ).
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
        let params: FinanceEntryDraftParams =
            bean_tools::typed::deserialize_params(args, &self.spec.parameters)
                .map_err(|err| ToolError::InvalidArgs(err.to_string()))?;
        let lines: Vec<NewJournalLine> = params
            .lines
            .iter()
            .map(|line| {
                Ok(NewJournalLine {
                    account_code: line.account_code.trim().to_string(),
                    currency: line.currency.trim().to_uppercase(),
                    amount_minor: line.amount_minor,
                    side: match line.side.trim().to_ascii_lowercase().as_str() {
                        "debit" => JournalSide::Debit,
                        "credit" => JournalSide::Credit,
                        other => {
                            return Err(ToolError::InvalidArgs(format!(
                                "side không hợp lệ: `{other}` (chỉ nhận debit/credit)"
                            )));
                        }
                    },
                })
            })
            .collect::<Result<_, ToolError>>()?;
        let entry = NewJournalEntry {
            entry_date: params.entry_date.trim().to_string(),
            description: params.description,
            // Nguồn tạo ghi nguyên văn để audit truy được (mục 15.8).
            source: "agent".into(),
            lines,
        };
        let created_by = format!("agent:s{}", ctx.session);
        let record = self
            .store
            .create_finance_entry_draft(&entry, &created_by)
            .await
            .map_err(|err| ToolError::Internal(err.to_string()))?;
        // Trả lại base đã tính để model nói đúng số quy VND, không tự nhân tỷ giá.
        let mut out = format!(
            "Đã tạo bút toán NHÁP id={} ngày {} kỳ {} — CHỜ NGƯỜI DÙNG DUYỆT qua UI \
             (màn Kế toán) thì mới vào sổ. Đừng báo đây là số đã ghi sổ.\nDòng bút toán:",
            record.id, record.entry_date, record.period
        );
        for line in &record.lines {
            out.push_str(&format!(
                "\n- {} TK {} {}: {} {} (quy VND: {}, tỷ giá {})",
                if line.side == JournalSide::Debit {
                    "Nợ"
                } else {
                    "Có"
                },
                line.account_code,
                line.currency,
                line.amount_minor,
                line.currency,
                line.amount_base_minor,
                line.rate_scaled
            ));
        }
        Ok(out)
    }
}
