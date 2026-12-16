//! Máy trạng thái cảnh báo theo ngưỡng (M39, D36).
//!
//! Trạng thái mỗi rule: `ok → pending (vượt ngưỡng, đếm for_seconds) → firing
//! (đã báo) → ok`. Thiết kế đã duyệt:
//!
//! * **Hysteresis**: phần trăm 5 điểm %, nhiệt độ 2°C, flag 0 — dao động trong
//!   vùng hysteresis không đổi trạng thái.
//! * **Cooldown 30 phút** giữa hai lần báo cùng rule; báo lại bị chặn thì sự
//!   kiện `firing` vẫn được ghi, chỉ im lặng kênh chính.
//! * **Chỉ severity High gửi trực tiếp** qua `AlertSink` (D14.11); low/medium
//!   chỉ nằm trong sự kiện cho UI.
//! * **`unavailable` không bao giờ là 0**: không kích hoạt cảnh báo giá trị,
//!   không đưa firing về ok; chỉ ghi sự kiện "mất dữ liệu cảm biến" mức low
//!   (edge-triggered — mất liên tục không spam).
//! * Tin chỉ gồm trường whitelist: tên máy, metric, giá trị, ngưỡng, thời gian
//!   kéo dài, mount/service. Không serial, không đường dẫn thiết bị, không
//!   output thô.
//!
//! Module thuần: không DB, không sink, không Router — test bằng `FixedClock`.
//! Sampler nhận [`EngineOutcome`] để ghi DB + gửi tin.

use std::collections::HashMap;

use bean_types::config::{AlertMetric, AlertOp, HardwareAlertRule};
use chrono::{DateTime, Utc};

use crate::series::{HistoryMetric, metric_value};
use crate::types::HwSnapshot;

/// Cooldown giữa hai lần báo cùng rule (đã duyệt: 30 phút).
pub const COOLDOWN_SECONDS: i64 = 30 * 60;

/// Hysteresis mặc định cho metric dạng phần trăm (điểm %).
const HYSTERESIS_PERCENT: f64 = 5.0;

/// Hysteresis cho metric nhiệt độ (°C).
const HYSTERESIS_TEMP: f64 = 2.0;

/// Trạng thái một rule.
#[derive(Debug, Clone, PartialEq)]
enum Phase {
    /// Bình thường.
    Ok,
    /// Đang vượt ngưỡng, chờ đủ `for_seconds`.
    Pending {
        /// Thời điểm vượt ngưỡng lần đầu liên tiếp.
        since: DateTime<Utc>,
    },
    /// Đã báo.
    Firing,
}

/// Trạng thái nội bộ của một rule.
#[derive(Debug, Clone, PartialEq)]
struct RuleState {
    phase: Phase,
    /// Có giá trị ở lần đo gần nhất không — để edge-trigger sự kiện data_lost.
    had_value: bool,
}

/// Sự kiện cảnh báo để ghi vào `hw_alert_events`.
#[derive(Debug, Clone, PartialEq)]
pub struct AlertEventRecord {
    /// `metric:scope:op`.
    pub rule_key: String,
    /// `firing` | `resolved` | `data_lost`.
    pub state: String,
    /// Giá trị đo được (`None` cho data_lost).
    pub value: Option<f64>,
    /// `low` | `medium` | `high`.
    pub severity: String,
    /// Nội dung tin (whitelist — đã redact).
    pub message: String,
    /// RFC3339 UTC.
    pub at: String,
}

impl AlertEventRecord {
    /// Sự kiện này đáng gửi thẳng kênh chính không (chỉ High).
    #[must_use]
    pub fn is_direct(&self) -> bool {
        self.severity == "high"
    }
}

/// Kết quả một lượt đánh giá.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EngineOutcome {
    /// Sự kiện cần ghi DB.
    pub events: Vec<AlertEventRecord>,
    /// Sự kiện cần gửi thẳng kênh chính (chỉ High; có thể gồm resolved).
    pub notifications: Vec<AlertEventRecord>,
}

/// Máy trạng thái cho cả bộ rule.
#[derive(Debug, Clone)]
pub struct Engine {
    rules: Vec<HardwareAlertRule>,
    states: HashMap<String, RuleState>,
    /// Lần gửi cuối của từng rule (để cooldown).
    last_notified: HashMap<String, DateTime<Utc>>,
    hostname: Option<String>,
}

impl Engine {
    /// Dựng máy từ cấu hình rule. Rule rỗng ⇒ mọi lượt đánh giá trả rỗng.
    #[must_use]
    pub fn new(rules: Vec<HardwareAlertRule>, hostname: Option<String>) -> Self {
        let states = rules
            .iter()
            .map(|rule| {
                (
                    rule.rule_key(),
                    RuleState {
                        phase: Phase::Ok,
                        had_value: false,
                    },
                )
            })
            .collect();
        Self {
            rules,
            states,
            last_notified: HashMap::new(),
            hostname,
        }
    }

    /// Số rule đang quản lý.
    #[must_use]
    pub fn rule_count(&self) -> usize {
        self.rules.len()
    }

    /// Rule nào đang firing (cho huy hiệu UI).
    #[must_use]
    pub fn firing_rule_keys(&self) -> Vec<String> {
        self.states
            .iter()
            .filter(|(_, state)| state.phase == Phase::Firing)
            .map(|(key, _)| key.clone())
            .collect()
    }

    /// Khôi phục trạng thái từ DB sau restart: rule có sự kiện `firing` cuối
    /// cùng quay lại trạng thái Firing **đã báo** (không báo lại ngay, D36) —
    /// sự kiện `data_lost` cuối ⇒ coi như chưa có dữ liệu.
    pub fn restore(&mut self, latest: HashMap<String, (String, DateTime<Utc>)>) {
        for rule in &self.rules {
            let key = rule.rule_key();
            let Some((state, at)) = latest.get(&key) else {
                continue;
            };
            let rule_state = self.states.entry(key.clone()).or_insert_with(|| RuleState {
                phase: Phase::Ok,
                had_value: true,
            });
            match state.as_str() {
                "firing" => {
                    rule_state.phase = Phase::Firing;
                    rule_state.had_value = true;
                    self.last_notified.insert(key, *at);
                }
                "data_lost" => {
                    rule_state.phase = Phase::Ok;
                    rule_state.had_value = false;
                }
                _ => {
                    rule_state.phase = Phase::Ok;
                    rule_state.had_value = true;
                }
            }
        }
    }

    /// Đánh giá cả bộ rule cho một snapshot.
    pub fn evaluate(&mut self, snap: &HwSnapshot, now: DateTime<Utc>) -> EngineOutcome {
        let mut outcome = EngineOutcome::default();
        // Tách state khỏi self để vòng lặp vừa đọc rule vừa sửa state (borrow
        // checker không cho mượn `&self.rules` và `&mut self` cùng lúc).
        let mut states = std::mem::take(&mut self.states);
        for rule in &self.rules {
            let metric = HistoryMetric::parse(rule.metric.as_str());
            let scope = rule_scope(rule);
            let value = metric.and_then(|metric| metric_value(snap, metric, scope.as_deref()));
            evaluate_rule(
                &mut states,
                &mut self.last_notified,
                self.hostname.as_deref(),
                rule,
                value,
                now,
                &mut outcome,
            );
        }
        self.states = states;
        outcome
    }
}

/// Đánh giá một rule trên state tách riêng (7 tham số — gọn nhất mà borrow checker chấp nhận).
fn evaluate_rule(
    states: &mut HashMap<String, RuleState>,
    last_notified: &mut HashMap<String, DateTime<Utc>>,
    hostname: Option<&str>,
    rule: &HardwareAlertRule,
    value: Option<f64>,
    now: DateTime<Utc>,
    outcome: &mut EngineOutcome,
) {
    let key = rule.rule_key();
    let Some(state) = states.get_mut(&key) else {
        return;
    };

    let Some(value) = value else {
        // Unavailable: không kích hoạt, không đưa firing về ok; ghi data_lost
        // mức low đúng một lần mỗi lần mất (edge-trigger).
        if state.had_value {
            state.had_value = false;
            let event = AlertEventRecord {
                rule_key: key,
                state: "data_lost".to_owned(),
                value: None,
                severity: "low".to_owned(),
                message: format!(
                    "{}: mất dữ liệu cảm biến cho {}.",
                    describe_host(hostname),
                    describe_metric(rule)
                ),
                at: crate::types::rfc3339(now),
            };
            outcome.events.push(event);
        }
        return;
    };
    state.had_value = true;

    let hysteresis = hysteresis_for(rule);
    let breached = match rule.op {
        AlertOp::Gt => value > rule.threshold,
        AlertOp::Lt => value < rule.threshold,
    };
    let cleared = match rule.op {
        AlertOp::Gt => value <= rule.threshold - hysteresis,
        AlertOp::Lt => value >= rule.threshold + hysteresis,
    };

    match state.phase.clone() {
        Phase::Ok => {
            if breached {
                state.phase = Phase::Pending { since: now };
            }
        }
        Phase::Pending { since } => {
            if cleared {
                state.phase = Phase::Ok;
            } else if breached
                && now.signed_duration_since(since).num_seconds() >= rule.for_seconds as i64
            {
                state.phase = Phase::Firing;
                let event = AlertEventRecord {
                    rule_key: key.clone(),
                    state: "firing".to_owned(),
                    value: Some(value),
                    severity: rule.severity.as_str().to_owned(),
                    message: describe_breach(hostname, rule, value, &since, now),
                    at: crate::types::rfc3339(now),
                };
                let send = match last_notified.get(&key) {
                    Some(last) => {
                        now.signed_duration_since(*last).num_seconds() >= COOLDOWN_SECONDS
                    }
                    None => true,
                };
                if send {
                    last_notified.insert(key, now);
                    if event.is_direct() {
                        outcome.notifications.push(event.clone());
                    }
                }
                outcome.events.push(event);
            }
            // Trong vùng hysteresis (không breach, chưa clear): giữ nguyên
            // Pending với `since` cũ — dao động không reset bộ đếm.
        }
        Phase::Firing => {
            if cleared {
                state.phase = Phase::Ok;
                let event = AlertEventRecord {
                    rule_key: key,
                    state: "resolved".to_owned(),
                    value: Some(value),
                    severity: rule.severity.as_str().to_owned(),
                    message: describe_recover(hostname, rule, value),
                    at: crate::types::rfc3339(now),
                };
                if event.is_direct() {
                    outcome.notifications.push(event.clone());
                }
                outcome.events.push(event);
            }
            // Đang firing: chỉ thoát khi value xuống dưới ngưỡng - hysteresis.
            // Vẫn breach hoặc trong vùng hysteresis ⇒ giữ firing.
        }
    }
}

/// Scope của rule theo metric (mount/service), đã validate ở cấu hình.
fn rule_scope(rule: &HardwareAlertRule) -> Option<String> {
    match rule.metric {
        AlertMetric::DiskUsedPct | AlertMetric::SmartHealth => Some(rule.mount.clone()),
        AlertMetric::ServiceDown => Some(rule.service.clone()),
        _ => None,
    }
}

/// Hysteresis theo dạng metric (5% / 2°C / 0 flag).
fn hysteresis_for(rule: &HardwareAlertRule) -> f64 {
    let Some(metric) = HistoryMetric::parse(rule.metric.as_str()) else {
        return 0.0;
    };
    if rule.metric == AlertMetric::CpuTemp || rule.metric == AlertMetric::GpuTemp {
        return HYSTERESIS_TEMP;
    }
    if metric.is_percent() {
        HYSTERESIS_PERCENT
    } else {
        0.0
    }
}

fn describe_host(hostname: Option<&str>) -> String {
    hostname.unwrap_or("máy").to_owned()
}

/// Mô tả metric + scope — chỉ dùng tên cấu hình, không thiết bị/serial.
fn describe_metric(rule: &HardwareAlertRule) -> String {
    let scope = rule_scope(rule);
    match rule.metric {
        AlertMetric::CpuTemp => "nhiệt độ CPU".to_owned(),
        AlertMetric::CpuLoad => "CPU đang dùng".to_owned(),
        AlertMetric::RamUsedPct => "RAM đang dùng".to_owned(),
        AlertMetric::SwapUsedPct => "swap đang dùng".to_owned(),
        AlertMetric::DiskUsedPct => format!("dung lượng đĩa mount {}", scope.unwrap_or_default()),
        AlertMetric::GpuTemp => "nhiệt độ GPU".to_owned(),
        AlertMetric::BatteryPct => "pin".to_owned(),
        AlertMetric::SmartHealth => format!("S.M.A.R.T. ổ của mount {}", scope.unwrap_or_default()),
        AlertMetric::ServiceDown => format!("dịch vụ {}", scope.unwrap_or_default()),
    }
}

fn unit_for(rule: &HardwareAlertRule) -> &'static str {
    match rule.metric {
        AlertMetric::CpuTemp | AlertMetric::GpuTemp => "°C",
        _ => "%",
    }
}

fn describe_breach(
    hostname: Option<&str>,
    rule: &HardwareAlertRule,
    value: f64,
    since: &DateTime<Utc>,
    now: DateTime<Utc>,
) -> String {
    let seconds = now.signed_duration_since(*since).num_seconds().max(0);
    format!(
        "{}: {} là {:.1}{}, vượt ngưỡng {} {:.1}{} trong {} giây.",
        describe_host(hostname),
        describe_metric(rule),
        value,
        unit_for(rule),
        rule.op.as_str(),
        rule.threshold,
        unit_for(rule),
        seconds
    )
}

fn describe_recover(hostname: Option<&str>, rule: &HardwareAlertRule, value: f64) -> String {
    format!(
        "{}: {} đã về {:.1}{} (ngưỡng {} {:.1}{}).",
        describe_host(hostname),
        describe_metric(rule),
        value,
        unit_for(rule),
        rule.op.as_str(),
        rule.threshold,
        unit_for(rule)
    )
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use bean_types::config::{AlertOp, AlertSeverity};
    use chrono::TimeZone;

    fn at(secs: u32) -> DateTime<Utc> {
        Utc.timestamp_opt(1_800_000_000 + i64::from(secs), 0)
            .single()
            .unwrap()
    }

    fn rule(
        metric: AlertMetric,
        op: AlertOp,
        threshold: f64,
        for_seconds: u64,
        severity: AlertSeverity,
    ) -> HardwareAlertRule {
        HardwareAlertRule {
            metric,
            op,
            threshold,
            for_seconds,
            severity,
            mount: "/".to_owned(),
            service: String::new(),
        }
    }

    fn snap_with(ram_pct: Option<f64>) -> HwSnapshot {
        use crate::types::{CpuStatus, MemoryStatus};
        HwSnapshot {
            taken_at: "t".to_owned(),
            hostname: Some("host1".to_owned()),
            memory: MemoryStatus {
                available: true,
                used_pct: ram_pct,
                ..MemoryStatus::default()
            },
            cpu: CpuStatus::default(),
            ..HwSnapshot::default()
        }
    }

    fn engine_one(rule: HardwareAlertRule) -> Engine {
        Engine::new(vec![rule], Some("host1".to_owned()))
    }

    #[test]
    fn breach_shorter_than_for_seconds_does_not_fire() {
        let mut engine = engine_one(rule(
            AlertMetric::RamUsedPct,
            AlertOp::Gt,
            90.0,
            300,
            AlertSeverity::High,
        ));
        let out = engine.evaluate(&snap_with(Some(95.0)), at(0));
        assert!(out.events.is_empty());
        let out = engine.evaluate(&snap_with(Some(95.0)), at(299));
        assert!(out.events.is_empty(), "299s < for_seconds=300");
    }

    #[test]
    fn breach_long_enough_fires_exactly_once() {
        let mut engine = engine_one(rule(
            AlertMetric::RamUsedPct,
            AlertOp::Gt,
            90.0,
            300,
            AlertSeverity::High,
        ));
        let _ = engine.evaluate(&snap_with(Some(95.0)), at(0));
        let out = engine.evaluate(&snap_with(Some(95.0)), at(300));
        assert_eq!(out.events.len(), 1);
        assert_eq!(out.events[0].state, "firing");
        assert_eq!(out.notifications.len(), 1, "high → gửi thẳng");
        // Giữ firing thêm nhiều mẫu: không báo thêm.
        let out = engine.evaluate(&snap_with(Some(96.0)), at(600));
        assert!(out.events.is_empty());
        assert!(out.notifications.is_empty());
    }

    #[test]
    fn oscillation_inside_hysteresis_does_not_refire() {
        let mut engine = engine_one(rule(
            AlertMetric::RamUsedPct,
            AlertOp::Gt,
            90.0,
            0,
            AlertSeverity::High,
        ));
        let _ = engine.evaluate(&snap_with(Some(95.0)), at(0));
        let out = engine.evaluate(&snap_with(Some(95.0)), at(1));
        assert_eq!(out.events.len(), 1, "for_seconds=0 ⇒ firing ngay");
        // Hạ về 87 (trong vùng 85..90): không clear, không firing lại.
        let out = engine.evaluate(&snap_with(Some(87.0)), at(2));
        assert!(out.events.is_empty());
        // Vượt lại: vẫn Firing → không báo lần hai.
        let out = engine.evaluate(&snap_with(Some(95.0)), at(3));
        assert!(out.events.is_empty());
    }

    #[test]
    fn cooldown_blocks_second_alert() {
        let mut engine = engine_one(rule(
            AlertMetric::RamUsedPct,
            AlertOp::Gt,
            90.0,
            0,
            AlertSeverity::High,
        ));
        let _ = engine.evaluate(&snap_with(Some(95.0)), at(0));
        let out = engine.evaluate(&snap_with(Some(95.0)), at(1));
        assert_eq!(out.notifications.len(), 1);
        // Phục hồi rồi vượt lại sau 10 phút (< cooldown 30 phút).
        let _ = engine.evaluate(&snap_with(Some(80.0)), at(2)); // clear
        let _ = engine.evaluate(&snap_with(Some(95.0)), at(3));
        let out = engine.evaluate(&snap_with(Some(95.0)), at(4));
        assert_eq!(out.events.len(), 1, "vẫn ghi sự kiện firing");
        assert!(out.notifications.is_empty(), "cooldown chặn tin thứ hai");
    }

    #[test]
    fn after_cooldown_allows_next_alert() {
        let mut engine = engine_one(rule(
            AlertMetric::RamUsedPct,
            AlertOp::Gt,
            90.0,
            0,
            AlertSeverity::High,
        ));
        let _ = engine.evaluate(&snap_with(Some(95.0)), at(0));
        let _ = engine.evaluate(&snap_with(Some(95.0)), at(1));
        let _ = engine.evaluate(&snap_with(Some(80.0)), at(2));
        let _ = engine.evaluate(&snap_with(Some(95.0)), at(3));
        // 40 phút sau lần báo đầu.
        let out = engine.evaluate(&snap_with(Some(95.0)), at(2401));
        assert_eq!(out.notifications.len(), 1, "hết cooldown ⇒ được báo lại");
    }

    #[test]
    fn recovery_sends_exactly_one_message() {
        let mut engine = engine_one(rule(
            AlertMetric::RamUsedPct,
            AlertOp::Gt,
            90.0,
            0,
            AlertSeverity::High,
        ));
        let _ = engine.evaluate(&snap_with(Some(95.0)), at(0));
        let out = engine.evaluate(&snap_with(Some(95.0)), at(1));
        assert_eq!(out.notifications.len(), 1);
        let out = engine.evaluate(&snap_with(Some(70.0)), at(2)); // < 90-5 → clear
        assert_eq!(out.events[0].state, "resolved");
        assert_eq!(out.notifications.len(), 1, "một tin phục hồi");
        // Hysteresis: 86 (trong vùng 85..90) không clear/sự kiện nào nữa.
        let out = engine.evaluate(&snap_with(Some(86.0)), at(3));
        assert!(out.events.is_empty());
    }

    #[test]
    fn low_and_medium_never_call_direct_channel() {
        for severity in [AlertSeverity::Low, AlertSeverity::Medium] {
            let mut engine = engine_one(rule(
                AlertMetric::RamUsedPct,
                AlertOp::Gt,
                90.0,
                0,
                severity,
            ));
            let _ = engine.evaluate(&snap_with(Some(95.0)), at(0));
            let out = engine.evaluate(&snap_with(Some(95.0)), at(1));
            assert!(out.notifications.is_empty(), "{severity:?} không gửi thẳng");
            assert_eq!(out.events.len(), 1, "nhưng sự kiện vẫn được ghi");
        }
    }

    #[test]
    fn unavailable_does_not_alert_or_reset_firing() {
        let mut engine = engine_one(rule(
            AlertMetric::RamUsedPct,
            AlertOp::Gt,
            90.0,
            0,
            AlertSeverity::High,
        ));
        // Lần đầu chưa có giá trị: không data_lost (chưa từng có dữ liệu).
        let out = engine.evaluate(&snap_with(None), at(0));
        assert!(out.events.is_empty());
        // Có dữ liệu, vượt ngưỡng → firing.
        let _ = engine.evaluate(&snap_with(Some(95.0)), at(1));
        let _ = engine.evaluate(&snap_with(Some(95.0)), at(2));
        // Mất dữ liệu: data_lost low, KHÔNG reset firing.
        let out = engine.evaluate(&snap_with(None), at(3));
        assert_eq!(out.events.len(), 1);
        assert_eq!(out.events[0].state, "data_lost");
        assert_eq!(out.events[0].severity, "low");
        // Giữ firing khi vẫn mất dữ liệu.
        let out = engine.evaluate(&snap_with(None), at(4));
        assert!(out.events.is_empty(), "mất liên tục không spam");
        // Dữ liệu trở lại, giá trị bình thường → resolved một tin.
        let out = engine.evaluate(&snap_with(Some(50.0)), at(5));
        assert_eq!(out.events[0].state, "resolved");
        assert_eq!(out.notifications.len(), 1);
        // Mất lần nữa (đã từng có dữ liệu) → data_lost lần hai.
        let out = engine.evaluate(&snap_with(None), at(6));
        assert_eq!(out.events[0].state, "data_lost");
    }

    #[test]
    fn messages_contain_no_serial_or_paths() {
        use crate::types::{DiskMount, DiskStatus, SmartDisk, SmartStatus};
        let mut snap = snap_with(None);
        snap.disks = DiskStatus {
            available: true,
            reason: None,
            mounts: vec![DiskMount {
                mount: "/".to_owned(),
                device: "sda1".to_owned(),
                used_pct: Some(99.0),
                ..DiskMount::default()
            }],
            smart: SmartStatus {
                available: true,
                disks: vec![SmartDisk {
                    device: "sda".to_owned(),
                    model: Some("WDC WD40EFRX-68N32N0".to_owned()),
                    serial_short: Some("ABCD".to_owned()),
                    passed: Some(false),
                }],
                ..SmartStatus::default()
            },
        };
        let mut engine = engine_one(rule(
            AlertMetric::DiskUsedPct,
            AlertOp::Gt,
            95.0,
            0,
            AlertSeverity::High,
        ));
        let _ = engine.evaluate(&snap, at(0));
        let out = engine.evaluate(&snap, at(1));
        let message = &out.events[0].message;
        assert!(message.contains("/"), "mount nằm trong whitelist");
        assert!(!message.contains("WDC"), "không model");
        assert!(!message.contains("ABCD"), "không serial");
        assert!(!message.contains("sda"), "không đường dẫn thiết bị");
    }

    #[test]
    fn restore_recovers_firing_without_renotification() {
        let mut engine = engine_one(rule(
            AlertMetric::RamUsedPct,
            AlertOp::Gt,
            90.0,
            0,
            AlertSeverity::High,
        ));
        let mut latest = HashMap::new();
        latest.insert(
            rule(
                AlertMetric::RamUsedPct,
                AlertOp::Gt,
                90.0,
                0,
                AlertSeverity::High,
            )
            .rule_key(),
            ("firing".to_owned(), at(100)),
        );
        engine.restore(latest);
        assert_eq!(engine.firing_rule_keys().len(), 1);
        // Vẫn vượt ngưỡng sau restart: KHÔNG báo lại.
        let out = engine.evaluate(&snap_with(Some(95.0)), at(200));
        assert!(out.events.is_empty());
        assert!(out.notifications.is_empty());
        // Hạ xuống: resolved một tin.
        let out = engine.evaluate(&snap_with(Some(50.0)), at(201));
        assert_eq!(out.events[0].state, "resolved");
        assert_eq!(out.notifications.len(), 1);
    }

    #[test]
    fn empty_rules_produce_nothing_even_when_machine_is_on_fire() {
        let mut engine = Engine::new(Vec::new(), Some("host1".to_owned()));
        let out = engine.evaluate(&snap_with(Some(99.0)), at(0));
        assert!(out.events.is_empty());
        assert!(out.notifications.is_empty());
    }

    #[test]
    fn lt_rule_and_temp_hysteresis_work() {
        let mut engine = engine_one(rule(
            AlertMetric::CpuTemp,
            AlertOp::Lt,
            5.0,
            0,
            AlertSeverity::High,
        ));
        let mut snap = snap_with(None);
        snap.cpu.temp_c = Some(3.0);
        let _ = engine.evaluate(&snap, at(0));
        let out = engine.evaluate(&snap, at(1));
        assert_eq!(out.events[0].state, "firing");
        // 6.5 — trong vùng hysteresis 2°C (3..5 về phía dưới là clear ở >= 7).
        snap.cpu.temp_c = Some(6.5);
        let out = engine.evaluate(&snap, at(2));
        assert!(out.events.is_empty());
        snap.cpu.temp_c = Some(7.0);
        let out = engine.evaluate(&snap, at(3));
        assert_eq!(out.events[0].state, "resolved");
    }
}
