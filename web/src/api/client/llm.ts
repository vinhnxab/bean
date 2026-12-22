/**
 * LLM configuration: provider selection, model switching, profile CRUD.
 */

import type {
  LlmConfigResponse,
  LlmModelUpdateRequest,
  LlmModelUpdateResponse,
  LlmProviderCreateRequest,
  LlmProviderSwitchRequest,
  LlmProviderUpdateRequest,
} from "@/api/bindings";
import { requestJson } from "@/api/core";

export const llmApi = {
  /**
   * Cấu hình LLM runtime, cùng nguồn sự thật với lệnh `/model` (đổi runtime được).
   * Đã khử secret: chỉ trả *tên* biến môi trường và cờ `key_configured`.
   */
  llmConfig: (signal?: AbortSignal) => requestJson<LlmConfigResponse>("/api/config/llm", { signal }),

  /**
   * Đổi model runtime; model phải nằm trong `allowed_models` mà server đã trả.
   * Server trả 422 + `model_not_allowed` nếu model không được phép.
   */
  updateLlmModel: (request: LlmModelUpdateRequest) =>
    requestJson<LlmModelUpdateResponse>("/api/config/llm/model", { method: "PUT", body: request }),

  /**
   * Hot-swap provider theo profile đã khai báo trong `[[llm.providers]]`. Trả về
   * snapshot `LlmConfigResponse` sau khi switch (provider mới dùng cho lượt kế tiếp).
   * Lỗi 422: `profile_not_found` / `model_not_allowed` / `provider_build_failed`
   * (thiếu API key trong môi trường — key không bao giờ gửi qua body).
   */
  switchLlmProvider: (request: LlmProviderSwitchRequest) =>
    requestJson<LlmConfigResponse>("/api/config/llm/provider", { method: "PUT", body: request }),

  /**
   * Thêm profile vào `[[llm.providers]]` của bean.toml (CRUD từ UI). Trả snapshot
   * `LlmConfigResponse` sau khi thêm; 201 khi thành công.
   * Lỗi: 409 `profile_exists`, 422 `profile_invalid` / `invalid_provider`,
   * 503 `config_readonly` (server không biết đường bean.toml).
   */
  createLlmProvider: (request: LlmProviderCreateRequest) =>
    requestJson<LlmConfigResponse>("/api/config/llm/providers", { method: "POST", body: request }),

  /**
   * Sửa profile theo tên trên đường dẫn (tên không đổi được). Nếu profile đang
   * active, server rebuild provider ngay — lỗi thiếu key trả 422
   * `provider_build_failed` và giữ nguyên trạng thái cũ.
   */
  updateLlmProviderProfile: (name: string, request: LlmProviderUpdateRequest) =>
    requestJson<LlmConfigResponse>(`/api/config/llm/providers/${encodeURIComponent(name)}`, {
      method: "PUT",
      body: request,
    }),

  /** Xoá profile; 409 `profile_active` nếu profile đang active. */
  deleteLlmProviderProfile: (name: string) =>
    requestJson<LlmConfigResponse>(`/api/config/llm/providers/${encodeURIComponent(name)}`, {
      method: "DELETE",
      body: {},
    }),
};
