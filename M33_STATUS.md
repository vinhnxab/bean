# M33 Status: Xoá hoàn toàn SQLite — PostgreSQL là store duy nhất

**Ngày:** 2026-12-06
**Quyết định:** `docs/decisions.md` mục 30 (D30.1–D30.6)

## Tóm tắt

Giai đoạn A (M32) đã migrate 1.946 hàng sang PostgreSQL và prod chuyển hẳn sang PG
(`BEAN_PG_URL` trong `secrets.env`, cluster port 5434). M33 (giai đoạn B) xoá hẳn
SQLite khỏi codebase: crate nội bộ `sqlite/` của `bean-memory`, dependency
`rusqlite` khỏi cây production, và mọi test/văn bản trỏ về SQLite.

## Đã làm

1. **Xoá `crates/bean-memory/src/store/sqlite/`** — toàn bộ `q_*.rs`, `command.rs`,
   `worker.rs`, `inner.rs`, `migration.rs`; `PostgresStore` là bản cài đặt duy nhất
   của trait `Store`.
2. **Contract test viết lại cho PG** (`store/tests/`): bỏ leg sqlite, giữ bộ hành vi
   chung chạy trên `MemoryStore` + PG; K6/K9 chuyển sang `parity.rs`; xoá
   `tests/fts.rs` + `tests/persist.rs` (sqlite-only); 34 test pass.
3. **Test persistence PG mới** `pg_messages_persist_across_pool_restart` thay
   `sqlite_persists_messages_across_restart` (mở pool 2 lần, không truncate).
4. **`bean` crate:** sqlx chuyển sang dev-dependency (chỉ E2E dựng DB dùng).
5. **E2E `m16_e2e`:** helper `create_e2e_db` tạo DB riêng `bean_e2e_<tên>` qua
   `DROP/CREATE WITH (FORCE)`; thiếu PG thì test tự skip (guard).
6. **`tests/tasks.rs` viết lại PG** với helper `open_pg` + 2 test survives_reopen.
7. **`wipe-history.sh` viết lại PG:** `pg_dump` backup trước, `UPDATE scheduled_tasks
   SET session_id = NULL` (FK không CASCADE) rồi DELETE messages/sessions.
8. **Architecture test cập nhật:** 13 module postgres bắt buộc, `q_bw` tách thành
   `q_bw.rs` (facade + trait impl delegation) + `q_bw_project.rs` / `q_bw_task.rs` /
   `q_bw_note.rs` (SQL thật) — 7/7 pass, trần 300 dòng/query file.
9. **Văn bản:** `bean-settings`, `DataConfig` (bỏ fallback, fail-closed),
   `bean.example.toml`, AGENTS.md 3.1/8.1 (ghi chú lỗi thời), known-issues
   K3/K4/K5/K7/K8/K9, decisions.md mục 30, status-report.md.

## Kiểm chứng

| Việc | Kết quả |
|---|---|
| `cargo check --workspace --all-targets` | 0 error / 0 warning |
| `cargo test -p bean-memory` | 34 contract + 7 architecture + 4 tools pass |
| `cargo tree -i libsqlite3-sys` | rỗng (không còn trong cây dependency) |
| E2E `m16_e2e` trên PG thật | pass (máy có cluster 5434) |
| `make check` | pass |
| Prod verify psql | sessions=55, messages=1.284, confirm_log=509 |

## Hệ quả vận hành

- `bean serve` từ đây **yêu cầu PostgreSQL** — không còn chế độ không-DB.
- K3/K4 (worker sqlite blocking/FTS chặn) mất theo driver; pool sqlx có
  `acquire_timeout` 30s.
- `memory_search` PG chỉ tìm bảng `memories` (không tìm lịch sử message) —
  `exclude_current_run_of` giữ trong trait, PG bỏ qua (D30.4).
