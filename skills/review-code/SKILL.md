---
name: review-code
description: Dùng khi người dùng yêu cầu xem lại (review) các thay đổi chưa commit trong workspace — tự đọc git_status/git_diff rồi đánh giá theo checklist, không tự sửa code khi chưa được yêu cầu.
---
# Review code — quy trình

## 1. Thu thập thay đổi (chỉ tool chỉ đọc)

1. Gọi `git_status` để thấy nhánh hiện tại và danh sách file đã sửa/staged. File
   vừa rename/untracked cũng phải được ghi nhận.
2. Gọi `git_diff` (unstaged) để xem thay đổi working tree.
3. Gọi `git_diff` với `staged: true` để xem vùng đã stage.
4. Nếu diff bị cắt (`[đã cắt …]`): gọi lại `git_diff` với `path` từng file,
   KHÔNG đoán nội dung phần bị cắt.
5. File untracked không có trong diff — đọc nội dung bằng `read_file` khi cần.

## 2. Checklist review

Với từng hunk thay đổi, đánh theo 4 nhóm:

- **Đúng đắn:** logic có khớp ý định của thay đổi không; có case biên bị bỏ sót
  (rỗng, None, số âm, Unicode/emoji); có thay đổi làm hành vi cũ hỏng không.
- **Bảo mật:** không lộ secret/key/token; không nội suy dữ liệu không tin cậy vào
  shell/HTML/SQL/đường dẫn; các đoạn đọc output từ nguồn ngoài có bọc untrusted;
  không xoá/bỏ qua check xác thực, path jail, xác nhận (Confirm/Dangerous).
- **Kiểm thử:** thay đổi quan trọng có test kèm không; test có kiểm tra nội dung
  thật hay chỉ check "không lỗi"; test cũ có cần cập nhật không.
- **Phong cách:** đặt tên rõ; không để lại code chết/debug log; tuân theo quy ước
  sẵn có của file (đọc ngữ cảnh xung quanh trước khi nhận xét).

## 3. Báo cáo

- Gom nhận xét theo **mức nghiêm trọng**: `Chặn` (phải sửa trước khi commit),
  `Nên sửa`, `Gợi ý`. Mỗi nhận xét nêu file, vị trí (dòng/hunk), lý do và đề xuất
  cụ thể — không nói chung chung.
- Mở đầu bằng tóm tắt 2–3 dòng: thay đổi làm gì, rủi ro chính, đánh giá tổng thể.
- Cuối cùng nêu các phần KHÔNG được review (file bị cắt, untracked chưa đọc…).
- Chỉ **nhận xét**, không tự gọi tool ghi (edit/patch) khi người dùng không yêu cầu.
