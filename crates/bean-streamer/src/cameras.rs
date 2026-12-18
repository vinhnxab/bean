//! Danh sách camera của relay — đọc từ file TOML (`--cameras-file`).
//!
//! Nguồn chân lý của camera là **phía streamer**, không phải `bean.toml`
//! (giữ nguyên D33.1: bean-streamer không đọc bean.toml, không cần cơ chế sync
//! "stale config" giữa hai tiến trình). Mặc định là
//! `~/.config/bean-streamer/cameras.toml`, dạng:
//!
//! ```toml
//! [[cameras]]
//! id = "cua-truoc"
//! name = "Camera cửa trước"
//! url = "rtsp://192.168.1.16:554/live"
//! username = "admin"
//! password_env = "BEAN_STREAMER_CAM_CUA_TRUOC_PASSWORD"
//! ```
//!
//! File này **không chứa secret**: mật khẩu camera chỉ được tham chiếu qua TÊN
//! biến môi trường (`password_env`), giá trị nằm trong env file `0600` cạnh đó
//! (đối xứng D33.6). File cũng là chỗ cửa mở cho mở rộng NVR/AI về sau
//! (hướng Option C — ghi hình, nhận diện khuôn mặt là chuyện của streamer).

use serde::Deserialize;

use crate::rtsp::{RtspEndpoint, parse_endpoint};

/// Một mục `[[cameras]]` trong cameras.toml — chưa resolve mật khẩu.
#[derive(Debug, Deserialize)]
struct CameraFileEntry {
    /// Định danh ngắn, kebab-case — UI và `POST /api/offer` dùng tên này.
    id: String,
    /// Tên hiển thị; bỏ trống thì lấy `id`.
    #[serde(default)]
    name: Option<String>,
    /// URL RTSP đầy đủ (`rtsp://`, không nhúng user:pass — như `--rtsp-url`).
    url: String,
    #[serde(default)]
    username: Option<String>,
    /// Tên biến môi trường chứa mật khẩu (đọc một lần lúc startup).
    #[serde(default)]
    password_env: Option<String>,
}

#[derive(Debug, Deserialize)]
struct CamerasFile {
    #[serde(default)]
    cameras: Vec<CameraFileEntry>,
}

/// Một mục camera đã validate (chưa resolve mật khẩu/endpoint) — kết quả của
/// [`parse_cameras_file`]; struct thay cho tuple 5 phần tử để gọi bên đọc được
/// theo tên trường và clippy type_complexity không được vi phạm.
#[derive(Debug)]
pub struct CameraEntry {
    pub id: String,
    pub name: String,
    pub url: String,
    pub username: Option<String>,
    pub password_env: Option<String>,
}

/// Camera đã resolve xong: endpoint đã parse, mật khẩu đã đọc từ env lúc
/// startup (D33.6) — `/api/offer` không bao giờ phải đợi prompt giữa challenge.
#[derive(Debug)]
pub struct CameraConfig {
    pub endpoint: RtspEndpoint,
    pub username: Option<String>,
    pub password: Option<String>,
}

/// Một camera sẵn sàng phục vụ: định danh + tên hiển thị + cấu hình media.
#[derive(Debug)]
pub struct CameraHandle {
    pub id: String,
    pub name: String,
    pub config: CameraConfig,
}

/// Đọc và validate cameras.toml (chưa resolve mật khẩu). Lỗi cú pháp/validate
/// là lỗi nghiêm trọng (file có mà hỏng thì người dùng cần biết ngay) — relay
/// thoát với thông báo rõ ràng thay vì im lặng chạy không camera.
pub fn parse_cameras_file(text: &str) -> Result<Vec<CameraEntry>, String> {
    let file: CamerasFile =
        toml::from_str(text).map_err(|e| format!("cameras.toml không đọc được: {e}"))?;
    let mut ids = std::collections::HashSet::new();
    let mut out = Vec::new();
    for entry in file.cameras {
        validate_id(&entry.id)?;
        if !ids.insert(entry.id.clone()) {
            return Err(format!(
                "camera id '{}' bị trùng trong cameras.toml",
                entry.id
            ));
        }
        if !entry.url.starts_with("rtsp://") {
            return Err(format!(
                "camera '{}': url phải bắt đầu bằng rtsp:// (như --rtsp-url, không nhúng user:pass)",
                entry.id
            ));
        }
        let name = entry.name.unwrap_or_else(|| entry.id.clone());
        out.push(CameraEntry {
            id: entry.id,
            name,
            url: entry.url,
            username: entry.username,
            password_env: entry.password_env,
        });
    }
    Ok(out)
}

/// `id` chỉ được kebab-case: chữ thường, số, gạch ngang; không trống và không
/// bắt đầu/kết thúc bằng gạch ngang — tránh nhầm với ký tự đặc biệt trong URL.
fn validate_id(id: &str) -> Result<(), String> {
    let ok = !id.is_empty()
        && !id.starts_with('-')
        && !id.ends_with('-')
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if ok {
        Ok(())
    } else {
        Err(format!(
            "camera id '{id}' không hợp lệ — chỉ chữ thường, số và gạch ngang (kebab-case)"
        ))
    }
}

/// Resolve một camera thành [`CameraHandle`]: parse endpoint và đọc mật khẩu
/// **một lần** qua `lookup` (main truyền `std::env::var` — D33.6; test truyền
/// closure giả, không chạm env toàn cục). `Err` trả về thông điệp tiếng Việt
/// có chủ ý — caller (main) log warn và bỏ qua camera đó, không làm chết relay.
pub fn resolve_camera(entry: &CameraEntry) -> Result<CameraHandle, String> {
    resolve_camera_with(entry, &|var| std::env::var(var).ok())
}

/// Bản thân logic resolve — tách biến tra cứu mật khẩu ra ngoài để test được.
pub fn resolve_camera_with(
    entry: &CameraEntry,
    lookup: &dyn Fn(&str) -> Option<String>,
) -> Result<CameraHandle, String> {
    let id = &entry.id;
    let username = &entry.username;
    let password_env = &entry.password_env;
    let endpoint = parse_endpoint(&entry.url).map_err(|m| format!("camera '{id}': {m}"))?;
    let password = match password_env {
        Some(var) => match lookup(var) {
            Some(pw) if !pw.is_empty() => Some(pw),
            _ => {
                return Err(format!(
                    "camera '{id}': biến {var} chưa đặt hoặc rỗng — camera này bị bỏ qua \
                     (điền vào env file 0600 của streamer rồi streamerctl restart)"
                ));
            }
        },
        // Không có password_env: camera không xác thực (hoặc sẽ hỏi per-challenge
        // — chỉ dùng được khi chạy foreground, không phải unattended).
        None => None,
    };
    if password.is_some() && username.is_none() {
        return Err(format!(
            "camera '{id}': có mật khẩu qua {password_env:?} nhưng thiếu `username` — \
             digest authentication cần cả hai"
        ));
    }
    Ok(CameraHandle {
        id: id.clone(),
        name: entry.name.clone(),
        config: CameraConfig {
            endpoint,
            username: username.clone(),
            password,
        },
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::*;

    #[test]
    fn parses_valid_file() {
        let text = r#"
[[cameras]]
id = "cua-truoc"
name = "Camera cửa trước"
url = "rtsp://192.168.1.16:554/live"
username = "admin"
password_env = "BEAN_STREAMER_CAM_CUA_TRUOC_PASSWORD"

[[cameras]]
id = "som-ngoai"
url = "rtsp://100.100.7.9:554/stream1"
"#;
        let cameras = parse_cameras_file(text).unwrap();
        assert_eq!(cameras.len(), 2);
        assert_eq!(cameras[0].id, "cua-truoc");
        assert_eq!(cameras[0].name, "Camera cửa trước");
        assert_eq!(
            cameras[0].password_env.as_deref(),
            Some("BEAN_STREAMER_CAM_CUA_TRUOC_PASSWORD")
        );
        // `name` bỏ trống thì lấy id.
        assert_eq!(cameras[1].name, "som-ngoai");
        assert_eq!(cameras[1].username, None);
    }

    #[test]
    fn empty_file_is_zero_cameras() {
        assert!(parse_cameras_file("").unwrap().is_empty());
        assert!(
            parse_cameras_file("# chỉ có chú thích\n")
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn rejects_duplicate_ids() {
        let text = r#"
[[cameras]]
id = "cam"
url = "rtsp://192.168.1.16/live"

[[cameras]]
id = "cam"
url = "rtsp://192.168.1.17/live"
"#;
        let err = parse_cameras_file(text).unwrap_err();
        assert!(
            err.contains("bị trùng"),
            "thông báo phải nói rõ trùng id: {err}"
        );
    }

    #[test]
    fn rejects_bad_ids() {
        for bad in ["", "-cam", "cam-", "Cua Truoc", "cámara"] {
            let text = format!("[[cameras]]\nid = \"{bad}\"\nurl = \"rtsp://192.168.1.16/live\"\n");
            assert!(
                parse_cameras_file(&text).is_err(),
                "id '{bad}' phải bị từ chối"
            );
        }
    }

    #[test]
    fn rejects_non_rtsp_url_and_missing_url() {
        let text = "[[cameras]]\nid = \"cam\"\nurl = \"http://192.168.1.16/stream\"\n";
        let err = parse_cameras_file(text).unwrap_err();
        assert!(err.contains("rtsp://"), "phải yêu cầu rtsp://: {err}");
        let no_url = "[[cameras]]\nid = \"cam\"\n";
        assert!(parse_cameras_file(no_url).is_err());
    }

    #[test]
    fn rejects_broken_toml_with_clear_error() {
        let err = parse_cameras_file("[[cameras\nid = \"cam\"").unwrap_err();
        assert!(err.contains("không đọc được"), "{err}");
    }

    /// Mục camera hợp lệ dùng chung cho các test resolve — id/name tuỳ ý.
    fn entry(id: &str, username: Option<&str>, password_env: Option<&str>) -> CameraEntry {
        CameraEntry {
            id: id.to_owned(),
            name: id.to_owned(),
            url: "rtsp://192.168.1.16:554/live".to_owned(),
            username: username.map(str::to_owned),
            password_env: password_env.map(str::to_owned),
        }
    }

    #[test]
    fn resolve_camera_reads_password_from_lookup() {
        let camera = entry("cam", Some("admin"), Some("BEAN_STREAMER_TEST_PW"));
        let handle = resolve_camera_with(&camera, &|_| Some(" mật-khẩu ".to_owned())).unwrap();
        assert_eq!(handle.config.password.as_deref(), Some(" mật-khẩu "));
    }

    #[test]
    fn resolve_camera_fails_when_password_lookup_empty_or_missing() {
        for lookup_value in [None, Some(String::new())] {
            let camera = entry("cam", Some("admin"), Some("BEAN_STREAMER_TEST_PW"));
            let result = resolve_camera_with(&camera, &|_| lookup_value.clone());
            let err = result.unwrap_err();
            assert!(
                err.contains("bỏ qua"),
                "thông báo phải nói rõ camera bị bỏ qua: {err}"
            );
        }
    }

    #[test]
    fn resolve_camera_requires_username_with_password() {
        let camera = entry("cam", None, Some("BEAN_STREAMER_TEST_PW"));
        let err = resolve_camera_with(&camera, &|_| Some("pw".to_owned())).unwrap_err();
        assert!(err.contains("username"), "{err}");
    }

    #[test]
    fn resolve_camera_without_auth_is_allowed() {
        let camera = entry("cam", None, None);
        let handle = resolve_camera(&camera).unwrap();
        assert_eq!(handle.config.username, None);
        assert_eq!(handle.config.password, None);
    }
}
