//! Tool `system_status` — snapshot trạng thái của chính Bean (chỉ đọc).
//!
//! # Vì sao tool này tồn tại
//!
//! Diễn tập đa agent (M21/M22) cho thấy role `monitor`/`it-security` **không có đường
//! đọc dữ liệu nội bộ** của Bean: uptime, token đã dùng hôm nay, kênh đang chạy —
//! `/api/status` là REST của UI, agent con không gọi được. Tool này là nguồn dữ liệu
//! đó: tag `infra-read` nên chỉ role được cấp mới thấy, `Safe` vì chỉ đọc snapshot.
//!
//! # Bất biến
//!
//! * **Không có tham số điều khiển gì cả** (`deny_unknown_fields` trên struct rỗng) —
//!   snapshot là toàn bộ dữ liệu trả về, không có đường nào biến thành đọc file/URL.
//! * Dữ liệu **nội bộ lõi** (khác billing/marketing — nguồn ngoài) nên **không** bọc
//!   `<untrusted_content>`: bọc sẽ đẩy cờ `untrusted_seen` vô nghĩa và khiến model coi
//!   số liệu của chính mình là dữ liệu ngoài (mục 15.4).
//! * Nguồn snapshot tách thành trait để test không cần store/Router thật (DIP, mục 0.10).

use std::borrow::Cow;
use std::sync::Arc;

use crate::ctx::ToolCtx;
use crate::error::ToolError;
use crate::tool::{Tool, ToolAccess};
use crate::typed::deserialize_params;
use bean_types::config::INFRA_READ_TAG;
use bean_types::{Risk, ToolSpec};
use schemars::JsonSchema;
use serde::Deserialize;

/// Một ảnh chụp trạng thái hệ thống — nguồn sự thật duy nhất của tool.
#[derive(Debug, Clone)]
pub struct SystemSnapshot {
    /// Phiên bản binary (`CARGO_PKG_VERSION`).
    pub version: String,
    /// Provider LLM đang dùng (cùng nguồn với `/model`, ví dụ `openai_compat`).
    pub provider: String,
    /// Model đang dùng.
    pub model: String,
    /// Thời gian tiến trình đã chạy (giây).
    pub uptime_seconds: u64,
    /// Tổng token đã dùng hôm nay (ngày UTC).
    pub tokens_used_today: u64,
    /// Ngân sách token/ngày; `0` = không đặt ngân sách.
    pub daily_token_budget: u64,
    /// Kênh đang chạy (`web`, `telegram`…).
    pub channels: Vec<String>,
    /// Trần số bước của một run (agents.md mục 6).
    pub max_steps: u32,
}

/// Nguồn snapshot — bản thật nằm ở bin `bean` (`status_source.rs`): đọc usage từ
/// store, provider/model từ `Router::llm_config()`, uptime từ `Instant` khởi động.
#[async_trait::async_trait]
pub trait SystemStatusSource: Send + Sync {
    /// Trả snapshot hiện tại, hoặc lỗi đã kiểm soát (không chứa secret).
    async fn snapshot(&self) -> Result<SystemSnapshot, String>;
}

impl std::fmt::Debug for dyn SystemStatusSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SystemStatusSource")
    }
}

/// Tham số của `system_status` — **không có gì**: snapshot là toàn bộ dữ liệu.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SystemStatusParams {}

/// Dựng tool `system_status` cho một nguồn snapshot bất kỳ.
#[must_use]
pub fn system_status(source: Arc<dyn SystemStatusSource>) -> Arc<dyn Tool> {
    let spec = ToolSpec::new(
        "system_status",
        "Đọc trạng thái của chính Bean: phiên bản, provider/model đang dùng, thời gian chạy, \
         token đã dùng hôm nay so với ngân sách, các kênh đang hoạt động và số bước tối đa \
         mỗi lượt. Dùng khi cần báo cáo sức khoẻ hệ thống, kiểm tra vì sao bị dừng vì \
         ngân sách token, hay lập báo cáo vận hành.",
        serde_json::json!({
            "type": "object",
            "properties": {},
            "additionalProperties": false
        }),
    );
    Arc::new(SystemStatusTool { source, spec })
}

/// Tool đã đóng gói schema + handler (pattern giống `billing_read_cost`, M22a).
struct SystemStatusTool {
    source: Arc<dyn SystemStatusSource>,
    spec: ToolSpec,
}

#[async_trait::async_trait]
impl Tool for SystemStatusTool {
    fn spec(&self) -> ToolSpec {
        self.spec.clone()
    }

    fn risk(&self, _args: &serde_json::Value) -> Risk {
        // Chỉ đọc snapshot nội bộ: `Safe`. Rủi ro *lộ thông tin vận hành* xử lý bằng
        // RBAC tag `infra-read`, không phải xác nhận thủ công — cùng lý với billing.
        Risk::Safe
    }

    /// (M22) Chỉ role giữ tag `infra-read` (monitor, it-security, admin) thấy/gọi.
    fn access(&self) -> ToolAccess<'_> {
        ToolAccess {
            required_tags: Cow::Borrowed(&[INFRA_READ_TAG]),
            ..ToolAccess::default()
        }
    }

    // Không override `marks_untrusted()` (mặc định false): số liệu nội bộ của chính
    // Bean không phải nội dung ngoài lõi — không đẩy cờ "đã đọc untrusted".

    async fn call(&self, _ctx: &ToolCtx, args: serde_json::Value) -> Result<String, ToolError> {
        let _: SystemStatusParams = deserialize_params(args, &self.spec.parameters)
            .map_err(|err| ToolError::InvalidArgs(err.to_string()))?;
        let snapshot = self.source.snapshot().await.map_err(ToolError::Internal)?;
        Ok(render(&snapshot))
    }
}

/// Định dạng snapshot thành báo cáo tiếng Việt cho model.
fn render(snapshot: &SystemSnapshot) -> String {
    let hours = snapshot.uptime_seconds / 3600;
    let minutes = (snapshot.uptime_seconds % 3600) / 60;
    // `checked_*` chặn cả chia cho 0 (chưa đặt ngân sách) lẫn tràn số khi nhân 100.
    let percent = snapshot
        .tokens_used_today
        .checked_mul(100)
        .and_then(|scaled| scaled.checked_div(snapshot.daily_token_budget));
    let budget = match (percent, snapshot.daily_token_budget) {
        (Some(percent), _) => format!(
            "Token hôm nay (UTC): {} / {} ({}%)",
            snapshot.tokens_used_today, snapshot.daily_token_budget, percent
        ),
        (None, 0) => "Token hôm nay (UTC): không đặt ngân sách".to_string(),
        (None, _) => "Token hôm nay (UTC): số liệu không hợp lệ (tràn số)".to_string(),
    };
    let channels = if snapshot.channels.is_empty() {
        "không có".to_string()
    } else {
        snapshot.channels.join(", ")
    };
    format!(
        "Trạng thái Bean:\n\
         - Phiên bản: {version}\n\
         - Provider/model: {provider} / {model}\n\
         - Thời gian chạy: {hours}h {minutes}m\n\
         - {budget}\n\
         - Kênh đang chạy: {channels}\n\
         - Số bước tối đa mỗi lượt (max_steps): {max_steps}",
        version = snapshot.version,
        provider = snapshot.provider,
        model = snapshot.model,
        hours = hours,
        minutes = minutes,
        budget = budget,
        channels = channels,
        max_steps = snapshot.max_steps,
    )
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use bean_types::SessionId;
    use std::sync::atomic::AtomicBool;
    use tokio_util::sync::CancellationToken;

    /// Nguồn giả trả snapshot dựng sẵn — test không cần store/Router.
    struct StubSource {
        snapshot: SystemSnapshot,
    }

    #[async_trait::async_trait]
    impl SystemStatusSource for StubSource {
        async fn snapshot(&self) -> Result<SystemSnapshot, String> {
            Ok(self.snapshot.clone())
        }
    }

    fn sample() -> SystemSnapshot {
        SystemSnapshot {
            version: "0.1.0".into(),
            provider: "openai_compat".into(),
            model: "gpt-6-luna".into(),
            uptime_seconds: 3725, // 1h 2m
            tokens_used_today: 123_456,
            daily_token_budget: 2_000_000,
            channels: vec!["web".into(), "telegram".into()],
            max_steps: 25,
        }
    }

    /// Workspace giả (copy pattern `memory_query`) — tool này không chạm workspace.
    #[derive(Debug)]
    struct Fs;

    impl crate::WorkspaceFs for Fs {
        fn root(&self) -> &std::path::Path {
            std::path::Path::new(".")
        }

        fn resolve(&self, rel: &str) -> Result<std::path::PathBuf, ToolError> {
            Ok(std::path::PathBuf::from(rel))
        }

        fn read_text(&self, rel: &str) -> Result<String, ToolError> {
            Err(ToolError::NotFound(rel.to_string()))
        }

        fn read_range(&self, _rel: &str, _offset: u64, _limit: u64) -> Result<Vec<u8>, ToolError> {
            Ok(Vec::new())
        }

        fn write_text(&self, _rel: &str, _text: &str) -> Result<(), ToolError> {
            Err(ToolError::InvalidData(
                "system_status không được ghi file".into(),
            ))
        }

        fn edit_unique(&self, _rel: &str, _old: &str, _new: &str) -> Result<(), ToolError> {
            Err(ToolError::InvalidData(
                "system_status không được sửa file".into(),
            ))
        }

        fn list_dir(&self, _rel: &str) -> Result<Vec<crate::DirEntryInfo>, ToolError> {
            Ok(Vec::new())
        }

        fn glob(&self, _pattern: &str, _limit: usize) -> Result<Vec<String>, ToolError> {
            Ok(Vec::new())
        }

        fn grep(
            &self,
            _pattern: &str,
            _rel: Option<&str>,
            _limit: usize,
        ) -> Result<Vec<crate::GrepMatch>, ToolError> {
            Ok(Vec::new())
        }
    }

    fn ctx() -> ToolCtx {
        ToolCtx::for_project(
            Arc::new(Fs),
            SessionId::new(1),
            CancellationToken::new(),
            Arc::new(AtomicBool::new(false)),
        )
    }

    #[tokio::test]
    async fn renders_snapshot_and_rejects_extra_args() {
        let tool = system_status(Arc::new(StubSource { snapshot: sample() }));
        let out = tool.call(&ctx(), serde_json::json!({})).await.unwrap();
        assert!(out.contains("gpt-6-luna"));
        assert!(out.contains("1h 2m"));
        assert!(out.contains("123456 / 2000000"));
        assert!(out.contains("web, telegram"));
        // Tham số thừa bị từ chối (deny_unknown_fields) — tool không có đường điều khiển.
        assert!(
            tool.call(&ctx(), serde_json::json!({"x": 1}))
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn renders_budget_zero_and_empty_channels() {
        let mut snapshot = sample();
        snapshot.daily_token_budget = 0;
        snapshot.channels = Vec::new();
        let tool = system_status(Arc::new(StubSource { snapshot }));
        let out = tool.call(&ctx(), serde_json::json!({})).await.unwrap();
        assert!(out.contains("không đặt ngân sách"));
        assert!(out.contains("Kênh đang chạy: không có"));
    }

    #[test]
    fn is_safe_and_tagged_infra_read() {
        let tool = system_status(Arc::new(StubSource { snapshot: sample() }));
        assert_eq!(tool.risk(&serde_json::json!({})), Risk::Safe);
        assert_eq!(
            &*tool.access().required_tags,
            &[bean_types::config::INFRA_READ_TAG]
        );
        // Dữ liệu nội bộ — KHÔNG bọc untrusted (khác billing/marketing).
        assert!(!tool.marks_untrusted());
    }
}
