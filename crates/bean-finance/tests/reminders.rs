//! Test task nhắc hạn công nợ (hardening M41, D38.9) — dùng `MemoryStore` +
//! sink giả, không cần thời gian thật (`today` inject).
#![allow(clippy::expect_used)]

use std::sync::Arc;

use async_trait::async_trait;
use bean_finance::{ReminderDeps, run_tick};
use bean_memory::{MemoryStore, NewFinanceInvoice, Store};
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

async fn store_with(invoice: NewFinanceInvoice) -> Arc<dyn Store> {
    let store = Arc::new(MemoryStore::new()) as Arc<dyn Store>;
    store
        .create_finance_invoice(&invoice, "test")
        .await
        .expect("nhập hóa đơn test");
    store
}

fn deps(store: Arc<dyn Store>, sink: Option<Arc<dyn AlertSink>>, days_ahead: u32) -> ReminderDeps {
    ReminderDeps {
        store,
        sink,
        today: Arc::new(today),
        interval: std::time::Duration::from_secs(3600),
        days_ahead,
        cancel: CancellationToken::new(),
    }
}

fn invoice(kind: &str, number: &str, due: &str) -> NewFinanceInvoice {
    NewFinanceInvoice {
        kind: kind.to_string(),
        symbol: "GTAM".to_string(),
        number: number.to_string(),
        partner_tax_id: "0123456789".to_string(),
        partner_name: "Công ty TNHH ABC".to_string(),
        issue_date: "2026-12-01".to_string(),
        currency: "VND".to_string(),
        net_minor: 1_000_000,
        vat_rate_pct: 8,
        total_minor: 1_080_000,
        due_date: due.to_string(),
        description: String::new(),
    }
}

#[tokio::test]
async fn no_sink_means_no_tick() {
    let store = store_with(invoice("sell", "0001", "2026-12-10")).await;
    let mut notified = std::collections::HashSet::new();
    let deps = deps(store, None, 3);
    assert_eq!(run_tick(&deps, &mut notified).await, 0);
}

#[tokio::test]
async fn overdue_invoice_notifies_high() {
    let store = store_with(invoice("sell", "0001", "2026-12-10")).await; // quá hạn 7 ngày
    let sink = Arc::new(FakeSink {
        alerts: std::sync::Mutex::new(Vec::new()),
    });
    let mut notified = std::collections::HashSet::new();
    let d = deps(store, Some(sink.clone()), 3);
    assert_eq!(run_tick(&d, &mut notified).await, 1);
    let alerts = sink.alerts.lock().expect("lock");
    assert_eq!(alerts.len(), 1);
    assert_eq!(alerts[0].severity, AlertSeverity::High);
    assert!(alerts[0].summary.contains("QUÁ HẠN 7 ngày"));
    assert!(alerts[0].summary.contains("GTAM/0001"));
}

#[tokio::test]
async fn due_soon_notifies_medium_once_per_day() {
    let store = store_with(invoice("sell", "0002", "2026-12-19")).await; // còn 2 ngày ≤ days_ahead 3
    let sink = Arc::new(FakeSink {
        alerts: std::sync::Mutex::new(Vec::new()),
    });
    let mut notified = std::collections::HashSet::new();
    let d = deps(store, Some(sink.clone()), 3);
    assert_eq!(run_tick(&d, &mut notified).await, 1);
    // Tick lại trong cùng ngày: dedup — không nhắc lần hai.
    assert_eq!(run_tick(&d, &mut notified).await, 0);
    assert_eq!(sink.alerts.lock().expect("lock").len(), 1);
    assert_eq!(
        sink.alerts.lock().expect("lock")[0].severity,
        AlertSeverity::Medium
    );
}

#[tokio::test]
async fn beyond_window_and_paid_are_silent() {
    let store: Arc<dyn Store> = Arc::new(MemoryStore::new());
    store
        .create_finance_invoice(&invoice("sell", "0003", "2026-12-30"), "test") // 13 ngày — ngoài cửa sổ
        .await
        .expect("nhập hóa đơn");
    let inv = store
        .create_finance_invoice(&invoice("sell", "0001", "2026-12-10"), "test") // quá hạn nhưng...
        .await
        .expect("nhập hóa đơn");
    // ...đã trả thì im lặng.
    assert!(
        store
            .set_finance_invoice_status(inv.id, bean_memory::FinanceInvoiceStatus::Paid)
            .await
            .expect("đổi trạng thái")
    );
    let sink = Arc::new(FakeSink {
        alerts: std::sync::Mutex::new(Vec::new()),
    });
    let mut notified = std::collections::HashSet::new();
    let d = deps(store, Some(sink.clone()), 3);
    assert_eq!(run_tick(&d, &mut notified).await, 0);
    assert!(sink.alerts.lock().expect("lock").is_empty());
}

#[tokio::test]
async fn no_due_date_is_silent() {
    let store = store_with(invoice("sell", "0004", "")).await;
    let sink = Arc::new(FakeSink {
        alerts: std::sync::Mutex::new(Vec::new()),
    });
    let mut notified = std::collections::HashSet::new();
    let d = deps(store, Some(sink.clone()), 3);
    assert_eq!(run_tick(&d, &mut notified).await, 0);
}
