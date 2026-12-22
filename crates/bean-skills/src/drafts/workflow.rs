//! Workflow logic — approve/reject/create draft operations.

use std::fs;

use crate::loader::{SkillCatalog, SkillError, render_skill};

use super::catalog::{
    atomic_write, create_new_file, display_content, install_new_skill, new_draft_id,
    remove_draft_directory,
};
use super::types::{
    DRAFT_METADATA_FILE, DraftMetadata, MAX_REASON_CHARS, NewSkillDraft, SkillDraft,
    SkillDraftDecision, SkillDraftKind, SkillDraftStatus,
};

impl SkillCatalog {
    /// Tạo draft hợp lệ dưới `skills/_drafts/<name>/`; chưa kích hoạt skill.
    pub fn create_draft(&self, input: NewSkillDraft) -> Result<SkillDraft, SkillError> {
        let _operation = self.drafts.operation()?;
        validate_proposal_cheap(&input)?;
        let reason = input.reason.trim().to_string();
        let base_content = match input.kind {
            SkillDraftKind::New => match self.get(&input.name) {
                Ok(_) => return Err(SkillError::AlreadyExists(input.name)),
                Err(SkillError::NotFound(_)) => None,
                Err(error) => return Err(error),
            },
            SkillDraftKind::Update => Some(self.get(&input.name)?.content),
        };
        let proposed_content = render_skill(&input.name, &input.description, &input.body)?;
        if input.kind == SkillDraftKind::Update
            && base_content.as_deref() == Some(proposed_content.as_str())
        {
            return Err(SkillError::InvalidDraft(
                "bản sửa không thay đổi skill nền".into(),
            ));
        }
        let id = new_draft_id()?;
        let metadata = DraftMetadata {
            version: 1,
            id: id.clone(),
            name: input.name.clone(),
            kind: input.kind,
            reason: reason.clone(),
            created_at: input.created_at.clone(),
            base_content: base_content.clone(),
            source_session_id: input.source_session_id,
            source_channel: input.source_channel.clone(),
            source_chat_id: input.source_chat_id.clone(),
        };

        fs::create_dir_all(&self.draft_root).map_err(|error| SkillError::Io(error.to_string()))?;
        let root_metadata = fs::symlink_metadata(&self.draft_root)
            .map_err(|error| SkillError::Io(error.to_string()))?;
        if !root_metadata.file_type().is_dir() {
            return Err(SkillError::InvalidDraft(
                "_drafts phải là thư mục thật".into(),
            ));
        }
        let directory = self.draft_root.join(&input.name);
        match fs::create_dir(&directory) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                return Err(SkillError::DraftAlreadyPending(input.name));
            }
            Err(error) => return Err(SkillError::Io(error.to_string())),
        }
        let cleanup = || {
            let _ = fs::remove_file(directory.join(crate::loader::SKILL_FILE));
            let _ = fs::remove_file(directory.join(DRAFT_METADATA_FILE));
            let _ = fs::remove_dir(&directory);
        };
        if let Err(error) = create_new_file(
            &directory.join(crate::loader::SKILL_FILE),
            proposed_content.as_bytes(),
        ) {
            cleanup();
            return Err(error);
        }
        let metadata_json = serde_json::to_vec_pretty(&metadata)
            .map_err(|error| SkillError::InvalidDraft(error.to_string()))?;
        if let Err(error) = create_new_file(&directory.join(DRAFT_METADATA_FILE), &metadata_json) {
            cleanup();
            return Err(error);
        }
        let proposed = match SkillCatalog::read_skill(&directory) {
            Ok(skill) => skill,
            Err(error) => {
                cleanup();
                return Err(error);
            }
        };
        if let Err(error) = self.persist_proposal_time(&input.created_at) {
            cleanup();
            return Err(error);
        }
        Ok(SkillDraft {
            id,
            name: input.name,
            kind: input.kind,
            description: proposed.description,
            content: display_content(input.kind, base_content.as_deref(), &proposed_content),
            reason,
            status: SkillDraftStatus::Pending,
            created_at: input.created_at,
            proposed_content,
            base_content,
            source_session_id: input.source_session_id,
            source_channel: input.source_channel,
            source_chat_id: input.source_chat_id,
        })
    }

    /// Duyệt draft: cài skill mới hoặc cập nhật skill nền, sau đó reload catalog.
    pub fn approve_draft(&self, id: &str) -> Result<SkillDraftDecision, SkillError> {
        let _operation = self.drafts.operation()?;
        let draft = self.find_draft(id)?;
        match draft.kind {
            SkillDraftKind::New => {
                match self.get(&draft.name) {
                    Ok(_) => return Err(SkillError::AlreadyExists(draft.name)),
                    Err(SkillError::NotFound(_)) => {}
                    Err(error) => return Err(error),
                }
                install_new_skill(self, &draft.name, &draft.proposed_content)?;
                if let Err(error) = self.reload().and_then(|()| {
                    self.get(&draft.name).map(|_| ()).map_err(|_| {
                        SkillError::InvalidDraft("skill mới không nạp được sau khi duyệt".into())
                    })
                }) {
                    let _ = fs::remove_file(
                        self.create_root
                            .join(&draft.name)
                            .join(crate::loader::SKILL_FILE),
                    );
                    let _ = fs::remove_dir(self.create_root.join(&draft.name));
                    let _ = self.reload();
                    return Err(error);
                }
            }
            SkillDraftKind::Update => {
                let current = self.get(&draft.name)?;
                if current.content != draft.base_content.as_deref().unwrap_or_default() {
                    return Err(SkillError::DraftConflict(draft.name));
                }
                atomic_write(
                    &current.directory.join(crate::loader::SKILL_FILE),
                    draft.proposed_content.as_bytes(),
                )?;
                if let Err(error) = self.reload().and_then(|()| {
                    self.get(&draft.name).map(|_| ()).map_err(|_| {
                        SkillError::InvalidDraft("bản sửa không nạp được sau khi duyệt".into())
                    })
                }) {
                    let _ = atomic_write(
                        &current.directory.join(crate::loader::SKILL_FILE),
                        current.content.as_bytes(),
                    );
                    let _ = self.reload();
                    return Err(error);
                }
            }
        }
        if let Err(error) = remove_draft_directory(&draft.name, &self.draft_root) {
            match draft.kind {
                SkillDraftKind::New => {
                    let _ = fs::remove_file(
                        self.create_root
                            .join(&draft.name)
                            .join(crate::loader::SKILL_FILE),
                    );
                    let _ = fs::remove_dir(self.create_root.join(&draft.name));
                }
                SkillDraftKind::Update => {
                    if let Ok(current) = self.get(&draft.name) {
                        let _ = atomic_write(
                            &current.directory.join(crate::loader::SKILL_FILE),
                            draft.base_content.as_deref().unwrap_or_default().as_bytes(),
                        );
                    }
                }
            }
            let _ = self.reload();
            return Err(error);
        }
        Ok(SkillDraftDecision {
            id: draft.id,
            name: draft.name,
            status: SkillDraftStatus::Approved,
        })
    }

    /// Bỏ draft; không thay đổi skill đang hoạt động.
    pub fn reject_draft(&self, id: &str) -> Result<SkillDraftDecision, SkillError> {
        let _operation = self.drafts.operation()?;
        let draft = self.find_draft(id)?;
        remove_draft_directory(&draft.name, &self.draft_root)?;
        Ok(SkillDraftDecision {
            id: draft.id,
            name: draft.name,
            status: SkillDraftStatus::Rejected,
        })
    }

    pub(super) fn persist_proposal_time(&self, created_at: &str) -> Result<(), SkillError> {
        self.mutate_state(|state| state.last_proposed_at = Some(created_at.to_string()))
    }
}

/// Validate rẻ dùng chung cho `create_draft` và `add_pending_proposal` (K16):
/// hình thức tên/lý do/nguồn/timestamp — không đụng filesystem nên đề xuất chờ có
/// thể được kiểm ngay lúc reflection mà không tốn I/O. Validate đắt (skill đã tồn
/// tại, bản sửa không đổi nội dung — cần đọc skill nền) nằm riêng trong
/// `create_draft` và chỉ chạy lúc thăng hạng.
pub(super) fn validate_proposal_cheap(input: &NewSkillDraft) -> Result<(), SkillError> {
    if !crate::loader::is_kebab_case(&input.name) {
        return Err(SkillError::InvalidName(input.name.clone()));
    }
    let reason = input.reason.trim();
    if reason.is_empty() || reason.chars().count() > MAX_REASON_CHARS {
        return Err(SkillError::InvalidDraft(format!(
            "lý do phải có 1..={MAX_REASON_CHARS} ký tự"
        )));
    }
    if input.source_session_id <= 0
        || input.source_channel.trim().is_empty()
        || input.source_chat_id.trim().is_empty()
        || chrono::DateTime::parse_from_rfc3339(&input.created_at).is_err()
    {
        return Err(SkillError::InvalidDraft(
            "source hoặc timestamp của draft không hợp lệ".into(),
        ));
    }
    Ok(())
}
