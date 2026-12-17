//! Test hàm thuần `compute_aging` — công nợ AR/AP (hardening M41, D38.9).
//!
//! Hàm thuần nên test trực tiếp không cần store: mọi nhánh bucket, lọc trạng
//! thái, quy đổi tỷ giá (đủ/thiếu) và thứ tự sắp xếp đều chặn ở đây — tool và
//! REST chỉ là lớp bọc của cùng hàm này.
#![allow(clippy::expect_used)]

use bean_finance::{
    BUCKET_D1_30, BUCKET_D31_60, BUCKET_D61_90, BUCKET_D90P, BUCKET_NO_DUE, BUCKET_NOT_DUE,
    SIDE_AP, SIDE_AR, compute_aging,
};
use bean_memory::{FinanceInvoice, FinanceInvoiceStatus};
use chrono::NaiveDate;

#[allow(clippy::too_many_arguments)]
fn invoice(
    id: i64,
    kind: &str,
    currency: &str,
    total: i64,
    due: &str,
    status: FinanceInvoiceStatus,
) -> FinanceInvoice {
    FinanceInvoice {
        id,
        kind: kind.to_string(),
        symbol: "GTAM".to_string(),
        number: format!("{id:04}"),
        partner_tax_id: "0123456789".to_string(),
        partner_name: format!("Đối tác {id}"),
        issue_date: "2026-11-01".to_string(),
        currency: currency.to_string(),
        net_minor: total,
        vat_rate_pct: 8,
        vat_minor: 0,
        total_minor: total,
        due_date: due.to_string(),
        status,
        description: String::new(),
        created_by: "test".to_string(),
        created_at: "2026-11-01T00:00:00Z".to_string(),
    }
}

/// Tỷ giá stub: USD = 26_000.0 → scale 10⁴ = 260_000_000; ngày nào cũng vậy.
fn fx_usd(currency: &str, _date: &str) -> Option<i64> {
    match currency {
        "USD" => Some(260_000_000),
        _ => None,
    }
}

fn as_of() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, 17).expect("ngày test hợp lệ")
}

#[test]
fn unpaid_sell_is_ar_overdue_in_bucket() {
    let inv = invoice(
        1,
        "sell",
        "VND",
        1_200_000,
        "2026-12-05",
        FinanceInvoiceStatus::Unpaid,
    );
    let report = compute_aging(&[inv], as_of(), &fx_usd);
    assert_eq!(report.items.len(), 1);
    let item = &report.items[0];
    assert_eq!(item.side, SIDE_AR);
    assert_eq!(item.bucket, BUCKET_D1_30);
    assert_eq!(item.days_overdue, Some(12));
    assert_eq!(item.total_base_minor, Some(1_200_000));
}

#[test]
fn paid_and_void_are_excluded() {
    let invoices = vec![
        invoice(
            1,
            "sell",
            "VND",
            1_000,
            "2026-12-05",
            FinanceInvoiceStatus::Paid,
        ),
        invoice(
            2,
            "sell",
            "VND",
            2_000,
            "2026-12-05",
            FinanceInvoiceStatus::Void,
        ),
        invoice(
            3,
            "sell",
            "VND",
            3_000,
            "2026-12-05",
            FinanceInvoiceStatus::Unpaid,
        ),
    ];
    let report = compute_aging(&invoices, as_of(), &fx_usd);
    assert_eq!(report.items.len(), 1);
    assert_eq!(report.items[0].invoice_id, 3);
}

#[test]
fn buy_invoice_is_ap() {
    let inv = invoice(
        1,
        "buy",
        "VND",
        500_000,
        "2026-12-01",
        FinanceInvoiceStatus::Unpaid,
    );
    let report = compute_aging(&[inv], as_of(), &fx_usd);
    assert_eq!(report.items[0].side, SIDE_AP);
}

#[test]
fn buckets_by_overdue_days() {
    let invoices = vec![
        invoice(
            1,
            "sell",
            "VND",
            1,
            "2026-12-16",
            FinanceInvoiceStatus::Unpaid,
        ), // 1 ngày quá hạn
        invoice(
            2,
            "sell",
            "VND",
            2,
            "2026-11-17",
            FinanceInvoiceStatus::Unpaid,
        ), // 30 ngày
        invoice(
            3,
            "sell",
            "VND",
            3,
            "2026-10-18",
            FinanceInvoiceStatus::Unpaid,
        ), // 60 ngày
        invoice(
            4,
            "sell",
            "VND",
            4,
            "2026-09-18",
            FinanceInvoiceStatus::Unpaid,
        ), // 90 ngày
        invoice(
            5,
            "sell",
            "VND",
            5,
            "2026-09-17",
            FinanceInvoiceStatus::Unpaid,
        ), // 91 ngày
        invoice(
            6,
            "sell",
            "VND",
            6,
            "2026-12-20",
            FinanceInvoiceStatus::Unpaid,
        ), // chưa đến hạn
        invoice(7, "sell", "VND", 7, "", FinanceInvoiceStatus::Unpaid), // không có hạn
    ];
    let report = compute_aging(&invoices, as_of(), &fx_usd);
    let bucket_of = |id: i64| {
        report
            .items
            .iter()
            .find(|i| i.invoice_id == id)
            .map(|i| i.bucket)
            .expect("item phải tồn tại")
    };
    assert_eq!(bucket_of(1), BUCKET_D1_30);
    assert_eq!(bucket_of(2), BUCKET_D1_30);
    assert_eq!(bucket_of(3), BUCKET_D31_60);
    assert_eq!(bucket_of(4), BUCKET_D61_90);
    assert_eq!(bucket_of(5), BUCKET_D90P);
    assert_eq!(bucket_of(6), BUCKET_NOT_DUE);
    assert_eq!(bucket_of(7), BUCKET_NO_DUE);
    // Chưa đến hạn và không hạn: không có số ngày quá hạn.
    let item6 = report
        .items
        .iter()
        .find(|i| i.invoice_id == 6)
        .expect("tồn tại");
    assert_eq!(item6.days_overdue, None);
}

#[test]
fn due_today_is_not_due() {
    let inv = invoice(
        1,
        "sell",
        "VND",
        1,
        "2026-12-17",
        FinanceInvoiceStatus::Unpaid,
    );
    let report = compute_aging(&[inv], as_of(), &fx_usd);
    assert_eq!(report.items[0].bucket, BUCKET_NOT_DUE);
    assert_eq!(report.items[0].days_overdue, None);
}

#[test]
fn usd_converted_with_issue_date_rate() {
    // 500 USD-cent = 5 USD; tỷ giá 26_000 → 130_000 VND.
    let inv = invoice(
        1,
        "sell",
        "USD",
        500,
        "2026-12-01",
        FinanceInvoiceStatus::Unpaid,
    );
    let report = compute_aging(&[inv], as_of(), &fx_usd);
    assert_eq!(report.items[0].total_base_minor, Some(130_000));
    let totals = &report.totals;
    assert_eq!(totals.len(), 1);
    assert_eq!(totals[0].currency, "USD");
    assert_eq!(totals[0].total_minor, 500);
    assert_eq!(totals[0].total_base_minor, 130_000);
}

#[test]
fn missing_fx_is_reported_not_fabricated() {
    // EUR không có tỷ giá trong stub — phải rơi vào missing_fx, tổng quy đổi
    // không bao gồm, không bịa tỷ giá.
    let invoices = vec![
        invoice(
            1,
            "sell",
            "EUR",
            100,
            "2026-12-01",
            FinanceInvoiceStatus::Unpaid,
        ),
        invoice(
            2,
            "sell",
            "VND",
            200,
            "2026-12-01",
            FinanceInvoiceStatus::Unpaid,
        ),
    ];
    let report = compute_aging(&invoices, as_of(), &fx_usd);
    assert_eq!(report.missing_fx.len(), 1);
    assert!(report.missing_fx[0].contains("GTAM/0001"));
    let item1 = report
        .items
        .iter()
        .find(|i| i.invoice_id == 1)
        .expect("tồn tại");
    assert_eq!(item1.total_base_minor, None);
    // Tổng chỉ còn VND.
    assert_eq!(report.totals.len(), 1);
    assert_eq!(report.totals[0].currency, "VND");
}

#[test]
fn totals_group_by_side_and_currency() {
    let invoices = vec![
        invoice(
            1,
            "sell",
            "VND",
            1_000,
            "2026-12-01",
            FinanceInvoiceStatus::Unpaid,
        ),
        invoice(
            2,
            "sell",
            "VND",
            2_000,
            "2026-12-02",
            FinanceInvoiceStatus::Unpaid,
        ),
        invoice(
            3,
            "buy",
            "VND",
            500,
            "2026-12-03",
            FinanceInvoiceStatus::Unpaid,
        ),
    ];
    let report = compute_aging(&invoices, as_of(), &fx_usd);
    assert_eq!(report.totals.len(), 2);
    let ar = report
        .totals
        .iter()
        .find(|t| t.side == SIDE_AR)
        .expect("AR");
    assert_eq!(ar.count, 2);
    assert_eq!(ar.total_minor, 3_000);
    let ap = report
        .totals
        .iter()
        .find(|t| t.side == SIDE_AP)
        .expect("AP");
    assert_eq!(ap.total_minor, 500);
}

#[test]
fn oldest_due_first_no_due_last() {
    let invoices = vec![
        invoice(3, "sell", "VND", 3, "", FinanceInvoiceStatus::Unpaid),
        invoice(
            2,
            "sell",
            "VND",
            2,
            "2026-12-10",
            FinanceInvoiceStatus::Unpaid,
        ),
        invoice(
            1,
            "sell",
            "VND",
            1,
            "2026-12-05",
            FinanceInvoiceStatus::Unpaid,
        ),
    ];
    let report = compute_aging(&invoices, as_of(), &fx_usd);
    let ids: Vec<i64> = report.items.iter().map(|i| i.invoice_id).collect();
    assert_eq!(ids, vec![1, 2, 3]);
}

#[test]
fn no_unpaid_means_empty_report() {
    let inv = invoice(
        1,
        "sell",
        "VND",
        1,
        "2026-12-01",
        FinanceInvoiceStatus::Paid,
    );
    let report = compute_aging(&[inv], as_of(), &fx_usd);
    assert!(report.items.is_empty());
    assert!(report.totals.is_empty());
    assert_eq!(report.as_of, "2026-12-17");
}
