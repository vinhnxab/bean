import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";

import { api } from "@/api/client";

/**
 * Hooks TanStack Query của màn Pháp lý (M42) — mọi endpoint `/api/legal/*`.
 *
 * # Quy ước (bám `features/finance/queries.ts`)
 *
 * - Dữ liệu đọc luôn lấy qua query với khoá `legal…`; sau mutation thành công
 *   thì invalidate **toàn bộ tiền tố `legal`**: duyệt một hồ sơ làm đổi cả sổ
 *   hồ sơ lẫn trạng thái hiển thị, tách lẻ dễ sót.
 * - Khoá query định nghĩa tại đây (không đưa vào `features/auth/queries.ts`)
 *   để feature tự chứa: màn pháp lý không đụng file dùng chung của feature khác.
 * - Mật khẩu step-up chỉ đi qua tham số mutation, KHÔNG bao giờ nằm trong query
 *   key hay cache (mục 15.6).
 */

/** Loại hồ sơ pháp lý chọn được — khớp enum phía server (`legal.documents`). */
export const LEGAL_DOCUMENT_KINDS = ["contract", "license", "minutes", "other"] as const;
export type LegalDocumentKind = (typeof LEGAL_DOCUMENT_KINDS)[number];

/** Trạng thái vòng đời hồ sơ: nháp → hiệu lực → hết hiệu lực/chấm dứt. */
export const LEGAL_DOCUMENT_STATUSES = ["draft", "active", "expired", "terminated"] as const;
export type LegalDocumentStatus = (typeof LEGAL_DOCUMENT_STATUSES)[number];

/** Giá trị "không lọc" của select — hook sẽ đổi thành `null` khi gọi API. */
export type LegalFilterAll = "all";

const legalKeys = {
  documents: (kind: string, status: string) => ["legal", "documents", { kind, status }] as const,
  deadlines: (asOf: string) => ["legal", "deadlines", { asOf }] as const,
  checkInvoices: (limit: number) => ["legal", "check-invoices", { limit }] as const,
};

/** Sổ hồ sơ pháp lý theo bộ lọc (`all` = không gửi tham số tương ứng). */
export function useLegalDocuments(
  kind: LegalDocumentKind | LegalFilterAll,
  status: LegalDocumentStatus | LegalFilterAll,
) {
  return useQuery({
    queryKey: legalKeys.documents(kind, status),
    queryFn: ({ signal }) =>
      api.legalDocuments(kind === "all" ? null : kind, status === "all" ? null : status, null, signal),
  });
}

/** Tạo hồ sơ NHÁP (tag legal-draft, chưa có hiệu lực). */
export function useCreateLegalDocument() {
  const invalidate = useLegalInvalidate();
  return useMutation({
    mutationFn: (request: Parameters<typeof api.createLegalDocument>[0]) => api.createLegalDocument(request),
    onSuccess: () => invalidate(),
  });
}

/** Duyệt hồ sơ draft → active — admin + step-up mật khẩu, quyết định của người dùng. */
export function useApproveLegalDocument() {
  const invalidate = useLegalInvalidate();
  return useMutation({
    mutationFn: (input: { id: number; password: string }) =>
      api.approveLegalDocument(input.id, { password: input.password }),
    onSuccess: () => invalidate(),
  });
}

/** Đánh dấu kết vòng đời (`expired` | `terminated`) — không có đường xoá (D39.4). */
export function useSetLegalDocumentStatus() {
  const invalidate = useLegalInvalidate();
  return useMutation({
    mutationFn: (input: { id: number; status: "expired" | "terminated" }) =>
      api.setLegalDocumentStatus(input.id, { status: input.status }),
    onSuccess: () => invalidate(),
  });
}

/** Hạn kê khai/nộp thuế tính từ `asOf` (`YYYY-MM-DD`, rỗng = hôm nay). */
export function useLegalDeadlines(asOf: string) {
  return useQuery({
    queryKey: legalKeys.deadlines(asOf),
    queryFn: ({ signal }) => api.legalDeadlines(asOf === "" ? null : asOf, signal),
  });
}

/** Đối chiếu hình thức hóa đơn sổ kế toán (`limit` 1..=200). */
export function useLegalCheckInvoices(limit: number) {
  return useQuery({
    queryKey: legalKeys.checkInvoices(limit),
    queryFn: ({ signal }) => api.legalCheckInvoices(limit, signal),
  });
}

/** Mutation gốc của feature: gọi xong thì invalidate mọi query `legal`. */
function useLegalInvalidate() {
  const queryClient = useQueryClient();
  return () => queryClient.invalidateQueries({ queryKey: ["legal"] });
}

/** Lấy `message` từ lỗi API để hiển thị; lỗi trống/không phải Error thì `null`. */
export function legalErrorMessage(error: unknown): string | null {
  return error instanceof Error && error.message !== "" ? error.message : null;
}
