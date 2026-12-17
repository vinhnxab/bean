---
name: hop-chuan-ifrs-luat-vn
description: Dùng khi cần tuân thủ chuẩn mực cho sổ của Bean — mô hình dữ liệu theo IFRS, danh mục và hồ sơ theo luật Việt Nam (Thông tư 200, Nghị định 123/2020 + Thông tư 78/2021, Luật Kế toán 2015), lưu trữ tối thiểu 10 năm.
---
# Hợp chuẩn kép: IFRS (mô hình dữ liệu) + luật Việt Nam (danh mục, hồ sơ, lưu trữ)

Bean ghi sổ cho doanh nghiệp Việt Nam: **mô hình dữ liệu** tham chiếu IFRS để báo cáo
được hiểu quốc tế, còn **danh mục tài khoản, hóa đơn, hồ sơ, kỳ kế toán** theo luật VN.
Skill này là checklist bắt buộc khi ghi sổ hoặc tư vấn hợp chuẩn.

## 1. Luật Việt Nam — khung bắt buộc

- **Luật Kế toán 2015 (sửa đổi 2019)**: đơn vị kế toán phải tổ chức sổ; năm tài chính
  dương lịch trừ khi được phép khác; đơn vị tiền tệ ghi sổ là **VND** (Bean lưu
  `amount_base_minor` luôn là VND — đúng luật).
- **Thông tư 200/2014/TT-BTC** (chế độ kế toán doanh nghiệp): danh mục hệ thống tài
  khoản KTKA, mẫu sổ NKC/SĐC/SoCai, nguyên tắc ghi sổ kép Nợ/Có, phương pháp tính giá
  hàng tồn kho và khấu hao phải **nhất quán** giữa các kỳ.
- **Nghị định 123/2020/NĐ-CP + Thông tư 78/2021/TT-BTC**: hóa đơn điện tử. Hóa đơn
  hợp pháp có: số hóa đơn, ký hiệu (symbol), MST 10/13 số của hai bên, ngày phát hành,
  đơn giá — số lượng — thành tiền — thuế suất GTGT, tổng tiền. Bean yêu cầu đủ các
  trường này khi nhập hóa đơn đầu vào/đầu ra.
- **MST đối tác**: 10 số (doanh nghiệp) hoặc 13 số (chi nhánh/DN nhà nước); kiểm số
  chữ số trước khi lưu, không "tạo" MST hộ.
- **Thuế suất GTGT hiện hành**: 0% (xuất khẩu), 5%, 8% (gia giảm theo NĐ 44/2023,
  có thời hạn), 10% tiêu chuẩn. Không tự suy ra thuế suất — hỏi người dùng hoặc đọc
  từ hóa đơn gốc.

## 2. IFRS — mô hình dữ liệu tham chiếu

| Khái niệm IFRS | Trong Bean |
|---|---|
| Double-entry, Assets = Liabilities + Equity | Bút toán cân Nợ = Có (quy VND), kind: asset/liability/equity/revenue/expense |
| Recognition — ghi nhận khi phát sinh, không khi có tiền | Ghi bút toán theo **ngày phát sinh**, hóa đơn có trạng thái thanh toán riêng |
| Functional currency | VND cố định; giao dịch ngoại tệ quy theo tỷ giá **ngày giao dịch** |
| Presentation | Báo cáo theo nhóm tài khoản (kỳ `YYYY-MM`), chỉ tính bút toán posted |

IFRS đầy đủ (IAS/IFRS từng chuẩn) vượt phạm vi Bean; khi người dùng hỏi chi tiết một
chuẩn (IAS 16 khấu hao, IFRS 15 doanh thu…) thì trả lời ở mức tư vấn và nói rõ Bean
không tự tính phần đó — người dùng quyết định, Bean ghi theo quyết định.

## 3. Lưu trữ và truy xuất — 10 năm

- **Hóa đơn chứng từ, sổ kế toán: lưu tối thiểu 10 năm** (NĐ 41/2018/NĐ-CP về lưu trữ
  tài liệu kế toán; hóa đơn điện tử cũng vậy). Bean **không bao giờ** gợi ý xoá hóa đơn;
  hóa đơn hủy chỉ đánh dấu `void`, bản gốc giữ nguyên.
- Sổ đã đăng (posted) là **bất biến**: không sửa, không xóa — sai sót xử lý bằng bút
  toán điều chỉnh ở kỳ sau.
- Khi xuất dữ liệu để đối chiếu/thanh tra: xuất kèm kỳ, ngày, chứng từ tham chiếu để
  truy vết được bút toán → hóa đơn gốc.

## 4. Checklist trước khi báo "sổ đã đúng"

1. Bút toán cân Nợ/Có theo VND quy đổi, đủ 2+ dòng, có ngày và kỳ.
2. Hóa đơn tham chiếu tồn tại trong sổ chứng từ, MST hợp lệ, thuế suất ∈ {0, 5, 8, 10}.
3. Tỷ giá ngày phát sinh đã có trong FX (giao dịch USD).
4. Tài khoản thuộc danh mục và đang nhận bút toán (active).
5. Kỳ chưa chốt; bút toán chỉ là **nháp** — nhắc người dùng đăng sổ.
