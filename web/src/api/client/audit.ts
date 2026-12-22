/**
 * Audit log: read-only access to tool calls and login events.
 */

import type { AuditListResponse } from "@/api/bindings";
import { requestJson, withQuery } from "@/api/core";

export const auditApi = {
  /**
   * Trang audit mới nhất (cũ hơn `before`).
   *
   * `limit` mặc định khớp `AUDIT_PAGE_SIZE` của màn Audit; widget HUB truyền số
   * nhỏ hơn vì nó chỉ hiện 5 dòng — tải 25 dòng rồi cắt còn 5 là tải thừa mà
   * người dùng không đợi được. Server clamp tối đa 500.
   */
  listAudit: (before: number | null = null, signal?: AbortSignal, limit = 25) =>
    requestJson<AuditListResponse>(withQuery("/api/audit", { before, limit }), { signal }),
};
