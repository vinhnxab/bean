//! Lỗi thật (M34): `sqlx::migrate!` nhúng nội dung `migrations/` lúc compile nhưng
//! trên stable không đăng ký thư mục đó là dependency của crate — thêm file migration
//! mới mà không sửa source nào của `bean-db` thì cargo tái dùng artifact cũ, binary
//! giữ bộ migration cũ và migration mới không bao giờ chạy lúc khởi động.
//! build.rs khai báo `rerun-if-changed` để mọi thay đổi trong `migrations/`
//! (thêm/sửa/xoá file) buộc compile lại crate này và mọi crate phụ thuộc.

fn main() {
    println!("cargo:rerun-if-changed=migrations");
}
