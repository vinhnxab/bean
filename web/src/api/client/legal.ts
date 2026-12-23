/**
 * Legal domain: documents, deadlines, invoice checks (M42).
 */

import { requestJson, withQuery } from "@/api/core";
import type { LegalCheckInvoicesResponse } from "@/api/generated/LegalCheckInvoicesResponse";
import type { LegalDeadlinesResponse } from "@/api/generated/LegalDeadlinesResponse";
import type { LegalDocumentApproveRequest } from "@/api/generated/LegalDocumentApproveRequest";
import type { LegalDocumentApproveResponse } from "@/api/generated/LegalDocumentApproveResponse";
import type { LegalDocumentCreateRequest } from "@/api/generated/LegalDocumentCreateRequest";
import type { LegalDocumentDto } from "@/api/generated/LegalDocumentDto";
import type { LegalDocumentStatusRequest } from "@/api/generated/LegalDocumentStatusRequest";
import type { LegalDocumentStatusResponse } from "@/api/generated/LegalDocumentStatusResponse";
import type { LegalDocumentsListResponse } from "@/api/generated/LegalDocumentsListResponse";

export const legalApi = {
  /** Sổ hồ sơ pháp lý, id tăng dần; bỏ `kind`/`status` = tất cả. */
  legalDocuments: (kind: string | null, status: string | null, limit: number | null, signal?: AbortSignal) =>
    requestJson<LegalDocumentsListResponse>(withQuery("/api/legal/documents", { kind, status, limit }), {
      signal,
    }),

  /** Tạo hồ sơ NHÁP (chưa hiệu lực; duyệt là bước riêng của admin). */
  createLegalDocument: (request: LegalDocumentCreateRequest) =>
    requestJson<LegalDocumentDto>("/api/legal/documents", { method: "POST", body: request }),

  /** Duyệt hồ sơ draft → active — admin + step-up mật khẩu (D39.3), ghi audit. */
  approveLegalDocument: (id: number, request: LegalDocumentApproveRequest) =>
    requestJson<LegalDocumentApproveResponse>(`/api/legal/documents/${id}/approve`, {
      method: "POST",
      body: request,
    }),

  /** Đánh dấu kết vòng đời `expired` | `terminated` — không có đường xoá (D39.4). */
  setLegalDocumentStatus: (id: number, request: LegalDocumentStatusRequest) =>
    requestJson<LegalDocumentStatusResponse>(`/api/legal/documents/${id}`, {
      method: "PATCH",
      body: request,
    }),

  /** Hạn kê khai/nộp thuế tính từ `as_of` (`YYYY-MM-DD`; bỏ trống = hôm nay). */
  legalDeadlines: (asOf: string | null, signal?: AbortSignal) =>
    requestJson<LegalDeadlinesResponse>(withQuery("/api/legal/deadlines", { as_of: asOf }), { signal }),

  /** Đối chiếu hình thức hóa đơn sổ kế toán (tham khảo, không thay cơ quan thuế). */
  legalCheckInvoices: (limit: number | null, signal?: AbortSignal) =>
    requestJson<LegalCheckInvoicesResponse>(withQuery("/api/legal/check/invoices", { limit }), { signal }),
};
