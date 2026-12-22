//! Draft catalog — state management, file operations, pending proposals.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};

use tracing::warn;

use crate::loader::{Skill, SkillCatalog, SkillError};

use super::types::{
    DRAFT_METADATA_FILE, DRAFT_STATE_FILE, DraftInner, DraftMetadata, DraftState,
    MAX_METADATA_BYTES, MAX_REASON_CHARS, NewSkillDraft, SkillDraft, SkillDraftKind,
    SkillDraftStatus, is_valid_draft_id,
};

/// State chia sẻ giữa các clone của [`SkillCatalog`].
#[derive(Clone)]
pub struct DraftRuntime {
    pub(super) inner: Arc<DraftInner>,
}

impl DraftRuntime {
    pub(crate) fn load(draft_root: &Path) -> Self {
        let path = draft_root.join(DRAFT_STATE_FILE);
        let (state, state_error) = match read_state(&path) {
            Ok(state) => (state, None),
            Err(error) => {
                warn!(path = %path.display(), error = %error,
                    "không đọc được state learning; sẽ chặn đề xuất mới cho tới khi sửa file");
                (DraftState::default(), Some(error.to_string()))
            }
        };
        Self {
            inner: Arc::new(DraftInner {
                operation: Mutex::new(()),
                state: Mutex::new(state),
                state_error: Mutex::new(state_error),
            }),
        }
    }

    pub(super) fn operation(&self) -> Result<MutexGuard<'_, ()>, SkillError> {
        self.inner
            .operation
            .lock()
            .map_err(|_| SkillError::CatalogPoisoned)
    }
}

impl SkillCatalog {
    /// Timestamp đề xuất đã tạo gần nhất, phục vụ rate limit bền qua restart.
    pub fn last_proposal_at(&self) -> Result<Option<String>, SkillError> {
        if let Some(error) = self
            .drafts
            .inner
            .state_error
            .lock()
            .map_err(|_| SkillError::CatalogPoisoned)?
            .as_ref()
        {
            return Err(SkillError::InvalidDraft(error.clone()));
        }
        self.drafts
            .inner
            .state
            .lock()
            .map(|state| state.last_proposed_at.clone())
            .map_err(|_| SkillError::CatalogPoisoned)
    }

    /// Liệt kê draft hợp lệ; file lỗi bị log và bỏ qua.
    pub fn list_drafts(&self) -> Result<Vec<SkillDraft>, SkillError> {
        let _operation = self.drafts.operation()?;
        let mut drafts = Vec::new();
        let entries = match fs::read_dir(&self.draft_root) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(drafts),
            Err(error) => return Err(SkillError::Io(error.to_string())),
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                continue;
            }
            match read_draft(&path) {
                Ok(draft) => drafts.push(draft),
                Err(error) => warn!(path = %path.display(), error = %error,
                    "bỏ qua skill nháp không hợp lệ"),
            }
        }
        drafts.sort_by(|left, right| {
            let right_time = chrono::DateTime::parse_from_rfc3339(&right.created_at).ok();
            let left_time = chrono::DateTime::parse_from_rfc3339(&left.created_at).ok();
            right_time
                .cmp(&left_time)
                .then_with(|| left.name.cmp(&right.name))
        });
        Ok(drafts)
    }

    /// (K16 phương án (b)) Lưu đề xuất reflection ở **trạng thái chờ** — chưa tạo
    /// draft, chưa báo người dùng.
    ///
    /// Cooldown tick tại thời điểm reflection (`last_proposed_at = input.created_at`),
    /// không phải lúc thăng hạng, nên chu kỳ đề xuất không bị kéo dài khi lượt promote
    /// đến muộn. Validate đắt (skill đã tồn tại, bản sửa không đổi nội dung) cố ý
    /// **không** chạy ở đây: nó chạy trong `create_draft` lúc thăng hạng, và lỗi lúc
    /// đó chỉ bỏ candidate chứ không làm hỏng lượt người dùng đang chạy.
    ///
    /// # Errors
    /// [`SkillError`] khi đề xuất không qua validate rẻ, hoặc state không đọc/ghi được.
    pub fn add_pending_proposal(&self, input: NewSkillDraft) -> Result<(), SkillError> {
        super::workflow::validate_proposal_cheap(&input)?;
        let _operation = self.drafts.operation()?;
        self.mutate_state(|state| {
            state.last_proposed_at = Some(input.created_at.clone());
            state.pending.push(input);
        })
    }

    /// (K16) Đọc đề xuất chờ của **một** phiên rồi xoá khỏi state (FIFO), để thăng
    /// hạng ngay sau đó. Lỗi ghi state chỉ xảy ra trước khi mutate nên không mất dữ
    /// liệu: trả `Err` thì `pending` còn nguyên.
    ///
    /// # Errors
    /// [`SkillError`] khi state không đọc/ghi được.
    pub fn take_pending_proposals(
        &self,
        session_id: i64,
    ) -> Result<Vec<NewSkillDraft>, SkillError> {
        let _operation = self.drafts.operation()?;
        // Hàm này chạy ở ĐẦU MỌI lượt (resolve_pending_promotion) nên khi không có
        // gì để lấy phải thoát trước khi ghi — ghi vô ích mỗi lượt sẽ tạo file
        // `.state.json` trong CWD của mọi tiến trình kể cả khi learning không bao
        // giờ sinh đề xuất (lỗi thật: make check làm bẩn `crates/bean/skills/`).
        if !self.has_pending_for(session_id)? {
            return Ok(Vec::new());
        }
        self.mutate_state(|state| {
            let mut taken = Vec::new();
            let mut rest = Vec::new();
            for proposal in std::mem::take(&mut state.pending) {
                if proposal.source_session_id == session_id {
                    taken.push(proposal);
                } else {
                    rest.push(proposal);
                }
            }
            state.pending = rest;
            taken
        })
    }

    /// Đề xuất chờ của một phiên có tồn tại không — đọc thuần, không ghi.
    /// Lỗi state trả `Err` trước khi mutate (giống hợp đồng của `mutate_state`).
    fn has_pending_for(&self, session_id: i64) -> Result<bool, SkillError> {
        if let Some(error) = self
            .drafts
            .inner
            .state_error
            .lock()
            .map_err(|_| SkillError::CatalogPoisoned)?
            .as_ref()
        {
            return Err(SkillError::InvalidDraft(error.clone()));
        }
        self.drafts
            .inner
            .state
            .lock()
            .map(|state| {
                state
                    .pending
                    .iter()
                    .any(|proposal| proposal.source_session_id == session_id)
            })
            .map_err(|_| SkillError::CatalogPoisoned)
    }

    /// (K16) Bỏ vĩnh viễn đề xuất chờ của một phiên (lượt kế tiếp mang phản hồi
    /// tiêu cực); trả số đề xuất đã bỏ.
    ///
    /// # Errors
    /// [`SkillError`] khi state không đọc/ghi được.
    pub fn discard_pending_proposals(&self, session_id: i64) -> Result<usize, SkillError> {
        let _operation = self.drafts.operation()?;
        if !self.has_pending_for(session_id)? {
            return Ok(0);
        }
        self.mutate_state(|state| {
            let before = state.pending.len();
            state
                .pending
                .retain(|proposal| proposal.source_session_id != session_id);
            before - state.pending.len()
        })
    }

    /// (K16) Xem đề xuất chờ hiện có (mọi phiên) mà **không** lấy ra — dùng để chờ
    /// reflection hoàn tất trong eval/test một cách xác định.
    ///
    /// # Errors
    /// [`SkillError`] khi state không đọc được.
    pub fn pending_proposals(&self) -> Result<Vec<NewSkillDraft>, SkillError> {
        if let Some(error) = self
            .drafts
            .inner
            .state_error
            .lock()
            .map_err(|_| SkillError::CatalogPoisoned)?
            .as_ref()
        {
            return Err(SkillError::InvalidDraft(error.clone()));
        }
        self.drafts
            .inner
            .state
            .lock()
            .map(|state| state.pending.clone())
            .map_err(|_| SkillError::CatalogPoisoned)
    }

    /// Đọc state, cho closure biến đổi bản copy, ghi đè atomically rồi mới cài vào
    /// mutex. Nếu ghi lỗi thì bản trong mutex không đổi — caller thấy `Err` và state
    /// giữ nguyên (không mất candidate giữa chừng).
    pub(super) fn mutate_state<T>(
        &self,
        update: impl FnOnce(&mut DraftState) -> T,
    ) -> Result<T, SkillError> {
        if let Some(error) = self
            .drafts
            .inner
            .state_error
            .lock()
            .map_err(|_| SkillError::CatalogPoisoned)?
            .as_ref()
        {
            return Err(SkillError::InvalidDraft(error.clone()));
        }
        let mut state = self
            .drafts
            .inner
            .state
            .lock()
            .map_err(|_| SkillError::CatalogPoisoned)?;
        let mut updated = (*state).clone();
        let result = update(&mut updated);
        write_state(&self.draft_root.join(DRAFT_STATE_FILE), &updated)?;
        *state = updated;
        Ok(result)
    }

    pub(super) fn find_draft(&self, id: &str) -> Result<SkillDraft, SkillError> {
        let entries = match fs::read_dir(&self.draft_root) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Err(SkillError::DraftNotFound(id.to_string()));
            }
            Err(error) => return Err(SkillError::Io(error.to_string())),
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                continue;
            }
            if let Ok(draft) = read_draft(&path)
                && draft.id == id
            {
                return Ok(draft);
            }
        }
        Err(SkillError::DraftNotFound(id.to_string()))
    }
}

pub(super) fn read_draft(directory: &Path) -> Result<SkillDraft, SkillError> {
    let metadata =
        fs::symlink_metadata(directory).map_err(|error| SkillError::Io(error.to_string()))?;
    if !metadata.file_type().is_dir() {
        return Err(SkillError::InvalidDraft(
            "thư mục draft không phải thư mục thật".into(),
        ));
    }
    let directory_name = directory
        .file_name()
        .and_then(|value| value.to_str())
        .ok_or_else(|| SkillError::InvalidDraft("tên thư mục draft không UTF-8".into()))?;
    let metadata_path = directory.join(DRAFT_METADATA_FILE);
    let metadata_file =
        fs::symlink_metadata(&metadata_path).map_err(|error| SkillError::Io(error.to_string()))?;
    if !metadata_file.file_type().is_file() {
        return Err(SkillError::InvalidDraft(
            "metadata draft không phải file thường".into(),
        ));
    }
    let raw = fs::read(&metadata_path).map_err(|error| SkillError::Io(error.to_string()))?;
    if raw.len() > MAX_METADATA_BYTES {
        return Err(SkillError::InvalidDraft(
            "metadata draft vượt giới hạn kích thước".into(),
        ));
    }
    let metadata: DraftMetadata = serde_json::from_slice(&raw)
        .map_err(|error| SkillError::InvalidDraft(error.to_string()))?;
    if metadata.version != 1 || !is_valid_draft_id(&metadata.id) || metadata.name != directory_name
    {
        return Err(SkillError::InvalidDraft(
            "metadata draft không khớp thư mục".into(),
        ));
    }
    if metadata.reason.trim().is_empty()
        || metadata.reason.chars().count() > MAX_REASON_CHARS
        || metadata.source_session_id <= 0
        || metadata.source_channel.trim().is_empty()
        || metadata.source_chat_id.trim().is_empty()
        || chrono::DateTime::parse_from_rfc3339(&metadata.created_at).is_err()
    {
        return Err(SkillError::InvalidDraft(
            "metadata draft thiếu trường bắt buộc".into(),
        ));
    }
    let proposed = SkillCatalog::read_skill(directory)?;
    match (metadata.kind, metadata.base_content.as_ref()) {
        (SkillDraftKind::New, None) => {}
        (SkillDraftKind::Update, Some(_)) => {}
        _ => {
            return Err(SkillError::InvalidDraft(
                "loại draft không khớp nội dung skill nền".into(),
            ));
        }
    }
    Ok(SkillDraft {
        id: metadata.id,
        name: metadata.name,
        kind: metadata.kind,
        description: proposed.description,
        content: display_content(
            metadata.kind,
            metadata.base_content.as_deref(),
            &proposed.content,
        ),
        reason: metadata.reason,
        status: SkillDraftStatus::Pending,
        created_at: metadata.created_at,
        proposed_content: proposed.content,
        base_content: metadata.base_content,
        source_session_id: metadata.source_session_id,
        source_channel: metadata.source_channel,
        source_chat_id: metadata.source_chat_id,
    })
}

fn read_state(path: &Path) -> Result<DraftState, SkillError> {
    let raw = match fs::read(path) {
        Ok(raw) => raw,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(DraftState::default());
        }
        Err(error) => return Err(SkillError::Io(error.to_string())),
    };
    let state: DraftState = serde_json::from_slice(&raw)
        .map_err(|error| SkillError::InvalidDraft(error.to_string()))?;
    if state
        .last_proposed_at
        .as_deref()
        .is_some_and(|value| chrono::DateTime::parse_from_rfc3339(value).is_err())
    {
        return Err(SkillError::InvalidDraft(
            "state learning có timestamp không hợp lệ".into(),
        ));
    }
    Ok(state)
}

fn write_state(path: &Path, state: &DraftState) -> Result<(), SkillError> {
    let raw = serde_json::to_vec_pretty(state)
        .map_err(|error| SkillError::InvalidDraft(error.to_string()))?;
    atomic_write(path, &raw)
}

pub(super) fn new_draft_id() -> Result<String, SkillError> {
    let mut bytes = [0_u8; 16];
    getrandom::fill(&mut bytes).map_err(|error| SkillError::DraftRandom(error.to_string()))?;
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut id = String::with_capacity(38);
    id.push_str("draft_");
    for byte in bytes {
        id.push(char::from(HEX[usize::from(byte >> 4)]));
        id.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    Ok(id)
}

pub(super) fn create_new_file(path: &Path, bytes: &[u8]) -> Result<(), SkillError> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| SkillError::Io(error.to_string()))?;
    file.write_all(bytes)
        .map_err(|error| SkillError::Io(error.to_string()))
}

pub(super) fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), SkillError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| SkillError::Io(error.to_string()))?;
    }
    let file_name = path
        .file_name()
        .and_then(|value| value.to_str())
        .ok_or_else(|| SkillError::Io("tên file không UTF-8".into()))?;
    let temporary = path.with_file_name(format!(".{file_name}.{}.tmp", std::process::id()));
    if let Ok(metadata) = fs::symlink_metadata(&temporary)
        && metadata.file_type().is_file()
    {
        let _ = fs::remove_file(&temporary);
    }
    create_new_file(&temporary, bytes)?;
    if let Err(error) = fs::rename(&temporary, path) {
        let _ = fs::remove_file(&temporary);
        return Err(SkillError::Io(error.to_string()));
    }
    Ok(())
}

pub(super) fn install_new_skill(
    catalog: &SkillCatalog,
    name: &str,
    content: &str,
) -> Result<Skill, SkillError> {
    fs::create_dir_all(&catalog.create_root).map_err(|error| SkillError::Io(error.to_string()))?;
    let directory = catalog.create_root.join(name);
    match fs::create_dir(&directory) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            return Err(SkillError::AlreadyExists(name.to_string()));
        }
        Err(error) => return Err(SkillError::Io(error.to_string())),
    }
    if let Err(error) = create_new_file(
        &directory.join(crate::loader::SKILL_FILE),
        content.as_bytes(),
    ) {
        let _ = fs::remove_file(directory.join(crate::loader::SKILL_FILE));
        let _ = fs::remove_dir(&directory);
        return Err(error);
    }
    SkillCatalog::read_skill(&directory)
}

pub(super) fn remove_draft_directory(name: &str, draft_root: &Path) -> Result<(), SkillError> {
    let directory = draft_root.join(name);
    let metadata =
        fs::symlink_metadata(&directory).map_err(|error| SkillError::Io(error.to_string()))?;
    if !metadata.file_type().is_dir() {
        return Err(SkillError::InvalidDraft(
            "draft không phải thư mục thật".into(),
        ));
    }
    fs::remove_dir_all(directory).map_err(|error| SkillError::Io(error.to_string()))
}

pub(super) fn display_content(kind: SkillDraftKind, base: Option<&str>, proposed: &str) -> String {
    match kind {
        SkillDraftKind::New => proposed.to_string(),
        SkillDraftKind::Update => unified_diff(base.unwrap_or_default(), proposed, "SKILL.md"),
    }
}

fn unified_diff(old: &str, new: &str, path: &str) -> String {
    if old == new {
        return "(không có thay đổi)\n".to_string();
    }
    let old_lines: Vec<&str> = old.lines().collect();
    let new_lines: Vec<&str> = new.lines().collect();
    let prefix = old_lines
        .iter()
        .zip(&new_lines)
        .take_while(|(left, right)| left == right)
        .count();
    let suffix = old_lines[prefix..]
        .iter()
        .rev()
        .zip(new_lines[prefix..].iter().rev())
        .take_while(|(left, right)| left == right)
        .count();
    let old_end = old_lines.len().saturating_sub(suffix);
    let new_end = new_lines.len().saturating_sub(suffix);
    let mut out = format!(
        "--- a/{path}\n+++ b/{path}\n@@ -{},{} +{},{} @@\n",
        prefix + 1,
        old_end - prefix,
        prefix + 1,
        new_end - prefix
    );
    for line in &old_lines[..prefix] {
        out.push(' ');
        out.push_str(line);
        out.push('\n');
    }
    for line in &old_lines[prefix..old_end] {
        out.push('-');
        out.push_str(line);
        out.push('\n');
    }
    for line in &new_lines[prefix..new_end] {
        out.push('+');
        out.push_str(line);
        out.push('\n');
    }
    for line in &old_lines[old_end..] {
        out.push(' ');
        out.push_str(line);
        out.push('\n');
    }
    out
}
