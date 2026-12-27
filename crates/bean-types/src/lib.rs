//! # bean-types
//!
//! Kiểu dữ liệu **trung lập với provider** và cấu hình dùng chung cho toàn bộ Bean
//! (agents.md mục 5, 18). Mọi provider tự chuyển đổi `Message` ⇄ định dạng riêng của API.
#![forbid(unsafe_code)]

pub mod config;
pub mod ids;
pub mod llm;
pub mod message;
pub mod rbac;
pub mod router;
pub mod time;
pub mod tool;

pub use config::{Config, ConfigError, ResolvedSecrets};
pub use ids::{ConfirmId, RunId, SessionId};
pub use llm::{LlmDelta, LlmResponse, LlmToolCallDelta, StopReason, Usage};
pub use message::{ALLOWED_IMAGE_MEDIA_TYPES, ImageBlock, Message, Role, ToolCall};
pub use rbac::{ADMIN_ROLE, ALL_TAGS, NO_ACCESS_ROLE, RolePermissions, WILDCARD_TAG};
pub use router::{
    AgentRelation, AgentReport, AgentStatus, Alert, AlertSeverity, ConfirmOutcome, Outbound,
    OutboundAction, OutboundKind, PlanStep, PlanStepStatus, RunEvent,
};
pub use tool::{Risk, ToolSpec};
