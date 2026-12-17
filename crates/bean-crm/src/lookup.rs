//! Tool `crm_lookup` — tra liên hệ theo truy vấn (M43, D40).
//!
//! # Bất biến
//!
//! * **`Safe` + tag `crm-read`** — chỉ đọc store, không ghi, không mạng.
//! * **KHÔNG có tool liệt kê toàn bộ danh bạ** — truy vấn rỗng bị từ chối 422;
//!   đây là bất biến D40 chống bulk-read rò rỉ danh sách khách hàng.
//! * `marks_untrusted = false` — tool chỉ chuyển tiếp dữ liệu sổ nội bộ; nội
//!   dung ghi chú khách vẫn là dữ liệu không tin cậy ở tầng UI (mục 12.3).

use std::borrow::Cow;
use std::sync::Arc;

use bean_memory::Store;
use bean_tools::{Tool, ToolAccess, ToolCtx, ToolError};
use bean_types::config::CRM_READ_TAG;
use bean_types::{Risk, ToolSpec};
use schemars::JsonSchema;
use serde::Deserialize;

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CrmLookupParams {
    /// Từ khóa tra liên hệ: khớp tên, công ty hoặc email (bắt buộc, không
    /// nhận truy vấn rỗng — không có cách liệt kê toàn bộ danh bạ).
    pub query: String,
    /// Số liên hệ tối đa trả về (mặc định 5, tối đa 20).
    #[serde(default)]
    pub limit: Option<u32>,
}

/// Dựng tool `crm_lookup`.
#[must_use]
pub fn crm_lookup(store: Arc<dyn Store>) -> Arc<dyn Tool> {
    let spec = ToolSpec::new(
        "crm_lookup",
        "Tra DANH BẠ khách hàng theo từ khóa (khớp tên, công ty hoặc email). Trả về liên hệ \
         kèm vài lượt tiếp xúc gần nhất. Bắt buộc có từ khóa — không tồn tại cách liệt kê toàn \
         bộ danh bạ. Dùng khi cần biết đã từng tiếp xúc với ai, hẹn gì, khi nào.",
        serde_json::json!({
            "type": "object",
            "properties": {
                "query": {
                    "type": "string",
                    "description": "Từ khóa tra: một phần tên người, tên công ty hoặc email."
                },
                "limit": {
                    "type": "integer",
                    "description": "Số liên hệ tối đa trả về, tối đa 20. Bỏ trống = 5."
                }
            },
            "required": ["query"],
            "additionalProperties": false
        }),
    );
    Arc::new(CrmLookupTool { store, spec })
}

struct CrmLookupTool {
    store: Arc<dyn Store>,
    spec: ToolSpec,
}

#[async_trait::async_trait]
impl Tool for CrmLookupTool {
    fn spec(&self) -> ToolSpec {
        self.spec.clone()
    }

    fn risk(&self, _args: &serde_json::Value) -> Risk {
        Risk::Safe
    }

    /// (M43) Chỉ role giữ tag `crm-read` mới thấy/gọi tool này.
    fn access(&self) -> ToolAccess<'_> {
        ToolAccess {
            required_tags: Cow::Borrowed(&[CRM_READ_TAG]),
            ..ToolAccess::default()
        }
    }

    /// Dữ liệu nội bộ từ sổ CRM — không bọc `<untrusted_content>`; nội dung
    /// ghi chú khách vẫn hiển thị thuần ở UI.
    fn marks_untrusted(&self) -> bool {
        false
    }

    async fn call(&self, _ctx: &ToolCtx, args: serde_json::Value) -> Result<String, ToolError> {
        let params: CrmLookupParams =
            bean_tools::typed::deserialize_params(args, &self.spec.parameters)
                .map_err(|err| ToolError::InvalidArgs(err.to_string()))?;
        let query = params.query.trim();
        if query.is_empty() {
            // Bất biến D40: không bulk-read toàn sổ.
            return Err(ToolError::InvalidArgs(
                "query bắt buộc — không có tool liệt kê toàn bộ danh bạ (D40)".into(),
            ));
        }
        let limit = params.limit.unwrap_or(5).clamp(1, 20);
        let contacts = self
            .store
            .list_crm_contacts(Some(query), false, limit)
            .await
            .map_err(|err| ToolError::Internal(err.to_string()))?;
        if contacts.is_empty() {
            return Ok(format!(
                "Không tìm thấy liên hệ CRM nào khớp `{query}`. Nếu khách là người mới, dùng \
                 crm_log_touch với `contact_id` bỏ trống để tạo liên hệ + ghi lượt tiếp xúc."
            ));
        }
        let mut out = format!("Tìm thấy {} liên hệ khớp `{query}`:", contacts.len());
        for contact in &contacts {
            let company = if contact.company.is_empty() {
                String::from("(không ghi công ty)")
            } else {
                contact.company.clone()
            };
            out.push_str(&format!(
                "\n- #{} {} — {}",
                contact.id, contact.name, company
            ));
            let channel = format_contact_channel(contact);
            if !channel.is_empty() {
                out.push_str(&format!(" | {channel}"));
            }
            let touches = self
                .store
                .list_crm_touches(contact.id, 3)
                .await
                .unwrap_or_default();
            if touches.is_empty() {
                out.push_str("\n  chưa có lượt tiếp xúc nào.");
            } else {
                out.push_str("\n  lượt tiếp xúc gần nhất:");
                for touch in &touches {
                    out.push_str(&format!("\n  - [{}]", touch.created_at));
                    out.push_str(&format!(" {}", touch.summary));
                    if !touch.next_action.is_empty() {
                        let date = if touch.next_action_date.is_empty() {
                            String::from("không hẹn ngày")
                        } else {
                            touch.next_action_date.clone()
                        };
                        out.push_str(&format!(
                            " | việc tiếp theo: {} ({date})",
                            touch.next_action
                        ));
                    }
                }
            }
        }
        Ok(out)
    }
}

/// Email/phone của liên hệ gộp một dòng; rỗng khi cả hai trống.
fn format_contact_channel(contact: &bean_memory::CrmContact) -> String {
    let mut parts: Vec<String> = Vec::new();
    if !contact.email.is_empty() {
        parts.push(format!("email {}", contact.email));
    }
    if !contact.phone.is_empty() {
        parts.push(format!("SĐT {}", contact.phone));
    }
    parts.join(", ")
}
