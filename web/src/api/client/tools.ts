/**
 * Tools registry and project allowlist (D32): tool enable/disable and persistent approval.
 */

import type {
  ProjectAllowListResponse,
  ProjectAllowRevokeResponse,
  ToolListResponse,
  ToolToggleResponse,
} from "@/api/bindings";
import { requestJson, withQuery } from "@/api/core";

export const toolsApi = {
  /**
   * Tool đang chạy trong agent, **đã lọc theo RBAC ở server**.
   *
   * `total` là tổng registry, `tools.length` là phần người gọi được thấy — hai số
   * khác nhau là cố ý để UI nói được "27 tool đang chạy, bạn thấy 12" thay vì để
   * người dùng tưởng Bean chỉ có 12 tool.
   */
  listTools: (signal?: AbortSignal) => requestJson<ToolListResponse>("/api/tools", { signal }),

  /**
   * Bật/tắt tool runtime (chỉ admin). Server persist DB trước, mutate registry sau;
   * tool bị tắt biến mất khỏi payload model và bị chặn ở tầng thực thi.
   */
  setToolEnabled: (name: string, enabled: boolean) =>
    requestJson<ToolToggleResponse>(`/api/tools/${encodeURIComponent(name)}/enabled`, {
      method: "PUT",
      body: { enabled },
    }),

  /**
   * Allowlist "Luôn cho phép (project)" (D32) — các tool `Confirm` đã được duyệt
   * bền vững theo project, sống qua restart. Xem: mọi phiên đăng nhập; thu hồi:
   * chỉ admin (403 `admin_required` khi RBAC bật mà role khác).
   */
  listProjectAllows: (signal?: AbortSignal) =>
    requestJson<ProjectAllowListResponse>("/api/project-allows", { signal }),

  revokeProjectAllow: (tool: string, project: string) =>
    requestJson<ProjectAllowRevokeResponse>(
      withQuery(`/api/project-allows/${encodeURIComponent(tool)}`, { project }),
      { method: "DELETE", body: {} },
    ),
};
