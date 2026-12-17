---
name: tai-chinh-doanh-nghiep
description: Dùng khi cần phân tích sức khỏe tài chính doanh nghiệp — đọc báo cáo tài chính, quản lý dòng tiền, vốn lưu động, ngân sách, tỷ giá VND/USD. Kèm nguyên tắc quản lý tài chính cốt lõi cho chủ doanh nghiệp nhỏ.
---
# Tài chính doanh nghiệp — những điều quan trọng trong quản lý tài chính

Skill này là nền kiến thức khi người dùng hỏi về tài chính công ty hoặc nhờ phân tích
dữ liệu từ sổ kế toán của Bean (màn Kế toán, tool `finance_report`).

## 1. Ba báo cáo tài chính và câu trả lời của từng báo cáo

| Báo cáo | Câu hỏi cốt lõi | Ghi nhớ |
|---|---|---|
| Bảng cân đối kế toán (Balance Sheet) | Công ty **có** gì, nợ bao nhiêu? | Tài sản = Nợ phải trả + Vốn chủ sở hữu, luôn cân |
| Báo cáo kết quả kinh doanh (P&L) | Công ty **kiếm** được tiền không? | Doanh thu − giá vốn = Lãi gộp; trừ chi phí = Lãi thuần |
| Báo cáo lưu chuyển tiền tệ (Cash Flow) | Tiền **thực** ra vào thế nào? | Lãi trên giấy ≠ tiền trong tài khoản — công ty chết vì hết tiền, không phải vì lỗ |

Trong Bean: bảng cân đối và P&L lấy từ `GET /api/finance/reports/…` (chỉ tính bút toán
đã đăng sổ); lưu chuyển tiền tệ suy ra từ hóa đơn đầu vào/đầu ra + trạng thái thanh toán.

## 2. Dòng tiền và vốn lưu động

- **Vốn lưu động** = Tài sản ngắn hạn − Nợ ngắn hạn. Âm kéo dài là dấu hiệu thiếu tiền trả nợ đến hạn.
- Theo dõi **kỳ thu tiền bình quân** (ngày trung bình khách trả tiền) và **kỳ trả nhà cung cấp**; nếu thu chậm hơn trả thì doanh thu tốt cũng vẫn kiệt quệ tiền.
- Giữ **dự phòng tiền** đủ chi phí vận hành tối thiểu 2–3 tháng; không trộn tiền công ty với tiền cá nhân.
- Khi dự báo: doanh thu tăng thường cần thêm tiền mặt cho tồn kho và công nợ **trước** khi tiền về.

## 3. Ngân sách và điểm hòa vốn

- So sánh **ngân sách vs thực tế** từng kỳ (`reports/budget`) là công cụ kiểm soát sớm nhất: chênh lệch > 10–15% cần giải thích, không chỉ ghi nhận.
- **Điểm hòa vốn** = chi phí cố định / (tỷ lệ lãi gộp). Biết con số này mới biết doanh thu tối thiểu để sống.
- Phân loại chi phí **cố định** (lương cứng, thuê nhà) và **biến đổi** (vật liệu, hoa hồng) trước khi quyết định cắt giảm.

## 4. Hai đồng tiền VND/USD

- Sổ gốc quy về VND (`amount_base_minor`); quy đổi theo tỷ giá **theo ngày phát sinh** lưu trong FX của Bean.
- Nắm giữ tài sản/nợ bằng USD tạo **lãi/lỗ tỷ giá** — phải ghi nhận, không gộp lẫn với lãi kinh doanh.
- Báo cáo bằng hai tiền tệ: làm việc nội bộ dùng đồng tiền phát sinh, tổng hợp luôn quy VND để không cộng nhầm khác tiền tệ.

## 5. Báo động đỏ cần nêu ngay cho người dùng

1. Lãi gộp giảm liên tục nhiều kỳ dù doanh thu tăng → chênh giá bán/chi phí đầu vào.
2. Hóa đơn phải thu tăng nhanh hơn doanh thu → bán chịu mất kiểm soát.
3. Nợ ngắn hạn > tài sản ngắn hạn và tiền mặt dưới dự phòng.
4. Chi phí cố định chiếm quá lớn so với doanh thu (cấu trúc cứng, khó co lại khi doanh thu giảm).
5. Sổ có bút toán chưa đăng mà người dùng hỏi số liệu — báo cáo chỉ tính bút toán đã đăng, phải nhắc.

## 6. Ranh giới của Bean

- Bean giúp **ghi sổ, tổng hợp, cảnh báo**; quyết định tài chính quan trọng thuộc về người dùng.
- Mọi bút toán chỉ là **nháp** cho đến khi người dùng duyệt đăng sổ (step-up mật khẩu) — không bao giờ tự cho rằng số đã vào sổ.
- Tuân thủ sổ kế toán: `skills/ke-toan-so-sach`, chuẩn và pháp lý: `skills/hop-chuan-ifrs-luat-vn`.
