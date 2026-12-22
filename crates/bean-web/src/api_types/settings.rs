use serde::{Deserialize, Serialize};
use ts_rs::TS;

// ---------------------------------------------------------------------------
// Màn Cài đặt thống nhất (M29 mục 8.1): bảng thiết lập + secret slot + probe.
// Nguồn sự thật của schema là `bean-settings::SETTINGS`; ở đây chỉ là DTO hiển thị.
// ---------------------------------------------------------------------------

/// Một khoá thiết lập trong bảng M29 — mọi trường đều hiển thị được: giá trị không
/// bao giờ là secret (secret đi qua `/api/secrets`, chỉ có cờ `set`).
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct SettingDto {
    /// Đường dẫn khoá, ví dụ `agent.timezone`.
    pub key: String,
    /// Giá trị hiện có hiệu lực (đã gộp state runtime).
    pub value: String,
    /// Nguồn của giá trị (`default` | `bean.toml` | `llm-state.json` | `voice-state.json`).
    pub source: String,
    /// Tầng theo D19.4 (`A` = UI + CLI, `B` = chỉ CLI tương tác).
    pub tier: String,
    /// `hot` (hiệu lực ngay) hoặc `restart` (phải `beanctl restart`).
    pub apply: String,
    /// Kiểu dữ liệu (`bool`, `u32`, `str`, `str_list`…).
    pub kind: String,
    /// `false` (tầng B) ⇒ UI chỉ xem và gợi ý lệnh `bean config set`.
    pub editable_in_ui: bool,
    /// `true` khi khoá `apply = restart` nhưng giá trị trên đĩa **chưa** trùng giá
    /// trị đang chạy — banner "cần restart" chỉ hiện với khoá thật sự chờ (D21.7).
    pub pending: bool,
    /// Mô tả tiếng Việt (ngôn ngữ mặc định của UI).
    pub desc_vi: String,
    /// Mô tả tiếng Anh.
    pub desc_en: String,
}

/// `GET /api/settings` — toàn bộ bảng thiết lập + trạng thái ghi của server.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct SettingsListResponse {
    /// Bảng thiết lập, đã sắp theo đường dẫn (thứ tự của `SETTINGS`).
    pub settings: Vec<SettingDto>,
    /// `false` khi server không biết đường dẫn `bean.toml` (`chat`/`--fake-llm`) —
    /// PATCH sẽ trả `config_readonly`, UI khoá form.
    pub writable: bool,
}

/// `PATCH /api/settings` — ghi một khoá tầng A; giá trị là **chuỗi** và được
/// `parse_value` parse theo kiểu của khoá (giống CLI `bean config set`).
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct SettingsPatchRequest {
    /// Đường dẫn khoá, phải có trong bảng thiết lập.
    pub key: String,
    /// Giá trị dạng chuỗi; rỗng với `OptStr` nghĩa là xoá ghi đè.
    pub value: String,
}

/// Kết quả ghi một khoá thiết lập.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct SettingsPatchResponse {
    /// Khoá vừa ghi.
    pub key: String,
    /// `hot` hoặc `restart` — UI hiện banner restart khi cần.
    pub apply: String,
    /// Nguồn của giá trị sau khi ghi.
    pub source: String,
    /// `true` ⇒ phải `beanctl restart` mới có hiệu lực.
    pub restart_required: bool,
}

/// Một secret slot — **không bao giờ** có trường giá trị: chỉ cờ `set`, tên nguồn
/// và cờ bị env che (K28: env thắng `secrets.env`, dễ đoán sai).
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct SecretSlotDto {
    /// Tên biến môi trường, ví dụ `ANTHROPIC_API_KEY`.
    pub name: String,
    /// Các nơi dùng, ví dụ `llm: openrouter` (nhiều nơi dùng chia sẻ thì nối bằng dấu phẩy).
    pub label: String,
    /// Nhóm hiển thị (`llm` | `voice` | `telegram` | `search` | `billing` | `marketing`).
    pub group: String,
    /// `true` khi đã đặt ở **bất kỳ** nguồn nào (env hoặc `secrets.env`).
    pub set: bool,
    /// Nguồn thắng (`env` | `secrets_env` | `unset`) theo thứ tự D19.3.
    pub source: String,
    /// `true` khi cả env lẫn `secrets.env` đều có giá trị và env đang thắng — đổi
    /// env mà không có tác dụng là bẫy K28, UI cần cảnh báo.
    pub shadowed_by_env: bool,
}

/// `GET /api/secrets` — danh sách slot, không có giá trị.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct SecretsListResponse {
    /// Slot dẫn xuất từ cấu hình, sắp theo tên.
    pub slots: Vec<SecretSlotDto>,
}

/// `PUT /api/secrets/{name}` — giá trị mới + mật khẩu hiện tại (step-up, D19.5).
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct SecretPutRequest {
    /// Giá trị secret, chỉ đi qua request đúng một lần và không bao giờ được trả lại.
    pub value: String,
    /// Mật khẩu hiện tại để xác minh step-up.
    pub password: String,
}

/// `DELETE /api/secrets/{name}` — xoá giá trị khỏi `secrets.env`, cần step-up.
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct SecretDeleteRequest {
    /// Mật khẩu hiện tại để xác minh step-up.
    pub password: String,
}

/// Kết quả ghi/xoá secret — chỉ trạng thái, không giá trị.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct SecretMutateResponse {
    /// Đã ghi (hoặc xoá) thành công.
    pub ok: bool,
    /// Tên slot đã thao tác.
    pub name: String,
    /// Nguồn sau thao tác (`secrets_env` khi ghi thành công, `unset` khi không còn gì).
    pub source: String,
}

/// `POST /api/settings/test/{target}` — kết quả probe dùng chung với `bean doctor
/// --online` (M29 mục 8.1): cùng một nguồn sự thật `bean-settings::probe`.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct SettingsTestResponse {
    /// Target đã kiểm tra (`llm` | `voice` | `telegram` | `search`).
    pub target: String,
    /// `ok` | `warn` | `error`.
    pub level: String,
    /// Thông điệp đã redact (không secret, không URL chứa token).
    pub message: String,
    /// Gợi ý xử lý khi có vấn đề.
    pub hint: Option<String>,
}

/// `GET /api/settings/lan-access` — trạng thái truy cập mạng LAN (D21.x).
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct LanAccessDto {
    /// `"loopback"` (mặc định, chỉ máy local) hoặc `"lan"` (mở cho mạng nội bộ).
    pub mode: String,
    /// IPv4 LAN dò được trên máy server (UDP connect, không gửi packet), nếu có.
    pub lan_ip: Option<String>,
    /// Cổng HTTP hiện hành của server.
    pub port: u16,
    /// URL dùng khi bật LAN (`http://{lan_ip}:{port}`); `None` ở chế độ loopback.
    pub url: Option<String>,
}

/// `POST /api/settings/lan-access` — bật/tắt truy cập LAN (D21.x): yêu cầu mật
/// khẩu hiện tại (step-up như secrets D19.5).
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct LanAccessRequest {
    /// `true` = mở bind `0.0.0.0` + `public_origin` theo IP LAN; `false` = về loopback.
    pub enabled: bool,
    /// Mật khẩu hiện tại để xác minh step-up.
    pub password: String,
}

/// Kết quả ghi LAN access — trạng thái sau ghi (như GET) + cờ restart.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct LanAccessMutateResponse {
    /// Trạng thái LAN access sau khi ghi.
    pub access: LanAccessDto,
    /// `false` khi hot rebind (D21.7) áp dụng thành công — có hiệu lực ngay.
    /// `true` khi bind mới thất bại (listener cũ được khôi phục); cấu hình đã ghi
    /// đĩa và sẽ hiệu lực sau `scripts/beanctl restart`.
    pub restart_required: bool,
}

/// `GET /api/settings/host-mode` — trạng thái sandbox mode + step-up mật khẩu OS
/// (D22.2). Mode là khoá tầng B; sau toggle, mode được hot-swap qua watch cell
/// (D22.5b) — UI hiển thị banner `pending` từ cặp `mode`/`running_mode` chỉ khi
/// hot-swap không áp dụng được (restart_required).
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct HostModeDto {
    /// Mode ghi trên đĩa (sẽ hiệu lực): `"docker"` | `"host"`.
    pub mode: String,
    /// Mode tiến trình đang dùng (watch cell hiện hành — hot-swap D22.5b).
    pub running_mode: String,
    /// `true` khi Apply cần mật khẩu OS. Không xác định được trạng thái tài khoản
    /// (lệnh `passwd -S`/FFI lỗi) ⇒ `true` — fail-closed; máy không đặt mật khẩu
    /// tài khoản ⇒ `false`, bỏ qua step-up (máy cá nhân không khóa màn hình).
    pub os_password_required: bool,
    /// `mode != running_mode` — có thay đổi chưa áp dụng, cần restart Bean.
    pub pending: bool,
}

/// `POST /api/settings/host-mode` — bật/tắt host mode. `os_password` bắt buộc khi
/// GET trả `os_password_required = true` và request **có** ghi đĩa (khác mode
/// hiện tại); thiếu/sai → 401.
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct HostModeRequest {
    /// `true` = tắt sandbox, `run_shell` chạy trực tiếp trên máy; `false` = về
    /// sandbox cấu hình (`docker`/`host` tùy `security.sandbox.*`).
    pub enabled: bool,
    /// Mật khẩu tài khoản OS của tiến trình Bean (step-up D22.2). Không gửi khi
    /// máy không đặt mật khẩu.
    #[serde(default)]
    pub os_password: Option<String>,
}

/// Kết quả ghi host mode: mode mới trên đĩa + cờ restart. No-op (mode đĩa đã
/// bằng desired) → `restart_required = false`, không đụng mật khẩu.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct HostModeMutateResponse {
    /// Mode ghi trên đĩa sau khi POST.
    pub mode: String,
    /// `false` khi đã hot-swap cell nóng (D22.5b) — mode mới áp dụng NGAY cho
    /// mọi tool call sau đó; `true` khi không còn receiver (registry đã tháo) —
    /// cấu hình đã ghi đĩa, cần `scripts/beanctl restart` để mode mới chạy.
    pub restart_required: bool,
}

/// `GET /api/update/check` — kiểm tra bản mới trên GitHub Releases (M30) khi
/// người dùng bấm nút trong Cài đặt → Nâng cao. Chỉ hỏi, không tải/cài gì;
/// self-update chỉ qua CLI `bean update` (D23.6). Admin-only khi RBAC bật.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct UpdateCheckDto {
    /// Phiên bản binary đang chạy (`CARGO_PKG_VERSION`).
    pub current_version: String,
    /// Tag bản stable mới nhất, đã bỏ tiền tố `v` (ví dụ `0.2.0`) — đồng nhất
    /// với `current_version`; UI tự thêm `v` khi hiển thị.
    pub latest_version: String,
    /// `latest_version` so hơn `current_version` — đã so semver-đơn giản ở lõi.
    pub update_available: bool,
    /// Trang release trên GitHub để xem ghi chú đầy đủ.
    pub release_url: String,
    /// Ghi chú release (body, cắt ~1000 ký tự) — có thể rỗng.
    pub notes: String,
    /// Tên artifact cho nền tảng của server (ví dụ
    /// `bean-x86_64-unknown-linux-gnu.tar.gz`); `null` khi nền tảng chưa được
    /// build trong workflow — UI hiện cảnh báo phải tải tay.
    pub artifact: Option<String>,
}

// ───────────────── Web Push (VAPID) — thông báo khi tab đã đóng ─────────────

/// `GET /api/push/key` — public key VAPID (base64url, 65 byte uncompressed) để
/// trình duyệt gọi `pushManager.subscribe({ applicationServerKey })`. Đây là
/// giá trị công khai, không phải secret.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PushKeyResponse {
    /// Public key VAPID dạng base64url no-pad.
    pub public_key: String,
}

/// Cặp khóa ECDH của subscription do trình duyệt sinh (`subscription.keys` theo
/// chuẩn Push API).
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct PushKeysDto {
    /// Public key P-256 uncompressed của trình duyệt (base64url).
    pub p256dh: String,
    /// Auth secret 16 byte (base64url) cho HKDF của ECE.
    pub auth: String,
}

/// `POST /api/push/subscribe` — đăng ký subscription; đăng ký lại cùng endpoint
/// cập nhật key (UPSERT), số lỗi server-side được giữ nguyên.
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct PushSubscribeRequest {
    /// URL push service của trình duyệt (FCM/Mozilla autopush...). Chỉ nhận `https`.
    pub endpoint: String,
    /// Cặp khóa ECDH để mã hoá payload.
    pub keys: PushKeysDto,
}

/// `POST /api/push/unsubscribe` — gỡ một subscription theo endpoint.
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct PushUnsubscribeRequest {
    /// Endpoint đã đăng ký.
    pub endpoint: String,
}

/// Một subscription đã lưu (trạng thái runtime của server) cho UI hiển thị.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct PushSubscriptionDto {
    /// Định danh ngắn ổn định (hash SHA-256 của endpoint) — an toàn để hiển thị,
    /// không lộ URL subscription (chứa token định danh).
    pub label: String,
    /// User-Agent của trình duyệt lúc đăng ký (cắt ~200 ký tự).
    pub user_agent: String,
    /// Thời điểm đăng ký RFC3339 UTC.
    pub created_at: String,
    /// Số lần gửi lỗi liên tiếp; gửi thành công reset về 0.
    pub failure_count: u32,
}

/// `GET /api/push` — trạng thái Web Push + danh sách subscription đã đăng ký.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct PushStatusResponse {
    /// Khóa VAPID đã nạp/sinh được — `false` khi lỗi đĩa, UI sẽ tắt nút đăng ký.
    pub configured: bool,
    /// Public key VAPID (base64url); rỗng khi `configured = false`.
    pub public_key: String,
    /// Danh sách subscription, cũ nhất trước.
    pub subscriptions: Vec<PushSubscriptionDto>,
}

/// `POST /api/push/test` — gửi một thông báo thử tới mọi subscription.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct PushTestResponse {
    /// Số subscription nhận thành công.
    pub delivered: u32,
    /// Số subscription gửi lỗi (mạng/HTTP khác 2xx).
    pub failed: u32,
    /// Số subscription đã chết (404/410) và bị xoá khỏi store.
    pub removed: u32,
}
