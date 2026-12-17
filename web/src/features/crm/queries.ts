import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";

import { api } from "@/api/client";

/**
 * Hooks TanStack Query của màn CRM (M43, D40) — mọi endpoint `/api/crm/*`.
 *
 * # Quy ước (bám `features/legal/queries.ts`)
 *
 * - Dữ liệu đọc luôn lấy qua query với khoá `crm…`; sau mutation thành công
 *   thì invalidate **toàn bộ tiền tố `crm`**: lưu trữ một liên hệ làm đổi cả
 *   danh bạ lẫn danh sách follow-up, tách lẻ dễ sót.
 * - Khoá query định nghĩa tại đây để feature tự chứa.
 * - Mật khẩu step-up chỉ đi qua tham số mutation, KHÔNG bao giờ nằm trong query
 *   key hay cache (mục 15.6).
 */

const crmKeys = {
  contacts: (q: string, includeArchived: boolean) => ["crm", "contacts", { q, includeArchived }] as const,
  touches: (contactId: number) => ["crm", "touches", contactId] as const,
  followups: (days: number) => ["crm", "followups", { days }] as const,
};

/**
 * Tra danh bạ theo từ khóa. `q` bắt buộc khác rỗng — server từ chối 422 khi
 * thiếu (bất biến D40: không có cách liệt kê toàn bộ danh bạ). `q` rỗng/đang
 * gở thì query **tắt** (`enabled: false`).
 */
export function useCrmContacts(q: string, includeArchived: boolean) {
  const trimmed = q.trim();
  return useQuery({
    queryKey: crmKeys.contacts(trimmed, includeArchived),
    queryFn: ({ signal }) => api.crmContacts(trimmed, includeArchived, null, signal),
    enabled: trimmed !== "",
  });
}

/** Lịch sử tiếp xúc của một liên hệ (mới nhất trước). `contactId > 0` mới chạy. */
export function useCrmTouches(contactId: number) {
  return useQuery({
    queryKey: crmKeys.touches(contactId),
    queryFn: ({ signal }) => api.crmTouches(contactId, signal),
    enabled: contactId > 0,
  });
}

/** Follow-up đến hạn trong `days` ngày tới (hoặc đã trễ), sớm nhất trước. */
export function useCrmFollowups(days: number) {
  return useQuery({
    queryKey: crmKeys.followups(days),
    queryFn: ({ signal }) => api.crmFollowups(days, signal),
  });
}

/** Lưu trữ liên hệ — admin + step-up mật khẩu, quyết định của người dùng. */
export function useArchiveCrmContact() {
  const invalidate = useCrmInvalidate();
  return useMutation({
    mutationFn: (input: { id: number; password: string }) =>
      api.crmArchiveContact(input.id, { password: input.password }),
    onSuccess: () => invalidate(),
  });
}

/** Mutation gốc của feature: gọi xong thì invalidate mọi query `crm`. */
function useCrmInvalidate() {
  const queryClient = useQueryClient();
  return () => queryClient.invalidateQueries({ queryKey: ["crm"] });
}

/** Lấy `message` từ lỗi API để hiển thị; lỗi trống/không phải Error thì `null`. */
export function crmErrorMessage(error: unknown): string | null {
  return error instanceof Error && error.message !== "" ? error.message : null;
}
