//! Tool `legal_deadlines` — tính hạn kê khai/nộp thuế Việt Nam (M42).
//!
//! # Bất biến
//!
//! * **`Safe` + tag `legal-read`** — tính toán thuần trên lịch, không đụng
//!   store, không mạng. Rủi ro duy nhất là *dẫn model sai hạn*, xử lý bằng:
//!   mọi hạn ghi kèm căn cứ pháp lý và tính từ tham số `as_of` tường minh
//!   (mặc định hôm nay) — chạy lại luôn ra cùng kết quả (D39.2).
//! * **Không lưu DB** — đây là nghiệp vụ đọc điểm trong thời gian; ngày trong
//!   quá khứ (hạn đã trôi) không xuất hiện, danh sách luôn là hạn sắp tới.
//! * Bean **không kê khai thay** và không tư vấn pháp lý ràng buộc — output
//!   luôn nhắc người dùng tự nộp/kiểm tra với cơ quan thuế.

use std::borrow::Cow;
use std::sync::Arc;

use bean_tools::{Tool, ToolAccess, ToolCtx, ToolError, ToolSpec};
use bean_types::Risk;
use bean_types::config::LEGAL_READ_TAG;
use chrono::{Datelike, Duration, NaiveDate};
use schemars::JsonSchema;
use serde::Deserialize;

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LegalDeadlinesParams {
    /// Ngày mốc `YYYY-MM-DD` để tính hạn (mặc định: hôm nay). Dùng khi cần
    /// xem hạn cho một mốc khác, ví dụ kế hoạch cho tháng sau.
    #[serde(default)]
    pub as_of: String,
}

/// Dựng tool `legal_deadlines`.
#[must_use]
pub fn legal_deadlines() -> Arc<dyn Tool> {
    Arc::new(LegalDeadlinesTool {
        spec: ToolSpec::new(
            "legal_deadlines",
            "Liệt kê HẠN kê khai/nộp thuế Việt Nam sắp tới tính từ một ngày mốc: VAT theo tháng \
             (ngày 20 tháng kế tiếp), BHXH (ngày cuối tháng), TNDN tạm tính (30 ngày sau kết \
             thúc quý), quyết toán TNDN + báo cáo tài chính (31/3 năm sau), quyết toán TNCN \
             tổ chức (30/4 năm sau), lệ phí môn bài (30/1). Mỗi hạn kèm căn cứ pháp lý. Bean \
             chỉ liệt kê hạn — không kê khai thay người dùng.",
            serde_json::json!({
                "type": "object",
                "properties": {
                    "as_of": {
                        "type": "string",
                        "description": "Ngày mốc YYYY-MM-DD. Bỏ trống = hôm nay."
                    }
                },
                "required": [],
                "additionalProperties": false
            }),
        ),
    })
}

struct LegalDeadlinesTool {
    spec: ToolSpec,
}

/// Một nghĩa vụ đã tính xong hạn — dùng chung bởi tool `legal_deadlines` và
/// REST `GET /api/legal/deadlines` (một nguồn chân lý, D39.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LegalDeadline {
    /// Tên nghĩa vụ, ví dụ "Kê khai và nộp thuế GTGT theo tháng".
    pub name: &'static str,
    /// Kỳ áp dụng, ví dụ `2026-12` / `quý 4 năm 2026` / `năm tài chính 2025`.
    pub period: String,
    /// Hạn cuối `YYYY-MM-DD`.
    pub due_date: String,
    /// Căn cứ pháp lý.
    pub legal_basis: &'static str,
}

/// Danh sách hạn kê khai/nộp thuế SẮP TỚI tính từ `as_of` — thuần lịch, không
/// đụng store; chạy lại luôn ra cùng kết quả (D39.2). Hạn đã trôi không xuất
/// hiện.
#[must_use]
pub fn deadlines_for(as_of: NaiveDate) -> Vec<LegalDeadline> {
    LegalDeadlinesTool::obligations_for(as_of)
        .into_iter()
        .map(|o| LegalDeadline {
            name: o.name,
            period: o.period,
            due_date: o.due_date,
            legal_basis: o.legal_basis,
        })
        .collect()
}

/// `(year, month)` dịch chuyển `k` tháng (tháng 1..=12, `k` âm được).
fn shift_month(year: i32, month: u32, k: i32) -> (i32, u32) {
    let zero_based = i32::try_from(month).unwrap_or(0) - 1 + k;
    let year = year + zero_based.div_euclid(12);
    let month = zero_based.rem_euclid(12);
    (year, u32::try_from(month).unwrap_or(0) + 1)
}

/// Ngày 1 của tháng `(year, month)`.
fn first_of(year: i32, month: u32) -> Option<NaiveDate> {
    NaiveDate::from_ymd_opt(year, month, 1)
}

/// Ngày cuối cùng của tháng `(year, month)` — `pred_opt` của ngày 1 tháng sau.
fn last_of(year: i32, month: u32) -> Option<NaiveDate> {
    let (ny, nm) = shift_month(year, month, 1);
    first_of(ny, nm).and_then(|first| first.pred_opt())
}

/// Ngày `day` của tháng `(year, month)`.
fn day_of(year: i32, month: u32, day: u32) -> Option<NaiveDate> {
    NaiveDate::from_ymd_opt(year, month, day)
}

/// Kỳ `YYYY-MM` của tháng `(year, month)`.
fn period_of(year: i32, month: u32) -> String {
    format!("{year}-{month:02}")
}

/// Hạn tạm tính TNDN của quý `q` (0..3) năm `year`: 30 ngày kể từ ngày kết
/// thúc quý (Đ.8 NĐ 91/2022/NĐ-CP).
fn quarter_deadline(year: i32, q: u32) -> Option<NaiveDate> {
    let end_month = 3 * q + 3;
    last_of(year, end_month).and_then(|end| end.checked_add_signed(Duration::days(30)))
}

/// Nghĩa vụ quyết toán năm tài chính `fy` (kỳ dương lịch) — hạn rơi vào năm
/// sau: nếu hạn của năm nay chưa trôi qua tính từ `as_of` thì đây là hạn cho
/// tài chính năm trước, không thì hạn cho năm nay.
fn annual_period(as_of: NaiveDate, year: i32, month: u32, day: u32) -> Option<(i32, NaiveDate)> {
    let due_this_year = day_of(year, month, day)?;
    if as_of <= due_this_year {
        Some((year - 1, due_this_year))
    } else {
        Some((year, day_of(year + 1, month, day)?))
    }
}

impl LegalDeadlinesTool {
    /// Danh sách hạn SẮP TỚI (mỗi nghĩa vụ đúng một dòng, hạn gần nhất chưa
    /// trôi qua tính từ `as_of`) — thuần lịch, không đụng dữ liệu.
    fn obligations_for(as_of: NaiveDate) -> Vec<LegalDeadline> {
        let (y, m, d) = (as_of.year(), as_of.month(), as_of.day());
        let mut out = Vec::new();

        // VAT kê khai theo tháng: hạn 20 của tháng kế tiếp tháng phát sinh.
        let (vat_due_y, vat_due_m) = if d <= 20 {
            (y, m)
        } else {
            shift_month(y, m, 1)
        };
        if let Some(due) = day_of(vat_due_y, vat_due_m, 20) {
            let (py, pm) = shift_month(due.year(), due.month(), -1);
            out.push(LegalDeadline {
                name: "Kê khai và nộp thuế GTGT theo tháng",
                period: period_of(py, pm),
                due_date: due.to_string(),
                legal_basis: "Đ.44 Luật Quản lý thuế 38/2019/QH14; NĐ 126/2020/NĐ-CP",
            });
        }

        // BHXH bắt buộc: nộp chậm nhất ngày cuối cùng của tháng.
        if let Some(due) = last_of(y, m) {
            out.push(LegalDeadline {
                name: "Nộp BHXH, y tế, thất nghiệp bắt buộc",
                period: period_of(y, m),
                due_date: due.to_string(),
                legal_basis: "Đ.7 NĐ 595/2018/NĐ-CP (Luật BHXH 58/2014/QH13)",
            });
        }

        // TNDN tạm tính theo quý: giữa ranh giới quý, hạn của quý TRƯỚC (trong
        // 30 ngày đầu quý kế) vẫn là hạn gần nhất chưa trôi — chọn hạn nhỏ
        // nhất chưa trôi trong {quý trước, quý hiện}; cả hai trôi thì quý sau.
        let quarter = (m - 1) / 3;
        let (prev_y, prev_q) = if quarter == 0 {
            (y - 1, 3u32)
        } else {
            (y, quarter - 1)
        };
        let candidates = [(prev_y, prev_q), (y, quarter)];
        // Kỳ tạm tính là quý được tạm tính (kỳ KẾT THÚC trước hạn 30 ngày),
        // không phải quý chứa ngày hạn — 30/1 là tạm tính quý 4 năm trước.
        let chosen = candidates
            .into_iter()
            .find_map(|(cy, cq)| {
                quarter_deadline(cy, cq)
                    .filter(|due| *due >= as_of)
                    .map(|due| (cy, cq, due))
            })
            .or_else(|| {
                let (ny, nq) = if quarter == 3 {
                    (y + 1, 0)
                } else {
                    (y, quarter + 1)
                };
                quarter_deadline(ny, nq).map(|due| (ny, nq, due))
            });
        if let Some((qy, cq, due)) = chosen {
            out.push(LegalDeadline {
                name: "Tạm tính thuế TNDN theo quý",
                period: format!("quý {} năm {qy}", cq + 1),
                due_date: due.to_string(),
                legal_basis: "Đ.8 NĐ 91/2022/NĐ-CP (sửa TT80/2021)",
            });
        }

        // Quyết toán TNDN + BCTC năm tài chính: 31/3 năm sau.
        for (name, basis, month, day) in [
            (
                "Quyết toán thuế TNDN (tờ khai + nộp thuế)",
                "Đ.11 NĐ 91/2022/NĐ-CP; Đ.44 Luật Quản lý thuế 38/2019/QH14",
                3u32,
                31u32,
            ),
            (
                "Nộp báo cáo tài chính năm",
                "Đ.11 NĐ 91/2022/NĐ-CP (sửa TT80/2021); Luật Kế toán 88/2015/QH13",
                3,
                31,
            ),
        ] {
            if let Some((fy, due)) = annual_period(as_of, y, month, day) {
                out.push(LegalDeadline {
                    name,
                    period: format!("năm tài chính {fy}"),
                    due_date: due.to_string(),
                    legal_basis: basis,
                });
            }
        }

        // Quyết toán TNCN của tổ chức khấu trừ: 30/4 năm sau (tháng thứ 4 kể
        // từ ngày kết thúc năm dương lịch).
        if let Some((fy, due)) = annual_period(as_of, y, 4, 30) {
            out.push(LegalDeadline {
                name: "Quyết toán thuế TNCN của tổ chức khấu trừ",
                period: format!("năm tài chính {fy}"),
                due_date: due.to_string(),
                legal_basis: "Đ.11 NĐ 91/2022/NĐ-CP (sửa TT80/2021)",
            });
        }

        // Lệ phí môn bài: nộp chậm nhất 30/1 hằng năm.
        if let Some(due) = annual_period(as_of, y, 1, 30) {
            out.push(LegalDeadline {
                name: "Nộp lệ phí môn bài",
                period: format!("năm {}", due.0 + 1),
                due_date: due.1.to_string(),
                legal_basis: "Đ.4 NĐ 139/2016/NĐ-CP (sửa bởi NĐ 22/2020/NĐ-CP)",
            });
        }

        out.sort_by(|a, b| a.due_date.cmp(&b.due_date));
        out
    }
}

#[async_trait::async_trait]
impl Tool for LegalDeadlinesTool {
    fn spec(&self) -> ToolSpec {
        self.spec.clone()
    }

    fn risk(&self, _args: &serde_json::Value) -> Risk {
        Risk::Safe
    }

    /// (M42) Chỉ role giữ tag `legal-read` mới thấy/gọi tool này.
    fn access(&self) -> ToolAccess<'_> {
        ToolAccess {
            required_tags: Cow::Borrowed(&[LEGAL_READ_TAG]),
            ..ToolAccess::default()
        }
    }

    /// Lịch thuần — không phải nội dung từ nguồn bên ngoài.
    fn marks_untrusted(&self) -> bool {
        false
    }

    async fn call(&self, ctx: &ToolCtx, args: serde_json::Value) -> Result<String, ToolError> {
        let params: LegalDeadlinesParams =
            bean_tools::typed::deserialize_params(args, &self.spec.parameters)
                .map_err(|err| ToolError::InvalidArgs(err.to_string()))?;
        let as_of = if params.as_of.trim().is_empty() {
            // (M47) "Hôm nay" là ngày của người dùng theo múi giờ cấu hình.
            bean_types::time::today_date_in(&ctx.timezone)
        } else {
            NaiveDate::parse_from_str(params.as_of.trim(), "%Y-%m-%d").map_err(|_| {
                ToolError::InvalidArgs(format!(
                    "as_of không hợp lệ: `{}` (cần định dạng YYYY-MM-DD)",
                    params.as_of
                ))
            })?
        };
        let obligations = Self::obligations_for(as_of);
        if obligations.is_empty() {
            return Ok(format!(
                "Tính từ {as_of} không có hạn kê khai/nộp thuế nào sắp tới (danh sách chỉ chứa \
                 hạn chưa trôi qua)."
            ));
        }
        let mut out = format!(
            "Hạn kê khai/nộp thuế sắp tới tính từ ngày {as_of} (tham khảo — Bean không kê khai \
             thay, người dùng chịu trách nhiệm nộp đúng hạn với cơ quan thuế):"
        );
        for obligation in &obligations {
            let days_left = NaiveDate::parse_from_str(&obligation.due_date, "%Y-%m-%d")
                .ok()
                .map_or_else(|| "?".into(), |due| (due - as_of).num_days().to_string());
            out.push_str(&format!(
                "\n- {} — kỳ {}: hạn {}, còn {} ngày. Căn cứ: {}",
                obligation.name,
                obligation.period,
                obligation.due_date,
                days_left,
                obligation.legal_basis
            ));
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
    use super::*;
    use bean_security::CapWorkspace;
    use std::sync::atomic::AtomicBool;
    use tokio_util::sync::CancellationToken;

    /// (M47) Khi `as_of` bỏ trống, "hôm nay" phải là ngày của người dùng theo
    /// múi giờ trong `ToolCtx`, không phải ngày UTC. Dùng Kiritimati (UTC+14):
    /// phần lớn ngày UTC, ngày ở đây trước UTC một ngày — tool hardcode UTC sẽ lộ.
    #[tokio::test]
    async fn empty_as_of_uses_ctx_timezone_not_utc() {
        let dir = tempfile::tempdir().unwrap();
        let ws = Arc::new(CapWorkspace::open(dir.path().to_path_buf()).unwrap());
        let ctx = ToolCtx::for_project(
            ws,
            bean_types::SessionId::new(1),
            CancellationToken::new(),
            Arc::new(AtomicBool::new(false)),
        )
        .with_timezone("Pacific/Kiritimati");
        let tool = legal_deadlines();
        let out = tool
            .call(&ctx, serde_json::json!({"as_of": ""}))
            .await
            .unwrap();
        // Chấp nhận cả ngày tính trước lẫn sau lệnh gọi — đề phòng UTC vừa lật ngày
        // giữa hai điểm lấy mốc; ngoài khoảnh khắc đó, hardcode UTC sẽ fail.
        let before = bean_types::time::today_date_in("Pacific/Kiritimati").to_string();
        let after = bean_types::time::today_date_in("Pacific/Kiritimati").to_string();
        assert!(
            out.contains(&before) || out.contains(&after),
            "output phải chứa ngày theo múi giờ ctx ({before}): {out}"
        );
    }

    fn due_dates(as_of: &str) -> Vec<String> {
        LegalDeadlinesTool::obligations_for(NaiveDate::parse_from_str(as_of, "%Y-%m-%d").unwrap())
            .into_iter()
            .map(|o| format!("{}|{}", o.due_date, o.period))
            .collect()
    }

    #[test]
    fn mid_quarter_shows_upcoming_deadlines_sorted() {
        let rows = due_dates("2026-12-17");
        // Ngày 17/12: hạn VAT kế tiếp là 20/12 (kỳ tháng 11); BHXH cuối
        // 12/2026; TNDN tạm tính quý 4 hạn 30/1/2027; QT TNDN + BCTC FY2026
        // hạn 31/3/2027; TNCN FY2026 hạn 30/4/2027; môn bài năm 2027 hạn
        // 30/1/2027.
        assert_eq!(rows.len(), 7);
        assert!(rows.contains(&"2026-12-20|2026-11".into()));
        assert!(rows.contains(&"2026-12-31|2026-12".into()));
        assert!(rows.contains(&"2027-01-30|quý 4 năm 2026".into()));
        assert!(rows.contains(&"2027-01-30|năm 2027".into()));
        assert!(rows.contains(&"2027-03-31|năm tài chính 2026".into()));
        assert!(rows.contains(&"2027-04-30|năm tài chính 2026".into()));
        // Sắp xếp theo hạn tăng dần.
        let dates: Vec<&str> = rows.iter().map(|r| r.split('|').next().unwrap()).collect();
        let mut sorted = dates.clone();
        sorted.sort_unstable();
        assert_eq!(dates, sorted);
    }

    #[test]
    fn quarter_boundary_prefers_previous_quarter_deadline() {
        // 1/1: hạn tạm tính gần nhất là quý 4 năm trước (30/1), không phải quý 1.
        let rows = due_dates("2026-01-01");
        assert!(rows.contains(&"2026-01-30|quý 4 năm 2025".into()));
    }

    #[test]
    fn first_days_of_month_vat_targets_previous_month() {
        let rows = due_dates("2026-01-05");
        assert!(rows.contains(&"2026-01-20|2025-12".into()));
    }

    #[test]
    fn after_annual_deadline_rolls_to_next_fiscal_year() {
        // Sau 31/3/2026, quyết toán TNDN quay sang FY2026 hạn 31/3/2027.
        let rows = due_dates("2026-04-01");
        assert!(rows.contains(&"2027-03-31|năm tài chính 2026".into()));
        assert!(!rows.contains(&"2026-03-31|năm tài chính 2025".into()));
    }

    #[test]
    fn year_end_boundary_for_monthly_fee() {
        // Sau 30/1, lệ phí môn bài là hạn 30/1 năm kế.
        let rows = due_dates("2026-02-01");
        assert!(rows.contains(&"2027-01-30|năm 2027".into()));
    }
}
