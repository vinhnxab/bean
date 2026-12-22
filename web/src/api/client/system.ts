/**
 * System status, restart, hardware monitoring, MCP servers, role-based access.
 */

import type { RoleAssignmentsRequest } from "@/api/generated/RoleAssignmentsRequest";
import type { RoleCreateRequest } from "@/api/generated/RoleCreateRequest";
import type { RoleMutateResponse } from "@/api/generated/RoleMutateResponse";
import type { RoleUpdateRequest } from "@/api/generated/RoleUpdateRequest";
import type { UpdateCheckDto } from "@/api/generated/UpdateCheckDto";
import type {
  AgentListResponse,
  HardwareAlertsResponse,
  HardwareHistoryResponse,
  HardwareSnapshotResponse,
  McpServerListResponse,
  RestartResponse,
  StatusResponse,
  SystemResponse,
  UsageListResponse,
} from "@/api/bindings";
import { requestJson, withQuery } from "@/api/core";

export const systemApi = {
  /**
   * Danh sách agent cho HUB. Server đã lọc theo RBAC **trước khi** trả, nên
   * response chỉ chứa domain mà vai trò của người gọi được phép thấy — client
   * không cần (và không được) lọc lần nữa bằng cách ẩn/hiện.
   */
  listAgents: (signal?: AbortSignal) => requestJson<AgentListResponse>("/api/agents", { signal }),

  /**
   * MCP server đã khai báo + trạng thái suy ra từ registry.
   *
   * API **không** trả `env` của server: giá trị biến môi trường là secret, và tên
   * biến cũng gợi ý loại credential đang dùng.
   */
  listMcpServers: (signal?: AbortSignal) => requestJson<McpServerListResponse>("/api/mcp", { signal }),

  /** Token đã dùng theo từng ngày (server clamp 1–31 ngày). */
  usage: (days = 14, signal?: AbortSignal) =>
    requestJson<UsageListResponse>(withQuery("/api/usage", { days }), { signal }),

  /**
   * M39 — phần cứng chỉ đọc. Module tắt trả 404 `module_disabled`; thiếu tag
   * `hardware-read` trả 403 — query tự xử hai trạng thái này thay vì retry.
   */
  hardwareSnapshot: (signal?: AbortSignal) =>
    requestJson<HardwareSnapshotResponse>("/api/hardware", { signal }),

  /** Chuỗi một metric đã downsample (tối đa 300 điểm). */
  hardwareHistory: (metric: string, minutes: number, scope?: string | null, signal?: AbortSignal) =>
    requestJson<HardwareHistoryResponse>(
      withQuery("/api/hardware/history", { metric, minutes, scope: scope ?? null }),
      { signal },
    ),

  /** Sự kiện cảnh báo gần đây + rule đang firing. */
  hardwareAlerts: (limit = 50, signal?: AbortSignal) =>
    requestJson<HardwareAlertsResponse>(withQuery("/api/hardware/alerts", { limit }), { signal }),

  /**
   * Cấu hình LLM runtime **đã khử secret** — API key, bot token và MCP `env` không bao
   * giờ đi qua endpoint này; chỉ có *tên* biến môi trường của API key.
   */
  system: (signal?: AbortSignal) => requestJson<SystemResponse>("/api/system", { signal }),

  status: (signal?: AbortSignal) => requestJson<StatusResponse>("/api/status", { signal }),

  /**
   * Yêu cầu restart in-process (M31): server trả 202 rồi tự tắt êm + exec lại
   * binary. WS đứt và tự nối lại (cơ chế sẵn có); 409 khi còn run chạy hoặc
   * restart trước đó chưa hoàn tất.
   */
  systemRestart: () => requestJson<RestartResponse>("/api/system/restart", { method: "POST", body: {} }),

  /**
   * Danh sách role RBAC + map gán identity (M38) — đọc từ đĩa, mọi user đã đăng
   * nhập. Chỉ đọc; mutation cần admin + step-up mật khẩu.
   */
  roles: (signal?: AbortSignal) => requestJson<RoleMutateResponse>("/api/settings/roles", { signal }),

  /**
   * Tạo role mới trong `[[roles]]` (M38) — admin + step-up mật khẩu. Ghi
   * `bean.toml` + validate fail-closed; hiệu lực sau restart. Lỗi: 401
   * `invalid_password`, 403 `admin_required`, 409 `role_exists`,
   * 422 `role_required`/`role_reserved`, 503 `config_readonly`.
   */
  createRole: (request: RoleCreateRequest) =>
    requestJson<RoleMutateResponse>("/api/settings/roles", {
      method: "POST",
      body: request,
      redirectOnUnauthorized: false,
    }),

  /**
   * Sửa role (ghi đè toàn bộ tag) — admin + step-up mật khẩu. Lỗi: 404
   * `role_not_found`, 409 `last_admin`, 422 `role_required`.
   */
  updateRole: (name: string, request: RoleUpdateRequest) =>
    requestJson<RoleMutateResponse>(`/api/settings/roles/${encodeURIComponent(name)}`, {
      method: "PUT",
      body: request,
      redirectOnUnauthorized: false,
    }),

  /**
   * Xoá role — admin + step-up mật khẩu (qua query). Chặn 409 `role_in_use` nếu
   * role đang được gán cho identity nào đó.
   */
  deleteRole: (name: string, password: string) =>
    requestJson<RoleMutateResponse>(
      `/api/settings/roles/${encodeURIComponent(name)}?password=${encodeURIComponent(password)}`,
      { method: "DELETE", redirectOnUnauthorized: false },
    ),

  /**
   * Gán lại toàn bộ map identity → role (`agent.user_roles`) — admin + step-up.
   * Map rỗng ⇒ RBAC tắt. Lỗi: 409 `would_lock_out_admin`, 422 `role_not_found`.
   */
  setRoleAssignments: (request: RoleAssignmentsRequest) =>
    requestJson<RoleMutateResponse>("/api/settings/roles/assignments", {
      method: "POST",
      body: request,
      redirectOnUnauthorized: false,
    }),

  /**
   * Kiểm tra bản mới trên GitHub Releases (M30) — chỉ hỏi, không tải/cài.
   * Lỗi: 403 `admin_required`, 502 `update_check_failed`, 422
   * `update_platform_unsupported`, 404 `no_stable_release`.
   */
  checkUpdate: (signal?: AbortSignal) => requestJson<UpdateCheckDto>("/api/update/check", { signal }),
};
