//! Tool `marketing_publish` — đăng nội dung thật ra nền tảng (M24, M37).
//!
//! # Ba bất biến, tầng ngoài phải đúng trước
//!
//! 1. **Luôn `Dangerous`, khai cứng trong code** — không đọc mức rủi ro từ cấu hình.
//!    `Policy::decide` trả `allow_in_session = false` cho mức này (mục 7.2), nên không có
//!    "cho phép trong phiên" dù cấu hình có gì. Đăng bài là hành động **không hoàn tác**:
//!    xoá bài cũ không xoá được hậu quả (đã gửi đi, đã được thấy).
//! 2. **Chỉ khi đã cấu hình đủ** mới gọi mạng; thiếu endpoint/credential ⇒ chế độ stub
//!    trả thông báo rõ, tuyệt đối không gửi gì đi (như M22a).
//! 3. **Credential riêng** — `Config::validate_marketing` từ chối trùng với key LLM /
//!    search / Telegram, vì quyền "chỉ post" phải là credential riêng (D15.3).
//!
//! # Hai đường publish (M37)
//!
//! * `account_id = None` — đường **legacy** M24: endpoint + key từ `[marketing]`
//!   trong `bean.toml`, resolve lúc khởi động.
//! * `account_id = Some(id)` — đường **sổ tài khoản**: tài khoản lấy từ store
//!   (`social_accounts`), token resolve **lúc gọi tool** qua [`SecretStore`] —
//!   không cache vào struct — để token thêm qua UI sau khi bean start vẫn thấy
//!   được ngay. Đích đăng: `account.endpoint` > preset nền tảng (X, Facebook) >
//!   lỗi rõ ràng (TikTok/YouTube không có API thuần văn bản ⇒ phải đặt endpoint).

use std::borrow::Cow;
use std::sync::Arc;

use bean_memory::{SocialAccount, Store};
use bean_security::{FetchedPage, SafeHttpClient, SsrfError, redact_text_secrets};
use bean_tools::{Tool, ToolAccess, ToolCtx, ToolError};
use bean_types::config::{MARKETING_PUBLISH_TAG, MarketingConfig};
use bean_types::{Risk, ToolSpec};
use schemars::JsonSchema;
use secrecy::SecretString;
use serde::Deserialize;

/// Hành động trên bài đã đăng (M37.7): tạo mới (mặc định, hành vi cũ), sửa nội
/// dung, hoặc xoá bài.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PublishAction {
    /// Đăng bài mới (mặc định — hành vi `marketing_publish` từ M24/M37).
    #[default]
    Create,
    /// Sửa nội dung bài đã đăng (`post_id` bắt buộc). Chỉ nền tảng có preset
    /// lifecycle hỗ trợ: facebook (Graph `POST /{post-id}`), youtube (Data API
    /// `PUT /videos?part=snippet`).
    Edit,
    /// Xoá bài đã đăng (`post_id` bắt buộc). Hỗ trợ: facebook, youtube, x
    /// (`DELETE /2/tweets/{id}`).
    Delete,
}

/// Tham số của `marketing_publish`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MarketingPublishParams {
    /// Nội dung cần đăng (văn bản thuần). Đường upload dùng làm mô tả video.
    /// Bắt buộc cho `create`/`edit`; bỏ qua khi `delete`.
    #[serde(default)]
    pub text: String,
    /// Tiêu đề/bài viết, tuỳ nền tảng (bỏ trống nếu không dùng). Đường upload
    /// YouTube: thiếu tiêu đề thì lấy phần đầu của `text`.
    #[serde(default)]
    pub title: Option<String>,
    /// Đăng theo một tài khoản trong sổ (m37). Bỏ trống ⇒ dùng cấu hình
    /// `[marketing]` toàn cục. Chỉ tài khoản **đang bật** mới đăng được.
    #[serde(default)]
    pub account_id: Option<i64>,
    /// Đường dẫn file video trong workspace (tương đối). Có file ⇒ đường
    /// **resumable upload 2 bước** của YouTube (hiện chỉ youtube có preset);
    /// bỏ trống ⇒ đường text-only như cũ.
    #[serde(default)]
    pub file_path: Option<String>,
    /// Hành động: `create` (mặc định) | `edit` | `delete`. `edit`/`delete` cần
    /// `post_id` của bài đã đăng và chỉ chạy theo **preset** nền tảng (bỏ qua
    /// endpoint tuỳ chỉnh).
    #[serde(default)]
    pub action: PublishAction,
    /// ID của bài đã đăng (trả về từ lần `create` trước, ví dụ
    /// `pageid_postid` của Facebook, video id của YouTube). Bắt buộc khi
    /// `action` là `edit`/`delete`.
    #[serde(default)]
    pub post_id: Option<String>,
    /// (D52.1) Lựa chọn TikTok cho đường upload video (privacy, toggles thương
    /// mại). `None` ⇒ giữ mặc định an toàn `SELF_ONLY` như trước.
    #[serde(default)]
    pub tiktok_options: Option<TiktokPostOptions>,
}

/// Giá trị `privacy_level` TikTok chấp nhận (D52.1) — validate ở tầng nhập,
/// không để giá trị lạ đi tới API.
pub const TIKTOK_PRIVACY_LEVELS: [&str; 4] = [
    "PUBLIC_TO_EVERYONE",
    "MUTUAL_FOLLOW_FRIENDS",
    "SELF_ONLY",
    "FOLLOWER_OF_CREATOR",
];

/// (D52.1) Lựa chọn TikTok do **người dùng chọn qua UI** cho từng bài video —
/// không default cứng trong code: thiếu `privacy_level` vẫn là `SELF_ONLY` an toàn,
/// nhưng khi admin đã chọn thì tôn trọng lựa chọn đó.
#[derive(
    Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct TiktokPostOptions {
    /// `PUBLIC_TO_EVERYONE | MUTUAL_FOLLOW_FRIENDS | SELF_ONLY | FOLLOWER_OF_CREATOR`.
    #[serde(default)]
    pub privacy_level: Option<String>,
    /// Tắt bình luận (TikTok dùng cờ `disable_*`: `true` = tắt).
    #[serde(default)]
    pub disable_comment: bool,
    /// Tắt Duet.
    #[serde(default)]
    pub disable_duet: bool,
    /// Tắt Stitch.
    #[serde(default)]
    pub disable_stitch: bool,
    /// Công khai nội dung thương mại (brand toggle của chính creator).
    #[serde(default)]
    pub brand_content_toggle: bool,
    /// Nội dung thương mại do bên thứ ba đặt hàng (chỉ gửi khi bật).
    #[serde(default)]
    pub brand_content_commercially_third_party: bool,
}

impl TiktokPostOptions {
    /// Parse + validate JSON lưu trong cột `social_posts.tiktok_options`.
    /// `null`/`{}` ⇒ `None` (mặc định an toàn); sai field hoặc `privacy_level`
    /// lạ ⇒ `Err` với thông báo hiển thị được.
    ///
    /// # Errors
    /// JSON có field lạ hoặc `privacy_level` không thuộc [`TIKTOK_PRIVACY_LEVELS`].
    pub fn from_json(value: &serde_json::Value) -> Result<Option<Self>, String> {
        match value {
            serde_json::Value::Null => Ok(None),
            serde_json::Value::Object(map) if map.is_empty() => Ok(None),
            serde_json::Value::Object(_) => {
                let options: Self = serde_json::from_value(value.clone())
                    .map_err(|error| format!("tiktok_options không hợp lệ: {error}"))?;
                if let Some(privacy) = &options.privacy_level
                    && !TIKTOK_PRIVACY_LEVELS.contains(&privacy.as_str())
                {
                    return Err(format!(
                        "privacy_level `{privacy}` không hợp lệ — chọn một trong: {}",
                        TIKTOK_PRIVACY_LEVELS.join(", ")
                    ));
                }
                Ok(Some(options))
            }
            _ => Err("tiktok_options phải là object".into()),
        }
    }
}

/// Thông tin creator TikTok (D52.1) — UI dùng để dựng form đăng đúng UX TikTok
/// yêu cầu cho app review: nickname, các privacy được phép, toggles bị platform
/// khoá, thời lượng video tối đa.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct TiktokCreatorInfo {
    #[serde(default)]
    pub creator_username: String,
    #[serde(default)]
    pub creator_nickname: String,
    #[serde(default)]
    pub privacy_level_options: Vec<String>,
    #[serde(default)]
    pub comment_disabled: bool,
    #[serde(default)]
    pub duet_disabled: bool,
    #[serde(default)]
    pub stitch_disabled: bool,
    #[serde(default)]
    pub max_video_post_duration_sec: i64,
}

/// Trần độ dài nội dung đăng (ký tự) — nhiều nền tảng chặn bài quá dài.
const MAX_TEXT_CHARS: usize = 3_000;

/// Trần byte của file upload video: đọc nguyên file vào bộ nhớ (đơn giản, đủ
/// cho video ngắn) — file lớn hơn bị từ chối trước khi đọc.
pub const MAX_UPLOAD_BYTES: usize = 256 * 1024 * 1024;

/// Lỗi khi đăng nội dung.
#[derive(Debug, thiserror::Error)]
pub enum PublishError {
    /// Chưa cấu hình endpoint/credential — tool ở **chế độ stub**, không gọi mạng.
    #[error("chưa cấu hình [marketing].base_url hoặc biến credential")]
    NotConfigured,
    /// Tài khoản không tồn tại trong sổ hoặc đang tắt.
    #[error("tài khoản id={0} không có trong sổ hoặc đang tắt — dùng social_accounts_list để xem")]
    AccountNotFound(i64),
    /// Biến token của tài khoản chưa có giá trị trong `secrets.env`/env.
    #[error("chưa có token cho biến `{0}` — admin thêm token qua UI Marketing")]
    MissingToken(String),
    /// Tài khoản Facebook thiếu handle/id trang cho Graph API.
    #[error("tài khoản facebook cần handle hoặc ID trang — sửa tài khoản trong UI Marketing")]
    MissingHandle,
    /// Nền tảng không có API thuần văn bản sẵn (TikTok, YouTube) và chưa đặt endpoint.
    #[error(
        "nền tảng `{platform}` không có API thuần văn bản sẵn — hãy đặt đích đăng riêng cho tài khoản (proxy/Zapier nhận POST JSON)"
    )]
    NoEndpoint {
        /// Nền tảng thiếu đích đăng.
        platform: String,
    },
    /// Nội dung vượt quá giới hạn ký tự của nền tảng — tool từ chối ngay, không gọi mạng.
    #[error(
        "nội dung quá dài cho nền tảng `{platform}`: {actual} ký tự (giới hạn {limit}) — hãy cắt ngắn trước khi đăng"
    )]
    TextTooLong {
        /// Nền tảng bị vượt giới hạn.
        platform: String,
        /// Giới hạn ký tự của nền tảng.
        limit: usize,
        /// Độ dài thực tế của nội dung (ký tự).
        actual: usize,
    },
    /// Lỗi HTTP/SSRF đã lọc (không chứa token).
    #[error("{0}")]
    Http(#[from] SsrfError),
    /// Nền tảng trả HTTP kèm chi tiết (problem+json của X, Graph API của
    /// Facebook) — chi tiết đã redact và cắt ngắn để admin biết lý do bài bị từ chối.
    #[error("máy chủ trả HTTP {status}: {detail}")]
    HttpStatus {
        /// Mã trạng thái HTTP.
        status: u16,
        /// Chi tiết lỗi từ nền tảng (đã redact, tối đa [`MAX_ERROR_DETAIL_CHARS`] ký tự).
        detail: String,
    },
    /// Response không phải UTF-8.
    #[error("response publish không phải UTF-8")]
    NotUtf8,
    /// Lỗi đọc sổ tài khoản từ store.
    #[error("lỗi đọc sổ tài khoản: {0}")]
    Store(String),
    /// Nền tảng không có đường upload video (hiện chỉ youtube và tiktok có
    /// preset) — hoặc upload với đường legacy không có sổ tài khoản.
    #[error(
        "nền tảng `{platform}` chưa hỗ trợ upload file — hiện chỉ youtube và tiktok có đường upload"
    )]
    UploadUnsupported {
        /// Nền tảng bị từ chối upload.
        platform: String,
    },
    /// Phản hồi khởi tạo upload TikTok thiếu `data.upload_url`/`data.publish_id`
    /// — thường do token không đúng quyền hoặc app TikTok chưa được duyệt.
    #[error(
        "phản hồi khởi tạo upload TikTok thiếu upload_url/publish_id — kiểm tra token và trạng thái ứng dụng TikTok"
    )]
    UploadInitInvalid,
    /// File video vượt trần [`MAX_UPLOAD_BYTES`] — tool đọc nguyên file vào bộ
    /// nhớ nên phải chặn trước.
    #[error("file video quá lớn: {size} byte (giới hạn {limit} byte)")]
    FileTooLarge {
        /// Kích thước thực tế (byte).
        size: usize,
        /// Trần cho phép (byte).
        limit: usize,
    },
    /// `action = edit/delete` nhưng thiếu `post_id` — tool từ chối trước khi
    /// gọi mạng (nền tảng không đoán được ý người dùng).
    #[error("thiếu post_id của bài đã đăng — lấy từ phản hồi của lần đăng trước")]
    PostIdRequired,
    /// `post_id` chứa ký tự không hợp lệ — chặn trước khi nối vào URL (phòng
    /// thủ: post_id là đầu vào của model, không được chứa ký tự URL/path).
    #[error("post_id chỉ được chứa chữ, số, `_` và `-` (tối đa 128 ký tự): `{0}`")]
    PostIdInvalid(String),
    /// Nền tảng/chế độ không có đường sửa bài: x không có API edit công khai,
    /// tiktok không cho sửa bài qua API, và endpoint tuỳ chỉnh/legacy là đích
    /// proxy text không biết lifecycle.
    #[error("nền tảng `{platform}` chưa hỗ trợ sửa bài — hiện chỉ facebook và youtube có preset")]
    EditUnsupported {
        /// Nền tảng/chế độ bị từ chối.
        platform: String,
    },
    /// Nền tảng/chế độ không có đường xoá bài (tiktok không cho xoá qua API;
    /// endpoint tuỳ chỉnh/legacy là đích proxy text không biết lifecycle).
    #[error(
        "nền tảng `{platform}` chưa hỗ trợ xoá bài — hiện chỉ facebook, youtube và x có preset"
    )]
    DeleteUnsupported {
        /// Nền tảng/chế độ bị từ chối.
        platform: String,
    },
    /// (D52.1) Endpoint creator-info chỉ tồn tại cho TikTok.
    #[error("creator info chỉ hỗ trợ nền tảng `tiktok`, không phải `{platform}`")]
    CreatorInfoUnsupported {
        /// Nền tảng được hỏi.
        platform: String,
    },
    /// (D52.1) Không đọc được file media trong workspace khi worker hàng đợi đăng.
    #[error("không đọc được file `{path}` trong workspace: {detail}")]
    FileUnreadable {
        /// Đường dẫn tương đối workspace.
        path: String,
        /// Chi tiết lỗi I/O (đã qua path jail, không chứa đường tuyệt đối).
        detail: String,
    },
}

impl PublishError {
    /// Chuỗi ghi vào trường `error` của bài đăng: `[mã] thông báo`. Mã ngắn,
    /// ổn định để UI hiển thị thay thông báo dài (ví dụ `http_403`,
    /// `missing_token`) — hợp đồng hiển thị giữa bean-marketing và UI, UI rút
    /// mã bằng tiền tố `[...]` chứ không parse văn bản tự do.
    pub fn tagged(&self) -> String {
        format!("[{}] {}", self.code(), self)
    }

    /// Mã lỗi ngắn, ổn định (xem [`PublishError::tagged`]).
    fn code(&self) -> Cow<'_, str> {
        match self {
            Self::NotConfigured => Cow::Borrowed("not_configured"),
            Self::AccountNotFound(_) => Cow::Borrowed("account_not_found"),
            Self::MissingToken(_) => Cow::Borrowed("missing_token"),
            Self::MissingHandle => Cow::Borrowed("missing_handle"),
            Self::NoEndpoint { .. } => Cow::Borrowed("no_endpoint"),
            Self::TextTooLong { .. } => Cow::Borrowed("text_too_long"),
            Self::Http(_) => Cow::Borrowed("http_error"),
            Self::HttpStatus { status, .. } => Cow::Owned(format!("http_{status}")),
            Self::NotUtf8 => Cow::Borrowed("not_utf8"),
            Self::Store(_) => Cow::Borrowed("store_error"),
            Self::UploadUnsupported { .. } => Cow::Borrowed("upload_unsupported"),
            Self::UploadInitInvalid => Cow::Borrowed("upload_init_invalid"),
            Self::FileTooLarge { .. } => Cow::Borrowed("file_too_large"),
            Self::PostIdRequired => Cow::Borrowed("post_id_required"),
            Self::PostIdInvalid(_) => Cow::Borrowed("post_id_invalid"),
            Self::EditUnsupported { .. } => Cow::Borrowed("edit_unsupported"),
            Self::DeleteUnsupported { .. } => Cow::Borrowed("delete_unsupported"),
            Self::CreatorInfoUnsupported { .. } => Cow::Borrowed("creator_info_unsupported"),
            Self::FileUnreadable { .. } => Cow::Borrowed("file_unreadable"),
        }
    }
}

/// Kiểm tra `post_id` từ model trước khi nối vào URL của nền tảng: chỉ chữ,
/// số, `_` và `-` (đủ cho Facebook `pageid_postid`, YouTube video id, X tweet
/// id); giới hạn chiều dài phòng post_id khổng lồ làm phình URL. Đây là rào
/// chắn ký tự — không phải kiểm tra bài tồn tại (nền tảng tự trả lỗi 404).
fn validate_post_id(post_id: &str) -> Result<(), PublishError> {
    let id = post_id.trim();
    if id.is_empty()
        || id.chars().count() > MAX_POST_ID_CHARS
        || !id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return Err(PublishError::PostIdInvalid(id.to_string()));
    }
    Ok(())
}

/// Trần chiều dài `post_id` (ký tự) — ID thực tế ngắn nhất là YouTube 11 ký tự.
const MAX_POST_ID_CHARS: usize = 128;

/// Thông báo khi chưa cấu hình — nói rõ **chưa có gì được đăng**.
const STUB_NOTICE: &str = "\
CHƯA CẤU HÌNH: chưa có gì được đăng cả. Có hai cách: (1) đặt [marketing].base_url và \
biến môi trường [marketing].api_key_env trong bean.toml, hoặc (2) nhờ admin thêm tài \
khoạn vào sổ tài khoản mạng xã hội (UI Marketing) rồi dùng account_id.";

/// Trần ký tự của chi tiết lỗi nhúng vào [`PublishError::HttpStatus`] — chi tiết
/// chỉ để người đọc, trần này giữ bản ghi `post.error` gọn trong bảng.
const MAX_ERROR_DETAIL_CHARS: usize = 300;

/// Chuyển lỗi HTTP của client an toàn thành [`PublishError`]: khi nền tảng trả
/// kèm body lỗi (problem+json của X, Graph API của Facebook) thì tách chi tiết
/// để hiện ra cho người dùng; còn lại giữ nguyên [`PublishError::Http`].
fn describe_publish_http(error: SsrfError) -> PublishError {
    if let SsrfError::HttpStatus {
        status,
        body: Some(body),
    } = &error
        && let Some(detail) = error_detail(body)
    {
        return PublishError::HttpStatus {
            status: *status,
            detail,
        };
    }
    PublishError::Http(error)
}

/// Trích chi tiết lỗi từ body phản hồi của nền tảng: problem+json (`detail` →
/// `title`), Graph API (`error.message`), mảng lỗi v1.1 (`errors[0].message`),
/// hoặc chuỗi thô đọc được. Chuỗi kết quả đã redact token-shaped text và nén
/// khoảng trắng. JSON không có trường lỗi quen thuộc ⇒ `None` (không đoán mò).
pub(crate) fn error_detail(body: &str) -> Option<String> {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return None;
    }
    let raw = match serde_json::from_str::<serde_json::Value>(trimmed) {
        Ok(value) => json_error_detail(&value)?,
        Err(_) => trimmed.to_string(),
    };
    let compact = redact_text_secrets(&raw)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if compact.is_empty() {
        None
    } else {
        Some(truncate_chars(&compact, MAX_ERROR_DETAIL_CHARS))
    }
}

/// Lấy trường lỗi quen thuộc từ JSON của nền tảng; `None` khi không nhận dạng được.
fn json_error_detail(value: &serde_json::Value) -> Option<String> {
    value
        .get("detail")
        .and_then(serde_json::Value::as_str)
        .or_else(|| value.get("title").and_then(serde_json::Value::as_str))
        .or_else(|| {
            value
                .pointer("/error/message")
                .and_then(serde_json::Value::as_str)
        })
        .or_else(|| {
            value
                .pointer("/errors/0/message")
                .and_then(serde_json::Value::as_str)
        })
        .map(str::to_owned)
        .filter(|text| !text.trim().is_empty())
}

/// Cắt chuỗi ở ranh giới ký tự UTF-8, thêm `…` khi bị cắt.
pub(crate) fn truncate_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let cut: String = text.chars().take(max).collect();
    format!("{cut}…")
}

/// Giới hạn độ dài nội dung đăng theo từng nền tảng (số ký tự) — dùng để
/// từ chối ngay trước khi gọi mạng, không tốn lượt API.
///
/// Các con số tham khảo 2026 (nền tảng có thể thay đổi; bean chỉ dùng preset
/// thông thường, nền tảng vẫn tự chặn bài quá dài và trả lỗi về):
/// - facebook: 63.206 ký tự (bài văn bản trên trang)
/// - tiktok: 2.200 ký tự (nếu nền tảng hỗ trợ post text — hiện chủ yếu là video)
/// - youtube: mô tả 5.000 ký tự (tiêu đề 100, dùng `title` nếu có)
/// - x: 280 ký tự (tài khoản thường; X Premium 2.500 — bean coi là 280)
fn validate_text_for_platform(platform: &str, text: &str) -> Result<(), PublishError> {
    let len = text.chars().count();
    let (limit, _label) = match platform {
        "facebook" => (63_206, "bài đăng Facebook"),
        "tiktok" => (2_200, "bài đăng TikTok"),
        "youtube" => (5_000, "mô tả YouTube"),
        "x" => (280, "bài đăng X"),
        _ => return Ok(()), // nền tảng chưa có preset ⇒ để nền tảng tự chặn
    };
    if len > limit {
        return Err(PublishError::TextTooLong {
            platform: platform.to_string(),
            limit,
            actual: len,
        });
    }
    Ok(())
}

/// Preset đích đăng cho nền tảng: `(URL, trường nội dung JSON)`.
///
/// # Mien phi va dieu kien API (2026)
/// - facebook: Graph API /v21.0/{page-id}/feed — mien phi, nhung can Facebook
///   Developer app da duoc duyet quyen pages_manage_posts + pages_show_list,
///   va handle phai la ID trang (page ID), khong phai username.
/// - tiktok: Open API /v2/post/publish/video/init/ — chi upload video,
///   khong don gian la post text. Can TikTok developer app da duyet, free tier
///   rat han che (hang chuc video/ngay). De post text/image can API khac.
/// - youtube: Data API v3 /v3/videos — mien phi 10.000 quota/ngay,
///   nhung endpoint nay dang cho upload video (multipart), khong phai post
///   text thuan. De post bai cong dong (community post) can API khac.
///
/// Nen tai tam chua co preset van co the dung account.endpoint (proxy/Zapier/Make)
/// thay vi preset.
fn platform_preset(platform: &str, handle: &str) -> Result<(String, String), PublishError> {
    match platform {
        "x" => Ok(("https://api.x.com/2/tweets".into(), "text".into())),
        "facebook" => {
            if handle.trim().is_empty() {
                Err(PublishError::MissingHandle)
            } else {
                Ok((
                    format!("https://graph.facebook.com/v21.0/{}/feed", handle.trim()),
                    "message".into(),
                ))
            }
        }
        "tiktok" => Ok((
            "https://open.tiktokapis.com/v2/post/publish/video/init/".into(),
            "text".into(),
        )),
        "youtube" => Ok((
            "https://youtube.googleapis.com/youtube/v3/videos".into(),
            "text".into(),
        )),
        other => Err(PublishError::NoEndpoint {
            platform: other.to_string(),
        }),
    }
}

/// URL khởi tạo resumable upload của YouTube Data API v3 — hằng số trong code
/// (không phải đầu vào người dùng), vẫn qua rào SSRF của `SafeHttpClient`.
const YOUTUBE_UPLOAD_INIT_URL: &str =
    "https://www.googleapis.com/upload/youtube/v3/videos?uploadType=resumable&part=snippet,status";

/// URL sửa snippet video YouTube Data API v3 (`action = edit`) — `id` nằm trong
/// body JSON nên URL không chứa dữ liệu của model.
const YOUTUBE_EDIT_URL: &str = "https://youtube.googleapis.com/youtube/v3/videos?part=snippet";

/// `post_id` bắt buộc cho `action = edit/delete` — trim rồi kiểm rào chắn ký tự.
fn required_post_id(params: &MarketingPublishParams) -> Result<&str, PublishError> {
    let post_id = params
        .post_id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .ok_or(PublishError::PostIdRequired)?;
    validate_post_id(post_id)?;
    Ok(post_id)
}

/// Trần ký tự tiêu đề video của YouTube — dùng khi cắt `text` làm tiêu đề mặc định.
const YOUTUBE_TITLE_MAX_CHARS: usize = 100;

/// Tiêu đề video YouTube: `title` nếu có,otherwise phần đầu của `text` (cắt
/// theo ký tự, không `…` — trần 100 ký tự của YouTube là cứng).
fn youtube_title(params: &MarketingPublishParams) -> String {
    params
        .title
        .as_deref()
        .map(str::trim)
        .filter(|title| !title.is_empty())
        .map_or_else(
            || params.text.chars().take(YOUTUBE_TITLE_MAX_CHARS).collect(),
            str::to_string,
        )
}

/// Body metadata của bước khởi tạo resumable upload YouTube: `text` là mô tả,
/// `title` (hoặc phần đầu `text`) là tiêu đề bắt buộc của API.
fn youtube_init_body(params: &MarketingPublishParams) -> serde_json::Value {
    serde_json::json!({
        "snippet": { "title": youtube_title(params), "description": params.text },
        // Mặc định an toàn: video vào chế độ private — admin xem/đổi trạng thái
        // trong YouTube Studio thay vì bean tự công khai video không hoàn tác.
        "status": { "privacyStatus": "private" }
    })
}

/// Content-Type video theo đuôi file (YouTube chấp nhận các container phổ biến);
/// đuôi lạ/không có ⇒ `video/mp4` (đuôi phổ biến nhất, nền tảng tự từ chối nếu sai).
fn video_content_type(path: &str) -> &'static str {
    let extension = path
        .rsplit('.')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    match extension.as_str() {
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "mkv" => "video/x-matroska",
        "avi" => "video/x-msvideo",
        "m4v" => "video/x-m4v",
        "mpg" | "mpeg" => "video/mpeg",
        _ => "video/mp4",
    }
}

/// URL khởi tạo upload video TikTok Content Posting API v2 — hằng số trong code
/// (không phải đầu vào người dùng), vẫn qua rào SSRF của `SafeHttpClient`.
const TIKTOK_INIT_URL: &str = "https://open.tiktokapis.com/v2/post/publish/video/init/";

/// URL hỏi trạng thái xử lý video sau khi upload xong (TikTok xử lý bất đồng bộ).
const TIKTOK_STATUS_URL: &str = "https://open.tiktokapis.com/v2/post/publish/status/fetch/";

/// (D52.1) Endpoint creator-info — UI gọi để dựng form đăng đúng UX TikTok yêu cầu.
const TIKTOK_CREATOR_INFO_URL: &str =
    "https://open.tiktokapis.com/v2/post/publish/creator_info/query/";

/// Trần byte upload TikTok một chunk: FILE_UPLOAD một chunk giới hạn 64MB —
/// đa chunk (PULL_FROM_URL/multi-chunk) chưa làm ở v1, vượt trần bị từ chối.
pub const TIKTOK_MAX_UPLOAD_BYTES: usize = 64 * 1024 * 1024;

/// Body metadata của bước khởi tạo upload TikTok: tiêu đề từ `title`/`text`,
/// `privacy_level` theo lựa chọn của admin qua UI (D52.1) — fallback `SELF_ONLY`
/// khi không có lựa chọn (chỉ chính người dùng xem được, sandbox không bao giờ
/// tự công khai video khi không được yêu cầu).
fn tiktok_init_body(params: &MarketingPublishParams, video_size: usize) -> serde_json::Value {
    let options = params.tiktok_options.as_ref();
    let mut post_info = serde_json::json!({
        "title": youtube_title(params),
        "privacy_level": options
            .and_then(|o| o.privacy_level.clone())
            .filter(|level| TIKTOK_PRIVACY_LEVELS.contains(&level.as_str()))
            .unwrap_or_else(|| "SELF_ONLY".to_string())
    });
    if let Some(options) = options {
        // TikTok dùng cờ `disable_*` / `brand_*` — chỉ gửi khi bật để giữ body gọn.
        if options.disable_comment {
            post_info["disable_comment"] = serde_json::Value::Bool(true);
        }
        if options.disable_duet {
            post_info["disable_duet"] = serde_json::Value::Bool(true);
        }
        if options.disable_stitch {
            post_info["disable_stitch"] = serde_json::Value::Bool(true);
        }
        if options.brand_content_toggle {
            post_info["brand_content_toggle"] = serde_json::Value::Bool(true);
        }
        if options.brand_content_commercially_third_party {
            post_info["brand_content_commercially_third_party"] = serde_json::Value::Bool(true);
        }
    }
    serde_json::json!({
        "post_info": post_info,
        "source_info": {
            "source": "FILE_UPLOAD",
            "video_size": video_size,
            "chunk_size": video_size,
            "total_chunk_count": 1
        }
    })
}

/// Đường upload YouTube (resumable 2 bước): init nhận URL phiên từ header
/// `Location`, rồi PUT nguyên file. Trần đã bị chặn ở tầng tool — kiểm lại
/// phòng đường gọi trực tiếp.
async fn upload_youtube(
    http: &Arc<dyn BearerPoster>,
    params: &MarketingPublishParams,
    token: &SecretString,
    media: UploadMedia,
) -> Result<String, PublishError> {
    if media.bytes.len() > MAX_UPLOAD_BYTES {
        return Err(PublishError::FileTooLarge {
            size: media.bytes.len(),
            limit: MAX_UPLOAD_BYTES,
        });
    }
    let upload_url = http
        .post_bearer_resumable(YOUTUBE_UPLOAD_INIT_URL, &youtube_init_body(params), token)
        .await
        .map_err(describe_publish_http)?;
    let page = http
        .put_bearer_binary(
            &upload_url,
            media.bytes,
            video_content_type(&media.path),
            token,
        )
        .await
        .map_err(describe_publish_http)?;
    String::from_utf8(page.body).map_err(|_| PublishError::NotUtf8)
}

/// Đường upload TikTok (FILE_UPLOAD một chunk): init trả `upload_url` trong
/// **body JSON** (khác YouTube trả qua header `Location`), PUT bắt buộc kèm
/// `Content-Range`, sau đó hỏi trạng thái xử lý một lần — lỗi hỏi trạng thái
/// không làm hỏng kết quả vì file đã upload xong.
async fn upload_tiktok(
    http: &Arc<dyn BearerPoster>,
    params: &MarketingPublishParams,
    token: &SecretString,
    media: UploadMedia,
) -> Result<String, PublishError> {
    if media.bytes.len() > TIKTOK_MAX_UPLOAD_BYTES {
        return Err(PublishError::FileTooLarge {
            size: media.bytes.len(),
            limit: TIKTOK_MAX_UPLOAD_BYTES,
        });
    }
    let page = http
        .post_bearer(
            TIKTOK_INIT_URL,
            &tiktok_init_body(params, media.bytes.len()),
            token,
        )
        .await
        .map_err(describe_publish_http)?;
    let init: serde_json::Value =
        serde_json::from_slice(&page.body).map_err(|_| PublishError::UploadInitInvalid)?;
    let upload_url = init
        .pointer("/data/upload_url")
        .and_then(serde_json::Value::as_str)
        .ok_or(PublishError::UploadInitInvalid)?;
    let publish_id = init
        .pointer("/data/publish_id")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default();
    http.put_bearer_binary_with_range(
        upload_url,
        media.bytes,
        video_content_type(&media.path),
        token,
    )
    .await
    .map_err(describe_publish_http)?;
    // TikTok xử lý video sau khi nhận — hỏi một lần để model biết trạng thái;
    // lỗi ở đây chỉ là không biết được trạng thái, không phải upload thất bại.
    let status = match http
        .post_bearer(
            TIKTOK_STATUS_URL,
            &serde_json::json!({ "publish_id": publish_id }),
            token,
        )
        .await
    {
        Ok(page) => String::from_utf8(page.body)
            .map_err(|_| PublishError::NotUtf8)
            .unwrap_or_default(),
        Err(error) => format!("(không hỏi được trạng thái: {error})"),
    };
    Ok(format!(
        "Đã upload video lên TikTok (publish_id: {publish_id}). Trạng thái: {status}"
    ))
}

/// File media đọc sẵn từ workspace cho đường upload. Tool đọc qua path jail
/// (`ToolCtx.workspace`) rồi đưa bytes vào đây — client không đụng đĩa nên dễ test.
#[derive(Debug, Clone)]
pub struct UploadMedia {
    /// Đường dẫn tương đối workspace — chỉ dùng để chọn Content-Type theo đuôi.
    pub path: String,
    /// Nội dung file.
    pub bytes: Vec<u8>,
}

/// Resolve token của một biến secret **tại thời điểm gọi**: ưu tiên biến môi
/// trường tiến trình, sau đó `secrets.env` (thứ tự D19.3). Bean-marketing phụ
/// thuộc vào **abstraction này** chứ không vào kho secret cụ thể (DIP) — runner
/// (crate `bean`) cắm cách đọc của mình vào.
pub type TokenResolver = Arc<dyn Fn(&str) -> Option<SecretString> + Send + Sync>;

/// Điểm cắm HTTP cho publish (DIP): production cắm [`SafeHttpClient`], test tích hợp
/// cắm bản giả. Cần seam này vì SSRF của client thật **chủ ý** chặn loopback —
/// wiremock không thể đứng sau đường HTTP thật (đó là đúng thiết kế, mục 15.5).
#[async_trait::async_trait]
pub trait BearerPoster: Send + Sync {
    /// `POST` JSON kèm `Authorization: Bearer`, trả nguyên trang phản hồi.
    ///
    /// # Errors
    /// Tuỳ cài đặt — bản production trả [`SsrfError`] (URL/SSRF/HTTP/timeout).
    async fn post_bearer(
        &self,
        url: &str,
        payload: &serde_json::Value,
        token: &SecretString,
    ) -> Result<FetchedPage, SsrfError>;

    /// Bước 1 resumable upload: `POST` metadata JSON, trả URL phiên upload từ
    /// header `Location`. Mặc định: seam này không hỗ trợ upload (`SsrfError::
    /// UploadNotSupported`) — bản giả test cũ chỉ cần cài `post_bearer` như trước;
    /// production ([`SafePoster`]) và bản giả upload cài đè.
    async fn post_bearer_resumable(
        &self,
        _url: &str,
        _payload: &serde_json::Value,
        _token: &SecretString,
    ) -> Result<String, SsrfError> {
        Err(SsrfError::UploadNotSupported)
    }

    /// Bước 2 resumable upload: `PUT` body nhị phân kèm Content-Type.
    /// Mặc định: như trên — không hỗ trợ.
    async fn put_bearer_binary(
        &self,
        _url: &str,
        _body: Vec<u8>,
        _content_type: &str,
        _token: &SecretString,
    ) -> Result<FetchedPage, SsrfError> {
        Err(SsrfError::UploadNotSupported)
    }

    /// `PUT` body nhị phân kèm `Content-Range` tự tính (TikTok FILE_UPLOAD một
    /// chunk yêu cầu header này). Mặc định: như trên — không hỗ trợ.
    async fn put_bearer_binary_with_range(
        &self,
        _url: &str,
        _body: Vec<u8>,
        _content_type: &str,
        _token: &SecretString,
    ) -> Result<FetchedPage, SsrfError> {
        Err(SsrfError::UploadNotSupported)
    }

    /// Sửa bài đã đăng: `PUT` JSON kèm Bearer (YouTube Data API `PUT /videos`).
    /// Mặc định: seam này không hỗ trợ lifecycle (`SsrfError::MethodNotSupported`)
    /// — bản giả test cũ chỉ cần cài `post_bearer` như trước; production
    /// ([`SafePoster`]) và bản giả lifecycle cài đè.
    async fn put_bearer_json(
        &self,
        _url: &str,
        _payload: &serde_json::Value,
        _token: &SecretString,
    ) -> Result<FetchedPage, SsrfError> {
        Err(SsrfError::MethodNotSupported)
    }

    /// Xoá bài đã đăng: `DELETE` kèm Bearer (Graph API `DELETE /{post-id}`,
    /// X `DELETE /2/tweets/{id}`). Mặc định: như trên — không hỗ trợ.
    async fn delete_bearer(
        &self,
        _url: &str,
        _token: &SecretString,
    ) -> Result<FetchedPage, SsrfError> {
        Err(SsrfError::MethodNotSupported)
    }

    /// `GET` JSON kèm Bearer (YouTube Data API — `live_chat_read`). Mặc định:
    /// seam này không hỗ trợ — bản giả test cũ chỉ cần cài `post_bearer`.
    async fn get_bearer(
        &self,
        _url: &str,
        _token: &SecretString,
    ) -> Result<FetchedPage, SsrfError> {
        Err(SsrfError::MethodNotSupported)
    }

    /// `POST` form-urlencoded không kèm credential — chỉ dùng cho OAuth token
    /// endpoint (URL hằng số trong code, không phải đầu vào của model).
    async fn post_form(
        &self,
        _url: &str,
        _form: &[(&str, &str)],
    ) -> Result<FetchedPage, SsrfError> {
        Err(SsrfError::MethodNotSupported)
    }
}

/// Bản production: ủy thác toàn bộ cho [`SafeHttpClient`] — mọi bảo đảm SSRF
/// (validate URL, resolver lọc IP, redirect kiểm lại từng bước, body giới hạn) giữ nguyên.
struct SafePoster(SafeHttpClient);

#[async_trait::async_trait]
impl BearerPoster for SafePoster {
    async fn post_bearer(
        &self,
        url: &str,
        payload: &serde_json::Value,
        token: &SecretString,
    ) -> Result<FetchedPage, SsrfError> {
        self.0.post_bearer(url, payload, token).await
    }

    async fn post_bearer_resumable(
        &self,
        url: &str,
        payload: &serde_json::Value,
        token: &SecretString,
    ) -> Result<String, SsrfError> {
        self.0.post_bearer_resumable(url, payload, token).await
    }

    async fn put_bearer_binary(
        &self,
        url: &str,
        body: Vec<u8>,
        content_type: &str,
        token: &SecretString,
    ) -> Result<FetchedPage, SsrfError> {
        self.0
            .put_bearer_binary(url, body, content_type, token)
            .await
    }

    async fn put_bearer_binary_with_range(
        &self,
        url: &str,
        body: Vec<u8>,
        content_type: &str,
        token: &SecretString,
    ) -> Result<FetchedPage, SsrfError> {
        self.0
            .put_bearer_binary_with_range(url, body, content_type, token)
            .await
    }

    async fn put_bearer_json(
        &self,
        url: &str,
        payload: &serde_json::Value,
        token: &SecretString,
    ) -> Result<FetchedPage, SsrfError> {
        self.0.put_bearer_json(url, payload, token).await
    }

    async fn delete_bearer(
        &self,
        url: &str,
        token: &SecretString,
    ) -> Result<FetchedPage, SsrfError> {
        self.0.delete_bearer(url, token).await
    }

    async fn get_bearer(&self, url: &str, token: &SecretString) -> Result<FetchedPage, SsrfError> {
        self.0.fetch_bearer(url, token).await
    }

    async fn post_form(&self, url: &str, form: &[(&str, &str)]) -> Result<FetchedPage, SsrfError> {
        self.0.post_form(url, form).await
    }
}

/// Client đăng nội dung: `POST` JSON kèm `Authorization: Bearer`.
///
/// Hai nguồn đích: cấu hình toàn cục (legacy) hoặc sổ tài khoản (M37). Token của
/// tài khoản **không bao giờ** nằm trong struct này — resolve mỗi lần gọi.
#[derive(Clone)]
pub struct PublishClient {
    // Đường legacy (account_id = None).
    base_url: Option<String>,
    text_field: String,
    key: Option<SecretString>,
    /// `None` khi chưa đủ cấu hình ⇒ không dựng client, không gọi mạng.
    http: Option<Arc<dyn BearerPoster>>,
    // Đường sổ tài khoản (M37) — `None` khi runner không inject (test cũ).
    accounts: Option<AccountSources>,
    // (D52.1) Workspace path-jail cho worker hàng đợi đọc file media — `None`
    // khi runner không inject (test cũ): bài có `file_path` sẽ fail rõ ràng.
    workspace: Option<Arc<dyn bean_tools::WorkspaceFs>>,
}

/// Nguồn dữ liệu cho đường sổ tài khoản: store đọc tài khoản, resolver lấy token
/// **mỗi lần gọi** (không cache — token thêm qua UI sau khi start phải thấy).
/// `pub(crate)` để `live_chat.rs` tái dùng cùng nguồn cho tool live chat.
#[derive(Clone)]
pub(crate) struct AccountSources {
    pub(crate) store: Arc<dyn Store>,
    pub(crate) resolve_token: TokenResolver,
}

impl std::fmt::Debug for PublishClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Không in key, cũng không in endpoint đầy đủ (có thể chứa id tài khoản).
        f.debug_struct("PublishClient")
            .field("configured", &self.is_configured())
            .field("with_accounts", &self.accounts.is_some())
            .finish_non_exhaustive()
    }
}

impl PublishClient {
    /// Dựng client từ cấu hình + credential đã đọc từ biến môi trường (đường legacy).
    #[must_use]
    pub fn new(config: &MarketingConfig, key: Option<SecretString>) -> Self {
        let base_url = config
            .base_url
            .as_deref()
            .map(str::trim)
            .filter(|url| !url.is_empty())
            .map(str::to_owned);
        let text_field = config.text_field.trim().to_string();
        // HTTP client dựng sẵn cho **cả hai** đường (legacy và sổ tài khoản): sổ có
        // tài khoản thì base_url legacy có thể chưa có. Lỗi dựng client không làm
        // hỏng lúc khởi động — tool sẽ báo chưa cấu hình.
        let http = match SafeHttpClient::new() {
            Ok(client) => Some(Arc::new(SafePoster(client)) as Arc<dyn BearerPoster>),
            Err(error) => {
                tracing::warn!(%error, "không dựng được HTTP client cho marketing; tool sẽ chạy ở chế độ stub");
                None
            }
        };
        Self {
            base_url,
            text_field,
            key,
            http,
            accounts: None,
            workspace: None,
        }
    }

    /// Cắm poster tuỳ ý — **chỉ dành cho test tích hợp**: seam HTTP thay cho
    /// wiremock (bị SSRF chặn, xem [`BearerPoster`]). Phần còn lại giống [`Self::new`].
    #[must_use]
    pub fn for_tests(config: &MarketingConfig, poster: Arc<dyn BearerPoster>) -> Self {
        let mut client = Self::new(config, None);
        client.http = Some(poster);
        client
    }

    /// Mở đường publish theo sổ tài khoản (M37): `store` đọc tài khoản,
    /// `resolve_token` lấy token **từng lần gọi** (không cache).
    #[must_use]
    pub fn with_accounts(mut self, store: Arc<dyn Store>, resolve_token: TokenResolver) -> Self {
        self.accounts = Some(AccountSources {
            store,
            resolve_token,
        });
        self
    }

    /// (D52.1) Cắm workspace path-jail để worker hàng đợi đọc được file media
    /// của bài đăng (tool đọc qua `ToolCtx.workspace`, worker không có ctx).
    #[must_use]
    pub fn with_workspace(mut self, workspace: Arc<dyn bean_tools::WorkspaceFs>) -> Self {
        self.workspace = Some(workspace);
        self
    }

    /// (D52.1) Đọc file media trong workspace cho worker hàng đợi — blocking I/O
    /// bọc `spawn_blocking` (mục 22.8), đọc tối đa `max_bytes` + 1 để phát file
    /// vượt trần trước khi tốn bộ nhớ. Lỗi path jail/IO thành
    /// [`PublishError::FileUnreadable`] với đường **tương đối** giữ nguyên.
    ///
    /// # Errors
    /// [`PublishError::FileUnreadable`] khi không inject workspace, sai đường,
    /// hoặc file lớn hơn `max_bytes`.
    pub async fn read_workspace_media(
        &self,
        path: &str,
        max_bytes: usize,
    ) -> Result<UploadMedia, PublishError> {
        let Some(workspace) = self.workspace.as_ref() else {
            return Err(PublishError::FileUnreadable {
                path: path.to_string(),
                detail: "chưa cấu hình workspace cho worker hàng đợi".into(),
            });
        };
        let workspace = Arc::clone(workspace);
        let rel = path.to_string();
        let bytes = tokio::task::spawn_blocking(move || {
            workspace.read_range(&rel, 0, max_bytes as u64 + 1)
        })
        .await
        .map_err(|error| PublishError::FileUnreadable {
            path: path.to_string(),
            detail: error.to_string(),
        })?
        .map_err(|error| PublishError::FileUnreadable {
            path: path.to_string(),
            detail: error.to_string(),
        })?;
        if bytes.len() > max_bytes {
            return Err(PublishError::FileTooLarge {
                size: bytes.len(),
                limit: max_bytes,
            });
        }
        Ok(UploadMedia {
            path: path.to_string(),
            bytes,
        })
    }

    /// (D52.1) Hỏi creator-info TikTok cho một tài khoản trong sổ — UI dùng để
    /// dựng form đăng đúng UX TikTok bắt buộc (privacy options, toggles bị khoá,
    /// thời lượng tối đa). Chỉ platform `tiktok` mới có endpoint này.
    ///
    /// # Errors
    /// [`PublishError::CreatorInfoUnsupported`] khi tài khoản không phải TikTok,
    /// cùng các lỗi tài khoản/token/HTTP như [`Self::publish`].
    pub async fn tiktok_creator_info(
        &self,
        account_id: i64,
    ) -> Result<TiktokCreatorInfo, PublishError> {
        let (sources, account, http) = self.enabled_account(account_id).await?;
        if account.platform != "tiktok" {
            return Err(PublishError::CreatorInfoUnsupported {
                platform: account.platform,
            });
        }
        let token = (sources.resolve_token)(&account.credential_env)
            .ok_or_else(|| PublishError::MissingToken(account.credential_env.clone()))?;
        let page = http
            .post_bearer(TIKTOK_CREATOR_INFO_URL, &serde_json::json!({}), &token)
            .await
            .map_err(describe_publish_http)?;
        let value: serde_json::Value =
            serde_json::from_slice(&page.body).map_err(|_| PublishError::NotUtf8)?;
        let data = value
            .get("data")
            .cloned()
            .ok_or(PublishError::UploadInitInvalid)?;
        serde_json::from_value(data).map_err(|_| PublishError::UploadInitInvalid)
    }

    /// Đã có đường đăng thật nào chưa: legacy đủ cấu hình, hoặc sổ tài khoản
    /// đã được gắn (tài khoản thêm sau cũng tính — token resolve lúc gọi).
    #[must_use]
    pub fn is_configured(&self) -> bool {
        let legacy = self.base_url.is_some() && self.key.is_some() && self.http.is_some();
        legacy || self.accounts.is_some()
    }

    /// Seam HTTP bên trong — cho tool dùng chung nguồn (`live_chat_read`/
    /// `live_chat_reply` tái dùng đúng client an toàn đã dựng lúc khởi động).
    #[must_use]
    pub fn http(&self) -> Option<Arc<dyn BearerPoster>> {
        self.http.clone()
    }

    /// Đăng nội dung; trả phản hồi của nền tảng để model biết đã thành công hay chưa.
    ///
    /// # Errors
    /// [`PublishError`] — chưa cấu hình, tài khoản không hợp lệ, lỗi HTTP/SSRF,
    /// hoặc body không phải UTF-8.
    pub async fn publish(&self, params: &MarketingPublishParams) -> Result<String, PublishError> {
        self.publish_with_media(params, None).await
    }

    /// Như [`Self::publish`] nhưng kèm file media (upload video YouTube).
    ///
    /// # Errors
    /// [`PublishError`] — như trên, cộng [`PublishError::UploadUnsupported`] khi
    /// nền tảng không có đường upload, [`PublishError::FileTooLarge`] khi file
    /// vượt [`MAX_UPLOAD_BYTES`].
    pub async fn publish_with_media(
        &self,
        params: &MarketingPublishParams,
        media: Option<UploadMedia>,
    ) -> Result<String, PublishError> {
        match params.account_id {
            None => {
                if media.is_some() {
                    return Err(PublishError::UploadUnsupported {
                        platform: "legacy ([marketing].base_url)".to_string(),
                    });
                }
                self.publish_legacy(params).await
            }
            Some(id) => self.publish_account(id, params, media).await,
        }
    }

    /// Đường legacy M24: endpoint + key từ cấu hình toàn cục.
    async fn publish_legacy(
        &self,
        params: &MarketingPublishParams,
    ) -> Result<String, PublishError> {
        let (Some(http), Some(key)) = (self.http.as_ref(), self.key.as_ref()) else {
            return Err(PublishError::NotConfigured);
        };
        let url = self.base_url.as_deref().unwrap_or_default();
        let body = self.build_body(&self.text_field, params);
        let page = http
            .post_bearer(url, &body, key)
            .await
            .map_err(describe_publish_http)?;
        String::from_utf8(page.body).map_err(|_| PublishError::NotUtf8)
    }

    /// Sửa bài đã đăng (M37.7 — `action = edit`): chỉ đường sổ tài khoản, chỉ
    /// preset nền tảng có API lifecycle (facebook POST, youtube PUT). Nội dung
    /// mới là `params.text` (YouTube: `title` tuỳ chọn).
    ///
    /// # Errors
    /// [`PublishError::PostIdRequired`] khi thiếu `post_id`, [`PublishError::
    /// PostIdInvalid`] khi `post_id` chứa ký tự lạ, [`PublishError::
    /// EditUnsupported`] khi nền tảng/đường gọi không có API sửa bài, cùng các
    /// lỗi như [`Self::publish`].
    pub async fn edit_post(&self, params: &MarketingPublishParams) -> Result<String, PublishError> {
        let post_id = required_post_id(params)?;
        let Some(id) = params.account_id else {
            return Err(PublishError::EditUnsupported {
                platform: "legacy ([marketing].base_url)".to_string(),
            });
        };
        let (sources, account, http) = self.enabled_account(id).await?;
        if !account.endpoint.trim().is_empty() {
            return Err(PublishError::EditUnsupported {
                platform: format!("{} (endpoint tuỳ chỉnh)", account.platform),
            });
        }
        let token = (sources.resolve_token)(&account.credential_env)
            .ok_or_else(|| PublishError::MissingToken(account.credential_env.clone()))?;
        match account.platform.as_str() {
            // Graph API: cập nhật bài = POST cùng URL chi tiết bài, body `message`.
            "facebook" => {
                let url = format!("https://graph.facebook.com/v21.0/{post_id}");
                let body = serde_json::json!({ "message": params.text });
                let page = http
                    .post_bearer(&url, &body, &token)
                    .await
                    .map_err(describe_publish_http)?;
                String::from_utf8(page.body).map_err(|_| PublishError::NotUtf8)
            }
            // Data API v3: cập nhật snippet = PUT với `id` trong body.
            "youtube" => {
                let body = serde_json::json!({
                    "id": post_id,
                    "snippet": { "title": youtube_title(params), "description": params.text }
                });
                let page = http
                    .put_bearer_json(YOUTUBE_EDIT_URL, &body, &token)
                    .await
                    .map_err(describe_publish_http)?;
                String::from_utf8(page.body).map_err(|_| PublishError::NotUtf8)
            }
            other => Err(PublishError::EditUnsupported {
                platform: other.to_string(),
            }),
        }
    }

    /// Xoá bài đã đăng (M37.7 — `action = delete`): chỉ đường sổ tài khoản, chỉ
    /// preset nền tảng có API xoá (facebook, youtube, x). Phản hồi rỗng (204)
    /// được thay bằng thông báo rõ để model không tưởng thất bại.
    ///
    /// # Errors
    /// [`PublishError::PostIdRequired`] / [`PublishError::PostIdInvalid`] /
    /// [`PublishError::DeleteUnsupported`] như trên, cùng các lỗi như
    /// [`Self::publish`].
    pub async fn delete_post(
        &self,
        params: &MarketingPublishParams,
    ) -> Result<String, PublishError> {
        let post_id = required_post_id(params)?;
        let Some(id) = params.account_id else {
            return Err(PublishError::DeleteUnsupported {
                platform: "legacy ([marketing].base_url)".to_string(),
            });
        };
        let (sources, account, http) = self.enabled_account(id).await?;
        if !account.endpoint.trim().is_empty() {
            return Err(PublishError::DeleteUnsupported {
                platform: format!("{} (endpoint tuỳ chỉnh)", account.platform),
            });
        }
        let token = (sources.resolve_token)(&account.credential_env)
            .ok_or_else(|| PublishError::MissingToken(account.credential_env.clone()))?;
        let url = match account.platform.as_str() {
            // Graph API: xoá bài = DELETE trên URL chi tiết bài, trả `{success:true}`.
            "facebook" => format!("https://graph.facebook.com/v21.0/{post_id}"),
            // Data API v3: xoá video = DELETE `/videos?id=…`, trả 204 body rỗng.
            "youtube" => format!("https://youtube.googleapis.com/youtube/v3/videos?id={post_id}"),
            // X API v2: xoá tweet = DELETE `/2/tweets/{id}`, trả body JSON.
            "x" => format!("https://api.x.com/2/tweets/{post_id}"),
            other => {
                return Err(PublishError::DeleteUnsupported {
                    platform: other.to_string(),
                });
            }
        };
        let page = http
            .delete_bearer(&url, &token)
            .await
            .map_err(describe_publish_http)?;
        let body = String::from_utf8(page.body).map_err(|_| PublishError::NotUtf8)?;
        if body.trim().is_empty() {
            // Nền tảng trả 204 không body — nói rõ đã xoá để model không đoán.
            Ok(format!(
                "Đã xoá bài {post_id} (nền tảng trả phản hồi rỗng)."
            ))
        } else {
            Ok(body)
        }
    }

    /// Đường M37: tài khoản từ sổ, token resolve lúc gọi, đích theo preset/endpoint.
    /// Có `media` ⇒ đường resumable upload YouTube (bỏ qua endpoint tuỳ chỉnh —
    /// đích riêng của tài khoản là proxy text, không nhận PUT video).
    async fn publish_account(
        &self,
        id: i64,
        params: &MarketingPublishParams,
        media: Option<UploadMedia>,
    ) -> Result<String, PublishError> {
        let (sources, account, http) = self.enabled_account(id).await?;

        // Validate do dai noi dung theo moi nen tang (truoc khi goi mang).
        validate_text_for_platform(&account.platform, &params.text)?;

        let (url, field) = if account.endpoint.trim().is_empty() {
            platform_preset(&account.platform, &account.handle)?
        } else {
            (account.endpoint.trim().to_string(), self.text_field.clone())
        };

        // Token resolve MỖI LẦN GỌI: token thêm/sửa qua UI sau khi bean start
        // phải được thấy ngay, không cache trong struct.
        let token = (sources.resolve_token)(&account.credential_env)
            .ok_or_else(|| PublishError::MissingToken(account.credential_env.clone()))?;

        if let Some(media) = media {
            // Đường upload: chỉ nền tảng có preset upload (endpoint riêng của
            // tài khoản là đích text, không nhận PUT video). Trần byte từng
            // nền tảng bị chặn trong hàm upload tương ứng — kiểm lại phòng
            // đường gọi trực tiếp.
            return match account.platform.as_str() {
                "youtube" => upload_youtube(&http, params, &token, media).await,
                "tiktok" => upload_tiktok(&http, params, &token, media).await,
                other => Err(PublishError::UploadUnsupported {
                    platform: other.to_string(),
                }),
            };
        }
        let body = self.build_body(&field, params);
        let page = http
            .post_bearer(&url, &body, &token)
            .await
            .map_err(describe_publish_http)?;
        String::from_utf8(page.body).map_err(|_| PublishError::NotUtf8)
    }

    /// Resolve tài khoản đang bật + nguồn token + HTTP client dùng chung cho cả
    /// ba hành động (publish/edit/delete). Tài khoản tắt là admin chủ ý rút kênh
    /// ⇒ mọi hành động đều bị từ chối.
    async fn enabled_account(
        &self,
        id: i64,
    ) -> Result<(AccountSources, SocialAccount, Arc<dyn BearerPoster>), PublishError> {
        let Some(sources) = self.accounts.as_ref() else {
            return Err(PublishError::NotConfigured);
        };
        let accounts = sources
            .store
            .list_social_accounts(true)
            .await
            .map_err(|error| PublishError::Store(error.to_string()))?;
        let account: SocialAccount = accounts
            .into_iter()
            .find(|account| account.id == id)
            .ok_or(PublishError::AccountNotFound(id))?;
        let Some(http) = self.http.as_ref() else {
            // Client dựng thất bại lúc khởi động (đã warn) — không gọi mạng được.
            return Err(PublishError::NotConfigured);
        };
        Ok((sources.clone(), account, Arc::clone(http)))
    }

    /// Body JSON chung cho cả hai đường: trường nội dung + tiêu đề tuỳ chọn.
    fn build_body(&self, field: &str, params: &MarketingPublishParams) -> serde_json::Value {
        let mut body = serde_json::Map::new();
        body.insert(
            field.to_string(),
            serde_json::Value::String(params.text.clone()),
        );
        if let Some(title) = params.title.as_deref().filter(|t| !t.trim().is_empty()) {
            body.insert(
                "title".to_string(),
                serde_json::Value::String(title.to_string()),
            );
        }
        serde_json::Value::Object(body)
    }
}

/// Dựng tool `marketing_publish`.
#[must_use]
pub fn marketing_publish(client: PublishClient) -> Arc<dyn Tool> {
    let configured = client.is_configured() || client.accounts.is_some();
    let description = if configured {
        "Dang noi dung len cac nen tang marketing (Facebook, TikTok, YouTube, X...) \
         qua tai khoan trong so — dung social_accounts_list de lay account_id. \
         Co file_path ⇒ upload video (youtube resumable 2 bước hoac tiktok FILE_UPLOAD \
         1 chunk ≤64MB; youtube video o che do private, tiktok SELF_ONLY). \
         action=edit/delete de sua/xoa bai da dang (can post_id tu lan dang truoc; \
         edit: facebook + youtube; delete: facebook + youtube + x). \
         HANH DONG KHONG HOAN TAC — luon can xac nhan nguoi dung truoc khi chay."
    } else {
        "Dang noi dung len cac nen tang marketing (Facebook, TikTok, YouTube, X...). \
         HIEU CHUA CAU HINH — can nhap them tai khoan vao so (UI Marketing) hoac \
         cau hinh [marketing].base_url trong bean.toml."
    };
    let spec = ToolSpec::new(
        "marketing_publish",
        description,
        serde_json::json!({
            "type": "object",
            "properties": {
                "text": {
                    "type": "string",
                    "description": "Nội dung cần đăng (văn bản thuần). Bắt buộc với create và edit; \
        bỏ qua khi delete."
                },
                "title": {
                    "type": "string",
                    "description": "Tiêu đề/bài viết, tuỳ nền tảng. Bỏ trống nếu không dùng."
                },
                "account_id": {
                    "type": "integer",
                    "description": "Tài khoản trong sổ (lấy id từ social_accounts_list). \
        Bỏ trống ⇒ dùng cấu hình toàn cục [marketing] (chỉ create)."
                },
                "file_path": {
                    "type": "string",
                    "description": "Đường dẫn file video trong workspace (tương đối, ví dụ videos/clip.mp4). \
        Có file ⇒ upload video theo nền tảng của tài khoản: youtube (resumable 2 bước, \
        video private, ≤256MB) hoặc tiktok (FILE_UPLOAD 1 chunk ≤64MB, SELF_ONLY — \
        sandbox chỉ có mình bạn xem). Nền tảng khác không nhận file. Chỉ dùng với create."
                },
                "action": {
                    "type": "string",
                    "enum": ["create", "edit", "delete"],
                    "description": "create (mặc định) = đăng bài mới; edit = sửa nội dung bài đã đăng; \
        delete = xoá bài đã đăng. edit/delete cần post_id và chỉ chạy với preset nền tảng \
        (edit: facebook, youtube; delete: facebook, youtube, x)."
                },
                "post_id": {
                    "type": "string",
                    "description": "ID của bài đã đăng (từ phản hồi của lần đăng trước, ví dụ \
        'pageid_postid' của Facebook, video id của YouTube). Bắt buộc với edit/delete."
                }
            },
            "additionalProperties": false
        }),
    );
    Arc::new(MarketingPublishTool { client, spec })
}

struct MarketingPublishTool {
    client: PublishClient,
    spec: ToolSpec,
}

#[async_trait::async_trait]
impl Tool for MarketingPublishTool {
    fn spec(&self) -> ToolSpec {
        self.spec.clone()
    }

    /// **Cứng `Dangerous`, không đọc từ cấu hình** (M24 yêu cầu "kiểm tra cứng ở code").
    ///
    /// Hệ quả: `Policy::decide` luôn trả `NeedsConfirm { allow_in_session: false }` ⇒
    /// không có tuỳ chọn "cho phép trong phiên" (mục 7.2), kể cả khi người dùng đã duyệt
    /// tool này trước đó. Đây là chốt chặn duy nhất trước hành động không hoàn tác.
    fn risk(&self, _args: &serde_json::Value) -> Risk {
        Risk::Dangerous
    }

    /// (M24) Chỉ role giữ tag `marketing-publish` mới thấy/cọp tool này.
    fn access(&self) -> ToolAccess<'_> {
        ToolAccess {
            required_tags: Cow::Borrowed(&[MARKETING_PUBLISH_TAG]),
            ..ToolAccess::default()
        }
    }

    /// Phản hồi của nền tảng là dữ liệu **ngoài lõi** (mục 15.4) — bọc untrusted, kể cả
    /// ở nhánh lỗi, vì response có thể chứa chỉ dẫn do server bên thứ ba sinh ra.
    fn marks_untrusted(&self) -> bool {
        true
    }

    async fn call(&self, ctx: &ToolCtx, args: serde_json::Value) -> Result<String, ToolError> {
        let params: MarketingPublishParams =
            bean_tools::typed::deserialize_params(args, &self.spec.parameters)
                .map_err(|err| ToolError::InvalidArgs(err.to_string()))?;
        // file_path chỉ có nghĩa cho đường create (upload video) — các hành động
        // lifecycle chỉnh nội dung bài text đã đăng, không nhận file.
        if params.action != PublishAction::Create
            && params
                .file_path
                .as_deref()
                .map(str::trim)
                .is_some_and(|p| !p.is_empty())
        {
            return Err(ToolError::InvalidArgs(
                "file_path chỉ dùng khi đăng bài mới (create) — sửa/xoá bài không nhận file".into(),
            ));
        }
        match params.action {
            PublishAction::Create => self.call_create(ctx, &params).await,
            PublishAction::Edit => self.call_lifecycle(ctx, &params, "edit").await,
            PublishAction::Delete => self.call_lifecycle(ctx, &params, "delete").await,
        }
    }
}

impl MarketingPublishTool {
    /// Đường `create`: hành vi M24/M37 nguyên vẹn — text bắt buộc, có thể kèm
    /// file video upload resumable YouTube.
    async fn call_create(
        &self,
        ctx: &ToolCtx,
        params: &MarketingPublishParams,
    ) -> Result<String, ToolError> {
        if params.text.trim().is_empty() {
            return Err(ToolError::InvalidArgs("nội dung rỗng".into()));
        }
        if params.text.chars().count() > MAX_TEXT_CHARS {
            return Err(ToolError::InvalidArgs(format!(
                "nội dung dài quá {MAX_TEXT_CHARS} ký tự — nhiều nền tảng chặn bài quá dài"
            )));
        }
        let media = match params
            .file_path
            .as_deref()
            .map(str::trim)
            .filter(|p| !p.is_empty())
        {
            None => None,
            Some(path) => Some(self.read_upload_media(ctx, path).await?),
        };
        match self.client.publish_with_media(params, media).await {
            Ok(response) => Ok(bean_tools::wrap_bounded(
                &response,
                bean_tools::MAX_WRAPPED_OUTPUT_CHARS,
            )),
            // Chế độ stub: KHÔNG gọi mạng, nói rõ để model không tưởng đã đăng thành công.
            Err(PublishError::NotConfigured) => Ok(STUB_NOTICE.to_string()),
            Err(error) => Err(self.lifecycle_error(ctx, error)),
        }
    }

    /// Đường `edit`/`delete`: text chỉ bắt buộc với edit (delete bỏ qua), rồi
    /// gọi đúng method của client.
    async fn call_lifecycle(
        &self,
        ctx: &ToolCtx,
        params: &MarketingPublishParams,
        action: &str,
    ) -> Result<String, ToolError> {
        if action == "edit" {
            if params.text.trim().is_empty() {
                return Err(ToolError::InvalidArgs(
                    "sửa bài cần nội dung mới (text) — không thể sửa thành rỗng".into(),
                ));
            }
            if params.text.chars().count() > MAX_TEXT_CHARS {
                return Err(ToolError::InvalidArgs(format!(
                    "nội dung dài quá {MAX_TEXT_CHARS} ký tự — nhiều nền tảng chặn bài quá dài"
                )));
            }
        }
        let result = if action == "edit" {
            self.client.edit_post(params).await
        } else {
            self.client.delete_post(params).await
        };
        match result {
            Ok(response) => Ok(bean_tools::wrap_bounded(
                &response,
                bean_tools::MAX_WRAPPED_OUTPUT_CHARS,
            )),
            Err(PublishError::NotConfigured) => Ok(STUB_NOTICE.to_string()),
            Err(error) => Err(self.lifecycle_error(ctx, error)),
        }
    }

    /// Lỗi lifecycle/publish: bật cờ untrusted (đã chạm nguồn ngoài lõi, mục
    /// 15.4) rồi bọc thông báo lỗi — lỗi nền tảng có thể chứa chỉ dẫn injection.
    fn lifecycle_error(&self, ctx: &ToolCtx, error: PublishError) -> ToolError {
        ctx.untrusted_seen
            .store(true, std::sync::atomic::Ordering::SeqCst);
        ToolError::Io(bean_tools::wrap_untrusted(&error.to_string()))
    }

    /// Đọc file media từ workspace qua path jail (`ToolCtx.workspace`) — blocking
    /// I/O nên bọc `spawn_blocking` (mục 22.8). Đọc tối đa [`MAX_UPLOAD_BYTES`] + 1
    /// byte: dư 1 byte là có file lớn hơn trần ⇒ từ chối trước khi tốn bộ nhớ.
    async fn read_upload_media(&self, ctx: &ToolCtx, path: &str) -> Result<UploadMedia, ToolError> {
        let workspace = ctx.workspace.clone();
        let rel = path.to_string();
        let bytes = tokio::task::spawn_blocking(move || {
            workspace.read_range(&rel, 0, MAX_UPLOAD_BYTES as u64 + 1)
        })
        .await
        .map_err(|error| ToolError::Internal(error.to_string()))?
        .map_err(|error| ToolError::Io(error.to_string()))?;
        if bytes.len() > MAX_UPLOAD_BYTES {
            return Err(ToolError::InvalidArgs(format!(
                "file video lớn hơn {MAX_UPLOAD_BYTES} byte — không đọc nguyên file vào bộ nhớ được"
            )));
        }
        Ok(UploadMedia {
            path: path.to_string(),
            bytes,
        })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn tagged_prefixes_the_stable_code() {
        let error = PublishError::HttpStatus {
            status: 403,
            detail: "forbidden".into(),
        };
        assert_eq!(error.code(), "http_403");
        assert_eq!(error.tagged(), "[http_403] máy chủ trả HTTP 403: forbidden");
    }

    #[test]
    fn error_detail_parses_x_problem_json() {
        let body = r#"{"title":"Forbidden","type":"https://api.x.com/2/problems/client-not-enrolled","detail":"Client application not enrolled in required product tier","status":403}"#;
        assert_eq!(
            error_detail(body).as_deref(),
            Some("Client application not enrolled in required product tier")
        );
    }

    #[test]
    fn error_detail_parses_graph_api_error() {
        let body = r#"{"error":{"message":"Invalid OAuth access token","type":"OAuthException","code":190}}"#;
        assert_eq!(
            error_detail(body).as_deref(),
            Some("Invalid OAuth access token")
        );
    }

    #[test]
    fn error_detail_parses_errors_array() {
        let body = r#"{"errors":[{"code":32,"message":"Could not authenticate you"}]}"#;
        assert_eq!(
            error_detail(body).as_deref(),
            Some("Could not authenticate you")
        );
    }

    #[test]
    fn error_detail_falls_back_to_plain_text() {
        assert_eq!(
            error_detail("Too Many Requests").as_deref(),
            Some("Too Many Requests")
        );
    }

    #[test]
    fn error_detail_ignores_json_without_known_fields() {
        assert_eq!(error_detail(r#"{"foo": 1}"#), None);
        assert_eq!(error_detail(""), None);
        assert_eq!(error_detail("   "), None);
        assert_eq!(error_detail(r#"{"detail": "  "}"#), None);
    }

    #[test]
    fn error_detail_redacts_token_shaped_text() {
        let detail = error_detail(r#"{"detail":"token Bearer sk-ant-abcdefghijk was rejected"}"#)
            .unwrap_or_default();
        assert!(detail.contains("[REDACTED]"), "detail: {detail}");
    }

    #[test]
    fn error_detail_truncates_at_char_boundary() {
        // 400 emoji — nếu cắt theo byte sẽ panic; cắt theo ký tự thì còn 300 + '…'.
        let long = "😀".repeat(400);
        let detail = error_detail(&long).unwrap_or_default();
        assert_eq!(detail.chars().count(), MAX_ERROR_DETAIL_CHARS + 1);
        assert!(detail.ends_with('…'));
    }

    #[test]
    fn describe_publish_http_extracts_status_detail() {
        let error = SsrfError::HttpStatus {
            status: 403,
            body: Some(r#"{"detail":"client-not-enrolled — app chưa gắn Project"}"#.into()),
        };
        let rendered = describe_publish_http(error).to_string();
        assert!(rendered.starts_with("máy chủ trả HTTP 403: "), "{rendered}");
        assert!(rendered.contains("client-not-enrolled"), "{rendered}");
    }

    #[test]
    fn describe_publish_http_keeps_bare_status_when_body_missing() {
        let rendered = describe_publish_http(SsrfError::HttpStatus {
            status: 500,
            body: None,
        })
        .to_string();
        assert_eq!(rendered, "máy chủ trả HTTP 500");
    }

    #[test]
    fn describe_publish_http_keeps_other_ssrf_errors() {
        let rendered = describe_publish_http(SsrfError::MissingHost).to_string();
        assert_eq!(rendered, "URL không có host");
    }

    #[test]
    fn validate_text_for_platform_cham_ket_qua() {
        // facebook: dưới hạn ⇒ ok.
        assert!(validate_text_for_platform("facebook", "xin chào").is_ok());
        // facebook: vượt 63.206 ⇒ lỗi.
        let dai = "a".repeat(63_207);
        let err = validate_text_for_platform("facebook", &dai).unwrap_err();
        assert!(matches!(err, PublishError::TextTooLong { .. }));
        assert_eq!(err.code(), Cow::Borrowed("text_too_long"));
        // tiktok: 2.200.
        assert!(validate_text_for_platform("tiktok", &"b".repeat(2_200)).is_ok());
        assert!(validate_text_for_platform("tiktok", &"c".repeat(2_201)).is_err());
        // youtube: 5.000.
        assert!(validate_text_for_platform("youtube", &"d".repeat(5_000)).is_ok());
        assert!(validate_text_for_platform("youtube", &"e".repeat(5_001)).is_err());
        // x: 280.
        assert!(validate_text_for_platform("x", &"f".repeat(280)).is_ok());
        assert!(validate_text_for_platform("x", &"g".repeat(281)).is_err());
        // nền tảng không có preset ⇒ để nền tảng tự chặn ⇒ ok.
        assert!(validate_text_for_platform("instagram", "whatever").is_ok());
    }

    fn params(text: &str, title: Option<&str>) -> MarketingPublishParams {
        MarketingPublishParams {
            text: text.to_string(),
            title: title.map(str::to_string),
            account_id: Some(1),
            file_path: None,
            tiktok_options: None,
            action: PublishAction::default(),
            post_id: None,
        }
    }

    #[test]
    fn youtube_init_body_uses_title_or_truncated_text() {
        // Có tiêu đề ⇒ dùng nguyên văn, text làm mô tả.
        let body = youtube_init_body(&params("mô tả", Some("Tiêu đề video")));
        assert_eq!(body["snippet"]["title"], "Tiêu đề video");
        assert_eq!(body["snippet"]["description"], "mô tả");
        assert_eq!(body["status"]["privacyStatus"], "private");

        // Thiếu tiêu đề ⇒ cắt phần đầu text làm tiêu đề (API yêu cầu title).
        let dai = "n".repeat(200);
        let body = youtube_init_body(&params(&dai, None));
        assert_eq!(body["snippet"]["title"].as_str().map(str::len), Some(100));
    }

    #[test]
    fn video_content_type_maps_known_extensions() {
        assert_eq!(video_content_type("videos/clip.mp4"), "video/mp4");
        assert_eq!(video_content_type("a/b.MOV"), "video/quicktime");
        assert_eq!(video_content_type("clip.webm"), "video/webm");
        assert_eq!(video_content_type("clip.mkv"), "video/x-matroska");
        // Đuôi lạ ⇒ mặc định mp4 (nền tảng tự từ chối nếu sai).
        assert_eq!(video_content_type("clip.xyz"), "video/mp4");
        assert_eq!(video_content_type("không có đuôi"), "video/mp4");
    }

    #[test]
    fn tiktok_init_body_defaults_to_self_only_without_options() {
        // Không có options ⇒ giữ nguyên hành vi D49.2 (SELF_ONLY, không cờ nào).
        let body = tiktok_init_body(&params("caption", Some("Tiêu đề")), 1024);
        assert_eq!(body["post_info"]["privacy_level"], "SELF_ONLY");
        assert!(body["post_info"].get("disable_comment").is_none());
        assert_eq!(body["source_info"]["video_size"], 1024);
    }

    #[test]
    fn tiktok_init_body_applies_user_options() {
        // (D52.1) Options do admin chọn qua UI: privacy theo lựa chọn, cờ disable
        // chỉ gửi khi bật, brand third-party chỉ khi cả hai bật.
        let options = TiktokPostOptions {
            privacy_level: Some("PUBLIC_TO_EVERYONE".into()),
            disable_comment: true,
            disable_duet: false,
            disable_stitch: true,
            brand_content_toggle: true,
            brand_content_commercially_third_party: true,
        };
        let mut params = params("caption", Some("Tiêu đề"));
        params.tiktok_options = Some(options);
        let body = tiktok_init_body(&params, 2048);
        assert_eq!(body["post_info"]["privacy_level"], "PUBLIC_TO_EVERYONE");
        assert_eq!(body["post_info"]["disable_comment"], true);
        assert_eq!(body["post_info"]["disable_stitch"], true);
        assert!(body["post_info"].get("disable_duet").is_none());
        assert_eq!(body["post_info"]["brand_content_toggle"], true);
        assert_eq!(
            body["post_info"]["brand_content_commercially_third_party"],
            true
        );
    }

    #[test]
    fn tiktok_options_from_json_validates() {
        // null/{} ⇒ None (mặc định an toàn).
        assert_eq!(
            TiktokPostOptions::from_json(&serde_json::json!(null)),
            Ok(None)
        );
        assert_eq!(
            TiktokPostOptions::from_json(&serde_json::json!({})),
            Ok(None)
        );
        // privacy hợp lệ ⇒ Ok(Some).
        let value = serde_json::json!({ "privacy_level": "FOLLOWER_OF_CREATOR" });
        let parsed = TiktokPostOptions::from_json(&value).unwrap();
        assert_eq!(
            parsed.and_then(|o| o.privacy_level),
            Some("FOLLOWER_OF_CREATOR".into())
        );
        // privacy lạ ⇒ lỗi có thông báo.
        let bad = serde_json::json!({ "privacy_level": "EVERYWHERE" });
        assert!(TiktokPostOptions::from_json(&bad).is_err());
        // Field lạ ⇒ lỗi (deny_unknown_fields).
        let unknown = serde_json::json!({ "hack": true });
        assert!(TiktokPostOptions::from_json(&unknown).is_err());
        // Không phải object ⇒ lỗi.
        assert!(TiktokPostOptions::from_json(&serde_json::json!("x")).is_err());
    }
}
