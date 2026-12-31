//! Bảng thiết lập thống nhất — `SettingsSchema` (M29 mục 4.2) và [`SettingsService`].
//!
//! Một khoá cấu hình có đúng một dòng trong [`SETTINGS`]: đường dẫn, kiểu, tầng
//! (A = UI + CLI; B = chỉ CLI tương tác), áp dụng (`hot` / `restart`) và nơi lưu
//! (`bean.toml` / `llm-state.json` / `voice-state.json`). Khoá chưa có trong bảng thì
//! `config set` **từ chối** — không ghi tuỳ ý vào TOML (M29 mục 4.2).
//!
//! [`SettingsService`] áp thay đổi:
//! * `bean.toml` — sửa bằng `toml_edit` giữ nguyên comment/định dạng người viết, rồi
//!   **validate file sau khi sửa** (`Config::validate`) trước khi ghi atomic; cấu hình
//!   sai bị từ chối ngay, không để lần khởi động sau mới chết.
//! * `llm-state.json` / `voice-state.json` — trạng thái runtime, ghi atomic `0600`
//!   có sẵn trong `bean-types`.
//! * Mọi lần ghi (set/unset) để lại một dòng audit `{khoá, tầng, nguồn cũ→mới, actor}`
//!   — **không bao giờ** chứa giá trị.
//!
//! Secret không nằm trong bảng này: secret dùng slot riêng (`bean secret set`) vì giá
//! trị không bao giờ đi qua `config set` hay hiển thị — `*_env` trong bảng chỉ là tên
//! biến môi trường. Cấu trúc TOML phức tạp (`[[roles]]`, `[[infra_scope]]`,
//! `[[mcp_clients]]`, `agent.user_roles`…) cũng không có dòng trong bảng: `config set`
//! từ chối và hướng người dùng sửa trực tiếp `bean.toml` (tầng B, cần restart).

mod catalog;
mod parse;
mod service;
#[cfg(test)]
mod tests;
mod types;
mod values;
pub use catalog::{SETTINGS, lookup};
pub use parse::parse_value;
pub use service::SettingsService;
pub use types::*;
pub use values::value_from_config;
