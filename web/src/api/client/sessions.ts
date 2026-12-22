/**
 * Chat session management: CRUD, messages, context usage.
 */

import type {
  ContextUsageDto,
  CreateSessionRequest,
  DeleteResponse,
  MessageDto,
  MessageListResponse,
  OkResponse,
  SessionDto,
  SessionListResponse,
  SessionQuery,
  UpdateSessionRequest,
} from "@/api/bindings";
import { requestJson, withQuery } from "@/api/core";

export type SessionListOptions = Partial<SessionQuery>;

export const sessionsApi = {
  listSessions: (query: SessionListOptions = {}, signal?: AbortSignal) =>
    requestJson<SessionListResponse>(
      withQuery("/api/sessions", {
        q: query.q ?? null,
        archived: query.archived ?? false,
        limit: query.limit ?? 100,
      }),
      { signal },
    ),

  createSession: (request: CreateSessionRequest) =>
    requestJson<SessionDto>("/api/sessions", { method: "POST", body: request }),

  updateSession: (id: number, request: UpdateSessionRequest) =>
    requestJson<OkResponse>(`/api/sessions/${id}`, { method: "PATCH", body: request }),

  deleteSession: (id: number) =>
    requestJson<DeleteResponse>(`/api/sessions/${id}`, { method: "DELETE", body: {} }),

  listMessages: (sessionId: number, before: number | null, signal?: AbortSignal) =>
    requestJson<MessageListResponse>(
      withQuery(`/api/sessions/${sessionId}/messages`, { before, limit: 30 }),
      { signal },
    ),

  /** Mức dùng context của phiên (ước lượng chars/4) — chỉ báo còn bao nhiêu. */
  sessionContext: (sessionId: number, signal?: AbortSignal) =>
    requestJson<ContextUsageDto>(`/api/sessions/${sessionId}/context`, { signal }),

  getMessage: (messageId: number, signal?: AbortSignal) =>
    requestJson<MessageDto>(`/api/messages/${messageId}`, { signal }),
};
