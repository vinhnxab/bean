#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

// M41: sổ kế toán — cùng ngữ nghĩa trên mọi cài đặt `Store` (K7).
//
// Bất biến canh ở đây:
// - Bút toán lệch Nợ/Có bị từ chối (D38.3).
// - Thiếu tỷ giá ngày chứng từ bị từ chối — fail-closed, không tự đoán (D38.2).
// - `amount_base_minor` lưu cứng: sửa tỷ giá sau này không đổi lịch sử (IAS 21).
// - posted không có đường xoá; duyệt là một lần; kỳ chốt chặn mọi ghi.
// - Hóa đơn: MST/mức thuế/tổng tiền/trùng chứng từ được kiểm ở store.

use bean_memory::traits::FinanceStore as _;
use bean_memory::{
    FinanceAccountKind, FinanceEntryStatus, FinanceInvoiceStatus, JournalSide, MemoryStore,
    NewFinanceAccount, NewFinanceInvoice, NewJournalEntry, NewJournalLine, PostgresStore, Store,
    StoreError,
};

/// Danh mục tối thiểu theo Thông tư 200 đủ để ghi bút toán mẫu.
async fn seed_accounts(store: &dyn Store) {
    let accounts = [
        ("111", "Tiền mặt", FinanceAccountKind::Asset, ""),
        ("112", "Tiền gửi ngân hàng", FinanceAccountKind::Asset, ""),
        ("131", "Phải thu khách hàng", FinanceAccountKind::Asset, ""),
        (
            "331",
            "Phải trả người bán",
            FinanceAccountKind::Liability,
            "",
        ),
        ("511", "Doanh thu bán hàng", FinanceAccountKind::Revenue, ""),
        ("632", "Giá vốn hàng bán", FinanceAccountKind::Expense, ""),
        ("642", "Chi phí quản lý", FinanceAccountKind::Expense, ""),
        (
            "3331",
            "Thuế GTGT đầu ra",
            FinanceAccountKind::Liability,
            "",
        ),
        ("1331", "Thuế GTGT đầu vào", FinanceAccountKind::Asset, ""),
    ];
    for (code, name, kind, parent) in accounts {
        store
            .upsert_finance_account(&NewFinanceAccount {
                code: code.into(),
                name: name.into(),
                kind,
                parent_code: parent.into(),
                ifrs_map: String::new(),
            })
            .await
            .unwrap();
    }
}

fn line(code: &str, currency: &str, amount: i64, side: JournalSide) -> NewJournalLine {
    NewJournalLine {
        account_code: code.into(),
        currency: currency.into(),
        amount_minor: amount,
        side,
    }
}

/// Bán hàng thu tiền mặt 10.500.000đ: Nợ 111 / Có 511 — luôn cân.
fn entry_cash_sale() -> NewJournalEntry {
    NewJournalEntry {
        entry_date: "2026-12-15".into(),
        description: "Bán hàng thu tiền mặt".into(),
        source: "test".into(),
        lines: vec![
            line("111", "VND", 10_500_000, JournalSide::Debit),
            line("511", "VND", 10_500_000, JournalSide::Credit),
        ],
    }
}

fn expect_validation(error: StoreError, needle: &str) {
    match error {
        StoreError::Validation(message) => {
            assert!(
                message.contains(needle),
                "thông điệp thiếu `{needle}`: {message}"
            );
        }
        other => panic!("mong StoreError::Validation, nhận: {other:?}"),
    }
}

/// Bộ test hành vi sổ chạy cho **mọi** cài đặt `Store`.
async fn ledger_behaviour(store: &dyn Store) {
    seed_accounts(store).await;

    // ── Tỷ giá: VND bị từ chối (đồng nhất đương nhiên), USD hợp lệ ──
    expect_validation(
        store
            .set_finance_fx_rate("VND", "2026-12-15", 10_000)
            .await
            .unwrap_err(),
        "tiền chức năng",
    );
    // 26.000 VND/USD — lưu ×10^4 = 260.000.000 (số nguyên, tránh float).
    const USD_RATE_DEC15: i64 = 260_000_000;
    store
        .set_finance_fx_rate("USD", "2026-12-15", USD_RATE_DEC15)
        .await
        .unwrap();
    expect_validation(
        store
            .set_finance_fx_rate("USD", "2026-12-15", 0)
            .await
            .unwrap_err(),
        "số dương",
    );

    // ── Bút toán nháp hợp lệ: draft, kỳ tự tạo open ──
    let entry = store
        .create_finance_entry_draft(&entry_cash_sale(), "agent:s1")
        .await
        .unwrap();
    assert_eq!(entry.status, FinanceEntryStatus::Draft);
    assert_eq!(entry.period, "2026-12");
    assert_eq!(entry.created_by, "agent:s1");
    assert_eq!(entry.lines.len(), 2);
    assert!(entry.approved_by.is_empty());

    // Dòng VND: rate 10_000, base = amount đương nhiên.
    let debit = entry
        .lines
        .iter()
        .find(|l| l.side == JournalSide::Debit)
        .unwrap();
    assert_eq!(debit.rate_scaled, 10_000);
    assert_eq!(debit.amount_base_minor, 10_500_000);

    // ── Lệch Nợ/Có bị từ chối với thông điệp nêu hai vế ──
    expect_validation(
        store
            .create_finance_entry_draft(
                &NewJournalEntry {
                    entry_date: "2026-12-15".into(),
                    description: "lệch sổ".into(),
                    source: "test".into(),
                    lines: vec![
                        line("111", "VND", 100, JournalSide::Debit),
                        line("511", "VND", 99, JournalSide::Credit),
                    ],
                },
                "agent:s1",
            )
            .await
            .unwrap_err(),
        "tổng Nợ",
    );

    // ── Thiếu tỷ giá ngày chứng từ bị từ chối (fail-closed) ──
    expect_validation(
        store
            .create_finance_entry_draft(
                &NewJournalEntry {
                    entry_date: "2026-12-16".into(), // ngày chưa ghi tỷ giá USD
                    description: "mua hàng USD".into(),
                    source: "test".into(),
                    lines: vec![
                        line("642", "USD", 10_000, JournalSide::Debit),
                        line("111", "USD", 10_000, JournalSide::Credit),
                    ],
                },
                "agent:s1",
            )
            .await
            .unwrap_err(),
        "chưa có tỷ giá",
    );

    // ── Tài khoản lạ / đã tắt bị từ chối ──
    expect_validation(
        store
            .create_finance_entry_draft(
                &NewJournalEntry {
                    entry_date: "2026-12-15".into(),
                    description: "tài khoản lạ".into(),
                    source: "test".into(),
                    lines: vec![
                        line("999", "VND", 100, JournalSide::Debit),
                        line("511", "VND", 100, JournalSide::Credit),
                    ],
                },
                "agent:s1",
            )
            .await
            .unwrap_err(),
        "chưa có trong danh mục",
    );
    assert!(
        store
            .set_finance_account_active("112", false)
            .await
            .unwrap()
    );
    expect_validation(
        store
            .create_finance_entry_draft(
                &NewJournalEntry {
                    entry_date: "2026-12-15".into(),
                    description: "tài khoản tắt".into(),
                    source: "test".into(),
                    lines: vec![
                        line("112", "VND", 100, JournalSide::Debit),
                        line("511", "VND", 100, JournalSide::Credit),
                    ],
                },
                "agent:s1",
            )
            .await
            .unwrap_err(),
        "đã tắt",
    );
    assert!(store.set_finance_account_active("112", true).await.unwrap());

    // ── Bất biến D38.2: amount_base lưu cứng, sửa tỷ giá không đổi lịch sử ──
    let usd_entry = store
        .create_finance_entry_draft(
            &NewJournalEntry {
                entry_date: "2026-12-15".into(),
                description: "chi phí bằng USD".into(),
                source: "test".into(),
                lines: vec![
                    line("642", "USD", 10_000, JournalSide::Debit),
                    line("111", "USD", 10_000, JournalSide::Credit),
                ],
            },
            "agent:s1",
        )
        .await
        .unwrap();
    let base_before = usd_entry.lines[0].amount_base_minor;
    assert_eq!(base_before, 2_600_000); // 100 USD × 26.000đ
    store
        .set_finance_fx_rate("USD", "2026-12-15", 275_000_000)
        .await
        .unwrap();
    let listed = store
        .list_finance_entries(Some(FinanceEntryStatus::Draft), 100)
        .await
        .unwrap();
    let again = listed.iter().find(|e| e.id == usd_entry.id).unwrap();
    assert_eq!(again.lines[0].amount_base_minor, base_before);
    assert_eq!(again.lines[0].rate_scaled, USD_RATE_DEC15);

    // ── Duyệt: đúng một lần; posted không reject; không bút toán lạ ──
    assert!(
        store
            .approve_finance_entry(entry.id, "web:admin")
            .await
            .unwrap()
    );
    assert!(
        !store
            .approve_finance_entry(entry.id, "web:admin")
            .await
            .unwrap()
    );
    assert!(
        !store
            .approve_finance_entry(9_999, "web:admin")
            .await
            .unwrap()
    );
    assert!(!store.reject_finance_entry(entry.id).await.unwrap()); // posted không xoá
    let posted = store
        .list_finance_entries(Some(FinanceEntryStatus::Posted), 100)
        .await
        .unwrap()
        .into_iter()
        .find(|e| e.id == entry.id)
        .unwrap();
    assert_eq!(posted.approved_by, "web:admin");
    assert!(!posted.approved_at.is_empty());

    // ── Kỳ chốt: chặn duyệt bút toán mới của kỳ đó ──
    let closed_period_entry = store
        .create_finance_entry_draft(&entry_cash_sale(), "agent:s2")
        .await
        .unwrap();
    assert!(store.close_finance_period("2026-12").await.unwrap());
    assert!(!store.close_finance_period("2026-12").await.unwrap()); // chốt 1 lần
    expect_validation(
        store
            .approve_finance_entry(closed_period_entry.id, "web:admin")
            .await
            .unwrap_err(),
        "đã chốt",
    );
    expect_validation(
        store
            .create_finance_entry_draft(&entry_cash_sale(), "agent:s2")
            .await
            .unwrap_err(),
        "đã chốt",
    );

    // ── Bút toán nháp khác kỳ vẫn duyệt được ──
    store
        .set_finance_fx_rate("USD", "2027-01-10", 275_000_000)
        .await
        .unwrap();
    let next_period = store
        .create_finance_entry_draft(
            &NewJournalEntry {
                entry_date: "2027-01-10".into(),
                description: "kỳ sau".into(),
                source: "test".into(),
                lines: vec![
                    line("111", "USD", 1, JournalSide::Debit),
                    line("511", "USD", 1, JournalSide::Credit),
                ],
            },
            "agent:s2",
        )
        .await
        .unwrap();
    assert!(
        store
            .approve_finance_entry(next_period.id, "web:admin")
            .await
            .unwrap()
    );

    // ── Reject chỉ hiệu lực với draft (kỳ 2026-12 đã chốt ⇒ dùng kỳ 2027-01) ──
    let rejectable = store
        .create_finance_entry_draft(
            &NewJournalEntry {
                entry_date: "2027-01-10".into(),
                description: "bút toán sẽ bị bỏ".into(),
                source: "test".into(),
                lines: vec![
                    line("111", "USD", 1, JournalSide::Debit),
                    line("511", "USD", 1, JournalSide::Credit),
                ],
            },
            "agent:s3",
        )
        .await
        .unwrap();
    assert!(store.reject_finance_entry(rejectable.id).await.unwrap());
    assert!(!store.reject_finance_entry(rejectable.id).await.unwrap());
    assert!(!store.reject_finance_entry(9_999).await.unwrap());

    // ── Báo cáo: chỉ posted vào sổ cái ──
    let trial = store.finance_trial_balance("2026-12").await.unwrap();
    let cash = trial.iter().find(|r| r.account_code == "111").unwrap();
    // Chỉ bút toán đầu được duyệt (bút toán trước kỳ chốt còn nháp): 10.5 triệu.
    assert_eq!(cash.debit_base_minor, 10_500_000);
    let revenue = trial.iter().find(|r| r.account_code == "511").unwrap();
    assert_eq!(revenue.credit_base_minor, 10_500_000);
    // Bút toán nháp của kỳ chốt KHÔNG vào báo cáo.
    assert!(!trial.iter().any(|r| r.account_code == "642"));

    let pnl = store.finance_pnl("2026-12").await.unwrap();
    assert_eq!(pnl.revenue_base_minor, 10_500_000);
    assert_eq!(pnl.expense_base_minor, 0);
    assert_eq!(pnl.profit_base_minor, 10_500_000);

    // ── Ngân sách so với thực tế ──
    expect_validation(
        store
            .set_finance_budget("2026-12", "999", 1_000_000)
            .await
            .unwrap_err(),
        "chưa có trong danh mục",
    );
    store
        .set_finance_budget("2026-12", "642", 5_000_000)
        .await
        .unwrap();
    let budget = store.finance_budget_vs_actual("2026-12").await.unwrap();
    assert_eq!(budget.len(), 1);
    assert_eq!(budget[0].account_code, "642");
    assert_eq!(budget[0].budget_base_minor, 5_000_000);
    assert_eq!(budget[0].actual_base_minor, 0); // bút toán 642 còn nháp
}

/// Bộ test hóa đơn chạy cho **mọi** cài đặt `Store`.
async fn invoice_behaviour(store: &dyn Store) {
    seed_accounts(store).await;

    let invoice = |kind: &str, symbol: &str, number: &str, net: i64, rate: i32, total: i64| {
        NewFinanceInvoice {
            kind: kind.into(),
            symbol: symbol.into(),
            number: number.into(),
            partner_tax_id: "0312345678".into(),
            partner_name: "Công ty TNHH ABC".into(),
            issue_date: "2026-12-15".into(),
            currency: "VND".into(),
            net_minor: net,
            vat_rate_pct: rate,
            total_minor: total,
            due_date: "2027-01-15".into(),
            description: "mua hàng hóa".into(),
        }
    };

    // Hóa đơn đầu vào hợp lệ: store tự tính VAT 10% = 1.000.000.
    let inv = store
        .create_finance_invoice(
            &invoice("buy", "C22TAA", "0001234", 10_000_000, 10, 11_000_000),
            "agent:s1",
        )
        .await
        .unwrap();
    assert_eq!(inv.vat_minor, 1_000_000);
    assert_eq!(inv.status, FinanceInvoiceStatus::Unpaid);
    assert_eq!(inv.partner_tax_id, "0312345678");

    // Loại hóa đơn chỉ nhận buy/sell.
    expect_validation(
        store
            .create_finance_invoice(
                &invoice("rent", "C22TAA", "0001235", 100, 10, 110),
                "agent:s1",
            )
            .await
            .unwrap_err(),
        "buy",
    );

    // MST sai (9 số) bị từ chối.
    let bad_tax = NewFinanceInvoice {
        partner_tax_id: "031234567".into(),
        ..invoice("buy", "C22TAA", "0001236", 100, 10, 110)
    };
    expect_validation(
        store
            .create_finance_invoice(&bad_tax, "agent:s1")
            .await
            .unwrap_err(),
        "mã số thuế",
    );

    // Mức thuế ngoài 0/5/8/10 bị từ chối.
    expect_validation(
        store
            .create_finance_invoice(
                &invoice("buy", "C22TAA", "0001237", 100, 7, 107),
                "agent:s1",
            )
            .await
            .unwrap_err(),
        "thuế GTGT",
    );

    // Tổng tiền không khớp net + VAT bị từ chối — số lệch phải lộ ra.
    expect_validation(
        store
            .create_finance_invoice(
                &invoice("buy", "C22TAA", "0001238", 100, 10, 105),
                "agent:s1",
            )
            .await
            .unwrap_err(),
        "không khớp",
    );

    // Trùng (kind, symbol, number) bị từ chối — chứng từ chỉ nhập một lần.
    expect_validation(
        store
            .create_finance_invoice(
                &invoice("buy", "C22TAA", "0001234", 10_000_000, 10, 11_000_000),
                "agent:s1",
            )
            .await
            .unwrap_err(),
        "đã có trong sổ",
    );

    // Cùng symbol+number nhưng khác kind là chứng từ khác — hợp lệ.
    let sell = store
        .create_finance_invoice(
            &invoice("sell", "C22TAA", "0001234", 5_000_000, 8, 5_400_000),
            "agent:s1",
        )
        .await
        .unwrap();
    assert_eq!(sell.vat_minor, 400_000);

    // Trạng thái thanh toán: đổi đúng một lần với id có thật.
    assert!(
        store
            .set_finance_invoice_status(inv.id, FinanceInvoiceStatus::Paid)
            .await
            .unwrap()
    );
    assert!(
        !store
            .set_finance_invoice_status(9_999, FinanceInvoiceStatus::Void)
            .await
            .unwrap()
    );
    let listed = store.list_finance_invoices(10).await.unwrap();
    let paid = listed.iter().find(|i| i.id == inv.id).unwrap();
    assert_eq!(paid.status, FinanceInvoiceStatus::Paid);
}

/// Test in-memory: toàn bộ hành vi sổ + hóa đơn.
#[tokio::test]
async fn memory_store_finance() {
    let store = MemoryStore::new();
    ledger_behaviour(&store).await;
    invoice_behaviour(&store).await;
}

/// Test PostgreSQL: hành vi giống hệt + dữ liệu sống qua lần đóng/mở lại pool.
#[tokio::test]
async fn postgres_store_finance_survives_reopen() {
    let Some(pool) = open_pg("finance").await else {
        eprintln!("finance-test: không có PG — bỏ qua leg PostgreSQL");
        return;
    };
    let created = {
        let store = PostgresStore::new(pool.clone());
        ledger_behaviour(&store).await;
        invoice_behaviour(&store).await;
        // Bản ghi để kiểm persistence: bút toán đã đăng của kỳ sau.
        store
            .set_finance_fx_rate("USD", "2027-02-01", 275_000_000)
            .await
            .unwrap();
        let entry = store
            .create_finance_entry_draft(
                &NewJournalEntry {
                    entry_date: "2027-02-01".into(),
                    description: "persistence".into(),
                    source: "test".into(),
                    lines: vec![
                        line("111", "USD", 5_000, JournalSide::Debit),
                        line("511", "USD", 5_000, JournalSide::Credit),
                    ],
                },
                "agent:s9",
            )
            .await
            .unwrap();
        assert!(
            store
                .approve_finance_entry(entry.id, "web:admin")
                .await
                .unwrap()
        );
        entry.id
    };
    pool.close().await;

    // Mở lại pool hoàn toàn mới: số đã đăng còn nguyên, amount_base không đổi.
    let pool =
        bean_db::init_pool("postgresql://bean@localhost/bean_mem_finance?host=/tmp&port=5434")
            .await
            .unwrap();
    let store = PostgresStore::new(pool);
    let posted = store
        .list_finance_entries(Some(FinanceEntryStatus::Posted), 100)
        .await
        .unwrap();
    let found = posted
        .iter()
        .find(|e| e.id == created)
        .expect("bút toán phải sống sót qua restart");
    assert_eq!(found.description, "persistence");
    for line in &found.lines {
        assert_eq!(line.amount_base_minor, 1_375_000); // 50 USD × 27.500đ
        assert_eq!(line.rate_scaled, 275_000_000);
    }
    // Sổ cái tính lại từ dữ liệu bền vững: USD entry đã vào báo cáo kỳ 2027-02.
    let pnl = store.finance_pnl("2027-02").await.unwrap();
    assert_eq!(pnl.revenue_base_minor, 1_375_000);
}

/// Tạo DB riêng cho test trên cluster test (port 5434) rồi migrate; `None` khi máy
/// không có PG — test leg PG skip im lặng, `make check` vẫn xanh. Tên DB cố định
/// theo test (không có đầu vào ngoài mã nguồn — không có injection).
async fn open_pg(test_name: &str) -> Option<bean_db::DbPool> {
    let base = "postgresql://bean@localhost";
    let admin = sqlx::postgres::PgPool::connect(&format!("{base}/postgres?host=/tmp&port=5434"))
        .await
        .ok()?;
    let mut drop_qb =
        sqlx::QueryBuilder::<sqlx::Postgres>::new("DROP DATABASE IF EXISTS \"bean_mem_");
    drop_qb.push(test_name);
    drop_qb.push("\" WITH (FORCE)");
    drop_qb.build().execute(&admin).await.ok()?;
    let mut create_qb = sqlx::QueryBuilder::<sqlx::Postgres>::new("CREATE DATABASE \"bean_mem_");
    create_qb.push(test_name);
    create_qb.push("\"");
    create_qb.build().execute(&admin).await.ok()?;
    admin.close().await;
    bean_db::init_pool(&format!("{base}/bean_mem_{test_name}?host=/tmp&port=5434"))
        .await
        .ok()
}
