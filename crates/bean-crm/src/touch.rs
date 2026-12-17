//! Tool `crm_log_touch` — ghi một lượt tiếp xúc (M43, D40).
//!
//! # Bất biến
//!
//! * **`Confirm` + tag `crm-write`** — danh bạ CRM là dữ liệu của công ty;
//!   người dùng phải xác nhận từng lượt ghi. Validate nghiệp vụ (name bắt
//!   buộc, email có `@`, ngày `YYYY-MM-DD`) nằm ở **store**
//!   ([`bean_memory::traits::CrmStore`]) — tool không tự kiểm lại, lỗi store
//!   trả nguyên văn cho model tự sửa.
//! * **Không gửi gì ra ngoài** — tool chỉ ghi sổ nội bộ; email/họp thật do
//!   người dùng tự thực hiện (D40).
//! * `created_by` ghi `agent:s<session>` — truy được nguồn gốc mọi lượt ghi.

use std::borrow::Cow;
use std::sync::Arc;

use bean_memory::{NewCrmContact, NewCrmTouch, Store};
use bean_tools::{Tool, ToolAccess, ToolCtx, ToolError};
use bean_types::config::CRM_WRITE_TAG;
use bean_types::{Risk, ToolSpec};
use schemars::JsonSchema;
use serde::Deserialize;

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CrmLogTouchParams {
    /// Id liên hệ đã có (tra bằng `crm_lookup` trước). Bỏ trống/hay rỗng = tạo
    /// liên hệ MỚI từ `name` + thông tin kèm theo.
    #[serde(default)]
    pub contact_id: Option<i64>,
    /// Tên người liên hệ — bắt buộc khi tạo liên hệ mới, tối đa 200 ký tự.
    pub name: String,
    /// Công ty/tổ chức, tuỳ chọn, tối đa 200 ký tự.
    #[serde(default)]
    pub company: String,
    /// Email, tuỳ chọn (phải có đúng một `@`), tối đa 200 ký tự.
    #[serde(default)]
    pub email: String,
    /// Số điện thoại, tuỳ chọn, tối đa 200 ký tự.
    #[serde(default)]
    pub phone: String,
    /// Tóm tắt lượt tiếp xúc — bắt buộc, tối đa 2000 ký tự (cuộc gọi, buổi
    /// họp, nội dung email…).
    pub summary: String,
    /// Việc cần làm tiếp theo, tuỳ chọn, tối đa 500 ký tự.
    #[serde(default)]
    pub next_action: String,
    /// Ngày hẹn cho việc tiếp theo `YYYY-MM-DD`, tuỳ chọn — có ngày thì lượt
    /// này sẽ xuất hiện trong nhắc follow-up (`[crm.reminders]`).
    #[serde(default)]
    pub next_action_date: String,
}

/// Dựng tool `crm_log_touch`.
#[must_use]
pub fn crm_log_touch(store: Arc<dyn Store>) -> Arc<dyn Tool> {
    let spec = ToolSpec::new(
        "crm_log_touch",
        "Ghi một LƯỢT TIẾP XÚC với khách hàng vào sổ CRM: tạo liên hệ mới (khi chưa có \
         contact_id) hoặc ghi tiếp vào liên hệ đã có. Chỉ GHI SỔ nội bộ — không gửi email, \
         không nhắn tin, không đăng bài: mọi hành động ra ngoài do người dùng tự làm. Nếu hẹn \
         việc tiếp theo có ngày (YYYY-MM-DD), Bean sẽ nhắc follow-up đúng hạn.",
        serde_json::json!({
            "type": "object",
            "properties": {
                "contact_id": {
                    "type": "integer",
                    "description": "Id liên hệ đã có (tra bằng crm_lookup). Bỏ trống = tạo liên hệ mới từ name."
                },
                "name": {
                    "type": "string",
                    "description": "Tên người liên hệ — bắt buộc khi tạo liên hệ mới."
                },
                "company": {"type": "string", "description": "Công ty/tổ chức, tuỳ chọn."},
                "email": {"type": "string", "description": "Email, tuỳ chọn (phải có đúng một @)."},
                "phone": {"type": "string", "description": "Số điện thoại, tuỳ chọn."},
                "summary": {
                    "type": "string",
                    "description": "Tóm tắt lượt tiếp xúc — bắt buộc, tối đa 2000 ký tự."
                },
                "next_action": {
                    "type": "string",
                    "description": "Việc cần làm tiếp theo, tuỳ chọn, tối đa 500 ký tự."
                },
                "next_action_date": {
                    "type": "string",
                    "description": "Ngày hẹn YYYY-MM-DD, tuỳ chọn — dùng cho nhắc follow-up."
                }
            },
            "required": ["name", "summary"],
            "additionalProperties": false
        }),
    );
    Arc::new(CrmLogTouchTool { store, spec })
}

struct CrmLogTouchTool {
    store: Arc<dyn Store>,
    spec: ToolSpec,
}

#[async_trait::async_trait]
impl Tool for CrmLogTouchTool {
    fn spec(&self) -> ToolSpec {
        self.spec.clone()
    }

    fn risk(&self, _args: &serde_json::Value) -> Risk {
        Risk::Confirm
    }

    /// (M43) Chỉ role giữ tag `crm-write` mới thấy/gọi; tag này bị
    /// `validate_rbac` chặn cấp cùng dev-write/infra-* (D40).
    fn access(&self) -> ToolAccess<'_> {
        ToolAccess {
            required_tags: Cow::Borrowed(&[CRM_WRITE_TAG]),
            ..ToolAccess::default()
        }
    }

    /// Dữ liệu do agent tự ghi — không bọc `<untrusted_content>`; nội dung
    /// khách hiển thị thuần ở UI.
    fn marks_untrusted(&self) -> bool {
        false
    }

    async fn call(&self, ctx: &ToolCtx, args: serde_json::Value) -> Result<String, ToolError> {
        let params: CrmLogTouchParams =
            bean_tools::typed::deserialize_params(args, &self.spec.parameters)
                .map_err(|err| ToolError::InvalidArgs(err.to_string()))?;
        let created_by = format!("agent:s{}", ctx.session);
        let contact_id = match params.contact_id {
            Some(id) if id > 0 => id,
            Some(_) => {
                return Err(ToolError::InvalidArgs(
                    "contact_id phải là số dương — bỏ trống để tạo liên hệ mới".into(),
                ));
            }
            None => {
                let contact = self
                    .store
                    .create_crm_contact(
                        &NewCrmContact {
                            name: params.name.trim().to_string(),
                            company: params.company.trim().to_string(),
                            email: params.email.trim().to_string(),
                            phone: params.phone.trim().to_string(),
                            notes: String::new(),
                        },
                        &created_by,
                    )
                    .await
                    .map_err(|err| ToolError::Internal(err.to_string()))?;
                contact.id
            }
        };
        let touch = self
            .store
            .create_crm_touch(
                &NewCrmTouch {
                    contact_id,
                    summary: params.summary.trim().to_string(),
                    next_action: params.next_action.trim().to_string(),
                    next_action_date: params.next_action_date.trim().to_string(),
                },
                &created_by,
            )
            .await
            .map_err(|err| ToolError::Internal(err.to_string()))?;
        let mut out = format!(
            "Đã ghi lượt tiếp xúc id={} vào liên hệ #{contact_id}. Chỉ là GHI SỔ nội bộ — nếu \
             khách cần phản hồi thật (email/họp), người dùng tự thực hiện hoặc yêu cầu tường \
             minh và Bean không tự gửi gì (D40).",
            touch.id
        );
        if !touch.next_action.is_empty() {
            let date = if touch.next_action_date.is_empty() {
                String::from("không hẹn ngày cụ thể")
            } else {
                touch.next_action_date.clone()
            };
            out.push_str(&format!(
                " Việc tiếp theo: {} ({date}) — sẽ vào nhắc follow-up khi đến hạn.",
                touch.next_action
            ));
        }
        Ok(out)
    }
}
