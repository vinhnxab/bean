//! Skill draft M15: lưu đề xuất chờ duyệt, tạo diff và kích hoạt lại loader.
//!
//! Mọi API ở module này là blocking; Router và REST phải gọi qua `spawn_blocking`.

mod catalog;
mod types;
mod workflow;

pub use self::catalog::DraftRuntime;
pub use self::types::{
    NewSkillDraft, SkillDraft, SkillDraftDecision, SkillDraftKind, SkillDraftStatus,
    is_valid_draft_id,
};
