/**
 * Workspace: file tree and editor (Phase 1).
 */

import { requestJson, withQuery } from "@/api/core";
import type { WorkspaceFileListResponse } from "@/api/generated/WorkspaceFileListResponse";
import type { WorkspaceFileResponse } from "@/api/generated/WorkspaceFileResponse";
import type { WorkspaceFileWriteRequest } from "@/api/generated/WorkspaceFileWriteRequest";
import type { WorkspaceFileWriteResponse } from "@/api/generated/WorkspaceFileWriteResponse";

export const workspaceApi = {
  /** Danh sách đường dẫn file trong workspace cho file tree (đã bỏ `.git/`). */
  listWorkspaceFiles: (signal?: AbortSignal) =>
    requestJson<WorkspaceFileListResponse>("/api/workspace/files", { signal }),

  /**
   * Đọc nội dung file text — lỗi ổn định: 403 `not_in_workspace`, 404
   * `file_not_found`, 422 `binary_file`.
   */
  getWorkspaceFile: (path: string, signal?: AbortSignal) =>
    requestJson<WorkspaceFileResponse>(withQuery("/api/workspace/file", { path }), { signal }),

  /**
   * Ghi đè file (tạo mới được, tự tạo thư mục cha). Người dùng bấm Lưu trên
   * editor là hành động chủ động của người thật — không qua confirm như tool
   * của agent, nhưng server vẫn bắt path jail + audit `workspace.write`.
   * Lỗi ổn định: 403 `not_in_workspace`, 422 `invalid_path`/`content_too_large`.
   */
  saveWorkspaceFile: (request: WorkspaceFileWriteRequest) =>
    requestJson<WorkspaceFileWriteResponse>("/api/workspace/file", {
      method: "PUT",
      body: request,
    }),
};
