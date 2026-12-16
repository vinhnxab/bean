//! Trạng thái dịch vụ qua `systemctl` — argv cố định, **chỉ đọc state**
//! (không start/stop/restart ở đây; điều khiển dịch vụ là việc của tool/domain
//! khác, module này không có đường ghi).
//!
//! Đã kiểm chứng thực tế (2026-12-16) trên máy production:
//! * `systemctl is-active unit-không-tồn-tại` vẫn in `inactive` (không bao giờ
//!   `not-found`) — nên để phân biệt "unit chưa cài" với "unit thật sự dừng",
//!   phải hỏi `systemctl cat <unit>` (exit 0 + có nội dung = unit có thật).
//! * bean-streamer là user service; PostgreSQL là system service — hỏi cả hai
//!   tầng, tầng nào `active` thì lấy.
//!
//! Unit không tồn tại ở cả hai tầng ⇒ unavailable (`active = None`), không dọa
//! "service down" cho dịch vụ chưa cài.

use tokio_util::sync::CancellationToken;

use crate::external::{self, FAST_TIMEOUT, ProcOutcome};
use crate::types::{ServiceState, ServicesStatus, sanitize_ident};

/// Dịch vụ được theo dõi: (tên ngắn, unit).
pub const TRACKED: [(&str, &str); 3] = [
    ("postgresql", "postgresql.service"),
    ("bean", "bean.service"),
    ("bean-streamer", "bean-streamer.service"),
];

/// Đo trạng thái cả bộ dịch vụ.
pub async fn collect(cancel: &CancellationToken) -> ServicesStatus {
    let mut services = Vec::new();
    let mut binary_present = false;
    for (name, unit) in TRACKED {
        let probe = probe_unit(unit, cancel).await;
        binary_present |= probe.binary_present;
        services.push(ServiceState {
            name: name.to_owned(),
            unit: unit.to_owned(),
            state: probe.state,
            active: probe.active,
        });
    }
    if binary_present {
        services.sort_by(|a, b| a.name.cmp(&b.name));
        ServicesStatus {
            available: true,
            reason: None,
            services,
        }
    } else {
        ServicesStatus {
            available: false,
            reason: Some("systemctl không có trên máy".to_owned()),
            services: Vec::new(),
        }
    }
}

/// Kết quả thăm dò một unit.
struct UnitProbe {
    /// `systemctl` binary có chạy được không (ít nhất một lệnh không ENOENT).
    binary_present: bool,
    /// Chuỗi `is-active` trả về; `None` khi unit không tồn tại.
    state: Option<String>,
    /// `Some(true)` = active; `Some(false)` = có unit nhưng không active;
    /// `None` = unit không tồn tại (unavailable).
    active: Option<bool>,
}

/// Hỏi tồn tại + state của một unit ở cả hai tầng (`--user` trước, system sau).
async fn probe_unit(unit: &str, cancel: &CancellationToken) -> UnitProbe {
    let user_cat =
        external::run_argv(&["systemctl", "--user", "cat", unit], FAST_TIMEOUT, cancel).await;
    let sys_cat = external::run_argv(&["systemctl", "cat", unit], FAST_TIMEOUT, cancel).await;
    let binary_present = !user_cat.missing || !sys_cat.missing;
    let user_exists = unit_file_present(&user_cat);
    let system_exists = unit_file_present(&sys_cat);
    if !user_exists && !system_exists {
        // Unit chưa cài ở bất kỳ đâu ⇒ unavailable, không phải "down".
        return UnitProbe {
            binary_present,
            state: None,
            active: None,
        };
    }

    let mut last_state = String::new();
    if user_exists {
        let outcome = external::run_argv(
            &["systemctl", "--user", "is-active", unit],
            FAST_TIMEOUT,
            cancel,
        )
        .await;
        let state = first_line(&outcome);
        if state == "active" {
            return UnitProbe {
                binary_present,
                state: Some(state),
                active: Some(true),
            };
        }
        if !state.is_empty() {
            last_state = state;
        }
    }
    if system_exists {
        let outcome =
            external::run_argv(&["systemctl", "is-active", unit], FAST_TIMEOUT, cancel).await;
        let state = first_line(&outcome);
        if state == "active" {
            return UnitProbe {
                binary_present,
                state: Some(state),
                active: Some(true),
            };
        }
        if !state.is_empty() {
            last_state = state;
        }
    }
    UnitProbe {
        binary_present,
        state: (!last_state.is_empty()).then_some(last_state),
        active: Some(false),
    }
}

/// `systemctl cat` thành công và có nội dung ⇒ unit file có thật.
fn unit_file_present(outcome: &ProcOutcome) -> bool {
    outcome.status_ok && !outcome.stdout.trim().is_empty()
}

/// Dòng đầu của stdout, chữ thường, đã sanitize.
fn first_line(outcome: &ProcOutcome) -> String {
    sanitize_ident(outcome.stdout.lines().next().unwrap_or_default().trim(), 24)
        .to_ascii_lowercase()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    #[test]
    fn tracked_units_are_fixed_and_readonly() {
        assert_eq!(TRACKED.len(), 3);
        assert!(TRACKED.iter().all(|(name, unit)| unit.starts_with(name)));
        // Các lệnh dùng trong module: cat + is-active — cả hai chỉ đọc.
    }

    #[test]
    fn unit_file_present_requires_exit_zero_and_content() {
        let found = ProcOutcome {
            status_ok: true,
            stdout: "[Unit]\nDescription=bean\n".to_owned(),
            timed_out: false,
            missing: false,
            cancelled: false,
        };
        let not_found = ProcOutcome {
            status_ok: false,
            stdout: "No files found for x.service.\n".to_owned(),
            timed_out: false,
            missing: false,
            cancelled: false,
        };
        assert!(unit_file_present(&found));
        assert!(!unit_file_present(&not_found));
    }

    #[test]
    fn first_line_is_lowercased_and_sanitized() {
        let outcome = ProcOutcome {
            status_ok: true,
            stdout: "Active\n".to_owned(),
            timed_out: false,
            missing: false,
            cancelled: false,
        };
        assert_eq!(first_line(&outcome), "active");
    }

    #[tokio::test]
    async fn collect_on_linux_lists_consistent_states() {
        let cancel = CancellationToken::new();
        let status = collect(&cancel).await;
        // Chỉ assert bất biến (máy test là Linux thật có/không systemctl):
        // available=false ⇒ lý do; ngược lại đủ 3 dịch vụ và state=None ⇔ active=None.
        if status.available {
            assert_eq!(status.services.len(), 3);
            for service in &status.services {
                assert_eq!(service.active.is_none(), service.state.is_none());
            }
        } else {
            assert!(status.reason.is_some());
        }
    }
}
