---
name: ke-toan-so-sach
description: Dùng khi cần ghi bút toán, lập hóa đơn đầu vào/đầu ra, chọn tài khoản danh mục, hoặc kiểm tra sổ của Bean (M41). Kèm nguyên tắc ghi sổ kép theo Thông tư 200 — nhưng mọi bút toán chỉ là nháp chờ người dùng duyệt đăng sổ.
---
# Kế toán sổ sách — quy trình ghi sổ trong Bean

## 0. Quy tắc bất di bất dịch

1. **Mọi bút toán Bean ghi đều là NHÁP (draft).** Đăng sổ (draft → posted) là hành động
   của người dùng qua màn Kế toán, xác nhận bằng mật khẩu. Bean **không có** tool nào
   đăng sổ — không tìm, không giả lập, không hứa đăng giúp.
2. Agent chỉ có 3 tool sổ sách: `finance_entry_draft` (tạo bút toán nháp),
   `finance_invoice_draft` (nhập hóa đơn chứng từ), `finance_report` (báo cáo — chỉ
   tính bút toán đã đăng). Danh mục tài khoản, tỷ giá, chốt kỳ là việc **người dùng**
   làm ở màn Kế toán — cần tài khoản mới thì đề xuất tên/code/kind cho họ tự thêm,
   không có tool nào sửa danh mục.
3. Mỗi bút toán phải **cân Nợ = Có** theo quy VND (`amount_base_minor`); lệch sẽ bị từ
   chối 422. Tự kiểm trước khi gửi.
4. Không bao giờ chỉnh sửa hay gợi ý sửa bút toán **đã đăng** — chỉ có bút toán nháp
   mới được bỏ/reject và làm lại.

## 1. Chuỗi quy trình khi người dùng yêu cầu ghi sổ

1. **Xác định nghiệp vụ**: tiền hay nợ, mua hay bán, kỳ nào. Không rõ thì hỏi — ghi
   sai kỳ còn khó sửa hơn ghi chậm.
2. **Hóa đơn trước, bút toán sau**: đầu vào (mua) và đầu ra (bán) đều phải có hóa đơn
   chứng từ (`finance_invoice_draft`) trước khi ghi bút toán. Sổ không bao giờ có
   bút toán "trơ" không chứng từ.
3. **Chọn tài khoản** theo danh mục (kind: asset / liability / equity / revenue /
   expense). Ví dụ TT200 hay dùng: 111 Tiền mặt, 112 Tiền gửi ngân hàng, 131 Phải thu
   khách hàng, 331 Phải trả nhà cung cấp, 133 Thuế GTGT được khấu trừ, 333 Thuế phải
   nộp, 511 Doanh thu bán hàng, 632 Giá vốn, 642/641 Chi phí.
4. **VAT**: đầu vào ghi 133, đầu ra ghi 33311; thuế suất hợp lệ 0/5/8/10%. Hóa đơn
   kiểm `total == net + vat` — số tiền dùng đơn vị minor (VND exp 0, USD exp 2).
5. **Tỷ giá VND/USD**: agent không có tool tra tỷ giá — đề xuất người dùng kiểm/ nhập
   tỷ giá theo ngày phát sinh ở tab Danh mục (hoặc cung cấp tỷ giá trong hội thoại).
   Bút toán quy VND lưu cứng lúc tạo, không re-rate lại.
6. **Gửi nháp** rồi **báo người dùng**: "đã tạo bút toán nháp #id, vào màn Kế toán →
   Nháp chờ duyệt để đăng sổ". Không coi việc tạo nháp là xong sổ.

## 2. Chốt kỳ

- Chốt kỳ là hành động người dùng ở màn Kế toán (cần mật khẩu); agent **không có** tool
  chốt kỳ. Trước khi người dùng chốt, nhắc kiểm: mọi bút toán nháp của kỳ đã xử lý hết,
  hóa đơn trạng thái khớp, báo cáo kỳ đã xem qua.
- Kỳ đã chốt: **không tạo thêm bút toán/hóa đơn vào kỳ đó** — store sẽ từ chối; nếu
  phát hiện sai sót sau chốt, hướng dẫn xử lý qua kỳ hiện tại (điều chỉnh), không gợi
  ý "mở lại kỳ".

## 3. Lỗi hay gặp và cách xử lý

| Lỗi | Nguyên nhân | Xử lý |
|---|---|---|
| 422 lệch Nợ/Có | Tỷ giá scale sai (×10⁴) hoặc sót một dòng | Tính lại theo VND quy đổi, đủ 2+ dòng |
| 422 hóa đơn trùng | (kind, symbol, number) đã có | Kiểm tra sổ hóa đơn trước khi tạo |
| 422 kỳ đã chốt | Bút toán/hóa đơn vào kỳ đóng | Ghi vào kỳ hiện tại hoặc đề xuất người dùng tự quyết |
| 403 thiếu tag | Tài khoản hiện tại không có `finance-write` | Báo người dùng đổi role; không thử lách |
| Tài khoản không nhận bút toán | `active = false` trong danh mục | Đề xuất người dùng bật lại từ màn Danh mục |

## 4. Khi người dùng hỏi số liệu

- Luôn tra bằng `finance_report` — **không tính nhẩm từ hội thoại trước đó**; số trong
  hội thoại có thể là nháp hoặc đã cũ.
- Báo cáo chỉ tính bút toán **đã đăng**; nếu có nháp chưa xử lý, nhắc rõ để người dùng
  không nhầm số tạm với số chính thức.
- Kèm mốc thời gian và kỳ của số liệu khi trình bày.
