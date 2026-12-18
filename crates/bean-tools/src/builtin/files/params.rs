//! Tham số cho từng tool file (agents.md mục 7.3).
//!
//! Mỗi struct tuân `JsonSchema` (schemars): doc comment thành `description` gửi model,
//! `#[serde(deny_unknown_fields)]` ⇒ tham số thừa bị từ chối.

use schemars::JsonSchema;
use serde::Deserialize;

/// Đọc file trong workspace.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
/// Đọc nội dung file trong workspace.
///
/// Chỉ dùng đường dẫn tương đối với thư mục gốc workspace (không tuyệt đối, không `..`).
/// Sử dụng `offset`/`limit` để đọc từng phần nếu file dài.
pub struct ReadFileParams {
    /// Đường dẫn tương đối với workspace, ví dụ `src/main.rs`.
    pub path: String,
    /// Bỏ qua N byte đầu; mặc định 0.
    #[serde(default)]
    pub offset: u64,
    /// LimER số ký tự trả về; mặc định 8.000.
    #[serde(default = "default_read_limit")]
    pub limit: u64,
}

fn default_read_limit() -> u64 {
    8000
}

/// Liệt kê thư mục (không đệ quy).
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
/// Liệt kê tên file/thư mục trong một thư mục của workspace.
///
/// Không đệ quy: chỉ trả direct children. Đường dẫn rỗng = root workspace.
pub struct ListDirParams {
    /// Thư mục cần liệt kê (tương đối với workspace); rỗng = root.
    #[serde(default)]
    pub path: String,
}

/// Tìm file theo glob.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
/// Tìm các file khớp mẫu glob trong cây workspace.
///
/// `pattern` dùng cú pháp glob (`*` trong cùng thư mục, `**` duyệt đệ quy). Kết quả là
/// danh sách đường dẫn tương đối.
pub struct GlobParams {
    /// Mẫu glob, ví dụ `src/**/*.rs` hoặc `*.md`.
    pub pattern: String,
    /// LimER số kết quả; mặc định 200.
    #[serde(default = "default_glob_limit")]
    pub limit: usize,
}

fn default_glob_limit() -> usize {
    200
}

/// Tìm regex trong file văn bản.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
/// Tìm dòng khớp regex trong các file văn bản của workspace.
///
/// `pattern` là regex Rust. Bỏ qua file nhị phân. Trả danh sách dòng khớp kèm đường dẫn
/// và số dòng.
pub struct GrepParams {
    /// Biểu thức chính quy (regex Rust).
    pub pattern: String,
    /// File/thư mục cần tìm (tương đối); `null` = toàn bộ workspace.
    #[serde(default)]
    pub rel: Option<String>,
    /// LimER số dòng khớp; mặc định 100.
    #[serde(default)]
    pub limit: usize,
}

/// Ghi file trong workspace.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
/// Ghi (tạo hoặc thay thế) file trong workspace.
///
/// Nội dung là văn bản thuần. Tự tạo thư mục cha nếu cần. Chỉ làm việc trong workspace.
pub struct WriteFileParams {
    /// Đường dẫn tương đối với workspace.
    pub path: String,
    /// Nội dung văn bản ghi vào file.
    pub content: String,
}

/// Sửa file (thay chuỗi duy nhất).
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
/// Thay một lần xuất hiện duy nhất của `old` bằng `new` trong file workspace.
///
/// `old` phải xuất hiện đúng 1 lần; nếu không, tool báo lỗi để model điều chỉnh.
pub struct EditFileParams {
    /// Đường dẫn tương đối với workspace.
    pub path: String,
    /// Chuỗi hiện tại cần thay — phải duy nhất trong file.
    pub old: String,
    /// Chuỗi thay thế.
    pub new: String,
}

/// Vá nhiều hunk/nhiều file trong một lần gọi (D41).
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
/// Vá NHIỀU file cùng lúc, mỗi file nhiều hunk thay thế.
///
/// Mỗi hunk `old` phải xuất hiện đúng một lần trong nội dung file tại thời điểm áp;
/// các hunk áp theo thứ tự nên hunk sau nhìn thấy kết quả của hunk trước.
/// Patch là NGUYÊN TỬ: chỉ khi mọi hunk khớp thì mới ghi; có bất kỳ hunk sai thì
/// không file nào bị đổi. Tạo file mới hoặc ghi đè toàn bộ: dùng `write_file`.
pub struct ApplyPatchParams {
    /// Danh sách file cần vá (tối đa 10 file, không trùng đường dẫn).
    pub files: Vec<PatchFileParams>,
}

/// Vá một file trong patch.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
/// Vá một file: áp các hunk theo thứ tự trên nội dung hiện có.
pub struct PatchFileParams {
    /// Đường dẫn tương đối với workspace, ví dụ `src/main.rs`. File phải đã tồn tại.
    pub path: String,
    /// Các hunk áp theo thứ tự, mỗi hunk thay lần xuất hiện duy nhất của `old` bằng `new`.
    pub hunks: Vec<PatchHunkParams>,
}

/// Một hunk thay thế trong patch.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
/// Thay lần xuất hiện duy nhất của `old` bằng `new`.
pub struct PatchHunkParams {
    /// Chuỗi hiện tại cần thay — phải duy nhất trong file; kèm đủ dòng ngữ cảnh quanh nó để chắc chắn duy nhất.
    pub old: String,
    /// Chuỗi thay thế (chuỗi rỗng = xoá).
    pub new: String,
}
