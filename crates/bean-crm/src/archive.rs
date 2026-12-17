//! Tool `crm_archive_contact` — lưu trữ liên hệ (M43, D40).
//!
//! # Bất biến
//!
//! * **`Confirm` + tag `crm-write`** — lưu trữ thay đổi trạng thái sổ; người
//!   dùng xác nhận từng lượt. **Không tồn tại tool xoá** (D40): sổ CRM chỉ có
//!   `active → archived`, lịch sử tiếp xúc sống nguyên vẹn.
//! * Liên hệ archived ẩn khỏi danh sách mặc định và `crm_followups_due`
//!   (không còn nhắc follow-up) — vẫn đọc được khi hỏi tường minh.

use std::borrow::Cow;
use std::sync::Arc;

use bean_memory::Store;
use bean_tools::{Tool, ToolAccess, ToolCtx, ToolError};
use bean_types::config::CRM_WRITE_TAG;
use bean_types::{Risk, ToolSpec};
use schemars::JsonSchema;
use serde::Deserialize;

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CrmArchiveContactParams {
    /// Id liên hệ cần lưu trữ (tra bằng `crm_lookup` trước).
    pub contact_id: i64,
}

/// Dựng tool `crm_archive_contact`.
#[must_use]
pub fn crm_archive_contact(store: Arc<dyn Store>) -> Arc<dyn Tool> {
    let spec = ToolSpec::new(
        "crm_archive_contact",
        "LƯU TRỮ (archive) một liên hệ khỏi sổ CRM: liên hệ ẩn khỏi danh sách mặc định và \
         không còn bị nhắc follow-up, nhưng KHÔNG bị xoá — lịch sử tiếp xúc giữ nguyên. Chỉ \
         dùng khi chắc chắn không còn chăm sóc khách này.",
        serde_json::json!({
            "type": "object",
            "properties": {
                "contact_id": {
                    "type": "integer",
                    "description": "Id liên hệ cần lưu trữ."
                }
            },
            "required": ["contact_id"],
            "additionalProperties": false
        }),
    );
    Arc::new(CrmArchiveContactTool { store, spec })
}

struct CrmArchiveContactTool {
    store: Arc<dyn Store>,
    spec: ToolSpec,
}

#[async_trait::async_trait]
impl Tool for CrmArchiveContactTool {
    fn spec(&self) -> ToolSpec {
        self.spec.clone()
    }

    fn risk(&self, _args: &serde_json::Value) -> Risk {
        Risk::Confirm
    }

    /// (M43) Chỉ role giữ tag `crm-write` mới thấy/gọi (D40).
    fn access(&self) -> ToolAccess<'_> {
        ToolAccess {
            required_tags: Cow::Borrowed(&[CRM_WRITE_TAG]),
            ..ToolAccess::default()
        }
    }

    /// Dữ liệu do agent tự ghi — không bọc `<untrusted_content>`.
    fn marks_untrusted(&self) -> bool {
        false
    }

    async fn call(&self, _ctx: &ToolCtx, args: serde_json::Value) -> Result<String, ToolError> {
        let params: CrmArchiveContactParams =
            bean_tools::typed::deserialize_params(args, &self.spec.parameters)
                .map_err(|err| ToolError::InvalidArgs(err.to_string()))?;
        let archived = self
            .store
            .archive_crm_contact(params.contact_id)
            .await
            .map_err(|err| ToolError::Internal(err.to_string()))?;
        if archived {
            Ok(format!(
                "Đã LƯU TRỮ liên hệ #{}: ẩn khỏi danh sách mặc định, ngừng nhắc follow-up. Dữ \
                 liệu KHÔNG bị xoá — tra lại bằng crm_lookup và đọc khi cần.",
                params.contact_id
            ))
        } else {
            Ok(format!(
                "Liên hệ #{} không tồn tại hoặc đã lưu trữ từ trước — không có gì thay đổi.",
                params.contact_id
            ))
        }
    }
}
