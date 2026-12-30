# Quyết định thiết kế (bổ sung/giải thích cho `agents.md`)

> **Ghi chú đổi tên (2026-09-28).** Đổi tên `BeanAgent`/`beanagent-*` → `bean`/`bean-*` trên
> toàn repo. Mục **19 (D18.x)** ghi quyết định mới; **D5.13 được giữ nguyên lập luận gốc**
> kèm khối "Đã thay thế bởi rename" ngay bên dưới — không viết đè lịch sử quyết định.
> Tag `pre-rename-beanagent` giữ trạng thái commit gốc cho mọi tài liệu lịch sử.

File này ghi lại các điểm mà `agents.md` còn mơ hồ, mâu thuẫn hoặc thiếu, kèm quyết định
đã chốt và lý do. Người dùng đã uỷ quyền cho coding agent tự chốt các điểm này (2026-09-21).
Khi `agents.md` được cập nhật, mục tương ứng ở đây chuyển sang trạng thái "đã vào spec".

* Xem thêm `docs/known-issues.md`: **quyết định của chủ dự án** (đã chốt, không tự ý đổi),
  **điểm yếu đã biết cần khắc phục** và mẹo kiểm thử môi trường.

---

## 1. Kiến trúc Router / Run / RunIo (agents.md mục 6, 10)

* **D1.1 — Run thuộc Router.** `Router::submit()` trả `RunId` ngay và spawn task nền. Kênh
  (CLI/web/Telegram) **không** gọi `run_turn()`; kênh chỉ `submit` + hiển thị `RunEvent`.
* **D1.2 — `RunIo` do Router sở hữu, không mượn theo kết nối.** Trait là
  `RunIo: Send + Sync + 'static`; agent loop nhận `Arc<dyn RunIo>`. Lý do: mục 10 yêu cầu run
  sống qua việc rớt WebSocket, nên không thể mượn `&dyn RunIo` gắn với kết nối.
  * M3: CLI tự implement `RunIo` (in ra terminal, hỏi y/n).
  * M8: Router cung cấp `RouterIo` cùng trait — `on_*` phát `RunEvent` lên broadcast,
    `confirm()` sinh `confirm_id`, phát `ConfirmRequest`, chờ `oneshot` với `timeout_seconds`,
    hết hạn ⇒ `DENY`.
* **D1.3 — Một enum sự kiện duy nhất.** `RunEvent` (định nghĩa ở `bean-types`) luôn mang
  `session_id`, `run_id`, và `message_id` khi có. `bean-web` chỉ **map** 1-1 sang `ServerMsg`
  (thêm trường `type` cho TS); không định nghĩa hai enum song song gần giống nhau.
* **D1.4 — `Incoming` có `session_id: Option<SessionId>`.** Web: mỗi hội thoại = 1 session = 1
  `chat_id` (uuid). `session_id = None` ⇒ resolve theo `(channel, chat_id)` như mục 8.1
  (CLI/Telegram). Nếu có `session_id`, Router phải kiểm tra session đó thuộc đúng
  `channel`/`chat_id`/`user_id` trước khi dùng (chống IDOR).
* **D1.5 — Web là một `Channel`.** `bean-web::WebChannel`: `run()` = chạy axum server và chờ
  `shutdown`; `send(chat_id, Outbound)` = broadcast `Notification` tới mọi kết nối WS.
  Router giữ registry `HashMap<&'static str, Arc<dyn Channel>>` (`register_channel`).
* **D1.6 — `Outbound` có kiểu** `{ session_id, message_id, text, kind }`. Kênh đẩy (Telegram)
  dùng bảng `outbox` để thử lại; **web không cần retry** vì tin đã nằm trong DB và UI nạp lại
  bằng REST — ghi rõ như vậy để tránh implement retry vô nghĩa.
* **D1.7 — "Cho phép trong phiên"** lưu **trong RAM theo `(session_id, tool_name)`**, không ghi
  DB; xoá khi `/new`, khi restart, và bị veto trong lượt nếu đã đọc `<untrusted_content>` (15.4).
* **D1.8 — Ngưỡng output tool (3 mức khác nhau)**: lưu DB tối đa **1 MiB** (quá thì cắt + ghi chú),
  gửi model tối đa **20.000 ký tự** tại ranh giới UTF-8, preview UI **2.000 ký tự**.
  Nhờ vậy `GET /api/messages/:id` thật sự có nội dung đầy đủ để hiển thị.

## 2. Bổ sung schema SQLite (agents.md mục 8.1)

* **D2.1** Thêm `usage(day TEXT PRIMARY KEY, input_tokens INTEGER NOT NULL, output_tokens INTEGER NOT NULL)`
  — mục 15.9 yêu cầu ngân sách token/ngày nhưng schema cũ không có chỗ đếm.
* **D2.2** `outbox` thêm `next_attempt_at TEXT NOT NULL`, `last_error TEXT NOT NULL DEFAULT ''`
  (index theo `next_attempt_at`) để "thử lại có backoff" khả thi.
* **D2.3** `scheduled_tasks` thêm `session_id INTEGER REFERENCES sessions(id)`, `created_at`,
  `last_run_at`, `last_status` (mục 14 nói "chạy agent trong session của task").
* **D2.4** `web_sessions` thêm `user_id TEXT NOT NULL DEFAULT 'web:admin'` để audit/`/api/auth/me`
  có định danh (v1 một người dùng).
* **D2.5** `messages.seq` do **một writer duy nhất** cấp (`MAX(seq)+1` trong cùng transaction).
* **D2.6** FTS5: dùng `unicode61 remove_diacritics 2` cho `messages_fts`/`memories_fts`
  (tìm được cả khi người dùng gõ không dấu); phải có đủ 3 trigger `ai/ad/au` và lệnh
  `INSERT INTO <fts>(<fts>) VALUES('rebuild')` dùng khi migration/restore.

## 3. Lựa chọn thư viện (agents.md mục 3.1, 3.2) — đã kiểm tra docs/source ngày 2026-09-21

* **D3.1** `reqwest 0.13`: `rustls` là backend **mặc định** (feature TLS tên là `rustls`, không còn
  `rustls-tls`); `query`/`form` không còn bật mặc định ⇒ khai báo tường minh `features = ["json"]`
  (+ `stream` khi làm M17).
* **D3.2** `argon2 0.6` (API khác 0.5): dùng `Argon2::default().hash_password(pw)?` +
  `PasswordHash::new(&phc)`; feature mặc định đã gồm `password-hash` + `getrandom`.
* **D3.3** `teloxide 0.17`: **tắt default features** (`native-tls`) và bật
  `["rustls", "rustls-native-roots", "macros", "throttle"]` để không kéo OpenSSL.
* **D3.4** **M14:** `rmcp 3.4.1` (Cargo range `3.4.0`, lockfile chốt 3.4.1), chỉ bật
  `default-features = false` + `["client", "transport-child-process"]`. API đã đối chiếu source
  crate đã tải: `TokioChildProcess::new`, `ServiceExt::serve`, `Peer::list_all_tools`,
  `RunningService::call_tool_once`, `CallToolRequestParams`; không dùng server/macros/HTTP của
  `rmcp`. `TokioChildProcess` tự kill/reap khi drop; Bean vẫn gọi `close_with_timeout`
  tường minh khi `chat`/`serve` thoát.
* **D3.5** `tower-http 0.7` (+ `csrf` layer làm lớp phụ cho mục 15.7, và `services::fs::Backend`
  để phục vụ asset nhúng ở M9).
* **D3.6** DB: `tokio-rusqlite 0.8` (forward feature `bundled` sang `rusqlite 0.40`).
  `rusqlite` `bundled` **đã có FTS5** (`libsqlite3-sys` bật `SQLITE_ENABLE_FTS5`) — không cần
  feature riêng.
* **D3.7** Cron: `croner 4` (có `.describe()` cho UI màn Tác vụ).
* **D3.8** Frontmatter của skill: **tự parse 2 trường** `name`/`description` (không dùng `serde_yaml`
  — repo dtolnay/serde-yaml đã archived; `serde_yaml_ng`/`serde_norway` là phương án dự phòng).
* **D3.9** Cấu hình dùng `toml 1.1` (đã là major v1).
* **D3.10** Web: TypeScript **7** (native, vẫn cung cấp `tsc`), Vite **8** (Rolldown/Oxc;
  `build.rolldownOptions` thay `build.rollupOptions`), React 19.3, react-router **8**,
  Vitest **5** (`test.projects` thay "workspace"), Tailwind **4.3** (`@tailwindcss/vite`,
  không có `tailwind.config.js`), shadcn CLI 4.
* **D3.11** Highlight code: **highlight.js** (class-based, không sinh inline style) thay vì shiki
  (sinh `style="…"` inline) — M10 dùng.
* **D3.12** i18n: **từ điển tự viết** (`web/src/i18n/{vi,en}.ts`), không dùng react-i18next.
* **D3.13** pnpm **11**: `onlyBuiltDependencies` đã bị xoá; dùng map **`allowBuilds`** trong
  `web/pnpm-workspace.yaml`, `strictDepBuilds: true` (mặc định) ⇒ dependency có build script phải
  được duyệt tường minh.

## 4. Web server / an toàn UI (agents.md mục 11, 12, 15.7)

* **D4.1** CSP giữ `default-src 'self'`, nhưng cho phép `style-src 'self' 'unsafe-inline'`
  (Tailwind v4/HMR và một số component sinh style inline; không nới thì UI không render đúng).
  `script-src 'self'` không nới; `img-src 'self' data:`; ghi comment nêu lý do trong code M9.
* **D4.2** CSRF: yêu cầu `Content-Type: application/json` + kiểm tra `Origin`/`Host` với mọi request
  thay đổi dữ liệu, **thêm** `tower_http::csrf::CsrfLayer` làm lớp phụ.
* **D4.3** Giới hạn tần suất đăng nhập theo **peer IP** (`ConnectInfo<SocketAddr>`); chỉ tin
  `X-Forwarded-For`/`X-Real-IP` khi `web.trust_proxy = true`.
* **D4.4** `ClientMsg::Start.text` tối đa 64 KB; vượt ⇒ `Error{code:"payload_too_large"}`.
* **D4.5** UI khử trùng theo `message_id`/`run_id`: lịch sử luôn lấy từ REST, `Sync` để khôi phục
  run/confirm đang chạy; event đến sau khi REST đã nạp thì bỏ qua theo `message_id`.
* **D4.6** `serve` từ chối bật web nếu chưa có `data.dir/auth.toml` (đặt bằng
  `bean auth set-password`: hash `argon2id`, file quyền `0600`).

## 5. Nhỏ nhưng cần chốt để không tự suy diễn

* **D5.1** Tên file spec trong repo này là `agents.md` (chữ thường).
* **D5.2** `make types` ở M1 là placeholder: chưa có kiểu API nào; từ M9 target này chạy
  `cargo test --workspace export_bindings` với `TS_RS_EXPORT_DIR=web/src/api/generated`
  (đặt trong `.cargo/config.toml`), và `make check-rust` so `git diff --exit-code` trên thư mục đó.
* **D5.3** `cargo build --no-default-features` chạy ở gốc workspace nhờ
  `default-members = ["crates/bean"]`.
* **D5.4** `run_turn()` trả `RunOutcome { text, ended: EndReason }` với
  `EndReason::{Final, MaxSteps, Cancelled, BudgetExceeded, LoopGuard}` (mục 6 chỉ trả `String`,
  không phân biệt được lý do dừng để UI/Telegram thông báo cho đúng).
* **D5.5** Chống lặp so sánh **JSON đã chuẩn hoá** (sort khoá) của `(tool, args)`.
* **D5.6** `allowed_users` bị kiểm tra **trước** khi tạo session/ghi message; chỉ log warn.
* **D5.7** `/model` chỉ đổi trong runtime, áp dụng cho run kế tiếp, không ghi vào `bean.toml`.
* **D5.8** Hai chỗ dùng múi giờ khác nhau: `agent.timezone` cho **parse cron/hiển thị phía server**;
  UI luôn hiển thị theo múi giờ trình duyệt.
* **D5.9** `Risk` được định nghĩa ở `bean-types` (mục 7.1 đặt ở `bean-tools`) để
  `tools`, `core` và `web` dùng chung một kiểu; `bean-tools` re-export lại.
* **D5.10** `bean.toml` dùng `#[serde(deny_unknown_fields)]` để bắt lỗi gõ sai khoá; khoá thêm
  ngoài mục 18 (`web.trust_proxy`) đều có `#[serde(default)]` và nằm trong file mẫu dạng comment.
* **D5.11** `chat` chạy được **không cần** `bean.toml` (dùng giá trị mặc định, có cảnh báo)
  để `cargo run -p bean -- chat` là lệnh smoke test của M1.
* **D5.12** Mọi crate: `#![forbid(unsafe_code)]`; clippy `unwrap_used`/`expect_used`/`panic`/`todo`
  = `deny` ở `[workspace.lints]`; file test được phép dùng `unwrap`/`panic` qua `#![allow(...)]`
  ở đầu file.
* **D5.13** Tên **package** của các crate thư viện là kebab-case chữ thường (`bean-types`,
  `bean-llm`, …) và thư mục cũng vậy (`crates/bean-types`), vì Rust dùng tên package
  làm tên crate trong code: `bean-types` sẽ buộc phải viết `bean_types::…` (không
  idiomatic). Package của binary vẫn là `bean` (để `cargo run -p bean -- chat` và tên
  file binary là `bean`), và `[[bin]] name = "bean"` được khai báo tường minh.
  Đây là sai khác nhỏ so với sơ đồ mục 4 của `agents.md` (chỉ khác chữ hoa/thường).

  > **Đã thay thế bởi rename 2026-09-28 — xem D18.x (mục 19).**
  > Đoạn lập luận trên được giữ nguyên theo nguyên tắc "không viết đè lịch sử": nó mô tả
  > trạng thái *trước* khi đổi tên, khi package của binary còn là `BeanAgent` (CamelCase).
  > Rename M28 đã đổi cả package lẫn tên binary sang chữ thường `bean`; phần "sai khác
  > nhỏ so với sơ đồ mục 4" **không còn tồn tại** vì nay khớp hẳn với sơ đồ.
  > Lý do gốc (kebab-case để import `bean_types::…` idiomatic) vẫn nguyên hiệu lực.

## 6. Quyết định riêng của M2 (providers)

* **D6.1** Mỗi lượt `LlmProvider::chat` phát đúng **một** HTTP request; retry/backoff nằm ở
  `bean_llm::retry::retry_with_backoff` (tối đa 3 lần, tôn trọng `Retry-After` giây,
  backoff 1s→2s→4s + jitter ≤ 25%) **bọc ngoài** closure request, không nằm trong provider.
  Lý do: test đo được số request qua wiremock, và M17 (streaming) không phải nhân bản logic.
* **D6.2** `reqwest` giữ backend mặc định rustls (0.13: rustls là default; **không** khai
  feature `rustls-tls` — feature này đã đổi tên ở 0.13, khai sai sẽ fail build). Chỉ thêm
  feature `json`. Timeout tổng 300s, connect 30s, User-Agent `bean/<version>`.
* **D6.3** `LlmError::HttpStatus` nhúng tối đa **500 ký tự** body lỗi (cắt theo ranh giới
  ký tự, không cắt giữa codepoint). Body lỗi không log ở mức info; chỉ đi vào `Display`
  của lỗi khi hiện cho người dùng (CLI) hoặc trả về client ở M9.
* **D6.4** OpenAI-compat gửi `max_tokens` (trường kinh điển). Không gửi
  `max_completion_tokens` đồng thời vì OpenAI từ chối request khi có cả hai; các server
  compat (Ollama/vLLM) hiểu `max_tokens`. Khi cần đổi, chỉ sửa một chỗ duy nhất
  (`openai_compat::build_request_body`).
* **D6.5** `openai_compat`: API key **tuỳ chọn** khi có `llm.base_url` (Ollama/vLLM không
  cần key). Thiếu key mà không có `base_url` (mặc định trỏ tới OpenAI chính thức) là lỗi
  cấu hình rõ ràng ngay khi dựng provider, không phải lỗi lúc gọi API.
* **D6.6** `tool_calls[].function.arguments` của OpenAI-compat: parse **dung nham** — chuỗi
  JSON (chuẩn), chuỗi rỗng → `{}`, object (server lệch chuẩn) → dùng nguyên; còn lại là
  `LlmError::Decode` (agent loop ở M3 sẽ biến thành message lỗi cho model).
* **D6.7** Anthropic: nhiều `Role::Tool` **liên tiếp** được gộp thành **một** message `user`
  chứa nhiều block `tool_result` (định dạng đúng cho tool call song song của Messages API);
  gặp message role khác thì flush trước. Assistant "rỗng" được chèn block text `""` vì
  Anthropic từ chối `content: []`.
* **D6.8** `Retry-After` chỉ hỗ trợ dạng **số giây**; HTTP-date bị bỏ qua (log debug) — cả
  Anthropic lẫn OpenAI đều dùng số giây, còn HTTP-date cần crate phân tích ngày riêng.
* **D6.9** Jitter của backoff dựa nano-giây đồng hồ hệ thống (không kéo crate `rand` vào
  crate llm chỉ cho jitter); `rand`/`subtle` vẫn được thêm ở M9 cho token phiên.
* **D6.10** `schemars` (M3) sinh draft 2020-12 với `$defs`/`$ref`; hai provider đều chạy
  `schema::sanitize_tool_schema` trước khi gửi: inline `$ref` (trần độ sâu 16 chống đệ
  quy), xoá `$schema`/`$defs`/`$id`, bảo đảm root `"type":"object"` (Anthropic yêu cầu).


---

## 7. Quyết định riêng của M3 (tools + agent loop)

* **D7.1** Path jail đặt sau trait `WorkspaceFs` (`bean_tools::workspace`): M3 dùng
  `FsWorkspace` với kiểm tra đơn giản (chặn đường dẫn tuyệt đối, thành phần `..`, và
  symlink thoát ra qua `canonicalize` + kiểm tra prefix). M4 thay bằng `cap-std::fs::Dir`
  — chỉ cài lại trait này, tool và agent loop không đổi.
* **D7.2** Chống lặp (mục 6): đếm thất bại theo cặp `(tool, hash tham số)`. Hai lần
  thất bại giống nhau liên tiếp → chèn gợi ý `[Gợi ý] ... hãy thử cách khác.` vào chính
  tool result (model đọc được). Lần thứ ba gọi lại đúng cặp đó → ghi tool result lỗi và
  kết thúc run với `AgentError::RepeatFailure`. Gọi tool khác hoặc thành công thì reset.
* **D7.3** Huỷ giữa chừng: `tokio::select!` (nhánh `biased` ưu tiên cancel) đua
  `timeout(tool_timeout) · execute_tool` với `cancel.cancelled()`. Khi huỷ, tool result
  `"[bị người dùng huỷ]"` vẫn được ghi sau khi select hoàn tất (cancel-safety, mục 22.10)
  rồi run kết thúc bằng `AgentError::Cancelled`.
* **D7.4** `ToolSpec::new(name, description, parameters)` — JSON schema thô từ schemars;
  việc chuẩn hoá là trách nhiệm của provider (D6.10).
* **D7.5** `MemoryStore` (`bean-core::store`): in-memory; `history(session, before,
  limit)` trả message cũ → mới, tối đa `limit` message gần nhất (`before` = chỉ lấy
  trước seq đó, `limit = 0` = không giới hạn). SQLite thay ở M5, giữ nguyên trait `Store`.
* **D7.6** System prompt (M3) theo mẫu mục 19 nhưng mục Skills/Memory để trống —
  `system_prompt(agent_cfg, skills_index, memory_md, user_md)`; M5/M6 chỉ truyền nội dung.
* **D7.7** Confirm trên CLI: prompt `Cho phép? (y/n/s)` (`s` = cho phép trong phiên);
  nhập khác/trống/EOF = từ chối. Timeout 300s hardcode ở M3 — Router (M8) sẽ quản lý
  `confirm_id`/timeout thật.
* **D7.8** Trạng thái demo model thật của M3: chưa chạy được trong môi trường build
  (không có API key nào trong env, không có Ollama local). Đã xác minh thiếu key → lỗi
  cấu hình rõ ràng, thoát sạch. Demo `--fake-llm` (kịch bản `tests/e2e/demo_hello.json`:
  write_file → confirm → read_file) chạy đúng; người dùng cần tự chạy lại với key thật.

---

## 8. Quyết định riêng của M5 (bộ nhớ: SQLite + FTS5)

* **D8.1** FTS5 **không** phải feature của `rusqlite`: `libsqlite3-sys 0.38.2` đã bật
  `-DSQLITE_ENABLE_FTS5` sẵn ở chế độ `bundled` (xác nhận trong
  `libsqlite3-sys-0.38.2/build.rs`, dòng 157–160). Vì vậy **không** cần `SQLITE3_CFLAGS`
  hay `LIBSQLITE3_FLAGS` trong Makefile/`.cargo/config.toml`; nếu bản build tương lai bỏ
  cờ này thì migration báo lỗi rõ "thiếu FTS5 trong SQLite?".
* **D8.2** **Một** thread riêng (`bean-memory-worker`) sở hữu `rusqlite::Connection`
  duy nhất: `SqliteStore::open` tạo connection, chạy pragma + migration **đồng bộ**, rồi
  spawn worker; mọi thao tác đi qua `std::sync::mpsc::Sender<DbCommand>` + `oneshot` trả
  kết quả. Lý do: `rusqlite` blocking (mục 22.8) và SQLite ghi tốt nhất với một writer.
  `Drop for SqliteInner` đóng kênh rồi `join()` để WAL được flush trước khi tiến trình
  thoát (test `sqlite_persists_messages_across_restart` kiểm chứng).
* **D8.3** `messages.seq` được cấp trong **chính** câu `INSERT`
  (`SELECT COALESCE(MAX(seq),0)+1 …`) nên không có khe hở tranh chấp mà vẫn chỉ một câu
  lệnh (atomic).
* **D8.4** FTS5 dùng `tokenize = "unicode61 remove_diacritics 2"`: gõ `bao cao` vẫn tìm ra
  `báo cáo` (tiếng Việt — mục 8.4). Query là đầu vào **không tin cậy** nên
  `sanitize_fts_query` chỉ giữ chữ-số/`_`, bọc từng từ trong `"…"`, và trả rỗng khi không
  còn từ khoá — cú pháp FTS không thể bị phá.
* **D8.5** BM25 phụ thuộc **kích thước bảng** (bảng 1 dòng ⇒ IDF ≈ 0 ⇒ điểm rất nhỏ), nên
  điểm được **chuẩn hoá theo từng nguồn** trước khi trộn `memories` + `messages`:
  `1.0` = liên quan nhất của nguồn đó; bằng điểm thì ghi nhớ dài hạn đứng trước (sort ổn
  định).
* **D8.6** Compaction: kích hoạt khi `chars/4 > 70%` của `agent.context_budget_tokens`
  (`sessions.summary` cũ được đưa vào prompt để bản mới gộp cả hai), cắt ở message `User`
  đầu tiên trong `K = 20` message cuối (`safe_cut::find_compaction_start`) — thoả **cả hai**
  yêu cầu của mục 8.3 (ranh giới `User` **và** không tách cặp tool). Không tìm được ranh
  giới an toàn ⇒ giữ nguyên lịch sử.
* **D8.7** Compaction là **best-effort**: lỗi gọi LLM để tóm tắt (mạng, quota, hết ngân
  sách) chỉ ghi `tracing::warn` và bỏ qua — không bao giờ làm hỏng run đang chạy.
* **D8.8** `MemoryStore` (in-memory) vẫn được giữ và **cùng** trait `Store` để test M3
  không phải đổi: test vòng lặp ghi thẳng `SessionId::new(1)` nên `append` tự tạo phiên và
  `history` trả rỗng cho phiên chưa biết (thay vì `NotFound`). `SqliteStore` là bản dùng
  thật ở `bean chat`; CLI bọc nó trong `Arc` để chia sẻ với tool bộ nhớ.
* **D8.9** Context builder (mục 8.2) đặt ở `bean-core::context::build(store, config,
  session, workspace)` vì cần `WorkspaceFs` để đọc `MEMORY.md`/`USER.md` qua path jail
  (không tự nối đường dẫn). Ngân sách ở điểm 3 của mục 8.2 tính **riêng** cho lịch sử
  (`context_budget_tokens`), không trừ system prompt; message mới nhất luôn được giữ, và
  điểm cắt lùi thêm (`safe_cut::extend_start_backwards`) nếu cần để không tách cặp tool.
* **D8.10** System prompt chỉ đi qua `ChatRequest.system`; **không** nhân bản thành message
  `User` nữa (`system_to_messages` từ M3 đã bỏ). Lý do: M3 gửi trùng nên tốn token gấp đôi
  cho phần system — M5 lại nhồi thêm tới 8.000 ký tự `MEMORY.md`/`USER.md` vào đó — và model
  dễ hiểu nhầm system prompt là câu lệnh của người dùng; mục 8.2 cũng chỉ yêu cầu system ở
  đúng chỗ đó. Vì Anthropic từ chối `messages: []`, `run_turn` giữ một lưới an toàn: lịch sử
  rỗng thì gửi lại tin người dùng của lượt đó. Test hồi quy:
  `system_prompt_is_sent_once_via_system_field` trong `core/tests/agent_loop.rs`.

---

## 9. Quyết định riêng của lượt vá S1 (mục 15.4 — nội dung không tin cậy)

Bối cảnh: `docs/security-review.md` mục 2 (S1) chứng minh `read_file`/`grep`/`glob`/
`list_dir` và output `run_shell` trả văn bản thô, nên cờ `untrusted_seen` không bao giờ
được bật trong lượt chỉ dùng đọc file ⇒ mất hoàn toàn lớp phòng thủ "cho phép trong phiên".

* **D9.1 — `Tool::marks_untrusted()`: khai báo tường minh thay cho quy ước ngầm "tool tự
  bọc".** Trước đây agent loop suy luận "tool này có bọc không?" bằng cách dò thẻ mở
  trong output (`contains_untrusted_block`) — logic phụ thuộc vào hành vi bên trong tool
  nên dễ quên và hỏng **âm thầm**. Nay trait `Tool` có method có giá trị mặc định:
  ```rust
  fn marks_untrusted(&self) -> bool { false }
  ```
  và agent loop bật cờ theo **khai báo**, cộng thêm `contains_untrusted_block` làm lưới
  an toàn thứ hai (giữ nguyên để tool tự bọc tay như `web_fetch`/MCP vẫn an toàn kể cả
  nhánh lỗi).

  **Đánh đổi so với quy ước cũ:**
  * *Thêm* một method vào trait `Tool` — về mặt kỹ thuật là thay đổi phá vỡ cho implementor
    bên ngoài, nhưng **có default body** nên không implementor nào (kể cả `FlexTool` trong
    test) phải sửa; chỉ tool mới muốn khai untrusted mới cần override.
  * **Không** đổi tool schema gửi model (`make types` xác nhận không có diff) và **không**
    ảnh hưởng UI.
  * Đổi lại: tool mới quên bọc sẽ bị **test hồi quy** bắt (danh sách tường minh trong
    `security/tests/untrusted_tools.rs::every_external_source_tool_declares_marks_untrusted`)
    thay vì hỏng lặng lẽ.

* **D9.2 — Hai builder trên `TypedTool`.** `.untrusted()` = khai báo **và** tự bọc output
  bằng `untrusted::wrap_bounded` + bật cờ (dùng cho file và `run_shell` — tác giả không
  thể quên một trong hai việc). `.declares_untrusted()` = **chỉ** khai báo, dùng cho
  `web_fetch`/`web_search` vì chúng đã tự bọc bằng `wrap_untrusted_limited` (kể cả nhánh
  lỗi) — tránh bọc hai lần.

* **D9.3 — `wrap_bounded` + trần 19.000.** Hàm bọc dùng chung đặt trần nhỏ hơn trần 20.000
  của agent loop để `truncate_output` không cắt mất `</untrusted_content>`. Thuật toán cắt
  **không viết mới**: vẫn gọi `text::truncate_chars` ⇒ không bao giờ cắt giữa codepoint
  (mục 22.9).

* **D9.4 — `list_dir`/`glob` cũng bật cờ (an toàn hơn là để sót).** Tên file/thư mục hiếm khi
  chứa chỉ dẫn thực thi, nhưng tên file **là** dữ liệu kẻ tấn công kiểm soát được
  (`README.md`, `.git/hooks/…`). Giá bật cờ chỉ là mất tiện lợi "cho phép trong phiên" sau
  khi liệt kê thư mục — rẻ hơn nhiều so với việc để sót một đường injection.

* **D9.5 — `write_file`/`edit_file`/`memory_*` **không** bọc.** Chúng chỉ trả thông báo do
  chính agent tạo, không mang nội dung ngoài; bọc thừa làm loãng ngữ cảnh và làm mất ý
  nghĩa của thẻ. Test `write_file_output_is_not_wrapped` chốt hành vi này.

* **D9.6 — K1 (`sessions.summary`) tách riêng khỏi lượt vá S1.** Cùng lớp lỗi nhưng đi
  đường khác (`context.rs` chèn summary vào system prompt, không liên quan registry/tool).

---

## 9b. Quyết định riêng của lượt vá K1 + S2 (2026-09-27)

Bối cảnh: `docs/security-review.md` mục 3.1 (K1) và mục 3.2 (S2). K1 là **cùng lớp lỗi với
S1** nhưng đi đường khác: S1 là output tool trong *một lượt*, K1 là dữ liệu nằm trong *mọi
lượt* của một phiên đã compact.

* **D9.7 — K1: bọc summary trong `<untrusted_content>` **và** bật `untrusted_seen` khi
  context có summary.** `context.rs` dùng lại `untrusted::wrap_bounded` (D9.2/D9.3) —
  không viết thuật toán bọc mới — và trả về thêm cờ `TurnContext::summary_present`;
  `agent.rs` bật `untrusted_seen` ngay từ đầu lượt khi cờ này bật.

  **Vì sao bắt buộc phải bật cờ, không chỉ bọc thẻ.** Mục 15.4 quy định **hai điều kiện
  kèm nhau**: bọc thẻ *và* bật cờ. Bọc thẻ một mình là *soft control* (model có thể vẫn
  chọn tin theo chỉ dẫn nằm trong khối), còn cờ mới là *hard control* ở tầng `Policy` —
  nó chặn hành vi độc lập với việc model có ngoan hay không. Bỏ chỉ bọc thẻ còn làm hỏng
  chính lớp phòng thủ của hệ thống: nó dạy lại đội ngũ rằng "đã bọc là an toàn", đúng cái
  bẫy đã gây ra S1. Về mặt kiểm chứng: khi bỏ đúng ba dòng bật cờ, test
  `summary_injection_forces_reconfirmation_of_confirm_tool` **fail** với `confirms: []` —
  tức `write_file` chạy thẳng không hỏi, đúng kịch bản khai thác.

  **Phương án bị loại: đưa summary ra khỏi system prompt** (thành message `User` ở đầu
  lịch sử). Có hai vấn đề: (1) nó **không giúp test đạt** — vẫn phải bật cờ, nên mất đánh
  đổi UX mà không đổi hành vi policy; (2) nó tự tạo rủi ro mới: message `User` tổng hợp
  dễ bị model hiểu là *người dùng vừa nói câu đó* — tức lại là một đường leo đặc quyền,
  chỉ khác hình thức. Nó còn phải đi quanh `safe_cut`/`trim_history` (chỗ dễ hỏng nhất của
  codebase, mục 22.1) và đụng ngữ nghĩa ngân sách token (D8.6/D8.9). Không vi phạm Q1
  (D8.10) vì đây là dữ liệu tóm tắt, không phải bản sao system prompt.

  **Đánh đổi đã được chủ dự án xác nhận chấp nhận (2026-09-27):** phiên đã compact mất
  tuỳ chọn "cho phép trong phiên" cho tool `Confirm`/`Dangerous` cho tới hết phiên đó.
  Vì `untrusted_seen` được tạo mới ở **mọi** `run_turn`, đây là mọi lượt sau lần compact
  đầu — không chỉ một lượt. Lý do chấp nhận: phiên càng dài thì càng nhiều nội dung đã
  chảy qua nó (web, MCP, file đọc được), nên xác suất chứa chỉ dẫn dẫn dắt **cao hơn**;
  thận trọng hơn ở đúng chỗ đó là hợp lý. Hệ quả bị ghi nhận: `no_summary_means_flag_stays_off`
  bảo đảm phiên chưa compact **không** bị bật cờ oan — nếu không, vá K1 sẽ phá UX của
  toàn hệ thống chứ không chỉ của phiên đã compact.
  Hướng tinh giản nếu sau này thấy mỏi tay: xem backlog `K1-followup` trong
  `docs/known-issues.md`.

* **D9.8 — S2: lọc escape ở `bean_tools::text::strip_terminal_escapes`, áp dụng theo
  khai báo `marks_untrusted()`.** Một điểm dùng chung duy nhất (không lọc rải rác), và CLI
  lấy danh sách tool untrusted từ **chính khai báo D9.1** lúc khởi động ⇒ không có danh sách
  tool thứ hai phải đồng bộ, thêm tool mới tự động được lọc.
  `render_event` đổi từ `println!` sang nhận `&mut dyn Write` **để test được trên buffer
  thật** — không thể assert "đã in ra terminal" mà không cần terminal thật.

  **Vì sao nuốt trọn chuỗi escape chứ không chỉ bỏ ký tự `ESC`:** bỏ mỗi `ESC` đi sẽ để
  lại phần thân (`]52;c;Y3VjdG9y`, `[2J`) lọt ra dưới dạng chữ thường vô nghĩa. Terminal
  chỉ diễn giải chuỗi bắt đầu bằng `ESC`/C1 nên bỏ `ESC` đã đủ an toàn về mặt kỹ thuật, nhưng
  nuốt trọn vừa sạch hơn vừa tránh hiển thị rác. Bộ lọc **giữ `\n`/`\t`** để output nhiều
  dòng vẫn đọc được, và **giữ nguyên mọi chữ thường** — bao gồm cả `[`/`]` không đi kèm
  `ESC` (output `cargo` có nhiều).

  **Không lọc thừa:** tool không untrusted (`write_file` chỉ trả thông báo do agent tự tạo —
  D9.5) giữ nguyên hành vi cũ; test `trusted_tool_output_is_not_filtered` cố tình đưa chuỗi
  escape vào output của tool đó để chứng minh bộ lọc **không** chạy.

## 10. Kênh chat (D10.x)

* **D10.1 — Bỏ hẳn Discord/Slack/WhatsApp; Telegram + web là bộ kênh cuối cùng (2026-09-26).**
  Chủ dự án quyết bỏ Discord để giữ hệ thống đơn giản. Trước khi quyết định, đã khảo sát 44 bất
  biến mà adapter Telegram đang đảm bảo; kết luận:
  * **Discord không có tín hiệu API chặn trùng token.** Telegram trả `409 Conflict`
    (`ApiError::TerminatedByOtherGetUpdates`) nên D3 chặn được bằng tín hiệu máy chủ. Discord
    **cho phép nhiều shard với cùng token** ⇒ muốn giữ bất biến "một token/instance" phải tự
    viết cơ chế claim (ví dụ heartbeat trên đĩa), tức thêm bề mặt lỗi chỉ để thêm một kênh chat.
  * **Vòng đời interaction khác hẳn.** Discord bắt buộc trả lời interaction trong **3 giây** nếu
    không `defer`, và interaction **hết hạn ~15 phút**. Telegram không có hai ràng buộc này vì
    Router tự quản lý hết hạn 300s. Sẽ phải thêm cơ chế `defer` + dọn rác TTL cho bảng confirm.
  * **Chi phí port lại lớn.** Phải port ~44 bất biến (allowlist 2 lớp, chống giả mạo callback,
    dedup, rate limit, confirm 3 nút, backoff luỹ thừa, redact secret…) mà M18 vốn đã ghi
    *"tuỳ chọn, chỉ làm nếu rẻ"* và chưa từng có nhu cầu vận hành thực tế.
  * **Hệ quả:** roadmap còn `M21 → M22 → M22a → M23 → M24` (`Plan.md` mục 5.0). Không milestone
    nào phụ thuộc Discord nên việc loại bỏ không ảnh hưởng phạm vi công việc đang dở.
  * **Bài học để lại:** mọi bất biến an toàn của một adapter **không tự động portable sang nền
    tảng khác**. Trước khi thêm channel mới phải liệt kê bất biến và đối chiếu từng cái với đặc
    tính nền tảng đích, đặc biệt là phần *không có tín hiệu API tương đương*.

## 11. RBAC & project profile (D11.x — milestone M21)

* **D11.1 — `no-access` là deny-all (fail-closed), không phải "role không tag".**
  Spec M21 mâu thuẫn: mục 4 nói `required_tags() = &[]` ⇒ *"ai trong `allowed_users` cũng gọi
  được"*, nhưng test bắt buộc nói user không có trong `user_roles` *"không gọi được tool nào
  kể cả tool an toàn cũ"*. Chọn hướng **fail-closed** vì `Plan.md` mục 2 coi "role mặc định
  `no-access`" là **bất biến bắt buộc**. Cụ thể:
  * `no-access` thấy **không tool nào**, kể cả untagged.
  * `required_tags() = &[]` chỉ nghĩa *"không cần thẻ đặc biệt"* — với role **đã** được cấp quyền.
  * `no-access` là tên **dự phòng của hệ thống**: `validate()` **từ chối** nếu khai báo lại nó
    trong `[[roles]]`, tránh cấu hình tự mâu thuẫn.
  * Bằng chứng: `crates/bean-core/tests/rbac.rs::user_without_role_is_no_access_and_sees_no_tool`.

* **D11.2 — RBAC chỉ bật khi `agent.user_roles` khác rỗng.** Nếu bật vô điều kiện thì mọi cài
  đặt một-người-dùng sẵn có **đột nhiên mất hết tool** ngay sau khi nâng cấp. Vì vậy
  `Config::rbac_enabled()` = `!user_roles.is_empty()`; bảng `[[roles]]` vẫn được nạp để có sẵn
  tên tag. Bằng chứng: `rbac_disabled_keeps_legacy_behavior_for_every_allowed_user`.

* **D11.3 — Một kiểu `RolePermissions` tuần tự hoá được, quyết định đúng một chỗ.**
  `Plan.md` mục 4 ràng buộc (1) giao tiếp serializable và (3) RBAC check ở đúng một điểm.
  `RolePermissions` (`bean-types::rbac`) là hiện thân của cả hai: Router gọi
  `Config::permissions_for(user_id)` **một lần** mỗi run, rồi truyền struct xuống agent loop
  qua `RunTurnArgs::permissions`. Agent loop **không** tự tra cứu role.

* **D11.4 — Hai chốt chặn, cùng một ngữ nghĩa.** (a) `registry.specs_visible_to(perms)` lọc danh
  sách tool **trước** khi dựng request tới LLM (M21.5 yêu cầu rõ "không lọc sau khi model đã
  chọn tool"); (b) `registry.allows(name, perms)` chặn lúc thực thi. Cả hai gọi **cùng** một
  hàm `RolePermissions::allows` với **cùng** một struct ⇒ không thể lệch nhau. Chốt (b) là bắt
  buộc vì `args` là JSON không tin cậy: nội dung `<untrusted_content>` hoặc ảo giác của model
  vẫn có thể bịa tên tool. Đây **không** phải "logic RBAC thứ hai rải rác" — quyết định vẫn
  chỉ được ra ở Router một lần.

* **D11.5 — `required_tags` dùng ngữ nghĩa OR; `run_shell` mang `["dev-write", "infra-scan"]`.**
  Nếu chỉ gắn `dev-write` cho `run_shell` thì M23 (security-scan) không chạy được `nmap`/`trivy`;
  nếu gắn `infra-read` thì role chỉ-đọc cũng chạy được shell. OR với hai tag cho phép đúng hai
  vai trò cần nó, vẫn chặn `qa`.

* **D11.6 — `run_shell` **phải** bị chặn với `qa`, không chỉ `write_file`/`edit_file`.**
  Đây là điểm dễ sót nhất: nếu chỉ chặn tool ghi file thì `qa` chạy
  `echo x > src/lib.rs` là lách được four-eyes. Vì vậy cả 3 tool có khả năng sửa code
  (`write_file`, `edit_file`, `run_shell`) đều mang tag `dev-write`.

* **D11.7 — Four-eyes kiểm ở tầng code bằng `forbid_tags`, không dựa vào model.** `validate()`
  **từ chối khởi động** nếu một role vừa được cấp tag vừa khai báo tag đó trong `forbid_tags`.
  Bảng mẫu khai báo `qa.forbid_tags = ["dev-write"]` ⇒ không thể lỡ tay phá nguyên tắc.
  Bằng chứng: `config_rejects_role_that_is_granted_a_forbidden_tag`.

* **D11.8 — Ngân sách token tách theo role qua bảng `usage_by_role` (migration v5).**
  Bảng `usage` (tổng toàn instance) **giữ nguyên** vì `GET /api/status` đang dùng; thêm bảng
  mới `(day, role)` thay vì sửa bảng cũ để không phá dữ liệu người dùng. Mỗi lượt ghi vào
  **cả hai** sổ: tổng cho status, riêng role cho ngân sách. `context_budget_tokens` cũng lấy
  theo role. Bằng chứng: `store::tests::usage_by_role_is_independent_between_roles`.

* **D11.9 — Project profile = workspace riêng, `default` là dự phòng.** `default` ánh xạ tới
  `agent.workspace` và **không** khai báo lại trong `[[projects]]` (`validate()` từ chối). Mỗi
  project có `MEMORY.md`/`USER.md` riêng **và** sandbox `run_shell` riêng, nên lệnh trong project
  A không nhìn/ghi được file của project B — giữ nguyên tắc path jail mục 15.1. Tên project lạ
  bị `RouterError::InvalidProject` (fail-closed, không rơi về project khác). Bằng chứng:
  `two_projects_do_not_mix_memory_md`.

## 12. Monitor agent qua MCP (D12.x — milestone M22)

* **D12.1 — Tag RBAC khai báo ở cấp **server** (`[[mcp_servers]].tool_tags`), không gắn tay từng
  tool.** MCP protocol không tiết lộ tag của tool (`tools/list` chỉ có name/description/schema),
  nên không thể gắn tag chi tiết từng tool như built-in. Chọn gắn ở cấp server vì đó là ranh giới
  tin cậy thực sự: **toàn bộ** tool của một server SIEM/CVE đều là dữ liệu giám sát hạ tầng. Rủi ro
  của cách này là **thô** (một server có cả tool đọc lẫn tool ghi thì cả hai cùng tag) — chấp nhận
  được vì server không tin cậy đã phải bọc container (mục 16) và `trust = false` vẫn hỏi xác nhận.

* **D12.2 — `tool_tags` rỗng ⇒ giữ nguyên hành vi cũ.** Server không khai báo tag thì mọi role đã
  cấp quyền đều thấy, đúng như trước M21. Nhờ vậy thêm MCP server mới không vô tình khoá người
  dùng. Bằng chứng: `mcp_server_without_tags_keeps_legacy_visibility`.

* **D12.3 — `Tool::required_tags()` trả `Vec<&str>` sở hữu, không phải `&[&str]`.** Tag có thể đến
  từ **file cấu hình chạy được** (`[[mcp_servers]].tool_tags`) chứ không chỉ literal trong mã, nên
  không thể yêu cầu `&'static str` mà không rò bộ nhớ. Chi phí: một `Vec` nhỏ mỗi lần lọc; lọc
  tool chỉ xảy ra mỗi bước của vòng lặp nên không đáng kể.

* **D12.4 — M22 chỉ làm read-only, KHÔNG thêm tool quét chủ động.** Đúng như `Plan.md` yêu cầu.
  Việc quét trong `[[infra_scope]]` thuộc M23, kèm chốt chặn target ở tầng code và cảnh báo mức
  cao gửi thẳng cho admin. M22 **không** mở đường cho `nmap`/`trivy`.

* **D12.5 — Kết quả MCP tiếp tục bọc `<untrusted_content>` không đổi.** Đây là điểm quan trọng:
  dữ liệu log SIEM/CVE là nguồn injection kinh điển (attacker ghi được vào log). Test
  `monitor_tool_result_is_wrapped_and_cannot_escape_the_block` dùng payload cố cài thẻ đóng để
  chứng minh nó bị escape và khối bọc không bị phá.

## 13. Finance-readonly (D13.x — milestone M22a)

* **D13.1 — Đi hướng GENERIC thay vì chọn hẳn AWS/Azure/GCP.** `Plan.md` M22a ghi *"chọn theo nhà
  cung cấp cloud công ty đang dùng"* nhưng chưa chốt được nhà cung cấp. Hard-code một provider sẽ
  phải viết lại khi đổi, nên tool lấy `base_url` + credential từ cấu hình. Đổi provider chỉ cần
  sửa `bean.toml`, **không sửa/build lại binary** — đúng tinh thần kiến trúc A (một tiến
  trình, cấu hình quyết định hành vi).

* **D13.2 — Ràng buộc "credential phải riêng" kiểm ở TẦNG CODE, không chỉ bằng tài liệu.**
  `Config::validate_billing()` **từ chối khởi động** nếu `billing.api_key_env` trùng với
  `llm.api_key_env`, `tools.web_search.api_key_env` hay `telegram.token_env`. Lý do: yêu cầu M22a là
  *"credential đọc billing PHẢI là API key/IAM role riêng, quyền tối thiểu chỉ đọc billing"* — nếu
  chỉ ghi trong README thì một lần copy-paste config là đã vi phạm mà không ai bị chặn. Đây là
  mẫu chung: kiểm ràng buộc bảo mật ở chỗ load cấu hình, không dựa vào kỷ luật vận hành.

* **D13.3 — Chế độ STUB mặc định, không gọi mạng.** Chưa có `base_url` hoặc chưa có credential thì
  tool trả thông báo nói rõ *"chưa cấu hình, đây là kết quả dự kiến chứ không phải lỗi"*, đồng thời
  `description` của tool ghi *"HIỆN CHƯA CẤU HÌNH"*. Mục đích: người vận hành không bao giờ tưởng
  đã đọc được chi phí thật, và `make check`/môi trường dev chạy được ngay mà không cần secret.
  Khi bật billing mà thiếu key thì `resolve_billing_key()` báo lỗi rõ (không im lặng chạy stub).

* **D13.4 — Rủi ro tài chính chặn bằng RBAC tag, không bằng xác nhận thủ công.** Tool là `Safe`
  (chỉ đọc) nhưng mang tag `billing-read`, nên chỉ role `finance-readonly` thấy được. Cấu hình mẫu
  khai báo `finance-readonly.forbid_tags = ["infra-read", "infra-scan"]` để tầng code chặn lẫn
  domain (M22a yêu cầu 3), tái dùng đúng cơ chế `forbid_tags` đã có từ M21 thay vì thêm logic mới.

* **D13.5 — Tool trong crate riêng `bean-billing`.** Giữ đúng nguyên tắc "domain tách biệt"
  của M21–M24: billing không lẫn vào `bean-security` (đó là crate SSRF/sandbox) hay
  `bean-tools` (đó là trait/registry). Thêm source ở M22a rẻ hơn nhiều so với dồn về sau.

## 14. Security-scan (D14.x — 2026-09-26)

Chủ dự án đã **mở khóa M23** (S1 đã vá, `make check` xanh) và chọn `[[infra_scope]]` **rỗng**
(fail-closed) cho tới khi họ điền target thật. Công cụ mới: `crates/bean-scan`.

| # | Quyết định | Vì sao | Hệ quả đã chấp nhận |
|---|-----------|--------|---------------------|
| D14.1 | `infra_scope` **rỗng ⇒ từ chối mọi thứ** | Agent có quyền chạy lệnh. Không có allowlist thì chỉ cần một dòng log/ticket chứa "quét 8.8.8.8" là máy chủ người dùng thành công cụ tấn công do chính họ vận hành. Mặc định an toàn phải là "không quét được gì". | Mở tính năng phải khai trước scope, nếu không mọi lần quét chỉ trả về lời từ chối (có log cảnh báo lúc khởi động). |
| D14.2 | Scope **chỉ nhận `ip`/`cidr`, cấm `hostname`** | Code kiểm scope và scanner sẽ phân giải DNS ở **hai thời điểm khác nhau**: kẻ điều khiển DNS trả IP được phép lúc kiểm tra rồi đổi sang IP khác lúc scanner chạy (TOCTOU). | Chấp nhận phải nhập IP/CIDR thay vì tên dễ nhớ. |
| D14.3 | `[security_scan.sandbox]` **tách khỏi** `[security.sandbox]` | Scanner **bắt buộc** phải có mạng để tới target, còn `run_shell` phải `--network none`. Dùng chung một cấu hình sẽ vô hiệu hoá cách ly của `run_shell` — đổi `network=true` cho scanner là mất an toàn của mọi lệnh shell. | Hai khối cấu hình riêng; `validate()` từ chối `network = false`. |
| D14.4 | `mode = "host"` **bắt buộc** `allow_host = true` | Cùng lý do với `[security.sandbox]`: chạy scanner ngoài container là hạ cấp cách ly, phải là hành động tường minh chứ không phải mặc định. | Cấu hình `host` mà quên cờ sẽ **không khởi động**, thay vì chạy âm thầm. |
| D14.5 | Tool **không có tham số `command`**; code tự dựng argv, exec thẳng (không `sh -c`) | `Sandbox::run` nhận chuỗi rồi chạy `sh -c`, nên `; \| & $()` trong tham số có ý nghĩa với shell — model chỉ cần truyền `target = "10.0.0.1; curl evil.test"` là chạy lệnh tuỳ ý ngoài phạm vi. Thêm `Sandbox::run_argv` (exec thẳng) và đặt target sau `--`. | Scanner chỉ hỗ trợ dạng lệnh nmap cố định; muốn đổi scanner phải sửa `ScannerCmd`/cấu hình chứ không nhét lệnh từ model. |
| D14.6 | `security_scan` khai báo `Risk::Dangerous` | M23 yêu cầu "không có cho phép trong phiên". `Policy::decide` **đã** trả `allow_in_session: false` cho mức này, nên không cần (và không được) viết logic riêng — dùng lại đúng một đường quyết định. | Hai test khẳng định kể cả khi đã allow-in-session và khi đã đọc untrusted, tool vẫn hỏi. |
| D14.7 | Output scanner bọc `<untrusted_content>` | Banner mà scanner đọc được từ target do **kẻ tấn công kiểm soát** — đúng loại payload mà S1 (2026-09-26) đã vá cho `read_file`/`run_shell` (mục 22.5 áp cho MỌI tool có nguồn ngoài lõi). | Test khẳng định payload cài `</untrusted_content>` bị escape, khối chỉ còn **một** thẻ đóng. |
| D14.8 | Tự viết so khớp CIDR, **không** thêm crate `ipnet` | Vài chục dòng `std` đủ; thêm dependency vào công cụ bảo mật để tránh 20 dòng tự viết là đánh đổi xấu (mục 15.10 chuỗi cung ứng). | Phải tự bảo đảm IPv4/IPv6 không bao giờ "rơi" xuống khớp chéo — có test riêng. |

**Bằng chứng:** `crates/bean-scan/tests/scan.rs` (12 test) + `crates/bean-scan/src/scope.rs`
(6 unit test) + `crates/bean-types/tests/config.rs` (9 test M23). Test dùng sandbox chế
độ host với script tự tạo, nên **không cần Docker, không cần mạng, không cần image scanner**.

### D14.9 — Cảnh báo qua trait `AlertSink`, không tham chiếu `Router` (đóng K23)

M23 yêu cầu cảnh báo mức cao gửi **thẳng** cho chủ dự án, song song với báo cáo chuẩn hoá
gửi Manager. Ban đầu phần này mới chỉ có schema báo cáo + cấu hình, **chưa có đường gọi thật** —
một khoảng trống dễ khiến người dùng tin là đã có cảnh báo Telegram khi thực ra chưa (K23).

| # | Quyết định | Vì sao |
|---|-----------|--------|
| D14.9 | Trait `AlertSink` đặt ở `bean-tools` (cùng `ToolCtx`), **không** đặt ở `bean-core` | `bean-scan` cần gửi cảnh báo, mà `bean-core` lại điều phối tool. Nếu tham chiếu thẳng `Router` sẽ thành phụ thuộc vòng. M23 chỉ cần một trait một hàm, không cần cả Router. |
| D14.10 | `RouterAlertSink` bọc quanh `Router::notify` | Giữ **một** đường gửi duy nhất ⇒ lỗi gửi rơi vào outbox và được thử lại, không mất tin cảnh báo an ninh (không tạo đường gửi "song song" riêng). |
| D14.11 | Chỉ mức `High` mới gửi cảnh báo trực tiếp; `Low`/`Medium` chỉ nằm trong báo cáo | `Plan.md` M23 nói *"cảnh báo mức cao"*. Gửi mọi lần quét sẽ biến kênh chính thành spam và dạy bạn bỏ qua nó. Quy tắc nằm ở `AlertSeverity::needs_direct_alert()` — một chỗ duy nhất. |
| D14.12 | Lỗi gửi cảnh báo chỉ ghi log, **không** làm hỏng tool | Mục 6: lỗi tool không được làm hỏng vòng lặp. Kênh chính hỏng không phải lý do để bỏ dở lần quét. |

**Bằng chứng:** `crates/bean-core/tests/router.rs` — `security_scan_high_alert_reaches_the_main_channel`
gọi tool `security_scan` **thật** (script in `22/tcp open ssh`) rồi khẳng định cảnh báo tới
đúng channel, có `message_id` thật trong DB; `failed_alert_goes_to_outbox_instead_of_being_lost`;
`alert_sink_is_none_when_not_configured`. Cộng 4 test ở `crates/bean-scan/tests/scan.rs`
cho ranh giới mức nghiêm trọng và việc lỗi gửi không làm hỏng tool.

## 15. Marketing (D15.x — 2026-09-26)

| # | Quyết định | Vì sao | Hệ quả đã chấp nhận |
|---|-----------|--------|---------------------|
| D15.1 | Tách domain làm ở phía **role** (`allowed_tool_tags`), không phải gắn tag vào tool | `Plan.md` M24 đòi role `marketing` thấy `web_fetch` mà **không** thấy `write_file`/`run_shell`. Gắn `required_tags` vào `web_fetch` sẽ *giấu nó khỏi mọi role khác* — hồi qui cho cài đặt đang chạy. Danh sách trắng ở role giải quyết cả hai: marketing bị giới hạn, các role cũ không đổi gì. | Thêm một khái niệm RBAC. Bù lại, `allowed_tool_tags` rỗng = đúng hành vi M21. |
| D15.2 | Thêm `Tool::also_visible_to` (mặc định rỗng) | `allowed_tool_tags` một mình sẽ ẩn luôn `web_fetch` khỏi marketing. Method này *mở thêm* một lối cho tool untagged mà vốn bị ẩn, và rỗng ở **mọi** tool nên không đổi hành vi cấu hình cũ. | Tool untagged phải khai `also_visible_to` mới hiện với role giới hạn. |
| D15.3 | Credential publish phải **riêng**, kiểm ở `validate_marketing` | Quyền API "chỉ post" không được dùng lại key có quyền rộng hơn. Chỉ ghi trong README thì một lần copy-paste config là đã vi phạm mà không ai chặn. | Trùng với LLM/search/Telegram ⇒ **không khởi động** được. |
| D15.4 | `marketing_publish` khai `Risk::Dangerous` **cứng trong code** | `Plan.md` M24: "BẮT BUỘC luôn Dangerous — không cho phép trong phiên dù cấu hình nói gì, kiểm tra cứng ở code". Đăng bài là hành động **không hoàn tác**. | `Policy::decide` trả `allow_in_session: false` ⇒ không có tuỳ chọn đó, kể cả khi đã duyệt trước đó. |
| D15.5 | `marketing_draft` = `Confirm`, **không** có đường gọi mạng | Ghi file trong workspace đã jail thì đọc/xoá được, nên không cần `Dangerous`. Quan trọng hơn: tool này **không tồn tại** đường HTTP nào — bảo đảm ở tầng code chứ không phải lời hứa trong `description`. | Mọi việc lên xuống mạng nằm sau `marketing_publish` + một bước xác nhận. |
| D15.6 | `SafeHttpClient::post_bearer` thêm mới, **không** tái dùng đường nào khác | `fetch` chỉ có GET. Thêm hàm riêng thay vì mở rộng `fetch` để không làm nongỏ chỗ kiểm SSRF cho request có body. | Mọi kiểm tra của `fetch_bearer` (validate URL, resolver, redirect từng bước, giới hạn body) được nhân bản nguyên vẹn. |
| D15.7 | `marketing.enabled` mà thiếu biến credential ⇒ **lỗi lúc khởi động**, không phải stub | Khác hẳn M22a (billing) vốn cho stub im lặng: đăng bài không hoàn tác được, nên "tưởng đã cấu hình" là nguy hiểm. | Thiếu biến là thấy ngay, không phải lúc chạy. |

**Bằng chứng:** `crates/bean-marketing/tests/marketing.rs` (23 test, gồm 10 test
M37 cho đường sổ tài khoản) — đủ ba yêu cầu kiểm thử bắt buộc của M24: marketing
không thấy/gọi được tool ngoài tag, `marketing_publish` luôn Confirm kể cả sau
allow-in-session, `marketing_draft` không có network call.

## 16. Bean làm MCP server read-only (D16.x — 2026-09-27, milestone M25)

| # | Quyết định | Vì sao | Hệ quả đã chấp nhận |
|---|-----------|--------|---------------------|
| D16.1 | Cổng expose **cứng** `MCP_EXPOSED_TAGS` + `Risk::Safe`, kiểm **trước** RBAC | `RolePermissions::allows` trả `true` cho *mọi* tool khi role giữ tag `*`. Nếu chỉ dựa vào RBAC thì client MCP gắn role `admin` sẽ thấy và gọi được `write_file`/`run_shell`/`security_scan` — vi phạm phạm vi cứng của M25 (*"kể cả nếu client tự xưng có quyền cao"*). | Cổng này **thắt trên** RBAC chứ không thay thế nó: tool phải qua cả hai. Tool `Confirm` cũng bị loại vì client MCP không có ai bấm nút xác nhận. |
| D16.2 | Cổng nằm ở `bean-core`, `Router::call_tool_as` gọi lại **cùng** `Config::permissions_for` + `RolePermissions::allows` | `Plan.md` mục 4.3 cấm rải logic RBAC. Đường MCP không đi qua `Router::submit` (đó là vòng lặp agent có LLM) nên cần một điểm gọi thứ hai — nhưng nó **áp dụng** kết quả quyết định, không viết lại. | Handler `ServerHandler` không tự so sánh tag; test chứng minh cả hai lớp không thể lệch. |
| D16.3 | Token lưu **hash SHA-256** trong bảng `mcp_clients`, **không** đặt trong `bean.toml` | `Plan.md` M25 nói "lưu hash". Nhưng cấu hình thường được commit còn `data.dir` thì không — đặt hash ở config là rò bí mật vào git. | `[[mcp_clients]]` chỉ là **chính sách** (ai → role nào); credential nằm trong `data.dir/bean.db`, thu hồi bằng `auth mcp-token revoke`. |
| D16.4 | Xác thực **trước khi tạo handler**, không phải trong `initialize` | Yêu cầu M25 là "từ chối ở bước handshake". Kiểm sớm hơn một bước còn tốt hơn: client không biết Bean tồn tại, không thấy tool nào, không gửi được tham số nào xuống tầng dưới. | stdio thiếu/sai token ⇒ tiến trình thoát trước khi đọc stdin; HTTP ⇒ `401` trước khi chạm `StreamableHttpService`. |
| D16.5 | Tham số được làm sạch trong `Router::call_tool_as`, **không** ở handler | `call_tool_as` là ranh giới duy nhất đi vào tool từ phía ngoài; đặt ở handler thì một caller mới sau này có thể quên. | Lớp làm sạch không thể bị bỏ sót, và test gọi thẳng `call_tool_as` vẫn được bảo vệ. |
| D16.6 | `memory_query` mang tag riêng `memory-read`, không dùng lại nhóm `memory` | M25 đòi expose "đúng ba tag". Tool untagged sẽ bị mọi role thấy, và tag tường minh giúp người đọc cấu hình hiểu ngay đường MCP đọc được gì. | Thêm một hằng tag; role muốn đọc ghi chú qua MCP phải được cấp `memory-read` một cách tường minh. |
| D16.7 | `validate_mcp_server` chặn ở tầng cấu hình: thiếu identity, lệch role, role `admin`, HTTP bind ngoài loopback, bật mà không có client | Cùng nguyên tắc `forbid_tags` của M21.6: cấu hình sai phải chết lúc nạp chứ không "phát hiện khi client không thấy tool nào". | Người dùng không thể vô tình cấp `no-access` cho client hay lộ cổng MCP ra ngoài. |
| D16.8 | Mỗi client có **service HTTP riêng** được cache lại, không dựng mới mỗi request | `StreamableHttpService` giữ `LocalSessionManager` bên trong. Dựng mỗi request ⇒ session tạo ở `initialize` biến mất ngay và client không gọi được `tools/call`. Đồng thời cô lập session của client này khỏi client khác. | Bộ nhớ đệm theo `mcp-client:<name>`; mỗi client giữ đúng một tập session riêng. |
| D16.9 | Log của toàn hệ thống ghi ra **stderr** | Ở `mcp serve` (stdio) thì stdout **chính là** kênh JSON-RPC; một dòng log trộn vào đó khiến client không đọc được phản hồi nào. | Đây là lỗi thật do smoke test mới bắt được, không phải lý thuyết. |

**Bằng chứng:** `crates/bean-core/tests/mcp_server.rs` (12 test) — đủ bốn yêu cầu kiểm thử
bắt buộc của M25: token không hợp lệ bị từ chối trước handshake, `finance-readonly` chỉ
thấy tool `billing-read`, gọi thẳng `dev_write` bị **từ chối** ở tầng thực thi, tham số
chứa chuỗi giống SQL/FTS injection bị làm sạch; cộng `admin_wildcard_cannot_reach_write_tools_through_mcp`
cho thấy tag `*` không vượt được cổng. Smoke test thật (stdio + streamable-HTTP) đã xác minh
`initialize` → `tools/list` → `tools/call` với session thật.

## 16b. Vá K24 — giới hạn tần suất + nhật ký riêng cho MCP server (D16.10–D16.13, 2026-09-27)

| # | Quyết định | Vì sao | Hệ quả đã chấp nhận |
|---|-----------|--------|---------------------|
| D16.10 | `mcp.jsonl` ghi **song song** với `audit.jsonl`, **không thay thế** | Đây là lựa chọn được hỏi rõ ràng và chủ dự án chốt **song song**. Lý do kỹ thuật khiến nó ít rủi ro hơn: `GET /api/audit` và trang Audit trong UI đọc `audit.jsonl` qua `AuditLog::read_recent`, và các bản ghi `channel = mcp-client:*` **đang** hiển thị ở đó. Thay thế hoàn toàn ⇒ xoá lịch sử khỏi nơi người dùng thật sự đọc, không ai hỏi, và phải sửa cả REST lẫn UI. | Mỗi sự kiện MCP nằm ở hai file. Đổi lại: `tail -f data.dir/audit/mcp.jsonl` là nguồn **duy nhất** về MCP để phát hiện lạm dụng, không phải lọc giữa kênh. Nếu sau này muốn bỏ bản ghi chung thì đổi ở `BeanMcpHandler::audit_event` — một chỗ. |
| D16.11 | Rút thuật toán của `POST /api/auth/login` ra `bean_security::ratelimit::RateLimiter` cho **cả hai** dùng chung | K24 yêu cầu "không viết thuật toán giới hạn tần suất mới". Toàn bộ toán học (cửa sổ 60s, khoá tăng dần `1<<min(n-5,8)`, trần 300s) nằm ở đúng một chỗ; `AuthService` chỉ đổi chỗ gọi. | Login **không** đổi hành vi — test `logout_and_rate_limit_are_server_side` (5 lần sai ⇒ 401, lần 6 ⇒ 429) vẫn xanh nguyên trạng. Đổi ngưỡng login về sau tự động áp cho MCP. |
| D16.12 | `ServeContext` có hai cửa **bất đối xứng**: `authenticate_stdio` vs `authenticate_http` | Yêu cầu "áp rate-limit CHỈ cho HTTP" dễ bị vi phạm vô tình về sau. Làm nó **không thể** vi phạm bằng chữ ký hàm: `authenticate_stdio` không có tham số limiter nào để truyền, nên không ai gọi nhầm được. | Một cặp hàm phải giữ đồng bộ khi sửa. Đổi lại: stdio **không thể** bị khoá nhầm, kể cả do ai đó thêm limiter vào hàm cũ. |
| D16.13 | Kiểm tra giới hạn **trước**, tra DB **sau**; khoá theo `hash_token`; trần cấu hình được, `http_enabled` + `0` thì validate chặn | `authenticate` băm token rồi tra `mcp_clients`; tra trước thì kẻ dò token bắn được hàng loạt truy vấn SQLite. Token thô là bí mật dài hạn — làm khoá `HashMap` sẽ giữ nó sống trong bộ nhớ tiến trình (và core dump). Còn việc cho phép `0` là để người dùng tự chịu trách nhiệm, nhưng **phải nói ra**: `http_enabled = true` mà `0` thì chết lúc nạp cấu hình. | IP lấy từ `ConnectInfo` (socket), **không** đọc `X-Forwarded-For` — header do client chọn, tin vào nó là để kẻ tấn công tự chọn khoá nào bị khoá. Phải gọi `into_make_service_with_connect_info` nếu không sẽ mọi request rơi về cùng một khoá loopback. |

**Ngưỡng đã chốt (chủ dự án duyệt 2026-09-27):**

| Lớp | Khoá | Ngưỡng | Chặn cái gì |
|---|---|---|---|
| chống dò token | token **và** IP | 5 lần/60s, khoá tăng dần tới 300s | brute-force token |
| trần lưu lượng | token | 120 req/phút (`rate_limit_per_minute`) | token lô bị dùng để quét dữ liệu |
| trần lưu lượng | IP | ×5 = 600 req/phút (`rate_limit_ip_multiplier`) | một IP điều khiển nhiều token |

120 req/phút ≈ 2 request/giây — rộng hơn nhiều so với một agent gọi tool, nên **không**
vỡ phiên coding dài; nhưng vẫn chặn được việc quét hàng loạt. IP nhân 5 vì nhiều client hợp
lệ có thể đi chung một IP (reverse proxy, NAT, nhiều IDE trên một máy).

**Bằng chứng:** `crates/bean-core/tests/mcp_server.rs` — 4 test bắt buộc của K24:
`http_transport_locks_out_after_repeated_token_failures` (5 lần sai ⇒ 401, lần 6 ⇒
`RateLimited`), `valid_token_below_the_limit_keeps_working` (100 request hợp lệ liên tiếp
dưới ngưỡng đều qua — hồi quy chống rate-limit nhầm), `valid_token_above_the_volume_limit_is_limited`
(lớp thứ hai: token **đã xác thực** cũng bị chặn khi vượt lưu lượng),
`stdio_transport_is_never_rate_limited` (sau khi chứng minh limiter HTTP **đang** khoá,
1000 lần `authenticate_stdio` vẫn qua — chứng minh hai transport không dùng chung bộ đếm).
Cộng `mcp_request_is_written_to_the_dedicated_log` (client + tool + thời điểm RFC3339 trong
`mcp.jsonl`, **và** `audit.jsonl` vẫn giữ bản ghi — bằng chứng cho D16.10),
`audit_open_named_rejects_paths_outside_the_audit_dir`. Thêm
`crates/bean-security/src/ratelimit.rs` (6 unit test, gồm trần bộ nhớ) và
`crates/bean-types/tests/config.rs` (2 test cho ngưỡng + validate).

## 17. Tool browser nội bộ — nói thẳng CDP (D26.x — 2026-09-28)

Thay chrome-devtools-mcp (npm/MCP) bằng crate Rust `chromiumoxide` trong crate mới
`crates/bean-browser`. Không phụ thuộc Node ở bất kỳ đâu.

| # | Quyết định | Vì sao | Hệ quả đã chấp nhận |
|---|-----------|--------|---------------------|
| D26.1 | Thêm `ToolOutput` + `Tool::call_rich` (có default impl) thay vì đổi chữ ký `call` | Đổi `call` thành `Result<ToolOutput, _>` sẽ chạm 25+ tool built-in, `TypedTool`, wrapper MCP, mọi adapter kênh và hàng chục test — trong khi nhu cầu thật chỉ có **một** tool trả ảnh. Default impl gọi lại `call` nên **tool cũ không đổi một dòng nào** và agent loop gọi `call_rich` mà không cần biết tool nào trả ảnh. | Thêm một biến thể hàm trong trait. Đổi lại: phạm vi thay đổi thu hẹp còn **một impl** (`ScreenshotTool`), và `ToolOutput` là kiểu mở rộng được cho tương lai. |
| D26.2 | `chromiumoxide = "=0.9.1"` + `default-features = false` | CDP type được **sinh tự động** từ `protocol.json`; một bản minor mới có thể đổi shape của type nên `0.9` khiến build không tái lập được. Tắt `default-features` loại `chromiumoxide_fetcher` khỏi dependency graph — nguyên tắc "cài trước, không tải lúc chạy" được bảo đảm ở **tầng build**, không phải lời hứa lúc chạy. | Người dùng phải **tự cài** Chrome/Chromium. Test `chrome_fetcher_is_absent_from_the_dependency_graph` + `chromiumoxide_version_is_pinned_exactly` chốt hồi quy. Nâng phiên bản là việc có chủ đích, có kiểm thử. |
| D26.3 | Lớp kiểm tra URL **riêng** cho domain browser, không sửa `bean_security::ssrf` | `web_fetch` dùng resolver DNS tuỳ biến lọc IP ngay lúc kết nối (chống DNS rebinding đúng) và cố ý chặn loopback. Thêm "ngoại lệ cho browser" vào `ssrf` sẽ làm hỏng bảo đảm đó của **mọi** request `web_fetch`. | Hai bộ quy tắc phải giữ đồng bộ khi sửa. Đổi lại: `ssrf` của hệ thống không bao giờ nới lỏng. Khoảng hở DNS rebinding còn lại ghi ở `known-issues.md` K23. |
| D26.4 | Ảnh có **định phí token cố định** (`IMAGE_BUDGET_TOKENS`), không dùng `chars/4` | Công thức `chars/4` ước lượng **văn bản**. Base64 không phải văn bản: ảnh PNG 200 KB thành ~270.000 ký tự ⇒ `chars/4` cho ~67.500 token, gấp hơn 40 lần chi phí thật, và một lần chụp sẽ tự loại hết lịch sử của lượt đó. | Ảnh luôn tốn 1.600 token bất kể kích thước. Hệ quả có chủ đích: ảnh **rẻ hơn** văn bản cùng dung lượng nên `trim_history` loại ảnh cũ trước khi loại lời thoại. |
| D26.5 | Audit chỉ ghi **tham chiếu** `image:<mime>:<sha256>:<len>`, không ghi base64 | Ghi payload ảnh (hàng trăm KB/call) làm phình `audit.jsonl` vô hạn theo thời gian, và audit log hay bị copy đi lưu. SHA-256 của byte ảnh đủ để đối chiếu với `Message.image` trong SQLite mà không nhân bản payload. | Muốn xem ảnh thì đọc SQLite (giữ nguyên định dạng `Message` cho provider). `AuditEntry::artifact` cũng đi qua `redact_text_secrets` như `error`. |
| D26.6 | Không gọi `no_sandbox()` cho Chrome | Sandbox renderer của Chromium là lớp phòng thủ chính chống exploit-render-escape. Tắt nó cho "chạy được trong container" là đánh đổi sai: mất lớp phòng thủ để đổi lấy tiện lợi. | Chạy trong container thiếu kernel phù hợp thì Chrome không khởi động ⇒ lỗi rõ ràng, **không** tự tắt sandbox. Cần thì chạy trên host với profile cô lập. |
| D26.7 | Một tiến trình Chrome **dùng chung** cho cả tiến trình Bean, có "trang hiện tại" chung | `Browser::launch` mất 1–3 giây (mỗi tool call một cái là 5–30 giây/lượt), và chết giữa chuỗi lệnh sẽ **mất sạch** cookie/localStorage — QA không test được luồng nhiều bước. | Trạng thái dùng chung tiến trình, không phải theo phiên hội thoại (giống `SessionPolicy`). Bù lại: 4 lớp dọn tiến trình con — `shutdown`, idle, `reap_orphans` (đọc `DevToolsActivePort`, chỉ kill khi `/proc/<pid>/cmdline` chứa đúng `--user-data-dir` nên không nhầm PID), và kill của chính crate. |
| D26.8 | `browser_evaluate_script` **luôn** `Dangerous`, kể cả origin trong whitelist | Chạy JS tuỳ ý tương đương thực thi mã: đọc được cookie phiên, localStorage, gọi API nội bộ bằng chính quyền người dùng đang đăng nhập. Whitelist nói "trang này là môi trường test của bạn", **không** nói "an toàn để thực thi". | Một lượt hàng trăm lệnh phải bấm Duyệt từng lần — đó là cái giá đúng. `Policy` bảo đảm `Dangerous` không bao giờ có tuỳ chọn session-wide. |

## 18. QA test-runner — vai trò `qa` chạy test có sẵn (D17.x — 2026-09-28)

Đóng khoảng trống: tag `test-run` đã tồn tại trong RBAC (M21) nhưng **chưa tool nào dùng**,
nên vai trò `qa` không chạy được lệnh test nào — dù `Plan.md` mục 2b giao cho nó đúng việc
"review diff, chạy test độc lập". Crate mới `crates/bean-qa`, khuôn mẫu bắt buộc là
`bean-scan` (M23).

| # | Quyết định | Vì sao | Hệ quả đã chấp nhận |
|---|-----------|--------|---------------------|
| D17.1 | `Sandbox::run_argv_readonly` là hàm **MỚI**, không sửa `run_argv`/`run_shell` | `run_argv` mount workspace **ghi được** vì `run_shell` cần build (`target/`, `node_modules/`). Hạ xuống read-only thì vai trò `developer` mất quyền ghi; đổi chung sẽ phá bất biến four-eyes của M21.6. Phần cờ bảo mật được tách thành `docker_shared_flags` để **một** nguồn sự thật — khác biệt giữa hai đường chỉ là `:ro`, `--workdir` và các cờ `-e` tường minh. | Test `readonly_args_keep_exactly_the_same_security_flags_as_writable_path` khẳng định phần cờ còn lại **giống hệt**, chống hồi quy âm thầm khi ai đó sửa `docker_shared_flags` sau này. `run_shell` **không đổi một dòng nào**. |
| D17.2 | Cờ mạng **mặc định theo runner**, `cargo_test = true` là **ngoại lệ có chủ đích**; không cấu hình được | `CARGO_HOME=/tmp/cargo` nằm trong container `--rm` ⇒ cache crates.io không tồn tại giữa hai lần chạy, nên không có mạng thì suite Rust **không build được**. Đây là lý do kỹ thuật bắt buộc, không phải sơ suất — trái với mặc định `--network none` của toàn hệ thống. `vitest`/`pytest` chạy offline được nên giữ `--network none` như lớp phòng thủ chống test tự gọi mạng. | `QaRunner::needs_network()` **cố ý không đọc cấu hình**; `validate()` ghi đè giá trị khai và `tracing::warn!` nếu lệch. `[[qa.suites]]` không có trường nào lật ngược được. Test `qa_network_flag_is_locked_per_runner` chứng minh cả hai chiều. Khi đổi sang image có sẵn toolchain/cache thì đảo quyết định ở **đúng một chỗ**. |
| D17.3 | `qa_test` là `Confirm` và **CÓ** tuỳ chọn "cho phép trong phiên" — khác `security_scan` của M23 | M23 là quét hạ tầng: chạy lại có thể kích cảnh báo mức cao, tạo tải ngoài ý muốn. `qa_test` chỉ đọc workspace qua mount read-only thật, không đụng hệ thống ngoài, và một phiên review thực tế lặp "test hỏng → sửa → chạy lại" nhiều lần — hỏi từng lần làm QA bị ngợp. | **Điều kiện ràng buộc quyết định này:** mount `:ro` của `run_argv_readonly` phải giữ nguyên. Nới thành ghi được là mất four-eyes ⇒ phải quay lại xét lại chính quyết định này. Ghi rõ ngay trong doc comment của hàm để người sửa sau không bỏ sót. |
| D17.4 | `QaReport` **và** raw log đều bọc `<untrusted_content>`, **không** có ngoại lệ "đã chuẩn hoá" | Tên test, tên fixture, assertion message nằm trong quyền kiểm soát của code dự án — đúng loại nguồn mà S1 (2026-09-26) đã vá cho `read_file`/`run_shell` (mục 22.5). Chuẩn hoá chỉ giảm khối lượng, **không** làm nội dung đáng tin hơn. | Test `premature_untrusted_close_tag_is_escaped` chứng minh payload đóng thẻ sớm bị escape, khối bọc chỉ còn **một** thẻ đóng. |
| D17.5 | `QaStatus` tách `Error` khỏi `Failed` | Hai thứ khác hẳn về nghiệp vụ: `Failed` là **dự án** hỏng, `Error` là **hạ tầng kiểm thử** hỏng (build lỗi, thiếu lệnh, timeout). Gộp lại sẽ khiến Manager kết luận sai về chất lượng code. | `parse_output` trả `Error` khi không có dòng tổng kết, khi exit code ≠ 0 mà không có test fail, và khi tiến trình bị kill (`exit_code = None`). Ba test riêng. |
| D17.6 | Tool **không** có tham số `command`/`argv`/`workdir`; `filter` làm sạch ở ranh giới dù đã exec thẳng | `run_argv_readonly` không có `sh -c` nên ký tự shell trong `filter` **không thể** trở thành lệnh. Nhưng `filter` là chuỗi của *model* đi vào argv và vào báo cáo, nên vẫn phải làm sạch (giới hạn 200 ký tự, bộ ký tự hẹp `_ - . : /`). | Đây là **lớp phụ** cạnh rào cản chính là "exec thẳng" — đúng như deny-list mẫu so với sandbox (mục 15.3). Ghi rõ trong doc để không ai tưởng đã thừa. `filter` của `cargo_test` đặt sau `--` nên không bao giờ bị parser hiểu nhầm thành tuỳ chọn. |
| D17.7 | `QaSandboxConfig` **không có** trường `mode`; `to_sandbox_config()` cứng `Docker` | `qa_test` dựa vào mount `:ro` để giữ four-eyes mà chế độ host không thể bảo đảm được. Không có trường `mode` ⇒ **không tồn tại** cách nào lỡ tay hạ cấp cách ly — khác D14.4 của M23 vốn cho phép host kèm cờ `allow_host` tường minh. | `run_argv_readonly` cũng từ chối chế độ host ở tầng runtime (lưới an toàn thứ hai). Người dùng không thể cấu hình QA chạy ngoài container. |
| D17.8 | `[[qa.suites]]` rỗng là **hợp lệ** và nghĩa là "từ chối mọi thứ" | Y hệt `[[infra_scope]]` rỗng của M23 (D14.1). Bật `[qa]` mà chưa khai suite thì chỉ đăng ký được tool không chạy được gì — an toàn hơn là "chạy bất cứ thứ gì". | `validate()` không yêu cầu phải có suite; `SuiteCatalog::is_empty()` dẫn tới nhánh từ chối ở tầng tool, kèm `tracing::warn!` lúc build registry. |

**Xác nhận tường minh (yêu cầu milestone):** M27 **không** mở bất kỳ đường ghi file nào cho
vai trò `qa` dưới bất kỳ hình thức nào — kể cả thư mục "riêng của QA". `forbid_tags =
["dev-write"]` của role `qa` trong `bean.example.toml` **không bị đụng tới**, và
`run_shell` giữ nguyên `required_tags = ["dev-write", "infra-scan"]`. Bằng chứng:
`qa_role_can_run_tests_but_never_write_code` (qa chạy được `qa_test` nhưng không thấy/gọi
được `write_file`/`edit_file`/`run_shell`) và `readonly_sandbox_blocks_writes_into_workspace`
(mount `:ro` ⇒ ghi vào `/workspace` thất bại, cây thư mục workspace thật không đổi trước/sau).


## 19. Đổi tên `BeanAgent`/`beanagent-*` → `bean`/`bean-*` (D18.x — 2026-09-28, milestone M28)

Milestone thuần tuý đổi tên, **không thêm tính năng nào**. Đây là lần đổi tên duy nhất
trước khi coi dự án là production — không để lại giai đoạn "đổi một phần, sau tính tiếp".

| # | Quyết định | Vì sao | Hệ quả đã chấp nhận |
|---|-----------|--------|---------------------|
| D18.1 | Tag `pre-rename-beanagent` **bắt buộc tạo trước mọi thay đổi khác** | Sau khi đổi tên, các tài liệu lịch sử (`status-report.md`, `security-review.md`) **không còn khớp** lệnh/tên crate tại đúng commit chúng mô tả (`399992d`, `62e8350`, `882363d`). Không giữ tên cũ trong văn bản vì những tài liệu đó là bằng chứng, không phải hướng dẫn chạy được. | Tag là cách bù đắp duy nhất: `git checkout pre-rename-beanagent` tái hiện đúng môi trường cũ. Đã xác nhận `git show pre-rename-beanagent:Cargo.toml` vẫn hiện `crates/BeanAgent`, `crates/beanagent-*`. |
| D18.2 | Đổi **cả package lẫn tên binary** của crate bin sang chữ thường `bean` (thay vì giữ CamelCase như D5.13) | `BeanAgent` viết hoa chữ đầu là thứ hiếm trong hệ sinh thái Rust và trông thừa khi gõ `bean chat` — lệnh thực thi viết thường, tên package viết hoa thì phải gõ `BeanAgent chat`. Nay đã **khớp hẳn** với sơ đồ mục 4 của `agents.md`, tức là "sai khác nhỏ" mà D5.13 ghi nhận **không còn tồn tại**. | `[[bin]] name = "bean"`; `Makefile` dùng `BIN := bean` cho `cargo build -p $(BIN)`; test dùng `env!("CARGO_BIN_EXE_bean")`. **Phá D5.13 có chủ đích** — đoạn lập luận gốc được giữ nguyên kèm khối "Đã thay thế bởi rename" ngay bên dưới, không viết đè. |
| D18.3 | `data.dir` đổi `~/.BeanAgent` → `~/.bean` **không migration tự động** | Dữ liệu cũ gồm `bean.db` (SQLite + FTS5), `auth.toml`, audit log. Tự động copy/sang sẽ là hành động ghi file mà người dùng không yêu cầu, và lệnh copy sai có thể để lại `auth.toml` ở chỗ cũ — tệ hơn hậu quả của việc phải tự chuyển thủ công. | Đây là **breaking change** có chủ đích. Người dùng cũ phải `mv ~/.BeanAgent ~/.bean` một lần; ghi rõ trong `README.md`. Không có đường code nào đọc thư mục tên cũ. |
| D18.4 | Đổi cả biến môi trường và hằng số chuỗi chứa tên: `BEANAGENT_*` → `BEAN_*`, cookie `beanagent_session` → `bean_session`, `beanagent.db` → `bean.db`, image `beanagent-sandbox` → `bean-sandbox` | `grep -rn "beanagent"` sạch trong code là tiêu chí nghiệm thu của milestone. Nếu giữ lại một biến môi trường cũ thì tài liệu hướng dẫn cấu hình phải nhắc cả hai tên ⇒ vi phạm chính tiêu chí đó và gây nhầm lẫn. | `BEAN_MCP_TOKEN`, `BEAN_CONFIG`, `BEAN_MCP_TEST_PID_FILE`, `BEAN_MCP_TEST_DROP_FILE`. `User-Agent` đổi `BeanAgent/<version>` → `bean/<version>` (3 chỗ: `bean-llm/src/http.rs`, `bean-security/src/{ssrf,web}.rs`). |
| D18.5 | Đổi cả user/group hệ điều hành `beanagent` → `bean` và các đường dẫn `/etc|/var/lib|/srv/beanagent` | Cùng lý do với D18.4 — deploy artifact (systemd unit, Dockerfile) là nơi tên cũ dễ sót nhất và tài liệu mục 23 mô tả trực tiếp các đường dẫn này. | `deploy/systemd/bean.service` với `User=bean`, `StateDirectory=bean`, `ConfigurationDirectory=bean`. Dịch vụ cũ phải được `systemctl disable` trước khi deploy bản mới (tên unit đổi ⇒ không upgrade được, phải cài lại). |
| D18.6 | Tài liệu: đổi **mọi** tên identifier kỹ thuật trong tất cả `.md`, kể cả file lịch sử; tên sản phẩm trong văn xuôi → "Bean" | Tài liệu mà không chạy được là tài liệu sai. `README.md` còn ghi `./target/release/BeanAgent` thì người đọc copy lệnh sẽ nhận "No such file or directory" — hỏng hơn cả việc không có tài liệu. | 9 file `.md` được sửa (`AGENTS.md`, `README.md`, `PROMPTS.md`, `Plan.md`, `Updating.md`, `docs/{decisions,known-issues,status-report,security-review}.md`), mỗi file lịch sử thêm dòng ghi chú đầu file trỏ về tag. |
| D18.7 | **Không đổi** tên tool đã đăng ký, **không đổi** kiểu API/giao thức (`ClientMsg`/`ServerMsg`/REST path), **không** viết wizard setup | Đổi tên tool sẽ phá mọi session lịch sử, mọi `allowed_tools` trong `bean.toml`, và mọi RBAC tag đã cấu hình — chi phí vượt xa lợi ích của việc giữ tên nhất quán. Đổi REST path là breaking change với client ngoài. | Đây là **rename thuần tuý**: `read_file`, `run_shell`, `qa_test`… giữ nguyên; `/api/*` giữ nguyên; `web/src/api/generated/` chỉ đổi doc comment phản ánh crate mới. |
| D18.8 | Thay đổi `data.dir` và tên env **không** có đường nâng cấp tương thích ngược | Giữ một lớp đọc tên cũ chỉ để tương thích sẽ phải giữ mã cũ sống mãi, và sẽ mâu thuẫn với D18.4 (tên cũ phải biến mất khỏi code). | Người dùng cũ chấp nhận một bước thủ công. Đây là hệ quả được chấp nhận của việc coi đây là lần đổi tên duy nhất trước production. |

**Kiểm chứng:** `cargo build` + `cargo test --workspace --locked` + `make check` xanh;
`grep -rn "beanagent\|BeanAgent"` trong code (không tính `.md`) **không còn kết quả nào**;
`grep -rln "BeanAgent\|beanagent" *.md docs/*.md` chỉ còn khớp trong các khối bằng chứng
đã liệt kê ở mục "Ngoại lệ cố ý giữ" của báo cáo milestone M28.



## 20. PWA — cài Bean lên màn hình chính (D20.x — 2026-11-07)

Bean thêm PWA tối thiểu: `manifest.webmanifest` + service worker + icon sinh từ
`brand/bean.png` — người dùng cài app lên desktop (Chrome/Edge) và điện thoại
(Android; iOS qua "Add to Home Screen"). Không có bản offline cho dữ liệu: agent
chạy trên server, chat không có nghĩa khi Bean tắt — offline chỉ giữ đủ shell để
báo lỗi rõ ràng thay vì trang lỗi trắng của trình duyệt.

| # | Quyết định | Vì sao | Hệ quả đã chấp nhận |
|---|-----------|--------|---------------------|
| D20.1 | **Service worker network-first cho mọi GET cùng nguồn gốc, cache chỉ là phương án offline; CẤM cache-first/stale-while-revalidate** | Tên asset không hash (vite.config.ts) và server trả `no-cache` + ETag (mục 11.3, lỗi thật 22.27). Cache-first sẽ giữ bản UI cũ mãi phía client — tái diễn đúng lỗi đó ở tầng mới. Network-first vẫn revalidate 304 rẻ như thường, chỉ dùng cache khi mạng hỏng. | Offline luôn hiển thị bản UI cũ hơn một phiên nếu server vừa đổi — chấp nhận được vì offline vốn không gọi được API. `sw.test.ts` khoá bất biến này. |
| D20.2 | SW **không chạm `/api`** (REST + WebSocket đi mạng trực tiếp); bỏ qua cả range request và request ngoài nguồn gốc | Chat phải đi mạng thật; SW chặn được REST nhưng không chặn WebSocket — tách hẳn hai lớp để không ai "cache giúp" dữ liệu hội thoại. | Không có offline queue cho tin nhắn gửi lúc mất mạng. |
| D20.3 | Không dùng `vite-plugin-pwa`/Workbox — viết tay `public/sw.js` (~60 dòng) + manifest tĩnh | Quy tắc 15.10: không thêm dependency không cần thiết. Plugin kéo cả Workbox runtime chỉ để làm network-first; file tay có test riêng bọc mọi nhánh. | Tự bảo trì chiến lược SW: mọi thay đổi phải qua `src/lib/service-worker.test.ts`. |
| D20.4 | Icon PWA sinh từ **cùng nguồn** `brand/bean.png` qua `gen-brand-assets.ts` (thêm `scale` cho maskable 75%) | Huy hiệu mascot là nguồn duy nhất của nhận diện; sinh thêm `pwa-192/512` (purpose `any`, nền be đặc) và `pwa-maskable-512` (nằm gọn vòng an toàn 80% của launcher Android). | Đổi mascot phải chạy lại `pnpm brand` — đã là luồng hiện có. Node distro không có strip-types nên script được chạy qua bản transpile `tsc` vào `node_modules/.cache`. |
| D20.5 | Đăng ký SW chỉ ở bản production (`import.meta.env.PROD`), sau `load`, lỗi nuốt thành `console.warn` | Dev server Vite không phục vụ `dist/sw.js`, và SW cache ở dev phá HMR; đăng ký lỗi (LAN http không secure context) không được làm sập chat. | Truy cập qua LAN IP bằng http sẽ không có PWA — cần TLS (reverse proxy) hoặc Tailscale, trùng khuyến nghị mục 23. |
| D20.6 | Precache đúng một file: `index.html` (shell) | Offline navigation phải nhận shell (app hiện lỗi API rõ ràng) thay vì trang lỗi trình duyệt. Asset/font vào cache runtime theo lượt dùng. | Lần offline đầu sau khi cài (chưa duyệt trang nào) có thể thiếu asset — shell vẫn hiện, font rơi về hệ thống. |

**Kiểm chứng:** `pnpm biome check` + `pnpm tsc --noEmit` + `pnpm vitest run`
(212 test, gồm 9 test chiến lược SW và 5 test đăng ký) + `pnpm build` xanh;
`curl` server thật xác nhận `/manifest.webmanifest` trả
`application/manifest+json`, mọi file PWA `no-cache`, `/api/*` vẫn 404 JSON.



## 21. LAN Access — bật/tắt truy cập mạng LAN từ UI (D21.x — 2026-11-07)

Bean thêm card **LAN Access** trong màn Cài đặt → Nâng cao: bật/tắt truy cập từ
mạng nội bộ (`web.bind`, `web.public_origin`, `web.allow_remote`) ngay trên UI,
thay vì sửa tay `bean.toml` rồi `beanctl restart`. Server tự dò IPv4 LAN bằng
trick UDP connect (không gửi packet), port giữ nguyên từ cấu hình đang chạy.

| # | Quyết định | Vì sao | Hệ quả đã chấp nhận |
|---|-----------|--------|---------------------|
| D21.1 | Ba khoá tầng B `web.*` được sửa từ UI **như một ngoại lệ có kiểm soát** so với M29 (tầng B CLI-only) | Người chủ dự án yêu cầu tùy chọn UI; sửa tay toml + restart mỗi lần đổi là ma sát vận hành thật. Bù bằng đúng lớp bảo mật của secrets: chỉ admin (RBAC), **step-up mật khẩu** (D19.5, dùng chung rate-limiter login), audit một event `config.set` cho mỗi khoá, hiệu lực sau `beanctl restart` (banner pending restart tái dụng). | Khoá tầng B khác vẫn CLI-only; REST `PATCH /api/settings` tiếp tục trả `403 cli_only` cho chúng. |
| D21.2 | Ghi **atomic cả ba khoá** qua `SettingsService::set_many` (một lượt `toml_edit`, validate một lần) | `Config::validate()` từ chối bind ngoài loopback khi `allow_remote = false` — ghi lẻ từng khoá luôn kẹt ở trạng thái nửa chừng. `set_many` toàn bộ hoặc không khoá nào. | `set_many` chỉ nhận khoá `bean.toml` (khoá state không cần atomic) — bị từ chối bằng error. |
| D21.3 | Khi **tắt** LAN, `public_origin` luôn về `http://127.0.0.1:{port}` — không bao giờ giữ IP LAN | Origin là lớp chống CSRF/CSWSH (mục 15.7); giữ IP LAN khi bind đã về loopback tạo cấu hình dư và gây hiểu nhầm nguồn sự thật. | `lan_ip` trong DTO GET vẫn hiển thị IP dò được (thông tin, không phải trạng thái). |
| D21.4 | Dò IP LAN bằng UDP connect tới 8.8.8.8/1.1.1.1 rồi đọc `local_addr()` — **không gửi packet**, không cần dependency | Kernel tự chọn đường ra; rẻ, chính xác cho trường hợp một NIC LAN phổ biến. Không dò được ⇒ **fail-closed** (422 `lan_ip_unavailable`), không bao giờ bind `0.0.0.0` mù. | Máy nhiều NIC sẽ chọn theo default route — đổi bind tay vẫn được qua `bean config set` như cũ. |
| D21.5 | LAN http **không mã hoá** — UI hiện cảnh báo rõ trong form bật; khuyến nghị reverse proxy TLS/Tailscale (mục 23) không đổi | Mục đích là tiện truy cập điện thoại/máy khác trong mạng nhà; người dùng tự chịu rủi ro mạng. | Mật khẩu phiên đi qua LAN dưới dạng cookie thường (chưa `Secure` vì origin http) — chỉ bật trên mạng tin cậy. |
| D21.6 | Guard origin (mục 15.7) nới thêm một đường: chấp nhận `Origin` khớp đúng `Host` của request khi **Host là IP literal** (loopback/RFC1918, IPv4/IPv6) — song song với cặp check `public_origin` cũ | Con gà–quả trứng thật: toggle LAN được thiết kế để **đổi** `public_origin`, nhưng guard lại bắt origin hiện tại phải khớp nó → bấm toggle qua `http://127.0.0.1:7878` khi `public_origin` là IP LAN bị 403. An toàn vì DNS rebinding (phòng thủ mục 15.7) **bắt buộc dùng domain** — browser chỉ gửi Host dạng IP khi người dùng tự gõ/đánh dấu; trang tấn công ở IP/port khác luôn có `Origin ≠ Host` (browser đặt Origin, không giả được); `Origin: null` bị từ chối. | Host domain dù Origin khớp vẫn bị chặn; so sánh scheme http/https + host IP + port (port mặc định theo scheme khi thiếu). |
| D21.7 | **Hot rebind listener web (2026-11-08):** sau khi `set_many` ghi đĩa, supervisor web (`run_web_supervisor` ở `bean-web`) swap listener lúc nóng — dừng listener cũ (graceful trần 2s rồi abort) → bind địa chỉ mới → cập nhật watch cell `web_listen` trong `WebState`; guard/handler đọc origin + bind hiệu lực **từng request** từ cell | Người dùng hỏi: "sao không làm luôn tự restart để cấu hình có hiệu lực ngay?" — restart nguyên tiến trình giết run agent đang chạy; swap listener giữ nguyên tiến trình, tab web tự nối lại WS + nạp lại bằng REST (cơ chế backoff + `Sync` có sẵn từ M10/M16). `RebindHandle` (mpsc + oneshot) là điểm DIP: `bean serve` cắm supervisor thật, test/nhúng không supervisor cắm `NoopRebind`. | Bind mới thất bại ⇒ khôi phục listener cũ (3 lần thử) và trả `restart_required = true` — cấu hình đã ghi đĩa, restart sẽ áp; người dùng phải mở URL mới sau đổi origin (tab đang ở origin cũ bị 403 rồi tự nối lại); banner pending restart đổi ngữ nghĩa từ heuristic `source != default` sang cờ `pending` (đĩa ≠ đang chạy) — hết nhiễu cũ với các khoá đã apply mà vẫn hiện banner |

**Kiểm chứng:** `cargo test --workspace` (mới có 2 test `set_many` ở bean-settings
và 6 test `/api/settings/lan-access` ở bean-web: 401, 403 admin, 401 sai mật
khẩu, ghi atomic + audit khi tắt LAN, enable fail-closed khi không dò được IP,
503 config_readonly) + `cargo clippy --workspace --all-targets -D warnings` +
`pnpm biome check` + `pnpm tsc --noEmit` + `pnpm vitest run` (217 test, gồm 5
test card LAN) + `pnpm build` xanh; test kiến trúc 600-dòng vẫn pass (handler
LAN tách riêng `rest_lan_access.rs`).

**Kiểm chứng D21.7 (2026-11-08):** bean-web có thêm test guard đọc origin nóng
(`send_modify` cell ⇒ origin cũ 403 / origin mới 200), test tích hợp supervisor
(swap A→B: A đóng, B phục vụ, cell cập nhật; apply vào port bị chiếm ⇒ Err,
B vẫn phục vụ), test `restart_required = true` khi `WebRebind` trả Err (file vẫn
ghi đĩa); `NoopRebind` thay `restart_required = false` cho mọi fixture cũ. Web:
`pnpm biome check` + `pnpm tsc --noEmit` + `pnpm vitest run` (217 test) +
`pnpm build` xanh; banner dùng cờ `pending` từ `SettingDto` (sinh lại bằng
`make types`).

## 22. Host mode toggle + shell đa nền tảng (D22.x — 2026-11-08)

Bean thêm hỗ trợ Windows cho `run_shell` host mode và card **Host mode** trong
Cài đặt → Nâng cao: bật/tắt `security.sandbox.mode = "host"` ngay trên UI, xác
nhận bằng **mật khẩu tài khoản OS** của tiến trình Bean — lớp xác nhận gắn với
máy, song song step-up mật khẩu Bean (D19.5).

| # | Quyết định | Vì sao | Hệ quả đã chấp nhận |
|---|-----------|--------|---------------------|
| D22.1 | Windows host shell = `cmd /C` (không PowerShell) | PowerShell 5.1 `-Command` trả exit 0 dù lệnh con lỗi → model đọc sai kết quả; `cmd.exe` luôn có mặt và truyền exit code đúng. Linux/macOS giữ `sh -c`. Helper `host_shell_args` tách theo `#[cfg]`, test riêng cho từng nhánh. | Cú pháp lệnh Windows theo cmd (quoting khác POSIX) — description tool ghi rõ nền tảng cho model. |
| D22.2 | Step-up = **mật khẩu tài khoản OS** của tiến trình Bean, xác minh per-platform: Linux `su <user> -c true` (mật khẩu qua **stdin**, không argv/env; exit khác 0 ⇒ sai — không khớp message locale), macOS `dscl . -authonly` (argv — duy nhất `dscl` nhận; lộ `ps` cục bộ khoảnh khắc gọi, chấp nhận trên máy cá nhân), Windows FFI `LogonUserW` (crate riêng `bean-osauth-win`) | Yêu cầu người chủ: xác nhận thứ hai gắn với máy thật; mật khẩu Bean (auth.toml) không chứng minh người gõ có quyền OS. Mật khẩu không bao giờ vào log/audit/argv ở Linux; sai mật khẩu dùng chung rate-limiter `ip:` với step-up D19.5 (ngưỡng 5, một bề mặt xác thực một bộ đếm). | `su` đọc mật khẩu từ stdin là hành vi của util-linux (đã ghi chú ở code; nếu nền tảng khác hành vi sẽ trả CommandFailed → 503, không khoá oan ai). |
| D22.3 | **Máy không đặt mật khẩu OS ⇒ bỏ qua step-up** (fail-open có chủ đích); **không xác định được trạng thái** (`passwd -S`/`dscl`/FFI lỗi) ⇒ fail-closed (GET hiện "cần mật khẩu", POST trả 503 `os_auth_unavailable`) | Máy cá nhân không khoá màn hình là cấu hình phổ biến — bắt nhập mật khẩu không tồn tại là ngõ cụt; ngược lại hạ tầng xác minh hỏng không được phép mở sandbox tường minh. | GET `/api/settings/host-mode` trả `os_password_required` = `has_password` khi inspect được, `true` khi không. |
| D22.4 | **No-op (mode đĩa đã bằng desired) → 200 `restart_required = false`, không hỏi mật khẩu** | Bấm Apply hai lần không nên dọa người dùng; check trước step-up. | — |
| D22.5 | Toggle **áp dụng lúc nóng qua watch cell** (D22.5b, hoàn thiện cùng ngày): `security.sandbox.mode` ghi đĩa qua `set_many`, rồi POST gửi `SandboxMode` mới vào `watch::Sender` trong `WebState`; tool `run_shell` đọc cell **mỗi lượt gọi** và risk tính lại theo từng call (`with_risk_fn`) — không restart, không đứt run đang chạy | Người chủ hỏi "sau khi switch thành công thì nên tự restart để tự chấp nhận luôn phải không?" — restart nguyên tiến trình giết run giữa chừng; nhưng `Sandbox` chỉ là struct cfg+path nên chỉ cần đổi `mode` nóng (D21.7 đã mở đường watch cell cho `web_listen`). `restart_required = true` chỉ khi không còn receiver (registry đã tháo — test/edge): cấu hình ghi đĩa, restart sẽ áp | CLI `chat`/`mcp` tạo cell riêng không ai swap — hành vi không đổi; toggle chỉ đổi `mode`, image/memory/timeout giữ nguyên |
| D22.6 | `unsafe` gói trong crate riêng `bean-osauth-win` (không inherit workspace lints `forbid(unsafe_code)`); `LogonUserW` + `LOGON32_LOGON_INTERACTIVE` là **đường duy nhất** xác minh mật khẩu Windows không đưa mật khẩu vào argv/env; CloseHandle ngay; GetLastError 1326/1327/1328/1330/1331/1332 → InvalidCredentials | Workspace cấm unsafe ở mọi crate khác; module doc của crate ghi rõ lý do được duyệt (quy tắc 0.8). Mọi call có `# Safety` comment. | Crate chỉ biên dịch trên Windows (`[target.'cfg(windows)'.dependencies]`); máy Linux/macOS không kéo dependency. |
| D22.7 | Test hermetic qua trait `OsAuth` (DIP): `bean serve` cắm `RealOsAuth`, test cắm `FakeOsAuth` (trạng thái đặt được, không đụng OS thật của máy CI) | Endpoint không được phụ thuộc nền tảng máy chạy test; LSP — mọi implementation thay thế lẫn nhau. | `inspect()`/`verify()` blocking luôn chạy qua `spawn_blocking` (mục 22.8). |

**Kiểm chứng:** `cargo test -p bean-security -p bean-web` (mới: test
`risk_follows_mode_cell` — flip cell ⇒ risk đổi ngay; `host_shell_args_uses_platform_shell`
+ 10 test `/api/settings/host-mode`: 401, 403 admin, GET pending, no-op bỏ qua
mật khẩu, sai mật khẩu + rate-limit lần 6, ghi host + **hot-swap thành công
`restart_required = false` + GET `running_mode` theo cell**, bỏ step-up khi máy
không mật khẩu, 401 thiếu mật khẩu, `restart_required = true` khi registry
không còn receiver, 503 config_readonly) + `cargo clippy --workspace
--all-targets -D warnings` + `cargo fmt --all` + `make types` +
`pnpm biome check` + `pnpm tsc --noEmit` + `pnpm vitest run` (222 test, gồm 5
test card Host mode — handler msw mirror hot-swap) + `pnpm build` xanh.

## 23. Updater — `bean update` + GitHub Releases (D23.x — 2026-11-08, milestone M30)

Bean cần cơ chế cập nhật "như phần mềm thật". Người dùng chủ **đã confirm**
(2026-11-08): phương án **A — GitHub Releases** + **tự restart sau khi cài**;
hai câu phụ lấy **mặc định**: chỉ check tay (không phone-home, không check định
kỳ) và chỉ nhận bản stable. Các điểm này là quyết định đã chốt, không mở lại.

| # | Quyết định | Vì sao | Hệ quả đã chấp nhận |
|---|-----------|--------|---------------------|
| D23.1 | Nguồn phát hành duy nhất: **GitHub Releases** của repo `vinhnxab/bean` (hằng `bean_update::GITHUB_REPO`, không cấu hình được ở v1). Người dùng chủ chốt phương án A | Không cần server riêng, miễn phí, `/releases/latest` có API chuẩn; đúng tinh thần self-hosted | Phụ thuộc GitHub (rate-limit 60 req/giờ/IP cho client chưa xác thực — dư cho check tay); muốn tự host sau này phải thêm `[update]` config — để mở |
| D23.2 | Artifact **một định dạng `.tar.gz` cho mọi nền tảng** (kể cả Windows — runner có bsdtar), binary `bean`/`bean.exe` ở cấp gốc archive. 5 target: linux x86_64/aarch64, macOS x86_64/aarch64, Windows x86_64. Tên phải khớp `platform_artifact()` — workflow release.yml và code là một cặp | Một đường giải nén, một bộ test; Windows zip phải kéo thêm crate `zip` nặng cho không lợi ích gì | Nền tảng khác (freebsd…) trả `None` → CLI/endpoint báo tải tay; thêm target = sửa cả hai phía |
| D23.3 | Toàn vẹn: tải kèm **`SHA256SUMS`** và so sha256 **trước** khi chạm binary cũ (khớp sai ⇒ bỏ, không ghi gì); trần tải 512 MiB; giải nén chặn đường dẫn tuyệt đối/`..` (tar-slip, test bằng header ustar dựng tay vì tar crate chặn sẵn lúc đóng gói). **Không ký GPG ở v1** | SHA256 chặn hỏng/tải dở; tar-slip là lớp tự vệ bắt buộc với archive từ mạng | Chưa chống được việc release bị thay bởi người có quyền push — chấp nhận rủi ro (một người quản lý repo); ghi rõ ở README nếu phát hành công khai |
| D23.4 | Thay binary an toàn: **Unix** copy vào cùng thư mục (`bean.new`) + chmod 0755 + `rename` đè — atomic, tiến trình đang chạy giữ inode cũ; **Windows** không ghi đè được exe đang chạy nhưng **đổi tên được**: `bean.exe` → `bean.exe.old`, đặt bản mới vào chỗ cũ, lỗi giữa chừng thì trả `.old` về chỗ cũ, `.old` thừa dọn ở lần update sau | `rename` giữa hai filesystem trả EXDEV nên phải copy vào cùng thư mục trước; mô tả trong mục 22 “hai tiến trình cùng binary” | `bean update` chạy an toàn ngay cả khi `bean serve` đang chạy — hiệu lực sau restart |
| D23.5 | **Tự restart sau khi cài** (người dùng chủ chốt): CLI tự tìm `scripts/beanctl` (đi ngược tối đa 6 cấp từ thư mục binary), thấy thì chạy `beanctl restart` (timeout 180s, kế thừa output), không thấy hoặc Windows thì in hướng dẫn tay; `--no-restart` để tắt | Khớp kỳ vọng “như phần mềm thật” và cách host mode vừa làm; beanctl là nơi duy nhất biết dừng/đóng đúng tiến trình (K27) | `beanctl` hardcode đường dẫn repo `/home/bean/dev/bean` — máy khác phải sửa script hoặc dùng `--no-restart` |
| D23.6 | **Check tay thôi**: không phone-home, không check định kỳ (mặc định người dùng chủ chọn). Hai đường vào: CLI `bean update [--check]` và nút “Kiểm tra bản mới” trong Cài đặt → Nâng cao → thẻ “Phiên bản & cập nhật” (`GET /api/update/check`, chỉ hỏi). **UI không self-update ở v1** — cài đặt là hành viDangerous-adjacent, giữ ở CLI có người nhìn | Một agent tự tải và thay binary của chính nó là đường tấn công trong chính hệ thống; người dùng phải ra quyết định | UI chỉ hiển thị kết quả check + hướng dẫn lệnh; test UI ghi nhận “không gọi endpoint lúc mount” |
| D23.7 | **Chỉ nhận bản stable**: dùng `/releases/latest` (GitHub loại sẵn draft/prerelease) và vẫn kiểm tra cờ `draft`/`prerelease` để không phụ thuộc hành vi bên ngoài. So phiên bản semver-đơn giản (`0.10.0` > `0.9.0`), bỏ tiền tố `v` khi **map** tag để đồng nhất với `CARGO_PKG_VERSION` (không sẽ render “vv0.2.0” ở UI) | Đơn giản, đúng nhu cầu; bản beta phải tự cài tay từ trang release | `-rc1` không bao giờ được đề xuất tự động — chấp nhận |
| D23.8 | Endpoint `GET /api/update/check`: admin-only khi RBAC bật (403 `admin_required`), không audit (GET không đổi dữ liệu); lỗi mạng/API → 502 `update_check_failed`, nền tảng chưa build → 422 `update_platform_unsupported`. Crate mới `bean-update` giữ toàn bộ logic GitHub/tải/verify/giải nén/ghi đè — CLI và web dùng chung | Lượt check tốn request mạng ra ngoài và lộ thông tin phiên bản — không thuộc role thường; SRP: logic update không nằm trong bin crate | `latest_version` trả tag không kèm `v` — i18n template tự thêm khi hiển thị |

**Kiểm chứng:** `cargo test -p bean-update` (13 test: so phiên bản, map/filter
release qua wiremock, tải + verify SHA256 kèm case artifact bị thay, giải nén
tar-slip bằng header ustar thô, ghi đè binary atomic, artifact theo nền tảng;
1 test `#[ignore]` gọi GitHub thật) + endpoint + CLI qua `cargo test
--workspace` + `make types` (generated `UpdateCheckDto.ts`) + web 228 test
(gồm 6 test thẻ Update: không gọi lúc mount, available/up-to-date/noArtifact,
lỗi 502, `notes` chứa `<script>` render nguyên văn dạng text) + `pnpm biome
check` + `pnpm tsc --noEmit` + `pnpm build` xanh.

## 24. Chạy tool song song cho nhóm Safe (D24.x — 2026-11-10, lộ trình chất lượng mục 5a)

Vòng lặp agent trước đây thực thi tool call **tuần tự** dù model phát nhiều call
trong một lượt. Với các tool đọc (`read_file`, `grep`, `glob`, `web_fetch`…)
điều đó chỉ làm chậm. Bật song song cho đúng nhóm an toàn, giữ chặt phần còn lại.

| # | Quyết định | Vì sao | Hệ quả đã chấp nhận |
|---|-----------|--------|---------------------|
| D24.1 | Chỉ tool tính ra `Risk::Safe` **liên tiếp** trong cùng lượt model được chạy song song (`partition_tool_calls`); tool `Confirm`/`Dangerous` luôn tuần tự, không xen vào giữa nhóm | Confirm cần người dùng duyệt từng thẻ — hai thẻ xác nhận song song là UX tệ; xen một call ghi vào giữa nhóm đọc phá giả định "call trước đã xong" của model khi viết call sau | Batch [safe, confirm, safe] chạy: 2 safe song song → confirm → 1 safe, đúng thứ tự tương đối |
| D24.2 | Trần cứng `MAX_PARALLEL_TOOL_CALLS = 4` bằng semaphore trong nhóm | Model có thể phát cả chục call; không chặn sẽ dồn hàng chục đọc file/grep lên máy cùng lúc | Trần cố định (chưa cấu hình được) — đủ cho máy cá nhân |
| D24.3 | Trạng thái chung của lượt (`transcript`, chống lặp, `loaded_skills`, `repeated_tool`) chuyển sang `Arc<tokio::sync::Mutex>`; găng RBAC/runtime-toggle/chống-lặp vẫn chạy tuần tự theo thứ tự call; `tool_call_count` chỉ do vòng lặp ghi | Giữ nguyên 100% luồng kiểm soát của `run_tool_call` thay vì tái cấu trúc 20 đường return; khoá chỉ giữ cho phần ghi đồng bộ, không giữ qua `.await` | Thứ tự hoàn tất trong nhóm không xác định — xử lý bằng D24.4 và kiểm thử theo-id thay vì theo-vị-trí |
| D24.4 | Context builder chuẩn hoá thứ tự tool result theo `tool_calls` của assistant (`context::stabilize_tool_order`) trước khi cắt ngân sách; result có id lạ giữ nguyên vị trí | DB ghi theo thứ tự hoàn tất; Anthropic ghép các `tool_result` vào một message `user` và khuyến nghị thứ tự khớp `tool_use` | UI lịch sử (REST) vẫn hiện thứ tự DB — thẻ tool tự ánh xạ theo id nên không ảnh hưởng |
| D24.5 | Lượt bị **huỷ** không cộng vào sổ chống lặp và không nhận gợi ý "thất bại 2 lần" | Huỷ là quyết định của người dùng, không phải lỗi của model; hai call giống nhau bị huỷ song song sẽ bị đếm thành 2 thất bại → gợi ý sai gắn vào result huỷ (bug thật bắt được trong test cancel) | Timeout vẫn tính là thất bại (giữ hành vi cũ — tool không xong việc dù không do model) |
| D24.6 | Kill-switch `[agent].parallel_safe_tools = true` (mặc định bật), settings tầng A | Hành vi vòng lặp thay đổi lần đầu sau M3 — cần nút tắt không cần build lại | Khoá declared Hot như các khoá `[agent]` khác nhưng hiệu lực ở lần restart kế (agent đọc snapshot config lúc khởi động — nhất quán với `agent.max_steps`) |

**Kiểm chứng:** `cargo test -p bean-core` 171 test (thêm: đo `max_active` chứng
minh 2 Safe chạy đồng thời, kill-switch chạy tuần tự, batch trộn Safe+Confirm
chỉ hỏi 1 xác nhận, 4 test phân nhóm, 3 test chuẩn hoá thứ tự; sửa test cancel
theo ngữ nghĩa mới) + `make check` xanh toàn phần. Flake `bean-scan` "Text file
busy" tái diễn 1 lần trong `make check` — đã ghi known-issues mục 4.

## 25. Kế hoạch có cấu trúc — tool `update_plan` (D25.x — 2026-11-10, lộ trình chất lượng mục 5b)

Nhiệm vụ dài nhiều bước dễ lạc hướng: model quên các bước còn lại hoặc làm trùng
bước đã xong. Thêm cơ chế todo/plan mà model tự cập nhật được, người dùng nhìn
thấy tiến độ lúc đang chạy — không phải đoán từ các thẻ tool rời rạc.

| # | Quyết định | Vì sao | Hệ quả đã chấp nhận |
|---|-----------|--------|---------------------|
| D25.1 | Tool `update_plan` (`Risk::Safe`, không chạm file/mạng/DB): model gửi **snapshot toàn bộ** danh sách bước mỗi lần gọi — không có API "thêm/xoá một bước"; giới hạn 1..=20 bước, tiêu đề 1..=200 ký tự (đếm theo **char** Unicode, không byte) | Snapshot ghi đè luôn khớp một nguồn chân lý duy nhất; model không phải ghi nhớ diff; trần chặn plan phình thành hệ thống quản lý công việc và vượt preview ~2.000 ký tự | Model lỡ bỏ bước cũ khi gửi lại thì kế hoạch mất bước đó — chấp nhận, vì đổi lại trạng thái luôn rõ ràng |
| D25.2 | Agent loop phát `RunEvent::Plan` qua `RunIo::on_plan` **trước khi** tool chạy; parse ở loop và tool dùng **một nguồn chân lý** `validate_steps` — kế hoạch vi phạm ràng buộc (rỗng, quá trần, tiêu đề sai) không bao giờ ra UI, tool trả lỗi rõ ràng cho model tự sửa | UI cập nhật tức thì không chờ tool xong; bug thật bắt được khi viết test: `parse_plan_steps` bản đầu chỉ kiểm schema, `steps: []` lọt qua và được phát ra UI | Parse hai lần (loop + tool) là chấp nhận có chủ đích — rẻ, và tool vẫn là chốt chặn cuối |
| D25.3 | Plan là **trạng thái sống theo run**, không ghi DB: Router lưu vào `ActiveRun` **trước khi emit**; `Sync` khi WS nối lại trả plan mới nhất trong `RunningInfo`; `final`/`error` xoá sạch | Plan chết cùng run — không phải dữ liệu lịch sử cần bền vững; reconnect không cần phát lại sự kiện, chỉ cần snapshot | Tab mở giữa chừng thấy plan nhưng xem lại lịch sử (REST) không thấy — đúng ý, lịch sử giữ cặp tool_use/tool_result chuẩn |
| D25.4 | Tool đăng ký **luôn bật**, không thuộc group `[tools].enabled` — đăng ký trực tiếp trong `build_registry` | Plan là bộ phận của vòng lặp agent (như system prompt), không phải năng lực tùy chọn; tắt nhầm làm model mất khả năng tự tổ chức | Không tắt được riêng tool này — chấp nhận vì Safe và vô hại |
| D25.5 | Kênh hiển thị: web thẻ kế hoạch (progress `x/y`, bước done gạch ngang, bước đang làm spinner); CLI và Telegram **bỏ qua** sự kiện Plan; eval runner no-op | CLI/Telegram là dòng chữ tuần tự — in plan mỗi lần cập nhật thành spam; web là kênh chính cho nội dung sống | Người dùng Telegram không thấy plan — giảm dần khi cần, giữ log tool như cũ |
| D25.6 | UI dedupe event theo nội dung snapshot (`plan:{run_id}:{JSON.stringify(steps)}`) trong danh sách 500 key gần nhất; case `plan` **thay toàn bộ** `run.plan` | WS lag/broadcast lặp không được nhân đôi bước; snapshot ghi đè đúng nghĩa | Hai snapshot liền kế giống nhau byte-để-byte bị nuốt — vô hại vì nội dung đã hiển thị rồi |

**Kiểm chứng:** `cargo test -p bean-tools` (5 test plan: parse hợp lệ, sai
schema/ràng buộc → None, trần 200 ký tự theo char, tóm tắt đếm đúng) +
`cargo test -p bean-core --test agent_loop` (2 test mới: plan hợp lệ phát qua
`on_plan` và giữ cặp tool_use/tool_result trong lịch sử; args sai không phát) +
web 233 test (chat store 3 test plan: ghi đè/final xoá, dedupe, `applySync`
khôi phục; PlanCard render) + `pnpm tsc` + `biome check` + `pnpm build` xanh.
`make check` dừng duy nhất ở gate `git diff` của `make types` vì generated
chưa commit — hết khi commit generated cùng code.

**Bug thật bắt được khi kiểm chứng với model thật (2026-11-10):** model gọi
`update_plan` đúng 4 lần (audit log), server phát sự kiện đúng, nhưng thẻ kế
hoạch không hiện — `parseServerMessage` ở `web/src/api/ws.ts` là **whitelist
tay** ở biên client và thiếu `case "plan"`, `default` nuốt im lặng. Lỗi cùng
lớp với "match enum exhaustive phải vá hết mọi chỗ": thêm variant mới phải vá
luôn biên xác thực TS. Vá + test regress tại biên (plan hợp lệ qua, bước sai
`status`/thiếu field bị loại). Bài học: test store gọi thẳng
`applyServerMessage` nên không chặn được drift ở biên — mọi variant mới của
`ServerMsg` phải có test qua `parseServerMessage`.

## 26. Checkpoint/rollback workspace (D26.x — 2026-11-11, lộ trình chất lượng mục 5c)

Model ghi nhầm file, xoá nhầm nội dung trong lúc làm việc dài là rủi ro thường
gặp nhất với role Developer. Một lượt có thể chứa nhiều tool ghi; người dùng
không có cách nào quay lại trạng thái trước đó ngoài sửa tay. Thêm checkpoint
tự động + tool `rollback_workspace` để mọi lượt ghi luôn có đường lui.

| # | Quyết định | Vì sao | Hệ quả đã chấp nhận |
|---|-----------|--------|---------------------|
| D26.1 | Snapshot **thuần** (copy file), không git-based: chụp vào `data.dir/checkpoints/<run-id>/` rename atomic qua `<id>.partial` | Workspace nằm trong repo thật của người dùng; git-based có nguy cơ đụng index/stash của họ; parallel chỉ chạy Safe tool nên không có đua ghi | Snapshot không nén — trần `max_workspace_mb` chặn workspace lớn; đỡ phức tạp hơn nhiều so với git plumbing |
| D26.2 | Capture **một lần/lượt**, hook trong agent loop **sau khi** policy/confirm cho phép tool đầu tiên `risk != Safe`; run thuần đọc không chụp | Chi phí 0 cho đa số lượt (đọc web, tìm kiếm, hỏi); checkpoint chỉ cần thiết khi sắp có ghi | Thay đổi của tool Safe trước tool ghi đầu tiên trong lượt không nằm trong snapshot — chấp nhận, Safe không phá huỷ |
| D26.3 | Snapshot nằm ở `data.dir/checkpoints/` — **ngoài jail workspace** | Model không đọc/xoá được dấu vết rollback qua file tools; restore không bị model phá | Thêm một thư mục cần backup cùng `data.dir` (đã nằm trong backup chuẩn) |
| D26.4 | Capture fail (đĩa đầy, workspace vượt trần) ⇒ **từ chối tool ghi** với thông báo rõ ràng cho model | An toàn trước tiện nghi: không bao giờ ghi mà không có đường lui | Lượt chỉ đọc vẫn chạy bình thường; lượt ghi phải chờ người dùng giải phóng đĩa hoặc tăng trần |
| D26.5 | `rollback_workspace` là `Risk::Confirm` — luôn hỏi, không có tuỳ chọn "cho phép trong phiên"; chạy dưới scheduler (không người duyệt) bị từ chối tự động theo mục 14 | Rollback là hành động phá huỷ (xoá/ghi đè file); mức cao nhất sau Dangerous phù hợp hành động hoàn tác | Người dùng phải bấm duyệt mỗi lần — đúng ý, không ai muốn hoàn tác không chủ đích |
| D26.6 | Prompt confirm rollback được **enrich danh sách thay đổi thật** đo tại thời điểm hỏi (pattern giống plan tool D25) | Model không thể che giấu những gì sẽ bị hoàn tác; người dùng quyết định trên dữ liệu thật | Danh sách có thể đổi giữa lúc hỏi và lúc duyệt — chấp nhận, restore lại đo lại và báo số liệu thật |
| D26.7 | Phạm vi: rollback **chỉ về checkpoint của lượt hiện tại** — không phải máy thời gian nhiều tầng | Giữ phạm vi nhỏ: nhu cầu thật là "hoàn tác vừa ghi nhầm", không phải duyệt lịch sử phiên | Muốn về trạng thái phiên trước phải dùng backup/kiểm soát phiên của người dùng — ghi rõ trong docs |
| D26.8 | Mặc định `[security.checkpoint] enabled=true, keep=10, max_workspace_mb=200`; tắt thì tool `rollback_workspace` không được đăng ký | Bật mặc định vì đây là lưới an toàn; `keep` trần chi phí đĩa; tắt là quyết định tường minh | Workspace gần 200MB bị từ chối ghi — người dùng tăng trần hoặc tắt, đều có log |
| D26.9 | Restore **copy-then-delete**: file trong checkpoint được copy về, file sinh sau checkpoint bị xoá; không restore đích danh file ngoài workspace | Crash-safe: chít giữa chừng thì có file mới hoặc file cũ, không lẫn nửa vời | Symlink trong workspace được bỏ qua khi chụp (không theo ra ngoài jail) — chấp nhận, file tools cũng không tạo được symlink |

**Giới hạn đã biết (ghi ở `bean.example.toml`):** `run_shell` ở host mode có
thể ghi ra ngoài workspace — checkpoint không che được những thay đổi đó.
Docker mode không có lỗ hổng này vì shell bị nhốt trong container chỉ mount
workspace.

**Kiểm chứng:** `bean-security` 5 unit test (chụp, restore, trần dung lượng,
prune keep, proptest cây file ngẫu nhiên không panic và round-trip đúng) +
`bean-core` 4 integration test (checkpoint_flow: rollback trả workspace về
trước khi ghi; chưa có gì thay đổi thì trả lời rõ ràng; checkpoint tắt thì
tool ghi vẫn chạy và không tạo thư mục; rollback dưới scheduler bị từ chối) +
E2E binary thật `rollback_restores_workspace_in_real_binary` (write_file duyệt
→ rollback_workspace duyệt → file sinh sau checkpoint bị xoá, snapshot nằm
`data.dir/checkpoints`, tool result qua REST báo khôi phục). Workspace test
984 pass, `make check` xanh.

## 27. Hiển thị diff cho `write_file`/`edit_file` khi duyệt (D27.x — 2026-11-11, UX duyệt hành động)

Confirm quá nhiều gây mỏi (K1-followup), nhưng xác nhận là rào cản an toàn — không
thể bớt tần suất. Hướng khác: giảm **chi phí mỗi lần duyệt** — người dùng thấy
nguyên văn thay đổi (diff) thay vì đọc `content=<toàn bộ file>` trong preview.

| # | Quyết định | Vì sao | Hệ quả đã chấp nhận |
|---|-----------|--------|---------------------|
| D27.1 | Diff tính **backend**, nhúng vào **prompt xác nhận** (pattern D26.6) — không thêm trường mới trong WS API | Thẻ confirm render `confirm.prompt` nguyên văn; kiểu này web/Telegram/CLI cùng hưởng, không đổi hợp đồng WS | Telegram/CLI hiển thị diff dạng văn bản thuần, không có màu |
| D27.2 | `Tool` thêm method default `confirm_details(&self, workspace, args) -> Option<String>` (pattern `describe`/`marks_untrusted`); `TypedTool` thêm builder `.confirm_details_fn(...)` | Chỉ tool có chi tiết mới override; 25+ tool cũ không đổi một dòng, không đụng `call` | `None` ⇒ agent loop rơi về preview `k=v` cũ — không đo được không làm hỏng gì |
| D27.3 | Có `confirm_details` thì prompt **thay thế** preview `k=v` (không nối tiếp) | `args_preview` ghép `content=<toàn bộ>` khiến content hiện hai lần — chống lại chính mục tiêu giảm nhiễu | Prompt vẫn giữ tên tool đứng đầu để biết tool nào đang được duyệt |
| D27.4 | LCS DP với prefix/suffix trim + trần 1.000.000 ô; vượt ⇒ fallback "thay toàn bộ đoạn giữa" + đầu bản mới | File lớn không được làm treo confirm; trần ô chặn cả RAM lẫn thời gian | Fallback không hiển thị dòng bị xoá — người dùng vẫn thấy nội dung mới sẽ ghi |
| D27.5 | Prefix/suffix giữ trong dãy op dạng `Equal` (tham chiếu, không tốn DP) để hunks có **context thật**; header hunk `@@` không tính vào trần 50 dòng | Hunk không context là diff vô dụng — người dùng không định vị được thay đổi; bug thật bắt được ở bản đầu (context biến mất sau trim) | Trần đếm dòng nội dung, không đếm metadata |
| D27.6 | `write_file` details: đọc file **tại thời điểm hỏi** — có sẵn ⇒ "ghi đè (N → M dòng)" + diff; `NotFound` ⇒ "tạo file mới"; nhị phân ⇒ note; lỗi khác ⇒ `None` | Trạng thái file quyết định hình thức đúng nhất; đo muộn tránh diff lệch với file thật | File có thể đổi giữa lúc hỏi và duyệt — checkpoint (D26) là lưới an toàn, diff chỉ mang tính trình bày |
| D27.7 | `edit_file` details: đếm `old` xuất hiện — ≠ 1 ⇒ cảnh báo trước lỗi (không diff); = 1 ⇒ mô phỏng `replacen` + diff | Người dùng không duyệt mù một hành động sẽ thất bại; model đọc cùng prompt nên tự sửa trước | Đếm trên file tại thời điểm hỏi — race nhỏ chấp nhận như D27.6 |
| D27.8 | UI colorize bằng `<span>` màu token (`--live` thêm, `--alert` xoá, mực mờ cho header/hunk), chỉ tô từ cặp header chuẩn `--- a/`+`+++ b/`; React tự escape, KHÔNG `dangerouslySetInnerHTML` | Mục 12.3: nội dung model là không tin cậy; màu giúp quét nhanh +/- | Phần mô tả trước header không tô — nội dung người dùng/agent có thể bắt đầu `-` (bullet) và bị tô oan |
| D27.9 | Trần 50 dòng hiển thị + note "… (còn N dòng diff nữa)"; không cấu hình | Thẻ confirm phải gọn (mục 12.1 — một màn hình, không cuộn trang) | Trọn vẹn diff vẫn xem được qua output tool sau khi duyệt (`GET /api/messages/:id`) |

**Kiểm chứng:** `bean-tools` 9 test `diff.rs` (giống hệt, chỉ khác newline, file mới,
đổi giữa file có context + số dòng, 2 hunk, cắt trần + note, fallback file quá lớn
không treo, tiếng Việt + emoji, thay trong dòng) + 9 test `confirm_details` (fake
`WorkspaceFs`: tạo mới/ghi đè/nhị phân/lỗi I/O/thiếu args/old không duy nhất/wire qua
tool thật) + `bean-core` 2 integration test (prompt chứa `+dòng mới`, không còn
`content=`; cảnh báo `old` xuất hiện 2 lần) + web 3 test `ConfirmCard` (màu dòng
+/−/header; phần mô tả trước diff không tô; prompt không diff không sinh span).
`make check` xanh.

## 28. Reflection trì hoãn đến lượt kế tiếp — tín hiệu phàn nàn (D28.x — 2026-11-13, lộ trình chất lượng K16)

Learning loop M15 tạo draft ngay khi run đủ điều kiện; phản hồi sửa sai của người
dùng ở lượt sau chỉ đến khi draft đã thông báo — không thu hồi được. K16 chọn
phương án (b): reflection vẫn chạy ngay (giữ nguyên chi phí/scheduling), nhưng
kết quả chờ lượt kế tiếp **cùng phiên** xác nhận không tiêu cực mới thành draft.

| # | Quyết định | Vì sao | Hệ quả đã chấp nhận |
|---|-----------|--------|---------------------|
| D28.1 | Candidate lưu trong `.state.json` (trường `pending: Vec<NewSkillDraft>`, `#[serde(default)]`) thay vì bảng SQLite mới | State draft đã bền qua restart ở file này (rate limit); không thêm bảng/migration cho dữ liệu ít (≤ 1 candidate/phiên) | File nhỏ đọc/ghi atomic mỗi lần đổi; state cũ không có trường vẫn đọc được |
| D28.2 | `looks_like_complaint` khớp theo **cụm từ** đã liệt kê (VN+EN), lowercase substring — không LLM, không sentiment API | Tín hiệu rẻ, deterministic, test được; bỏ nhầm chỉ mất một candidate (an toàn lệch về phía không làm phiền) | “chưa thấy sai ở đâu cả” chứa “sai” nhưng không khớp cụm từ nào — đã có test chốt hành vi |
| D28.3 | Chỉ lượt kế tiếp **cùng phiên** mới thăng hạng (`take_pending_proposals(session_id)`); candidate của phiên khác giữ nguyên | Đề xuất sinh từ quy trình của phiên đó; phiên khác không có ngữ cảnh để “xác nhận không tiêu cực” | Người dùng không quay lại phiên thì candidate nằm chờ vô hạn — chấp nhận, kích thước nhỏ |
| D28.4 | Phản hồi tiêu cực ⇒ **bỏ vĩnh viễn** + audit `learning_candidate_discard` (pattern K19, args `{session_id, count, outcome}`) | Người dùng vừa chê kết quả của chính quy trình sẽ được đề xuất — đề xuất đó chắc chắn không muốn | Không hỏi lại; muốn có lại phải làm task tương tự đủ điều kiện lần nữa |
| D28.5 | Cooldown tick tại thời điểm reflection (`last_proposal_at = created_at` của candidate), không tại lúc thăng hạng | Promote có thể đến muộn tuỳ ý; tick muộn sẽ kéo dài chu kỳ đề xuất vô định | Hai reflection gần nhau vẫn bị cooldown chặn đúng như thiết kế cũ |
| D28.6 | Validate **rẻ** khi lưu candidate (kebab-case, reason 1–500, source, RFC3339); validate **đắt** (skill tồn tại, nội dung không đổi) chỉ chạy lúc thăng hạng qua `create_draft`; lỗi thăng hạng chỉ bỏ candidate + warn | Lỗi lúc lưu không được phép làm hỏng lượt người dùng đang chạy; lỗi lúc thăng hạng không được phép làm hỏng lượt kế tiếp | Candidate xấu có thể nằm tới lượt kế mới bị phát hiện — chấp nhận, chỉ mất một candidate |
| D28.7 | Take/discard trên state rỗng **không ghi file**; trả `Err` trước khi mutate nếu state lỗi | Hàm chạy ở đầu mọi lượt — ghi vô ích mỗi lượt tạo file trong CWD của mọi tiến trình (bug thật: `make check` làm bẩn `crates/bean/skills/`); lỗi state không được tự “sửa” bằng ghi đè | Không có — hành vi đúng nguyên thủy, bản đầu thiếu nhánh rỗng |
| D28.8 | Reservation giữ lại khi lưu candidate thành công (giữ nguyên ngữ nghĩa giữ sau `create_draft` cũ); chỉ release khi `Ok(None)`/`Err`/lưu thất bại | Candidate đã chiếm cooldown; nếu release thì reflection có thể chạy lại ngay lượt sau và sinh trùng | Thất bại lưu candidate vẫn release như cũ |

**Kiểm chứng:** `bean-skills` 10 test (roundtrip FIFO theo phiên, sống qua reload,
validate rẻ + thăng hạng qua `create_draft`, hồi quy không ghi file khi rỗng);
`bean-core` learning 12/12 (`complaint_discards_candidate_permanently`,
`candidate_survives_router_rebuild`, `slash_command_does_not_promote_candidate`,
luồng 2 lượt promote sau phản hồi trung tính…); eval fake + real thêm
`followup_prompt` (luồng 2 lượt, chấm `final_contains` ở lượt cuối); E2E
`learning_draft_approval_roundtrip_in_real_binary` mở rộng (run 1 không
Notification, run 2 Notification trước Final). `make check` xanh, CI 4/4 tại
`d5cd0a0`.

**Race đã biết (chấp nhận, có comment trong code):** reflection của lượt N chạy
song song với đầu lượt N+1 — nếu chưa kịp lưu thì candidate chỉ chờ sang lượt
N+2, không mất. Test/eval chờ `wait_pending`/`wait_for_pending` trước khi gửi
lượt kế tiếp.

## 29. Restart trong ứng dụng — banner + `POST /api/system/restart` (D29.x — 2026-11-24, milestone M31)

Mỗi khi thay đổi khoá tier B (`apply = restart`) hay cài bản mới qua `bean update
--no-restart`, người dùng phải SSH gõ `scripts/beanctl restart` — chậm và dễ quên.
M31 làm nút restart kiểu Ubuntu: UI hiện banner khi có thứ chờ restart, bấm
"Khởi động lại ngay" là Bean tự tắt êm rồi chạy lại; "Để sau" chỉ ẩn banner.

| # | Quyết định | Vì sao | Hệ quả đã chấp nhận |
|---|-----------|--------|---------------------|
| D29.1 | Restart in-process: handler gửi tín hiệu qua kênh `mpsc` tới select-loop của `serve` → graceful shutdown đầy đủ (router → web/telegram/scheduler/MCP/Chrome) → `exec` lại chính binary với argv gốc | Dùng lại đường tắt êm đã có của SIGTERM, không có đường tắt riêng để bảo trì; `exec` giữ PID nên chạy đúng cả dưới systemd user unit (journald viết tiếp, `StartLimit` không đếm) lẫn `nohup` trên box không supervisor | Windows không có `exec` — banner chỉ trả lỗi chung; restart Windows vẫn qua beanctl/tay |
| D29.2 | 409 `run_active` khi còn run đang chạy; không tự chờ hay huỷ hộ | Restart giữa run để lại cặp tool_use/tool_result hỏng trong lịch sử (lỗi phổ biến mục 22.1); tự huỷ hộ là thay đổi ý định người dùng | Người dùng phải Dừng (hoặc `/stop`) trước — banner không tự bấm hộ |
| D29.3 | Admin-only, **không** step-up mật khẩu | Restart ảnh hưởng khả dụng chứ không lộ secret, không đổi cấu hình; đồng bộ `set_tool_enabled` | Ai có cookie admin gây downtime — chấp nhận vì hệ thống một người dùng |
| D29.4 | Banner tổng hợp từ **hai nguồn** trong `GET /api/status` (`restart.required/reasons`): khoá `apply = restart` lệch đĩa (so giá trị hiệu lực với giá trị đang chạy, D21.7) + marker `data.dir/update-pending.json` do `bean update` ghi khi restart không chắc thành công | Một điểm duy nhất để UI hỏi; marker giải khoảng lặng giữa "đã cài" và "đã restart" của M30 | Lý do là chuỗi định dạng sẵn — đổi wording server là UI đổi theo, không cần sửa client |
| D29.5 | `serve` xoá marker lúc boot thành công | Boot xong = bản mới đang chạy, "chờ restart" hết nghĩa | Boot hỏng giữa chừng thì marker còn lại — banner vẫn hiện, đúng thực tế |
| D29.6 | `ProcessRestart` là trait riêng (DIP, đối xứng `WebRebind`): `serve` cắm handle thật, test/môi trường nhúng dùng `NoopRestart` | Test web không được exec tiến trình; cùng hình dạng với các handle runtime khác | — |
| D29.7 | "Để sau" chỉ ẩn banner phía client (`sessionStorage`), xoá cờ khi `required` về false | Trạng thái server là nguồn sự thật; người dùng chỉ trì hoãn, không "xác nhận đã đọc" phía server | Mở tab mới lại thấy banner — chấp nhận, đó là hành vi mong muốn |

**Kiểm chứng:** `bean-web/tests/restart_rest.rs` 7 test (401/403/CSRF, 409
`run_active` với run thật chờ confirm, 409 `restart_pending`, 202 + handle nhận
đúng một lần gọi, status sạch/lý do marker+config); `bean-update` marker 6 test;
UI `RestartBanner.test.tsx` 5 test (ẩn/hiện + lý do, "Later" ẩn + không gọi POST,
202 → "Restarting…" khoá nút, 409 `run_active` hiện cảnh báo). `make types` sinh
`RestartStatusDto`/`RestartResponse`, `make check` xanh.

## 30. Loại bỏ SQLite hoàn toàn — PostgreSQL là store duy nhất (D30.x — 2026-12-06, milestone M33)

M32 đưa PostgreSQL (sqlx async + pgvector) vào làm store chính nhưng vẫn giữ SQLite
làm fallback, tức `bean-memory` phải duy trì **hai** bản cài đặt trait `Store` song song.
Việc migration 1.946 hàng sang PG (giai đoạn A) đã chạy thật và prod chuyển hẳn sang PG
(`BEAN_PG_URL` trong `secrets.env`); SQLite fallback lúc này chỉ còn chi phí: hai bộ
contract test, hai luật giữ đồng bộ ngữ nghĩa (K7), và crate `rusqlite`/`libsqlite3-sys`
trong cây dependency. M33 xoá hẳn SQLite khỏi Bean.

| # | Quyết định | Vì sao | Hệ quả đã chấp nhận |
|---|-----------|--------|---------------------|
| D30.1 | Xoá crate nội bộ `sqlite/` khỏi `bean-memory` (toàn bộ `q_*.rs`, `command.rs`, `worker.rs`, `inner.rs`, `migration.rs`); `PostgresStore` là bản cài đặt **duy nhất** của trait `Store` | Một nguồn sự thật — không còn chi phí giữ đồng bộ ngữ nghĩa hai store (K7) và không còn driver blocking trong async runtime | Không còn chế độ chạy không cần server DB — `bean serve` yêu cầu PostgreSQL từ đây (README ghi rõ) |
| D30.2 | `rusqlite` rời khỏi dependency production (`sqlx` chỉ còn là dev-dependency của `bean` cho E2E dựng DB); `cargo tree -i libsqlite3-sys` phải **rỗng** | Lỗi K3/K4 bẩm sinh của SQLite (worker blocking, FTS chặn writer) mất theo driver; giảm bề mặt supply-chain | Test có thể cần cluster PG cục bộ (port 5434); test thiếu PG tự skip theo guard sẵn có |
| D30.3 | Giữ nguyên cấu trúc tổ chức code như sqlite: thư mục `postgres/` cắt theo **nhóm nghiệp vụ** (`q_session`, `q_message`, `q_bw` + `q_bw_project`/`q_bw_task`/`q_bw_note`…), test kiến trúc (`tests/architecture.rs`) chấm trần 300 dòng/query file | Repo dễ nhìn như sqlite cũ — mỗi nhóm một ranh giới đọc; trần dòng buộc tách file trước khi phình | Trait impl của PG phải nằm trọn một block nên `q_bw.rs` giữ trait impl làm **facade delegation mỏng**, SQL thật nằm ở file nhóm (hàm tự do nhận `&DbPool`) |
| D30.4 | `memory_search` của PG chỉ tìm bảng `memories` (plainto_tsquery) — **không** tìm lại lịch sử message như sqlite FTS5 cũ | messages trong PG chưa có cột/cấu hình FTS; search lịch sử từng là nguồn nhiễu K5 | K8 (chuẩn hoá per-source) không còn ý nghĩa khi chỉ còn một nguồn; vector/pgvector là hướng thay thế sau này khi có bằng chứng nhu cầu |
| D30.5 | Khác biệt Unicode: PG `LOWER()` là Unicode-aware nên sqlite workaround `bean_lower` (K7) **không cần** bản PG; tìm "TỔNG" vẫn thấy "tổng" | Cùng ngữ nghĩa với MemoryStore mà không cần hàm scalar | — |
| D30.6 | `scripts/wipe-history.sh` viết lại cho PG: backup `pg_dump` trước, `UPDATE scheduled_tasks SET session_id = NULL` (FK không CASCADE) trước khi DELETE messages/sessions | `scheduled_tasks.session_id` là FK **không** CASCADE — xoá sessions trực tiếp vi phạm khoá | messages + confirm_log xoá theo CASCADE |

**Kiểm chứng:** `cargo check --workspace --all-targets` 0 error/0 warning; contract test
PG 34/34 + architecture 7/7 (trần 300 dòng); `cargo tree -i libsqlite3-sys` rỗng;
E2E `m16_e2e` chạy trên PG thật (mỗi test một DB `bean_e2e_*` riêng, tự dọn); prod
chuyển qua PG trước đó với 1.946 hàng migrated (sessions=55, messages=1.284).

## 31. Hybrid search pgvector — embedding NIM + FTS (D31.x — 2026-12-07, milestone M34)

Người dùng chuyển sang PostgreSQL ở M33 chính là để dùng pgvector. M34 nhúng embedding
khi lưu ghi nhớ/tin nhắn và tìm cosine kết hợp FTS trong `memory_search`. Provider
embedding: trong 3 profile đang dùng (OpenRouter, NVIDIA NIM, AMD tokenlab) chỉ NIM có
endpoint `/embeddings` (kiểm chứng thật 2026-12-07); model `nvidia/nemotron-3.5-embed-1b`
trả đúng 2048 chiều và là **asymmetric** — bắt buộc `input_type: "query"|"passage"`.

| # | Quyết định | Vì sao | Hệ quả đã chấp nhận |
|---|-----------|--------|---------------------|
| D31.1 | `[embedding]` section riêng trong `bean.toml` (enabled/base_url/model/api_key_env/dimensions/max_text_chars/search_history), **mặc định tắt**; key đọc theo quy tắc mục 15.6 (biến env riêng, validate chặn trùng biến LLM/web_search/telegram) | Tính năng tối ưu, không phải điều kiện sống của Bean; tắt mặc định để CI/máy không pgvector không vỡ | Ai muốn dùng phải bật tường minh + có key; `bean.example.toml` ghi đủ 3 điều kiện bật |
| D31.2 | Cột `embedding vector(2048)` cứng trong migration, `[embedding].dimensions` bị validate chặn đúng 2048; đổi model khác chiều cần migration mới | Mismatch chiều là lỗi lúc INSERT khó đọc — chặn sớm ở tầng cấu hình | Model nemotron-3.5-embed-8b (4096 chiều) không dùng được nếu không viết migration mới |
| D31.3 | Embedding là **best-effort tuyệt đối**: probe cột qua `information_schema` cache 1 lần (fail-open khi thiếu pgvector), lỗi nhúng/sai chiều chỉ log warn — `memory_save`/`append` vẫn thành công, search tự quay về FTS thuần | Ghi nhớ không bao giờ được phụ thuộc embedder (provider chết = mất chức năng ghi nhớ là không chấp nhận); nhúng message là fire-and-forget sau commit | Hàng chưa kịp nhúng (vector NULL) chỉ tìm được qua FTS cho tới khi nhúng lại |
| D31.4 | Điểm chuẩn hoá **per-source**: vector hit = `sim/best_sim`; FTS-only = 1.0 khi vector không có kết quả nào, 0.5 khi vector có — giữ hợp đồng `MemorySearchHit.score` ("1.0 = liên quan nhất của nguồn") | FTS của PG không có điểm liên quan (ORDER BY created_at); không chuẩn hoá thì hai nguồn không so được | Hit FTS-only (ghi nhớ chưa kịp nhúng) luôn nằm dưới vector hit khi vector chạy |
| D31.5 | **Không** tạo index HNSW ở M34 — exact cosine (sequential scan). HNSW của pgvector chặn cột `vector` tối đa **2000 chiều** (lỗi thật khi migrate DB test), 2048 của model là yêu cầu cứng; đường nâng cấp khi dữ liệu lớn là index biểu thức `embedding::halfvec` (pgvector ≥ 0.7, tới 4000 chiều, tìm gần đúng) | Quy mô cá nhân (nghìn hàng) exact scan là đủ nhanh; tránh phụ thuộc phiên bản pgvector cho index | Search vector là full scan — nếu kho ghi nhớ lên trăm nghìn hàng sẽ chậm thấy và phải sang halfvec |

**Lỗi thật bắt được khi làm M34** (đã sửa, có test): (1) migration đầu tiên tạo HNSW trên
cột 2048 chiều — PG từ chối `column cannot have more than 2000 dimensions for hnsw
index`, vỡ toàn bộ leg PG test; (2) `search_vector_candidates` chọn bảng theo
`exclude_session.is_some()` — tìm messages không loại lượt thì quét nhầm bảng
`memories`; (3) bind NULL cho `session_id = $2` trong điều kiện K5 là NULL trong logic
ba giá trị ⇒ `NOT (NULL AND …)` = NULL ⇒ lọc mất toàn bộ hàng khi không yêu cầu loại
lượt. Cả ba được chặn bằng test: hybrid xếp hạng theo cosine (vượt FTS recency), K5
loại lượt đang chạy, FTS-only fallback khi embedder sập.

**Kiểm chứng:** `make check` xanh (fmt, clippy `-D warnings`, workspace test, types,
biome, tsc, vitest, build web); leg PG thật + pgvector 43/43 (gồm 5 test hybrid mới:
FakeEmbedder deterministic 2048 chiều); test NIM thật opt-in `real_embedding` 2/2
(`--ignored`, trả đúng 2048 chiều, thiếu key gợi ý tên biến); `make audit` sạch.

## 32. Tool `system_status` — snapshot trạng thái Bean cho agent con (D32.x — 2026-12-09, M22)

Diễn tập đa agent cho thấy role `monitor`/`it-security` không có đường đọc dữ liệu nội bộ
(uptime, token hôm nay, kênh đang chạy) — `/api/status` là REST của UI, agent con không gọi
được. Thêm tool `system_status`:

| # | Quyết định | Lý do | Đánh đổi |
|---|-----------|--------|---------------------|
| D32.1 | Tag `infra-read`, `Risk::Safe`, đăng ký **vô điều kiện** (như `update_plan`); ai thấy tool do RBAC quyết | Chỉ đọc snapshot; quyền xem dữ liệu vận hành là chuyện của role, không phải xác nhận thủ công | Role không có tag không thấy tool — đúng fail-closed M21 |
| D32.2 | Dữ liệu **nội bộ lõi** nên KHÔNG bọc `<untrusted_content>`, không bật `untrusted_seen` (khác billing/marketing) | Số liệu của chính Bean không phải nội dung ngoài lõi (mục 15.4); bật cờ sẽ vô hiệu hoá "cho phép trong phiên" vô nghĩa | Tool trả nội dung ngoài lõi sau này phải bọc riêng — test hồi quy `marks_untrusted` chặn |
| D32.3 | Nguồn dữ liệu tách trait `SystemStatusSource` (DIP); bản thật ở bin `bean` (`status_source.rs`) | Test không cần store/Router thật; tool crate không phụ thuộc bean-core | Trait thêm một lớp nhỏ — trọn giá với 3 test stub |
| D32.4 | Provider/model đọc qua `Router::llm_config()` tại **`OnceLock` slot** trong `BuiltRegistry`; cả 3 đường dựng Router (`chat`/`serve`/`mcp`) set ngay sau khi tạo; khoảng hở lúc boot fallback config tĩnh | Router dựng SAU registry; snapshot phải luôn dựng được, không fail cứng | Trước khi slot lấp, tool có thể báo provider cũ (chỉ trong tích tắc khởi động) |
| D32.5 | Tham số rỗng `deny_unknown_fields` — không có đường nào biến thành đọc file/URL; lỗi usage/store trả `ToolError::Internal` rõ ràng | Bề mặt tool nhỏ nhất có thể | Không truy vấn được theo ngày khác — đủ cho nhu cầu báo cáo hôm nay |

**Kiểm chứng:** 3 test tool pass (render đúng, chặn tham số thừa, tag/risk đúng);
`make build` + `beanctl restart` — bean chạy lại, web trả 200/401 chuẩn. `make check-rust`
fail ở leg `bean --test cli` vì môi trường máy (PostgreSQL 18 `plpgsql.so` lệch phiên bản
`heap_datum_update_type` — lỗi hệ điều hành, không phải code): xác chứng bằng `git stash`
rồi chạy lại test trên cây không sửa — fail y hệt.

## 33. Bean Streamer tích hợp vào bean — relay RTSP→WebRTC (D33.x — 2026-12-11, milestone M35)

`workspace/bean-streamer` (project độc lập, gitignored) chuyển thành crate
`crates/bean-streamer` (lib `bean_streamer` + bin `bean-streamer`). Relay **một**
camera RTSP H.264 ủy quyền → WebRTC cho browser; server chỉ nối camera được cấu
hình qua `--rtsp-url`, chưa cấu hình ⇒ endpoint `501` fail-closed.

| # | Quyết định | Lý do | Đánh đổi |
|---|-----------|--------|---------------------|
| D33.1 | Streamer chạy **tiến trình riêng** do `systemd --user` giám sát (`scripts/streamerctl`, `deploy/systemd/bean-streamer.service`), KHÔNG nhúng server media vào tiến trình bean | SRP: bean không giữ socket RTSP/ICE trong lõi; relay sống/chết độc lập, restart bean không rớt camera | Quản lý hai binary + unit; `streamerctl install` build release riêng |
| D33.2 | Agent điều khiển qua 2 tool `streamer_status` (Safe) / `streamer_control` (Confirm: start/stop/restart) — spawn `streamerctl` bằng **argv cố định** `tokio::process::Command`, không qua shell (D14.5), timeout qua `select!` + `kill_on_drop` | Không có đường injection vào shell; Confirm chặn agent tự làm rớt stream | Tool không đăng ký khi `[streamer].enabled = false` hoặc nhóm tool `"streamer"` không bật (mặc định tắt) |
| D33.3 | Tag RBAC riêng `streamer-control` (`bean-types::STREAMER_TAG`), không tái dùng `infra-read` | Quyền "xem hạ tầng" ≠ quyền "điều khiển thiết bị"; role nào thấy tool do `[[roles]]` quyết — fail-closed M21 | admin (`"*"`) tự thấy; `it-security`/`security-scan` cần gắn tag tường minh trong `bean.toml` |
| D33.4 | Output tool bọc `<untrusted_content>` (status + log tail của tiến trình ngoài lõi), set `untrusted_seen` | Log của tiến trình ngoài là nội dung nguồn ngoài lõi (mục 15.4) | Bật cờ ⇒ "cho phép trong phiên" bị vô hiệu sau lần đọc — chấp nhận, đúng chính sách untrusted |
| D33.5 | mDNS của WebRTC **tắt hẳn** (`MulticastDnsMode::Disabled`); connection đi qua prflx | mDNS nội bộ resolve được candidate `.local` của Chrome nhưng source-IP lệch làm ICE agent kẹt vòng lặp `discard success message`; tắt đi thì browser connectivity-check tới server trực tiếp | Candidate `.local` bị bỏ qua — chỉ mất một đường nối thứ cấp |
| D33.6 | Mật khẩu camera đọc **một lần lúc startup** qua `--password-env` (env file `~/.config/bean-streamer/env`, `0600`); prompt ẩn per-challenge chỉ là fallback | Camera thách thức auth **mỗi kết nối RTSP mới** — prompt giữa lúc xử lý `POST /api/offer` chặn answer, ICE chết vì đói 25–30s; chạy systemd không có tty | Đổi mật khẩu camera phải sửa env file + `streamerctl restart` |
| D33.7 | Hardening của unit streamer dùng **đúng tập đã chứng minh của `bean.service`** (`NoNewPrivileges`, `RestrictRealtime`, `LockPersonality`, `RestrictSUIDSGID`, `UMask=0077`) — không dùng PrivateTmp/ProtectSystem=strict/ProtectHome/RestrictNamespaces/ProtectKernel* | systemd --user trên máy này bị cấm setup namespace + capabilities lúc spawn: unit chết `218/CAPABILITIES` (`Failed to drop capabilities: Operation not permitted`) và restart vô hạn | Hardening mỏng hơn dự kiến — chấp nhận cho service cá nhân chạy bằng chính user vận hành; relay không ghi file, không cần đặc quyền |
| D33.8 | Xem camera trong UI Bean qua **proxy signaling same-origin**: `POST /api/streamer/offer` (bean-web) forward SDP tới `http://{streamer.http}/api/offer`, giữ nguyên mã HTTP lỗi; KHÔNG dùng iframe (CSP `default-src 'self'` chặn sẵn) và KHÔNG mở bind LAN cho relay (trang gốc không-auth) | Relay chỉ nghe loopback và không có xác thực — mở thẳng thì ai ở máy chủ cũng xem được, còn từ điện thoại `127.0.0.1` trỏ sai máy. Cookie phiên của Bean là hàng rào duy nhất cần vượt; media vẫn P2P trong LAN nên không tốn băng thông qua Bean | `[streamer].http` mới (mặc định `127.0.0.1:8765`), validate bất kể `enabled`; từ ngoài LAN (instabox) signaling OK nhưng video không chạy — UI báo lỗi, đúng hành vi |
| D33.9 | Âm thanh camera: **pass-through** G.711 PCMA/PCMU + Opus khi camera phát codec đó; **AAC → PCMA transcode thuần Rust** (symphonia decode AU RFC 3640 → downmix mono → linear resample 8 kHz → a-law G.711, bảng đối chiếu Sun g711.c). Audio **best-effort** — mọi lỗi chỉ warn + drop packet, không bao giờ chết stream video; RTSP SETUP audio `interleaved=2-3`, lỗi ⇒ video-only. Browser offer `m=audio` thì answer **luôn** có audio track (camera không có audio ⇒ track im lặng, SDP vẫn hợp lệ); cả hai trang web (relay `web/index.html` + bean UI `useCameraStream`) thêm `addTransceiver('audio', recvonly)` | Không encoder Opus thuần Rust khả dụng (audiopus/opus-sys cần CMake/libopus C) nên đầu ra chọn PCMA 8 kHz — browser decode PCMA/PCMU native, không cần transcode phía client; audio lỗi không được phép giết video (khác video: lỗi transport phải break) | Chất lượng 8 kHz speech — đủ cho camera, không phải nhạc; AAC thêm trễ transcode nhỏ; Opus output chỉ khi camera tự phát Opus (pass-through). Đường nâng cấp: cài CMake rồi thay module encode Opus |

**Kiểm chứng:** 27/27 test crate pass ở vị trí mới (23 unit + 3 loopback ICE qua
candidate IP thật / `.local` / prflx-only + 1 offer Chrome thật); E2E Chrome thật
qua CDP: `connected` <1s ngay lần đầu, pc zombie sau SIGKILL được watchdog 45s dọn
trong ~30s rồi retry thành công. `cargo clippy --all-targets` workspace sạch.
Âm thanh (D33.9): 40/40 test crate pass (36 unit gồm 12 test audio + 3 loopback
+ 1 Chrome), `clippy -D warnings` sạch; build release + `streamerctl restart` —
chất lượng nghe thật do người dùng xác nhận.
**Camera thật đã xác minh** (2026-12-11): probe Chrome headless nối
`rtsp://192.168.1.16:554/live` qua relay chạy systemd — Digest auth bằng mật khẩu
trong env file, `ice:connected · conn:connected` ngay lần đầu.

## 33b. Đa camera trong bean-streamer (D33.10–D33.13 — 2026-12-18, mở rộng M35)

Nhu cầu: nhà có nhiều camera (và có thể camera qua VPN/Tailscale, "cloud camera"),
không chỉ một. Chủ dự án đã chốt **phương án A**: relay đa camera độc lập +
on-demand + UI chọn camera; phương án C (NVR + nhận diện khuôn mặt AI) chỉ ghi lại
làm cửa mở rộng, **chưa làm**.

| # | Quyết định | Lý do | Đánh đổi |
|---|-----------|--------|---------------------|
| D33.10 | Nguồn chân lý camera = **phía streamer**: `~/.config/bean-streamer/cameras.toml`, KHÔNG trong `bean.toml`; bean chỉ **proxy** danh sách qua `GET /api/streamer/cameras` | Giữ D33.1 — streamer không đọc bean.toml, tránh lệch đĩa/sync hai nguồn; thêm camera chỉ sửa file streamer + restart streamer, không đụng bean. File **không chứa secret** — `password_env` chỉ là tên biến, giá trị trong env file `0600` (đối xứng D33.6). Option C sau này cũng cấu hình tại đây | Người dùng phải biết hai file cấu hình; `streamerctl` sinh template mẫu để đỡ tay |
| D33.11 | Một phiên **mỗi camera** (`409` theo camera), các camera khác nhau chạy song song; RTSP vẫn on-demand như cũ | Hai người xem hai camera là nghiệp vụ hợp lệ; chặn toàn cục là quá khắt khe. On-demand giữ nguyên: không camera nào kết nối khi không ai xem | Nhiều người xem cùng một camera vẫn `409` — mỗi camera một peer, đúng phạm vi A |
| D33.12 | Tương thích ngược: `--cameras-file` **thắng** legacy `--rtsp-url` chỉ khi cho ra ≥ 1 camera; file thiếu/rỗng/sai ⇒ rơi về legacy một camera. Offer không có `camera` ⇒ camera đầu tiên; camera lạ ⇒ `404 camera_not_found`; không camera nào cấu hình ⇒ `501` như cũ | Không vỡ unit systemd/ét trang web gốc (`web/index.html` không biết gì về camera) khi nâng cấp; client cũ không gửi `camera` vẫn xem được | File cameras.toml sai cú pháp không chết relay — chỉ warn + fallback; người dùng phải đọc log để biết cấu hình bị bỏ qua |
| D33.13 | SSRF guardrail thêm dải **CGNAT 100.64/10** (Tailscale); IP public vẫn chặn. Tool `streamer_status`/`streamer_control` **không đổi** | Camera qua Tailscale là địa chỉ 100.x — không thêm dải thì không xem được dù đúng là mạng riêng của người dùng. Tool điều khiển cấp tiến trình, không biết camera nào — thêm tham số là mở rộng scope | 100.64/10 là dải NAT — nếu một ngày có camera thật ở đó qua NAT kép vẫn bị chặn; chấp nhận vì hiếm |

**Cửa mở rộng (Option C — CHƯA làm, chỉ ghi lại):** NVR tự host (đầu thu) + nhận
diện khuôn mặt bằng AI. Khi làm: cấu hình NVR/NVR channel nằm tiếp trong
`cameras.toml` (D33.10), nhận diện chạy trong bean-streamer (hay tiến trình bên
cạnh) và bean chỉ proxy kết quả — giữ nguyên ranh giới "bean không giữ socket
media" (D33.1). Không quyết định chi tiết tại đây.

**Kiểm chứng:** bean-streamer 52 lib + 6 main + 1 Chrome + 3 ICE loopback test pass
(gồm parse/validate cameras.toml, resolve camera qua closure lookup không đụng env,
fallback cameras-file → legacy, CGNAT); bean-web 11/11 test `streamer_rest` (thêm
`GET /api/streamer/cameras` proxy + offer mang `camera`); web `tsc` + vitest 428/428
(gồm map 404 `camera_not_found`); `make check` xanh.

## 34. Livestream ingest trình duyệt → RTMPS (D34.x — 2026-12-12, milestone M36)

Mở rộng `bean-streamer` (crate M35) thành **ingest livestream**: trình duyệt gửi
video (webcam hoặc chia sẻ màn hình, H.264, WebRTC `sendonly`) tới bean-streamer
depacketize RTP rồi pipe vào `ffmpeg` push RTMPS lên nền tảng xã hội (TikTok đầu
tiên). Trang `/live` trong UI chọn nguồn, hiện lỗi nghiệp vụ đúng; agent kiểm
tra/dừng qua tool `live_status`/`live_control`.

| # | Quyết định | Lý do | Đánh đổi |
|---|-----------|--------|---------------------|
| D34.1 | Tái dùng `bean-streamer` làm **tiến trình ingest riêng** (D33.1) thay vì đưa media pipeline vào bean | Cùng lý do SRP với relay camera: bean không giữ socket WebRTC/ffmpeg trong lõi; phiên live sống/chết độc lập với restart bean | Một binary phục vụ hai vai trò (relay + ingest); tool live chỉ gọi HTTP tới streamer |
| D34.2 | Ingest **video-only** H.264 (`audio: false`); audio livestream chưa làm | WebM/Opus từ browser cần transcode sang AAC trước khi RTMPS chấp nhận — thêm dependency encoder; phát video trước để chứng minh đường ống end-to-end | Micro chưa vào được live; **UI không được quảng bá có âm thanh** (đã ghi ở trang /live) |
| D34.3 | **Một stream tại một thời điểm**: offer thứ hai nhận `409 {"error": "live_busy"}`; UI Stop chỉ đóng peer phía client — server nhả slot qua connection-state change | Stream key là tài nguyên duy nhất của streamer; nhiều phiên đẩy cùng RTMPS URL là lỗi nghiệp vụ chứ không phải lỗi kỹ thuật | Zombie (tab đóng bất ngờ) dọn bằng ICE timeout ~45s hoặc agent gọi `live_control stop` |
| D34.4 | **Watchdog frame-đầu**: `push_timeout` (env `BEAN_LIVE_PUSH_TIMEOUT_SECONDS`, mặc định 30s) — quá hạn không có gói RTP video nào ⇒ phiên lỗi ngay; sau frame đầu thì tắt nhánh chờ | Không watchdog thì trình duyệt im (sai nguồn capture, denial ICE) khiến ffmpeg treo vô hạn với phiên "streaming" ảo; screen-share tĩnh vẫn hợp lệ vì RTP của track tĩnh có thể nghỉ — chỉ chờ frame **đầu tiên** | Deadline chấm dứt khi RTP tới liên tục — chấp nhận: phiên thật không bao giờ dính watchdog |
| D34.5 | LiveManager chống race: state gom một `Mutex<LiveManagerState>`; mọi callback (`peer_ended`/`fail_session`/`set_session_*`) key theo **session id**; lỗi pump cục bộ theo từng phiên; chỉ 1 video track nhận (`track_claimed`) | Callback ICE đến trễ sau khi phiên mới đã tạo sẽ ghi đè sai trạng thái phiên cũ — lỗi thật gặp khi retry nhanh | Thêm một lớp id; test `stale_reservation_release_does_not_release_new_session` khoá hành vi |
| D34.6 | `live_status` (Safe) / `live_control` (Dangerous, chỉ `stop`; start **bắt buộc** qua UI vì offer phải đến từ trình duyệt) — gắn tag RBAC `live-control` (`LIVE_TAG`), output `.untrusted()`, đăng ký khi `[live].enabled` + nhóm tool `live` bật | Người dùng phải chủ động cấp quyền cho agent điều khiển thiết bị phát (đối xứng D33.3); untrusted vì status/log của tiến trình ngoài lõi | Agent không tự mở live được — đúng ý thiết kế |
| D34.7 | bean-web chỉ **proxy signaling** `POST /api/live/offer` → `http://{live.http}/api/live/offer` (mã HTTP giữ nguyên, timeout 30s); đối xứng D33.8 | Cookie phiên Bean là hàng rào duy nhất; streamer vẫn chỉ nghe loopback, không auth | Trang /live fail với lỗi nghiệp vụ map sẵn (`live_busy`, `not_configured`, `streamer_down`…) — `LIVE_ERROR_KEY` |
| D34.8 | Secret RTMPS (URL đầy đủ kèm stream key) nằm trong env của bean-streamer (`BEAN_LIVE_TIKTOK_RTMP_URL`); stderr ffmpeg được drain nhưng **không bao giờ log** | Stream key trong URL — log một dòng là lộ; streamer không đọc bean.toml (D33.1) nên key không thể nằm cấu hình Bean | Đổi key phải sửa env streamer + restart (đối xứng D33.6) |
| D34.9 | Nhập URL RTMPS ngay trên trang Livestream (M36.1): `GET /api/live/settings` chỉ trả cờ `configured`, `PUT /api/live/rtmp-url` (admin + step-up mật khẩu D19.5) ghi env streamer atomic `0600` rồi `streamerctl restart`; giá trị không bao giờ log/audit/trả về client, UI input dạng password uncontrolled, clear ngay khi lưu | Sửa env tay + restart là rào cản vận hành cho việc đổi key thường xuyên (khi TikTok rotate key); URL chứa stream key nên xử lý như secret, không phải cấu hình thường | restart giết phiên camera/live đang chạy — UI cảnh báo trước khi lưu; instabox không có systemd ⇒ `restarted:false` nhưng URL vẫn lưu bền |

**Kiểm chứng:** `cargo fmt`/`check`/`clippy -D warnings`/`test` sạch cho
`bean-streamer` + `bean-types` (42/42 crate, gồm test race mới); web: biome +
`tsc --noEmit` + vitest 403/403 (gồm `protocol.test.ts` mới cho map lỗi live);
UI một viewport theo PageShell. Chưa smoke test thật với stream key TikTok —
cần key thật trong env streamer trước khi gọi là hoàn tất vận hành.

## 35. Sổ tài khoản mạng xã hội — publish theo tài khoản (D35.x — 2026-12-12, milestone M37)

Mở rộng domain marketing (M24): sổ tài khoản X/Facebook/TikTok/YouTube quản lý từ
UI (REST admin + step-up), token từng tài khoản nằm trong `secrets.env` (M29);
`marketing_publish` nhận thêm `account_id` để đăng đúng tài khoản, tool
`social_accounts_list` (Safe, tag `marketing-read`) cho agent tra id.

| # | Quyết định | Lý do | Đánh đổi |
|---|-----------|--------|---------------------|
| D35.1 | Sổ tài khoản nằm ở **store chung** (bảng `social_accounts`), **không** trong `bean.toml` | Thêm/sửa/tắt tài khoản từ UI không phải sửa file + restart; bean.toml là cấu hình tĩnh khởi động | Cần migration PG + REST quản trị; token là secret nên không thể nằm cấu hình thường |
| D35.2 | Token **không** nằm trong store — mỗi tài khoản một biến `credential_env` riêng (UNIQUE) trong `secrets.env`; REST sinh tên biến, client không được đặt | Đối xứng M29: store không bao giờ giữ secret; biến riêng tránh hai tài khoản ghi đè token của nhau (đối xứng D15.3) | Đổi token là thao tác hai bước (UI step-up + ghi env); tên biến phải ổn định |
| D35.3 | Ghi DB **trước** rồi ghi `secrets.env`; ghi env lỗi ⇒ xoá hàng vừa tạo | Không để lại hàng mồ côi trỏ tới biến token không tồn tại | Đường xoá bù có thể tự lỗi — đã có test; chấp nhận |
| D35.4 | REST `/api/social/accounts`: GET cho mọi user đăng nhập; POST/PATCH/DELETE `admin` + **step-up mật khẩu** (D19.5); audit `social.account.*` chỉ tên biến + platform | Token là secret cấp cao — đối xứng PUT `/api/secrets` và `/api/live/rtmp-url` (D34.9) | Bước step-up mỗi lần sửa — chủ ý, thao tác ít xảy ra |
| D35.5 | `marketing_publish` thêm `account_id`: đích đăng = `account.endpoint` > preset nền tảng (x: `api.x.com/2/tweets`/trường `text`; facebook: Graph API `/feed`/trường `message`) > lỗi `NoEndpoint` (tiktok/youtube); chỉ tài khoản **enabled** được đăng | Nền tảng có API thuần văn bản thì preset sẵn; TikTok/YouTube cần proxy/Zapier — lỗi phải chỉ dẫn cách sửa, không đăng im lặng chỗ khác | Preset bám phiên API của nền tảng (Graph v21); `account.endpoint` luôn đè được |
| D35.6 | Token resolve **mỗi lần gọi** qua `TokenResolver` closure (env > `secrets.env` đọc từ đĩa, D19.3), không cache trong client | Token thêm/sửa qua UI sau khi bean start phải dùng được ngay | Đọc đĩa mỗi lần publish — hiếm, không đáng kể |
| D35.7 | bean-marketing phụ thuộc **abstraction** (`TokenResolver`, seam HTTP `BearerPoster`), không phụ thuộc `bean-settings` | Tránh phụ thuộc chéo giữa các crate domain; runner (`bean`) cắm cách đọc của mình (DIP — quy tắc 10) | Thêm một indirection; bù lại test tích hợp dựng được fake |
| D35.8 | Seam test `BearerPoster` thay wiremock: SSRF của `SafeHttpClient` **chủ ý** chặn loopback nên mock server không thể đứng sau đường HTTP thật | Test khẳng định đúng URL/trường/bearer mà không né bảo mật (không có "chế độ test tắt SSRF") | Không test được chính `SafeHttpClient` từ đây — đã có test riêng trong bean-security |
| D35.9 | `marketing_draft` **không** thêm `account_id` | Draft chỉ ghi file trong workspace, không có đích đăng; tham số thừa chỉ làm schema rối | Khi cần "draft cho tài khoản" có thể thêm sau — không chặn gì |

**Kiểm chứng:** 23/23 test `bean-marketing` (10 test M37 mới: tài khoản tắt/lạ,
thiếu token nêu đúng biến, preset X + Facebook đúng URL/trường/bearer,
`NoEndpoint` tiktok/youtube, endpoint riêng đè preset, token resolve mỗi lần gọi,
legacy không đổi, untrusted cả hai nhánh qua tool); store contract chạy cả
MemoryStore lẫn PG cluster thật (survive-reopen); `make check` xanh trọn vẹn
(fmt/clippy/test/types-diff + biome/tsc/vitest/build). Chưa smoke publish thật
(cần token thật trong `secrets.env`).

## 36. Giám sát phần cứng máy chạy Bean — chỉ đọc (D36.x — 2026-12-16, milestone M39)

Màn hình "Phần cứng" + tool `hardware_status` cho agent con (role monitor) + cảnh
báo theo ngưỡng qua kênh chính. Phạm vi số liệu: userspace Linux không cần root
(`/proc`, `/sys`, `df`, `nvidia-smi`, `smartctl`, `systemctl --user is-active`).

| # | Quyết định | Lý do | Đánh đổi |
|---|-----------|--------|---------------------|
| D36.1 | Crate riêng `bean-hardware` (SRP); nguồn dữ liệu tách trait `HardwareSource` + chương trình ngoài qua seam đọc (DIP theo mẫu `SystemStatusSource` — D32.3); sampler **không** phụ thuộc bean-core/Router — chỉ nhận `Arc<dyn AlertSink>` qua constructor | Mô-đun có thể test bằng stub, không kéo Router/DB vào unit test; lỗi gửi cảnh báo chỉ log, không làm hỏng sampler (D14.12) | Thêm một crate nhỏ; wiring ở `serve.rs` nối sampler ↔ Router ↔ web |
| D36.2 | **Chỉ đọc tuyệt đối**: không tool ghi, không endpoint ghi, không hành động điều khiển (quạt, ép xung, kill, tắt máy); nguồn thiếu ⇒ `unavailable` kèm lý do, **KHÔNG BAO GIỜ trả 0** (K26 — instabox là container, 0% pin/0°C là dữ liệu giả) | Màn hình theo dõi không bao giờ được trở thành bảng điều khiển phá máy; "không có dữ liệu" ≠ "giá trị 0" | UI hiện "—" kèm lý do thay vì con số |
| D36.3 | Chương trình ngoài (`df`, `nvidia-smi`, `smartctl`, `systemctl`) spawn bằng **argv cố định**, không `sh -c`, timeout `select!` + `kill_on_drop` (D14.5); đọc `/proc`//sys` qua `spawn_blocking`; output cắt ở ranh giới UTF-8 và parse như dữ liệu không tin cậy (không unwrap) | Không có đường injection vào shell; tiến trình treo bị giết; dữ liệu thiết bị là đầu vào ngoài | Không chạy được lệnh cần composition shell — không cần cho việc đọc số liệu |
| D36.4 | Chuỗi do thiết bị trả về (model, serial GPU/ổ) chỉ xuất hiện sau **parse + whitelist trường**; serial rút gọn 4 ký tự cuối; tin cảnh báo chỉ gồm trường whitelist (tên máy, metric, giá trị, ngưỡng, mount/service) — **không bao giờ** chuyển output thô của smartctl/nvidia-smi | Output của chương trình ngoài là nguồn ngoài lõi (mục 15.4); serial trong snapshot/tin chat là lộ định dạng phần cứng cho người đọc log | Một số trường hiển thị bị ẩn rút gọn |
| D36.5 | Lịch sử lưu PostgreSQL `hw_samples` (một dòng/mẫu, JSON chuẩn hoá) **qua `DbPool` chia sẻ** của tiến trình — không mở kết nối riêng; sự kiện cảnh báo lưu `hw_alert_events`; retention chung mặc định 7 ngày (`retention_hours` tối thiểu 168 — biểu đồ 24 giờ cần dữ liệu sống ít nhất 1 tuần), sampler tự dọn định kỳ; trạng thái firing khôi phục từ `hw_alert_events` khi restart để không báo lại ngay | Tái dùng pool (D30) — không nhân kết nối; restart không mất trạng thái cảnh báo | Cần server PG (đã là điều kiện sống của Bean từ M30) |
| D36.6 | `[hardware]` **mặc định TẮT**: không task nền, không tool, REST 404 `module_disabled`, điều hướng UI không hiện màn; `[hardware.alerts]` mặc định tắt, danh sách rule rỗng = im lặng hoàn toàn; `validate()` chặn metric lạ, % ngoài 0..=100, `for_seconds` ngoài 1..=86400, rule trùng, bật alerts khi hardware tắt, thiếu `alert_channel`/`alert_chat_id` | Giám sát phần cứng là tính năng tối ưu — không được làm máy yếu hơn khi không dùng; cấu hình sai phải chết lúc boot, không chạy nửa vời | Ai muốn dùng phải bật tường minh trong bean.toml (tầng B, cần restart) |
| D36.7 | RBAC tag riêng `hardware-read` (`HARDWARE_TAG` trong bean-types, đối xứng `STREAMER_TAG`); `hardware_status` là `Risk::Safe`; admin (`"*"`) tự thấy, role monitor phải được cấp tường minh; **KHÔNG** đưa vào cổng expose MCP server (M25) — **đã đảo bởi D45.1 (2026-12-21)** | Quyền xem số liệu phần cứng là chuyện của role (fail-closed M21); cổng MCP chỉ expose 3 tag đọc code — phần cứng không thuộc | Role `it-security`/`security-scan` không thấy tool trừ khi gắn tag thêm |
| D36.8 | Chỉ severity `high` gửi trực tiếp qua `AlertSink` (đường `Router::notify` — alert_channel/alert_chat_id, lỗi rơi vào outbox, D14.11); low/medium chỉ hiện UI; firing cần vượt ngưỡng đủ `for_seconds` (2 mẫu liên tiếp của engine), hysteresis 5% (nhiệt 2°C) chống dao động, cooldown 30 phút giữa hai lần báo cùng rule, đúng MỘT tin "đã phục hồi" | Không spam kênh chat khi số liệu nhảy quanh ngưỡng; một tin thôi cho mỗi sự kiện là đủ | Dao động trong vùng hysteresis không được báo lại — chấp nhận (đó là mục đích) |
| D36.9 | `unavailable` **không** kích hoạt cảnh báo giá trị và không đưa firing về ok — chỉ ghi sự kiện `data_lost` mức low; máy trạng thái rule: ok → pending → firing → ok | Mất dữ liệu cảm biến (container thiếu /sys, smartctl thiếu quyền) không được diễn giải thành "pin 0% — khẩn cấp" | Cảnh báo giá trị tạm im khi mất dữ liệu — đúng, vì không có số liệu nào là thật |
| D36.10 | smartctl thường cần root/CAP_SYS_RAWIO ⇒ **mặc định `unavailable` kèm lý do**; README hướng dẫn cấp quyền hẹp (sudoers cho đúng `smartctl -j`) làm **tuỳ chọn** người dùng tự quyết | Không chạy bean bằng root, không nớiloạn mặc định; ai cần S.M.A.R.T. thì cấp quyền có chủ đích | Máy không cấp quyền sẽ không thấy sức khoẻ ổ — nhóm khác vẫn chạy |
| D36.11 | Dung lượng đĩa đo bằng `df -P -k` thay vì `statvfs` syscall | Output POSIX chuẩn parse được như dữ liệu không tin cậy, không thêm crate; `statvfs` bọc libc phải unsafe hoặc thêm dependency | Một tiến trình con mỗi lần lấy mẫu |
| D36.12 | Dịch vụ kiểm bằng `systemctl --user is-active` (argv cố định) kèm `systemctl --user cat` để **phân biệt unit không tồn tại** với unit chết — unit không tồn tại hiện "không cài" thay vì "down" | Báo "postgresql down" khi máy không cài unit là nói dối; B20 khoá argv tránh injection qua tên service | Thêm một lệnh gọi mỗi service mỗi mẫu |

**Kiểm chứng:** 69/69 test `bean-hardware` (parser từng nguồn với fixture gồm đầu vào
lỗi/cắt cụt/rỗng/ký tự lạ ⇒ `unavailable` không panic; %CPU hai mẫu, bộ đếm wrap
không âm; argv cố định + timeout giết tiến trình treo; store giảm mẫu/retention trên
PG thật tự skip khi thiếu; engine cảnh báo với FixedClock — vượt ngắn hơn
`for_seconds` không báo, đủ lâu báo đúng một lần, dao động hysteresis không báo lại,
cooldown chặn, phục hồi đúng một tin, low/medium không gọi sink, unavailable không
báo và không reset firing, sink lỗi sampler vẫn chạy, restart khôi phục firing, tắt
module ⇒ không task không ghi bảng). REST `hardware_rest.rs`: 401, 404 JSON cả ba
route khi tắt, 403 thiếu tag (RBAC bật), 422 metric lạ, admin (`"*"`) đọc được
snapshot kèm `firing` + `sample_interval_seconds`. Web (Vitest): unavailable hiện
"—" kèm lý do không bao giờ 0, màu theo ngưỡng (nhiệt 80/90°C, đĩa 85/95%), đổi
metric/range gọi đúng endpoint (`minutes`, `scope`), huy hiệu firing + dải sự kiện,
trạng thái 404/403/500, i18n vi/en đủ khoá. `make types` không lệch; K38: migration
`20261216000001_hardware_monitor.sql` có trong binary release (check `strings`).

## 37. Model chuyên trách theo role (D37.x — 2026-12-16, milestone M40)

Mỗi role `[[roles]]` ghim được profile provider + model chuyên trách: role `qa` chạy
model rẻ, role `developer` chạy model mạnh. RBAC tắt hoặc role không khai gì ⇒ run dùng
provider toàn cục như cũ — không thay đổi hành vi mặc định.

| # | Quyết định | Lý do | Đánh đổi |
|---|-----------|--------|---------------------|
| D37.1 | `RoleConfig` (`crates/bean-types/src/config/agent.rs`) thêm `provider`/`model` (Option): bỏ trống `provider` ⇒ profile `"default"` (tức `[llm]` gốc lúc boot); bỏ trống `model` ⇒ model mặc định của profile; `model` phải nằm trong `allowed_models` của profile (hoặc chính `profile.model` khi allowed_models rỗng — `effective_allowed_models()`); `Config::validate()` chặn lúc boot: giá trị trim-rỗng ⇒ lỗi, profile không tồn tại ⇒ lỗi, model ngoài allowed_models ⇒ lỗi; role là tầng B (config RAM) ⇒ sửa qua UI/REST cần restart mới áp dụng | Cấu hình sai phải chết lúc boot, không chạy nửa vời (nguyên tắc đã dùng ở D36.6); ghim model chỉ có ý nghĩa nếu là ghim cứng, không bị model khác lấn | Ghim cứng nghĩa là role không tự hưởng failover (D37.3) |
| D37.2 | Lỗi dựng provider lúc **RUNTIME** (key thiếu, profile bị xoá sau khi config đổi runtime) ⇒ `tracing::warn!` + rơi về provider toàn cục — không bao giờ chặn run | Cùng tinh thần failover: dự phòng không được phép chặn công việc; run đang là việc người dùng chờ kết quả | Run của role có thể chạy trên model toàn cục mà người dùng không để ý — chỉ có warn trong log |
| D37.3 | KHÔNG attach chuỗi failover cho provider chuyên trách | Role được ghim model thì tự động đổi sang model khác vô hiệu hoá đúng ý định của cấu hình này; khác với provider toàn cục vốn có failover | Provider chuyên trách chết tạm thời ⇒ rơi thẳng toàn cục (D37.2) thay vì thử profile dự phòng |
| D37.4 | Agent con spawn qua `SubagentDispatcher` resolve provider theo role **của chính nó**, không kế thừa model của Manager; role không khai gì ⇒ kế thừa provider của Manager như trước | Đây là điểm khiến "mỗi agent một model" có tác dụng thật trong luồng hợp tác (Manager mạnh + agent con rẻ); hành vi cũ giữ nguyên cho role không cấu hình | Manager và agent con có thể lệch model trong cùng một chuỗi hội thoại — đó chính là mục đích |
| D37.5 | Cache provider theo key `(profile, model)` trong RAM (`RouterInner.role_llms`, `RwLock<HashMap>`): mỗi cặp dựng một lần; không eviction | Số cặp hữu hạn theo cấu hình; dựng provider tốn thời gian, không dựng lại mỗi run | Provider được giữ tới restart kể cả khi không còn role nào dùng — chấp nhận |
| D37.6 | REST/UI: `RoleDto`, `RoleCreateRequest`, `RoleUpdateRequest` thêm `provider`/`model` (Option, serde default); `GET/POST/PUT /api/settings/roles` truyền đạt đủ; `SettingsService::set_roles` đi qua `validate_and_write_doc` nên cấu hình sai bị chặn 4xx; UI Cài đặt → RolesPanel chọn profile từ `GET /api/config/llm` và model từ allowed_models của profile | Quản lý role qua UI phải thấy cùng một schema như file cấu hình; chặn 4xx lúc ghi thì cấu hình sai không bao giờ vào store | Sửa role qua UI luôn cần restart (D37.1) — UI hiển thị rõ |
| D37.7 | Run và agent con dùng **cặp** (provider, `[llm]` hiệu lực): role ghim profile/model thì `[llm]` của run được `apply_profile` + model ghim (`Router::role_llm_effective`), không chỉ thay provider | Lỗi thật bắt được khi kiểm chứng thật: chỉ thay provider mà giữ `[llm]` toàn cục thì usage theo model, ngân sách `model_daily_token_budget`, nhãn stream và `max_tokens` request đều ghi/gửi theo model SAI (usage của run role chảy vào model toàn cục) | `small_model`/`fallback_profiles` vẫn toàn cục (`apply_profile` không đụng); `reasoning_effort` **bị reset về `None`** trong `role_llm_effective` sau `apply_profile` — profile ghim theo role không khai báo trường này, không được kế thừa từ `[llm]` toàn cục (ngăn model ollama/qwen2.5-coder không hỗ trợ thinking nhận HTTP 400 "does not support thinking" và agent con role đó chết bước đầu). Agent con role không ghim kế thừa config llm của Manager — nhất quán D37.4 |
| D37.8 | Router của **mọi đường chạy agent** (`serve`, `chat`, `run`) phải được wire `RouterOptions.secrets` — provider ghim theo role được dựng BÊN TRONG Router (`role_llm_effective` → `resolve_profile_api_key`) nên resolve key qua `options.secrets`; `bean mcp serve` giữ `None` (không có run nội bộ, LLM do client ngoài chạy) | Lỗi thật thứ hai khi kiểm chứng thật: `build_core` (CLI) dựng Router bằng `RouterOptions::default()` với `secrets = None` (quy ước cũ trước M40), nên `bean run`/`bean chat` spawn agent con role ghim provider open-router → 401 `OPENROUTER_KEY đang rỗng` dù key có thật trong `secrets.env`; provider toàn cục vẫn chạy vì key của nó resolve NGOÀI Router (`build_provider`) | CLI vẫn không CRUD provider profile qua UI (`config_path: None`) — `secrets` chỉ phục vụ resolve key; D37.2 vẫn đúng: thiếu key thật sự ⇒ fallback toàn cục, Manager tự làm tiếp |

**Kiểm chứng:** `bean-types/tests/config.rs` 71/71 (5 test M40: `provider`/`model` trim-rỗng, profile lạ, model ngoài `allowed_models` của profile, tổ hợp hợp lệ được chấp nhận); `bean-core/tests/subagent.rs` 11/11 (4 test M40: agent con dựng provider theo role, cache tái dùng giữa 2 lượt chạy tuần tự, factory lỗi ⇒ fallback toàn cục D37.2, run path khi RBAC bật); `bean-web/tests/roles_rest.rs` 9/9 (roundtrip create/update với `provider`/`model`, cấu hình sai qua REST ⇒ 422 `settings_rejected`); `make check` xanh. Hai guardrail bắt đúng lỗi trong lúc làm: clippy `collapsible_if` (gộp theo let-chains edition 2024) và test kiến trúc 600-dòng `src/config/` (`validate.rs` 636 dòng ⇒ tách 4 validator dùng chung `validate_scope_value`/`validate_origin_pattern`/`validate_inherited_env_name`/`validate_http_url` sang `validators.rs`, re-export giữ nguyên đường dẫn `bean_types::config::validate_scope_value`).

**Kiểm chứng thật (2026-12-17, provider open-router):** ghim role `qa` → `provider = "open-router"`, `model = "nvidia/nemotron-3.5-super-vl:free"` (key trong `secrets.env`); chạy `bean run --new --json` giao agent con role qa đọc file trong workspace: agent con **chạy thành công trên model ghim**, sổ usage PG ngày 2026-12-17 ghi cặp số khớp tuyệt đối — hàng theo role `(qa, 70417 in / 364 out)` và hàng theo model `(nvidia/nemotron-3.5-super-vl:free, 70417 in / 364 out)`. Trong cùng lượt, Manager (provider toàn cục) failover về DeepSeek-V4-Flash vì profile amd hết hạn 403 vĩnh viễn — đúng D37.3: provider chuyên trách KHÔNG failover, Manager toàn cục thì có. Hai lỗi thật bắt được và vá trong quá trình này: D37.7 (usage chảy vào model toàn cục) và D37.8 (CLI không wire `secrets.env` cho provider role).

**Kiểm chứng thật (2026-12-20, role developer — thay model local):** qwen2.5-coder:1.5b (Ollama, MX230 2GB) bị **loại vĩnh viễn** khỏi role developer: qua endpoint OpenAI-compat của Ollama model không bao giờ emit `tool_calls` có cấu trúc (không sinh được block `` mà template của chính nó yêu cầu) ⇒ agent con thấy `tool_calls: []`, coi text JSON in-text là câu trả lời cuối, run kết thúc status `done` **ảo** — DB xác nhận cả 5 session subagent (99–106) chỉ có 1 assistant message, 0 tool message. Bài học: **metadata catalog (tag `tools`) không phải bằng chứng** — model thay thế phải test curl trực tiếp với tool schema trước khi pin. Model thay thế: **`lfm3:1.7b-q4_K_M`** (Liquid AI LFM3-1.7B, Ollama chính thức, 1.1 GB — nằm gọn VRAM MX230; post-train riêng cho agent/tool calling). Đã test curl trực tiếp qua `http://localhost:11434/v1/chat/completions` kèm tool schema trước khi pin; sau khi pin + `beanctl restart`, agent con developer **tự emit tool call thật**: audit log session 108 channel `subagent` ghi `write_file` với nội dung đúng yêu cầu, DB session 108 có cặp assistant(`tool_calls`)/tool(result) chuẩn, sổ usage PG ghi cặp khớp `(developer, 4100 in / 1058 out)` = `(lfm3:1.7b-q4_K_M, 4100 in / 1058 out)`. Profile `ollama` và pin role developer đã đổi sang `lfm3:1.7b-q4_K_M`; model qwen2.5-coder:1.5b đã `ollama rm`. Lưu ý vận hành: catalog tag `tools` của qwen2.5-coder cũng tồn tại nhưng vô dụng — kiểm chứng tool calling chỉ bằng gọi thật.

**Kiểm chứng thật (2026-12-20 chiều, role developer lần 3 — lên GLM free):** lfm3:1.7b-q4_K_M bị loại khỏi role developer sau test năng lực thật: giao viết app CLI todo ~150 dòng — code ra nhưng **bug chết ngay lệnh đầu tiên người dùng gõ** (`self.save_tasks` không tồn tại, `AttributeError`), kèm dead code nguy hiểm (`global _tasks` sai) và không tự chạy thử bao giờ; tốc độ ~15 phút/150 dòng trên MX230. Kết luận: model 1.7b chỉ đủ làm "thợ code 1 file nhỏ có chỉ dẫn chi tiết", không đủ làm developer agent. Thay bằng `~z-ai/glm-latest:free` (OpenRouter): **model ID có dấu ngã `~` là ID thật** (bản không-tilde trả "not a valid model ID"), thực chất là alias của `z-ai/glm-5.3:free` (lỗi 429 tiết lộ model gốc); đã test curl emit `tool_calls` có cấu trúc chuẩn đúng schema trước khi pin. Profile `ollama` trong `bean.toml` xóa luôn (máy không còn model local nào), model lfm3 đã `ollama rm`. Cảnh báo vận hành: model `:free` đang dính 429 upstream rate-limit nặng lúc test — bean-llm retry 3 lần backoff nhưng nếu upstream vẫn chặn thì run agent con role developer sẽ lỗi provider (D37.3: chuyên trách KHÔNG failover); đường xử lý là chờ/chạy lại, thêm key riêng, hoặc đổi pin sang model khác trong `allowed_models`.

---

## 38. Sổ kế toán ghi sổ kép — draft/approve, VND/USD, IFRS + luật VN (D38.x — 2026-12-17, milestone M41)

Bean quản sổ kế toán của **một** công ty, hai tiền tệ VND + USD; mô hình dữ liệu tham chiếu
IFRS, danh mục/hồ sơ/kỳ theo luật Việt Nam (Luật Kế toán 2015, TT 200/2014/TT-BTC, NĐ
123/2020 + TT 78/2021, lưu trữ tối thiểu 10 năm). Ranh giới được người dùng duyệt: **đăng sổ
là hành động của người dùng** — agent chỉ tạo nháp.

| # | Quyết định | Lý do | Đánh đổi |
|---|-----------|--------|---------------------|
| D38.1 | RBAC: tag `finance-read` (đọc sổ, báo cáo) và `finance-write` (tạo nháp, hóa đơn, ngân sách) tách biệt hoàn toàn khỏi `dev-write`/`infra-scan`/`infra-read` — `validate_rbac()` từ chối role giữ `finance-write` cùng bất kỳ tag code/infra nào trên (role wildcard `*` của admin là ngoại lệ có chủ đích); role mẫu `bookkeeper` = finance-read + finance-write, không đường ghi code | Sổ kế toán là dữ liệu pháp lý; người ghi sổ không cần và không được đụng workspace/dev — tách nghĩa vụ ngay ở tầng cấu hình thay vì dựa vào quy trình | Cần role riêng cho kế toán; gộp vai "kế toán kiêm dev" phải qua admin `*` |
| D38.2 | Tỷ giá VND/USD lưu cứng **theo ngày phát sinh** (`finance_fx_rates`, scale ×10⁴: 26.000 VND/USD → 260.000.000); `amount_base_minor` luôn VND, tính **một lần lúc tạo** bút toán, không re-rate khi tỷ giá đổi | Sổ kế toán quy đổi theo tỷ giá ngày giao dịch (IFRS + dya Thông tư); re-rate ngầm làm lịch sử sổ trôi, không đối chiếu được chứng từ | Lãi/lỗ tỷ giá cuối kỳ phải là bút toán điều chỉnh của người dùng, không tự động |
| D38.3 | Con đường DUY NHẤT `draft → posted` là `POST /api/finance/entries/{id}/approve` — admin + step-up mật khẩu (D19.5), reject cũng vậy; cả hai ghi audit. KHÔNG tồn tại tool nào của agent tạo trạng thái `posted`; tool agent chỉ có `finance_entry_draft`, `finance_invoice_draft` (Confirm, tag finance-write) và `finance_report` (Safe, tag finance-read) | Yêu cầu gốc của người dùng: "đăng sổ sẽ được tôi duyệt" — dòng chữ trong hội thoại không phải biên bản duyệt; step-up + audit mới là bằng chứng có hạn | Mỗi lần đăng sổ phải gõ mật khẩu — cố ý, không phải phí |
| D38.4 | Mọi bất biến sổ (cân Nợ/Có theo VND quy đổi, VAT `total == net + vat`, format MST 10/13 số, ngày YYYY-MM-DD, kỳ chưa chốt, hóa đơn không trùng (kind, symbol, number), tài khoản active) kiểm ở **một** chỗ `bean-memory/src/store/finance_rules.rs` — cả bản in-memory lẫn PostgreSQL đi qua đây; contract test chung chạy trên cả hai bản | Hai bản cài đặt Store mà mỗi bản tự validate là trạng thái "bản này nhận, bản kia từ chối" — lỗi khó tái hiện nhất loại này; một nguồn chân lý giúp contract test có ý nghĩa | File rules trở thành điểm chạm nóng mọi thay đổi nghiệp vụ — chấp nhận, đó chính là nơi đổi phải đổi |
| D38.5 | Báo cáo (`trial_balance`, `pnl`, `budget`) **chỉ tính bút toán posted**; draft không bao giờ vào báo cáo kể cả khi người dùng hỏi trực tiếp | Nguồn chân lý là sổ cái đã đăng; số tạm lẫn số chính thức là lỗi kế toán kinh điển — nếu người dùng cần số tạm thì xem sổ nháp riêng, nhãn rõ | Người dùng có thể bất ngờ khi số "chưa khớp" với bút toán chưa đăng — UI nhắc nháp đang chờ |
| D38.6 | Kỳ kế toán `YYYY-MM` (open/closed); chốt kỳ = admin + step-up + audit; kỳ đã chốt từ chối mọi ghi mới **fail-closed** — không có "mở lại kỳ" bằng API nào | Chốt kỳ là ranh giới pháp lý (báo cáo đã nộp/chốt sổ); mở lại kỳ bằng API làm mất ý nghĩa của việc chốt | Sai sót sau chốt phải xử lý bằng bút toán điều chỉnh ở kỳ hiện tại — đúng thực tế kế toán VN |
| D38.7 | REST đọc = tag `finance-read`; ghi nháp = tag `finance-write`; đăng sổ/chốt kỳ = admin + step-up; danh mục/FX = admin (không step-up — là cấu hình nghiệp vụ, không phải chuyển sổ). RBAC tắt ⇒ mọi user trong `allowed_users` đọc được (nhất quán `hardware-read` M39); lỗi nghiệp vụ store trả 422 **nguyên văn tiếng Việt** cho UI hiện | Phân tầng theo mức nguy hiểm; thông điệp lỗi nghiệp vụ là nội dung người dùng cần đọc, không phải lỗi kỹ thuật | Kế toán không tự thêm tài khoản/tỷ giá — phải qua admin, nhất quán D38.1 |
| D38.8 | Bean **không phát hành hóa đơn điện tử** — `/api/finance/invoices` chỉ là sổ chứng từ đầu vào/đầu ra: số, ký hiệu, MST đối tác, thuế suất 0/5/8/10%, tổng tiền; hóa đơn hủy chỉ đánh dấu `void`, bản gốc giữ nguyên (NĐ 41/2018: lưu trữ tối thiểu 10 năm) | Phát hành hóa đơn đòi hỏi kết nối hệ thống hóa đơn điện tử của cơ quan thuế và chữ ký số — ngoài phạm vi personal agent; mạo danh phát hành là rủi ro pháp lý | Chứng từ phải nhập tay/từ file ngoài rồi mới có bút toán — cố ý: buộc quy trình "hóa đơn trước, bút toán sau" |

**Kiểm chứng:** `bean-memory` contract test finance chạy trên cả hai Store (cân Nợ/Có, VAT, kỳ chốt, MST, trùng hóa đơn, tách `q_finance*` 5 file < 300 dòng theo test kiến trúc); `bean-types/tests/config.rs` 74/74 (3 test D38.1: finance-write × dev/infra tag bị chặn, role bookkeeper hợp lệ, wildcard miễn trừ); REST `rest_finance.rs` 15 handler với 401/403/422; `make types` sinh đủ `Finance*` DTO cho UI; `make check` xanh.

**Ranh giới đã báo người dùng (duyệt 2026-12-17):** Bean không phát hành hóa đơn điện tử (D38.8), không tự tính lãi/lỗ tỷ giá cuối kỳ, báo cáo không tính nháp (D38.5). Ba skill kèm theo (`tai-chinh-doanh-nghiep`, `ke-toan-so-sach`, `hop-chuan-ifrs-luat-vn`) nhắc agent các ranh giới này mỗi lần làm sổ.

## 39. Domain pháp lý chuyên trách — hồ sơ, hạn kê khai, kiểm chứng từ (D39.x — 2026-12-17, milestone M42)

Bộ phận pháp lý là role chuyên trách trong cùng tiến trình (mẫu M41): sổ hồ sơ pháp lý của
**một** công ty (hợp đồng, giấy phép, biên bản), tính hạn kê khai/nộp thuế Việt Nam, và kiểm
tra hình thức chứng từ hóa đơn đã nhập sổ kế toán M41. Ranh giới được người dùng duyệt:
**Bean không tư vấn pháp lý ràng buộc**; duyệt hồ sơ là hành động của người dùng.

| # | Quyết định | Lý do | Đánh đổi |
|---|-----------|--------|---------------------|
| D39.1 | RBAC: tag `legal-read` (tra hạn, kiểm chứng từ) và `legal-draft` (soạn hồ sơ nháp) tách biệt khỏi `finance-write`/`dev-write`/`infra-*` — `validate_rbac()` từ chối role giữ `legal-draft` cùng bất kỳ tag trên (trừ wildcard admin `*`); role mẫu `legal` = legal-read + legal-draft | Bộ phận pháp lý không ghi sổ, không đụng code/infra — tách nghĩa vụ ngay ở tầng cấu hình như D38.1; văn bản pháp lý là dữ liệu nhạy cảm không trộn vai | Cần role riêng; vai "pháp lý kiêm kế toán" phải qua admin `*` |
| D39.2 | Hạn kê khai **tính điểm trong thời gian** từ tham số `as_of` (mặc định hôm nay), KHÔNG lưu DB — `legal_deadlines` là hàm thuần; bảng hạn hardcode kèm căn cứ pháp lý (VAT tháng/quý Đ.44 Luật QLTV 38/2019, BHXH NĐ 115/2015, TNDN tạm tính Đ.42 NĐ 91/2022, quyết toán TNDN 31/3, TNCN 30/4, môn bài 30/1) | Dữ liệu tính lại được từ lịch + ngày mốc; lưu DB tạo bản sao lạc hậu và vấn đề đồng bộ; trang luật ít đổi, khi đổi thì sửa code kèm test là một nguồn chân lý | Cập nhật luật = thay code; chấp nhận vì tần suất thấp và kèm test thuần lịch |
| D39.3 | Con đường DUY NHẤT `draft → active` là `POST /api/legal/documents/{id}/approve` — admin + step-up mật khẩu (D19.5), ghi audit `legal.doc.approve`; KHÔNG tồn tại tool nào của agent duyệt hồ sơ; `legal_doc_draft` (Confirm, tag legal-draft) chỉ tạo nháp với `created_by = agent:s<session>` / `ui:<user>` | Nhất quán D38.3 (đăng sổ): yêu cầu gốc "đăng sổ sẽ được tôi duyệt" mở rộng sang hồ sơ pháp lý — dòng chữ trong hội thoại không phải biên bản duyệt | Mỗi lần duyệt gõ mật khẩu — cố ý |
| D39.4 | Hồ sơ hết hiệu lực chỉ ĐÁNH DẤU `expired`/`terminated` qua `PATCH /api/legal/documents/{id}`; KHÔNG có đường xoá hồ sơ bằng API hay tool nào — kể cả hồ sơ nháp sai | Hồ sơ công ty lưu trữ tối thiểu 10 năm (NĐ 41/2018/NĐ-CP); xoá hồ sơ pháp lý là mất bằng chứng, không phải "dọn dẹp" | Sổ chỉ phình theo thời gian; chấp nhận — số hồ sơ pháp lý của một công ty nhỏ chỉ hàng chục/năm |
| D39.5 | `legal_check_invoice` chỉ kiểm **hình thức** chứng từ (MST 10/13/14 số, ngày, thuế suất 0/5/8/10%, `total == net + vat`, trường bắt buộc) đối chiếu NĐ 123/2020 + TT 78/2021; kết luận luôn kèm "tham khảo — không thay cơ quan thuế"; Bean không tư vấn pháp lý ràng buộc, output tool và UI đều nhắc điều này | Kiểm tra sâu (chống khống hóa đơn, đối chiếu kê khai thật) cần dữ liệu cơ quan thuế và năng lực chuyên môn — mạo nhận kết luận "hợp pháp" là rủi ro pháp lý cho cả người dùng | Người dùng vẫn phải đối chiếu nội dung nghiệp vụ; Bean chỉ bắt lỗi hình thức sớm |
| D39.6 | Role pháp lý **trực trật** (làm việc thẳng qua người quản trị như security, không qua Bean điều phối): tag thuần kiến trúc `direct-to-user` trong `tool_tags` (`bean-types::config::DIRECT_TO_USER_TAG`); `relation()` trả `AlertsDirectly` khi role mang tag này hoặc `infra-scan`; KHÔNG gắn tool nào cho tag, không thêm trường vào `RoleConfig` | Yêu cầu người dùng 2026-12-17: "legal nên giống như security, làm việc thông qua tôi" — mở rộng D14.11 (security trực trật) sang legal; tag là mở rộng OCP (thêm tag, không sửa schema role nên không phá struct literal `RoleConfig` rải khắp test) | Tag không gắn tool là vô hại với RBAC/`can_view_agent`; chỉ đổi hiển thị relation trên Dashboard (`/api/agents` → Topology hàng viền nét đứt), không đổi quyền thật |

**Kiểm chứng:** `bean-memory` contract test legal chạy trên cả hai Store (vòng đời
draft → active → expired/terminated, không xoá, expiry ≥ effective); `bean-types` validate
D39.1 (legal-draft × finance/dev/infra bị chặn, role legal hợp lệ, wildcard miễn trừ);
`bean-legal` test thuần lịch hạn kê khai (17/12 → hạn VAT kế là 20/12 kỳ tháng 11; tạm tính
TNDN quý 4 → 30/1 năm sau; quý ranh giới quarter==0 lùi năm); REST `rest_legal.rs` 6 handler
với 401/403/422 + step-up + audit; `make types` sinh đủ `Legal*` DTO cho UI; `make check` xanh.

**Ranh giới đã báo người dùng (duyệt 2026-12-17):** Bean không tư vấn pháp lý ràng buộc,
không có tool duyệt hồ sơ (D39.3), không xoá hồ sơ (D39.4), kiểm chứng từ chỉ hình thức
(D39.5). Skill `nghia-vu-phap-ly-doanh-nghiep` nhắc agent các ranh giới này mỗi lần làm việc
với domain pháp lý.

## 40. CRM giai đoạn 1 — danh bạ, lần tiếp xúc, nhắc follow-up (D40.x — 2026-12-17, milestone M43)

CRM là domain thứ năm của "công ty một người": sở hữu bởi role **marketing** (không tạo role
mới — chăm sóc khách hàng là việc của marketing), giai đoạn 1 chỉ gồm danh bạ + lịch sử tiếp
xúc + nhắc follow-up. Năm bất biến do người dùng duyệt khi thiết kế, phản chiếu ở mọi tầng
(tool/REST/UI/skill):

| # | Quyết định | Lý do | Đánh đổi |
|---|-----------|--------|---------------------|
| D40.1 | RBAC: tag `crm-read` (tra danh bạ) và `crm-write` (ghi lần tiếp xúc, lưu trữ liên hệ) — `validate_rbac()` từ chối role giữ `crm-write` cùng `dev-write`/`infra-read`/`infra-scan` (trừ wildcard admin `*`, khuôn D39.1); role `marketing` được cấp crm-read + crm-write | Danh bạ khách là dữ liệu thương mại nhạy cảm; ai ghi CRM thì không đụng code/infra — tách nghĩa vụ ngay ở tầng cấu hình | Vai "kinh doanh kiêm developer" phải qua admin `*` |
| D40.2 | **KHÔNG tool liệt kê toàn bộ danh bạ**: `crm_lookup` bắt buộc có từ khóa (tool trả `InvalidArgs` khi rỗng; REST `GET /api/crm/contacts` trả 422 `query_required` khi thiếu `q`); UI vô hiệu hoá query khi ô tìm rỗng | Bulk-read toàn sổ khách là rò rỉ dữ liệu chờ xảy ra — một lượt prompt injection là đủ để list toàn bộ khách hàng đi ra ngoài; tra theo từ khóa đủ cho nghiệp vụ chăm sóc | Không xem được "toàn cảnh" danh bạ — coi đó là tính năng, không phải hạn chế |
| D40.3 | **KHÔNG đường xoá ở bất kỳ tầng nào**: liên hệ chỉ ĐÁNH DẤU `active → archived` (`crm_archive_contact` Confirm cho agent; `POST /api/crm/contacts/{id}/archive` admin + step-up + audit `crm.contact.archive` cho người dùng — khuôn D39.3); lịch sử tiếp xúc gắn với liên hệ sống nguyên vẹn | CRM thiếu dữ liệu "khách cũ" là mất bối cảnh thương lượng/tín nhiệm; xoá nhầm khách là mất dữ liệu không hồi phục được qua hội thoại | Sổ chỉ phình; chấp nhận — danh bạ một công ty nhỏ chỉ hàng trăm |
| D40.4 | **KHÔNG tool gửi ra ngoài** giai đoạn 1: CRM chỉ GHI SỔ nội bộ; email/nhắn tin/đăng bài cho khách do người dùng tự làm; output tool luôn nhắc điều này; nhắc follow-up qua `Router::notify` là tin nội bộ, không phải hành động gửi cho khách | Tự động gửi cho khách hàng là rủi ro uy tín + prompt injection đi thẳng tới đối tác; giai đoạn 1 cần chạy an toàn trước khi mở rộng | Mọi hành động ra ngoài là thủ công — cố ý |
| D40.5 | **Dữ liệu khách = không tin cậy + PII tối thiểu**: summary/notes hiển thị văn bản thuần ở UI (mục 12.3), skill `cham-soc-khach-hang` dặn agent tóm tắt trung lập, không dán khối chỉ dẫn; chỉ lưu name/company/email/phone/notes — không giấy tờ/tài khoản/địa chỉ | Ghi chú từ email/web là nguồn prompt injection; sổ CRM chứa ít PII thì ít thiệt hại khi lộ | Thiếu chi tiết phong phú — chấp nhận, cần thì người dùng tự bổ sung |
| D40.6 | Nhắc follow-up: task nền đọc `crm_followups_due` 1 lần/ngày (khuôn nhắc công nợ M41), **mặc định tắt** — `[crm.reminders]` đủ channel + chat_id mới spawn (fail-closed); dedup một lần/ngày/liên hệ trong bộ nhớ task; `crm_followups_due` chỉ tính touch MỚI NHẤT của liên hệ CHƯA archived có `next_action_date` ≤ as_of + days_ahead | Cùng pattern đã kiểm chứng của M41; tắt mặc định để không cấu hình thiếu bị bật nửa vời | Restart trong ngày có thể nhắc lại một lần — chấp nhận, không thêm bảng DB |

**Kiểm chứng:** `bean-memory` contract test CRM chạy trên cả hai Store (lifecycle
create→list→archive idempotent, followups_due đúng cửa sổ, validation từ chối, archived ẩn
mặc định); `bean-types` validate D40.1 (crm-write × dev/infra bị chặn, wildcard miễn trừ);
`bean-crm` test follow-up (sink giả: trễ nhắc, trong cửa sổ dedup cùng ngày, ngoài cửa sổ
im lặng, archived im lặng); tool không tool-list, không tool-xoá (bất biến D40.2/D40.3 nằm
trong thiết kế API, không phải chỉ quy ước); `make check` xanh.

**Ranh giới đã báo người dùng (duyệt 2026-12-17):** CRM giai đoạn 1 không gửi gì ra ngoài
(D40.4), không xoá (D40.3), không bulk-read (D40.2); công nợ thuộc kế toán (M41) và hợp đồng
thuộc pháp lý (M42) — CRM chỉ tham chiếu trong ghi chú.

## 41. `apply_patch` đa hunk nguyên tử + `count_tokens` chuẩn (D41.x — 2026-12-18, milestone M44)

Hai nâng cấp chất lượng cho vòng lặp lập trình, cùng nhằm thu hẹp khoảng cách giữa Bean và các
coding agent kiểu Codex/Cline khi sửa code thật:

| # | Quyết định | Lý do | Đánh đổi |
|---|-----------|--------|---------------------|
| D41.1 | Tool `apply_patch` **nguyên tử**: vá nhiều hunk/nhiều file trong MỘT lần gọi; mỗi hunk `old` phải xuất hiện đúng một lần **tại thời điểm áp** (hunk sau thấy kết quả hunk trước); đọc hết → tính hết → chỉ ghi khi mọi hunk khớp; ghi lỗi giữa chừng báo `written` để rollback qua `rollback_workspace`. Trần: 10 file, 50 hunk, 200.000 ký tự. Risk `Confirm` + tag `dev-write` (RBAC như `write_file`/`edit_file`); output **không** bọc untrusted (nội dung do agent tự tạo, không phải nguồn ngoài); thẻ xác nhận D27 mô phỏng hunk + diff bounded 30 dòng/file, cắt 6.000 ký tự | `edit_file` một chuỗi duy nhất khiến model lặp lại thất bại "chuỗi không duy nhất" (pitfall 22.3) — đây là khoảng cách lớn nhất với các coding agent kiểu Codex; nguyên tử hoá nhiều thay đổi trong một confirm giảm cả số lần duyệt lẫn nguy cơ trạng thái nửa vời | Trần 10 file/50 hunk là đủ cho một lần sửa có chủ đích; patch lớn hơn nên tách nhiều lần gọi để người dùng duyệt từng phần |
| D41.2 | `count_tokens` trên trait `LlmProvider`: mặc định trả `LlmError::Unsupported` (fail-open); Anthropic cài qua `POST /v1/messages/count_tokens` (body tái dùng `build_request_body` bỏ `max_tokens`, gồm cả tools); `compact_via` ưu tiên số đếm chính xác, lỗi thì lùi heuristic `chars/4`; truyền tools rỗng là **chủ đích** (`compact_via` không có registry — số đếm có thể thấp hơn thực tế một lượng token tool schemas); API miễn phí, không sinh completion; `Unsupported` không retry | Heuristic `chars/4` lệch đủ gây compaction sớm/muộn; số đếm chính xác của provider cho biết chính xác khi nào cần tóm tắt | Compaction không thấy tool schemas nên có thể giữ nhiều hơn ngân sách thật một lượng nhỏ — chấp nhận, fail-open về heuristic đảm bảo không bao giờ vỡ vòng lặp |

**Kiểm chứng:** `bean-tools` 11 test unit cho patch (đa hunk thấy kết quả hunk trước, `old`
không duy nhất bị từ chối, trần file/hunk/ký tự, ghi lỗi giữa chừng báo `written`);
`bean-security` integration `file_tools` +4 test (path jail, RBAC tag, thẻ xác nhận D27);
`bean-llm` +2 test wire (`count_tokens` gọi đúng endpoint/body, `Unsupported` không retry) +1
test `FakeProvider`; `bean-memory` compaction dùng số đếm chính xác khi có, lùi heuristic khi
`Unsupported`; `make check-rust` xanh toàn workspace.

## 42. Tool git chỉ đọc + skill `review-code` (D42.x — 2026-12-18, milestone M45)

Nhóm nâng cấp vận hành thứ hai cho vòng lặp lập trình: agent xem trạng thái/diff của repo
không phải đi qua `run_shell` (Confirm/Dangerous tùy sandbox) cho từng lệnh git hằng ngày.

| # | Quyết định | Lý do | Đánh đổi |
|---|-----------|--------|---------------------|
| D42.1 | Nhóm tool `git` chỉ đọc: `git_status` (`status --porcelain=v1 -b`) và `git_diff` (`diff`, tuỳ chọn `--cached`, tuỳ chọn `path` sau dấu `--`). Luôn `Risk::Safe`, tag `dev-read` (RBAC như `read_file`/`grep` — role `qa` không có `dev-read` nên không thấy), nhóm `git` đăng ký trong `KNOWN_TOOL_GROUPS` + `[tools].enabled`, output bọc `<untrusted_content>` và bật `untrusted_seen`. An toàn: argv cố định không shell, cwd ghim workspace root, `path` chặn tiền tố `-` + qua path jail `ws.resolve`, output cắt 20.000 ký tự tại ranh giới UTF-8. MỌI thao tác git **ghi** (commit/push/checkout…) vẫn qua `run_shell` giữ nguyên chính sách duyệt | Xem status/diff là thao tác đọc hằng ngày của developer — bắt duyệt từng lệnh vừa chậm vừa mòn xác nhận người dùng, trong khi lệnh chỉ đọc với argv cố định không có bề mặt tấn công đáng kể | Agent không có đường git ghi mới — vẫn phải duyệt qua shell; đổi lại nhánh/xem lịch sử commit chưa có tool, thêm sau nếu cần (OCP: thêm tool vào nhóm `git`) |
| D42.2 | Skill `review-code` content-only: quy trình thu thập thay đổi qua 2 tool mới (status → diff unstaged → diff staged, diff bị cắt thì gọi lại theo `path`, không đoán phần bị cắt), checklist 4 nhóm (đúng đắn, bảo mật, kiểm thử, phong cách), báo cáo gom theo mức nghiêm trọng `Chặn`/`Nên sửa`/`Gợi ý`, chỉ nhận xét không tự sửa khi chưa được yêu cầu | Review là việc dùng tool git chỉ đọc tự nhiên nhất; đưa quy trình vào skill giúp model có sẵn chuẩn đầu ra thay vì tự bộc ra mỗi lần | Skill chỉ là hướng dẫn không ép việc — agent vẫn có thể review không qua skill; chấp nhận vì `load_skill` nằm ngay trong system prompt index |

**Kiểm chứng:** `bean-security` integration `git_tools` 7 test (status porcelain + nhánh, diff
unstaged/staged, path jail chặn `../`, chặn `path` dạng flag, workspace không phải git repo báo
lỗi rõ, risk Safe cho cả hai); test dựng repo bằng `Command` argv cố định với `-c user.email`
(không shell, không phụ thuộc git config toàn cục), thiếu git binary thì bỏ qua sớm không panic;
`make check-rust` xanh toàn workspace (fmt + clippy + test + types không lệch).

## 43. Dashboard — node Administrator + designer về hàng thực thi (D43.x — 2026-12-19)

Yêu cầu người dùng 2026-12-19: node "Bạn" trên sơ đồ tổ chức của Dashboard nên mang tên
role (`Administrator`), và `designer` phải đứng ngang hàng các agent thực thi thay vì hàng
review. Không đụng quyền thật — chỉ nhãn hiển thị và luật suy relation.

| # | Quyết định | Lý do | Đánh đổi |
|---|-----------|--------|---------------------|
| D43.1 | Node đỉnh sơ đồ Topology đổi nhãn từ "Bạn"/"You" (`hub.user.name`) thành "Administrator" — trùng hằng `ADMIN_ROLE` (`bean-types/src/rbac.rs`). Cấu trúc sơ đồ KHÔNG đổi: vẫn là node cấu trúc cố định (không phải dữ liệu `/api/agents`), Bean đứng dưới, agent con xếp theo relation. `hub.topo.svgAria` (vi/en) cập nhật theo | Node nên gọi đúng danh tính RBAC của chủ máy thay vì đại từ nhân xưng — nhất quán với cách các ô agent hiển thị tên role; người đọc sơ đồ đối chiếu được với `[[roles]]` trong cấu hình | Nhãn "Bạn" thân mật hơn ở chỗ khác (`hub.alerts.target`, `hub.confirm.title`, `hub.status.awaiting_you`) giữ nguyên — chỉ đổi node sơ đồ, những chỗ đó nói về hành động duyệt/cảnh báo chứ không phải danh tính node |
| D43.2 | `RoleConfig::relation()` (bean-types) siết định nghĩa hàng review: `Reviews` khi role có `test-run` **và không có** tag ghi (trước đây: có `dev-read` HOẶC `test-run`). Role chỉ đọc không chạy test (designer: `dev-read` + `memory-read` + `infra-read`) rơi về `Manages` — hàng thực thi. Vẫn suy từ tag, KHÔNG hardcode tên role (giữ nguyên tắc doc comment `relation()`) | Four-eyes ở tầng dữ liệu cần khả năng KIỂM CHỨNG, không chỉ đọc: qa đọc + chạy test + bị cấm ghi ⇒ đủ tư cách duyệt độc lập; designer đọc code để hiểu hiện trạng rồi làm việc thiết kế — là người làm, không phải người duyệt; xếp cạnh qa khiến sơ đồ sai nghĩa vai trò | Role tương lai có `dev-read` nhưng không `test-run` sẽ nằm hàng thực thi dù không ghi được — chấp nhận: hàng thể hiện luồng giao việc của Manager, không phải mức quyền ghi; role chỉ đọc ngoài luồng review vẫn hiển thị đúng quan hệ "Manager điều phối" |

**Kiểm chứng:** `bean-types` tests config 83/83 (thêm `review_row_requires_test_run_not_just_read`
khẳng định designer → `Manages`, qa → `Reviews`); `bean-web` `hub_agents` 8/8; UI hub 24/24
(Topology vẽ từ dữ liệu thật, không hardcode); `tsc` sạch. Node "Bạn" không còn xuất hiện ở
sơ đồ; các chuỗi khác không đụng.

**Bổ sung D43.3 (2026-12-19):** mô tả role `administrator` trên Hub (`hub.roleDesc.administrator`)
trước đây chép nhầm nhiệm vụ vận hành production ("hosting, VPS, cloud server, domain, DNS,
SSL/TLS, chi phí cloud, restart dịch vụ") — đó là việc của role `designer` theo cấu hình
(comment trong `bean.toml`). Sửa lại: administrator = "Chủ máy, quyền cao nhất — toàn quyền
hệ thống; mọi agent con hoạt động dưới sự uỷ quyền của bạn"; phần production chuyển hết sang
mô tả designer (vi/en). Tên role không đổi — `ADMIN_ROLE` là hằng RBAC.

**Bổ sung D43.4 (2026-12-19):** tách role `ops` (Vận hành/Ops) khỏi designer — yêu cầu người
dùng: "ở một công ty thật thì quản lý các tài khoản deploy production là người khác". Role
`ops` có `tool_tags = ["infra-read"]` (chỉ đọc hạ tầng); nhiệm vụ domain: hosting, VPS, cloud
server, domain, DNS, SSL/TLS, chi phí cloud, restart dịch vụ. Designer trả về thuần UI/UX
(bỏ `infra-read` khỏi `tool_tags`). `hub.roleDesc.ops` nhận phần mô tả production trước đây
gán nhầm cho administrator (D43.3). Tên role id: `ops` — ngắn, kebab-case, chuẩn ngành
(DevOps/SRE); hiển thị "Vận hành"/"Ops" qua `hub.roleName.ops`. Tag deploy/service-control sẽ
thêm khi có tool tương ứng (OCP). Sửa `bean.toml` + `bean.example.toml` + i18n + `roles.ts`;
không đụng code Rust (relation suy từ tag: ops chỉ đọc không test-run ⇒ hàng thực thi — đúng
mong muốn "ngang hàng agent dev").

**Bổ sung D43.5 (2026-12-19):** ẩn role `administrator` khỏi lưới agent thực thi trên HUB —
`Router::agent_reports()` (bean-core) lọc bỏ `ADMIN_ROLE` trước khi map thành `AgentReport`.
Lý do: chủ máy là node cấu trúc đỉnh sơ đồ, không phải agent được Manager dispatch; vẽ thêm ở
hàng thực thi là trùng lặp gây nhiễu (chốt theo yêu cầu người dùng sau D43.4). Đánh đổi: role
này vẫn spawn được (skill subagent-roles — tách ngữ cảnh cho luồng quản trị dài) nhưng mất
hiển thị trạng thái working/awaiting trên sơ đồ; confirm của admin-subagent vẫn forward đầy đủ
qua ConfirmQueue. Test `hub_agents::admin_sees_every_agent_with_its_own_status` cập nhật.

**Bổ sung D43.6 (2026-12-19):** xếp sơ đồ HUB theo mô hình công ty — thêm quan hệ
`AgentRelation::Observes` (DTO `observes`): role **chỉ đọc** mà có `infra-read` hoặc
`billing-read` là hàm kiểm soát độc lập (ops vận hành production, monitor giám sát, tài chính
soi chi phí) — cùng hàng hiển thị với `Reviews` nhưng nhận việc từ Manager bằng đường
dispatch thường, KHÔNG vẽ nét đôi duyệt việc (nét đôi chỉ dành cho role có `test-run`).
Mục đích: hàng giữa của sơ đồ = "kiểm chứng & quan sát độc lập", hàng trên = người sản xuất
(developer/designer/marketing/bookkeeper), hàng nét đứt = trực trật (security/legal) — đúng
cấu trúc công ty: sản xuất — kiểm soát — tuân thủ. Vẫn suy từ tag, không hardcode tên role.
Sửa `bean-types` (enum + `relation()`), `bean-web` (DTO + map + sinh lại type ts-rs),
`Topology.tsx` (hàng giữa gộp reviews+observes, tách đường nối theo relation). Test mới
`read_only_infra_and_billing_roles_are_observers`; `finance-readonly` đổi `manages` →
`observes` trong test `hub_agents`. Role vừa ghi vừa đọc hạ tầng (dev-write + infra-read) vẫn
là `Manages` — observer là role chỉ đọc.

**Bổ sung D43.6b (2026-12-19):** hình học đường nối `observes` trong `Topology.tsx` — nối
thẳng từ Bean bằng `beanToAgent()` thì đường cụt ở y=222 (hình học của hàng exec) trong khi
ô observes nằm y=346; nối thẳng đứng x=380 hoặc x=trung-tâm-ô lại xuyên băng hàng exec và
bị ô đè lên mất nét (SVG vẽ đường trước, ô vẽ sau). Chốt: đi **hành lang trái x=14** —
`beanToOversightTrunk = M380 164V192H14V332` (vòng mép trái, ngoài ô exec luôn bắt đầu
x≥24) rồi comb ngang `M14 332H{cx}V346` rẽ xuống từng ô observes; qa (`reviews`) luôn xếp
CUỐI hàng kiểm soát (sort trước `placeRow`) để đường drop 320→346 của nét đôi duyệt việc
không bao giờ bị comb y=332 cắt. Sửa lỗi người dùng báo "các đường nối xanh chưa đúng".

**Bổ sung D43.7 (2026-12-19):** chuyển sơ đồ Topology từ SVG tự viết sang **React Flow**
(`@xyflow/react` 13.1.0) theo yêu cầu người dùng. Vị trí node vẫn đặt thủ công theo hàng
(`ROW_Y`) — sơ đồ tổ chức có ngữ nghĩa tầng, React Flow không tự layout; giá trị mang lại:
pan/pinch-zoom trên bảng, không hijack cuộn trang (`zoomOnScroll=false`,
`preventScrolling=false`), và lớp edge tự động nằm DƯỚI node (hết lỗi "nét bị ô đè" phải
vẽ trước/đè sau). Đường nối là 6 custom edge giữ nguyên hình học D43.6b, toạ độ neo lấy từ
Handle gắn trên node. Kéo node TẮT (`nodesDraggable=false`): vị trí suy từ dữ liệu mỗi poll
10s, cho kéo thì chỗ người dùng vừa đặt bị xoá ngay. Chi tiết kỹ thuật đã kiểm chứng bằng
Chrome thật:
- fitView chặn `maxZoom: 1` — giữ quy tắc cũ của `.topo-board` (không phóng chữ >1:1).
- Handle phải 0×0 qua CSS: thư viện đặt tâm handle ra NGOÀI mép ô (6px → lệch 2px), gây khe
  giữa viền và đầu nét; 0×0 lọt tâm ~1px VÀO trong ô, đoạn lấn bị node đè — vô hình.
- Corridor observes: cạnh phải cùng vẽ nguyên thân, observes giữa hàng chỉ vẽ nhánh rẽ —
  `.topo-conn` có opacity 0.55, vẽ chồng đoạn dùng chung sẽ đậm hơn kế bên.
- `nodeTypes`/`edgeTypes` là hằng module-level (tạo mới mỗi render làm remount toàn bộ).
- Node là div thay SVG rect: CSS `topo-node` đổi `fill`/`stroke` → `background`/`border`,
  animation nhấp nháy viền bằng `color-mix` (thay `stroke-opacity`); popover HelpHint đã
  portal ra body nên đặt đúng vị trí dưới transform scale của React Flow.
- jsdom cần polyfill `ResizeObserver` (test setup) — thư viện đo node bằng nó.
Fixture `web/scripts/screenshot.ts` đổi `monitor`/`finance-readonly` sang `observes` cho
khớp `bean.example.toml`. Không khuyến nghị thêm dagre/elkjs — chỉ cần nếu số node tăng lớn.

**Bổ sung D43.8 (2026-12-19):** bảng Topology giãn theo bề ngang panel thật — hết cảnh "bảng
760px cố định giữa panel nghìn px" (phàn nàn của người dùng sau D43.7). Đo bằng
`ResizeObserver` trên div bọc bảng, clamp `320–1280` (`MIN_BOARD_W`/`MAX_BOARD_W`);
`rowXs` cho gap = `min(30% usable, remaining/(count-1))` nên hàng ít node trải gần đầy bảng,
hàng đông node co giãn cách về 0 — nội dung LUÔN được dựng vừa bảng theo cấu trúc. Hệ quả:
transform mặc định `(0,0,1)` của React Flow đã đúng sẵn, **bỏ hẳn fitView** — hai lý do xác
minh bằng Chrome thật (1440/1920/2560):
- `fitViewport` của `@xyflow/system` chỉ tính bounds của NODE, bỏ qua edge → corridor trái
  `x=14` và hành lang đỏ `x=boardW-8` nhô ra ngoài bounds node, bị cắt mép khi pane đúng bằng
  nội dung; muốn vừa cả edge phải nới padding → zoom < 1 → chữ nhỏ hơn 1:1, trái quy tắc cũ.
- `fitView()` chạy đua với node measurement: lần chạy đầu cho zoom 0.706845 không tái sản
  xuất được bằng cách tính nào (pane 1190×580, bounds 1075×530 lẽ ra cho zoom 1). Bỏ là hết
  lớp không xác định này.
Chi tiết triển khai kèm theo:
- Ref dạng callback (`useState<HTMLDivElement | null>` + effect phụ thuộc element): ref object
  cũ kết hợp effect `[]` là lỗi thật — div bảng chỉ mount khi query `/api/agents` xong, effect
  chạy lúc `boardRef.current = null` rồi KHÔNG BAO GIỜ chạy lại, observer không gắn, `boardW`
  kẹt ở giá trị khởi tạo vĩnh viễn (bắt được nhờ đo DOM trên Chrome thật).
- Div bảng đặt `width: boardW; maxWidth: 100%; marginInline: auto` + `aspectRatio:
  boardW/580; maxHeight: 580`: chiều cao ổn định BOARD_H khớp hình học `ROW_Y`, ultrawide
  (nếu có — layout app đã cap cột chính ~1232px nên thực tế không gặp) board thu về 1280 và
  căn giữa, khoảng trống hai bên là chủ ý thiết kế vì gap đã cap 30%.
- Panel 1440: board 724 (dưới sàn 760 cũ — sàn mới 320 chỉ chống pane degenerate, không còn
  ép 760 gây cắt mép phải 26px); panel 1920: board 1190. Zoom 1, translate (0,0), không lỗi
  console, 24/24 test hub xanh.

## 44. `inherit_env` của MCP server đọc fallback `secrets.env` — một kho secret duy nhất (D44.x — 2026-12-21)

**Bối cảnh:** key cho MCP server (ví dụ `GITHUB_PERSONAL_ACCESS_TOKEN` của server github) trước đây
phải đặt ở file env thứ hai (`~/.config/bean/mcp-env`, nạp bởi systemd drop-in `EnvironmentFile`)
vì `inherited_env` chỉ đọc biến môi trường tiến trình — `bean secret set` không có tác dụng với
MCP. Người dùng phản hồi đúng: "tavily lưu ở đâu thì key github nên lưu ở đó" — tinh thần M29 là
MỘT kho secret duy nhất.

| # | Quyết định | Lý do | Đánh đổi |
|---|---|---|---|
| D44.1 | `bean_tools::mcp::inherited_env` resolve theo D19.3: env tiến trình > `secrets.env` (qua `SecretLookup` — closure `env_first_lookup` chụp snapshot lúc build registry, giữ trong `McpRuntime` và `McpConnection` để reconnect dùng đúng nguồn) | Đúng tinh thần M29; key MCP đặt bằng `bean secret set <TEN>` như mọi key khác, hết cảnh giữ file env thứ hai + restart riêng | Đọc đĩa một lần lúc boot (snapshot) — key đổi sau restart mới có hiệu lực với MCP, giống mọi secret khác |
| D44.2 | An toàn giữ nguyên: lookup chỉ được hỏi **đúng tên biến server đó liệt kê** trong `inherit_env` (test chứng minh closure không bao giờ thấy tên khác) | Không có đường nào cho một MCP server moi cả kho secret; allowlist tường minh vẫn là rào cản chính | Không đổi so với trước |
| D44.3 | `SecretSlotRegistry::from_config` quét `[[mcp_servers]].inherit_env` → slot nhóm mới `SlotGroup::Mcp` (label "mcp: <server>") | Slot xuất hiện trong `GET /api/secrets`, set/xoá được qua UI (màn Cài đặt › Tích hợp, panel render slot nhóm `mcp` động) và qua `bean secret set` | Người dùng phải liệt kê tay từng biến trong `bean.toml` — chủ ý, vẫn là "bộ cửa duy nhất" |
| D44.4 | `bean-web` DTO `group: "mcp"`; UI `IntegrationsPanel` hiển thị slot nhóm `mcp` với label do backend sinh | Không hardcode tên biến phía UI; server thêm/bớt là tự phản ánh | Không đổi |
| D44.5 | File `~/.config/bean/mcp-env` + drop-in systemd **không bị xoá** — biến đặt ở đó (env tiến trình) vẫn thắng `secrets.env` theo D19.3; chỉ không còn bắt buộc với key MCP | Tương thích ngược; `PATH`/`DISPLAY` (K23) vẫn cần đường env này | Hai nguồn có thể cùng tồn tại — cờ `shadowed_by_env` trên DTO cảnh báo |
| D44.6 | Chốt chặn M21.5 tách hai thông báo: tool **không có trong registry** ⇒ "Tool `X` không tồn tại — tên có thể do model bịa hoặc server/tool nguồn không expose…"; tool **có** nhưng ngoài quyền ⇒ giữ message RBAC cũ. Trước đây `registry.allows` trả `false` cho cả hai, message luôn đổ lỗi quyền (`administrator`) dù nguyên nhân thật là tên tool bịa (xảy ra thật: `mcp__github__list_repositories` không tồn tại ở github-mcp-server v2.2.0) | Model và người dùng phải được dẫn đúng hướng sửa: tên bịa ⇒ chọn tool có thật; ngoài quyền ⇒ mới là chuyện RBAC | Không thay đổi hành vi chặn — chỉ đổi nội dung thông báo; test mới `fabricated_tool_name_gets_missing_message_not_rbac_denial` chốt hai nhánh |

**Kiểm chứng:** test đơn vị `inherited_env` (fallback, allowlist không "câu cá" tên khác), test tích hợp
`env_echo` chứng minh giá trị từ lookup tới được tiến trình con, test slot nhóm `mcp`; `make check` xanh.
D44.6: test `rbac.rs` mới + kiểm chứng thật trên `bean chat` (log `chặn tool call với tên không có trong registry`).

## 45. `hardware-read` vào cổng expose MCP — đảo D36.7 (D45.x — 2026-12-21)

**Bối cảnh:** khi gọi Bean qua MCP (client `zed`, role `monitor`) để kiểm tra phần cứng máy,
`tools/list` chỉ trả `memory_query` + `system_status` — `hardware_status` không bao giờ visible.
Nguyên nhân: `MCP_EXPOSED_TAGS` trong `gate.rs` cứng 3 tag của M25, còn D36.7 (M39) đã chốt
"KHÔNG đưa `hardware-read` vào cổng expose MCP". Comment trong `bean.toml` lại nói role monitor
"chỉ đọc infra/memory/hardware" — mâu thuẫn tài liệu/code theo đúng cảnh báo của `AGENTS.md` mục 0.

| # | Quyết định | Lý do | Đánh đổi |
|---|---|---|---|
| D45.1 | Đảo D36.7: thêm `HARDWARE_TAG` (`hardware-read`) vào `MCP_EXPOSED_TAGS` (`gate.rs`, 3 → 4 tag). `hardware_status` là `Safe`, chỉ đọc, cùng tính chất read-only với ba tag gốc — không vi phạm nguyên tắc M25 "không expose tool ghi/thực thi" | Role `monitor` đã được cấp tag `hardware-read` tường minh trong `bean.toml` nhưng tool vẫn invisible qua MCP — cổng chặn trước RBAC khiến cấp tag trở nên vô nghĩa với kênh MCP; người dùng yêu cầu thêm vào gate | Bề mặt MCP rộng hơn đúng một tool chỉ đọc; tool vẫn phải qua cả 2 lớp còn lại (`Risk::Safe` + RBAC) — client thiếu tag `hardware-read` vẫn `DeniedByRole` |

**Kiểm chứng:** test mới `hardware_status_is_exposed_for_role_with_hardware_tag` (role có tag ⇒ `Allow`,
role thiếu tag ⇒ `DeniedByRole`); kiểm chứng thật qua MCP stdio (`initialize` → `tools/list` →
`tools/call hardware_status`); `make check` xanh.

## 46. Tool live chat YouTube cho trực bàn livestream (D46.x — 2026-12-24, milestone M46)

**Bối cảnh:** người dùng livestream bán hàng trên YouTube và muốn Bean trực bàn — đọc bình luận
live chat, nhận diện đơn hàng, ghi nhận vào workspace, trả lời người xem. Buổi live kế tiếp mở cửa
sáng 25/12/2026 (+07); access token Google hết hạn ~1 giờ nên sẽ chết giữa live nếu không tự refresh.

| # | Quyết định | Lý do | Đánh đổi |
|---|---|---|---|
| D46.1 | Hai tool mới trong `bean-marketing` (`live_chat.rs`): `live_chat_read` (`Safe`, tag `marketing-read`) và `live_chat_reply` (**`Dangerous`** khai cứng, tag `marketing-publish`) — YouTube Data API v3 `liveChatMessages.list/insert`, `liveChatId` tự dò từ `liveBroadcasts.list` (broadcast `active&mine=true`) hoặc truyền thẳng | Đọc chat chỉ đọc nên Safe; còn gửi bình luận hiện công khai trên sóng trực tiếp — cùng bản chất không-hoàn-tác với `marketing_publish`, không bao giờ được "cho phép trong phiên" | Poll đọc là chủ động của agent (mỗi vài phút khi trực bàn), không push realtime — quota API 10.000 unit/ngày đủ cho nhịp này (list ~5 unit, insert ~50) |
| D46.2 | 401 ⇒ tự đổi refresh token lấy access token mới, retry đúng 1 lần; token mới chỉ cache **RAM** (`HashMap` theo `credential_env`, hết hạn −60s), **không ghi** `secrets.env` | Buổi live dài hơn hạn token là kịch bản chính; ghi secret là việc của tầng UI + step-up (M29) — tool không được tự ghi; refresh token Google không luân phiên nên đọc lại slot mỗi lần là an toàn | Restart mất cache — chỉ phải refresh lại 1 lần, vô hại |
| D46.3 | HTTP seam mới `BearerPoster::{get_bearer, post_form}` (default `Err`) — `SafeHttpClient` cài cả ba, test dùng fake seam thay wiremock | SSRF client của `SafeHttpClient` chặn loopback có chủ ý nên wiremock không dùng được cho test marketing (pitfall đã ghi); form POST dùng cho OAuth token endpoint | Mỗi method mới trên seam phải có default `Err` để các seam cũ không vỡ |
| D46.4 | Chi tiết lỗi HTTP của Google tách qua `describe_http(&SsrfError) -> String` (tái dùng `error_detail` redact + cắt của publish), không thêm variant `HttpStatus` vào `LiveChatError` | `SsrfError` không `Clone`; lỗi HTTP chỉ cần hiển thị qua đường `chat_error` → `ToolError::Io(wrap_untrusted(...))`, không có caller nào cần match riêng trạng thái HTTP | Không match được `HttpStatus` ở chỗ khác — khi cần thì thêm variant lúc đó (OCP) |
| D46.5 | Nội dung chat người xem là dữ liệu ngoài lõi: output bọc `<untrusted_content>` + set `ctx.untrusted_seen` (cùng cách `marketing_publish`, mục 15.4) | Bình luận live là nguồn prompt injection trực tiếp nhất của kênh này — kẻ khác có thể ra lệnh cho Bean ngay trên sóng | `marks_untrusted = true` ⇒ sau lượt đọc, mọi tool Confirm+ hỏi lại kể cả khi đã "cho phép trong phiên" |
| D46.6 | Không có section cấu hình mới — tool xuất hiện khi `[marketing].enabled = true` **và** sổ có tài khoản YouTube (`BEAN_SOCIAL_YOUTUBE_<slot>_*` 3 slot OAuth do UI Marketing sinh); đăng ký tách vào `crates/bean/src/registry/marketing.rs` để `registry.rs` giữ trần kiến trúc 600 dòng | Sổ tài khoản M37 đã là nguồn chân lý cho credential; thêm section TOML chỉ tạo hai nơi cấu hình cho cùng một thứ | Người dùng không tắt riêng live chat được (tắt = gỡ tài khoản hoặc tắt domain) |

**Kiểm chứng:** 14 test `bean-marketing::live_chat` (auto-detect broadcast, 401→refresh→retry khẳng
định token thứ hai, refresh fail → lỗi rõ, thiếu slot/token, tài khoản không phải YouTube, rào chắn
`live_chat_id`/`page_token`/`text` ≤200, body insert đúng shape, risk/access 2 tool, stub mode,
`deny_unknown_fields`); `make check` xanh; `registry.rs` 536 dòng (trần 600).

## 48. Failover cho role chuyên trách + thông báo khi chuyển provider LLM (D48.x — 2026-12-27, milestone M48)

**Bối cảnh:** ca thật BPOST 2026-12-27: role `developer` ghim model `~z-ai/glm-latest:free`
(OpenRouter, D37) bị 429 throttle kéo dài >10 phút — 5 lần spawn agent con liên tiếp chết
(s.131–135) vì D37.3 cấm failover cho role ghim ("ghim là ý định chính"). Nghỉ ~15 phút
thì thông được, nhưng người dùng không biết vì sao agent con cứ chết. Vấn đề: (1) run
agent con chết oan trong khi chuỗi dự phòng `[llm].fallback_profiles` đã cấu hình sẵn;
(2) khi failover xảy ra (ở provider toàn cục lẫn role) không ai được báo — người dùng
thấy agent "im lặng khác thường" mà không biết model đã bị đổi dưới tay.

| # | Quyết định | Lý do | Đánh đổi |
|---|---|---|---|
| D48.1 | **Sửa D37.3**: provider ghim theo role được gắn chuỗi failover từ `[llm].fallback_profiles` — `role_llm_effective` bọc provider vừa dựng bằng `FailoverProvider` (cùng đường với provider toàn cục ở `admit.rs`). Ghim vẫn là ý định chính: model chuyên trách chạy trước, chỉ lỗi 429/5xx/mạng/401/403 mới rơi sang dự phòng; `fallback_profiles` rỗng ⇒ giữ nguyên hành vi cũ (trả primary thô) | Ca BPOST chứng minh "chết oan" là thất bại thực nghiệm của D37.3: dự phòng không được phép chặn công việc — cùng tinh thần failover, run không chết vì model `:free` throttle | Model có thể "lạc" khỏi ý định ghim trong lúc sự cố — bù lại bằng thông báo D48.2 nêu rõ from→to; role_llms cache provider đã bọc (an toàn vì hook bắt Weak) |
| D48.2 | Mỗi lần chuyển candidate đều thông báo: `FailoverProvider` nhận hook (`FailoverHook`) từ `bean-llm`; Router cài hook bắt `Weak<RouterInner>` (tránh vòng tham chiếu Router→provider→hook→Router), `tokio::spawn` giao tin rồi trả ngay — không block đường LLM. Đích: mọi session **đang có run active** (`queue.running()` → `(channel, chat_id)` khử trùng theo cặp); không có run active ⇒ chỉ log. Tin dạng `Notification`, ghi vào session DB trước khi `notify` (lỗi gửi tự vào outbox). Chống spam: cùng cặp `from→to` cooldown 300 giây qua `Clock` inject (M47), log `failover_notify_at` trên `RouterInner` | Người dùng phải biết model đã đổi — đây chính là điều kiện "send notify me when switch" người dùng đặt khi duyệt M48; đích theo run active vì provider là tài nguyên dùng chung, một lần failover ảnh hưởng mọi run đang chạy | Hook chỉ bắn khi **có** candidate kế tiếp (primary OK, lỗi non-failoverable, candidate cuối cũng hỏng đều im lặng — đã test chốt); notify chỉ khi run active nên failover chạm reflection/sau-run không gây tin rác |

**Kiểm chứng:** `bean-llm` 14/14 test failover (kèm 6 test hook: bắn đúng from/to/error,
im lặng khi primary OK / lỗi non-failoverable / candidate cuối hỏng, bắn ở cả `chat`/
`chat_stream`/model-override); bean-core: `role_llm_effective` trả provider `name()=="failover"`
khi role ghim + có dự phòng, trả primary thô khi không có dự phòng; test tích hợp
`failover_notice_reaches_channel_of_running_run` — primary 429 ⇒ tin `Notification` tới kênh
đúng session + nằm trong lịch sử DB. `llm_profiles.rs` tách CRUD sang `llm_providers_crud.rs`
(guardrail 600 dòng — 218 + 394); `make check` xanh.

## 49. Upload video TikTok cho `marketing_publish` (D49.x — 2026-12-29, milestone M49)

| # | Quyết định | Lý do | Đánh đổi |
|---|---|---|---|
| D49.1 | `publish_with_media` với tài khoản tiktok đi đường **FILE_UPLOAD một chunk** của TikTok Content Posting API v2: `POST /v2/post/publish/video/init/` (đọc `data.upload_url` + `data.publish_id` từ **body JSON** — khác YouTube trả URL phiên qua header `Location`) → `PUT` file tới `upload_url` **kèm `Content-Range: bytes 0-{len-1}/{len}`** (bắt buộc, thiếu bị từ chối) → hỏi trạng thái một lần qua `/v2/post/publish/status/fetch/`. Seam mới `put_bearer_binary_with_range` (bean-ssrf + trait `BearerPoster`, default `Err`) | TikTok không có đường resumable theo Location như YouTube; người dùng đã duyệt làm M49 với tài khoản sandbox | Đường này không dùng được `post_bearer_resumable`; PUT TikTok là request riêng có header range |
| D49.2 | `privacy_level` cố định `SELF_ONLY` hardcode trong `tiktok_init_body` (chỉ chính admin xem được) — không nhận cấu hình công khai từ tool | Sandbox TikTok chỉ cho SELF_ONLY; đăng công khai là hành động không hoàn tác, không để model chọn | Muốn video công khai: admin tự đổi trong TikTok sau khi duyệt |
| D49.3 | Trần một chunk 64MB (`TIKTOK_MAX_UPLOAD_BYTES`): vượt ⇒ `file_too_large`; đa chunk/PULL_FROM_URL chưa làm v1 | Đọc nguyên file vào bộ nhớ một lần (cùng mẫu với YouTube), 64MB là trần FILE_UPLOAD một chunk của TikTok | Video dài phải nén trước; mở rộng đa chunk là việc sau |
| D49.4 | Lỗi hỏi trạng thái (bước 3) **không fail publish** — output vẫn chứa `publish_id` kèm cảnh báo | File đã upload xong khi PUT thành công; trạng thái chỉ là thông tin | Model không biết ngay video bị từ chối khi xử lý — xem lại trên TikTok |
| D49.5 | Trang callback OAuth `GET /callback` (ngoài `/api`, không cần cookie): nền tảng redirect trình duyệt về đây sau khi ủy quyền; trang chỉ **hiển thị** URL cần dán + trạng thái phiên chờ (peek `state`, không tiêu thụ), **không tự đổi token** — ghi secret vẫn qua `POST /api/social/oauth/complete` (admin + step-up, D19.5). Mọi giá trị query escape trước khi render | Trước đây callback trỏ về bean rơi vào SPA/400 khiến admin tưởng luồng hỏng; TikTok đòi Callback URI khả dụng | Callback URI cần trỏ đúng URL này trong developer portal; nếu trỏ nơi khác (không qua bean) vẫn dùng paste-back như cũ |
| D49.6 | Callback URI production dùng **trang tĩnh trên GitHub Pages** `https://blackbean.io.vn/callback` (nhánh `site`, commit `d247702`, song ngữ VI/EN): trang chỉ hiển thị URL nguyên văn (`textContent`, nút Copy) kèm hướng dẫn dán về Bean — **không validate `state`** (việc đó là của `complete` phía bean, single-use). Trang `GET /callback` trong bean-web (D49.5) vẫn giữ cho trường hợp callback trỏ thẳng tới bean qua LAN/https tự đặt | `blackbean.io.vn` là site tĩnh GitHub Pages — TikTok redirect tới domain này không bao giờ chạm bean-web; cần trang khả dụng công khai (https) đúng URI đã đăng ký trong portal | Trang tĩnh không kiểm được `state` (không có server) — chấp nhận được vì state do bean kiểm lúc `complete`; người dùng phải copy URL bằng tay thay vì bean nhận tự động |

## D50.1 — Trường `purpose` do model viết cho thẻ xác nhận + `[agent].language`

| # | Quyết định | Lý do | Đánh đổi |
|---|---|---|---|
| D50.1 | Thẻ xác nhận lấy tiêu đề từ trường **`purpose`** do model viết kèm mỗi tool call (optional, không nằm trong `required`, bị tách khỏi args **trước** mọi dùng tiếp — risk/hash/confirm/exec — nên tool kể cả `deny_unknown_fields` không bao giờ thấy). Ngôn ngữ của `purpose` theo cấu hình mới `[agent].language` (`"vi"` | `"en"`, chỉ 2 giá trị); bỏ trống ⇒ theo ngôn ngữ model đang trả lời người dùng. UI (`ConfirmCard`) ưu tiên `purpose`, rơi về nhãn dictionary theo tool khi thiếu; nguyên văn prompt vẫn luôn hiển thị nguyên trạng | Tiêu đề giải thích bằng ngôn ngữ tự nhiên mượt hơn dictionary cứng trong TS — dictionary không đoán được ý đồ lệnh (đặc biệt `run_shell` phức tạp); người dùng muốn tiêu đề đúng ngôn ngữ hệ thống, không phụ thuộc model tự chọn | `purpose` chỉ là **display-only**, tuyệt đối không phải rào chắn an toàn — quyết định duyệt/từ chối vẫn dựa trên nguyên văn prompt; model có thể viết purpose lệch thực tế, nên nguyên văn luôn hiện kèm (mở rộng thẻ); một tham số meta inject vào mọi schema làm payload model dày hơn chút

## D52.1 — Tuỳ chọn TikTok cho form đăng bài + creator-info (D52.x — 2026-12-30, milestone M52)

**Bối cảnh:** D49.2 hardcode `SELF_ONLY` khiến luồng TikTok không đủ UX bắt buộc của TikTok Content
Posting API (privacy do user chọn, tương tác, disclosure thương mại) — app nộp review sẽ bị từ chối.
Cần đưa các tuỳ chọn này vào UI đăng bài mà không phá rào chắn an toàn đã chốt ở D49.

| # | Quyết định | Lý do | Đánh đổi |
|---|---|---|---|
| D52.1 | Migration thêm 2 cột `social_posts.file_path` (đường dẫn media trong workspace, tương đối) và `tiktok_options` (JSONB) — cột đi theo post nên hàng đợi publish đọc được cả khi không ai online; `tiktok_options` rỗng `{}`/None ⇒ fallback `SELF_ONLY` giữ nguyên D49.2 | Tuỳ chọn phải sống cùng post (hàng đợi chạy nền), không phải tham số thoáng qua của tool; fallback an toàn đảm bảo post cũ và post không khai báo vẫn SELF_ONLY | Post không tự chứa nội dung file — chỉ chứa đường dẫn; file bị xoá trước khi queue chạy sẽ fail với lỗi `file_unreadable` rõ ràng |
| D52.2 | `TiktokPostOptions` (privacy_level + 5 cờ disable_comment/disable_duet/disable_stitch/commercial/brand_third_party) validate ở `from_json` (field lạ → lỗi, privacy ngoài `TIKTOK_PRIVACY_LEVELS` → lỗi); UI dropdown privacy chỉ lấy từ `creator_info.privacy_level_options`, **không default cứng** — user phải chọn | TikTok từ chối review app thiếu đúng UX bắt buộc; option user chọn là dữ liệu đầu vào phải validate ở ranh giới, không tin JSON từ model/user | `deny_unknown_fields` làm post cũ lưu shape khác sẽ fail rõ ràng thay vì âm thầm bỏ qua |
| D52.3 | Endpoint `GET /api/social/accounts/:id/tiktok-creator-info` (admin-only, **không step-up** — chỉ đọc): gọi `POST /v2/post/publish/creator_info/query/` của TikTok, trả nickname + privacy_level_options + trần thời lượng + cờ interaction bị disable; UI fetch khi chọn platform tiktok | Đúng quy tắc step-up D19.5: step-up chỉ dành cho thao tác ghi/đọc nhạy cảm; đọc metadata creator là read-only, cần để dựng form đúng | Endpoint phụ thuộc token TikTok có hiệu lực — token hết hạn trả lỗi đã redact, UI hiện thông báo |
| D52.4 | Queue đọc media qua `read_workspace_media` (path jail cùng workspace với tool, trần `MAX_UPLOAD_BYTES` 256MB — trần 64MB riêng của TikTok do hàm upload từng nền tảng tự chặn) | Đường đọc file phải qua đúng capability workspace, không cho post tham chiếu path ngoài; trần chung 256MB vì YouTube resumable cần lớn hơn | Đọc nguyên file vào RAM (mẫu chung) — video lớn tốn bộ nhớ lúc publish | |
