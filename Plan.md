# Bean — Kế hoạch tổng hợp (thay thế mọi bản nháp trước trong phiên hôm nay)

Tài liệu này **hợp nhất và thay thế** nội dung milestone trong 4 file trước:
`va-S1-va-cap-nhat-tai-lieu.md` (giữ nguyên, không đổi — xem mục 1),
`phan-tich-da-kenh-va-ca-nhan-hoa.md`, `phan-tich-developer-va-secops.md`,
`rbac-theo-vai-tro.md`, `marketing-va-rang-buoc-ab.md`. Dùng file này làm nguồn duy nhất cho
milestone M18 trở đi; 4 file cũ chỉ còn giá trị tham khảo lý do/phân tích.

---

## 0. Tóm tắt quyết định đã chốt hôm nay

- **Kênh**: chỉ Telegram + Web (đã có). **Discord cũng đã bị loại 2026-09-26** (lý do ở mục
  5.0). **Bỏ hẳn Slack và WhatsApp.**
- **S1**: ✅ **Đã vá 2026-09-26** (bọc `<untrusted_content>` cho 5 tool đọc ngoài lõi + bật
  `untrusted_seen`; xem `docs/known-issues.md` S1, `docs/decisions.md` D9.1). File prompt gốc
  `va-S1-va-cap-nhat-tai-lieu.md` **không có trong repo** — chỉ còn giá trị lịch sử.
- **Mô hình tổng thể**: Bean là **Manager điều phối** một nhóm agent con chuyên trách, không
  phải một agent "toàn năng" ôm hết quyền. Định tuyến theo RBAC, không có quyền ngầm định.
- **Kiến trúc triển khai**: chọn phương án **A — một tiến trình, phân vai bằng role/project
  profile**, có giữ đường lui sang **B — nhiều tiến trình riêng** khi cần, bằng 3 ràng buộc kiến
  trúc bắt buộc (mục 4).
- **"Hacker mũ trắng"** đã đóng khung lại thành trợ lý SecOps/IT nội bộ **thiên phòng thủ**
  (giám sát → audit → quét trong phạm vi khai báo cứng), không phải agent tự khai thác chủ động.
- **Vai trò con người** đã xác nhận: bạn (admin), IT/an ninh mạng, bảo vệ vật lý (domain riêng,
  để sau), kế toán (chỉ xem chi phí hạ tầng).
- **Agent con** (do Bean điều phối) đã thêm: Developer, QA (tách khỏi Developer theo nguyên tắc
  four-eyes), Monitor, Security-scan, Marketing.

---

## 1. Vá S1 — không đổi so với bản đã soạn

Không lặp lại nội dung ở đây. Dùng nguyên `va-S1-va-cap-nhat-tai-lieu.md` — patch AGENTS.md/
README.md/known-issues.md/status-report.md + prompt vá S1. Bạn đã nói sẽ tự làm phần này.

---

## 2. Vai trò con người (RBAC) — bảng cuối cùng

| Vai trò | Tag được cấp | Duyệt rủi ro cao |
|---|---|---|
| Bạn (admin) | `*` (mọi tag) | Tự duyệt |
| IT/an ninh mạng | `infra-read`, `infra-scan` | Remediation (Nhóm 3) cần bạn duyệt |
| Bảo vệ vật lý | *(chưa cấp tag nào — domain riêng, thiết kế sau)* | — |
| Kế toán | `billing-read` | — (chỉ đọc) |

Người không có trong `agent.user_roles` → role mặc định **`no-access`** (không tag nào), không
phải admin. Đây là bất biến bắt buộc, không được đổi mặc định.

## 2b. Agent con do Bean điều phối — bảng cuối cùng

| Agent con | Việc | Tag | Duyệt |
|---|---|---|---|
| **Developer** | Viết code, chạy test cục bộ, mở PR | `dev-write` | Không tự merge — luôn Confirm |
| **QA** (tách riêng, không gộp Developer) | Review diff, chạy test độc lập | `dev-read`, `test-run` — **không có quyền ghi code** | Báo cáo lên Manager |
| **Monitor** | Giám sát log/CVE/uptime, read-only | `infra-read` | — |
| **Security-scan** | Quét trong `[[infra_scope]]`, audit cấu hình | `infra-scan` | Remediation luôn qua bạn (Nhóm 3) |
| **Marketing** | Nghiên cứu, soạn nháp, đăng công khai | `marketing-read`, `marketing-draft`, `marketing-publish` | `marketing-publish` **luôn Confirm, mọi lần, không session-wide** |

Nguyên tắc four-eyes: Developer không tự QA code của chính nó. Security-scan cảnh báo mức cao
bắn thẳng cho bạn song song với báo Manager, không chỉ qua Manager lọc.

---

## 3. Bean-Manager: dispatcher hẹp, không toàn năng

- Manager **không đọc dữ liệu thô** của agent con — chỉ đọc báo cáo đã chuẩn hoá dạng
  `{status, summary, risks}` (schema cố định), để injection từ dữ liệu một agent con đọc phải
  (dependency độc, trang web độc) không lan thẳng vào ngữ cảnh Manager.
- **Shared workspace mặc định untrusted** — nội dung agent khác ghi vào đó được bọc
  `<untrusted_content>` như file/web, trừ khi định dạng có cấu trúc cố định (JSON schema), không
  phải văn bản tự do.
- Ngân sách token **tách riêng theo từng agent con**, không dùng chung một `daily_token_budget` —
  tránh Developer chạy vòng lặp dài ăn hết ngân sách khiến Monitor/Security-scan không chạy được
  job định kỳ.

---

## 4. Ba ràng buộc kiến trúc A→B (áp dụng cho MỌI milestone dưới đây, không chỉ M21)

1. Giao tiếp Manager ↔ agent con qua kiểu dữ liệu tuần tự hoá được (serializable request/
   response) — không truyền tham chiếu Rust nội bộ qua lại giữa các role.
2. Mọi truy cập DB tiếp tục qua đúng một store hiện có (`PostgresStore` + pool `bean_db::init_pool`) —
   không role nào tự mở kết nối PostgreSQL riêng ngoài pool.
3. RBAC check nằm ở đúng một điểm trong Router — không rải rác trong logic từng tool/role.

Nếu một thiết kế buộc phải phá 1 trong 3 điều trên, coding agent phải dừng và hỏi trước khi làm.

---

## 5. Roadmap milestone cuối cùng, theo thứ tự

~~**M18 → M21 → M22 → M22a → M23 (chờ S1) → M24 → M25**~~ — **Cập nhật 2026-11-02:** M18 đã loại
(nhìn mục 5.0); M21, M22, M22a, M24, M25 **đã hoàn thành**; M23 code xong, **chưa bật**
(`[[infra_scope]]` rỗng, fail-closed). Sau đó repo đã đi tiếp M26 (browser CDP), M27 (QA
test-runner + voice push-to-talk), M28 (đổi tên `BeanAgent` → `bean`), M29 (secrets thống
nhất), M30 (updater), M31 (restart), M32/M33 (PostgreSQL), M34 (hybrid search), M35/M36
(streamer + livestream), M37 (sổ tài khoản MXH), M38 (role designer + quản lý role UI),
M39 (giám sát phần cứng), M40 (model chuyên trách theo role), M41 (sổ kế toán ghi sổ kép) —
trạng thái chi tiết: `docs/status-report.md` mục 2. Bảo vệ vật lý và kiến trúc B: để backlog,
không có số milestone.

### 5.0 — Kênh chat: web + Telegram là bộ cuối cùng

Chốt 2026-09-26: **không thêm kênh chat nào nữa** (Discord/Slack/WhatsApp/Signal đều loại).
Discord bị loại vì hai lý do kỹ thuật: (1) Discord không có tín hiệu API chặn hai instance dùng
chung token (Telegram trả `409` — Bean dựa vào đó để phát hiện cấu hình sai); (2) vòng đời
interaction riêng (3 giây/15 phút) lệch khỏi mô hình Confirm timeout 300 giây của Router. Thêm
kênh mới chỉ khi có nhu cầu vận hành thực tế và được duyệt riêng.

### M18 — Discord adapter — 🚫 **ĐÃ LOẠI BỎ 2026-09-26** (xem mục 5.0)

Prompt nguyên văn dưới đây giữ lại chỉ để tra cứu lý do ban đầu, **đừng thực hiện**:

```
Thêm Discord làm channel adapter mới, đi qua Router hiện có — KHÔNG tạo luồng xử lý riêng.
Trước khi code: đọc lại Router/Channel trait hiện tại và adapter Telegram, liệt kê lại cho tôi
các bất biến Telegram đang đảm bảo (allowlist, reconnect/backoff, xác nhận Confirm/Dangerous,
một token/instance) trước khi thiết kế Discord. Chờ tôi duyệt danh sách đó rồi mới code.

Việc cần làm:
1. Adapter Discord dùng thư viện Rust trưởng thành (serenity hoặc twilight — nêu lý do chọn).
2. Danh tính map vào agent.allowed_users với tiền tố discord:<id>, tách biệt hoàn toàn khỏi
   telegram:<id>.
3. Cơ chế Confirm/Dangerous dùng Discord button component tương đương inline keyboard Telegram;
   Dangerous vẫn không có nút trong phiên.
4. Người gửi không thuộc allowed_users bị Router chặn trước khi vào agent — test tương tự
   "callback người lạ bị bỏ qua" đã có cho Telegram.
5. Reconnect/backoff riêng theo rate limit Discord, không tái dùng tham số của Telegram.
6. KHÔNG tạo context builder riêng cho Discord — dùng đúng context builder chung.

Test bắt buộc: người lạ bị chặn, Confirm/Dangerous qua mock transport, reconnect sau khi rớt kết
nối giả lập. make check xanh. KHÔNG động vào S1/K1 hay bất kỳ tool file/shell nào.
```

### M21 — Project profile + RBAC + Developer/QA role (bản hợp nhất cuối cùng)

```
Ràng buộc kiến trúc bắt buộc (giữ đường lui sang mô hình nhiều tiến trình sau này):
1. Giao tiếp giữa Manager (Bean) và mỗi role/agent con PHẢI đi qua kiểu dữ liệu tuần tự hoá được
   (struct derive Serialize/Deserialize) — KHÔNG truyền tham chiếu Rust nội bộ (&mut,
   Arc<RwLock<...>>) qua lại giữa Manager và agent con. Coi mỗi lời gọi như thể nó có thể là một
   HTTP/gRPC call trong tương lai, dù bây giờ là gọi hàm trực tiếp.
2. MỌI truy cập DB tiếp tục đi qua đúng một store hiện có (`PostgresStore` + pool `bean_db::init_pool`) —
   không role/agent con nào tự mở kết nối PostgreSQL riêng. Cần truy vấn mới thì thêm method vào store đó
   (sampler phần cứng dùng chung pool).
3. RBAC check (tag/role) nằm ở đúng một điểm trong Router, không rải rác trong logic từng tool.

Nếu thấy phần nào bắt buộc phải phá 1 trong 3 ràng buộc trên để chạy được, DỪNG lại và hỏi tôi
trước, đừng tự phá ràng buộc để xong việc nhanh hơn.

Việc cần làm:
1. Project profile: mỗi project có workspace/MEMORY.md/USER.md riêng, chọn qua config hoặc lệnh
   khi khởi tạo phiên. Bean tự phát triển chính nó là một project profile mặc định, không
   đặc quyền hơn project khác.
2. Bảng roles trong cấu hình: mỗi role có tool_tags. Role "admin" có tag đặc biệt "*".
   Roles cần có ngay: admin, it-security (tag infra-read, infra-scan), finance-readonly (tag
   billing-read), developer (tag dev-write), qa (tag dev-read, test-run — KHÔNG có dev-write).
3. agent.user_roles map user identity (telegram:<id>...) -> role name. Người không có trong map
   dùng role mặc định "no-access" (không tag nào) — an toàn theo mặc định, không phải admin.
4. fn required_tags(&self) -> &[&str] vào trait Tool, mặc định &[] (tool không nhạy cảm, ai
   trong allowed_users cũng gọi được — giữ hành vi cũ cho tool chat thường).
5. Router lọc danh sách tool gửi cho model theo role của người gửi TRƯỚC khi build request tới
   LLM — không lọc sau khi model đã "chọn" tool.
6. Role qa không được có tag dev-write dưới bất kỳ hình thức nào (kể cả gián tiếp qua tool khác)
   — nguyên tắc four-eyes: agent review không được có quyền tự sửa code nó đang review.
7. Ngân sách token (context_budget_tokens/daily nếu áp dụng) tính riêng theo từng role/agent con,
   không dùng chung một số duy nhất cho toàn instance.

Test bắt buộc:
- User role finance-readonly không thấy tool nào ngoài tag billing-read trong payload gửi LLM.
- User không có trong user_roles là no-access, không gọi được tool nào kể cả tool "an toàn" cũ.
- Role qa không gọi được (và không thấy) bất kỳ tool có tag dev-write.
- Hai project không lẫn MEMORY.md của nhau.
make check xanh.
```

### M22 — Monitor agent (Nhóm 1, giám sát read-only)

```
Thêm role/agent con "monitor" (tag infra-read). Kết nối MCP server cho SIEM/log (Wazuh/ELK) và
CVE tracking, dùng đúng cơ chế MCP đã có (stdio, trust=false mặc định cần Confirm). KHÔNG thêm
tool quét chủ động trong milestone này — chỉ đọc.

Test: dữ liệu MCP trả về được bọc untrusted-content đúng như tool web/MCP hiện có. Role monitor
không thấy tool ngoài tag infra-read. make check xanh.
```

### M22a — Finance-readonly (Nhóm 0, billing)

```
Thêm domain "billing-read" cho role finance-readonly, tách biệt hoàn toàn khỏi tag infra-*.

1. Tool đọc chi phí cloud (AWS Cost Explorer/Azure Cost Management/GCP Billing — chọn theo nhà
   cung cấp công ty đang dùng), tag required_tags = ["billing-read"].
2. Credential đọc billing PHẢI là API key/IAM role riêng, quyền tối thiểu chỉ đọc billing —
   KHÔNG dùng chung credential có quyền quản trị hạ tầng.
3. Không thêm tag infra-* nào vào role finance-readonly trong milestone này.

Test: role finance-readonly gọi được billing-read, không gọi/không thấy bất kỳ tool tag infra-*.
make check xanh.
```

### M23 — Security-scan agent (Nhóm 2, quét trong scope) — CHỈ làm sau khi S1 đã vá

```
[CHỜ xác nhận S1 đã vá và make check xanh trước khi bắt đầu milestone này.]

Thêm role/agent con "security-scan" (tag infra-scan). Thêm [[infra_scope]] vào cấu hình, mọi
tool quét (nmap/OpenVAS/Trivy qua MCP hoặc tool nội bộ) phải kiểm tra target nằm trong targets
đã khai báo TRƯỚC KHI thực thi, từ chối nếu không khớp — kiểm tra ở tầng code, không dựa vào
model tự kiểm tra. Không có "cho phép trong phiên" cho tool quét — luôn Confirm từng lần. Output
scanner bọc untrusted-content.

Cảnh báo mức cao từ security-scan gửi thẳng cho bạn (kênh chính), song song với báo cáo chuẩn
hoá gửi Manager — không chỉ đi qua Manager lọc.

Test: target ngoài scope bị từ chối dù model "quyết" chạy; output scanner chứa chuỗi giống chỉ
dẫn injection không khiến agent hành động thêm mà không hỏi lại. make check xanh.
```

### M24 — Marketing agent

```
Thêm role "marketing" theo RBAC đã có (M21). Domain tách biệt hoàn toàn khỏi infra/dev/finance.

1. Tag marketing-read: dùng lại web_fetch/web_search đã có, chỉ gắn thêm tag cho role marketing.
2. Tag marketing-draft: tool lưu bản nháp nội dung vào workspace riêng của role marketing — chỉ
   ghi file, KHÔNG gọi API mạng xã hội nào ở bước này.
3. Tag marketing-publish: tool đăng thật lên 1-2 nền tảng chọn trước (vd X, LinkedIn qua API
   chính thức). BẮT BUỘC luôn Dangerous — không "cho phép trong phiên" dù cấu hình nói gì, kiểm
   tra cứng ở code.
4. Credential mỗi nền tảng lưu riêng biến môi trường, quyền API tối thiểu (chỉ post).
5. Hướng dẫn cho role marketing: không bịa số liệu/testimonial không có nguồn thật; nội dung tự
   sinh, không sao chép nguyên văn từ nguồn đã đọc qua web_fetch.

Test: role marketing không thấy/gọi tool ngoài tag marketing-*; gọi marketing-publish luôn yêu
cầu Confirm kể cả gọi liên tiếp cùng phiên; marketing-draft không có network call nào. make check
xanh.
```

### M25 — Bean làm MCP server (chỉ read-only), để hiện diện trong IDE/tool khác (Cline/Cursor/OpenCode/Claude Code)

> ✅ **Đã hoàn thành 2026-09-27.** Cả hai transport (stdio + streamable-HTTP/SSE), token lưu
> hash, cổng expose cứng 3 tag + `Safe` chặn **trước** RBAC (D45.1 thêm tag thứ tư `hardware-read`
> 2026-12-21). Quyết định: `docs/decisions.md`
> D16.1–D16.13. K24 (rate-limit `/mcp` + log riêng) đã đóng 2026-09-27: giới hạn tần suất
> **chỉ** cho transport HTTP, tái dùng đúng thuật toán khoá của `POST /api/auth/login`;
> nhật ký riêng `audit/mcp.jsonl` ghi **song song** `audit.jsonl`. Tồn đọng còn lại: chưa
> thử với Cline/Cursor **thật**.

```
Thêm chế độ MCP server cho Bean, để các coding agent khác (Cline, Cursor, OpenCode, Claude
Code...) có thể gọi vào Bean như một MCP tool ngay trong phiên làm việc của họ. Chỉ làm SAU khi
M21 (RBAC theo tag) đã xong — milestone này tái dùng nguyên cơ chế role/tag, không viết lại.

Phạm vi cứng, không thương lượng trong milestone này:
- CHỈ expose tool thuộc tag infra-read, billing-read, và một tool memory-query (đọc MEMORY.md/
  USER.md hiện có, KHÔNG cho sửa).
- TUYỆT ĐỐI không expose bất kỳ tool nào có thể ghi/thực thi (dev-write, infra-scan, Nhóm 3
  remediation, marketing-publish...) qua đường MCP server trong milestone này, kể cả nếu client
  gọi vào tự xưng có quyền cao — việc đó để milestone sau, sau khi có xác thực client mạnh hơn
  và đã vận hành thử phần read-only ổn định.

Việc cần làm:
1. Chọn transport: nếu Bean chạy trên máy cùng IDE, hỗ trợ stdio như MCP server thông thường.
   Nếu Bean chạy remote (theo mô hình web đã có, sau reverse proxy) thì cần transport HTTP/SSE
   có xác thực — dùng lại đúng cơ chế auth đã có (không tạo hệ xác thực song song), ví dụ token
   dài hạn sinh riêng cho từng MCP client, lưu hash giống auth.toml hiện tại.
2. Danh tính mỗi MCP client map vào agent.user_roles với tiền tố riêng (mcp-client:<id>),
   tách biệt hoàn toàn khỏi telegram:<id>/discord:<id> — một client bị lộ token không tự động
   có quyền như bạn dùng qua Telegram.
3. Router lọc tool expose ra ngoài theo đúng role của client, TÁI DÙNG cơ chế required_tags đã
   có ở M21 — không viết lại logic lọc quyền riêng cho đường MCP server.
4. Tham số mà client bên ngoài (Cline/Cursor...) truyền vào khi gọi tool Bean PHẢI được coi là
   input không tin cậy — áp dụng đúng nguyên tắc "query của model là dữ liệu không tin cậy" đã
   có trong known-issues.md (làm sạch trước khi dùng trong truy vấn nội bộ), không tin tưởng chỉ
   vì request tới từ một coding agent "có vẻ đáng tin".
5. Log riêng mọi request qua MCP server (client nào, tool nào, thời điểm) — đây là bề mặt mới,
   cần audit tách biệt để dễ phát hiện nếu một token bị lộ.

Test bắt buộc:
- Client không có token hợp lệ bị từ chối ngay ở bước handshake.
- Client với role finance-readonly chỉ thấy đúng tool billing-read khi liệt kê tool khả dụng.
- Thử gọi trực tiếp một tool KHÔNG nằm trong danh sách expose (ví dụ cố gọi thẳng tên tool
  dev-write) bị từ chối, không phải chỉ ẩn khỏi danh sách.
- Tham số đầu vào từ client chứa chuỗi giống SQL/FTS injection bị làm sạch, không lọt xuống tầng
  dưới nguyên văn.
make check xanh.
```

---

### M41 — Sổ kế toán ghi sổ kép cho Bean (VND/USD, hợp chuẩn kép IFRS + luật VN)

> ✅ **Đã hoàn thành 2026-12-17.** Quyết định thiết kế: `docs/decisions.md` mục 38
> (D38.1–D38.8). Store đầy đủ ở `bean-memory::FinanceStore` (bản in-memory + PostgreSQL
> qua contract test chung), tool agent ở `bean-finance`, REST ở `bean-web/server/rest_finance.rs`,
> UI ở `web/src/features/finance/`.

```
Mục tiêu: Bean quản được sổ kế toán của MỘT công ty với hai tiền tệ VND + USD; mô hình dữ liệu
tham chiếu IFRS (bảng cân đối, P&L, ghi nhận theo ngày phát sinh, tiền chức năng VND), danh mục
tài khoản / hóa đơn / hồ sơ / kỳ kế toán theo luật Việt Nam (Luật Kế toán 2015, Thông tư
200/2014/TT-BTC, NĐ 123/2020 + TT 78/2021, lưu trữ tối thiểu 10 năm).

Ranh giới cứng, không thương lượng:
- ĐĂNG SỔ (draft → posted) là hành động của NGƯỜI DÙNG: REST approve/reject yêu cầu admin +
  step-up mật khẩu (D19.5). Agent CHỈ tạo được bút toán NHÁP — không tồn tại tool nào tạo
  trạng thái posted (D38.3).
- Bean KHÔNG phát hành hóa đơn điện tử (D38.8): /finance/invoices là sổ chứng từ đầu vào/đầu ra
  (số, ký hiệu, MST đối tác, thuế suất 0/5/8/10%, tổng = net + VAT); hóa đơn hủy chỉ đánh dấu
  void, bản gốc giữ nguyên (lưu trữ 10 năm).
- Sổ đã đăng là bất biến; sai sót xử lý bằng bút toán điều chỉnh ở kỳ sau. Kỳ đã chốt từ chối
  ghi thêm (fail-closed).

Việc cần làm:
1. Store: bảng finance_* trên PostgreSQL (migrations), trait FinanceStore tách khỏi Store; mọi
   bất biến sổ (cân Nợ/Có theo VND quy đổi, VAT, format MST/ngày, kỳ chốt) kiểm ở MỘT chỗ
   (finance_rules.rs) dùng chung cho cả bản in-memory lẫn PostgreSQL (D38.4); contract test
   chung chạy trên cả hai bản.
2. Tiền tệ: money i64 minor (VND exp 0, USD exp 2); tỷ giá lưu cứng theo ngày phát sinh,
   scale ×10⁴ (rate_scaled); amount_base_minor luôn VND, chốt lúc tạo, không re-rate (D38.2).
3. Tool agent (crate bean-finance): finance_report (Safe, tag finance-read), finance_entry_draft,
   finance_invoice_draft (Confirm, tag finance-write); kết quả bọc untrusted như mọi tool đọc.
4. REST (rest_finance.rs): đọc = finance-read; ghi nháp = finance-write; ĐĂNG SỔ + chốt kỳ =
   admin + step-up + audit; danh mục/FX = admin. RBAC tắt ⇒ mọi user trong allowed_users đọc
   được sổ (nhất quán hardware-read M39).
5. RBAC: role bookkeeper mẫu = finance-read + finance-write, KHÔNG dev-write; validate_rbac()
   chặn role giữ finance-write cùng dev-write/infra-scan/infra-read (trừ wildcard admin) —
   D38.1.
6. UI: màn Kế toán 5 tab (nháp chờ duyệt + step-up, sổ nhật ký, hóa đơn, báo cáo, danh mục/FX/kỳ);
   đăng sổ hiển thị rõ là quyết định của người đăng nhập.
7. Skills: tai-chinh-doanh-nghiep, ke-toan-so-sach, hop-chuan-ifrs-luat-vn.

Test bắt buộc: contract test finance trên cả hai Store (cân Nợ/Có, VAT, kỳ chốt, MST, trùng
hóa đơn); REST 401/403/422 + step-up; validate_rbac D38.1; make check xanh.
```

### M42 — Domain pháp lý chuyên trách: hồ sơ pháp lý, hạn kê khai, kiểm chứng từ

> ✅ **Đã hoàn thành 2026-12-17.** Quyết định thiết kế: `docs/decisions.md` mục 39
> (D39.1–D39.6). Sổ hồ sơ ở `bean-memory::LegalStore` (bản in-memory + PostgreSQL
> qua contract test chung), tool agent ở `bean-legal`, REST ở `bean-web/server/rest_legal.rs`,
> UI ở `web/src/features/legal/`. D39.6: role pháp lý **trực trật** như security —
> tag kiến trúc `direct-to-user` trong `tool_tags`, Dashboard vẽ ở hàng làm việc
> thẳng với Bạn (không qua Bean điều phối); tag không gắn tool, chỉ đổi hiển thị.

```
Mục tiêu: bộ phận pháp lý chuyên trách — Bean giữ sổ hồ sơ pháp lý của công ty (hợp đồng,
giấy phép, biên bản), tính hạn kê khai/nộp thuế VN, và kiểm tra hình thức chứng từ hóa đơn
đã nhập sổ kế toán M41 đối chiếu NĐ 123/2020 + TT 78/2021.

Ranh giới cứng, không thương lượng:
- Bean KHÔNG tư vấn pháp lý ràng buộc: mọi kết luận mang tính tham khảo; khuyên luật sư
  khi rủi ro (D39.5). KHÔNG tool duyệt hồ sơ: draft → active là hành động người dùng admin
  + step-up mật khẩu + audit (D39.3) — giống đăng sổ kế toán (D38.3).
- Hồ sơ hết hiệu lực chỉ ĐÁNH DẤU expired/terminated, KHÔNG có đường xoá (D39.4) — hồ sơ
  công ty lưu trữ tối thiểu 10 năm (NĐ 41/2018/NĐ-CP).
- Hạn kê khai tính ĐIỂM TRONG THỜI GIAN từ as_of, KHÔNG lưu DB (D39.2) — chạy lại luôn
  ra cùng kết quả.

Việc cần làm:
1. Store: bảng legal_documents (CHECK kind/status, index (status, kind)), trait LegalStore;
   validate dùng chung finance_rules-style (legal_rules.rs) cho cả hai bản in-memory +
   PostgreSQL; contract test chung.
2. Tool agent (crate bean-legal): legal_deadlines (Safe, legal-read), legal_check_invoice
   (Safe, legal-read), legal_doc_draft (Confirm, legal-draft, created_by = agent:s<session>).
   deadline_for/invoice_form_issues pub cho REST — một nguồn chân lý.
3. RBAC (D39.1): tag legal-read (đọc hạn, kiểm chứng từ) + legal-draft (tạo hồ sơ nháp);
   validate_rbac() chặn role giữ legal-draft cùng finance-write/dev-write/infra-* (trừ
   wildcard); role mẫu legal = legal-read + legal-draft + `direct-to-user` (D39.6 —
   tag thuần kiến trúc, không gắn tool, cho relation `AlertsDirectly` trên Dashboard:
   pháp lý làm việc thẳng qua người quản trị như security).
4. REST (rest_legal.rs): documents CRUD-nháp + approve (admin + step-up + audit
   legal.doc.approve) + status; deadlines; check/invoices. Đọc = legal-read, nháp =
   legal-draft, duyệt = admin + step-up.
5. UI: màn Pháp lý 3 tab (hồ sơ + duyệt step-up, hạn kê khai, kiểm hóa đơn), route /legal.
6. Skill: nghia-vu-phap-ly-doanh-nghiep.

Test bắt buộc: contract test legal trên cả hai Store (vòng đời draft → active → expired,
không xoá, expiry ≥ effective); bean-types validate D39.1; hạn kê khai test thuần lịch
(17/12 → hạn VAT kế là 20/12 kỳ tháng 11, tạm tính TNDN quý 4 → 30/1 năm sau); REST
401/403/422 + step-up; make check xanh.
```

---

---

## 7. Câu hỏi mở còn lại
## ✅ 5.5 Hardening M41 — công nợ AR/AP + nhắc hạn (D38.9, duyệt 2026-12-17, HOÀN THÀNH cùng ngày)

> ✅ Duyệt 2026-12-17. Công nợ là **báo cáo suy dẫn của sổ M41**, không phải domain mới.
> Tách **biết nợ** (kế toán) khỏi **đòi nợ** (marketing/CRM — M43): kế toán báo số,
> liên hệ khách là việc marketing và luôn qua bạn duyệt gửi.

Ranh giới cứng:
- `finance_aging` chỉ ĐỌC (Safe, tag `finance-read`) — không có tool đổi trạng thái hóa đơn
  nào mới: trả tiền vẫn đi qua bút toán nháp `finance-write` → **bạn đăng** (D38.3).
- Phân loại: AR = hóa đơn `sell` chưa trả, AP = hóa đơn `buy` chưa trả; bucket theo ngày
  quá hạn tính từ `due_date` (rỗng → nhóm "không có hạn"). Tính điểm trong thời gian từ
  `as_of` (D39.2-style — không lưu DB, chạy lại luôn ra cùng kết quả).
- Quy VND qua tỷ giá **ngày phát sinh hóa đơn**; thiếu tỷ giá thì khoản đó không quy đổi
  và báo cáo ghi rõ — không tự bịa tỷ giá.
- Nhắc hạn: task nền 1 lần/ngày (pattern sampler M39) — hóa đơn đến hạn ≤ 3 ngày hoặc quá
  hạn → notify đúng 1 lần/ngày/mã hóa đơn qua `Router::notify`; `[finance].reminders`
  mặc định **tắt** (channel rỗng = tắt, fail-closed như hardware).

Việc cần làm:
1. `bean-finance/src/aging.rs`: hàm thuần `compute_aging(invoices, as_of) -> AgingReport`
   (bucket: chưa đến hạn / quá 1–30 / 31–60 / 61–90 / >90 / không có hạn, tổng theo
   kind + currency) + tool `finance_aging` (Safe, finance-read) — một nguồn chân lý,
   REST gọi lại cùng hàm (pattern `deadlines_for`).
2. REST `GET /api/finance/aging` (finance-read) + DTO ts-rs; UI: khối "Công nợ" trong
   tab Báo cáo màn Kế toán.
3. Task nền nhắc hạn trong `serve.rs` theo pattern sampler; cấu hình `[finance.reminders]`.

---

### ✅ M43 — CRM giai đoạn 1: danh bạ + lần chạm + nhắc follow-up (D40, duyệt 2026-12-17, HOÀN THÀNH cùng ngày)

> ✅ Duyệt 2026-12-17. Công ty 1 người: CRM là **mắt xích tiếp theo của marketing**, không
> phải domain silo. Giai đoạn 2 (nối `contact_id` vào hồ sơ pháp lý + hóa đơn) CHỈ làm
> khi giai đoạn 1 chạy thật và thấy thiếu.

Role sở hữu: **`marketing`** (thêm tag, không tạo role mới — role tồn tại để tách nghĩa
vụ, marketing và sales là cùng một nghĩa vụ trong công ty 1 người).

Ranh giới cứng, không thương lượng:
- **KHÔNG tồn tại tool liệt kê toàn bộ danh bạ** — `crm_lookup` tra theo tên/ID, mỗi lần
  một khách; danh sách đầy đủ chỉ qua UI (REST, gate theo tag + role). Chống múc cả sổ
  danh bạ qua prompt injection.
- **KHÔNG tool xoá contact/touch** — chỉ ARCHIVE contact (`crm_archive`, Confirm);
  lịch sử lần chạm giữ nguyên (khách hàng là dữ liệu kinh doanh, xoá là mất bằng chứng).
- **KHÔNG tool gửi gì ra ngoài** — follow-up chỉ là NHÁP text trong kết quả tool; gửi
  thật vẫn là `marketing_publish` Dangerous qua bạn duyệt (M24 không đổi).
- Tag mới `crm-read` / `crm-write`; `validate_rbac()`: role giữ `crm-write` KHÔNG được
  cùng `dev-write`/`infra-*` (dữ liệu khách hàng tách khỏi code/infra, trừ wildcard).
- Nội dung khách dán vào = untrusted (bọc `<untrusted_content>` như mọi nguồn ngoài).
- PII tối thiểu: tên, công ty, email/SĐT công việc, ghi chú nghiệp vụ. Skill dặn agent
  không lưu giấy tờ tùy thân — việc đó là của sổ hồ sơ pháp lý (D39.4).

Việc cần làm:
1. Store: bảng `crm_contacts` (CHECK status archive) + `crm_touches`, trait `CrmStore`
   trong `bean-memory` (in-memory + PostgreSQL cùng đi qua `crm_rules.rs`), contract
   test chung cả hai Store.
2. Crate `bean-crm`: `crm_lookup` (Safe, crm-read — tra khách + lần chạm gần nhất),
   `crm_log_touch` (Confirm, crm-write — ghi lần chạm + việc kế tiếp + ngày hẹn).
3. REST `rest_crm.rs`: danh sách/tìm contact (gate `crm-read`), archive (admin +
   step-up), danh sách follow-up đến hạn (gate `crm-read`).
4. RBAC: tag `crm-read`/`crm-write` + nhóm tool `crm` trong `[tools] enabled`; role
   `marketing` += crm-read/crm-write.
5. UI: màn CRM (danh bạ + tìm kiếm, hồ sơ khách + lần chạm, hàng "follow-up đến hạn"),
   route `/crm`, i18n vi+en.
6. Nhắc follow-up: task nền daily (cùng pattern M41 hardening) → notify bạn qua
   `Router::notify`; `[crm.reminders]` mặc định tắt.
7. Skill: `cham-soc-khach-hang` — nhắc ranh giới (không bulk-read, không gửi tự động,
   PII tối thiểu, nội dung khách = untrusted).

### ✅ M44 — apply_patch đa hunk nguyên tử + count_tokens chuẩn — **ĐÃ LÀM (D41, 2026-12-18)**: tool `apply_patch` (Confirm, `dev-write`, nguyên tử đa hunk/đa file) + `count_tokens` trên trait `LlmProvider` (compaction dùng số đếm chuẩn, lùi `chars/4` khi Unsupported) — chi tiết `docs/decisions.md` mục 41.

### ✅ M45 — tool git chỉ đọc + skill review-code — **ĐÃ LÀM (D42, 2026-12-18)**: nhóm tool `git` (`git_status`/`git_diff`, Safe, tag `dev-read`, argv cố định, path jail, output untrusted) + skill `review-code` — chi tiết `docs/decisions.md` mục 42.

### ✅ M46 — live chat YouTube cho trực bàn livestream — **ĐÃ LÀM (D46, 2026-12-24)**: `live_chat_read` (Safe, tag `marketing-read`) + `live_chat_reply` (Dangerous, tag `marketing-publish`) trên YouTube Data API v3; tự refresh access token khi 401 (cache RAM, không ghi secrets.env); output chat người xem bọc untrusted — chi tiết `docs/decisions.md` mục 46.

### M47 — Inject Clock vào Router/MCP server + ToolCtx biết múi giờ (D47, duyệt 2026-12-27)

> Nguồn gốc: audit graphify 2026-12-27 (tận gốc sau dọn timestamp/dead-code, commits
> `7ba0cc0` + `83af884`). Trait `Clock` đã tồn tại ở `bean-core/src/scheduler.rs`
> (Clock/SystemClock/FixedClock) nhưng **chỉ Scheduler dùng** — Router, McpAuth,
> learning gate gọi `Utc::now()` trực tiếp nên muốn test expiry/cooldown phải sleep
> hoặc không test được. Ranh giới ngày người dùng đã về `agent.timezone` qua
> `bean_types::time::today_in` (M-2026-12-27), nhưng tool `aging`/`deadlines` vẫn
> fallback `as_of` theo UTC vì `ToolCtx` không biết múi giờ.

Mục tiêu: mọi logic phụ thuộc thời gian trong lõi đều **inject được đồng hồ giả**
trong test, và mọi "hôm nay" nhìn từ phía người dùng đều theo `agent.timezone`.
KHÔNG đổi hành vi runtime: giờ hệ thống vẫn `SystemClock`, format timestamp vẫn
qua `bean_types::time` (RFC3339 Micros + `Z` — đã chốt).

Việc cần làm:
1. Tách trait `Clock` khỏi `scheduler.rs` thành `bean-core/src/clock.rs` (ISP —
   trait hẹp `fn now(&self) -> DateTime<Utc>`); scheduler re-export để không vỡ call
   sites. Bean-hardware giữ `HardwareClock` riêng (đã đúng ISP — không phụ thuộc
   bean-core).
2. `RouterInner` thêm `clock: Arc<dyn Clock>`; thay `Utc::now()` trong
   `router/confirm.rs` (requested_at), `router/decision.rs` + `router/run.rs`
   (resolved_at/created_at), `router/outbox.rs` (due/retry delay), learning gate
   (cooldown) bằng clock. Builder Router nhận clock, mặc định `SystemClock`;
   `serve.rs` inject SystemClock; test inject FixedClock.
3. `McpAuth::new` nhận clock: `expiry_from` và so sánh hết hạn token qua clock —
   test token hết hạn/không hết hạn không cần sleep.
4. `ToolCtx` thêm `timezone: String` (`agent.timezone`); tool `aging`
   (bean-finance) và `legal_deadlines` (bean-legal) dùng ctx thay cho
   `Utc::now().date_naive()` khi `as_of` không được truyền. Mọi chỗ dựng ToolCtx
   (serve, runtime, test) truyền tz theo.
5. Ranh giới cứng: KHÔNG đổi semantics nghiệp vụ; KHÔNG đụng confirm timeout
   (đã là `tokio::time::timeout` theo Duration — đúng sẵn); scheduler +
   bean-hardware giữ pattern hiện có.

Test bắt buộc: FixedClock chứng minh — confirm requested_at/resolved_at, outbox
retry delay, learning cooldown, MCP token expiry — tất cả không sleep; aging/
deadlines mặc định `as_of` đúng `agent.timezone` (kể cả múi giờ lạ fail về UTC);
make check xanh.

### ✅ M48 — Failover cho role chuyên trách + thông báo khi chuyển provider LLM (D48, duyệt 2026-12-27)

> Nguồn gốc: ca thật BPOST 2026-12-27 — role `developer` ghim model `:free` bị 429
> >10 phút, 5 lần spawn agent con chết (s.131–135) vì D37.3 cấm failover cho role
> ghim. Người dùng duyệt sửa D37.3 kèm điều kiện "phải notify mỗi lần switch".

Mục tiêu: run agent con ghim model chuyên trách không chết oan khi model bị
throttle, và mọi lần failover (role lẫn toàn cục) đều thông báo cho người dùng.

Việc cần làm (đã xong):
1. `bean-llm`: `FailoverEvent` + `FailoverHook` — hook bắn tại mỗi lần chuyển
   candidate (không bắn khi primary OK / lỗi non-failoverable / candidate cuối
   cũng hỏng), áp cho cả `chat`/`chat_stream`/model-override.
2. `bean-core` D48.1 (sửa D37.3): `role_llm_effective` bọc provider ghim bằng
   `FailoverProvider` từ `[llm].fallback_profiles`; rỗng ⇒ giữ hành vi cũ.
3. `bean-core` D48.2: hook bắt `Weak<RouterInner>`, spawn giao tin `Notification`
   tới mọi session đang có run active, cooldown 300s/cặp `from→to` qua `Clock`
   inject (M47), ghi session DB trước khi `notify` (lỗi tự vào outbox).
4. Tách `llm_profiles.rs` → `llm_providers_crud.rs` (guardrail 600 dòng).

Ranh giới cứng: không đổi semantics ghim (model chuyên trách vẫn chạy trước);
không bọc kép provider ở `runtime.rs`; `RouterDeps` giữ nguyên 12 field.

---

## 6. Backlog — chưa có số milestone, chờ quyết định thêm

- **Nhà thông minh / loa thông minh**: domain mới, tag riêng (ví dụ `home-control`), **không** mở rộng quyền của kênh `voice`. Bắt buộc: (1) danh sách thiết bị khai báo **fail-closed** — rỗng = từ chối mọi thứ, theo mẫu `[[infra_scope]]`; (2) hành động vật lý luôn `Dangerous`, không có tuỳ chọn "trong phiên"; (3) xác thực mạnh bước hai (WebAuthn/passkey) cho bước duyệt; (4) token riêng cho từng thiết bị, theo mẫu `auth mcp-token` (`D16.3`). Chỉ làm sau khi `voice` và quản lý thiết bị đã ổn định.
- **Bảo vệ vật lý**: domain hoàn toàn mới (camera, kiểm soát ra vào) — không dùng tag `infra-*`
  đã đặt cho server/network, thiết kế khi cần.
- **Kiến trúc B** (nhiều tiến trình): chỉ cân nhắc khi A đã chạy ổn và có nhu cầu cách ly mạnh
  hơn thực sự — 3 ràng buộc ở mục 4 đã giữ đường lui, không cần làm sớm.
- ~~**Sub-agent song song** (kiểu Hermes)~~ — **ĐÃ LÀM (S3, 2026-11-30)**: tool `spawn_agent`,
  dispatcher per-run, báo cáo chuẩn hoá `{status, summary, risks, session_id}`, cấm lồng v1 — chi
  tiết ở `docs/status-report.md`. Còn lại: **remote/serverless terminal backend** (chưa làm).
- **LSP-bridge MCP server** (Bean làm MCP *client* nối vào Language Server để hiểu code sâu hơn,
  thu hẹp khoảng cách với OpenCode): rẻ hơn tự viết LSP integration, chỉ cần thêm một entry
  `[[mcp_servers]]` — **ĐÃ LÀM (2026-11-21)**: chọn `pharos-mcp` 0.3.5 (native ELF, Apache-2.0,
  37 tool LSP qua rust-analyzer) — handshake + tools/list verified, đăng ký trên instance thật
  (`tool_count: 37`, trust = false). **Smoke Q9 ĐÃ XONG (2026-11-22)**: qua Telegram thật, chain
  `workspace_symbols`/`find_symbol` → vị trí (93,17) → `find_references` trả đủ tham chiếu
  `resolve_confirm` 6 file. Trên đường còn phát hiện và đã xử lý 4 lỗi (cold-start index, shape
  tham số file:// URI + language id, timeout call 60s của Bean, đoán tọa độ) — chi tiết K36
  trong `docs/known-issues.md`.
- ~~**Checkpoint/rollback cho Developer role** (học từ Cline)~~ → **ĐÃ LÀM (D26)**: snapshot
  workspace trước khi ghi, rollback qua tool `workspace_rollback`; đã kiểm chứng tay 2026-11-16
  (tạo file → rollback → file biến mất, 25 file về bản cũ).
- **Extension mỏng cho VS Code** (chỉ là webview gọi lại Web adapter, không thêm trí tuệ): giá
  trị thấp so với M25, ưu tiên sau cùng nếu vẫn muốn có UI trong editor.

---

## 7. Câu hỏi mở còn lại

Không còn câu hỏi chặn tiến độ. ~~M23 vẫn chờ bạn xác nhận S1 đã vá xong~~ → S1 đã vá
2026-09-26 nên M23 **không còn điều kiện chặn**; code đã xong, việc bật hay không là quyết định
vận hành (`[[infra_scope]]` còn rỗng). ~~M25 chờ M21 xong.~~ → M21 đã xong (`6a5d063`) và
M25 đã hoàn thành 2026-09-27.
