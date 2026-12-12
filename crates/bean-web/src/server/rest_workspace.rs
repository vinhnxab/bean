//! Handler REST: editor workspace — đọc/ghi file cho màn Files của UI.
//!
//! # Ranh giới bảo mật
//!
//! Mọi thao tác file đi qua [`bean_tools::WorkspaceFs`] (path jail `cap-std`,
//! mục 15.1) — client chỉ gửi **đường dẫn tương đối**, tuyệt đối/`..`/symlink
//! thoát ra ngoài bị từ chối [`bean_tools::ToolError::NotInWorkspace`] (403).
//! File nhị phân/không phải UTF-8 bị từ chối đọc (422) vì editor chỉ sửa text.
//! Mỗi lần **ghi** đều ghi audit `workspace.write` (mục 15.8) — ai sửa file nào,
//! bao nhiêu byte; nội dung không bao giờ vào audit.

use axum::Json;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum_extra::extract::cookie::CookieJar;

use crate::api_types::{
    WorkspaceFileListResponse, WorkspaceFileQuery, WorkspaceFileResponse,
    WorkspaceFileWriteRequest, WorkspaceFileWriteResponse,
};

use super::{ApiFailure, ApiResult, WebState, require_user};

/// Trần số file trả về cho file tree — vượt quá là workspace đang quá lớn,
/// tree bị đánh dấu `truncated` để UI nói rõ chứ không im lặng mất file.
const LIST_LIMIT: usize = 2_000;
/// Trần byte khi đọc một file cho editor — phần vượt bị cắt kèm cờ `truncated`.
/// Phải ≤ `MAX_BODY_BYTES` của PUT để một file đọc được cũng lưu lại được.
const MAX_READ_BYTES: u64 = 1_000_000;
/// Trần nội dung ghi — chừa chỗ cho JSON overhead trong trần body 1 MB chung.
const MAX_WRITE_BYTES: usize = 512 * 1024;

/// Map [`bean_tools::ToolError`] sang lỗi HTTP ổn định cho editor.
fn file_error(error: bean_tools::ToolError) -> ApiFailure {
    match error {
        bean_tools::ToolError::NotFound(path) => ApiFailure::new(
            StatusCode::NOT_FOUND,
            "file_not_found",
            format!("không tìm thấy `{path}`"),
        ),
        bean_tools::ToolError::NotInWorkspace(path) => ApiFailure::new(
            StatusCode::FORBIDDEN,
            "not_in_workspace",
            format!("`{path}` nằm ngoài workspace — editor chỉ sửa file trong workspace"),
        ),
        bean_tools::ToolError::InvalidData(path) => ApiFailure::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "binary_file",
            format!("`{path}` không phải văn bản UTF-8 — editor chỉ mở được file text"),
        ),
        _ => ApiFailure::internal(),
    }
}

/// `GET /api/workspace/files` — danh sách đường dẫn file (phẳng, sort) cho tree.
///
/// Bỏ cây `.git/`: nội dung VCS không dành cho editor và một repo đủ lớn sẽ
/// đẩy những file thật ra khỏi trần `LIST_LIMIT`.
pub(super) async fn list_workspace_files(
    State(state): State<WebState>,
    jar: CookieJar,
) -> ApiResult<Json<WorkspaceFileListResponse>> {
    let _ = require_user(&state, &jar).await?;
    let workspace = state.workspace.as_ref().ok_or_else(ApiFailure::internal)?;
    // +1 để phân biệt "đúng bằng trần" với "bị cắt": glob dừng ở limit nên
    // phải xin dư một kết quả mới biết danh sách gốc dài hơn.
    let mut files = tokio::task::spawn_blocking({
        let workspace = workspace.clone();
        move || workspace.glob("**/*", LIST_LIMIT + 1)
    })
    .await
    .map_err(|_| ApiFailure::internal())?
    .map_err(file_error)?;
    files.retain(|path| !path.starts_with(".git/"));
    let truncated = files.len() > LIST_LIMIT;
    files.truncate(LIST_LIMIT);
    Ok(Json(WorkspaceFileListResponse { files, truncated }))
}

/// Kích thước file từ `list_dir` của thư mục cha — `WorkspaceFs` không có
/// `stat` riêng nên tra qua entry. Thất bại (hiếm) thì fallback bằng số byte
/// đã đọc, không đáng để fail cả request vì một con số hiển thị.
fn entry_size(workspace: &dyn bean_tools::WorkspaceFs, rel: &str, fallback: u64) -> u64 {
    // Trích `size` NGAY TRONG closure: `Option<&Entry>` mượn `entries` (local của
    // closure) không thể thoát ra ngoài — `Option<u64>` owned thì được.
    let lookup = |parent: &str, name: &str| {
        workspace.list_dir(parent).ok().and_then(|entries| {
            entries
                .iter()
                .find(|entry| entry.name == name)
                .map(|entry| entry.size)
        })
    };
    let Some((parent, name)) = rel.rsplit_once('/') else {
        return lookup(".", rel).unwrap_or(fallback);
    };
    lookup(parent, name).unwrap_or(fallback)
}

/// `GET /api/workspace/file?path=rel` — đọc file text (bị cắt ở trần nếu dài).
pub(super) async fn get_workspace_file(
    State(state): State<WebState>,
    jar: CookieJar,
    Query(query): Query<WorkspaceFileQuery>,
) -> ApiResult<Json<WorkspaceFileResponse>> {
    let _ = require_user(&state, &jar).await?;
    let workspace = state.workspace.as_ref().ok_or_else(ApiFailure::internal)?;
    let path = query.path.trim().to_string();
    let bytes = tokio::task::spawn_blocking({
        let workspace = workspace.clone();
        let path = path.clone();
        move || workspace.read_range(&path, 0, MAX_READ_BYTES + 1)
    })
    .await
    .map_err(|_| ApiFailure::internal())?
    .map_err(file_error)?;
    // NUL trong text thuần gần như chắc chắn là file nhị phân — chặn trước
    // `from_utf8` để thông báo đúng ý, tránh "UTF-8 không hợp lệ" mơ hồ.
    if bytes.contains(&0) {
        return Err(file_error(bean_tools::ToolError::InvalidData(path)));
    }
    let truncated = bytes.len() as u64 > MAX_READ_BYTES;
    let mut text = String::from_utf8(bytes)
        .map_err(|_| file_error(bean_tools::ToolError::InvalidData(path.clone())))?;
    if truncated {
        // Cắt phần vượt trần ở ranh giới ký tự UTF-8 (pitfall mục 22.9): cắt
        // theo byte tuỳ ý sẽ làm hỏng ký tự multibyte (tiếng Việt, emoji).
        let mut end = MAX_READ_BYTES as usize;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
    }
    let size = entry_size(workspace.as_ref(), &path, text.len() as u64);
    Ok(Json(WorkspaceFileResponse {
        path,
        content: text,
        truncated,
        size,
    }))
}

/// `PUT /api/workspace/file` — ghi đè toàn bộ file (tạo mới được, tự tạo thư
/// mục cha). Người dùng chủ động bấm Lưu trên UI nên không hỏi confirm như
/// tool `write_file` của agent — nhưng vẫn **phải** còn trong path jail và
/// còn trong audit log.
pub(super) async fn put_workspace_file(
    State(state): State<WebState>,
    jar: CookieJar,
    Json(request): Json<WorkspaceFileWriteRequest>,
) -> ApiResult<Json<WorkspaceFileWriteResponse>> {
    let user_id = require_user(&state, &jar).await?;
    let workspace = state.workspace.as_ref().ok_or_else(ApiFailure::internal)?;
    let path = request.path.trim().to_string();
    if path.is_empty() {
        return Err(ApiFailure::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_path",
            "đường dẫn file không được rỗng",
        ));
    }
    if request.content.len() > MAX_WRITE_BYTES {
        return Err(ApiFailure::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "content_too_large",
            format!(
                "nội dung {} byte vượt trần {MAX_WRITE_BYTES} byte của editor",
                request.content.len()
            ),
        ));
    }
    tokio::task::spawn_blocking({
        let workspace = workspace.clone();
        let path = path.clone();
        let content = request.content.clone();
        move || workspace.write_text(&path, &content)
    })
    .await
    .map_err(|_| ApiFailure::internal())?
    .map_err(file_error)?;
    let size = request.content.len() as u64;
    record_write_audit(&state, &user_id, &path, size);
    Ok(Json(WorkspaceFileWriteResponse { path, size }))
}

/// Ghi audit cho mỗi lần lưu file (mục 15.8): ai lưu, file nào, bao nhiêu byte.
/// Nội dung file không bao giờ vào audit — nó có thể chứa secret người dùng dán.
fn record_write_audit(state: &WebState, user_id: &str, path: &str, size: u64) {
    let Some(log) = state.audit.as_ref() else {
        return;
    };
    let mut entry = bean_security::entry_now(
        0,
        "web",
        "workspace.write",
        &serde_json::json!({ "path": path, "bytes": size }),
    );
    entry.ok = Some(true);
    entry.decision = "allow";
    entry.decided_by = user_id.to_string();
    if let Err(error) = log.record(&entry) {
        tracing::warn!(error = %error, "không ghi được audit lưu file workspace");
    }
}
