//! Test task nhắc follow-up CRM (M43, D40) — dùng `MemoryStore` + sink giả,
//! không cần thời gian thật (`today` inject).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use async_trait::async_trait;
use bean_crm::{FollowupDeps, run_tick};
use bean_memory::{MemoryStore, NewCrmContact, NewCrmTouch, Store};
use bean_tools::AlertSink;
use bean_types::{Alert, AlertSeverity};
use chrono::NaiveDate;
use tokio_util::sync::CancellationToken;

const TODAY: &str = "2026-12-17";

struct FakeSink {
    alerts: std::sync::Mutex<Vec<Alert>>,
}

#[async_trait]
impl AlertSink for FakeSink {
    async fn send_alert(&self, alert: &Alert) -> Result<(), String> {
        self.alerts.lock().expect("lock").push(alert.clone());
        Ok(())
    }
}

fn today() -> NaiveDate {
    NaiveDate::parse_from_str(TODAY, "%Y-%m-%d").expect("ngày test hợp lệ")
}

async fn store_with(name: &str, action: &str, date: &str) -> (Arc<dyn Store>, i64) {
    let store = Arc::new(MemoryStore::new()) as Arc<dyn Store>;
    let contact = store
        .create_crm_contact(
            &NewCrmContact {
                name: name.to_string(),
                company: String::new(),
                email: String::new(),
                phone: String::new(),
                notes: String::new(),
            },
            "test",
        )
        .await
        .expect("tạo liên hệ test");
    store
        .create_crm_touch(
            &NewCrmTouch {
                contact_id: contact.id,
                summary: "cuộc gọi giới thiệu dịch vụ".to_string(),
                next_action: action.to_string(),
                next_action_date: date.to_string(),
            },
            "test",
        )
        .await
        .expect("ghi touch test");
    (store, contact.id)
}

fn deps(store: Arc<dyn Store>, sink: Option<Arc<dyn AlertSink>>, days_ahead: u32) -> FollowupDeps {
    FollowupDeps {
        store,
        sink,
        today: Arc::new(today),
        interval: std::time::Duration::from_secs(3600),
        days_ahead,
        cancel: CancellationToken::new(),
    }
}

#[tokio::test]
async fn no_sink_means_no_tick() {
    let (store, _id) = store_with("Nguyễn Văn A", "gửi báo giá", "2026-12-10").await;
    let mut notified = std::collections::HashSet::new();
    let deps = deps(store, None, 3);
    assert_eq!(run_tick(&deps, &mut notified).await, 0);
}

#[tokio::test]
async fn late_followup_notifies() {
    let (store, id) = store_with("Nguyễn Văn A", "gửi báo giá", "2026-12-10").await; // trễ 7 ngày
    let sink = Arc::new(FakeSink {
        alerts: std::sync::Mutex::new(Vec::new()),
    });
    let mut notified = std::collections::HashSet::new();
    let deps = deps(store, Some(Arc::clone(&sink) as Arc<dyn AlertSink>), 3);
    assert_eq!(run_tick(&deps, &mut notified).await, 1);
    let alerts = sink.alerts.lock().expect("lock");
    assert_eq!(alerts.len(), 1);
    assert_eq!(alerts[0].severity, AlertSeverity::Medium);
    assert!(alerts[0].summary.contains("TRỄ 7 ngày"));
    assert!(alerts[0].summary.contains(&format!("#{id}")));
}

#[tokio::test]
async fn within_window_notifies_and_dedups_same_day() {
    let (store, _id) = store_with("Trần Thị B", "gọi lại xác nhận", "2026-12-19").await; // sau 2 ngày
    let sink = Arc::new(FakeSink {
        alerts: std::sync::Mutex::new(Vec::new()),
    });
    let sink_dyn: Arc<dyn AlertSink> = sink.clone();
    let mut notified = std::collections::HashSet::new();
    let deps = deps(store, Some(sink_dyn), 3);
    assert_eq!(run_tick(&deps, &mut notified).await, 1);
    // Cùng ngày: tick tiếp không nhắc lại.
    assert_eq!(run_tick(&deps, &mut notified).await, 0);
    assert_eq!(sink.alerts.lock().expect("lock").len(), 1);
}

#[tokio::test]
async fn beyond_window_is_silent() {
    let (store, _id) = store_with("Lê Văn C", "gửi hợp đồng", "2026-12-30").await; // sau 13 ngày
    let sink = Arc::new(FakeSink {
        alerts: std::sync::Mutex::new(Vec::new()),
    });
    let mut notified = std::collections::HashSet::new();
    let deps = deps(store, Some(Arc::clone(&sink) as Arc<dyn AlertSink>), 3);
    assert_eq!(run_tick(&deps, &mut notified).await, 0);
    assert!(sink.alerts.lock().expect("lock").is_empty());
}

#[tokio::test]
async fn archived_contact_is_silent() {
    let (store, id) = store_with("Phạm Thị D", "gửi hoá đơn", "2026-12-10").await;
    store
        .archive_crm_contact(id)
        .await
        .expect("lưu trữ liên hệ");
    let sink = Arc::new(FakeSink {
        alerts: std::sync::Mutex::new(Vec::new()),
    });
    let mut notified = std::collections::HashSet::new();
    let deps = deps(store, Some(Arc::clone(&sink) as Arc<dyn AlertSink>), 3);
    assert_eq!(run_tick(&deps, &mut notified).await, 0);
    assert!(sink.alerts.lock().expect("lock").is_empty());
}
