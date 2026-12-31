//! Handler REST cho **CRUD role RBAC** (M38): tạo/sửa/xoá role trong `[[roles]]`
//! và gán identity → role (`agent.user_roles`) từ UI.
//!
//! # Ranh giới bảo mật
//!
//! * **Admin-only** khi RBAC bật (`require_admin` — mẫu `set_tool_enabled`).
//! * **Step-up mật khẩu** (D19.5) như secrets: session bị đánh cắp không đủ để
//!   thay đổi RBAC.
//! * **Audit** mỗi mutation (`config.set` cho `[[roles]]` / `agent.user_roles`),
//!   không chứa giá trị (chỉ tên role + số lượng tag).
//! * **Guard chống tự-khoá RBAC**: không cho phép xóa/sửa role mà người gọi đang
//!   giữ nếu đó là vai trò duy nhất cấp `administrator` — tránh khóa mình ngoài
//!   hệ thống (fail-closed).
//! * Ghi **trước** khi cập nhật RAM — nhưng role không có cell nóng, nên sau khi
//!   ghi thành công trả `restart_required = true`; banner restart từ
//!   `GET /api/status` sẽ hiện (xem `rest_restart.rs` so sánh roles trên đĩa với
//!   RAM).
//! * `config_path = None` (`chat`, `--fake-llm`, test) ⇒ trả `503 config_readonly`
//!   thay vì ghi một thứ sẽ mất khi restart.

use std::collections::BTreeMap;

use axum::Json;
use axum::extract::connect_info::ConnectInfo;
use axum::extract::{Extension, Path, Query, State};
use axum::http::StatusCode;
use axum_extra::extract::cookie::CookieJar;
use bean_security::entry_now;
use bean_settings::SettingsService;
use bean_types::ADMIN_ROLE;
use bean_types::config::RoleConfig;

use crate::api_types::{
    RoleAssignmentsRequest, RoleCreateRequest, RoleDeleteRequest, RoleDto, RoleMutateResponse,
    RoleUpdateRequest,
};
use crate::server::rest_settings::{
    config_readonly, map_settings_error, peer_ip, require_admin, required_audit, step_up,
};
use crate::server::{ApiFailure, ApiResult, WebState, require_user};

/// `GET /api/settings/roles` — danh sách role + map gán identity (chỉ đọc).
pub(super) async fn roles_list(
    State(state): State<WebState>,
    jar: CookieJar,
) -> ApiResult<Json<RoleMutateResponse>> {
    let _ = require_user(&state, &jar).await?;
    let Some(config_path) = state.router.config_path() else {
        return Err(config_readonly());
    };
    let service = SettingsService::new(&state.config, Some(config_path));
    let (roles, user_roles) = service.read_roles_on_disk().map_err(map_settings_error)?;
    Ok(Json(role_snapshot(&state, roles, user_roles)))
}

/// `POST /api/settings/roles` — tạo role mới.
pub(super) async fn roles_create(
    State(state): State<WebState>,
    jar: CookieJar,
    peer: Option<Extension<ConnectInfo<std::net::SocketAddr>>>,
    Json(request): Json<RoleCreateRequest>,
) -> ApiResult<Json<RoleMutateResponse>> {
    let user_id = require_user(&state, &jar).await?;
    require_admin(&state, &user_id)?;
    step_up(&state, &request.password, peer_ip(&peer))?;
    let Some(config_path) = state.router.config_path() else {
        return Err(config_readonly());
    };
    let audit = required_audit(&state)?;
    let name = request.name.trim();
    if name.is_empty() {
        return Err(ApiFailure::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "role_required",
            "tên role không được rỗng",
        ));
    }
    if name == bean_types::rbac::NO_ACCESS_ROLE {
        return Err(ApiFailure::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "role_reserved",
            format!(
                "`{}` là role dự phòng của hệ thống, không được khai báo",
                bean_types::rbac::NO_ACCESS_ROLE
            ),
        ));
    }
    let service = SettingsService::new(&state.config, Some(config_path));
    let (mut roles, user_roles) = service.read_roles_on_disk().map_err(map_settings_error)?;
    if roles.iter().any(|r| r.name == name) {
        return Err(ApiFailure::new(
            StatusCode::CONFLICT,
            "role_exists",
            format!("role `{name}` đã tồn tại"),
        ));
    }
    let tool_tag_count = request.tool_tags.len();
    roles.push(RoleConfig {
        name: name.to_string(),
        tool_tags: request.tool_tags,
        forbid_tags: request.forbid_tags,
        allowed_tool_tags: request.allowed_tool_tags,
        context_budget_tokens: request.context_budget_tokens,
        daily_token_budget: request.daily_token_budget,
        provider: request.provider,
        model: request.model,
    });
    service.set_roles(&roles).map_err(map_settings_error)?;
    record_role_audit(
        &audit,
        &user_id,
        "role.create",
        &serde_json::json!({ "name": name, "tool_tags": tool_tag_count }),
    );
    Ok(Json(role_snapshot(&state, roles, user_roles)))
}

/// `PUT /api/settings/roles/{name}` — sửa role (ghi đè toàn bộ tag).
pub(super) async fn roles_update(
    State(state): State<WebState>,
    jar: CookieJar,
    peer: Option<Extension<ConnectInfo<std::net::SocketAddr>>>,
    Path(name): Path<String>,
    Json(request): Json<RoleUpdateRequest>,
) -> ApiResult<Json<RoleMutateResponse>> {
    let user_id = require_user(&state, &jar).await?;
    require_admin(&state, &user_id)?;
    step_up(&state, &request.password, peer_ip(&peer))?;
    let name = name.trim();
    if name.is_empty() {
        return Err(ApiFailure::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "role_required",
            "tên role không được rỗng",
        ));
    }
    let Some(config_path) = state.router.config_path() else {
        return Err(config_readonly());
    };
    let audit = required_audit(&state)?;
    let service = SettingsService::new(&state.config, Some(config_path));
    let (mut roles, user_roles) = service.read_roles_on_disk().map_err(map_settings_error)?;
    let idx = roles.iter().position(|r| r.name == name).ok_or_else(|| {
        ApiFailure::new(
            StatusCode::NOT_FOUND,
            "role_not_found",
            format!("role `{name}` không tồn tại"),
        )
    })?;
    // Guard: không cho phép xóa tag `*` của role administrator duy nhất nếu người
    // gọi đang giữ role đó — tránh tự khóa mình ngoài hệ thống.
    guard_last_admin(&state, &user_id, name, &roles[idx])?;
    roles[idx] = RoleConfig {
        name: name.to_string(),
        tool_tags: request.tool_tags,
        forbid_tags: request.forbid_tags,
        allowed_tool_tags: request.allowed_tool_tags,
        context_budget_tokens: request.context_budget_tokens,
        daily_token_budget: request.daily_token_budget,
        provider: request.provider,
        model: request.model,
    };
    service.set_roles(&roles).map_err(map_settings_error)?;
    record_role_audit(
        &audit,
        &user_id,
        "role.update",
        &serde_json::json!({ "name": name, "tool_tags": roles[idx].tool_tags.len() }),
    );
    Ok(Json(role_snapshot(&state, roles, user_roles)))
}

/// `DELETE /api/settings/roles/{name}` — xoá role; chặn nếu role đang được gán
/// cho ít nhất một identity (fail-closed: không để identity mồ côi).
pub(super) async fn roles_delete(
    State(state): State<WebState>,
    jar: CookieJar,
    peer: Option<Extension<ConnectInfo<std::net::SocketAddr>>>,
    Path(name): Path<String>,
    Query(query): Query<RoleDeleteRequest>,
) -> ApiResult<Json<RoleMutateResponse>> {
    let user_id = require_user(&state, &jar).await?;
    require_admin(&state, &user_id)?;
    step_up(&state, &query.password, peer_ip(&peer))?;
    let name = name.trim();
    if name.is_empty() {
        return Err(ApiFailure::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "role_required",
            "tên role không được rỗng",
        ));
    }
    let Some(config_path) = state.router.config_path() else {
        return Err(config_readonly());
    };
    let audit = required_audit(&state)?;
    let service = SettingsService::new(&state.config, Some(config_path));
    let (mut roles, user_roles) = service.read_roles_on_disk().map_err(map_settings_error)?;
    let idx = roles.iter().position(|r| r.name == name).ok_or_else(|| {
        ApiFailure::new(
            StatusCode::NOT_FOUND,
            "role_not_found",
            format!("role `{name}` không tồn tại"),
        )
    })?;
    guard_last_admin(&state, &user_id, name, &roles[idx])?;
    if user_roles.values().any(|role| role == name) {
        return Err(ApiFailure::new(
            StatusCode::CONFLICT,
            "role_in_use",
            format!(
                "role `{name}` đang được gán cho ít nhất một identity — gán lại identity trước khi xoá"
            ),
        ));
    }
    roles.remove(idx);
    service.set_roles(&roles).map_err(map_settings_error)?;
    record_role_audit(
        &audit,
        &user_id,
        "role.delete",
        &serde_json::json!({ "name": name }),
    );
    Ok(Json(role_snapshot(&state, roles, user_roles)))
}

/// `POST /api/settings/roles/assignments` — gán lại toàn bộ map identity → role.
pub(super) async fn roles_assignments(
    State(state): State<WebState>,
    jar: CookieJar,
    peer: Option<Extension<ConnectInfo<std::net::SocketAddr>>>,
    Json(request): Json<RoleAssignmentsRequest>,
) -> ApiResult<Json<RoleMutateResponse>> {
    let user_id = require_user(&state, &jar).await?;
    require_admin(&state, &user_id)?;
    step_up(&state, &request.password, peer_ip(&peer))?;
    let Some(config_path) = state.router.config_path() else {
        return Err(config_readonly());
    };
    let audit = required_audit(&state)?;
    let service = SettingsService::new(&state.config, Some(config_path));
    let (roles, _) = service.read_roles_on_disk().map_err(map_settings_error)?;
    let role_names: Vec<&str> = roles.iter().map(|r| r.name.as_str()).collect();
    for (user, role) in &request.user_roles {
        if !role_names.contains(&role.as_str()) {
            return Err(ApiFailure::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "role_not_found",
                format!("identity `{user}` gán vào role `{role}` không tồn tại trong [[roles]]"),
            ));
        }
    }
    // Guard: nếu RBAC bật và người gọi gán mất role administrator của chính mình
    // mà không còn role nào khác có tag `*` ⇒ từ chối.
    if state.config.rbac_enabled() {
        let is_admin = state.config.permissions_for(&user_id).role == ADMIN_ROLE;
        if is_admin {
            let keeps_admin = request
                .user_roles
                .get(&user_id)
                .is_some_and(|role| role == ADMIN_ROLE);
            let another_admin_exists = roles.iter().any(|r| {
                r.tool_tags.contains(&ADMIN_ROLE.to_string())
                    || r.tool_tags.iter().any(|tag| tag == "*")
            });
            if !keeps_admin && !another_admin_exists {
                return Err(ApiFailure::new(
                    StatusCode::CONFLICT,
                    "would_lock_out_admin",
                    "không được gán mất quyền administrator của chính mình khi không còn role administrator nào khác",
                ));
            }
        }
    }
    service
        .set_user_roles(&request.user_roles)
        .map_err(map_settings_error)?;
    record_role_audit(
        &audit,
        &user_id,
        "role.assignments",
        &serde_json::json!({ "count": request.user_roles.len() }),
    );
    Ok(Json(role_snapshot(
        &state,
        roles,
        request.user_roles.clone(),
    )))
}

/// Snapshot response: roles từ đĩa + cờ restart (luôn `true` vì role thay đổi
/// config RAM, cần restart Bean để áp dụng).
fn role_snapshot(
    state: &WebState,
    roles: Vec<RoleConfig>,
    user_roles: BTreeMap<String, String>,
) -> RoleMutateResponse {
    RoleMutateResponse {
        user_roles,
        roles: roles
            .iter()
            .map(|role| RoleDto {
                name: role.name.clone(),
                tool_tags: role.tool_tags.clone(),
                forbid_tags: role.forbid_tags.clone(),
                allowed_tool_tags: role.allowed_tool_tags.clone(),
                provider: role.provider.clone(),
                model: role.model.clone(),
            })
            .collect(),
        rbac_enabled: state.config.rbac_enabled(),
        restart_required: true,
    }
}

/// Guard: không cho phép xóa/bỏ tag `*` của role administrator duy nhất nếu người
/// gọi đang giữ role đó.
fn guard_last_admin(
    state: &WebState,
    user_id: &str,
    role_name: &str,
    _role: &RoleConfig,
) -> Result<(), ApiFailure> {
    if !state.config.rbac_enabled() {
        return Ok(());
    }
    let is_admin = state.config.permissions_for(user_id).role == ADMIN_ROLE;
    if !is_admin || role_name != ADMIN_ROLE {
        return Ok(());
    }
    // Có ít nhất một role khác (không phải chính nó) có tag `*` ⇒ an toàn.
    let another_admin = state
        .config
        .roles
        .iter()
        .any(|r| r.name != ADMIN_ROLE && r.tool_tags.iter().any(|tag| tag == "*"));
    if another_admin {
        return Ok(());
    }
    Err(ApiFailure::new(
        StatusCode::CONFLICT,
        "last_admin",
        "không được sửa/xoá role administrator duy nhất — sẽ không còn ai quản trị RBAC",
    ))
}

/// Audit mutation role — chỉ tên role + số lượng tag, không chứa giá trị cấu hình.
fn record_role_audit(
    audit: &bean_security::AuditLog,
    user_id: &str,
    event: &'static str,
    details: &serde_json::Value,
) {
    let mut entry = entry_now(0, "web", event, details);
    entry.ok = Some(true);
    entry.decision = "allow";
    entry.decided_by = user_id.to_string();
    if let Err(error) = audit.record(&entry) {
        tracing::warn!(error = %error, "Failed to audit role action");
    }
}
