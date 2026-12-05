import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api } from "@/api/client";
import { queryKeys } from "@/features/auth/queries";

/**
 * Danh sách tool của agent.
 *
 * Registry vẫn chỉ đổi khi Bean khởi động lại (hoặc MCP server reconnect), nhưng
 * cờ `enabled` từng tool đổi được **tại runtime** qua toggle — mutation tương ứng
 * tự invalidate cache này ngay khi server xác nhận.
 */
export function useTools() {
  return useQuery({
    queryKey: queryKeys.tools,
    queryFn: ({ signal }) => api.listTools(signal),
    staleTime: 60_000,
  });
}

/**
 * Bật/tắt một tool (chỉ admin). Server trả trạng thái mới sau khi đã persist DB
 * **và** mutate registry; không có optimistic update — switch phải phản ánh đúng
 * trạng thái server đã xác nhận, không phải trạng thái client đoán trước.
 */
export function useSetToolEnabled() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: ({ name, enabled }: { name: string; enabled: boolean }) => api.setToolEnabled(name, enabled),
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: queryKeys.tools });
    },
  });
}

/**
 * Allowlist "Luôn cho phép (project)" (D32) — tool `Confirm` đã được duyệt bền
 * vững theo project (bảng `project_tool_allows`), sống qua restart và chia sẻ
 * mọi user/agent con cùng project.
 */
export function useProjectAllows() {
  return useQuery({
    queryKey: queryKeys.projectAllows,
    queryFn: ({ signal }) => api.listProjectAllows(signal),
    staleTime: 30_000,
  });
}

/**
 * Thu hồi một dòng allowlist (chỉ admin). Idempotent: tool không có trong
 * allowlist trả `revoked: false` — vẫn invalidate để UI đồng bộ server.
 */
export function useRevokeProjectAllow() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: ({ tool, project }: { tool: string; project: string }) =>
      api.revokeProjectAllow(tool, project),
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: queryKeys.projectAllows });
    },
  });
}

/** Nhãn rủi ro → tone của `Badge`; tone mang cả hình khối, không chỉ màu. */
export function riskTone(risk: "safe" | "confirm" | "dangerous") {
  switch (risk) {
    case "dangerous":
      return "danger" as const;
    case "confirm":
      return "awaiting" as const;
    default:
      return "idle" as const;
  }
}
