//! [`TypedTool<P>`] — bộ chuyển đổi từ một handler kiểu hoá sang [`Tool`](crate::Tool)
//! (agents.md mục 7.1).
//!
//! Schema sinh bằng `schemars` từ struct tham số `P`:
//! * doc comment của struct ⇒ `description` gửi cho model — hãy viết rõ *khi nào dùng*;
//! * doc comment của từng field ⇒ `description` của tham số;
//! * `#[serde(deny_unknown_fields)]` trên `P` ⇒ `additionalProperties: false` trong schema
//!   **và** serde sẽ trả lỗi khi model gửi tham số thừa.
//!
//! Lưu ý khi viết handler: async block phải **không mượn `ctx`** (extract dữ liệu cần thiết
//! trước), để future vẫn là kiểu `'static` khớp bound của `TypedTool`.

#![allow(clippy::type_complexity)]

use std::future::Future;
use std::marker::PhantomData;
use std::sync::Arc;

use async_trait::async_trait;
use schemars::JsonSchema;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::ctx::ToolCtx;
use crate::error::ToolError;
use crate::tool::{Tool, ToolAccess};
use crate::workspace::WorkspaceFs;
use bean_types::{Risk, ToolSpec};
use std::borrow::Cow;

/// (D50.1) Mô tả tham số `purpose` inject vào schema của MỌI tool: một dòng giải
/// thích bằng ngôn ngữ tự nhiên cho thẻ xác nhận. Agent loop **tách** trường này
/// khỏi args trước khi deserialize/despatch (`bean-core::agent::output::take_purpose`)
/// nên tool không bao giờ thấy nó — kể cả tool dùng `deny_unknown_fields`.
pub const PURPOSE_DESCRIPTION: &str = "One short plain-language sentence saying what this action will do, shown on the user's confirmation card. Write it in the same language you reply to the user in. Do not repeat the raw arguments; describe the intent.";

/// Tách `purpose` khỏi args của một tool call (D50.1). Trả `Some(text)` khi model
/// gửi chuỗi không rỗng; `None` khi thiếu/không phải chuỗi/rỗng. Gọi ở **agent loop**
/// trước mọi dùng args tiếp theo (risk, hash, confirm, exec) — tool không bao giờ thấy
/// trường này, kể cả tool dùng `deny_unknown_fields`.
#[must_use]
pub fn take_purpose_value(args: &mut Value) -> Option<String> {
    let object = args.as_object_mut()?;
    let value = object.remove("purpose")?;
    let text = value.as_str()?.trim().to_string();
    if text.is_empty() { None } else { Some(text) }
}

/// Thêm trường `purpose` (optional) vào `properties` của schema tham số.
/// Không đụng `required` — purpose luôn tuỳ chọn; thiếu thì UI rơi về nhãn dự phòng.
pub fn inject_purpose_arg(schema: &mut Value) {
    if let Some(props) = schema.get_mut("properties").and_then(Value::as_object_mut) {
        props.insert(
            "purpose".to_string(),
            serde_json::json!({ "type": "string", "description": PURPOSE_DESCRIPTION }),
        );
    }
}

/// Sinh [`ToolSpec`] từ struct tham số `P: JsonSchema` (D6.10: schema giữ thô, provider
/// chịu trách nhiệm chuẩn hoá `$defs`/`$ref` trước khi gửi API).
///
/// `description` lấy từ doc comment của struct `P` (schemars tự đưa vào trường
/// `description` của schema); nếu thiếu thì rỗng — khi đó model chỉ đọc được tên tool.
#[must_use]
pub fn typed_spec<P: JsonSchema>(name: &str) -> ToolSpec {
    let schema = schemars::schema_for!(P);
    // Serialize của `Schema` (bọc `serde_json::Value`) không thể thất bại trong thực tế;
    // vẫn dùng fallback để không vi phạm quy tắc "không unwrap" (mục 0.8).
    let mut value = serde_json::to_value(&schema).unwrap_or_else(|_| serde_json::json!({}));
    inject_purpose_arg(&mut value);
    let description = value
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    ToolSpec::new(name, description, value)
}

/// Deserialize tham số từ JSON của model — **đầu vào không tin cậy** (mục 22.11).
///
/// Lỗi trả về kèm danh sách tham số hợp lệ (từ schema) để model tự sửa.
///
/// # Errors
/// [`ToolError::InvalidArgs`] khi JSON sai schema (thiếu/thừa/sai kiểu).
pub fn deserialize_params<P: DeserializeOwned>(
    args: Value,
    schema: &Value,
) -> Result<P, ToolError> {
    serde_json::from_value(args).map_err(|err| {
        let valid = schema
            .get("properties")
            .and_then(Value::as_object)
            .map(|props| props.keys().cloned().collect::<Vec<_>>().join(", "))
            .unwrap_or_default();
        ToolError::InvalidArgs(format!("{err}. Tham số hợp lệ: {valid}"))
    })
}
/// Tool kiểu hoá: handler nhận tham số đã deserialize thay vì JSON thô.
///
/// ```ignore
/// let tool = TypedTool::<GreetParams, _, _>::new("greet", Risk::Safe, |_ctx, p| async move {
///     Ok(format!("xin chào {}", p.name))
/// });
/// ```
pub struct TypedTool<P, F, Fut> {
    name: String,
    spec: ToolSpec,
    default_risk: Risk,
    risk_fn: Option<Arc<dyn Fn(&Value) -> Risk + Send + Sync>>,
    marks_untrusted: bool,
    required_tags: Vec<&'static str>,
    also_visible_to: Vec<&'static str>,
    confirm_details_fn:
        Option<Arc<dyn Fn(&dyn WorkspaceFs, &Value) -> Option<String> + Send + Sync>>,
    handler: F,
    _phantom: PhantomData<fn(P) -> Fut>,
}

impl<P, F, Fut> TypedTool<P, F, Fut>
where
    P: DeserializeOwned + JsonSchema + Send + Sync + 'static,
    F: for<'a> Fn(&'a ToolCtx, P) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<String, ToolError>> + Send + 'static,
{
    /// Tạo tool với mức rủi ro cố định.
    #[must_use]
    pub fn new(name: &str, risk: Risk, handler: F) -> Self {
        Self::build(name, risk, None, handler)
    }

    /// Tạo tool với mức rủi ro **phụ thuộc tham số** (mục 7.1).
    #[must_use]
    pub fn with_risk_fn(
        name: &str,
        risk_fn: impl Fn(&Value) -> Risk + Send + Sync + 'static,
        handler: F,
    ) -> Self {
        Self::build(name, Risk::Safe, Some(Arc::new(risk_fn)), handler)
    }

    /// Khai báo tool trả nội dung từ **nguồn ngoài lõi** (mục 15.4).
    ///
    /// `TypedTool::call` sẽ tự động bọc output bằng
    /// [`crate::untrusted::wrap_bounded`] và bật `ctx.untrusted_seen` — tác giả tool
    /// không thể quên một trong hai việc, và [`Tool::marks_untrusted`] trả `true`.
    ///
    /// ```ignore
    /// let tool = TypedTool::new("read_file", Risk::Safe, handler).untrusted();
    /// ```
    #[must_use]
    pub const fn untrusted(mut self) -> Self {
        self.marks_untrusted = true;
        self
    }

    /// Chỉ **khai báo** là nguồn ngoài lõi mà không để `TypedTool` tự bọc.
    ///
    /// Dùng cho tool đã tự bọc thẻ bằng tay ở trong `handler` (kể cả nhánh lỗi) —
    /// hiện là `web_fetch`/`web_search` với `wrap_untrusted_limited`. Agent loop vẫn
    /// bật `untrusted_seen` từ khai báo này; khác [`Self::untrusted`] ở chỗ không bọc
    /// lần hai.
    #[must_use]
    pub const fn declares_untrusted(mut self) -> Self {
        self.marks_untrusted = true;
        self
    }

    /// Khai báo tag RBAC mà role phải giữ **ít nhất một** để thấy tool này (M21.4).
    ///
    /// ```ignore
    /// // four-eyes: chỉ developer (dev-write) và security-scan (infra-scan) chạy được
    /// // lệnh shell; qa bị chặn dù có thể đọc code.
    /// let tool = TypedTool::new("run_shell", Risk::Confirm, handler)
    ///     .requires_tags(["dev-write", "infra-scan"]);
    /// ```
    #[must_use]
    pub fn requires_tags<I, S>(mut self, tags: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<&'static str>,
    {
        self.required_tags = tags.into_iter().map(Into::into).collect();
        self
    }

    /// Ghi đè `description` gửi cho model (M27).
    ///
    /// `TypedTool::build` lấy description từ doc comment của struct tham số. Có tool cần
    /// mô tả **động** theo cấu hình lúc chạy — ví dụ `qa_test` liệt kê đúng danh sách
    /// `[[qa.suites]]` đang khai báo, để model không phải đoán mò tên suite (D14.1).
    ///
    /// Chỉ ghi đè phần mô tả; schema tham số giữ nguyên do `schemars` sinh ra.
    #[must_use]
    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.spec.description = description.into();
        self
    }

    /// Mở thêm tag **bổ sung** để tool untagged vẫn hiện với một role cụ thể (M24).
    #[must_use]
    pub fn also_visible_to<I, S>(mut self, tags: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<&'static str>,
    {
        self.also_visible_to = tags.into_iter().map(Into::into).collect();
        self
    }

    /// Gắn hàm sinh **chi tiết thẻ xác nhận** (D27) — ví dụ diff cho tool ghi file.
    ///
    /// Hàm nhận `&dyn WorkspaceFs` (đo file **tại thời điểm hỏi**, không cache) và args
    /// thô của model; trả `None` khi không đo được để agent loop rơi về preview mặc định.
    #[must_use]
    pub fn confirm_details_fn(
        mut self,
        f: impl Fn(&dyn WorkspaceFs, &Value) -> Option<String> + Send + Sync + 'static,
    ) -> Self {
        self.confirm_details_fn = Some(Arc::new(f));
        self
    }

    fn build(
        name: &str,
        default_risk: Risk,
        risk_fn: Option<Arc<dyn Fn(&Value) -> Risk + Send + Sync>>,
        handler: F,
    ) -> Self {
        Self {
            name: name.to_string(),
            spec: typed_spec::<P>(name),
            default_risk,
            risk_fn,
            marks_untrusted: false,
            required_tags: Vec::new(),
            also_visible_to: Vec::new(),
            confirm_details_fn: None,
            handler,
            _phantom: PhantomData,
        }
    }

    /// Tóm tắt mặc định cho `describe`: ghép `khoá=giá trị` (giá trị cắt 40 ký tự).
    fn summary_from_args(&self, args: &Value) -> String {
        let mut parts: Vec<String> = Vec::new();
        if let Some(map) = args.as_object() {
            for (key, value) in map {
                let rendered = match value {
                    Value::String(s) => s.clone(),
                    other => other.to_string(),
                };
                let (cut, was_cut) = crate::text::truncate_chars(&rendered, 40)
                    .map_or((rendered.as_str(), false), |(kept, _)| (kept, true));
                let suffix = if was_cut { "…" } else { "" };
                parts.push(format!("{key}={cut}{suffix}"));
            }
        }
        let joined = parts.join("; ");
        if let Some((kept, _)) = crate::text::truncate_chars(&joined, 120) {
            format!("{kept}…")
        } else {
            joined
        }
    }
}

#[async_trait]
impl<P, F, Fut> Tool for TypedTool<P, F, Fut>
where
    P: DeserializeOwned + JsonSchema + Send + Sync + 'static,
    F: for<'a> Fn(&'a ToolCtx, P) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<String, ToolError>> + Send + 'static,
{
    fn spec(&self) -> ToolSpec {
        self.spec.clone()
    }

    fn risk(&self, args: &Value) -> Risk {
        match &self.risk_fn {
            Some(f) => f(args),
            None => self.default_risk,
        }
    }

    fn describe(&self, args: &Value) -> String {
        let summary = self.summary_from_args(args);
        if summary.is_empty() {
            return self.name.clone();
        }
        format!("{}: {summary}", self.name)
    }

    fn marks_untrusted(&self) -> bool {
        self.marks_untrusted
    }

    fn access(&self) -> ToolAccess<'_> {
        ToolAccess {
            required_tags: Cow::Borrowed(&self.required_tags),
            also_visible_to: Cow::Borrowed(&self.also_visible_to),
        }
    }

    fn confirm_details(&self, workspace: &dyn WorkspaceFs, args: &Value) -> Option<String> {
        let f = self.confirm_details_fn.as_ref()?;
        f(workspace, args)
    }

    async fn call(&self, ctx: &ToolCtx, args: Value) -> Result<String, ToolError> {
        let params: P = deserialize_params(args, &self.spec.parameters)?;
        let output = (self.handler)(ctx, params).await?;
        if !self.marks_untrusted {
            return Ok(output);
        }
        // (mục 15.4) Nội dung từ nguồn ngoài lõi: bật cờ cho **cả lượt** trước, rồi bọc
        // thẻ. Cờ bật ở đây nên kể cả khi `handler` nội bộ có bỏ sót, agent loop vẫn
        // biết lượt này đã đọc dữ liệu không tin cậy.
        ctx.untrusted_seen
            .store(true, std::sync::atomic::Ordering::SeqCst);
        Ok(crate::untrusted::wrap_bounded(
            &output,
            crate::untrusted::MAX_WRAPPED_OUTPUT_CHARS,
        ))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    /// (D50.1) `typed_spec` phải inject tham số `purpose` (optional) vào schema —
    /// model đọc được mô tả để viết giải thích cho thẻ xác nhận.
    #[test]
    fn typed_spec_injects_purpose_property() {
        #[derive(JsonSchema)]
        #[allow(dead_code)]
        struct Params {
            /// Đường dẫn file.
            path: String,
        }
        let spec = typed_spec::<Params>("test_tool");
        let purpose = spec
            .parameters
            .get("properties")
            .and_then(|props| props.get("purpose"))
            .expect("schema phải có properties.purpose");
        assert_eq!(purpose.get("type").and_then(Value::as_str), Some("string"));
        assert!(
            !purpose
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .is_empty(),
            "purpose phải có description cho model: {purpose}"
        );
        // Không đụng `required` — purpose luôn tuỳ chọn.
        let required = spec
            .parameters
            .get("required")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        assert!(
            !required.iter().any(|v| v == "purpose"),
            "purpose không được nằm trong required: {required:?}"
        );
    }

    /// (D50.1) `take_purpose_value`: tách chuỗi, trim, bỏ qua rỗng/giá trị lạ.
    #[test]
    fn take_purpose_value_extracts_and_cleans() {
        let mut args = serde_json::json!({"path": "a.txt", "purpose": "  Ghi file.  "});
        assert_eq!(take_purpose_value(&mut args).as_deref(), Some("Ghi file."));
        assert_eq!(args, serde_json::json!({"path": "a.txt"}));
        // Rỗng ⇒ None, nhưng vẫn bị remove khỏi args.
        let mut args = serde_json::json!({"purpose": "   "});
        assert!(take_purpose_value(&mut args).is_none());
        assert!(args.get("purpose").is_none());
        // Không phải chuỗi ⇒ None, vẫn remove.
        let mut args = serde_json::json!({"purpose": 42});
        assert!(take_purpose_value(&mut args).is_none());
        assert!(args.get("purpose").is_none());
        // Không có purpose.
        let mut args = serde_json::json!({});
        assert!(take_purpose_value(&mut args).is_none());
    }
}
