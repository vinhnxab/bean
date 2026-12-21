//! Lưu trữ lịch sử mẫu đo + sự kiện cảnh báo trên PostgreSQL (bảng `hw_samples`,
//! `hw_alert_events` — migration `20261216000001_hardware_monitor.sql`).
//!
//! Dùng đúng `DbPool` duy nhất của tiến trình qua `bean_db` (M33) — không mở kết
//! nối riêng. Thời điểm lưu TEXT RFC3339 UTC (khớp style schema gốc); vì mọi
//! ghi đều qua [`crate::types::rfc3339`] nên so sánh chuỗi đúng thứ tự thời gian.

use std::collections::HashMap;

use bean_db::DbPool;
use chrono::{DateTime, Utc};
use sqlx::Row;

/// Lỗi lưu trữ phần cứng.
#[derive(Debug, thiserror::Error)]
pub enum HwStoreError {
    /// Truy vấn/ghi lỗi.
    #[error("lưu trữ phần cứng lỗi: {0}")]
    Query(String),
}

impl From<sqlx::Error> for HwStoreError {
    fn from(error: sqlx::Error) -> Self {
        Self::Query(error.to_string())
    }
}

/// Một mẫu đo đọc từ DB.
#[derive(Debug, Clone, PartialEq)]
pub struct StoredSample {
    /// RFC3339 UTC.
    pub taken_at: String,
    /// Snapshot JSONB.
    pub metrics: serde_json::Value,
}

/// Một sự kiện cảnh báo (bản ghi DB).
#[derive(Debug, Clone, PartialEq)]
pub struct AlertEventRow {
    /// Id dòng.
    pub id: i64,
    /// `metric:scope:op`.
    pub rule_key: String,
    /// `firing` | `resolved` | `data_lost`.
    pub state: String,
    /// Giá trị (`None` cho data_lost).
    pub value: Option<f64>,
    /// `low` | `medium` | `high`.
    pub severity: String,
    /// Nội dung đã redact.
    pub message: String,
    /// RFC3339 UTC.
    pub at: String,
}

/// Kho dữ liệu phần cứng.
#[derive(Debug, Clone)]
pub struct HwStore {
    pool: DbPool,
}

impl HwStore {
    /// Dùng pool chung của tiến trình.
    #[must_use]
    pub fn new(pool: DbPool) -> Self {
        Self { pool }
    }

    /// Ghi một mẫu đo (JSONB một cột — ghi-một-lần đọc-nhiều).
    pub async fn insert_sample(
        &self,
        taken_at: &str,
        metrics: &serde_json::Value,
    ) -> Result<(), HwStoreError> {
        sqlx::query("INSERT INTO hw_samples (taken_at, metrics) VALUES ($1, $2)")
            .bind(taken_at)
            .bind(metrics)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Mẫu đo mới nhất (CLI đọc lịch sử khi sampler không chạy trong tiến trình —
    /// `bean chat` chỉ đăng ký tool, không spawn sampler). Xếp theo `taken_at DESC,
    /// id DESC`: hai mẫu trùng thời điểm thì mẫu ghi sau thắng.
    pub async fn load_latest(&self) -> Result<Option<StoredSample>, HwStoreError> {
        let row = sqlx::query(
            "SELECT taken_at, metrics FROM hw_samples ORDER BY taken_at DESC, id DESC LIMIT 1",
        )
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(|row| StoredSample {
            taken_at: row.get("taken_at"),
            metrics: row.get("metrics"),
        }))
    }

    /// Đọc mẫu đo từ `since` (RFC3339) trở lại, cũ → mới.
    pub async fn load_samples_since(&self, since: &str) -> Result<Vec<StoredSample>, HwStoreError> {
        let rows = sqlx::query(
            "SELECT taken_at, metrics FROM hw_samples WHERE taken_at >= $1 ORDER BY taken_at ASC",
        )
        .bind(since)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(|row| StoredSample {
                taken_at: row.get("taken_at"),
                metrics: row.get("metrics"),
            })
            .collect())
    }

    /// Dọn dữ liệu cũ hơn `cutoff` (retention) cho cả hai bảng. Trả số dòng xoá.
    pub async fn prune_older_than(&self, cutoff: &str) -> Result<(u64, u64), HwStoreError> {
        let samples = sqlx::query("DELETE FROM hw_samples WHERE taken_at < $1")
            .bind(cutoff)
            .execute(&self.pool)
            .await?
            .rows_affected();
        let alerts = sqlx::query("DELETE FROM hw_alert_events WHERE at < $1")
            .bind(cutoff)
            .execute(&self.pool)
            .await?
            .rows_affected();
        Ok((samples, alerts))
    }

    /// Ghi một sự kiện cảnh báo.
    pub async fn insert_alert_event(&self, event: &AlertEventRow) -> Result<(), HwStoreError> {
        sqlx::query(
            "INSERT INTO hw_alert_events (rule_key, state, value, severity, message, at) \
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(&event.rule_key)
        .bind(&event.state)
        .bind(event.value)
        .bind(&event.severity)
        .bind(&event.message)
        .bind(&event.at)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Sự kiện gần đây (mới → cũ) cho UI.
    pub async fn load_alert_events(&self, limit: i64) -> Result<Vec<AlertEventRow>, HwStoreError> {
        let rows = sqlx::query(
            "SELECT id, rule_key, state, value, severity, message, at \
             FROM hw_alert_events ORDER BY at DESC, id DESC LIMIT $1",
        )
        .bind(limit)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(row_to_event).collect())
    }

    /// Sự kiện **mới nhất của từng rule** — khôi phục trạng thái firing sau
    /// restart (D36) để không báo lại.
    pub async fn latest_event_per_rule(
        &self,
    ) -> Result<HashMap<String, (String, DateTime<Utc>)>, HwStoreError> {
        let rows = sqlx::query(
            "SELECT DISTINCT ON (rule_key) rule_key, state, at \
             FROM hw_alert_events ORDER BY rule_key, at DESC, id DESC",
        )
        .fetch_all(&self.pool)
        .await?;
        let mut map = HashMap::new();
        for row in rows {
            let rule_key: String = row.get("rule_key");
            let state: String = row.get("state");
            let at: String = row.get("at");
            if let Ok(parsed) = DateTime::parse_from_rfc3339(&at) {
                map.insert(rule_key, (state, parsed.with_timezone(&Utc)));
            }
        }
        Ok(map)
    }
}

fn row_to_event(row: sqlx::postgres::PgRow) -> AlertEventRow {
    AlertEventRow {
        id: row.get("id"),
        rule_key: row.get("rule_key"),
        state: row.get("state"),
        value: row.get("value"),
        severity: row.get("severity"),
        message: row.get("message"),
        at: row.get("at"),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use std::sync::Arc;
    use std::time::Duration;

    use super::*;

    /// URL DB test — cùng cluster với bean-memory (`BEAN_TEST_PG_URL`).
    const DEFAULT_URL: &str = "postgresql://bean@127.0.0.1:5434/bean_test";

    static PG_LOCK: std::sync::OnceLock<Arc<tokio::sync::Mutex<()>>> = std::sync::OnceLock::new();

    async fn open() -> Option<(HwStore, tokio::sync::OwnedMutexGuard<()>)> {
        let url = std::env::var("BEAN_TEST_PG_URL").unwrap_or_else(|_| DEFAULT_URL.to_owned());
        let pool = tokio::time::timeout(Duration::from_secs(2), bean_db::init_pool(&url))
            .await
            .ok()?
            .ok()?;
        let lock = PG_LOCK
            .get_or_init(|| Arc::new(tokio::sync::Mutex::new(())))
            .clone();
        let guard = lock.clone().lock_owned().await;
        sqlx::query("TRUNCATE hw_samples, hw_alert_events")
            .execute(&pool)
            .await
            .unwrap();
        Some((HwStore::new(pool), guard))
    }

    #[tokio::test]
    async fn sample_roundtrip_filter_and_prune() {
        let Some((store, _guard)) = open().await else {
            eprintln!("bỏ qua: không có PostgreSQL test");
            return;
        };
        let a = serde_json::json!({"taken_at": "2026-12-16T00:00:00Z", "cpu": {"available": true}});
        let b = serde_json::json!({"taken_at": "2026-12-16T00:01:00Z"});
        store
            .insert_sample("2026-12-16T00:00:00Z", &a)
            .await
            .unwrap();
        store
            .insert_sample("2026-12-16T00:01:00Z", &b)
            .await
            .unwrap();

        let all = store
            .load_samples_since("2026-12-16T00:00:00Z")
            .await
            .unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].metrics, a);
        let tail = store
            .load_samples_since("2026-12-16T00:01:00Z")
            .await
            .unwrap();
        assert_eq!(tail.len(), 1);

        // JSONB đọc về đúng kiểu: parse được HwSnapshot trường available.
        let parsed: serde_json::Value = all[0].metrics.clone();
        assert_eq!(parsed["cpu"]["available"], serde_json::json!(true));

        let (samples, alerts) = store
            .prune_older_than("2026-12-16T00:01:00Z")
            .await
            .unwrap();
        assert_eq!(samples, 1);
        assert_eq!(alerts, 0);
        assert_eq!(
            store
                .load_samples_since("2026-12-16T00:00:00Z")
                .await
                .unwrap()
                .len(),
            1
        );
    }

    #[tokio::test]
    async fn alert_events_latest_per_rule_for_restore() {
        let Some((store, _guard)) = open().await else {
            eprintln!("bỏ qua: không có PostgreSQL test");
            return;
        };
        let ev = |key: &str, state: &str, value: Option<f64>, at: &str| AlertEventRow {
            id: 0,
            rule_key: key.to_owned(),
            state: state.to_owned(),
            value,
            severity: "high".to_owned(),
            message: "msg".to_owned(),
            at: at.to_owned(),
        };
        store
            .insert_alert_event(&ev(
                "ram_used_pct::gt",
                "firing",
                Some(95.0),
                "2026-12-16T00:00:00Z",
            ))
            .await
            .unwrap();
        store
            .insert_alert_event(&ev(
                "ram_used_pct::gt",
                "resolved",
                Some(50.0),
                "2026-12-16T00:05:00Z",
            ))
            .await
            .unwrap();
        store
            .insert_alert_event(&ev(
                "cpu_temp::gt",
                "firing",
                Some(92.0),
                "2026-12-16T00:03:00Z",
            ))
            .await
            .unwrap();
        store
            .insert_alert_event(&ev(
                "cpu_temp::gt",
                "data_lost",
                None,
                "2026-12-16T00:04:00Z",
            ))
            .await
            .unwrap();

        // Mới → cũ theo `at`: ram resolved (00:05) là sự kiện mới nhất.
        let recent = store.load_alert_events(10).await.unwrap();
        assert_eq!(recent.len(), 4);
        assert_eq!(recent[0].rule_key, "ram_used_pct::gt");
        assert_eq!(recent[0].state, "resolved");
        assert_eq!(recent[3].rule_key, "ram_used_pct::gt");
        assert_eq!(recent[3].state, "firing");

        let latest = store.latest_event_per_rule().await.unwrap();
        assert_eq!(latest.get("ram_used_pct::gt").unwrap().0, "resolved");
        assert_eq!(latest.get("cpu_temp::gt").unwrap().0, "data_lost");
    }

    #[tokio::test]
    async fn load_latest_returns_newest_sample() {
        let Some((store, _guard)) = open().await else {
            eprintln!("bỏ qua: không có PostgreSQL test");
            return;
        };
        assert!(store.load_latest().await.unwrap().is_none(), "bảng trống");

        let old = serde_json::json!({"taken_at": "2026-12-16T00:00:00Z"});
        let new = serde_json::json!({"taken_at": "2026-12-16T00:05:00Z"});
        store
            .insert_sample("2026-12-16T00:00:00Z", &old)
            .await
            .unwrap();
        store
            .insert_sample("2026-12-16T00:05:00Z", &new)
            .await
            .unwrap();
        let latest = store.load_latest().await.unwrap().expect("có mẫu");
        assert_eq!(latest.taken_at, "2026-12-16T00:05:00Z");
        assert_eq!(latest.metrics, new);
    }

    #[tokio::test]
    async fn composite_falls_back_to_store_and_fails_open() {
        let Some((store, _guard)) = open().await else {
            eprintln!("bỏ qua: không có PostgreSQL test");
            return;
        };
        use crate::tool::{CompositeSource, HardwareSource};

        // Handle rỗng + DB trống → None.
        let empty: crate::sampler::HardwareHandle = Arc::new(std::sync::RwLock::new(None));
        let source = CompositeSource::new(Some(empty.clone()), Some(store.clone()));
        assert!(source.latest().await.is_none());

        // Handle rỗng + DB có mẫu → parse được HwSnapshot từ metrics.
        let snapshot = serde_json::json!({
            "taken_at": "2026-12-16T00:00:00Z",
            "hostname": "db",
            "cpu": {"available": true, "load_pct": 12.5}
        });
        store
            .insert_sample("2026-12-16T00:00:00Z", &snapshot)
            .await
            .unwrap();
        let got = source.latest().await.expect("fallback DB có mẫu");
        assert_eq!(got.hostname.as_deref(), Some("db"));
        assert_eq!(got.cpu.load_pct, Some(12.5));

        // Handle có mẫu nóng → thắng DB (dữ liệu serve liên tục).
        let hot = crate::types::HwSnapshot {
            taken_at: "2026-12-16T01:00:00Z".to_owned(),
            hostname: Some("hot".to_owned()),
            ..crate::types::HwSnapshot::default()
        };
        let warm: crate::sampler::HardwareHandle = Arc::new(std::sync::RwLock::new(Some(hot)));
        let source = CompositeSource::new(Some(warm), Some(store.clone()));
        assert_eq!(
            source
                .latest()
                .await
                .expect("handle thắng")
                .hostname
                .as_deref(),
            Some("hot")
        );

        // Metrics JSON lạ (version cũ) → fail-open None, không panic.
        store
            .insert_sample("2026-12-16T02:00:00Z", &serde_json::json!({"rác": true}))
            .await
            .unwrap();
        let source = CompositeSource::new(Some(empty), Some(store));
        assert!(source.latest().await.is_none(), "JSON lạ phải fail-open");
    }
}
