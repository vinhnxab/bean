//! Handler REST phần cứng (M39) — **chỉ đọc**.
//!
//! # Ranh giới
//!
//! * Không endpoint ghi, không điều khiển phần cứng (quạt, ép xung, kill, tắt máy).
//! * `[hardware].enabled = false` ⇒ mọi route trả **404 JSON** (`module_disabled`),
//!   không lộ sự tồn tại của module.
//! * RBAC tag `hardware-read`: thiếu tag ⇒ 403; RBAC tắt (mọi user trong
//!   `allowed_users`) thì xem được — nhất quán với `infra-read` (M22).
//! * Metric lạ ⇒ 422 (client lỗi, không phải lỗi server); `minutes` ngoài
//!   khoảng ⇒ 422 kèm khoảng hợp lệ.
//! * Snapshot là dữ liệu nội bộ lõi — không bọc `<untrusted_content>` (D32.2/D36),
//!   nhưng chuỗi từ thiết bị (model/serial/hostname) đã được whitelist ở
//!   `bean-hardware::types::sanitize_label` trước khi vào snapshot.

use axum::Json;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum_extra::extract::cookie::CookieJar;
use bean_hardware::{series, store::HwStore, types::HwSnapshot};
use serde::Deserialize;

use crate::api_types::{
    HardwareAlertsResponse, HardwareHistoryResponse, HardwareSnapshotResponse, HwAlertEventDto,
    HwSeriesPointDto, HwSnapshotDto,
};

use super::{ApiFailure, ApiResult, WebState, require_user};

/// Trần điểm trả về sau downsample — đủ mượt cho SVG 24h, nhẹ cho DOM.
const MAX_HISTORY_POINTS: usize = 300;

/// Trần `minutes` — 7 ngày khớp retention mặc định.
const MAX_HISTORY_MINUTES: i64 = 7 * 24 * 60;

/// Query của `GET /api/hardware/history`.
#[derive(Debug, Deserialize)]
pub(super) struct HardwareHistoryQuery {
    /// Tên metric: `cpu_load` | `cpu_temp` | `ram_used_pct` | `swap_used_pct` |
    /// `disk_used_pct` | `gpu_temp` | `battery_pct` | `net_rx_bps` | `net_tx_bps`.
    pub metric: String,
    /// Độ dài chuỗi (phút), 1..=10080.
    pub minutes: Option<i64>,
    /// Scope tuỳ metric: mount (`/`), interface (`eth0`), service (`postgresql`).
    pub scope: Option<String>,
}

/// Query của `GET /api/hardware/alerts`.
#[derive(Debug, Deserialize)]
pub(super) struct HardwareAlertsQuery {
    /// Số sự kiện tối đa (1..=200, mặc định 50).
    pub limit: Option<i64>,
}

/// `GET /api/hardware` — snapshot mới nhất + rule đang firing.
pub(super) async fn hardware_snapshot(
    State(state): State<WebState>,
    jar: CookieJar,
) -> ApiResult<Json<HardwareSnapshotResponse>> {
    let user_id = require_user(&state, &jar).await?;
    require_hardware_tag(&state, &user_id)?;
    let shared = state.hardware.as_ref().ok_or_else(module_disabled)?;
    let snapshot = shared
        .snapshot
        .read()
        .map_err(|_| ApiFailure::internal())
        .map(|guard| guard.as_ref().cloned())
        .ok()
        .flatten();
    let firing = firing_keys(&shared.firing);
    let snapshot = snapshot.unwrap_or_else(|| {
        // Sampler chưa kịp tick đầu — trả snapshot unavailable trung thực thay 404:
        // UI cần màn hình sống ngay để nói "chưa có mẫu đo".
        HwSnapshot::all_unavailable(
            chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            "chưa có mẫu đo nào — sampler chưa kịp chạy lần đầu",
        )
    });
    Ok(Json(HardwareSnapshotResponse {
        snapshot: HwSnapshotDto::from(snapshot),
        firing,
        sample_interval_seconds: state.config.hardware.sample_interval_seconds,
    }))
}

/// `GET /api/hardware/history?metric=&minutes=&scope=` — chuỗi đã giảm mẫu.
pub(super) async fn hardware_history(
    State(state): State<WebState>,
    jar: CookieJar,
    Query(query): Query<HardwareHistoryQuery>,
) -> ApiResult<Json<HardwareHistoryResponse>> {
    let user_id = require_user(&state, &jar).await?;
    require_hardware_tag(&state, &user_id)?;
    let shared = state.hardware.as_ref().ok_or_else(module_disabled)?;
    let metric = series::HistoryMetric::parse(&query.metric).ok_or_else(|| {
        ApiFailure::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "unknown_metric",
            format!(
                "metric lạ: {}. Hợp lệ: cpu_load, cpu_temp, ram_used_pct, swap_used_pct, \
                 disk_used_pct, gpu_temp, battery_pct, net_rx_bps, net_tx_bps",
                query.metric
            ),
        )
    })?;
    let minutes = query.minutes.unwrap_or(60);
    if !(1..=MAX_HISTORY_MINUTES).contains(&minutes) {
        return Err(ApiFailure::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_minutes",
            format!("minutes phải trong 1..={MAX_HISTORY_MINUTES}"),
        ));
    }
    let scope = query
        .scope
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    let store = HwStore::new(shared.store_pool.clone());
    let since = since_rfc3339(minutes);
    let samples = store.load_samples_since(&since).await.map_err(|error| {
        tracing::warn!(%error, "không đọc được lịch sử phần cứng");
        ApiFailure::internal()
    })?;
    let mut points: Vec<series::SeriesPoint> = Vec::new();
    for sample in samples {
        // JSONB deserialize như dữ liệu không tin cậy — mẫu lỗi bị bỏ, không panic.
        let Ok(snapshot) = serde_json::from_value::<HwSnapshot>(sample.metrics) else {
            continue;
        };
        if let Some(v) = series::metric_value(&snapshot, metric, scope.as_deref()) {
            points.push(series::SeriesPoint {
                t: sample.taken_at,
                v,
            });
        }
    }
    let points = series::downsample(points, MAX_HISTORY_POINTS)
        .into_iter()
        .map(|point| HwSeriesPointDto {
            t: point.t,
            v: point.v,
        })
        .collect();
    Ok(Json(HardwareHistoryResponse {
        metric: query.metric,
        scope,
        points,
    }))
}

/// `GET /api/hardware/alerts?limit=` — sự kiện gần đây + rule đang firing.
pub(super) async fn hardware_alerts(
    State(state): State<WebState>,
    jar: CookieJar,
    Query(query): Query<HardwareAlertsQuery>,
) -> ApiResult<Json<HardwareAlertsResponse>> {
    let user_id = require_user(&state, &jar).await?;
    require_hardware_tag(&state, &user_id)?;
    let shared = state.hardware.as_ref().ok_or_else(module_disabled)?;
    let limit = query.limit.unwrap_or(50).clamp(1, 200);
    let store = HwStore::new(shared.store_pool.clone());
    let events = store.load_alert_events(limit).await.map_err(|error| {
        tracing::warn!(%error, "không đọc được sự kiện cảnh báo phần cứng");
        ApiFailure::internal()
    })?;
    Ok(Json(HardwareAlertsResponse {
        firing: firing_keys(&shared.firing),
        events: events.into_iter().map(HwAlertEventDto::from).collect(),
    }))
}

/// RBAC tag `hardware-read` — RBAC tắt thì mọi user trong `allowed_users` xem được.
fn require_hardware_tag(state: &WebState, user_id: &str) -> Result<(), ApiFailure> {
    let permissions = state.config.permissions_for(user_id);
    if !permissions.allows(&[bean_types::config::HARDWARE_TAG], &[]) {
        return Err(ApiFailure::new(
            StatusCode::FORBIDDEN,
            "hardware_read_required",
            "cần tag `hardware-read` để xem phần cứng",
        ));
    }
    Ok(())
}

/// 404 JSON khi `[hardware].enabled = false`.
fn module_disabled() -> ApiFailure {
    ApiFailure::new(
        StatusCode::NOT_FOUND,
        "module_disabled",
        "mô-đun phần cứng chưa bật — thêm [hardware] enabled = true vào bean.toml rồi restart",
    )
}

/// Đọc firing keys từ watch cell; lỗi lock trả mảng rỗng (huy hiệu, không lỗi API).
fn firing_keys(cell: &bean_hardware::FiringKeys) -> Vec<String> {
    cell.read().map(|guard| guard.clone()).unwrap_or_default()
}

/// `minutes` trước đó, RFC3339 UTC giây — cùng định dạng DB TEXT so sánh chuỗi.
fn since_rfc3339(minutes: i64) -> String {
    (chrono::Utc::now() - chrono::Duration::minutes(minutes))
        .to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}
