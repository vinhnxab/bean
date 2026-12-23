/**
 * Configuration: unified settings, secrets, voice push-to-talk, LAN/host mode.
 */

import type {
  LanAccessDto,
  LanAccessMutateResponse,
  LanAccessRequest,
  SecretsListResponse,
  SettingsListResponse,
  SettingsPatchRequest,
  SettingsPatchResponse,
  SettingsTestResponse,
  VoiceStatusResponse,
  VoiceSynthesizeRequest,
  VoiceSynthesizeResponse,
  VoiceTranscribeRequest,
  VoiceTranscribeResponse,
  VoiceUpdateRequest,
} from "@/api/bindings";
import { requestJson } from "@/api/core";
import type { HostModeDto } from "@/api/generated/HostModeDto";
import type { HostModeMutateResponse } from "@/api/generated/HostModeMutateResponse";
import type { HostModeRequest } from "@/api/generated/HostModeRequest";

/**
 * Body PUT secret — viết tại đây thay vì dùng `SecretPutRequest` của generated vì
 * `api.putSecret` nhận tham số rời (value, password) và người gọi **không được** giữ
 * object này trong cache/state nào sau khi gửi.
 */
export interface SecretPutRequestPayload {
  value: string;
  password: string;
}

export const settingsApi = {
  /**
   * Bảng thiết lập thống nhất (M29): schema + giá trị hiệu lực + nguồn. Không có
   * secret — secret đi qua `api.secrets` và chỉ có cờ `set`.
   */
  settings: (signal?: AbortSignal) => requestJson<SettingsListResponse>("/api/settings", { signal }),

  /**
   * Ghi một khoá tầng A. Giá trị là chuỗi, server tự parse theo kiểu của khoá.
   * Lỗi: 403 `cli_only` (tầng B), 422 `unknown_setting`/`invalid_value`,
   * 503 `config_readonly`.
   */
  patchSetting: (request: SettingsPatchRequest) =>
    requestJson<SettingsPatchResponse>("/api/settings", { method: "PATCH", body: request }),

  /**
   * Trạng thái truy cập LAN (D21.x): chế độ hiện hành, IP LAN dò được trên server,
   * cổng và URL. Chỉ đọc, mọi user đã đăng nhập.
   */
  lanAccess: (signal?: AbortSignal) => requestJson<LanAccessDto>("/api/settings/lan-access", { signal }),

  /**
   * Bật/tắt truy cập LAN (D21.x): ghi atomic 3 khoá tầng B `web.*` — cần mật khẩu
   * (step-up) và chỉ admin. Hiệu lực sau `scripts/beanctl restart`. Lỗi: 401
   * `invalid_password`, 403 `admin_required`, 422 `lan_ip_unavailable`,
   * 503 `config_readonly`/`audit_unavailable`.
   */
  setLanAccess: (request: LanAccessRequest) =>
    requestJson<LanAccessMutateResponse>("/api/settings/lan-access", {
      method: "POST",
      body: request,
    }),

  /**
   * Trạng thái host mode (D22.2): mode trên đĩa (sẽ hiệu lực) vs mode đang chạy,
   * cần mật khẩu máy không (fail-closed) và cờ pending cho gợi ý restart. Chỉ
   * đọc, mọi user đã đăng nhập.
   */
  hostMode: (signal?: AbortSignal) => requestJson<HostModeDto>("/api/settings/host-mode", { signal }),

  /**
   * Bật/tắt host mode (D22.2): ghi `security.sandbox.mode` (`host`/`docker`) —
   * admin + step-up mật khẩu máy khi request ghi đĩa. Hiệu lực sau restart. Lỗi:
   * 401 `os_password_required`/`invalid_os_password`, 429 `rate_limited`, 403
   * `admin_required`, 503 `os_auth_unavailable`/`config_readonly`.
   */
  setHostMode: (request: HostModeRequest) =>
    requestJson<HostModeMutateResponse>("/api/settings/host-mode", {
      method: "POST",
      body: request,
      // 401 ở đây là step-up mật khẩu máy (thiếu/sai), không phải hết phiên —
      // hiện lỗi tại form, không điều hướng về /login (như `login`).
      redirectOnUnauthorized: false,
    }),

  /**
   * Trạng thái voice (M27). UI gọi một lần để quyết định có hiện nút mic.
   * Voice tắt vẫn trả 200 với `enabled: false` — không phải lỗi.
   */
  voiceStatus: (signal?: AbortSignal) => requestJson<VoiceStatusResponse>("/api/voice", { signal }),

  /**
   * Bật/tắt voice lúc chạy (chỉ admin). Provider STT/TTS phải đã dựng được lúc
   * khởi động (`configured = true`), nếu không server trả 409 `voice_not_configured`.
   * Trạng thái persist vào file state nên giữ nguyên sau restart.
   */
  updateVoice: (request: VoiceUpdateRequest) =>
    requestJson<VoiceStatusResponse>("/api/voice", { method: "PATCH", body: request }),

  /** STT: audio base64 trong JSON (xem `VoiceTranscribeRequest`). */
  transcribe: (request: VoiceTranscribeRequest) =>
    requestJson<VoiceTranscribeResponse>("/api/voice/transcribe", { method: "POST", body: request }),

  /** TTS: trả audio base64 để client dựng `Blob` và phát. */
  synthesize: (request: VoiceSynthesizeRequest) =>
    requestJson<VoiceSynthesizeResponse>("/api/voice/synthesize", { method: "POST", body: request }),

  /**
   * Secret slot: **không bao giờ** có giá trị — chỉ `set`/`source` và cờ bị env che.
   */
  secrets: (signal?: AbortSignal) => requestJson<SecretsListResponse>("/api/secrets", { signal }),

  /**
   * Lưu secret vào `secrets.env` (step-up mật khẩu, D19.5). Lỗi: 401
   * `invalid_password`, 429 `rate_limited`, 422 `unknown_slot`.
   */
  putSecret: (name: string, request: SecretPutRequestPayload) =>
    requestJson<string>(`/api/secrets/${encodeURIComponent(name)}`, {
      method: "PUT",
      body: request,
    }),

  /** Xoá secret khỏi `secrets.env` (step-up mật khẩu). */
  deleteSecret: (name: string, password: string) =>
    requestJson<string>(`/api/secrets/${encodeURIComponent(name)}`, {
      method: "DELETE",
      body: { password },
    }),

  /**
   * Kiểm tra kết nối (`llm` | `voice` | `telegram` | `search`) — cùng probe với
   * `bean doctor --online`, mọi lỗi đã redact secret.
   */
  testConnection: (target: string) =>
    requestJson<SettingsTestResponse>(`/api/settings/test/${encodeURIComponent(target)}`, {
      method: "POST",
      body: {},
    }),
};
