use serde::{Deserialize, Serialize};
use ts_rs::TS;

// ---------------------------------------------------------------------------
// Bean Streamer — proxy signaling cho trang Camera (D33.8)
// ---------------------------------------------------------------------------

/// SDP offer do trình duyệt sinh, forward nguyên văn tới relay
/// `POST http://{streamer.http}/api/offer`.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct StreamerOfferRequest {
    /// Luôn `"offer"` — giá trị khác bị từ chối 400 ngay tại Bean, không rờ relay.
    #[serde(rename = "type")]
    #[ts(rename = "type")]
    pub kind: String,
    /// Nội dung SDP offer (văn bản).
    pub sdp: String,
    /// Camera muốn xem (`id` trong cameras.toml của relay); bỏ trống ⇒ camera
    /// đầu tiên (tương thích client cũ). Camera lạ ⇒ relay trả 404.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub camera: Option<String>,
}

/// SDP answer relay trả về sau khi nối camera; client đặt làm remote description.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct StreamerAnswerResponse {
    /// Luôn `"answer"` khi thành công.
    #[serde(rename = "type")]
    #[ts(rename = "type")]
    pub kind: String,
    /// Nội dung SDP answer (văn bản, kèm candidate của relay).
    pub sdp: String,
}

/// Một camera đã cấu hình phía relay, nguồn `GET /api/streamer/cameras`
/// (proxy cùng nguồn gốc qua Bean — relay vẫn không-auth, D33.8).
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct StreamerCameraInfo {
    /// Định danh ngắn (`id` trong cameras.toml) — client gửi lại trong offer.
    pub id: String,
    /// Tên hiển thị cho người dùng.
    pub name: String,
    /// Đang có phiên stream phục vụ (một slot mỗi camera) — camera khác vẫn xem được.
    pub active: bool,
}

/// `GET /api/streamer/cameras` — danh sách camera đã cấu hình phía relay.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct StreamerCamerasResponse {
    /// Camera theo thứ tự cấu hình trong cameras.toml của relay.
    pub cameras: Vec<StreamerCameraInfo>,
}

/// SDP offer do trình duyệt livestream sinh, forward nguyên văn tới bean-streamer
/// `POST http://{live.http}/api/live/offer`.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct LiveOfferRequest {
    /// Luôn `"offer"` — giá trị khác bị từ chối 400 ngay tại Bean.
    #[serde(rename = "type")]
    #[ts(rename = "type")]
    pub kind: String,
    /// Nội dung SDP offer (văn bản).
    pub sdp: String,
}

/// SDP answer bean-streamer trả về sau khi negotiate WebRTC offer; client đặt làm
/// remote description để bắt đầu gửi H.264 sendonly.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct LiveAnswerResponse {
    /// Luôn `"answer"` khi thành công.
    #[serde(rename = "type")]
    #[ts(rename = "type")]
    pub kind: String,
    /// Nội dung SDP answer (văn bản, kèm candidate của bean-streamer).
    pub sdp: String,
}

/// `GET /api/live/settings` — cờ cấu hình RTMPS của bean-streamer cho trang
/// Livestream (M36.1). Đọc env file của relay nên hoạt động cả khi relay tắt.
#[derive(Debug, Clone, Copy, Serialize, TS)]
#[ts(export)]
pub struct LiveRtmpSettingsResponse {
    /// Env của bean-streamer đã có `BEAN_LIVE_TIKTOK_RTMP_URL` khác rỗng —
    /// livestream có thể bắt đầu. Chỉ cờ trạng thái: giá trị URL (chứa stream
    /// key, D34.8) không bao giờ được trả về client.
    pub configured: bool,
}

/// `PUT /api/live/rtmp-url` — dán URL RTMPS (kèm stream key) ngay trên trang
/// Livestream thay vì sửa env file bằng tay. Admin + step-up mật khẩu (D19.5).
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct LiveRtmpUrlPutRequest {
    /// URL RTMPS đầy đủ kèm stream key (lấy từ TikTok LIVE Center…). Chỉ nhận
    /// `rtmp://` hoặc `rtmps://`; giá trị chỉ đi qua request đúng một lần và
    /// không bao giờ được log hay trả lại.
    pub url: String,
    /// Mật khẩu hiện tại để xác minh step-up.
    pub password: String,
}

/// Kết quả lưu URL RTMPS — chỉ trạng thái, không giá trị.
#[derive(Debug, Clone, Copy, Serialize, TS)]
#[ts(export)]
pub struct LiveRtmpUrlPutResponse {
    /// Đã ghi env của bean-streamer (atomic, 0600).
    pub ok: bool,
    /// Dịch vụ đã khởi động lại thành công (`streamerctl restart`) — URL mới có
    /// hiệu lực ngay. `false` khi môi trường không có systemd (instabox): URL
    /// vẫn đã lưu bền, cần `streamerctl restart` tay.
    pub restarted: bool,
}

// ──────────────── M37: sổ tài khoản mạng xã hội (domain marketing) ────────────────

/// Một tài khoản MXH — **không có trường secret nào**: token chỉ tồn tại trong
/// `secrets.env` (M29), `credential_env` là tên biến để admin biết token nằm
/// đâu (giá trị không bao giờ trả về client).
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct SocialAccountDto {
    pub id: i64,
    /// `x` | `facebook` | `tiktok` | `youtube` (`SOCIAL_PLATFORMS`).
    pub platform: String,
    /// Tên hiển thị, ví dụ "X chính thức".
    pub label: String,
    /// @handle hoặc id trang/tài khoản.
    pub handle: String,
    /// Tên biến token trong `secrets.env`.
    pub credential_env: String,
    /// Đích đăng riêng (tuỳ chọn); rỗng ⇒ preset của nền tảng.
    pub endpoint: String,
    /// Ghi chú vận hành.
    pub notes: String,
    /// Bật = tool publish được dùng tài khoản này.
    pub enabled: bool,
    /// `true` khi slot token trong `secrets.env` đã có giá trị (tài khoản sẵn
    /// sàng đăng). `false` ⇒ cần Kết nối OAuth hoặc dán token thủ công.
    pub has_token: bool,
    /// `true` khi đã lưu Client ID/Secret — đủ điều kiện mở luồng Kết nối OAuth.
    pub has_client: bool,
    /// RFC3339 UTC.
    pub created_at: String,
    /// RFC3339 UTC.
    pub updated_at: String,
}

/// `GET /api/social/accounts` — toàn bộ tài khoản, nhóm theo nền tảng do UI tự ghép.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct SocialAccountsListResponse {
    pub accounts: Vec<SocialAccountDto>,
}

/// `POST /api/social/accounts` — thêm tài khoản. Token/Client Secret chỉ đi qua
/// request đúng một lần, được ghi vào `secrets.env` rồi quên đi. Token được phép
/// bỏ trống — tài khoản tạo trước, kết nối OAuth sau từ danh sách.
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct SocialAccountCreateRequest {
    /// Nền tảng: một trong `SOCIAL_PLATFORMS`.
    pub platform: String,
    /// Tên hiển thị (1–120 ký tự).
    pub label: String,
    /// @handle hoặc id trang/tài khoản (tuỳ chọn, ≤ 120 ký tự).
    #[serde(default)]
    pub handle: String,
    /// Token truy cập của tài khoản (secret, ≤ 4096 ký tự); rỗng = chưa có.
    #[serde(default)]
    pub token: String,
    /// Client ID/App ID của app OAuth trên developer portal (≤ 512 ký tự,
    /// không khoảng trắng). Kết nối OAuth trong UI cần cặp này.
    #[serde(default)]
    pub client_id: String,
    /// Client Secret/App Secret (secret, ≤ 512 ký tự, không khoảng trắng).
    #[serde(default)]
    pub client_secret: String,
    /// Đích đăng riêng (tuỳ chọn, `http(s)://…`, ≤ 500 ký tự).
    #[serde(default)]
    pub endpoint: String,
    /// Ghi chú vận hành (tuỳ chọn, ≤ 500 ký tự, không chứa secret).
    #[serde(default)]
    pub notes: String,
    /// Mật khẩu hiện tại để xác minh step-up (D19.5).
    pub password: String,
}

/// `PATCH /api/social/accounts/:id` — sửa metadata/tật bật; `token` có mặt ⇒
/// ghi đè token hiện tại. `None` = giữ nguyên.
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct SocialAccountPatchRequest {
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub handle: Option<String>,
    /// Token mới (tuỳ chọn — chỉ khi cần đổi key).
    #[serde(default)]
    pub token: Option<String>,
    /// Client ID mới; chuỗi rỗng = xoá, `None` = giữ nguyên.
    #[serde(default)]
    pub client_id: Option<String>,
    /// Client Secret mới; chuỗi rỗng = xoá, `None` = giữ nguyên.
    #[serde(default)]
    pub client_secret: Option<String>,
    /// Đích đăng riêng; chuỗi rỗng = xoá (dùng preset).
    #[serde(default)]
    pub endpoint: Option<String>,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub enabled: Option<bool>,
    /// Mật khẩu hiện tại để xác minh step-up (D19.5).
    pub password: String,
}

/// `DELETE /api/social/accounts/:id` — xoá tài khoản (và token trong
/// `secrets.env`) sau step-up.
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct SocialAccountDeleteRequest {
    /// Mật khẩu hiện tại để xác minh step-up (D19.5).
    pub password: String,
}

/// `POST /api/social/oauth/start` — sinh URL ủy quyền OAuth 2.0 cho một tài
/// khoản (PKCE S256 khi nền tảng hỗ trợ). Chưa ghi gì vào `secrets.env` nên
/// không cần step-up; hoàn tất ở `complete` mới đòi mật khẩu.
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct SocialOauthStartRequest {
    /// ID tài khoản trong sổ.
    pub account_id: i64,
    /// Callback URI đã đăng ký **chính xác** ở developer portal của nền tảng.
    pub redirect_uri: String,
}

/// URL ủy quyền để admin mở trong trình duyệt; `expires_in` là TTL của phiên
/// chờ callback (dán muộn hơn phải bắt đầu lại).
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct SocialOauthStartResponse {
    pub authorize_url: String,
    pub expires_in: u64,
}

/// `POST /api/social/oauth/complete` — dán lại URL callback (có `?code=...`);
/// server đổi code lấy token, ghi vào `secrets.env` (token + refresh).
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct SocialOauthCompleteRequest {
    /// ID tài khoản đã bắt đầu luồng (phải khớp phiên `start`).
    pub account_id: i64,
    /// Nguyên văn URL callback trên thanh địa chỉ trình duyệt.
    pub callback_url: String,
    /// Mật khẩu hiện tại để xác minh step-up (D19.5) — bước này ghi secret.
    pub password: String,
}

/// Kết quả kết nối — không bao giờ trả lại giá trị token.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct SocialOauthCompleteResponse {
    /// Scope nền tảng cấp (chuỗi gốc, có thể rỗng).
    pub scope: String,
    /// Thời lượng token tính bằng giây; `0` khi nền tảng không báo.
    pub expires_in: u64,
}

/// `POST /api/social/oauth/refresh` — làm mới access token từ refresh token đã
/// lưu trong `secrets.env` (admin + step-up mật khẩu — bước này ghi secret).
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct SocialOauthRefreshRequest {
    /// ID tài khoản trong sổ cần làm mới token.
    pub account_id: i64,
    /// Mật khẩu hiện tại để xác minh step-up (D19.5).
    pub password: String,
}

/// Kết quả làm mới — không bao giờ trả lại giá trị token.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct SocialOauthRefreshResponse {
    /// Scope nền tảng cấp cho token mới (chuỗi gốc, có thể rỗng).
    pub scope: String,
    /// Thời lượng token mới tính bằng giây; `0` khi nền tảng không báo.
    pub expires_in: u64,
    /// `true` khi nền tảng trả refresh token mới (đã ghi đè slot `REFRESH`);
    /// `false` ⇒ giữ refresh token cũ (Google tái dùng).
    pub refresh_rotated: bool,
}

/// Kết quả tạo/sửa tài khoản — trả bản ghi mới nhất (không secret).
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct SocialAccountMutationResponse {
    pub account: SocialAccountDto,
}

/// Kết quả xoá tài khoản.
#[derive(Debug, Clone, Copy, Serialize, TS)]
#[ts(export)]
pub struct SocialDeleteResponse {
    pub ok: bool,
}

// ──────────────── M37 Phase 3: hàng đợi bài đăng mạng xã hội ──────────────

/// Một bài đăng trong hàng đợi (không có secret).
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct SocialPostDto {
    pub id: i64,
    pub account_id: i64,
    /// Nội dung bài đăng.
    pub text: String,
    /// Tiêu đề hiển thị trong UI (tuỳ chọn).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub title: Option<String>,
    /// `draft` | `queued` | `published` | `failed`.
    pub status: String,
    /// Thời gian đăng dự kiến, RFC3339 UTC.
    pub scheduled_at: String,
    /// Thời gian đã đăng thật, RFC3339 UTC (null nếu chưa đăng).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub published_at: Option<String>,
    /// ID bài đăng trên nền tảng (trả về sau khi đăng thành công).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub platform_post_id: Option<String>,
    /// Lỗi khi đăng thất bại.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub error: Option<String>,
    /// (D52.1) Đường dẫn media tương đối workspace — bắt buộc với TikTok (video).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub file_path: Option<String>,
    /// (D52.1) Lựa chọn TikTok đã lưu (privacy, toggles...); rỗng = mặc định an toàn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub tiktok_options: Option<serde_json::Value>,
    /// RFC3339 UTC.
    pub created_at: String,
    /// RFC3339 UTC.
    pub updated_at: String,
}

/// `GET /api/social/posts` — toàn bộ bài đăng trong hàng đợi.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct SocialPostsListResponse {
    pub posts: Vec<SocialPostDto>,
}

/// (D52.1) `GET /api/social/accounts/{id}/tiktok-creator-info` — thông tin
/// creator TikTok để UI dựng form đăng đúng UX TikTok yêu cầu cho app review.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct SocialTiktokCreatorInfoResponse {
    pub creator_username: String,
    pub creator_nickname: String,
    /// Giá trị privacy API chấp nhận cho tài khoản này.
    pub privacy_level_options: Vec<String>,
    /// `true` = platform đã khoá tính năng (UI không cho bật).
    pub comment_disabled: bool,
    pub duet_disabled: bool,
    pub stitch_disabled: bool,
    /// Thời lượng video tối đa (giây); `0` = API không trả.
    pub max_video_post_duration_sec: i64,
}

// ──────────────── M24: bản nháp marketing trong workspace ──────────────

/// Một bản nháp marketing do agent lưu qua tool `marketing_draft` — file
/// `drafts/<name>.md` trong workspace, chưa vào hàng đợi đăng. Không có secret.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct SocialWorkspaceDraftDto {
    /// Tên nháp **không đuôi `.md`** — khớp ràng buộc tên của `marketing_draft`
    /// (chữ/số ASCII, `-`, `_`, tối đa 80 byte); dùng làm path param khi đọc.
    pub name: String,
    /// Kích thước file (byte).
    pub size_bytes: u64,
}

/// `GET /api/social/drafts` — toàn bộ nháp `drafts/*.md` trong workspace.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct SocialDraftsListResponse {
    pub drafts: Vec<SocialWorkspaceDraftDto>,
}

/// `GET /api/social/drafts/:name` — nội dung văn bản của một bản nháp.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct SocialDraftContentResponse {
    pub name: String,
    /// Nội dung markdown; có thể bị cắt — xem `truncated`.
    pub content: String,
    /// `true` khi file dài hơn trần đọc và bị cắt ở ranh giới hiển thị.
    pub truncated: bool,
}

/// `POST /api/social/posts` — tạo bài đăng mới (draft).
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct SocialPostCreateRequest {
    /// ID tài khoản mạng xã hội (lấy từ /api/social/accounts).
    pub account_id: i64,
    /// Nội dung bài đăng (tối đa 2000 ký tự).
    pub text: String,
    /// Tiêu đề tuỳ chọn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub title: Option<String>,
    /// Thời gian đăng dự kiến, RFC3339 UTC.
    pub scheduled_at: String,
    /// (D52.1) Đường media tương đối workspace (bắt buộc với TikTok).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub file_path: Option<String>,
    /// (D52.1) Lựa chọn TikTok (privacy_level, toggles...). UI tự dựng từ creator-info.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub tiktok_options: Option<serde_json::Value>,
    /// Mật khẩu hiện tại để xác minh step-up (D19.5).
    pub password: String,
}

/// `PATCH /api/social/posts/:id` — sửa bài đăng (chỉ draft/failed).
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct SocialPostUpdateRequest {
    /// Đổi tài khoản đích (tuỳ chọn).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub account_id: Option<i64>,
    /// Tiêu đề mới (tuỳ chọn).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub title: Option<String>,
    /// Nội dung mới (tuỳ chọn; tối đa 2000 ký tự).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub text: Option<String>,
    /// Giờ đăng mới, RFC3339 UTC (tuỳ chọn).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub scheduled_at: Option<String>,
    /// (D52.1) Đường media mới, tương đối workspace (tuỳ chọn; `""` = bỏ media).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub file_path: Option<String>,
    /// (D52.1) Lựa chọn TikTok mới (tuỳ chọn; `{}` = về mặc định an toàn).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub tiktok_options: Option<serde_json::Value>,
    /// Mật khẩu hiện tại để xác minh step-up (D19.5).
    pub password: String,
}

/// `POST /api/social/posts/:id/approve` — duyệt bài (draft/failed → queued).
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct SocialPostApproveRequest {
    /// Mật khẩu hiện tại để xác minh step-up (D19.5).
    pub password: String,
}

/// Kết quả xoá bài đăng.
#[derive(Debug, Clone, Copy, Serialize, TS)]
#[ts(export)]
pub struct SocialPostDeleteResponse {
    pub ok: bool,
}
