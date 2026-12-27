# Báo cáo trạng thái Bean

> **Ghi chú đổi tên (2026-09-28).** Đổi tên `BeanAgent`/`beanagent-*` → `bean`/`bean-*` trên
> toàn repo (xem `docs/decisions.md`, mục 19 — D18.x). Báo cáo này mô tả trạng thái tại
> commit `62e8350`; sau rename, **lệnh và tên crate trong báo cáo đã được cập nhật sang tên
> mới** để còn chạy được. Tag `pre-rename-beanagent` giữ nguyên trạng thái commit gốc mà
> báo cáo này mô tả, dùng khi cần tái hiện đúng môi trường cũ. Các **mã commit** trong
> báo cáo (`62e8350`, `882363d`…) là dữ liệu git thật nên **không** đổi.

**Ngày cập nhật:** 2026-09-25
**Nhánh:** `master`
**HEAD khi lập báo cáo:** `62e8350` (`docs: track rust future-incompatibility warning`)
**Phạm vi:** milestone M1–M17 và mức độ sẵn sàng vận hành của phiên bản hiện tại.

> **Cập nhật bổ sung 2026-11-02** (chỉ tài liệu, **không re-run `make check`** — bảng mục 4 giữ
> trạng thái của báo cáo gốc): repo đã đi tiếp **M21–M28** — RBAC theo tag (M21), monitor /
> finance / security-scan / marketing (M22–M24), Bean làm MCP server (M25), tool browser CDP
> (M26), QA test-runner **và** voice push-to-talk (M27 — hai tính năng cùng mang nhãn này trong
> code/tài liệu), đổi tên `BeanAgent` → `bean` (M28). Vận hành thật đã xác minh: chat qua
> OpenRouter (`openai_compat`) chạy ổn sau khi đổi model, ElevenLabs STT/TTS hoạt động. Bảng
> mục 2 dưới đây dừng ở M25; M26–M28 xem các dòng bổ sung cuối bảng.

> Báo cáo phân biệt rõ **đã có mã nguồn + test tự động** với **đã kiểm chứng trên hệ thống thật**. Nhiều chức năng đã triển khai và xanh test, nhưng chưa có credential để chạy với LLM thật, Telegram thật hoặc thời gian vận hành dài.

> **Cập nhật bổ sung 2026-12-19** (chỉ tài liệu): sau M21–M28, Dashboard (hub) được làm lại
> theo mô hình công ty — loạt **D43.1–D43.8** trong `docs/decisions.md`: node đỉnh sơ đồ Topology
> là **Administrator** (D43.1), tách role **ops** (D43.4), ẩn administrator khỏi lưới thực thi
> (D43.5), xếp agent theo quan hệ suy từ tag RBAC — `manages`/`reviews`/`observes`/
> `alerts_directly` (D43.6, D43.6b), sơ đồ chuyển sang **React Flow** `@xyflow/react` 13.1.0
> (D43.7), và bảng Topology giãn theo bề ngang panel thật bằng `ResizeObserver` — **bỏ fitView**
> vì nó chỉ tính bounds node (cắt corridor/alert) và chạy đua với node measurement (D43.8, xác
> minh bằng Chrome thật ở 1440/1920/2560).

## 1. Tóm tắt điều hành

- **M1–M16:** phần lớn chức năng theo đặc tả v1 đã được viết, tích hợp và kiểm thử tự động.
- **M17(A) — streaming token:** đã hoàn thành cho Anthropic và OpenAI-compatible, gồm SSE parser, `TextDelta` qua Router/WebSocket, UI hiện chữ dần và test reconnect/refetch.
- **Kênh chat:** Telegram + web là bộ cuối cùng. **M18 (Discord) đã bị loại bỏ ngày 2026-09-26** — không có trong roadmap (`Plan.md` mục 5.0).
- **Cổng chất hiện tại:** `make check`, `make audit` và `make e2e` đều xanh; release build và headless build thành công.
- **Điểm yếu mức cao theo `docs/known-issues.md`: đã đóng hết.** Trước đây điểm yếu lớn nhất còn lại là K1 (mức cao) — nay **đã khắc phục 2026-09-27**. Việc còn mở nằm ở nhóm độ bền DB và kiểm thử thực tế, không phải bảo mật.
- **S1 — prompt injection qua `read_file`/`grep`/`glob`/`list_dir`/`run_shell` — đã khắc phục (2026-09-26).** Chi tiết: `docs/security-review.md` mục 2, `docs/decisions.md` D9.1.
- **K1 — prompt injection qua `sessions.summary` — đã khắc phục (2026-09-27).** Đây là nửa còn lại của cùng lớp lỗi với S1 nhưng đi qua `context.rs`. Vá: bọc `<untrusted_content>` **và** bật `untrusted_seen` khi context có summary. Đánh đổi đã được duyệt: phiên đã compact mất "cho phép trong phiên" cho tool `Confirm`/`Dangerous` tới hết phiên (`docs/decisions.md` D9.7, `docs/known-issues.md` K1 + K1-followup).
- **S2 — terminal escape injection qua CLI — đã khắc phục (2026-09-27).** Lọc trọn chuỗi ESC/OSC cho output của mọi tool `marks_untrusted()` trước khi in ở CLI; tool không untrusted giữ nguyên hành vi (`docs/decisions.md` D9.8, `docs/security-review.md` mục 3.2).
- **Còn mở trong báo cáo review:** S3 (`/api/audit` chưa lọc theo người dùng) và S4 (`allowed_tools` cấp quyền vĩnh viễn) — đều là **ghi chú thông tin**, cần rà lại khi chuyển multi-user / khi thêm cảnh báo UI.
- Chưa nên coi là production-ready hoàn toàn vì chưa có kiểm thử provider thật, Telegram thật, soak test 24 giờ, E2E memory/learning đầy đủ, CI và triển khai thực tế.

## 2. Trạng thái theo milestone

| Milestone | Trạng thái | Commit | Đã hoàn thành | Phần còn thiếu hoặc chưa chứng minh |
|---|---|---|---|---|
| **M1 — Skeleton** | ✅ Hoàn thành | `d5ef85a` | Cargo workspace 10 crate, config TOML, types, `FakeProvider`, CLI `chat/serve/auth`, web Vite/React/TS, Makefile | — |
| **M2 — Provider** | 🟡 Code + test xanh | `53a8d3c` | Anthropic Messages API, OpenAI-compatible, retry/backoff, wiremock; M17 bổ sung SSE | Chưa có một lượt chat với API key thật (K12) |
| **M3 — Tools + agent loop** | ✅ Hoàn thành | `81632aa` | Registry, file/shell tools, giới hạn bước, timeout, cancel, chống lặp, audit flow | — |
| **M4 — Security** | ✅ Tự động | `5545cc2` | Path jail, Docker sandbox, policy Safe/Confirm/Dangerous, allow-in-session, deny-list, audit, untrusted wrapper | K1 đã đóng 2026-09-27 (D9.7); rủi ro môi trường thật cần vận hành theo README |
| **M5 — Memory** | 🟡 Code + test xanh | `c22bde5`, `b29ae73` | SQLite, FTS5, context budget, compaction an toàn, `MEMORY.md`/`USER.md`, memory tools, `/new`, persistence | Chưa có E2E memory bền vững (K11) và hội thoại dài với provider thật (K12) |
| **M6 — Skills** | 🟡 Code + fake flow | `0a1187c` | Loader, progressive disclosure, `load_skill`, `create_skill`, skill draft | Chưa chứng minh model thật luôn nạp và làm theo skill |
| **M7 — Web tools** | ✅ Tự động | `2582f6c` | `web_fetch`, `web_search`, HTML→text, untrusted wrapper, chống SSRF/redirect/DNS rebinding | Chưa smoke test với API tìm kiếm thật |
| **M8 — Router/Channel** | ✅ Hoàn thành | `d85aac4` | Router, queue theo session, cancel, confirm, outbox retry, slash commands ở lõi, CLI qua Router | K13 đã đóng 2026-11-15; `/new` đã ở Router từ milestone này |
| **M9 — Web server** | ✅ Hoàn thành | `41e105d` | Auth Argon2id + cookie, REST, WebSocket, `ts-rs`, CSP/Origin/CSRF/rate limit, SPA embedded | K14 đã đóng 2026-11-15; API/UI memory file đã có từ milestone này |
| **M10 — UI chat** | 🟡 Test xanh | `7ad3c42` | Login, chat, tool card, confirm card, Stop, realtime state | Chưa có Playwright/browser test thật |
| **M11 — UI quản lý** | 🟡 Test xanh | `d0ab3db` | Sessions, memory, skills, tasks, audit, status; responsive; i18n `vi`/`en` | Chưa kiểm chứng responsive bằng trình duyệt thật |
| **M12 — Telegram** | 🟡 Adapter + mock test | `810577f` | teloxide long polling, allowlist, rate limit, tách tin UTF-16, inline confirm, reconnect, shutdown | **Chưa chạy bot Telegram thật** (K15) |
| **M13 — Scheduler** | ✅ Hoàn thành | `cbcd744` | Cron/timezone, task CRUD, scheduler tick, notification, outbox. **Kiểm chứng thật 2026-11-14:** task cron tạo qua Telegram kích hoạt đúng 16:20 ICT, gửi tin qua `Router::notify`, agent tự huỷ task theo prompt (bảng mục 4, mục 6.2.3) | Hiển thị `Notification` trên web UI chưa test riêng (task test gắn kênh telegram) |
| **M14 — MCP** | ✅ Đã kiểm chứng bên thứ ba | `7ef375a` | rmcp stdio client, discovery, trust/confirm, reconnect, reaping, MCP test server thật trong tiến trình. **Kiểm chứng thật 2026-11-14:** `@modelcontextprotocol/server-everything` (npm) kết nối + đăng ký 13 tool, `trust=false`, đã gọi tool thật end-to-end qua Telegram với Confirm + untrusted (mục 6.2.4) | Checklist trust/reconnect theo từng server bổ sung khi dùng thêm |
| **M15 — Learning loop** | 🟡 Gần hoàn tất | `a9052ba` | Reflection, draft, rate limit, duyệt/bỏ qua UI, REST và Telegram; reflection trì hoãn đến lượt kế tiếp (K16, D28); K20 đã đóng 2026-11-16 (scheduler draft về đúng owner — đặc ta + test `learning_scheduler.rs`) | Luồng 2 lượt K16 chưa chạy lại với provider thật |
| **M16 — Hardening/deploy** | 🟡 Gần hoàn tất | `8e83849` | Token budget, structured logs, graceful shutdown, reconnect, embedded UI, headless build, systemd, Dockerfiles, README, audit, binary E2E | **Chưa soak 24 giờ**; chưa đẩy image production. Đã đóng trong đợt 2026-11-17: Playwright E2E (`make e2e-ui`) và systemd user service trên máy thật (mục 4.4) |
| **M17(A) — Streaming** | ✅ Hoàn thành | `882363d` | SSE Anthropic/OpenAI-compat, gom delta/tool call/usage, `TextDelta` qua WS, UI hiện dần, reconnect giữ text và refetch REST | Chưa kiểm thử thủ công với provider thật do chưa có API key |
| **M18 — Discord adapter** | 🚫 Đã loại bỏ | — | — | Chủ dự án bỏ hẳn 2026-09-26: Discord không có tín hiệu API chặn trùng token (Telegram trả 409) và có vòng đời interaction riêng (3s/15 phút). Xem `Plan.md` mục 5.0 |
| **M21 — RBAC + project profile** | ✅ Hoàn thành | `6a5d063` | `RolePermissions` tuần tự hoá được, resolve **một lần** ở Router, `required_tags` lọc tool trước khi gọi LLM, `no-access` = deny-all, `[[projects]]` tách workspace/MEMORY.md, `usage_by_role` | `GET /api/status` chưa hiện hạn mức per-role |
| **M22 — Monitor agent** | 🟡 Code + test xanh | `35bb76c` | Tag RBAC gắn được ở cấp `[[mcp_servers]].tool_tags`; MCP test server có tool chỉ đọc (SIEM, CVE); dùng lại cơ chế MCP stdio sẵn có, **không** thêm tool quét chủ động | Chưa nối MCP server SIEM/CVE thật vào môi trường triển khai |
| **M22a — Finance-readonly** | 🟡 Code + test xanh | `3982885` | Tool `billing_read_cost` chỉ đọc, hướng **generic** (endpoint + credential từ cấu hình), chế độ stub khi chưa cấu hình, `validate()` chặn dùng chung biến credential với LLM/search/Telegram | Chưa điền endpoint/credential thật; cần bạn xác nhận nhà cung cấp cloud |
| **M23 — Security-scan** | 🟡 Code + test xanh, chưa bật | (commit này) | `[[infra_scope]]` kiểm ở **tầng code** trước khi spawn scanner, rỗng = từ chối mọi thứ; chỉ nhận IP/CIDR (chống TOCTOU); code tự dựng argv + `Sandbox::run_argv` (không `sh -c`); sandbox riêng có mạng; `Dangerous` ⇒ không cho phép trong phiên; output bọc untrusted | `[[infra_scope]]` **đang rỗng** (bạn chọn fail-closed) nên chưa quét được gì thật; cảnh báo mức cao chưa nối `Router::notify` (K23) |
| **M24 — Marketing** | ✅ Hoàn thành | (commit này) | Cơ chế `allowed_tool_tags` (danh sách trắng theo role) + `Tool::also_visible_to`; `marketing_draft` (Confirm, **không gọi mạng**), `marketing_publish` (Dangerous cứng trong code), role `marketing` tách domain; hướng dẫn content-integrity chèn vào system prompt (M24 mục 5) | Chưa điền endpoint/credential thật |
| **M25 — Bean làm MCP server** | 🟡 Code + test xanh, đã smoke test thật | (commit này) | `mcp serve` (stdio) và `mcp serve --http` (streamable-HTTP/SSE); token dài hạn lưu **hash** trong bảng `mcp_clients` (migration v6), lệnh `auth mcp-token add/list/revoke`; identity `mcp-client:<id>`; cổng expose cứng 3 tag + `Risk::Safe` **chặn trước** RBAC nên role `admin` cũng không gọi được tool ghi; tool mới `memory_query`; `Router::call_tool_as` tái dùng `RolePermissions::allows`; tham số client được làm sạch ở ranh giới duy nhất | ~~`/mcp` chưa rate-limit, log truy cập chưa tách file riêng (K24)~~ — **K24 đã đóng 2026-09-27**: rate-limit theo token + IP **chỉ** cho transport HTTP (tái dùng thuật toán khoá của `POST /api/auth/login`), `audit/mcp.jsonl` ghi song song `audit.jsonl` (`D16.10`–`D16.13`); chưa thử với Cline/Cursor **thật** (mới chỉ smoke test bằng JSON-RPC thô) |
| **M26 — Tool browser nội bộ (CDP)** | 🟡 Code + test xanh | — | Nói thẳng Chrome DevTools Protocol, không tải Chrome lúc runtime; origin ngoài allowlist luôn `Dangerous`; output bọc untrusted | Chưa vận hành dài hạn trên nhiều site thật |
| **M27 — QA test-runner** | 🟡 Code + test xanh | — | `qa_test` chạy test suite có sẵn, workspace mount read-only; role `qa` không có đường ghi nào (four-eyes) | Chưa kiểm chứng với repo thật có suite lớn |
| **M27 — Voice push-to-talk** | 🟡 Đã chạy thật | — | `bean-speech`: STT/TTS `local` (whisper.cpp + Piper) hoặc `api` (ElevenLabs `scribe_v2` / `eleven_multilingual_v2`); lượt voice chỉ chạy tool `Risk::Safe`; key nhập qua UI lưu `data.dir/voice-state.json` (0600) | STT thật OK 2026-11-02 (trước đó `502` do kế thừa proxy env — K29); TTS premade đã test 200 ngày 2026-10-28 |
| **M28 — Đổi tên `BeanAgent` → `bean`** | ✅ Hoàn thành | — | Đổi tên crate/lệnh/đường dẫn toàn repo; không migration tự động: `mv ~/.BeanAgent ~/.bean`, `BEANAGENT_*` → `BEAN_*` (D18.x) | Tag `pre-rename-beanagent` giữ trạng thái gốc |
| **M29 — Thiết lập & secrets thống nhất** | ✅ Hoàn thành | — | Kho secret duy nhất `data.dir/secrets.env` (0600), thứ tự env > secrets.env; `bean secret/config/migrate-secrets`; bảng thiết lập tầng A/B + step-up mật khẩu; `bean doctor` kiểm quyền file, slot bị che, proxy (K29), tiến trình/port (K27); LAN access + host mode toggle (D21/D22) | ~~`~/.config/bean/env`~~ — đã migrate và xoá trên máy chủ (doctor sạch) |
| **M30 — Updater (D23)** | ✅ Hoàn thành (2026-11-18) | `v0.1.2` | Crate `bean-update`: hỏi GitHub Releases (chỉ stable, D23.7), tải + verify SHA256, giải nén chặn tar-slip, ghi đè binary atomic (Unix rename / Windows `.old`), `bean update [--check] [--no-restart]` tự restart qua `beanctl` (D23.5); `GET /api/update/check` admin-only; thẻ “Phiên bản & cập nhật” trong Cài đặt → Nâng cao; workflow `release.yml` build 5 target khi push tag `v*` | **Tag `v0.1.2` đã push thật — release 5 target + `SHA256SUMS` xanh (2026-11-18)**; D23.3 chưa có chữ ký GPG (đã chấp nhận rủi ro) |
| **M31 — Restart trong ứng dụng (D29)** | ✅ Hoàn thành, đã bấm thật | `b4014ef`, `1679e58` | `GET /api/status` thêm `restart: {required, reasons}` (khoá `apply = restart` lệch đĩa + marker `update-pending.json`); `POST /api/system/restart` admin-only, 409 `run_active`/`restart_pending`, 202 → tắt êm + `exec` lại binary giữ PID (chạy được dưới systemd lẫn nohup); `bean update` ghi marker ở nhánh restart không chắc, `serve` xoá lúc boot; banner UI “Khởi động lại ngay / Để sau” (sessionStorage, `shrink-0` không phá một màn hình); trait `ProcessRestart` (DIP, đối xứng `NoopRebind`) | **Đã bấm restart thật trên máy chủ (2026-11-24)** — phát hiện + vá luôn banner kẹt trạng thái "restarting" ⇒ cập nhật realtime (`1679e58`); Windows không có `exec` (banner chỉ báo lỗi chung) |
| **M32 — PostgreSQL làm store chính** | ✅ Hoàn thành | `fee2ad9` | `PostgresStore` (sqlx async + pgvector) đủ trait `Store`; migration 1.946 hàng sang PG (giai đoạn A); prod chạy trên PG (`BEAN_PG_URL` trong `secrets.env`, cluster port 5434); schema 15 bảng trong `bean-db/migrations` | Fallback SQLite vẫn còn — xoá ở M33 |
| **M33 — Loại bỏ SQLite hoàn toàn (D30)** | ✅ Hoàn thành | `4896d3f` | Xoá crate nội bộ `sqlite/` khỏi `bean-memory`; `PostgresStore` là bản cài đặt duy nhất; `rusqlite` rời dependency production; contract test viết lại cho PG (34 pass), K6/K9 chuyển sang `parity.rs`; E2E `m16_e2e` dựng DB riêng `bean_e2e_*`; `wipe-history.sh` viết PG; architecture test 7/7 (trần 300 dòng — `q_bw` tách thành `q_bw_project`/`q_bw_task`/`q_bw_note`) | Cần server PG từ đây (README ghi rõ); vector/pgvector cho search lịch sử còn backlog (D30.4) |
| **M34 — Hybrid search pgvector (D31)** | ✅ Hoàn thành, đã bật prod | (commit này) | `[embedding]` (mặc định tắt, D31.1): embedder `NimEmbedder` (NIM `/embeddings`, asymmetric `input_type`, kiểm chứng thật 2048 chiều); migration cột `vector(2048)` trên `messages`+`memories` (fail-open khi thiếu pgvector); `memory_search` hybrid FTS + cosine chuẩn hoá per-source (D31.4); nhúng message fire-and-forget sau commit, K5 loại lượt đang chạy; **không** HNSW — pgvector chặn 2000 chiều, exact scan là đủ (D31.5); 3 lỗi thật bắt được bằng test (HNSW 2000-dim, chọn bảng sai, SQL NULL ba giá trị) — chi tiết `docs/decisions.md` mục 31 | **Đã bật prod 2026-12-07** (`[embedding] enabled = true`, backup `bean.toml.bak-m34`): kiểm chứng thật qua kịch bản `--fake-llm` 0 token — `memory_save` lưu embedding 2048 chiều thật, `memory_search` "wifi nhà mình là gì" trả đúng ghi nhớ điểm 1.0 (FTS thuần phải rỗng vì thiếu từ `mình`/`gì` ⇒ nhánh cosine hoạt động). Lỗi thật K38: `sqlx::migrate!` stale ở build release — binary mới chạy với bộ migration cũ, sửa bằng `build.rs` `rerun-if-changed=migrations`; `search_history` mặc định tắt (K5); NIM 391 model của OpenRouter không có `/embeddings` |
| **Nợ `cargo audit` (tồn từ M32, CI job `audit` đỏ)** | ✅ Đóng | `7d8c035` + fix CI | `make audit` xanh lại: xoá `testcontainers`/`testcontainers-modules` khỏi dev-deps `bean-db` (khai báo nhưng không dùng — test nối PG cluster thật qua socket từ M33) ⇒ prune khỏi cây `bollard 0.16` → rustls 0.22.4 (2 CVE) + webpki 0.102.8 (5 CVE) + rustls-pemfile 2.2.0 (unmaintained) **và hickory-proto/resolver 0.25.2 (17 advisory, không có bản vá trong 0.25)**; web: `react-router` 8.4.0 → 8.5.3 (`pnpm audit --prod` sạch) | Không cần ignore hickory nào — kế hoạch ignore 17 ID bỏ; theo dõi reqwest 0.13 cho teloxide-core (hiện 0.17 là latest, vẫn ghim reqwest 0.12) |
| **M35b — Đa camera bean-streamer (D33.10–D33.13)** | ✅ Code + test xanh | (commit này) | `cameras.toml` (`~/.config/bean-streamer/`, không secret — `password_env` chỉ tên biến, giá trị trong env 0600) là nguồn chân lý N camera; mỗi camera một phiên độc lập (409 theo camera, camera khác xem song song); `--cameras-file` thắng legacy `--rtsp-url` chỉ khi ≥ 1 camera (file thiếu/rỗng ⇒ fallback legacy); `GET /api/cameras` + bean proxy `/api/streamer/cameras` (types ts-rs mới `StreamerCameraInfo`/`StreamerCamerasResponse`, `StreamerOfferRequest.camera?`); SSRF thêm dải CGNAT 100.64/10 (Tailscale); camera lạ 404 `camera_not_found`, không camera 501; UI trang Camera: bộ chọn camera (react-query, refetch 10s), đổi camera nhả slot cũ; tool `streamer_status`/`streamer_control` không đổi; docs D33b + `bean.example.toml` + README crate | Option C (NVR + nhận diện khuôn mặt AI) chỉ ghi lại làm cửa mở rộng trong `docs/decisions.md` — CHƯA làm; **chưa kiểm chứng với camera thứ hai thật** (cần RTSP của camera đó) |
| **M35 — Bean Streamer: relay RTSP→WebRTC cho camera (D33)** | 🟡 Code + test xanh, đã chạy thật | (commit này) | Crate `bean-streamer` tích hợp vào workspace (không còn project riêng trong `workspace/`): pipeline RTSP 1.0 (Digest/Basic auth) + RTP H.264 depacketize + WebRTC non-trickle, **mDNS tắt** (fix ICE kẹt "connecting" — resolve `.local` từ mDNS socket source-IP lệch làm agent lặp `discard success message`); mật khẩu camera qua `--password-env` đọc một lần lúc startup (prompt per-challenge từng chặn `POST /api/offer` tới khi browser đói answer ⇒ ICE chết 25–30s); watchdog 45s dọn pc zombie; tool `streamer_status` (Safe) / `streamer_control` (Confirm) gắn tag `streamer-control`, gọi `streamerctl` (systemd --user) bằng argv cố định, output bọc untrusted; `[streamer]` config + `validate()`; unit hardening `deploy/systemd/bean-streamer.service` | Đã E2E với Chrome thật: connected <1s qua prflx, zombie recovery ~30s; **chưa kiểm chứng luồng RTP thật của camera** (cần mật khẩu camera mới — mật khẩu cũ đã lộ trong log chat) |
| **M36 — Livestream ingest trình duyệt → RTMPS (D34)** | 🟡 Code + test xanh, chưa smoke key thật | (commit này) | `bean-streamer` mở rộng thành ingest: browser WebRTC sendonly H.264 → depacketize → `ffmpeg` push RTMPS (TikTok đầu tiên); `live.rs` LiveManager chống race (state một Mutex, callback key theo session id, test race mới); **watchdog frame-đầu** `BEAN_LIVE_PUSH_TIMEOUT_SECONDS` (mặc định 30s — không có gói RTP video nào ⇒ phiên lỗi, chống ffmpeg treo ảo); một stream/409 `live_busy`; bean-web proxy `POST /api/live/offer` (D34.7); tool `live_status` (Safe) / `live_control` (Dangerous, chỉ stop) tag `live-control`, output untrusted, đăng ký khi `[live].enabled` + nhóm `live`; trang UI `/live` chọn camera/màn hình, map lỗi nghiệp vụ `LIVE_ERROR_KEY`; `[live]` section `bean.example.toml` | Video-only (audio chưa hỗ trợ — D34.2, UI đã ghi rõ); **chưa smoke test thật với stream key TikTok** (cần `BEAN_LIVE_TIKTOK_RTMP_URL` trong env streamer); zombie tab đóng bất ngờ dọn bằng ICE timeout ~45s hoặc `live_control stop` |
| **M37 — Sổ tài khoản mạng xã hội (D35)** | 🟡 Code + test xanh, chưa smoke token thật | (commit này) | Bảng `social_accounts` (migration PG) + contract test Memory/PG (CRUD, patch hợp nhất, `only_enabled`, survive-reopen); REST `/api/social/accounts` — GET user, POST/PATCH/DELETE admin + step-up mật khẩu (D19.5), audit `social.account.*` chỉ tên biến + platform, DB trước → `secrets.env` sau (lỗi ghi ⇒ xoá hàng); tool `social_accounts_list` (Safe, tag `marketing-read`); `marketing_publish` nhận `account_id` — đích `account.endpoint` > preset x/facebook > `NoEndpoint` (tiktok/youtube), chỉ tài khoản enabled, token resolve **mỗi lần gọi** (env > secrets.env, D19.3) qua `TokenResolver`; UI trang Marketing: sổ nhóm theo nền tảng + form thêm + step-up dialog, route `/marketing`, i18n vi+en; seam test `BearerPoster` (D35.8 — wiremock không chạm được qua SafeHttpClient vì SSRF chủ ý chặn loopback) | **Chưa smoke publish thật** (cần token thật trong `secrets.env`); Phase 3 — lịch đăng + metrics — chưa làm; TikTok/YouTube bắt buộc endpoint riêng (proxy/Zapier) |
| **M39 — Giám sát phần cứng máy chạy Bean (D36)** | 🟡 Code + test xanh, chưa kiểm chứng lâu dài trên máy thật | (commit này) | Crate `bean-hardware` (SRP/DIP): trait `HardwareSource` stub-able, sampler nền 30s nhận `CancellationToken` (tắt êm); đọc /proc, /sys qua `spawn_blocking`, chương trình ngoài (smartctl -j, nvidia-smi, df -P -k, systemctl --user is-active) argv cố định (D14.5) + `select!` + `kill_on_drop`, cắt UTF-8, parse như dữ liệu không tin cậy; nguồn thiếu ⇒ `unavailable` kèm lý do, không bao giờ 0 (K26); lịch sử PG `hw_samples` + `hw_alert_events` qua DbPool chia sẻ, retention 168h; tool `hardware_status` (Safe, tag `hardware-read`) — whitelist trường, serial rút gọn, không bao giờ trả output thô; REST `/api/hardware` (snapshot+fire+interval) · `/api/hardware/history?metric=&minutes=&scope=` (giảm mẫu ≤300 điểm, metric lạ 422 `unknown_metric`) · `/api/hardware/alerts?limit=`; module tắt ⇒ 404 `module_disabled`, thiếu tag ⇒ 403; engine cảnh báo: hysteresis 5%/2°C, cooldown 30 phút, for_seconds, chỉ severity `high` gửi trực tiếp qua `AlertSink` (RouterAlertSink → outbox khi lỗi), 1 tin phục hồi, unavailable chỉ ghi `data_lost` không reset firing, restart khôi phục firing từ PG; UI "Phần cứng": thẻ tổng quan + SVG trend 15m/1h/24h + bảng dịch vụ + huy hiệu firing + dải sự kiện, refetchInterval khớp sample_interval, dừng khi tab ẩn, queryKey riêng (K26) | `[hardware]` mặc định TẮT + validate fail-closed; smartctl cần root/CAP_SYS_RAWIO ⇒ unavailable mặc định, sudoers tuỳ chọn (README); câu hỏi mục 8 đã chốt: lịch sử lưu PG, 30s/7 ngày, chỉ high gửi |
| **M40 — Model chuyên trách theo role (D37)** | 🟢 Kiểm chứng thật: role qa (open-router, 2026-12-17) + role developer (lfm3 rồi GLM free, 2026-12-20) | (commit này) | `RoleConfig` (`crates/bean-types/src/config/agent.rs`) thêm `provider`/`model` (Option) — mỗi role ghim profile + model chuyên trách (qa rẻ, developer mạnh); `Config::validate()` chặn lúc boot: trim-rỗng, profile lạ, model ngoài `allowed_models` của profile (`effective_allowed_models()`); role là tầng B ⇒ sửa qua UI/REST cần restart (D37.1); run: dựng provider lỗi runtime ⇒ `warn` + fallback provider toàn cục, không chặn run (D37.2); provider chuyên trách không có chuỗi failover (D37.3); `SubagentDispatcher` resolve provider theo role của chính agent con, không kế thừa model Manager (D37.4); cache provider theo key `(profile, model)` trong `RouterInner.role_llms` (D37.5); REST `RoleDto`/`RoleCreateRequest`/`RoleUpdateRequest` + `GET/POST/PUT /api/settings/roles` qua `validate_and_write_doc` (sai ⇒ 4xx); UI Cài đặt → RolesPanel chọn profile từ `GET /api/config/llm` + model từ allowed_models; RBAC tắt ⇒ hành vi không đổi | Test: config 71/71, subagent 11/11, roles_rest 9/9, `make check` xanh; **đã kiểm chứng thật** (2026-12-17): role `qa` ghim `open-router` + `nvidia/nemotron-3.5-super-vl:free`, agent con chạy thành công qua `bean run`, sổ usage PG ghi đúng cặp (role qa / model nemotron) 70417 in / 364 out; 2 lỗi thật vá trong lúc kiểm chứng: D37.7 (usage chảy vào model toàn cục) và D37.8 (CLI `bean chat`/`bean run` không wire `secrets.env` vào RouterOptions — provider role dựng bên trong Router không đọc được key, 401 dù key có thật); guardrail bắt 2 lỗi khi làm: clippy `collapsible_if`, trần 600 dòng `validate.rs` ⇒ tách `validators.rs`; **kiểm chứng thật lần 2 (2026-12-20, role developer)**: qwen2.5-coder:1.5b bị loại — không emit `tool_calls` có cấu trúc qua Ollama (status done ảo, DB chứng minh 5 session subagent chỉ có 1 assistant msg, 0 tool msg), thay bằng `lfm3:1.7b-q4_K_M` local (test curl trước khi pin — bài học: catalog tag `tools` không phải bằng chứng); sau pin agent con tự emit tool call thật (audit session 108 `subagent` + usage PG khớp cặp developer/lfm3 4100/1058); qwen đã `ollama rm`; **đổi lần 2 (cùng ngày)**: lfm3 bị loại sau test năng lực (app CLI todo 150 dòng — bug chết ngay lệnh đầu tiên, không tự chạy thử; 1.7b chỉ đủ task 1 file nhỏ), pin mới `~z-ai/glm-latest:free` trên open-router (dấu ngã là phần của model ID thật — bản không-tilde không tồn tại; alias của `z-ai/glm-5.3:free`; đã test curl emit tool_calls chuẩn), profile `ollama` xóa khỏi bean.toml, lfm3 đã `ollama rm`; cảnh báo: model :free dính 429 upstream rate-limit — chuyên trách không failover (D37.3) |
| **M41 — Sổ kế toán ghi sổ kép (D38)** | 🟡 Code + test xanh, chưa ghi sổ thật trên máy | (commit này) | Store `FinanceStore` (in-memory + PostgreSQL cùng đi qua `finance_rules.rs` — một nguồn chân lý cho mọi bất biến sổ: cân Nợ/Có theo VND quy đổi, VAT `total == net + vat`, MST 10/13 số, kỳ chốt fail-closed, hóa đơn không trùng; D38.4); money i64 minor (VND exp 0, USD exp 2), tỷ giá theo ngày phát sinh scale ×10⁴, `amount_base_minor` luôn VND chốt lúc tạo (D38.2); bảng `finance_*` migration PG + contract test chung cả hai Store; tool `bean-finance`: `finance_report` (Safe, finance-read), `finance_entry_draft` + `finance_invoice_draft` (Confirm, finance-write) — **không tồn tại tool nào đăng sổ** (D38.3); REST `rest_finance.rs` (entries/invoices/reports) + `rest_finance_catalog.rs` (accounts/budget/fx/periods, tách giữ trần 600 dòng): đọc = finance-read, ghi nháp = finance-write, **đăng sổ + chốt kỳ = admin + step-up + audit**, danh mục/FX = admin, lỗi nghiệp vụ 422 nguyên văn tiếng Việt (D38.7); `validate_rbac()` chặn role `finance-write` cùng `dev-write`/`infra-*` trừ wildcard (D38.1) + role mẫu `bookkeeper`; UI `web/src/features/finance/` — 5 tab (nháp chờ duyệt + step-up, sổ nhật ký, hóa đơn, báo cáo, danh mục/FX/kỳ), route `/finance`, i18n vi+en; 3 skills: `tai-chinh-doanh-nghiep`, `ke-toan-so-sach`, `hop-chuan-ifrs-luat-vn`; Bean KHÔNG phát hành hóa đơn điện tử (D38.8) | **Chưa ghi sổ thật** — cần người dùng nhập danh mục tài khoản + tỷ giá rồi tạo bút toán đầu tiên; báo cáo chỉ tính posted (D38.5), lãi/lỗ tỷ giá cuối kỳ là bút toán điều chỉnh của người dùng |
| **M42 — Domain pháp lý chuyên trách (D39)** | 🟡 Code + test xanh, chưa dùng thật; D39.6: role pháp lý trực trật như security — tag `direct-to-user` (thuần kiến trúc, không gắn tool) cho relation `AlertsDirectly`, Dashboard vẽ ở hàng làm việc thẳng với Bạn | (commit này) | Crate `bean-legal` 3 tool: `legal_deadlines` (Safe, legal-read) tính hạn kê khai VN thuần lịch (D39.2 — VAT tháng/quý, BHXH, TNDN tạm tính, quyết toán, TNCN, môn bài, kèm căn cứ pháp lý); `legal_check_invoice` (Safe, legal-read) kiểm hình thức hóa đơn sổ M41 đối chiếu NĐ 123/TT78 (D39.5); `legal_doc_draft` (Confirm, legal-draft) tạo hồ sơ pháp lý NHÁP `created_by = agent:s<session>`; store `LegalStore` (in-memory + PostgreSQL cùng đi qua `legal_rules.rs`) bảng `legal_documents` + contract test chung cả hai Store; **KHÔNG tồn tại tool duyệt hồ sơ** — draft → active là `POST /api/legal/documents/{id}/approve` admin + step-up + audit `legal.doc.approve` (D39.3); hết hiệu lực chỉ ĐÁNH DẤU expired/terminated, không đường xoá (D39.4 — lưu trữ ≥10 năm NĐ 41/2018); `validate_rbac()` chặn role giữ `legal-draft` cùng finance/dev/infra trừ wildcard (D39.1) + role mẫu `legal`; REST `rest_legal.rs` 6 handler: đọc = legal-read, nháp = legal-draft, duyệt = admin + step-up; `deadlines_for`/`invoice_form_issues` pub từ bean-legal cho REST — một nguồn chân lý; UI `web/src/features/legal/` 3 tab (hồ sơ + duyệt step-up, hạn kê khai, kiểm hóa đơn), route `/legal`, i18n vi+en; skill `nghia-vu-phap-ly-doanh-nghiep` | **Chưa dùng thật** — cần người dùng tạo hồ sơ đầu tiên + duyệt qua UI; kiểm tra chứng từ chỉ hình thức, không thay cơ quan thuế (D39.5); hạn kê khai hardcode kèm test thuần lịch — luật đổi thì sửa code |
| **M44 — `apply_patch` đa hunk nguyên tử + `count_tokens` chuẩn (D41)** | ✅ Hoàn thành (2026-12-18) | (commit này) | Tool `apply_patch` trong `bean-tools` (`patch.rs`, Confirm, tag `dev-write` — RBAC như `write_file`/`edit_file`): vá nhiều hunk/nhiều file trong MỘT lần gọi, nguyên tử — mỗi hunk `old` phải duy nhất tại thời điểm áp (hunk sau thấy kết quả hunk trước), đọc hết → tính hết → chỉ ghi khi mọi hunk khớp, ghi lỗi giữa chừng báo `written` để rollback qua `rollback_workspace`; trần 10 file / 50 hunk / 200.000 ký tự; output không bọc untrusted (do agent tự tạo); thẻ xác nhận D27 mô phỏng hunk + diff bounded 30 dòng/file, cắt 6.000 ký tự — lý do: `edit_file` một chuỗi duy nhất khiến model lặp thất bại "chuỗi không duy nhất" (pitfall 22.3). `count_tokens` trên trait `LlmProvider` (D41.2): mặc định `LlmError::Unsupported` (fail-open), Anthropic cài qua `POST /v1/messages/count_tokens` (body tái dùng `build_request_body` bỏ `max_tokens`, gồm cả tools); `compact_via` bean-memory ưu tiên số đếm chính xác, lỗi lùi heuristic `chars/4`; truyền tools rỗng chủ đích (compact_via không có registry); API miễn phí, `Unsupported` không retry. Test: unit patch 11, integration file_tools +4, bean-llm wire +2, fake +1 | Cần run thật với model để xác nhận giảm vòng lặp "chuỗi không duy nhất" trên repo thật; số đếm compaction thiếu token tool schemas (đã ghi D41.2, chấp nhận) |
| **M45 — Tool git chỉ đọc + skill `review-code` (D42)** | ✅ Hoàn thành (2026-12-18) | (commit này) | Nhóm tool `git` (M45, D42.1): `git_status` (`status --porcelain=v1 -b`) + `git_diff` (`diff`, tuỳ chọn `staged` = `--cached`, tuỳ chọn `path` sau `--`) — luôn Safe, tag `dev-read` (role `qa` không thấy), nhóm `git` trong `KNOWN_TOOL_GROUPS` + đăng ký `build_registry` (thiếu trong `[tools].enabled` chỉ bị seed-disabled, bật hot được từ màn Tools); argv cố định không shell, cwd ghim workspace root, `path` chặn tiền tố `-` + path jail `ws.resolve`, output cắt 20.000 ký tự UTF-8, bọc `<untrusted_content>` + `untrusted_seen`; mọi git **ghi** vẫn qua `run_shell`. Skill `skills/review-code` (D42.2): quy trình status → diff unstaged → staged, checklist đúng đắn/bảo mật/kiểm thử/phong cách, báo cáo `Chặn`/`Nên sửa`/`Gợi ý`, chỉ nhận xét không tự sửa. Test `bean-security/tests/git_tools.rs` 7 case (repo dựng bằng `Command` argv cố định `-c user.email`, không shell, thiếu git thì bỏ qua sớm) | Cần run thật: agent review thay đổi chưa commit qua 2 tool mới thay vì `run_shell`; việc thêm tool git khác (log/show) làm theo OCP bằng cách thêm vào nhóm `git` |
| **M46 — Live chat YouTube cho trực bàn livestream (D46)** | ✅ Hoàn thành (2026-12-24) | (commit này) | 2 tool trong `bean-marketing/src/live_chat.rs`: `live_chat_read` (Safe, tag `marketing-read`) đọc `liveChatMessages.list` — `liveChatId` tự dò từ `liveBroadcasts.list` (`active&mine=true`) hoặc truyền thẳng, output format `publishedAt \| author \| message` + gợi ý `page_token`, bọc `<untrusted_content>` + `untrusted_seen`; `live_chat_reply` (**Dangerous** khai cứng, tag `marketing-publish`) insert `textMessageEvent`, text ≤200 ký tự, luôn duyệt từng câu. D46.2: 401 ⇒ tự đổi refresh token (OAuth 3 slot `BEAN_SOCIAL_YOUTUBE_<slot>_CLIENT_ID/CLIENT_SECRET/REFRESH` của sổ M37) rồi retry đúng 1 lần, token mới cache RAM (hết hạn −60s), không ghi `secrets.env`. D46.3: seam `BearerPoster::{get_bearer, post_form}` (default `Err`) — test dùng fake seam vì SSRF chặn loopback; D46.4: `describe_http(&SsrfError) -> String` tái dùng `error_detail` redact/cắt, không thêm variant. Đăng ký tách `crates/bean/src/registry/marketing.rs` (registry.rs 536 dòng, trần 600). Test 14 case `live_chat` | **Chưa chạy thật** — cần kênh đang live: đọc được bình luận thật, gửi 1 câu đã duyệt; access token sẽ tự refresh giữa live (kịch bản chính của thiết kế) |
| **M47 — Inject Clock vào Router/MCP + ToolCtx biết múi giờ (D47)** | ✅ Hoàn thành (2026-12-27) | (commit này) | Tách `Clock`/`SystemClock`/`FixedClock` từ `scheduler.rs` sang module riêng `bean-core/src/clock.rs` (scheduler chỉ còn re-export). `RouterInner` thêm `clock: Arc<dyn Clock>` — `RouterDeps` giữ nguyên (tránh vỡ ~25 literal test): constructor mới `with_clock` + `with_options_clock` (bản cũ delegate qua `SystemClock`); Router thay mọi `Utc::now()` nội bộ bằng clock: confirm `begin/resolve/expire` (nhận `requested_at` từ caller), outbox retry delay, learning gate cooldown (`reserve(now)`), `dispatch::notify`, finish run `resolved_at`. `McpAuth` thêm `with_clock` — token expiry theo đồng hồ inject, không sleep được test. `ToolCtx` thêm `timezone: String` (`with_timezone`, mặc định `UTC`): run chat truyền `agent.timezone`, `call_tool_as` (MCP) fallback `UTC`; `finance_aging` + `legal_deadlines` đổi fallback `as_of` rỗng sang `today_date_in(&ctx.timezone)` — kế thừa dọn timestamp `7ba0cc0` + `83af884`. Test mới: `fixed_clock_set_and_advance`, `token_expiry_follows_injected_clock_without_sleep`, `confirm_timestamps_follow_injected_clock` (router), `outbox_retry_delay_follows_injected_router_clock` (scheduler), `reserve_uses_injected_now_for_cooldown` (learning), `empty_as_of_uses_ctx_timezone_not_utc` ×2 (aging + deadlines, Kiritimati UTC+14). `make check` xanh | Ranh giới M47 giữ nguyên: không đổi semantics nghiệp vụ, confirm timeout vẫn `tokio::time::timeout` theo Duration; scheduler + bean-hardware giữ pattern riêng (`Scheduler::with_clock` đã có); `Utc::now()` còn lại ở `prompt.rs` (giờ hiển thị system prompt), `bean-types::time`, bean-hardware/bean-web — ngoài phạm vi milestone |
| **M48 — Failover cho role chuyên trách + thông báo khi chuyển provider (D48)** | ✅ Hoàn thành (2026-12-27) | (commit này) | D48.1 sửa D37.3: `role_llm_effective` bọc provider ghim theo role bằng `FailoverProvider` từ `[llm].fallback_profiles` (model chuyên trách vẫn chạy trước; lỗi 429/5xx/mạng/401/403 mới rơi dự phòng; rỗng ⇒ hành vi cũ) — nguồn gốc: ca BPOST 2026-12-27, developer chết 5 lần vì 429 >10 phút. D48.2: `bean-llm` thêm `FailoverEvent`/`FailoverHook` (bắn tại mỗi lần chuyển candidate, cả stream + model-override); Router cài hook bắt `Weak<RouterInner>` (tránh vòng tham chiếu), spawn giao tin `Notification` tới mọi session đang có run active, cooldown 300s/cặp `from→to` qua `Clock` inject, ghi session DB trước khi `notify` (lỗi tự vào outbox). Tách `llm_profiles.rs` → `llm_providers_crud.rs` (guardrail 600 dòng: 218 + 394). Test mới: 6 hook test bean-llm, 3 test `role_llm_effective`, tích hợp `failover_notice_reaches_channel_of_running_run`. `make check` xanh | Không bọc kép provider: `runtime.rs` trả provider BARE, Router là nơi DUY NHẤT gắn chuỗi; hook im lặng khi không có candidate kế tiếp; notify chỉ khi run active (failover sau-run/reflection không gây tin rác); `RouterDeps` giữ nguyên 12 field |
| **S3 — Sub-agent song song (spawn_agent)** | 🟡 **Đã chạy thật với model (2026-11-30)** | `6adab50`, `f149919` | Tool `spawn_agent` (Safe, untrusted) — Manager giao việc agent con bằng role `[[roles]]`; `SubagentDispatcher` bean-core dựng **per-run** (snapshot config + io + cancel), session agent con `channel = "subagent"` trong cùng store; báo cáo chuẩn hoá `{status, summary, risks, session_id}`; fail-closed role không tồn tại ⇒ báo cáo lỗi, không vỡ vòng lặp; cấm spawn lồng v1 (run con `subagents: None`); confirm của agent con forward lên parent kèm tiền tố `[subagent <role>]`; timeout tool riêng 20× `tool_timeout_seconds`; ngân sách theo role (M21.7) tự enforce. **Kiểm chứng thật (session 47, web):** spawn agent con role `developer` tạo file HTML → confirm forward lên parent → duyệt → file tạo trong workspace, Manager đọc lại xác minh; confirm ghi đúng `role=developer` vào `confirm_log` (mục 4, đợt 2026-11-30) | Multiple agent con chạy song song trong **một** nhóm tool Safe có trần 4 (D24); confirm của sub-agent trên dashboard bản instabox chưa kiểm chứng riêng |

**Chú thích:** “🟡” không có nghĩa code chưa tồn tại; đó là trường hợp logic đã triển khai và test xanh nhưng tiêu chí vận hành thực tế hoặc known issue liên quan chưa hoàn tất.

**Đợt 2026-11-18 — chốt lộ trình (K30 full, Q8 run_shell, tag thật, M25 smoke):**

- **K30 full (b64124a):** `LlmConfig.api_key`, `LlmProfile.api_key`, `VoiceConfig.api_key` → `Option<secrecy::SecretString>` qua module serde thủ công (serialize lộ plaintext — chỉ cho file 0600 do Bean quản; deserialize bọc `SecretString` ngay tại biên). Vá toàn bộ consumer (`llm_profiles.rs`, `rest_config.rs`, `config_cmd.rs`, `doctor.rs`, `products.rs`, `voice_state.rs`); test hồi quy `debug_config_khong_bao_gio_lo_api_key`. Known-issues K30 chuyển **đã đóng**.
- **Q8 — chính sách xác nhận `run_shell` theo sandbox mode (chủ dự án chốt):** docker mode ⇒ `Safe` (sandbox cách ly là rào cản chính, deny-list vẫn ép hỏi mẫu nguy hiểm); host mode ⇒ whitelist `[security.sandbox].host_allow_programs` (chữ đầu khớp nguyên từ + không có ký tự nối shell ⇒ `Safe`, danh sách rỗng ⇒ hỏi mọi lệnh — fail-closed). Code tại `bean-security/src/shell.rs` (`host_allowlisted`) + `bean-types/src/config/tools.rs`; test mới trong `shell.rs`/`validate.rs`/`sandbox.rs`.
- **Q9 — chốt phạm vi giai đoạn đóng lộ trình:** soak 24h bỏ (systemd `Restart=always` là soak tiếp diễn); S3/S4, sub-agent song song, LSP-bridge vào backlog; VS Code extension bỏ; Telegram một người dùng; streaming không cần Anthropic (openai_compat SSE đã nối agent loop).
- **M30 phát hành thật — ĐÃ XONG:** tag `v0.1.2` push, CI 4/4 xanh (`check-rust`, `check-web`, `audit`, `eval baseline`), release workflow build đủ **5 target + `SHA256SUMS`** thành công (lần đầu chứng minh end-to-end từ tag tới artifacts).
- **M25 smoke — ĐÃ XONG:** `bean mcp serve` (stdio) với client `@modelcontextprotocol/sdk` 1.32.2: token auth OK (client `m25-test`, role monitor); cổng expose chặn đúng — 13 tool của server `everything` bị loại, chỉ `memory_query` (tag `memory-read`, Safe) được expose; output bọc `<untrusted_content>` đúng thiết kế; tham số thừa bị từ chối ở ranh giới sanitize với thông báo rõ. Phát hiện + vá luôn: `memory_query` trả lỗi khi `MEMORY.md` chưa tồn tại trong khi agent coi file thiếu là rỗng (context.rs) — hai đường đọc phải cho cùng một sự thật (bất biến của chính tool); đã sửa NotFound ⇒ thông báo "trống/chưa được tạo" kèm test (`f957641`).

**Đợt 2026-11-30 — spawn_agent chạy thật + persist confirm (f149919):**

- **S3 chạy thật (session 47, web):** "spawn subagent developer tạo file html" → Manager gọi `spawn_agent {role: developer}` → agent con `write_file` → confirm forward lên parent hiển thị trên UI → duyệt → file tạo trong workspace, Manager đọc lại xác minh rồi báo xong. Toàn bộ chuỗi run lưu trong DB (messages seq 1–6).
- **Persist confirm vào DB (migration v11):** bảng `confirm_log` (session_id, run_id, confirm_id, tool, risk, prompt, outcome, decided_by, role, created_at, resolved_at) — mọi quyết định allowed/denied/expired được ghi khi resolve; bổ sung cho audit JSONL một nguồn truy vấn được bằng SQL.
- **Attribution role confirm của sub-agent (f149919):** bug thật — confirm của agent con hiển thị/ghi log như admin. Sửa: `RunIo::confirm` nhận struct `ConfirmAsk` kèm `role` (gom struct tránh `too_many_arguments` — quy tắc 8 AGENTS); `SubagentIo` ghi đè `role` + prefix `[subagent <role>]` kể cả khi RBAC tắt; `ConfirmRegistry::begin` fallback `queue.role_of(&run_id)`; `RouterState.subagent_active` + `SubagentActiveGuard` (Drop chống rò rỉ khi `spawn_agent` timeout) — hub đếm Working từ bảng này. Test mới `bean-core/tests/subagent.rs` (attribution + hub working, 5/5). Kiểm chứng thật: dòng `confirm_log` `tool=write_file, role=developer, decided_by=web:admin, outcome=allowed` (2026-11-30 12:29 UTC).
- **Deploy instabox vá layout (2026-11-30):** máy sandbox được tạo lại — bean chuyển sang `/data/home/bean-app/` (không còn `~/bean`); sửa 4 chỗ path trong `scripts/instabox-deploy.sh` + `instabox-swap.sh` (backup, push binary abs path, `dist.tgz` đẩy với remote tường minh vì push không có REMOTE giữ basename, restart/rollback log). Deploy `f149919` thành công: binary SHA khớp, health 200, migration v11 áp trên box.

**Đợt 2026-12-05 — rà soát lộ trình chất lượng + chạy lại eval thật (3/3 pass):**

- **Eval thật chạy lại toàn bộ pass (2026-12-05):** `bean eval run --tasks evals/tasks-real --provider real` với key từ `~/.bean/secrets.env` (NVIDIA GLM-5.3-flash qua `openai_compat`) — **3/3 pass, 100%**:
  - K12 `real_compaction_long_history`: 6.6s, nén 30 message (removed 12, kept 19), summary lưu, run không lỗi API.
  - K17 `real_reflection_skill_draft`: 76.8s, 6 tool call thật (5 read + 1 write — model gộp 5 read vào một response, parallel tool call hoạt động), reflection JSON đúng schema, draft tạo.
  - Failover `real_failover_dead_primary`: 9.4s — provider chính cổng 9 chết qua 3 lần retry (backoff 1.2s/2.4s/4.8s) → chuyển fallback NVIDIA, run `final`.
  - Baseline fake ngay trước đó cũng **6/6 pass**. Số đo tại `evals/out/metrics.jsonl`, trajectory tại `evals/out/trajectory/`.
- **Xác minh nợ nhỏ đã đóng hết trong code (2026-12-05):** K3 (`SqliteStore::request` có `tokio::time::timeout` 10s, trả `StoreError::Internal` rõ ràng — `sqlite/inner.rs`); K4 (hai thread writer/reader tách connection, `CmdKind` phân loại vét cạn, FTS read không chặn `append`); K25 (`BrowserGuard` + `HostResolver` + `check_resolved`, test chống DNS rebinding loopback/metadata); K30 (đã đóng 2026-11-18 — `SecretString` + serde thủ công, test hồi quy `debug_config_khong_bao_gio_lo_api_key`); K31 (CSP `default-src 'self'` không có `font-src` hạn chế — font tự host được phép).
- **Xác minh Mục 3 năng lực agent (2026-12-05):** tool song song (`agent/parallel.rs` — semaphore `MAX_PARALLEL_TOOL_CALLS`, chỉ ghép call `Safe` **liên tiếp**, Confirm/Dangerous luôn tuần tự, kill-switch `parallel_safe_tools`); plan gate D30 (`agent/plan_gate.rs` — chặn tool `Risk != Safe` khi kế hoạch chưa duyệt, fail-closed); checkpoint/rollback D26 (`bean-security::checkpoint` + `rollback_workspace`, chụp một lần trước tool rủi ro đầu tiên, lỗi chụp ⇒ từ chối tool ghi); subagent `S3` có checkpoint riêng. `cargo test -p bean-core -p bean-security` xanh toàn bộ (78+27+…), `cargo check --workspace` sạch.
- **Dọn build cache:** `make clean-build-cache` xoá `target/debug` (~32GB), giữ `target/release` (quy tắc 22.29).
- Còn lại theo lộ trình: embedding cho bộ nhớ chỉ thêm khi có bằng chứng FTS khoá không đủ (Mục 4); prompt caching Anthropic chờ key Anthropic (chủ dự án để sau cùng).

**Đợt 2026-12-06 — Graphify (knowledge graph) kiểm chứng thật end-to-end:**

- **Hiện trạng thực tế:** server `graphify` (beanpress) đã được đăng ký sẵn từ 2026-12-05 17:15 (`tool_count: 13`) do cấu hình có sẵn trong `bean.toml` từ đợt làm beanpress — nhưng **chưa lần nào gọi tool** (journal `mcp__graphify__` = 0).
- **Build graph cho chính repo Bean** (`/home/bean/dev/bean/graphify-out/graph.json`, đã gitignore): pipeline code-only AST — detect 755 file (724 code, tự prune `target/`, `node_modules/`, `.git/`) → extract **8452 nodes / 25981 edges trong 11.7s, 0 token LLM** → build/cluster **8729 nodes / 24946 edges / 272 communities**. God nodes hợp lý: `Config`, `StoreError`, `SessionId`, `ToolError`, `WebState`. `graph_stats` qua MCP xác nhận khớp (`EXTRACTED 95%`, built tại commit HEAD).
- **Cấu hình:** thêm `[[mcp_servers]]` thứ hai `graphify-bean` trỏ tới graph repo (một repo một graph — theo đúng chú thích cấu hình hiện có); thêm ví dụ graphify vào `bean.example.toml`. `beanctl restart` — cả hai server đăng ký đủ 13+13 tool.
- **Smoke test lần gọi graphify đầu tiên qua vòng lặp Bean thật** (`bean chat --fake-llm` — provider thật đang hỏng, xem dưới): `mcp__graphify-bean__graph_stats` → thẻ Confirm (trust=false) → Allowed → MCP round-trip OK → kết quả bọc `<untrusted_content>` đúng mục 15.4 → `Nodes: 8729 / Edges: 24946 / 272 communities`.
- **Pitfall harness test một-lần:** gọi `graphify-mcp` bằng pipe rồi đóng stdin ngay sẽ mất response của `tools/call` với graph lớn (session MCP bị huỷ lúc EOF trước khi kịp load graph ~10MB); Bean không dính vì giữ stdin mở suốt phiên. Test thủ công phải giữ pipe mở (ví dụ `{ cat req.json; sleep 90; } | graphify-mcp …`).
- **Lỗi provider đang tồn tại (chưa xử lý):** profile `amd` model `DeepSeek-V4-Flash` trả stream rỗng — `provider streaming kết thúc mà không có stop reason`, failover cũng dính; 6/6 lần thử 2026-12-06 09:00–09:05. Thuộc nhóm lỗi provider đã ghi nhận gần đây (timeout, `error decoding response body`) — cần theo dõi riêng, không phải do thay đổi graphify.
- **Điều tra gốc rễ "graphify không thấy caller của `resolve_confirm`" (2026-12-06, đã đóng):**
  - Hiện tượng Bean báo **đúng** về graph: node `.resolve_confirm()` chỉ có 1 incoming (`method <- Router`), 4 outgoing (calls `risk_str()`, `.emit()`, references `RouterError`/`Decision`); không có edge nào tại 10 dòng gọi; không có dangling link.
  - Nhưng kết luận "graphify không lưu caller" là **sai**: graph có **1086 link `calls` vào method** — mất mát nằm ở tầng extraction (raw `.graphify_extract.json` không có edge nào từ 10 call site), build/dedup vô tội.
  - **Root cause trong code graphify** (`extract.py::_resolve_rust_self_member_calls`, guard nhập nhằng #543/#1219): pass chéo file cố tình bỏ mọi member-call có receiver **không phải `self`** — tên method trần không có bằng chứng import, dễ trùng free function cùng tên; chỉ khôi phục `self.method()` chéo file (#2234); non-self receiver "cần type inference, để dành extension sau". Call **cùng file** vẫn được lưu → giải thích 1086 link đó.
  - **10/10 call site đều non-self receiver** (dòng 1-based): `handlers.rs:132` (`router.resolve_confirm`), `ws.rs:200` (`state.router.…`), `chat.rs:966/976/982/1065`, `runner.rs:532`, `tests/router.rs:537/542/547/601/644`.
  - **Hai giả của Bean đều sai:** (1) "graph cũ `d3f385d`" — `built_at_commit: 4394fbf` khớp HEAD lúc build, commit đó không tồn tại; stale cũng không liên quan vì caller có trước lúc build; (2) "extraction bỏ method-call" — đúng hướng nhưng là **thiết kế có tài liệu** của graphify, không phải lỗi cấu hình.
  - **Kết luận phân công tool:** pharos LSP = "ai gọi X" (type-accurate — đã xác nhận 10 caller ở 5 file); graphify = god nodes / communities / ảnh hưởng cấp file / cấu trúc tổng quan. Graphify không dùng để trả lời "ai gọi method Rust". Ghi chú trong `bean.toml` đã sửa lại cho đúng (file gitignored nên không nằm trong commit).

## 3. Năng lực đã triển khai

### Lõi agent

- Một binary Rust với CLI, Web server và Telegram trong cùng tiến trình.
- `Router` sở hữu run; mất WebSocket không huỷ run.
- Hàng đời theo session, cancel tường minh, confirm có timeout.
- Lỗi tool trở thành tool result thay vì làm hỏng loop.
- Giới hạn bước, ngân sách token/ngày, chống lặp tool, audit JSONL.
- Kế hoạch có cấu trúc: tool `update_plan` (Safe) — model gửi snapshot toàn bộ danh sách bước, UI web hiện thẻ tiến độ lúc đang chạy; plan sống theo run, khôi phục qua `Sync` (lộ trình mục 5b, D25, 2026-11-10).
- Checkpoint/rollback workspace: chụp snapshot vào `data.dir/checkpoints/` trước tool ghi đầu tiên của lượt (run thuần đọc không tốn chi phí); tool `rollback_workspace` (Confirm, kèm danh sách thay đổi thật trong prompt xác nhận) hoàn tác mọi thay đổi của lượt hiện tại; capture fail ⇒ từ chối tool ghi (lộ trình mục 5c, D26, 2026-11-11).
- Tự vá run bị ngắt giữa chừng (`a3e0518`, 2026-11-28): lúc boot, quét đuôi mỗi phiên — mọi `assistant(tool_calls)` thiếu tool result (crash/restart giữa lượt) được chèn result tổng hợp `[bị ngắt giữa chừng…]` với `is_error = true` (cùng ngữ nghĩa rule "huỷ vẫn ghi result"), lần gọi API kế tiếp không còn lỗi 400 (mục 22.1). Chỉ sửa đuôi — crash chỉ cắt được phần cuối. 4 test + wire vào `serve` ngay sau mở store.
- Hiển thị diff khi duyệt ghi file: `write_file`/`edit_file` kèm diff thật đo tại thời điểm hỏi trong prompt xác nhận (web tô màu +/−), thay preview `content=<toàn bộ>`; `edit_file` cảnh báo trước khi `old` không khớp duy nhất (D27, 2026-11-11). **Đã kiểm chứng tay qua web với model thật**: thẻ hiển thị đúng `ghi đè (9 dòng → 9 dòng)`, diff 2 thay đổi (ngày + ghi chú), context hai phía nguyên vẹn.
- Hooks pre/post tool use (`[[hooks]]`, 2026-11-29): lệnh do người dùng viết trong `bean.toml`, chạy trên host trước/sau mỗi tool call — tin cậy ngang cấu hình nên tự chạy không confirm, cwd = workspace root của project. Pre-hook thoát mã 2 ⇒ chặn tool (stderr thành lý do cho model, audit chính của tool `deny`/`decided_by=hook`, không hỏi confirm vô ích vì đặt TRƯỚC `decide()`); mã khác 0/spawn lỗi/timeout ⇒ chỉ cảnh báo (fail-open). Post-hook: stdout nối vào tool result với nhãn `[hook]` (cắt 2.000 ký tự UTF-8, trước phần `[Gợi ý]` chống lặp). Dữ liệu call truyền qua **stdin JSON, không argv** (chống injection); matcher là regex tên tool, lỗi biên dịch bị bỏ qua kèm warn (fail-open kiểu skills loader); timeout mặc định 10s trần 60s (validate chặn); `kill_on_drop` tránh tiến trình mồ côi; đổi cấu hình cần restart (array-of-tables không nằm trong SETTINGS, giống `[[mcp_servers]]`). Audit: entry riêng mỗi lần chạy hook (`hook_pre`/`hook_post`, `decided_by = "hook:<matcher>"`). 10 test unit + 4 test vòng lặp (chặn/đếm confirm=0, post nối stdout, matcher không khớp, gợi ý sau 2 lần bị chặn) + 3 test config.
- Sub-agent song song (S3, 2026-11-30): tool `spawn_agent` (Safe, bọc untrusted) cho Manager giao việc agent con theo role `[[roles]]` — agent con có **session riêng** (channel `subagent`, user `subagent:<role>`), context riêng, quyền resolve qua `Config::permissions_for_role` (một điểm trong bean-types), ngân sách theo role (M21.7). Trait `SubagentRunner` ở bean-tools (DIP — tool không phụ thuộc bean-core); dispatcher bean-core dựng **per-run** trong Router, truyền qua `RunTurnArgs.subagents` → `ToolCtx.subagents`; run con nhận `None` ⇒ cấm spawn lồng v1. Báo cáo chuẩn hoá `{status, summary, risks, session_id}` bọc untrusted; role không tồn tại ⇒ báo cáo `error` (fail-closed, không vỡ vòng lặp); confirm của agent con forward lên parent với tiền tố `[subagent <role>]` (background auto-deny giữ nguyên); huỷ Manager kéo huỷ agent con qua `child_token()`; timeout `spawn_agent` = 20× `tool_timeout_seconds` (vòng LLM nhiều bước không gói nổi trong trần tool thường). 3 test Router-level (spawn xong + session tồn tại, role sai không vỡ vòng, spawn lồng bị chặn) + 2 test unit cắt title. **Đã chạy thật với model (2026-11-30, session 47 — duyệt qua web, file tạo thành công; confirm ghi đúng `role=developer` vào `confirm_log`).**
- Persist quyết định duyệt vào DB (`f149919`, 2026-11-30): bảng `confirm_log` (migration v11) ghi mọi confirm khi resolve — session/run/confirm id, tool, risk, prompt, outcome (allowed/denied/expired), decided_by, **role thực thi** (admin cho run thường, role của agent con cho run sub-agent), thời điểm hỏi và giải quyết; kiểm chứng thật trên session 47 (`role=developer, decided_by=web:admin, outcome=allowed`).

### Provider và tool

- Anthropic Messages API.
- OpenAI-compatible, hỗ trợ Ollama/vLLM khi có `base_url`.
- Streaming SSE cho cả hai provider.
- Failover provider: `[llm].fallback_profiles` — provider chính lỗi 429/5xx/mạng hoặc 401/403 sau khi hết retry thì thử lần lượt profile dự phòng (lộ trình mục 4, 2026-11-10).
- Model phụ `[llm].small_model` cho tác vụ rẻ (compaction, reflection); prompt caching `[llm].prompt_cache` cho Anthropic.
- Tool song song: các tool `Safe` liên tiếp trong cùng lượt model chạy đồng thời (trần 4, semaphore); `Confirm`/`Dangerous` luôn tuần tự; kill-switch `[agent].parallel_safe_tools`. Context chuẩn hoá thứ tự tool result theo `tool_use` (lộ trình mục 5a, D24, 2026-11-10).
- Shell chạy nền (`1d1bb9f`, 2026-11-28): `run_shell_bg` khởi động lệnh dài và trả job id ngay (không chặn lượt), `shell_bg_output` đọc stdout/stderr theo nhu cầu (buffer trần 256 KB/stream giữ **đuôi** 8K chars an toàn UTF-8, ghi chú số ký tự đã bỏ đầu), `shell_bg_kill` huỷ job — docker mode kill cả container vì kill CLI child không dừng được container. Cùng group `"shell"` + cùng risk policy với `run_shell` (docker `Safe` khi `network=false`, host whitelist Q8 tính lại mỗi call); trần 16 job chạy / 64 lịch sử / 1 giờ tuổi. Đã kiểm chứng tay qua web với model thật (sleep 20 && echo → output 2 lần → kill báo job đã kết thúc).
- File tools, glob, grep, shell sandbox, web fetch/search, memory, skills, scheduler.
- MCP client stdio.

### Bộ nhớ và skills

- PostgreSQL (sqlx) + full-text search, lịch sử bền vững. Store duy nhất từ M33 (D30); hybrid pgvector khi bật `[embedding]` (M34).
- Context budget và compaction không cắt sai cặp tool.
- Truy xuất: `memory_search` loại message của lượt đang chạy khỏi kết quả (K5); context builder đọc lịch sử **theo trang** từ mới nhất lùi về cũ, dừng khi đủ ngân sách — không đọc toàn bộ mỗi bước (K2) (lộ trình mục 6, 2026-11-11).
- `MEMORY.md`, `USER.md`, memory entries.
- Skills từ project/user directory; skill draft chỉ kích hoạt sau duyệt; reflection lưu candidate ở trạng thái chờ, chỉ thành draft khi lượt kế tiếp của cùng phiên không phản hồi tiêu cực (K16, D28, 2026-11-13).

### Web UI

- Login, chat, tool/confirm cards, Stop.
- Quản lý session, memory files, memories, skills, tasks, audit, status.
- WebSocket reconnect với `Sync`.
- Streaming token hiện dần.
- Gửi ảnh từ chat (`da9da0e`, 2026-11-29): paste/attach ảnh kèm tin nhắn web — client downscale canvas cạnh dài 1568px/JPEG q85, MIME lạ (gif/heic…) tự convert JPEG, PNG/JPEG/WebP nhỏ ≤ 200 KB giữ nguyên byte; `ClientMsg::Start` thêm `image?: ImageDto` với trần WS 3 lớp (text 64 KB / base64 6 MB / frame 8 MB); server **không tin client**: tự giải mã base64, tự tính SHA-256 cho audit, tự chặn MIME lạ. Wire 2 provider: Anthropic gộp `[image, text]` trong một message user (ảnh trước text), OpenAI-compat mảng part data-URI không tách hai message. Ảnh không kèm chữ vẫn gửi được; lịch sử render ảnh qua REST (`data:` URI đúng CSP mục 12.3). Đã triển khai instabox (2026-11-29).
- Chỉ báo context còn lại (2026-11-29): `GET /api/sessions/{id}/context` trả `{used_tokens, budget_tokens}` — server tự ước lượng bằng **cùng công thức** vòng lặp agent (`chars/4` + định phí ảnh phẳng, qua `bean_core::context::estimate_usage`), ngân sách theo role (M21.7). UI một dòng cạnh gợi ý phím tắt dưới ô soạn: ≥50% mờ, 20–49% cam, <20% đỏ; chỉ refresh sau `Final`/`Notification` nên giữa run không nhấp nháy.
- Markdown render an toàn; không raw HTML và không remote image.

### Vận hành

- Structured JSON logs, secret redaction.
- Graceful shutdown.
- systemd unit và Dockerfile nhiều tầng.
- Make targets: `check`, `audit`, `build`, `build-headless`, `e2e`, `smoke-scheduler`.

## 4. Bằng chứng kiểm thử

| Hạng mục | Kết quả gần nhất | Ghi chú |
|---|---|---|
| `make check` | ✅ Pass | `cargo fmt`, `clippy -D warnings`, toàn bộ test Rust, type export, Biome, `tsc`, Vitest và web production build |
| Test Rust | ✅ 319 test pass | 43 test binary trong lần `cargo test --workspace` gần nhất; type export chạy riêng 42 test binding |
| Test web | ✅ 31 test pass | 12 test file: chat store/WS, confirm card, safe markdown, các trang quản lý, i18n và auth redirect |
| `make audit` | ✅ Pass | RustSec scan `Cargo.lock` và `pnpm audit --prod`; không có vulnerability được báo |
| `make e2e` | ✅ Pass | Binary `serve --fake-llm`: login → chat → confirm → Stop → reconnect `Sync`; thêm test Telegram allowlist |
| `make smoke-scheduler` | ✅ Pass | Một giờ ảo với fast tick |
| `make build` | ✅ Pass | Web build + Rust release có UI nhúng |
| `make build-headless` | ✅ Pass | Release không UI, không cần Node |
| Playwright | ✅ Pass | `make e2e-ui` (2026-11-17): Chrome thật — login → chat → duyệt write_file → final; viewport mobile không tràn ngang. Tuỳ chọn M16 đã đóng |
| CI | ✅ Xanh 4/4 trên `59efd92` (2026-11-09) | `ci.yml`: check-rust / check-web / eval baseline (fake) / audit. Đã xử lý hai sự cố trong ngày: (1) `cargo audit` báo 4 advisory mới (rmcp 3.4.1 ×3 + libsqlite3-sys) → nâng `rmcp 3.9.0` + `rusqlite 0.41.1` (commit `fix(deps)` `59efd92`); (2) một run fail job check-rust vì test flaky chưa xác định được (pass ở run kế tiếp — xem known-issues mục 4). Flake flaky lặp lại lần 2 trên `d4d72f7` (2026-11-10, local xanh): `ci.yml` giờ in dòng test fail ra **annotations** để lần kế chẩn đoán được mà không cần đăng nhập đọc log. Sự cố thứ ba (2026-11-14): 3 advisory RUSTSEC mới từ quinn (RUSTSEC-2026-0523/0524/0538) → khoá `quinn-proto 0.11.19` + `quinn-udp 0.5.16` (commit `fix(deps)` `59e1943`), CI xanh lại 4/4 |
| Eval provider thật (K12/K17) | ✅ Đã chạy opt-in với model thật | `bean eval run --tasks evals/tasks-real --provider real` (key từ env, không vào CI): K12 compaction pass (OpenRouter nemotron, ~3,5K/0,7K token); K17 reflection pass (GLM-5.3-flash: 6 tool call → JSON đúng schema → draft tạo được). Model free flaky đã ghi lại trong K17 |
| Bộ eval đa bước (mục 2 lộ trình) | ✅ Pass | Thêm 3 task fake đa bước vào `evals/tasks/` (tự thành cổng CI "eval baseline"): `fake_multistep_bugfix_config` (glob → sửa đúng một file, file kế bên phải nguyên vẹn — đo chính xác khi sửa), `fake_multistep_find_info` (grep + read → trả lời, cấm `write_file` — đo truy xuất), `fake_multistep_tool_error_recovery` (đọc nhầm tên file → lỗi → tự sửa cách làm — đo hành vi mục 6 AGENTS). Mới: lệnh `bean eval trajectory evals/out/trajectory/<id>.json` in lại diễn biến một run (tool start/end kèm trạng thái, confirm kèm risk, final/error) để debug vì sao model chọn sai tool |
| K15 Telegram thật | ✅ Smoke tay trên bot thật | Chat end-to-end, confirm inline keyboard (audit `decided_by: telegram:8845250886`), Dangerous không nút phiên, `/stop`, reconnect 2 lần, đồng thời web — chi tiết `docs/known-issues.md` K15 |
| Failover + model phụ + prompt cache | ✅ Đã kiểm chứng với model thật | Task eval `real_failover_dead_primary` (opt-in, key từ env): primary chết chắc (cổng 9) — 3 lần retry ~9s → log "chuyển sang provider dự phòng" → fallback NVIDIA GLM-5.3-flash trả lời bằng model riêng của profile nó → run kết thúc `final` (1599/52 token). Bug thật bắt được trong lần chạy đầu: fallback nhận model override của primary (`dead-model`) → 404; đã sửa — override chỉ áp cho primary, fallback luôn chạy model riêng (test `fallback_ignores_model_override`). Máy đang chạy đã bật `fallback_profiles = ["open-router"]`, restart `beanctl` sạch, banner CLI `provider: failover`. **Kiểm chứng thêm 2026-11-14 trên Telegram thật (instance serve đang chạy):** set `NVIDIA_KEY` sai qua `secrets.env` → restart → nhắn "test failover" từ Telegram → NVIDIA trả `HTTP 403 Authorization failed` (4xx không retry) → log `"provider lỗi tạm thời (streaming + model override) — chuyển sang provider dự phòng"` → open-router trả lời bình thường qua Telegram, người dùng không thấy lỗi; khôi phục key gốc + restart xong. Kết quả tương tự kịch bản eval nhưng trên dây thật qua kênh Telegram |
| 7 unit test `FailoverProvider` + wire cache Anthropic | ✅ Pass | 503/401 failover, Decode không failover, hết đường trả lỗi cuối, stream trước delta đầu, fallback bỏ qua model override; `system` có `cache_control: ephemeral` khi bật, string khi tắt; reflection dùng `small_model` (test ghi lại model) |
| Tool song song (mục 5a lộ trình) | ✅ Pass | 171 test bean-core: đo `max_active` chứng minh 2 Safe chạy đồng thời; kill-switch chạy tuần lại; batch trộn Safe+Confirm chỉ hỏi 1 xác nhận; 4 test phân nhóm (`partition_tool_calls`); 3 test chuẩn hoá thứ tự; test cancel giữ cặp theo ngữ nghĩa mới. Bug thật bắt được: huỷ bị đếm như lỗi tool → gợi ý "thất bại 2 lần" gắn sai vào result huỷ (D24.5, đã sửa) |
| Kế hoạch có cấu trúc (mục 5b lộ trình) | ✅ Pass | `bean-tools` 40 test (5 plan: schema+ràng buộc → None, trần 200 ký tự theo char, tóm tắt đúng); `agent_loop` 21 test (2 mới: plan hợp lệ phát `on_plan` + giữ cặp tool_use/tool_result; args sai không phát). Bug thật bắt được: `parse_plan_steps` bản đầu chỉ kiểm schema, `steps: []` lọt qua được phát ra UI — gộp `validate_steps` dùng chung cho loop và tool (D25.2). Web 233 test (chat store plan: ghi đè/final xoá, dedupe, `applySync` khôi phục; PlanCard) |
| Checkpoint/rollback workspace (mục 5c lộ trình) | ✅ Pass | `bean-security` 5 test (chụp/restore/trần/prune + proptest cây ngẫu nhiên); `bean-core` 4 test `checkpoint_flow` (rollback về trước khi ghi; chưa có gì thay đổi; checkpoint tắt ⇒ tool ghi vẫn chạy; scheduler từ chối); E2E binary thật `rollback_restores_workspace_in_real_binary` (duyệt 2 confirm, file sinh sau checkpoint bị xoá, snapshot ngoài jail, result qua REST đúng). Chi tiết D26.1–D26.9. **Đã kiểm chứng tay với model thật (2026-11-16, kênh web)**: theo prompt hướng dẫn, model tự gọi `rollback_workspace` — audit: `write_file thu-nghiem.txt` (allow `web:admin`) → 49s sau `rollback_workspace` ok (checkpoint 20261116-010611 khôi phục 25 file, xoá 1 file sinh sau checkpoint) → model tự `glob` xác nhận file biến mất. Lần thử đầu 00:46 còn chứng minh confirm-timeout hoạt động đúng (deny `timeout` khi không duyệt kịp). Lưu ý vận hành: lần test trước (2026-11-15, Telegram) model KHÔNG gọi tool mà "tự xoá tay" bằng `write_file` — nội dung prompt phải chỉ đích danh tool; xem K34/K35 về hai lỗi ops phát hiện trong quá trình xác minh |
| Truy xuất bộ nhớ K5 + K2 (mục 6 lộ trình) | ✅ Pass | K5: `memory_search_bo_message_cua_luot_dang_chay` (sqlite) — message của lượt đang chạy bị loại, lịch sử lượt trước + session khác vẫn thấy, gọi ngoài lượt vẫn thấy đủ. K2: `build_windowed_history_equals_full_history_trim` (250 message, nhóm tool đúng biên trang 200 — windowed ≡ full-trim) + `build_with_large_budget_returns_whole_history_with_tool_group_intact` (nhóm tool vắt biên trang giữ nguyên thứ tự chuẩn hoá) |
| Diff duyệt hành động (D27) | ✅ Pass | `bean-tools` 9 test `diff.rs` (context thật + số dòng chuẩn, trần 50 dòng + note, fallback file quá lớn không treo, tiếng Việt + emoji, chỉ khác newline) + 9 test `confirm_details` (fake `WorkspaceFs`: tạo mới/ghi đè/nhị phân/lỗi I/O/thiếu args/old không duy nhất/wire qua tool thật) + `bean-core` 2 integration test (prompt chứa `+dòng mới`, không còn `content=`; cảnh báo old xuất hiện 2 lần) + web 3 test `ConfirmCard` (màu +/−/header, mô tả trước diff không tô, không diff không sinh span). Bug thật bắt được: bản đầu LCS chạy trên đoạn giữa sau trim ⇒ hunk mất context hai phía — giữ prefix/suffix dạng `Equal` trong dãy op |
| Reflection trì hoãn K16 (D28) | ✅ Pass | `bean-skills` 10 test (candidate FIFO theo phiên, sống qua reload, validate rẻ + thăng hạng, hồi quy không ghi file khi state rỗng — bug thật: `make check` ghi bẩn `crates/bean/skills/`); `bean-core` learning 12/12 (complaint bỏ vĩnh viễn + audit, sống qua rebuild Router, slash command không promote, luồng 2 lượt promote sau phản hồi trung tính); eval fake/real thêm `followup_prompt`; E2E mở rộng (run 1 không Notification, run 2 Notification trước Final) |
| Reflection retry + stop reason (K17 follow-up) | ✅ Pass | `bean-core` learning 15/15 — 3 test mới với provider đếm lượt: retry parse lỗi thành công (4 lần gọi: 2 vòng chính + 2 reflection, candidate → draft sau lượt trung tính); retry cạn đúng một lần (không có lần gọi thứ 5, không candidate/notification); `BudgetExceeded` chặn retry (3 lần gọi — usage 3M vượt ngân sách 2M ngay trong `drive_reflection`, không phải `InvalidResponse` nên không retry). Unit test `parse_error_includes_stop_reason_for_diagnosis` (JSON cắt + MaxTokens → lỗi kèm `max_tokens` + nguyên văn; text thường + EndTurn → `end_turn`). Root cause truncation thật đã chẩn đoán: GLM reasoning tràn `max_tokens=4096` (proxy log: gọi thẳng provider `finish=stop`, qua Bean `finish_reason=length`). CI 4/4 tại `174245a` |
| Scheduler thật (M13) | ✅ Đã kiểm chứng trên instance đang chạy (2026-11-14) | Task #2 tạo qua Telegram (cron `20 16 14 11 *`, prompt tự dặn agent gọi `list_tasks` + `cancel_task` sau khi gửi; `allowed_tools=["list_tasks","cancel_task"]` nên run scheduler không bị chặn xác nhận). Scheduler kích hoạt đúng 16:20 ICT, agent chạy prompt và gửi "Chào từ scheduler — M13 kiểm chứng thành công" qua Telegram (`Router::notify`), sau đó tự huỷ task đúng hướng dẫn. Bằng chứng: messages seq 53–60 trong session telegram (seq 53: "Đã tạo task #2; lần chạy kế tiếp: 2026-11-14T09:20:00.000000Z"; seq 55: prompt của run scheduler; seq 59: "Đã huỷ task #2"). Task gắn kênh telegram nên thông báo đi Telegram — hiển thị Notification trên web UI chưa test riêng |
| Persist confirm + role attribution (`f149919`) | ✅ Pass + kiểm chứng thật | Migration v11 `confirm_log` (12 cột); test mới `subagent.rs` — `subagent_confirm_is_attributed_to_child_role` + `subagent_running_shows_working_on_hub` (5/5); thật trên instance đang chạy (2026-11-30): spawn agent con role `developer` qua web → duyệt → dòng confirm_log `write_file / developer / allowed / decided_by=web:admin`, file sản phẩm có trong workspace, Manager xác minh |
| MCP server bên thứ ba (M14) | ✅ Đã kết nối + đăng ký + gọi tool thật end-to-end trên instance đang chạy (2026-11-14) | Server `@modelcontextprotocol/server-everything` (npm v2.3.0) khai báo trong `bean.toml` thay server `example` hỏng, `trust=false`; log khởi động: `Service initialized as client` (protocol 2025-11-25, "Everything Reference Server") + `đã đăng ký MCP tools, server: everything, tool_count: 13` — tool tên `mcp__everything__*`, mỗi lần gọi là thẻ Confirm. Pitfall vận hành: `npx`/`node` ở `~/.local/bin` không có trong PATH của tiến trình Bean — `command` phải là đường dẫn tuyệt đối và set `env.PATH` tường minh (npx là script shebang cần `node` cho tiến trình con). **Gọi tool thật qua Telegram:** nhắn yêu cầu echo → thẻ Confirm inline → duyệt (`decided_by: telegram:8845250886`) → result `Echo: Xin chào MCP — kiểm tra thành công` bọc `<untrusted_content>` (messages seq 61–64, audit `ok: true`) |

### Ghi chú về warning dependency

`make check`/`cargo test` có warning future-incompatibility:

```text
proc-macro-error2 v2.0.1
```

Dependency chain: `teloxide 0.17.0` → `aquamarine 0.6.0` → `proc-macro-error2 2.0.1`. Đây là proc-macro build-time warning `E0365`, không phải lỗ hổng runtime; đã ghi tại K21. `make audit` vẫn xanh với ngoại lệ unmaintained `RUSTSEC-2026-0173` của `aquamarine` được khai báo tường minh trong Makefile.

## 5. Trạng thái local trên máy hiện tại

- **Soak 24h ĐÃ GIÁN ĐOẠN có chủ ý (2026-11-14 ~12:08 ICT)** sau **15 giờ 38 phút** để test
  failover trên Telegram thật (bảng mục 4) — instance pid `174054`, commit `dce00dd`,
  bắt đầu 2026-11-13 11:07 ICT. Log giai đoạn này còn lưu tại
  `/tmp/bean-soak-log-15h38p.txt` (59 dòng): không crash, không restart bất ngờ, chỉ
  WARN đã biết (TAVILY key, provider 503/timeout tạm thời — retry 3 lần rồi tiếp tục,
  Telegram polling lỗi mạng thoáng qua). K16/K17 hoạt động đúng qua nhiều phiên
  (session 28: candidate → thăng hạng, cooldown bỏ qua đúng hạn).
  Cần chạy lại 24h đầy đủ trước khi tuyên bố production-ready (mục 6.2.5).

- Soak trước (pid `119218`, commit `f5cbb25`, mang K16) đã reset có chủ ý và dừng êm qua SIGTERM;
  soak trước nữa (pid `37541`, bắt đầu 2026-11-12 17:42 ICT) dừng êm sau ~10,5 giờ.

- Có binary release tại `target/release/bean`.
- Đã tạo `~/.bean/auth.toml` với quyền `0600`.
- ~~**Chưa có `bean.toml`**~~ — **cập nhật 2026-11-02:** đã có, kèm RBAC (`[agent.user_roles]` +
  4 role). Provider đang dùng là OpenRouter qua `openai_compat`; key qua UI/env. Hai file trạng
  thái runtime `llm-state.json`/`voice-state.json` **thắng** `bean.toml` lúc khởi động.
- `auth.toml` đã có, nên bước xác thực Web đã sẵn sàng.
- Để chạy fake/demo không cần key:

```bash
./target/release/bean serve --fake-llm tests/e2e/demo_hello.json
```

- Để chạy thật:

```bash
export ANTHROPIC_API_KEY='...'
./target/release/bean serve
```

- Để tránh phụ thuộc key mặc định và cấu hình đầy đủ, nên copy file mẫu trước:

```bash
cp bean.example.toml bean.toml
```

## 6. Các phần chưa hoàn thành

### 6.1. Chưa triển khai

1. **Kênh chat thứ ba (M18 Discord).** — **ĐÃ LOẠI BỎ, không phải việc tồn đọng.**
   Chủ dự án quyết bỏ 2026-09-26. Telegram + web là bộ kênh cuối cùng; xem `Plan.md` mục 5.0.

2. **CI tự động.** — **ĐÃ XONG (2026-11-09).**
   - `.github/workflows/ci.yml` (check-rust, check-web, eval baseline fake, audit — trigger push/PR) chạy xanh toàn bộ trên GitHub Actions từ lần chạy đầu; `release.yml` từ M30 cũng xanh khi push tag.
   - `make check`, `make audit`, `make e2e` ngoài CI vẫn là cổng local của mỗi milestone.

3. ~~**Playwright/browser E2E.**~~ **Đã xong (2026-11-17):** `make e2e-ui` — Playwright chạy Chrome thật qua binary serve `--fake-llm`: login → chat → duyệt `write_file` qua thẻ diff → final; thêm kiểm tra viewport mobile không tràn ngang. UI vẫn có bộ Vitest/Testing Library/MSW như trước.

4. **Triển khai production thực tế.**
   - ~~`systemd` unit chưa được cài trên host thật~~ **Đã migrate sang systemd user service (2026-11-17).** `deploy/systemd/bean-user.service` cài vào `~/.config/systemd/user/bean.service` + `loginctl enable-linger`; `scripts/beanctl start|stop|restart|status` tự delegate sang `systemctl --user` khi unit đã cài (một bộ quản lý vòng đời duy nhất — hết nguy cơ double-instance K27), `beanctl run` làm `ExecStart`. Diễn tập thật trên máy đang chạy: dừng instance manual (uptime 2 ngày) → `systemctl --user start` → login 200, journal có log JSON, `beanctl status` báo `Unit systemd: enabled / active`, đúng 1 tiến trình; chu kỳ `beanctl stop`/`restart` delegate đều đúng. Bean tự thoát êm sau SIGTERM trong <1s (đo lại 2 lần, gồm instance thật uptime 3 giờ) — dấu hiệu "không phản hồi SIGTERM 15s" lúc migrate là báo động giả của chính `beanctl` (vòng chờ `pgrep -f` khớp cmdline shell gọi lệnh; đã vá cùng ngày, xem K27). Unit cố ý không hardening sâu cho bản user (chrome MCP cần X11/`~/.cache`, npx cần `~/.npm`, sandbox cần docker.sock — tradeoff ghi trong comment unit); bản server `bean.service` giữ hardening đầy đủ, **chưa cài**. Cùng ngày unit đổi `Restart=always` + `StartLimit` 5 lần/5 phút (ở [Unit] — đặt nhầm [Service] bị systemd bỏ qua im lặng, đã dính thật): SIGTERM ngoài systemd làm Bean exit 0 sạch nên on-failure không restart lại, máy mất agent tới khi start tay; đã kiểm chứng 2 chiều — SIGTERM ngoài systemd tự hồi sinh sau 5s (`restart counter is at 1`), `beanctl stop` tường minh vẫn dừng hẳn.
   - Chưa có bằng chứng image production đã build/push/deploy.
   - ~~Chưa có quy trình backup/restore được kiểm thử trên môi trường thật.~~ **Đã xong (2026-11-17):** thêm lệnh `bean backup [dest] [--no-secrets]` (SQLite backup API — chụp nhất quán khi instance đang chạy, giữ quyền 0600, có test: DB nhất quán/`--no-secrets`/báo lỗi data.dir thiếu); diễn tập thật: `bean backup` trên `~/.bean` đang serve → giải nén vào `/tmp` → boot instance thứ hai port riêng từ bản restore → login 200 + đủ 29 session thật. Quy trình ghi ở README "Backup và phục hồi". Playwright E2E UI (Chrome thật) cũng đã thêm cùng ngày: `make e2e-ui` (login → chat → duyệt write_file → final; viewport mobile không tràn ngang).

### 6.2. Đã có code nhưng chưa kiểm chứng thực tế

1. **Provider thật (K12/K17).** — **compaction và reflection đã kiểm chứng với model thật (2026-11-09)** qua khung eval opt-in `evals/tasks-real/`:
   - K12: `real_compaction_long_history` (OpenRouter, nemotron free) — hội thoại đủ dài kích hoạt compaction, summary lưu, run sạch; số đo tại `evals/out/metrics.jsonl`.
   - K17: `real_reflection_skill_draft` (GLM-5.3-flash) — 6 tool call thật, reflection JSON đúng schema, draft được tạo và pass assert; model free flaky (chi tiết trong `docs/known-issues.md` K17). Đã có phương án giảm flaky: `[llm].fallback_profiles` (2026-11-10) — khai báo profile dự phòng để run tự chuyển khi model free trả 503/401.
   - **Streaming thật (M17) đã kiểm chứng 2026-11-21** với NVIDIA (`z-ai/glm-5.3-flash` qua `openai_compat`): 2 test `#[ignore]` mới — `bean-llm/tests/real_streaming.rs` (SSE thật: 3 text delta + `stream_options.include_usage` trả usage 44+131 + `finish_reason` đúng; tool call stream ghép `arguments_delta` thành JSON hợp lệ) và `bean/tests/m17_streaming_real.rs` (E2E binary serve + WS: 3 `text_delta` tới WebSocket trước `Final`, SIGTERM tắt êm). Chạy tay opt-in, không chạy trong `make check`.
   - Còn lại: biến thể Anthropic/Ollama — chưa có key/cài đặt tương ứng. Prompt caching Anthropic (2026-11-10) chỉ verify bằng wire test vì cùng lý do.
   - **Chạy lại toàn bộ 2026-12-05: 3/3 task thật pass** (K12 + K17 + failover) với NVIDIA GLM-5.3-flash qua `openai_compat`, key đọc từ `~/.bean/secrets.env` lúc chạy — lần đầu chứng minh cả ba task thật cùng pass trong một lượt, số đo ghi đè tại `evals/out/metrics.jsonl`.

2. **Telegram bot thật (K15).** — **ĐÃ ĐÓNG (2026-11-10): smoke test tay trên bot thật pass trọn checklist tương tác.**
   - Chat thường end-to-end (session 19: "chào bean" → trả lời 4s); tool `Confirm`/`Dangerous` duyệt qua inline keyboard, audit ghi đúng actor `telegram:8845250886`; `/stop` huỷ run giữa chừng sạch; reconnect qua 2 lần restart; web + Telegram một instance.
   - Còn lại thuộc soak 24h (mục 5) — không phải K15. Callback người lạ chỉ unit test (cần tài khoản thứ hai để smoke tay).

3. **Scheduler thật (M13).** — **ĐÃ ĐÓNG (2026-11-14): task cron thật kích hoạt đúng giờ và gửi tin qua Telegram.**
   - Task #2 tạo qua Telegram (cron `20 16 14 11 *`): scheduler kích hoạt đúng 16:20 ICT, agent chạy prompt đã lưu và gửi "Chào từ scheduler — M13 kiểm chứng thành công" qua Telegram (`Router::notify`), sau đó tự huỷ task theo hướng dẫn trong prompt (`allowed_tools=["list_tasks","cancel_task"]` nên run scheduler không bị chặn xác nhận).
   - Bằng chứng: messages seq 53–60 trong session telegram (seq 53: "Đã tạo task #2; lần chạy kế tiếp: 2026-11-14T09:20:00.000000Z"; seq 55: prompt của run scheduler; seq 59: "Đã huỷ task #2").
   - Còn lại: hiển thị `Notification` trên web UI chưa test riêng — task test gắn kênh telegram nên thông báo đi Telegram.

4. **MCP bên thứ ba (M14).** — **ĐÃ ĐÓNG (2026-11-14): MCP stdio server bên ngoài kết nối + đăng ký tool thành công trên instance đang chạy.**
   - Server `@modelcontextprotocol/server-everything` (npm v2.3.0) khai báo trong `bean.toml` với `trust=false`; log khởi động xác nhận `Service initialized as client` (protocol 2025-11-25) + `đã đăng ký MCP tools, server: everything, tool_count: 13` — tool tên `mcp__everything__*`, mỗi lần gọi là thẻ Confirm.
   - Pitfall vận hành: `npx`/`node` cài ở `~/.local/bin` không có trong PATH của tiến trình Bean — `command` phải là đường dẫn tuyệt đối và set `env.PATH` tường minh trong config MCP (npx là script shebang cần `node` cho tiến trình con).
   - **Đã test gọi tool thật end-to-end qua Telegram (2026-11-14):** tool `mcp__everything__echo` — thẻ Confirm inline → duyệt (audit `decision: allow`, actor đúng) → result bọc `<untrusted_content>` đúng format → assistant báo kết quả. Checklist trust/reconnect theo từng server bổ sung khi dùng thêm server thật khác.

5. **Soak test 24 giờ (M16).**
   - Lần gần nhất dừng có chủ ý sau **15 giờ 38 phút** (2026-11-14 ~12:08 ICT) để test
     failover Telegram thật — log còn tại `/tmp/bean-soak-log-15h38p.txt`, sạch
     (chi tiết mục 5).
   - Chưa có báo cáo chạy đầy đủ 24 giờ — cần chạy lại trước khi tuyên bố
     production-ready hoặc đánh giá rò rỉ memory/connection/task leak.

### 6.3. Backlog kỹ thuật từ `docs/known-issues.md`

| Nhóm | Mục | Mức | Tóm tắt |
|---|---|---:|---|
| An toàn | S1 | đã đóng | `read_file`/`grep`/`glob`/`list_dir`/output `run_shell` đã bọc `<untrusted_content>` và bật `untrusted_seen`; thêm `Tool::marks_untrusted()` + test hồi quy toàn registry — xem `docs/known-issues.md` S1, `docs/decisions.md` D9.1 |
| An toàn | K1 | **đã đóng** (2026-09-27) | `sessions.summary` đã bọc `<untrusted_content>` **và** bật `untrusted_seen` khi context có summary (`TurnContext::summary_present`). Đánh đổi đã được duyệt: phiên đã compact mất "cho phép trong phiên" cho `Confirm`/`Dangerous` tới hết phiên — xem `docs/decisions.md` D9.7 |
| An toàn | S2 | **đã đóng** (2026-09-27) | Lọc trọn chuỗi ESC/OSC cho output của mọi tool `marks_untrusted()` trước khi in ở CLI; tool không untrusted giữ nguyên hành vi — xem `docs/decisions.md` D9.8 |
| An toàn | S3, S4 | thông tin | `/api/audit` chưa lọc theo người dùng (chấp nhận được khi v1 một người dùng); **S4 đã làm 2026-11-21** — màn Tác vụ cảnh báo khi `allowed_tools` chứa tool `Dangerous` (form + tô sáng trong danh sách, đối chiếu `GET /api/tools`, test 5/5) |
| An toàn | K1-followup | thấp | Cân nhắc chỉ bật cờ khi summary thực sự tổng hợp từ nội dung untrusted; **chưa làm ngay**, cần dữ liệu dùng thật |
| Độ bền DB | K2–K4 | **đã đóng** (2026-11-11/12) | `load_history_within_budget` đọc theo trang trong ngân sách; store có trần 10s; tách connection chỉ đọc — FTS nặng không còn chặn `append` |
| Store semantics | K5–K7 | **đã đóng** (2026-11-11 → 15) | `memory_search` loại message của lượt đang chạy; `clear` xoá cả `summary` ở cả hai store; K7 đóng 2026-11-15: bộ test hành vi chung hai store (`src/store/tests/`) + vá drift `list_sessions` Unicode (`bean_lower`) |
| Search | K8–K9 | **đã đóng** (2026-11-16) | K8 đóng dạng đặc ta: test characterization khoá "thứ tự giữa nguồn là quy ước" (giữ chuẩn hoá per-source); K9 vá thật: `sanitize_fts_query` tách theo dãy ký tự (`rust-lang` → `rust lang`, `C++` → `C`) + ghi rõ trong description tool |
| E2E | K11 | **đã đóng** (2026-11-12) | `memory_survives_restart_in_real_binary` trong `make e2e`: memory_save → SIGTERM → restart cùng `data.dir` → memory_search thấy ghi nhớ, phiên + DB còn nguyên |
| Provider thật | K12, K17 | **đã đóng** (2026-11-09) | Compaction + reflection đã chạy với model thật qua khung eval opt-in (`evals/tasks-real/`, key từ env); còn streaming thật (M17) và Anthropic/Ollama — thiếu key. **Chạy lại 2026-12-05: 3/3 task thật pass** (K12, K17, failover — NVIDIA GLM qua `openai_compat`, số đo tại `evals/out/metrics.jsonl`) |
| Telegram | K15 | **đã đóng** (2026-11-10) | Smoke bot thật pass: chat, confirm inline (audit đúng actor), Dangerous, `/stop`, reconnect, đồng thời web; callback người lạ unit-tested |
| Learning | K20 | **đã đóng** (2026-11-16) | Đặc ta + test characterization (`bean-core/tests/learning_scheduler.rs`): scheduler gắn session từ M13 nên draft từ run định kỳ được thăng hạng ở lượt kế tiếp của cùng phiên và notification mang actor chủ session — adapter Telegram gắn nút inline cho đúng owner, chỉ owner bấm được. K19 đã đóng 2026-11-12 (audit JSONL cho duyệt/bỏ draft); **K16 đã đóng 2026-11-13** (reflection lưu candidate trạng thái chờ, phản hồi tiêu cực bỏ vĩnh viễn — D28) |
| Learning E2E | K18 | **đã đóng** (2026-11-12) | `learning_draft_approval_roundtrip_in_real_binary` trong `make e2e`: 5 tool call → notification WS → draft qua REST → catalog chưa thấy trước duyệt → approve → audit JSONL → run 2 nạp được skill |
| Dependency | K21 | **đã đóng** (2026-10-01) | `proc-macro-error2` đã vá E0365 trong `vendor/` qua `[patch.crates-io]`; `make audit` xanh |

**Lưu ý:** K13 và K14 đã đóng 2026-11-15 sau khi xác minh code hiện tại: `/new` (cùng các slash command khác) xử lý ở Router lõi (`router/command.rs`) và `GET/PUT /api/memory/files/:name` đã có trong web + UI.

## 7. Khoảng cách so với đặc tả v1

### Đã đạt

- Một binary Rust, React chỉ là build artifact được nhúng.
- CLI, Web và Telegram dùng chung Router/store.
- Agent loop, tool registry, memory, skills, scheduler, MCP và learning loop.
- Path jail, sandbox, confirm policy, audit, untrusted content, SSRF protection.
- Auth Web, REST, WebSocket, UI quản lý và i18n.
- Streaming token M17(A).

### Chưa đạt tiêu chí “vận hành thật”

- ~~Soak test 24 giờ đầy đủ~~ — **đóng theo Q9 (2026-11-21)**: systemd `Restart=always` + linger là soak tiếp diễn; rà journal định kỳ.
- ~~Deploy production~~ — systemd user service + linger + backup/restore đã diễn tập thật (2026-11-17); tag `v0.1.2` release 5 target xanh (2026-11-18); còn lại: push image production (không cấp thiết với máy cá nhân).
- ~~Playwright/browser E2E~~ — đã xong 2026-11-17 (`make e2e-ui`).
- Biến thể provider còn lại: Anthropic thật, Ollama (thiếu key/cài đặt — chủ dự án để sau cùng). Streaming thật đã kiểm chứng 2026-11-21 (NVIDIA qua `openai_compat`, xem mục 6.2.1).


## 8. Ngoài phạm vi v1

Các nhóm sau không phải milestone đang dang dở và không nên tính là “chưa hoàn thành” nếu triển khai v1:

> **Cập nhật 2026-11-02:** voice (M27) và điều khiển trình duyệt (M26) **đã vào scope và triển
> khai** — không còn "ngoài phạm vi". Các "agent con" (M21–M24) là **role trong cùng một tiến
> trình**, không phải multi-agent song song (vẫn backlog, `Plan.md` mục 6).

- Multi-user/SaaS, ứng dụng mobile native, fine-tuning.
- Sub-agent song song (kiểu Hermes), kiến trúc B nhiều tiến trình — backlog.
- Kênh chat khác ngoài web + Telegram (WhatsApp/Signal/Discord — bộ kênh cuối đã chốt 2026-09-26).
- Chỉnh sửa hoặc tạo lại tin nhắn trong UI.
- TLS trực tiếp và các tính năng vận hành quy mô lớn.

## 9. Khuyến nghị thứ tự tiếp theo

1. **An toàn:** S1, K1, S2 đã đóng. Việc còn lại là rà S3/S4 khi chuyển multi-user và khi
   thêm cảnh báo UI cho task `Dangerous`; cân nhắc `K1-followup` nếu dùng thật thấy mỏi tay.
2. **Vận hành tối thiểu:** tạo `bean.toml`, đặt secret qua biến môi trường, chạy một smoke test provider thật và một smoke test Telegram thật.
3. **E2E bền vững:** đóng gói K11 và K18; kiểm tra restart, scheduler, learning draft và skill activation.
4. **Độ bền:** K2–K9 đã đóng toàn bộ (2026-11-11 → 16) — nhóm Search đóng 2026-11-16 (K8 đặc ta hành vi, K9 tách từ).
5. **Phát hành:** thêm CI, soak test 24 giờ, Playwright tùy chọn, cài systemd/Docker trên host thật và diễn tập backup/restore.
6. **Kênh chat:** không còn việc mở thêm kênh. M18 (Discord) đã bị loại bỏ 2026-09-26.

## 10. Tiêu chí có thể gọi là “v1 hoàn thành”

- [x] M1–M16 có mã nguồn và commit tương ứng.
- [x] `make check` xanh.
- [x] `make audit` xanh với ngoại lệ được ghi rõ.
- [x] `make e2e` và scheduler smoke xanh.
- [x] Release có UI nhúng và headless build thành công.
- [x] M17(A) streaming token hoàn thành.
- [x] Provider thật đã smoke test (OpenRouter qua `openai_compat`, 2026-11-02).
- [x] Telegram bot thật đã smoke test (K15, 2026-11-10 — chat, confirm, `/stop`, reconnect).
- [x] Scheduler thật đã kiểm chứng (2026-11-14 — task cron kích hoạt đúng giờ, gửi tin qua Telegram, tự huỷ task; UI Notification chưa test riêng).
- [x] MCP server bên thứ ba đã kiểm thử (2026-11-14 — `@modelcontextprotocol/server-everything`, 13 tool đăng ký, gọi tool thật end-to-end qua Telegram: Confirm → untrusted).
- [x] S1 đã xử lý (2026-09-26).
- [x] K1 đã xử lý (2026-09-27) — bọc `<untrusted_content>` + bật `untrusted_seen` khi có summary.
- [x] S2 đã xử lý (2026-09-27) — lọc escape terminal cho output tool untrusted ở CLI.
- [x] E2E memory và learning đầy đủ (K11, K18 — 2026-11-12).
- [x] Soak test 24 giờ — **đóng theo Q9 (2026-11-21)**: từ 2026-11-17 Bean chạy dưới systemd `Restart=always` + linger nên soak là tiếp diễn tự nhiên (uptime liên tục qua nhiều lần deploy, journal rà định kỳ); lần chạy dài nhất có chủ ý 15h38p sạch (2026-11-14).
- [x] CI và quy trình deploy/backup production (CI 4/4 từ 2026-11-09; `bean backup` + diễn tập restore thật, systemd user service + linger — 2026-11-17; tag `v0.1.2` + release workflow 5 target — 2026-11-18; push image — tuỳ chọn).

## 11. Kết luận

Bean hiện là một **bản v1 chức năng phong phú, tự kiểm thử tốt và có thể chạy demo bằng FakeProvider**. M17(A) đã hoàn thành. Rủi ro lớn nhất hiện nay không nằm ở thiếu chức năng chính, mà ở việc chưa kiểm chứng hệ thống thật: provider dài hạn, Telegram thật (K15), E2E bền vững, soak test và production deployment (K1 đã đóng 2026-09-27).

**Đợt 2026-12-17 — M41 hardening + M43 CRM:**

- **M41 hardening (D38.9, commit `42ab7de`):** báo cáo công nợ AR/AP — `compute_aging` (thuần)
  + tool `finance_aging` (Safe, finance-read, Safe không cần confirm vì chỉ đọc sổ đã duyệt) +
  REST `GET /api/finance/aging` + tab "Công nợ" trong FinancePage; task nền nhắc hạn hóa đơn
  (`finance_reminders`, `[finance.reminders]` mặc định tắt, fail-closed, dedup 1 lần/ngày/hóa
  đơn). 15 test mới (aging + reminders) xanh.
- **M43 — CRM giai đoạn 1 (D40):** crate `bean-crm` 3 tool: `crm_lookup` (Safe, crm-read —
  tra theo từ khóa, **không tool liệt kê toàn bộ danh bạ** D40.2), `crm_log_touch` (Confirm,
  crm-write — ghi lượt tiếp xúc, tự tạo liên hệ khi chưa có), `crm_archive_contact` (Confirm,
  crm-write — **chỉ đánh dấu lưu trữ, không xoá** D40.3; **không tool gửi ra ngoài** D40.4);
  store `CrmStore` (in-memory + PostgreSQL cùng đi qua `crm_rules.rs`) bảng `crm_contacts` +
  `crm_touches` + contract test chung cả hai Store; `validate_rbac()` chặn role giữ `crm-write`
  cùng dev-write/infra-* trừ wildcard (D40.1) + role `marketing` được cấp crm-read/crm-write;
  REST `rest_crm.rs`: đọc = crm-read (`q` bắt buộc — 422 khi thiếu, D40.2), archive = admin +
  step-up + audit `crm.contact.archive` (D40.3); task nền nhắc follow-up
  `crm_followup_reminders` (`[crm.reminders]` mặc định tắt, D40.6); UI `web/src/features/crm/`
  2 tab (danh bạ + tra bắt buộc có từ khóa, follow-up đến hạn khuôn tab công nợ), route `/crm`,
  i18n vi+en; skill `cham-soc-khach-hang` dặn agent 5 bất biến D40 | **Chưa dùng thật** —
  cần người dùng cho agent ghi lượt tiếp xúc đầu tiên + bật `[crm.reminders]` nếu muốn nhắc.
