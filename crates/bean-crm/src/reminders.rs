//! Task nền **nhắc follow-up khách hàng** (M43, D40) — khuôn nhắc hạn công nợ
//! M41: tick định kỳ, đọc sổ, gửi cảnh báo qua `Router::notify`, dừng êm theo
//! `CancellationToken`.
//!
//! # Bất biến
//!
//! * **Chỉ đọc sổ CRM** — task không ghi gì vào store; thông báo là hành vi
//!   duy nhất. Nhắc không phải hành động gửi ra ngoài (D40): là tin nội bộ.
//! * **Tắt = fail-closed** — `serve` chỉ spawn khi `[crm.reminders].channel`
//!   và `chat_id` đều khác rỗng; rỗng là không có task, không có thông báo.
//! * **Một lần/ngày/liên hệ** — dedup theo (contact_id, ngày) trong bộ nhớ
//!   task; restart trong ngày có thể nhắc lại một lần — chấp nhận.
//! * Lỗi gửi/tắc store **không bao giờ làm rơi task** — log rồi chờ tick sau.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use bean_memory::Store;
use bean_tools::AlertSink;
use bean_types::{Alert, AlertSeverity};
use chrono::NaiveDate;
use tokio_util::sync::CancellationToken;

/// Phụ thuộc của task nhắc follow-up — inject hết để test không cần thời gian thật.
pub struct FollowupDeps {
    /// Sổ CRM — chỉ đọc.
    pub store: Arc<dyn Store>,
    /// Kênh thông báo (`Router::alert_sink_to`); `None` ⇒ task no-op.
    pub sink: Option<Arc<dyn AlertSink>>,
    /// Mốc "hôm nay" — inject để test ổn định theo mốc tuỳ ý.
    pub today: Arc<dyn Fn() -> NaiveDate + Send + Sync>,
    /// Chu kỳ tick (production: 24 giờ; test: ngắn).
    pub interval: Duration,
    /// Nhắc follow-up có `next_action_date` đến hạn trong N ngày tới.
    pub days_ahead: u32,
    /// Huỷ êm khi serve tắt.
    pub cancel: CancellationToken,
}

/// Chạy một tick duy nhất: trả về số thông báo đã gửi. Follow-up đến hạn trong
/// `days_ahead` ngày tới hoặc đã trễ được nhắc; mỗi liên hệ chỉ nhắc một lần
/// trong cùng một ngày (`notified` do caller giữ qua các tick).
pub async fn run_tick(deps: &FollowupDeps, notified: &mut HashSet<(i64, NaiveDate)>) -> usize {
    let Some(sink) = deps.sink.as_ref() else {
        return 0;
    };
    let today = (deps.today)();
    let due = match deps
        .store
        .crm_followups_due(&today.to_string(), deps.days_ahead, 100)
        .await
    {
        Ok(pairs) => pairs,
        Err(err) => {
            tracing::warn!("nhắc follow-up CRM: không đọc được sổ: {err}");
            return 0;
        }
    };

    // `crm_followups_due` chỉ trả `next_action_date <= as_of + days_ahead`,
    // nên đây là nhắc trước hạn + đã trễ. Sớm nhất trước; đã nhắc hôm nay thì bỏ.
    let mut due: Vec<(i64, String, String, String, String)> = due
        .into_iter()
        .filter(|(contact, _touch)| !notified.contains(&(contact.id, today)))
        .map(|(contact, touch)| {
            (
                contact.id,
                contact.name.clone(),
                touch.next_action.clone(),
                touch.next_action_date.clone(),
                touch.summary.clone(),
            )
        })
        .collect();
    due.sort_by(|a, b| (&a.3, a.0).cmp(&(&b.3, b.0)));
    if due.is_empty() {
        return 0;
    }

    let mut sent = 0;
    for (contact_id, name, action, date, summary) in due {
        let when = match NaiveDate::parse_from_str(&date, "%Y-%m-%d") {
            Ok(d) => {
                let days_left = (d - today).num_days();
                if days_left < 0 {
                    format!("TRỄ {} ngày", -days_left)
                } else if days_left == 0 {
                    "hôm nay".to_string()
                } else {
                    format!("sau {days_left} ngày")
                }
            }
            Err(_) => continue, // ngày không đọc được — store đã validate, phòng thủ
        };
        let detail = format!(
            "Follow-up #{contact_id} {name}: {action} ({when}) — {summary} Xem chi tiết: màn CRM."
        );
        let alert = Alert {
            severity: AlertSeverity::Medium,
            title: "Follow-up khách hàng".to_string(),
            summary: detail.clone(),
            risks: vec![detail],
        };
        if let Err(err) = sink.send_alert(&alert).await {
            tracing::warn!("nhắc follow-up CRM: gửi thất bại: {err}");
            continue; // không đánh dấu đã nhắc — tick sau thử lại
        }
        notified.insert((contact_id, today));
        sent += 1;
    }
    sent
}

/// Spawn task nền; **caller phải đảm bảo** `sink` là `Some` — `None` thì trả
/// task no-op (không tick, không đọc store) để không tốn tài nguyên.
#[must_use]
pub fn crm_followup_reminders(deps: FollowupDeps) -> tokio::task::JoinHandle<()> {
    let sink_present = deps.sink.is_some();
    tokio::spawn(async move {
        if !sink_present {
            return;
        }
        let mut notified: HashSet<(i64, NaiveDate)> = HashSet::new();
        loop {
            run_tick(&deps, &mut notified).await;
            // Dọn entry của ngày cũ — tập nhỏ (mỗi ngày một entry/liên hệ nhắc).
            let today = (deps.today)();
            notified.retain(|(_, day)| *day >= today);
            tokio::select! {
                _ = tokio::time::sleep(deps.interval) => {}
                _ = deps.cancel.cancelled() => return,
            }
        }
    })
}
