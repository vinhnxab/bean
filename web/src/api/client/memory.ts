/**
 * Persistent memory: file-based (MEMORY/USER) and tagged memories.
 */

import type {
  DeleteResponse,
  MemoryFileRequest,
  MemoryFileResponse,
  MemoryListResponse,
} from "@/api/bindings";
import { requestJson, withQuery } from "@/api/core";

export const memoryApi = {
  getMemoryFile: (name: "MEMORY" | "USER", signal?: AbortSignal) =>
    requestJson<MemoryFileResponse>(`/api/memory/files/${name}`, { signal }),

  putMemoryFile: (name: "MEMORY" | "USER", request: MemoryFileRequest) =>
    requestJson<MemoryFileResponse>(`/api/memory/files/${name}`, {
      method: "PUT",
      body: request,
    }),

  listMemories: (query = "", signal?: AbortSignal) =>
    requestJson<MemoryListResponse>(withQuery("/api/memories", { q: query, limit: 100 }), { signal }),

  deleteMemory: (id: number) =>
    requestJson<DeleteResponse>(`/api/memories/${id}`, { method: "DELETE", body: {} }),
};
