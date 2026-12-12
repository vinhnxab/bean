import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import type { WorkspaceFileWriteRequest } from "@/api/bindings";
import { api } from "@/api/client";
import { queryKeys } from "@/features/auth/queries";

/** Danh sách đường dẫn file workspace cho file tree. */
export function useWorkspaceFiles() {
  return useQuery({
    queryKey: queryKeys.workspaceFiles,
    queryFn: ({ signal }) => api.listWorkspaceFiles(signal),
    staleTime: 30_000,
  });
}

/**
 * Nội dung một file — chỉ bật khi `enabled` (chưa chọn file thì không gọi).
 * Lỗi ổn định từ server: 403 `not_in_workspace`, 404 `file_not_found`,
 * 422 `binary_file` — UI hiện đúng ý từng mã.
 */
export function useWorkspaceFile(path: string, enabled: boolean) {
  return useQuery({
    queryKey: queryKeys.workspaceFile(path),
    queryFn: ({ signal }) => api.getWorkspaceFile(path, signal),
    enabled: enabled && path !== "",
  });
}

/** Lưu file (PUT) — xong thì invalidate danh sách (file mới/đổi tên) + nội dung. */
export function useSaveWorkspaceFile() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (request: WorkspaceFileWriteRequest) => api.saveWorkspaceFile(request),
    onSuccess: (data) => {
      void queryClient.invalidateQueries({ queryKey: queryKeys.workspaceFiles });
      void queryClient.invalidateQueries({ queryKey: queryKeys.workspaceFile(data.path) });
    },
  });
}
