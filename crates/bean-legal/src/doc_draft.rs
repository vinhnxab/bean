//! Tool `legal_doc_draft` — tạo **hồ sơ pháp lý nháp** (M42).
//!
//! # Bất biến
//!
//! * **`Confirm` + tag `legal-draft`** — hồ sơ pháp lý là dữ liệu pháp lý của
//!   công ty; người dùng phải xác nhận từng lượt. Duyệt `draft → active` KHÔNG
//!   nằm ở đây và không tồn tại dưới dạng tool (D39.3): agent tạo nháp, người
//!   thật duyệt qua REST step-up — giống đăng sổ kế toán (D38.3).
//! * Validate nghiệp vụ (title bắt buộc, ngày hợp lệ, hiệu lực ≤ hết hạn, file
//!   nội workspace) nằm ở **store** (`bean_memory::traits::LegalStore`) — tool
//!   không tự kiểm lại; lỗi store trả nguyên văn cho model tự sửa (mục 6).
//! * `created_by` ghi `agent:s<session>` — truy được nguồn gốc mọi hồ sơ.
//! * Văn bản agent soạn chỉ là **nháp chờ duyệt** — output nói rõ điều đó.

use std::borrow::Cow;
use std::sync::Arc;

use bean_memory::{NewLegalDocument, Store};
use bean_tools::{Tool, ToolAccess, ToolCtx, ToolError};
use bean_types::config::LEGAL_DRAFT_TAG;
use bean_types::{Risk, ToolSpec};
use schemars::JsonSchema;
use serde::Deserialize;

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LegalDocDraftParams {
    /// Loại hồ sơ: `contract` (hợp đồng), `license` (giấy phép/giấy chứng
    /// nhận), `minutes` (biên bản/quyết định nội bộ), `other` (khác — ghi rõ
    /// trong ghi chú).
    pub kind: String,
    /// Tên văn bản, bắt buộc, tối đa 300 ký tự.
    pub title: String,
    /// Số văn bản (ví dụ số hợp đồng `HD-2026-001`), tuỳ chọn.
    #[serde(default)]
    pub number: String,
    /// Bên thứ hai (đối tác, cơ quan cấp), tuỳ chọn.
    #[serde(default)]
    pub counterparty: String,
    /// Ngày ký `YYYY-MM-DD`, tuỳ chọn (bỏ trống nếu chưa ký).
    #[serde(default)]
    pub signed_date: String,
    /// Ngày hiệu lực `YYYY-MM-DD`, tuỳ chọn.
    #[serde(default)]
    pub effective_date: String,
    /// Ngày hết hạn `YYYY-MM-DD`, tuỳ chọn (không được trước ngày hiệu lực).
    #[serde(default)]
    pub expiry_date: String,
    /// Đường dẫn file hồ sơ NỘI workspace (tương đối, ví dụ
    /// `hop-dong/hd-2026-001.pdf`), tuỳ chọn — cấm tuyệt đối và `..`.
    #[serde(default)]
    pub file_path: String,
    /// Ghi chú, tối đa 1000 ký tự, tuỳ chọn.
    #[serde(default)]
    pub notes: String,
}

/// Dựng tool `legal_doc_draft`.
#[must_use]
pub fn legal_doc_draft(store: Arc<dyn Store>) -> Arc<dyn Tool> {
    let spec = ToolSpec::new(
        "legal_doc_draft",
        "Tạo HỒ SƠ PHÁP LÝ NHÁP vào sổ hồ sơ (hợp đồng, giấy phép, biên bản...). Hồ sơ chỉ là \
         nháp — người dùng phải duyệt qua giao diện thì mới thành hồ sơ chính thức (active). \
         File đính kèm (nếu có) phải nằm trong workspace, đường dẫn tương đối. Bean không tư \
         vấn pháp lý ràng buộc — nội dung văn bản do người dùng/luật sư chốt.",
        serde_json::json!({
            "type": "object",
            "properties": {
                "kind": {
                    "type": "string",
                    "enum": ["contract", "license", "minutes", "other"],
                    "description": "Loại hồ sơ."
                },
                "title": {
                    "type": "string",
                    "description": "Tên văn bản, bắt buộc, tối đa 300 ký tự."
                },
                "number": {"type": "string", "description": "Số văn bản, tuỳ chọn."},
                "counterparty": {"type": "string", "description": "Bên thứ hai, tuỳ chọn."},
                "signed_date": {"type": "string", "description": "Ngày ký YYYY-MM-DD, tuỳ chọn."},
                "effective_date": {"type": "string", "description": "Ngày hiệu lực YYYY-MM-DD, tuỳ chọn."},
                "expiry_date": {"type": "string", "description": "Ngày hết hạn YYYY-MM-DD, tuỳ chọn."},
                "file_path": {
                    "type": "string",
                    "description": "Đường dẫn file trong workspace (tương đối), tuỳ chọn."
                },
                "notes": {"type": "string", "description": "Ghi chú, tối đa 1000 ký tự, tuỳ chọn."}
            },
            "required": ["kind", "title"],
            "additionalProperties": false
        }),
    );
    Arc::new(LegalDocDraftTool { store, spec })
}

struct LegalDocDraftTool {
    store: Arc<dyn Store>,
    spec: ToolSpec,
}

#[async_trait::async_trait]
impl Tool for LegalDocDraftTool {
    fn spec(&self) -> ToolSpec {
        self.spec.clone()
    }

    fn risk(&self, _args: &serde_json::Value) -> Risk {
        Risk::Confirm
    }

    /// (M42) Chỉ role giữ tag `legal-draft` mới thấy/gọi; tag này bị
    /// `validate_rbac` chặn cấp cùng finance-write/dev-write/infra-* (D39.1).
    fn access(&self) -> ToolAccess<'_> {
        ToolAccess {
            required_tags: Cow::Borrowed(&[LEGAL_DRAFT_TAG]),
            ..ToolAccess::default()
        }
    }

    /// Dữ liệu do agent tự tạo — không bọc `<untrusted_content>`.
    fn marks_untrusted(&self) -> bool {
        false
    }

    async fn call(&self, ctx: &ToolCtx, args: serde_json::Value) -> Result<String, ToolError> {
        let params: LegalDocDraftParams =
            bean_tools::typed::deserialize_params(args, &self.spec.parameters)
                .map_err(|err| ToolError::InvalidArgs(err.to_string()))?;
        let kind = bean_memory::LegalDocKind::parse(params.kind.trim())
            .map_err(|err| ToolError::InvalidArgs(format!("kind không hợp lệ: {err}")))?;
        let created_by = format!("agent:s{}", ctx.session);
        let record = self
            .store
            .create_legal_document(
                &NewLegalDocument {
                    kind,
                    title: params.title.trim().to_string(),
                    number: params.number.trim().to_string(),
                    counterparty: params.counterparty.trim().to_string(),
                    signed_date: params.signed_date.trim().to_string(),
                    effective_date: params.effective_date.trim().to_string(),
                    expiry_date: params.expiry_date.trim().to_string(),
                    file_path: params.file_path.trim().to_string(),
                    notes: params.notes.trim().to_string(),
                },
                &created_by,
            )
            .await
            .map_err(|err| ToolError::Internal(err.to_string()))?;
        Ok(format!(
            "Đã tạo hồ sơ pháp lý NHÁP id={} ({}): `{}` — TRẠNG THÁI draft, CHỜ NGƯỜI DÙNG DUYỆT \
             qua UI (màn Pháp lý) thì mới thành hồ sơ chính thức. Đừng báo đây là hồ sơ đã có \
             hiệu lực. Bean không tư vấn pháp lý ràng buộc — nội dung văn bản cần người dùng/\
             luật sư xác nhận trước khi ký.",
            record.id,
            record.kind.as_str(),
            record.title
        ))
    }
}
