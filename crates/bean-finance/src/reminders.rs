//! Task nền **nhắc hạn công nợ** (hardening M41, D38.9) — pattern sampler M39:
//! tick định kỳ, đọc sổ, gửi cảnh báo qua `Router::notify`, dừng êm theo
//! `CancellationToken`.
//!
//! # Bất biến
//!
//! * **Chỉ đọc sổ** — task không ghi gì vào store; thông báo là hành vi duy nhất.
//! * **Tắt = fail-closed** — `serve` chỉ spawn khi `[finance.reminders].channel`
//!   và `chat_id` đều khác rỗng; rỗng là không có task, không có thông báo.
//! * **Một lần/ngày/mã hóa đơn** — dedup theo (invoice_id, ngày) trong bộ nhớ
//!   task; restart trong ngày có thể nhắc lại một lần — chấp nhận, không thêm
//!   bảng DB cho việc này (số hóa đơn của một công ty nhỏ là ít).
//! * Lỗi gửi/tắc store **không bao giờ làm rơi task** — log rồi chờ tick sau.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use bean_memory::{FinanceInvoice, FinanceInvoiceStatus, Store};
use bean_tools::AlertSink;
use bean_types::{Alert, AlertSeverity};
use chrono::NaiveDate;
use tokio_util::sync::CancellationToken;

/// Phụ thuộc của task nhắc hạn — inject hết để test được không cần thời gian thật.
pub struct ReminderDeps {
    /// Sổ — chỉ đọc.
    pub store: Arc<dyn Store>,
    /// Kênh thông báo (`Router::alert_sink_to`); `None` ⇒ task no-op.
    pub sink: Option<Arc<dyn AlertSink>>,
    /// Mốc "hôm nay" — inject để test ổn định theo mốc tuỳ ý.
    pub today: Arc<dyn Fn() -> NaiveDate + Send + Sync>,
    /// Chu kỳ tick (production: 24 giờ; test: ngắn).
    pub interval: Duration,
    /// Nhắc trước bao nhiêu ngày so với hạn (mặc định 3, cấu hình được).
    pub days_ahead: u32,
    /// Huỷ êm khi serve tắt.
    pub cancel: CancellationToken,
}

/// Chạy một tick duy nhất: trả về số thông báo đã gửi. Hóa đơn đến hạn trong
/// `days_ahead` ngày tới hoặc đã quá hạn được nhắc; mỗi hóa đơn chỉ nhắc một
/// lần trong cùng một ngày (`notified` do caller giữ qua các tick).
pub async fn run_tick(deps: &ReminderDeps, notified: &mut HashSet<(i64, NaiveDate)>) -> usize {
    let Some(sink) = deps.sink.as_ref() else {
        return 0;
    };
    let today = (deps.today)();
    let invoices = match deps.store.list_finance_invoices(500).await {
        Ok(invoices) => invoices,
        Err(err) => {
            tracing::warn!("Payment reminder failed to read invoices: {err}");
            return 0;
        }
    };

    // Đến hạn trong `days_ahead` ngày tới hoặc đã quá hạn — cả hai đều có
    // `days_left <= days_ahead` (âm = quá hạn). Cũ nhất trước.
    let mut due: Vec<&FinanceInvoice> = Vec::new();
    for inv in &invoices {
        if inv.status != FinanceInvoiceStatus::Unpaid || inv.due_date.is_empty() {
            continue;
        }
        let Ok(d) = NaiveDate::parse_from_str(&inv.due_date, "%Y-%m-%d") else {
            continue; // hạn không đọc được — `finance_aging` sẽ lộ nó ở nhóm no_due
        };
        if (d - today).num_days() <= i64::from(deps.days_ahead)
            && !notified.contains(&(inv.id, today))
        {
            due.push(inv);
        }
    }
    due.sort_by(|a, b| (&a.due_date, a.id).cmp(&(&b.due_date, b.id)));
    if due.is_empty() {
        return 0;
    }

    let mut sent = 0;
    for inv in due {
        let Ok(d) = NaiveDate::parse_from_str(&inv.due_date, "%Y-%m-%d") else {
            continue;
        };
        let days_left = (d - today).num_days();
        let when = if days_left < 0 {
            format!("QUÁ HẠN {} ngày", -days_left)
        } else if days_left == 0 {
            "ĐẾN HẠN hôm nay".to_string()
        } else {
            format!("đến hạn sau {days_left} ngày")
        };
        let detail = format!(
            "HĐ {}/{} ({}): {} {} — {when}. Xem chi tiết: màn Kế toán → tab Công nợ.",
            inv.symbol, inv.number, inv.partner_name, inv.total_minor, inv.currency
        );
        let alert = Alert {
            severity: if days_left < 0 {
                AlertSeverity::High
            } else {
                AlertSeverity::Medium
            },
            title: "Công nợ đến hạn".to_string(),
            summary: detail.clone(),
            risks: vec![detail],
        };
        if let Err(err) = sink.send_alert(&alert).await {
            tracing::warn!("Payment reminder delivery failed: {err}");
            continue; // không đánh dấu đã nhắc — tick sau thử lại
        }
        notified.insert((inv.id, today));
        sent += 1;
    }
    sent
}

/// Spawn task nền; **caller phải đảm bảo** `sink` là `Some` — `None` thì trả
/// task no-op (không tick, không đọc store) để không tốn tài nguyên.
#[must_use]
pub fn finance_reminders(deps: ReminderDeps) -> tokio::task::JoinHandle<()> {
    let sink_present = deps.sink.is_some();
    tokio::spawn(async move {
        if !sink_present {
            return;
        }
        let mut notified: HashSet<(i64, NaiveDate)> = HashSet::new();
        loop {
            run_tick(&deps, &mut notified).await;
            // Dọn entry của ngày cũ — tập nhỏ (mỗi ngày một entry/hóa đơn nhắc).
            let today = (deps.today)();
            notified.retain(|(_, day)| *day >= today);
            tokio::select! {
                _ = tokio::time::sleep(deps.interval) => {}
                _ = deps.cancel.cancelled() => return,
            }
        }
    })
}
