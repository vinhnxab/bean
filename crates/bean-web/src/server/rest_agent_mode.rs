use axum::{Json, extract::State, http::StatusCode};
use axum_extra::extract::cookie::CookieJar;
use bean_types::config::AgentMode;

use super::rest_settings::require_admin;
use super::{ApiFailure, ApiResult, WebState, require_user};

pub(super) async fn get_mode(
    State(state): State<WebState>,
    jar: CookieJar,
) -> ApiResult<Json<AgentMode>> {
    require_user(&state, &jar).await?;
    AgentMode::load(&state.config.data.dir)
        .map(Json)
        .map_err(mode_error)
}

pub(super) async fn set_mode(
    State(state): State<WebState>,
    jar: CookieJar,
    Json(mode): Json<AgentMode>,
) -> ApiResult<Json<AgentMode>> {
    let user = require_user(&state, &jar).await?;
    require_admin(&state, &user)?;
    mode.save(&state.config.data.dir).map_err(mode_error)?;
    tracing::info!(actor = %user, ?mode, "System agent mode changed");
    Ok(Json(mode))
}

fn mode_error(error: std::io::Error) -> ApiFailure {
    tracing::warn!(%error, "Agent mode storage failed");
    ApiFailure::new(
        StatusCode::INTERNAL_SERVER_ERROR,
        "agent_mode_storage",
        "Unable to access the system agent mode",
    )
}
