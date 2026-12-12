//! Tool `social_accounts_list` — sổ tài khoản mạng xã hội (M37, domain marketing).
//!
//! # Vì sao tool này tồn tại
//!
//! Phase 2 đưa `account_id` vào `marketing_publish` — agent cần **biết** có những
//! tài khoản nào trước khi chọn. Sổ tài khoản do admin quản qua UI
//! (`POST/PATCH/DELETE /api/social/accounts`); tool này chỉ **đọc** và trả về đúng
//! những trường agent cần chọn: `id`, nền tảng, tên, handle, bật/tắt, tên biến token.
//!
//! # Bất biến
//!
//! * **`Safe`** — chỉ đọc store, không đụng file, không ra mạng.
//! * **Không có secret** — store không bao giờ giữ giá trị token (M29), nên output
//!   chỉ liệt kê *tên biến* (`credential_env`); giá trị nằm ở `secrets.env` và được
//!   resolve lúc publish gọi thật.
//! * `marks_untrusted = false` — dữ liệu do admin nhập qua UI, là dữ liệu nội bộ
//!   của Bean, không phải nội dung từ nguồn ngoài lõi (mục 15.4).
//! * Tag `marketing-read` — cùng quyền với `web_fetch`/`web_search` mở rộng cho
//!   marketing (xem `bean_tools::Tool::also_visible_to`).

use std::borrow::Cow;
use std::sync::Arc;

use bean_memory::Store;
use bean_tools::{Tool, ToolAccess, ToolCtx, ToolError};
use bean_types::rbac::MARKETING_READ_TAG;
use bean_types::{Risk, ToolSpec};
use schemars::JsonSchema;
use serde::Deserialize;

/// Tham số của `social_accounts_list` — không có gì cả; khai `deny_unknown_fields`
/// để tham số thừa (model bịa) bị từ chối rõ ràng thay vì im lặng bỏ qua.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SocialAccountsListParams {}

/// Dựng tool `social_accounts_list`.
#[must_use]
pub fn social_accounts_list(store: Arc<dyn Store>) -> Arc<dyn Tool> {
    let spec = ToolSpec::new(
        "social_accounts_list",
        "Liệt kê các tài khoản mạng xã hội đã đăng ký (X, Facebook, TikTok, YouTube) \
         kèm id để dùng với marketing_publish. Mỗi tài khoản có trạng thái bật/tắt — \
         chỉ tài khoản đang bật mới đăng được.",
        serde_json::json!({
            "type": "object",
            "properties": {},
            "required": [],
            "additionalProperties": false
        }),
    );
    Arc::new(SocialAccountsListTool { store, spec })
}

struct SocialAccountsListTool {
    store: Arc<dyn Store>,
    spec: ToolSpec,
}

#[async_trait::async_trait]
impl Tool for SocialAccountsListTool {
    fn spec(&self) -> ToolSpec {
        self.spec.clone()
    }

    fn risk(&self, _args: &serde_json::Value) -> Risk {
        Risk::Safe
    }

    /// (M37) Chỉ role giữ tag `marketing-read` mới thấy/gọi tool này.
    fn access(&self) -> ToolAccess<'_> {
        ToolAccess {
            required_tags: Cow::Borrowed(&[MARKETING_READ_TAG]),
            ..ToolAccess::default()
        }
    }

    /// Dữ liệu nội bộ (admin nhập) — không bọc `<untrusted_content>`.
    fn marks_untrusted(&self) -> bool {
        false
    }

    async fn call(&self, _ctx: &ToolCtx, args: serde_json::Value) -> Result<String, ToolError> {
        let _: SocialAccountsListParams =
            bean_tools::typed::deserialize_params(args, &self.spec.parameters)
                .map_err(|err| ToolError::InvalidArgs(err.to_string()))?;
        let accounts = self
            .store
            .list_social_accounts(false)
            .await
            .map_err(|err| ToolError::Internal(err.to_string()))?;
        if accounts.is_empty() {
            return Ok(
                "Sổ tài khoản mạng xã hội đang trống. Hãy nhờ admin thêm tài khoản qua \
                 UI (màn Marketing) — cần token truy cập của tài khoản."
                    .into(),
            );
        }
        let mut lines = Vec::with_capacity(accounts.len() + 1);
        lines.push(format!(
            "Sổ tài khoản mạng xã hội ({} tài khoản):",
            accounts.len()
        ));
        for account in accounts {
            let state = if account.enabled { "bật" } else { "tắt" };
            let endpoint = if account.endpoint.is_empty() {
                "đích mặc định của nền tảng".to_string()
            } else {
                format!("đích riêng: {}", account.endpoint)
            };
            lines.push(format!(
                "- [id={}] {} \"{}\" @{} — {}, biến token: {}, {}",
                account.id,
                account.platform,
                account.label,
                account.handle,
                state,
                account.credential_env,
                endpoint
            ));
        }
        Ok(lines.join("\n"))
    }
}
