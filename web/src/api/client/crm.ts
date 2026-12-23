/**
 * CRM domain: contacts, touches, followups, archive (M40).
 */

import { requestJson, withQuery } from "@/api/core";
import type { CrmArchiveRequest } from "@/api/generated/CrmArchiveRequest";
import type { CrmArchiveResponse } from "@/api/generated/CrmArchiveResponse";
import type { CrmContactsListResponse } from "@/api/generated/CrmContactsListResponse";
import type { CrmFollowupsResponse } from "@/api/generated/CrmFollowupsResponse";
import type { CrmTouchesResponse } from "@/api/generated/CrmTouchesResponse";

export const crmApi = {
  /** Tra danh bạ CRM theo từ khóa — `q` bắt buộc khác rỗng (D40: không đọc toàn bộ). */
  crmContacts: (q: string, includeArchived: boolean, limit: number | null, signal?: AbortSignal) =>
    requestJson<CrmContactsListResponse>(
      withQuery("/api/crm/contacts", { q, include_archived: includeArchived || null, limit }),
      { signal },
    ),

  /** Lịch sử tiếp xúc của một liên hệ (mới nhất trước). */
  crmTouches: (id: number, signal?: AbortSignal) =>
    requestJson<CrmTouchesResponse>(`/api/crm/contacts/${id}/touches`, { signal }),

  /** Follow-up đến hạn trong `days` ngày tới (hoặc đã trễ), sớm nhất trước. */
  crmFollowups: (days: number, signal?: AbortSignal) =>
    requestJson<CrmFollowupsResponse>(withQuery("/api/crm/followups", { days }), { signal }),

  /** Lưu trữ liên hệ CRM — admin + step-up mật khẩu (D40), ghi audit. */
  crmArchiveContact: (id: number, request: CrmArchiveRequest) =>
    requestJson<CrmArchiveResponse>(`/api/crm/contacts/${id}/archive`, {
      method: "POST",
      body: request,
    }),
};
