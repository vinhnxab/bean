import type {
  AgentListResponse,
  AuditListResponse,
  AuthMeResponse,
  ChangePasswordRequest,
  ChangePasswordResponse,
  ContextUsageDto,
  CreateSessionRequest,
  DeleteResponse,
  HardwareAlertsResponse,
  HardwareHistoryResponse,
  HardwareSnapshotResponse,
  LanAccessDto,
  LanAccessMutateResponse,
  LanAccessRequest,
  LiveAnswerResponse,
  LiveOfferRequest,
  LiveRtmpSettingsResponse,
  LiveRtmpUrlPutRequest,
  LiveRtmpUrlPutResponse,
  LlmConfigResponse,
  LlmModelUpdateRequest,
  LlmModelUpdateResponse,
  LlmProviderCreateRequest,
  LlmProviderSwitchRequest,
  LlmProviderUpdateRequest,
  LoginRequest,
  LoginResponse,
  LogoutResponse,
  McpServerListResponse,
  MemoryFileRequest,
  MemoryFileResponse,
  MemoryListResponse,
  MessageDto,
  MessageListResponse,
  OkResponse,
  ProjectAllowListResponse,
  ProjectAllowRevokeResponse,
  PushKeyResponse,
  PushStatusResponse,
  PushSubscribeRequest,
  PushTestResponse,
  PushUnsubscribeRequest,
  RestartResponse,
  SecretMutateResponse,
  SecretsListResponse,
  SessionDto,
  SessionListResponse,
  SessionQuery,
  SettingsListResponse,
  SettingsPatchRequest,
  SettingsPatchResponse,
  SettingsTestResponse,
  SkillDetail,
  SkillDraftDecisionRequest,
  SkillDraftDecisionResponse,
  SkillDraftListResponse,
  SkillListResponse,
  SocialAccountCreateRequest,
  SocialAccountMutationResponse,
  SocialAccountPatchRequest,
  SocialAccountsListResponse,
  SocialDeleteResponse,
  SocialDraftContentResponse,
  SocialDraftsListResponse,
  SocialOauthCompleteRequest,
  SocialOauthCompleteResponse,
  SocialOauthRefreshRequest,
  SocialOauthRefreshResponse,
  SocialOauthStartRequest,
  SocialOauthStartResponse,
  SocialPostCreateRequest,
  SocialPostDeleteResponse,
  SocialPostDto,
  SocialPostsListResponse,
  SocialPostUpdateRequest,
  SocialTiktokCreatorInfoResponse,
  StatusResponse,
  StreamerAnswerResponse,
  StreamerCamerasResponse,
  StreamerOfferRequest,
  SystemResponse,
  TaskDto,
  TaskListResponse,
  TaskRequest,
  TaskUpdateRequest,
  ToolListResponse,
  ToolToggleResponse,
  UpdateSessionRequest,
  UsageListResponse,
  VoiceStatusResponse,
  VoiceSynthesizeRequest,
  VoiceSynthesizeResponse,
  VoiceTranscribeRequest,
  VoiceTranscribeResponse,
  VoiceUpdateRequest,
  WorkNoteCreateRequest,
  WorkNoteDto,
  WorkNoteListResponse,
  WorkProjectCreateRequest,
  WorkProjectDto,
  WorkProjectListResponse,
  WorkProjectStatusRequest,
  WorkspaceFileListResponse,
  WorkspaceFileResponse,
  WorkspaceFileWriteRequest,
  WorkspaceFileWriteResponse,
  WorkTaskCreateRequest,
  WorkTaskDto,
  WorkTaskListResponse,
  WorkTaskUpdateRequest,
} from "@/api/bindings";
import type { ApiError as ApiErrorDto } from "@/api/generated/ApiError";
import type { CrmArchiveRequest } from "@/api/generated/CrmArchiveRequest";
import type { CrmArchiveResponse } from "@/api/generated/CrmArchiveResponse";
import type { CrmContactsListResponse } from "@/api/generated/CrmContactsListResponse";
import type { CrmFollowupsResponse } from "@/api/generated/CrmFollowupsResponse";
import type { CrmTouchesResponse } from "@/api/generated/CrmTouchesResponse";
import type { FinanceAccountActiveRequest } from "@/api/generated/FinanceAccountActiveRequest";
import type { FinanceAccountActiveResponse } from "@/api/generated/FinanceAccountActiveResponse";
import type { FinanceAccountsListResponse } from "@/api/generated/FinanceAccountsListResponse";
import type { FinanceAccountUpsertRequest } from "@/api/generated/FinanceAccountUpsertRequest";
import type { FinanceAgingResponse } from "@/api/generated/FinanceAgingResponse";
import type { FinanceBudgetPutRequest } from "@/api/generated/FinanceBudgetPutRequest";
import type { FinanceBudgetPutResponse } from "@/api/generated/FinanceBudgetPutResponse";
import type { FinanceEntriesListResponse } from "@/api/generated/FinanceEntriesListResponse";
import type { FinanceEntryDecisionRequest } from "@/api/generated/FinanceEntryDecisionRequest";
import type { FinanceEntryDecisionResponse } from "@/api/generated/FinanceEntryDecisionResponse";
import type { FinanceEntryDraftRequest } from "@/api/generated/FinanceEntryDraftRequest";
import type { FinanceEntryDto } from "@/api/generated/FinanceEntryDto";
import type { FinanceFxRatePutRequest } from "@/api/generated/FinanceFxRatePutRequest";
import type { FinanceFxRatePutResponse } from "@/api/generated/FinanceFxRatePutResponse";
import type { FinanceFxRateResponse } from "@/api/generated/FinanceFxRateResponse";
import type { FinanceInvoiceCreateRequest } from "@/api/generated/FinanceInvoiceCreateRequest";
import type { FinanceInvoiceDto } from "@/api/generated/FinanceInvoiceDto";
import type { FinanceInvoiceStatusRequest } from "@/api/generated/FinanceInvoiceStatusRequest";
import type { FinanceInvoiceStatusResponse } from "@/api/generated/FinanceInvoiceStatusResponse";
import type { FinanceInvoicesListResponse } from "@/api/generated/FinanceInvoicesListResponse";
import type { FinancePeriodCloseResponse } from "@/api/generated/FinancePeriodCloseResponse";
import type { FinancePeriodsListResponse } from "@/api/generated/FinancePeriodsListResponse";
import type { FinanceReportResponse } from "@/api/generated/FinanceReportResponse";
import type { HostModeDto } from "@/api/generated/HostModeDto";
import type { HostModeMutateResponse } from "@/api/generated/HostModeMutateResponse";
import type { HostModeRequest } from "@/api/generated/HostModeRequest";
import type { LegalCheckInvoicesResponse } from "@/api/generated/LegalCheckInvoicesResponse";
import type { LegalDeadlinesResponse } from "@/api/generated/LegalDeadlinesResponse";
import type { LegalDocumentApproveRequest } from "@/api/generated/LegalDocumentApproveRequest";
import type { LegalDocumentApproveResponse } from "@/api/generated/LegalDocumentApproveResponse";
import type { LegalDocumentCreateRequest } from "@/api/generated/LegalDocumentCreateRequest";
import type { LegalDocumentDto } from "@/api/generated/LegalDocumentDto";
import type { LegalDocumentStatusRequest } from "@/api/generated/LegalDocumentStatusRequest";
import type { LegalDocumentStatusResponse } from "@/api/generated/LegalDocumentStatusResponse";
import type { LegalDocumentsListResponse } from "@/api/generated/LegalDocumentsListResponse";
import type { RoleAssignmentsRequest } from "@/api/generated/RoleAssignmentsRequest";
import type { RoleCreateRequest } from "@/api/generated/RoleCreateRequest";
import type { RoleMutateResponse } from "@/api/generated/RoleMutateResponse";
import type { RoleUpdateRequest } from "@/api/generated/RoleUpdateRequest";
import type { UpdateCheckDto } from "@/api/generated/UpdateCheckDto";

/** Lỗi HTTP có mã ổn định từ API. */
export class ApiRequestError extends Error {
  constructor(
    readonly status: number,
    readonly code: string,
    message: string,
  ) {
    super(message);
    this.name = "ApiRequestError";
  }
}

type UnauthorizedHandler = () => void;
let unauthorizedHandler: UnauthorizedHandler | null = null;

/** Client có thể thay callback 401 (App dùng callback này để điều hướng). */
export function setUnauthorizedHandler(handler: UnauthorizedHandler | null): void {
  unauthorizedHandler = handler;
}

type RequestOptions = {
  method?: "GET" | "POST" | "PUT" | "PATCH" | "DELETE";
  body?: unknown;
  signal?: AbortSignal;
  /** Đăng nhập sai cần hiện lỗi tại form, không tự điều hướng. */
  redirectOnUnauthorized?: boolean;
};

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function parseApiError(value: unknown, status: number): ApiRequestError {
  if (isRecord(value) && typeof value.code === "string" && typeof value.message === "string") {
    const dto: ApiErrorDto = { code: value.code, message: value.message };
    return new ApiRequestError(status, dto.code, dto.message);
  }
  return new ApiRequestError(status, "http_error", `HTTP ${status}`);
}

async function requestJson<T>(
  path: string,
  { method = "GET", body, signal, redirectOnUnauthorized = true }: RequestOptions = {},
): Promise<T> {
  const headers = new Headers({ Accept: "application/json" });
  let requestBody: string | undefined;
  if (body !== undefined) {
    headers.set("Content-Type", "application/json");
    requestBody = JSON.stringify(body);
  }

  const response = await fetch(path, {
    method,
    credentials: "same-origin",
    headers,
    body: requestBody,
    signal,
  });

  if (response.status === 401 && redirectOnUnauthorized) {
    unauthorizedHandler?.();
  }
  if (!response.ok) {
    let payload: unknown = null;
    try {
      payload = await response.json();
    } catch {
      // API luôn trả JSON, nhưng lỗi proxy/network vẫn phải thành lỗi có kiểu.
    }
    throw parseApiError(payload, response.status);
  }
  if (response.status === 204) return undefined as T;
  try {
    return (await response.json()) as T;
  } catch {
    throw new ApiRequestError(response.status, "invalid_response", "Phản hồi API không hợp lệ");
  }
}

function withQuery(
  path: string,
  query: Record<string, string | number | boolean | null | undefined>,
): string {
  const params = new URLSearchParams();
  for (const [key, value] of Object.entries(query)) {
    if (value !== null && value !== undefined) params.set(key, String(value));
  }
  const encoded = params.toString();
  return encoded ? `${path}?${encoded}` : path;
}

export type SessionListOptions = Partial<SessionQuery>;

/** Bộ lọc của `GET /api/work/tasks`; bỏ trường nào là không lọc theo trường đó. */
export type WorkTaskListQuery = {
  projectId?: number;
  assignee?: string;
  status?: string;
};

export const api = {
  me: (signal?: AbortSignal) => requestJson<AuthMeResponse>("/api/auth/me", { signal }),

  login: (request: LoginRequest) =>
    requestJson<LoginResponse>("/api/auth/login", {
      method: "POST",
      body: request,
      redirectOnUnauthorized: false,
    }),

  logout: () => requestJson<LogoutResponse>("/api/auth/logout", { method: "POST", body: {} }),

  changePassword: (request: ChangePasswordRequest) =>
    requestJson<ChangePasswordResponse>("/api/auth/change-password", {
      method: "POST",
      body: request,
      redirectOnUnauthorized: false,
    }),

  /**
   * Danh sách agent cho HUB. Server đã lọc theo RBAC **trước khi** trả, nên
   * response chỉ chứa domain mà vai trò của người gọi được phép thấy — client
   * không cần (và không được) lọc lần nữa bằng cách ẩn/hiện.
   */
  listAgents: (signal?: AbortSignal) => requestJson<AgentListResponse>("/api/agents", { signal }),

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

  listSkills: (signal?: AbortSignal) => requestJson<SkillListResponse>("/api/skills", { signal }),

  getSkill: (name: string, signal?: AbortSignal) =>
    requestJson<SkillDetail>(`/api/skills/${encodeURIComponent(name)}`, { signal }),

  listSkillDrafts: (signal?: AbortSignal) =>
    requestJson<SkillDraftListResponse>("/api/skills/drafts", { signal }),

  approveSkillDraft: (id: string, request: SkillDraftDecisionRequest) =>
    requestJson<SkillDraftDecisionResponse>(`/api/skills/drafts/${encodeURIComponent(id)}/approve`, {
      method: "POST",
      body: request,
    }),

  rejectSkillDraft: (id: string, request: SkillDraftDecisionRequest) =>
    requestJson<SkillDraftDecisionResponse>(`/api/skills/drafts/${encodeURIComponent(id)}/reject`, {
      method: "POST",
      body: request,
    }),

  listTasks: (signal?: AbortSignal) => requestJson<TaskListResponse>("/api/tasks", { signal }),

  createTask: (request: TaskRequest) => requestJson<TaskDto>("/api/tasks", { method: "POST", body: request }),

  updateTask: (id: number, request: TaskUpdateRequest) =>
    requestJson<TaskDto>(`/api/tasks/${id}`, { method: "PATCH", body: request }),

  deleteTask: (id: number) => requestJson<DeleteResponse>(`/api/tasks/${id}`, { method: "DELETE", body: {} }),

  // -----------------------------------------------------------------------
  // Bean World — bảng công việc `Project → Task → Note` dùng chung với agent
  // (tool `work_*`). Cùng nguồn sự thật với agent: mọi ghi đổi hiện ngay trong
  // phiên chat của nó và ngược lại.
  // -----------------------------------------------------------------------

  listWorkProjects: (signal?: AbortSignal) =>
    requestJson<WorkProjectListResponse>("/api/work/projects", { signal }),

  createWorkProject: (request: WorkProjectCreateRequest) =>
    requestJson<WorkProjectDto>("/api/work/projects", { method: "POST", body: request }),

  updateWorkProject: (id: number, request: WorkProjectStatusRequest) =>
    requestJson<WorkProjectDto>(`/api/work/projects/${id}`, { method: "PATCH", body: request }),

  listWorkTasks: (query: WorkTaskListQuery = {}, signal?: AbortSignal) =>
    requestJson<WorkTaskListResponse>(
      withQuery("/api/work/tasks", {
        project_id: query.projectId,
        assignee: query.assignee,
        status: query.status,
      }),
      { signal },
    ),

  createWorkTask: (request: WorkTaskCreateRequest) =>
    requestJson<WorkTaskDto>("/api/work/tasks", { method: "POST", body: request }),

  updateWorkTask: (id: number, request: WorkTaskUpdateRequest) =>
    requestJson<WorkTaskDto>(`/api/work/tasks/${id}`, { method: "PATCH", body: request }),

  deleteWorkTask: (id: number) =>
    requestJson<DeleteResponse>(`/api/work/tasks/${id}`, { method: "DELETE", body: {} }),

  listWorkNotes: (taskId: number, signal?: AbortSignal) =>
    requestJson<WorkNoteListResponse>(`/api/work/tasks/${taskId}/notes`, { signal }),

  addWorkNote: (taskId: number, request: WorkNoteCreateRequest) =>
    requestJson<WorkNoteDto>(`/api/work/tasks/${taskId}/notes`, { method: "POST", body: request }),

  /**
   * Trang audit mới nhất (cũ hơn `before`).
   *
   * `limit` mặc định khớp `AUDIT_PAGE_SIZE` của màn Audit; widget HUB truyền số
   * nhỏ hơn vì nó chỉ hiện 5 dòng — tải 25 dòng rồi cắt còn 5 là tải thừa mà
   * người dùng không đợi được. Server clamp tối đa 500.
   */
  listAudit: (before: number | null = null, signal?: AbortSignal, limit = 25) =>
    requestJson<AuditListResponse>(withQuery("/api/audit", { before, limit }), { signal }),

  status: (signal?: AbortSignal) => requestJson<StatusResponse>("/api/status", { signal }),

  /**
   * Yêu cầu restart in-process (M31): server trả 202 rồi tự tắt êm + exec lại
   * binary. WS đứt và tự nối lại (cơ chế sẵn có); 409 khi còn run chạy hoặc
   * restart trước đó chưa hoàn tất.
   */
  systemRestart: () => requestJson<RestartResponse>("/api/system/restart", { method: "POST", body: {} }),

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

  // --- Web Push (VAPID) -----------------------------------------------------

  /**
   * Trạng thái Web Push + danh sách thiết bị đã đăng ký (chỉ admin). Lỗi khóa
   * VAPID không chết endpoint: `configured = false` để UI tắt nút đăng ký.
   */
  pushStatus: (signal?: AbortSignal) => requestJson<PushStatusResponse>("/api/push", { signal }),

  /** Public key VAPID (base64url) cho `pushManager.subscribe` — giá trị công khai, không phải secret. */
  pushKey: (signal?: AbortSignal) => requestJson<PushKeyResponse>("/api/push/key", { signal }),

  /** Đăng ký thiết bị nhận push (chỉ admin); trả 204 khi xong. */
  pushSubscribe: (request: PushSubscribeRequest) =>
    requestJson<void>("/api/push/subscribe", { method: "POST", body: request }),

  /** Gỡ subscription theo endpoint (chỉ admin); 404 khi server chưa có — coi như đã gỡ xong. */
  pushUnsubscribe: (request: PushUnsubscribeRequest) =>
    requestJson<void>("/api/push/unsubscribe", { method: "POST", body: request }),

  /** Gửi thông báo thử tới mọi thiết bị — xác nhận ngay điện thoại có nhận không. */
  pushTest: () => requestJson<PushTestResponse>("/api/push/test", { method: "POST", body: {} }),

  // --- Camera (proxy signaling Bean Streamer, D33.8) ------------------------

  /**
   * Danh sách camera đã cấu hình trong `cameras.toml` của bean-streamer (D33.10):
   * `id`, tên hiển thị và cờ đang có người xem. Danh sách rỗng nghĩa là relay
   * chạy legacy `--rtsp-url` (một camera ẩn danh) hoặc chưa chạy.
   */
  streamerCameras: (signal?: AbortSignal) =>
    requestJson<StreamerCamerasResponse>("/api/streamer/cameras", { signal }),

  /**
   * Trao đổi SDP: gửi offer của trình duyệt, nhận answer của relay. Bean giữ
   * nguyên mã HTTP của relay — 409 đã có người xem, 501 chưa cấu hình camera,
   * 502 relay không chạy. Khi relay chưa chạy, Bean tự khởi động qua
   * `streamerctl start` rồi forward lại — request này có thể chậm hơn bình
   * thường vài giây lần đầu (401/400 do Bean tự kiểm trước khi forward).
   */
  streamerOffer: (request: StreamerOfferRequest) =>
    requestJson<StreamerAnswerResponse>("/api/streamer/offer", {
      method: "POST",
      body: request,
    }),

  /**
   * Trao đổi SDP livestream: gửi offer của trình duyệt, nhận answer của bean-streamer.
   * Bean giữ nguyên mã HTTP của bean-streamer — 400 offer không hợp lệ, 501 chưa
   * cấu hình RTMPS, 502 bean-streamer không chạy.
   */
  liveOffer: (request: LiveOfferRequest) =>
    requestJson<LiveAnswerResponse>("/api/live/offer", {
      method: "POST",
      body: request,
    }),

  /**
   * Cờ cấu hình RTMPS của bean-streamer (M36.1) — chỉ `configured`, **không**
   * có giá trị URL (chứa stream key, D34.8).
   */
  liveRtmpSettings: (signal?: AbortSignal) =>
    requestJson<LiveRtmpSettingsResponse>("/api/live/settings", { signal }),

  /**
   * Lưu URL RTMPS (kèm stream key) vào env của bean-streamer rồi restart dịch
   * vụ (M36.1). Admin + step-up mật khẩu (D19.5); giá trị chỉ đi qua request
   * đúng một lần, không log. Lỗi: 401 `invalid_password`, 429 `rate_limited`,
   * 422 `invalid_url`, 403 `admin_required`.
   */
  putLiveRtmpUrl: (request: LiveRtmpUrlPutRequest) =>
    requestJson<LiveRtmpUrlPutResponse>("/api/live/rtmp-url", {
      method: "PUT",
      body: request,
    }),

  // --- Sổ tài khoản mạng xã hội (M37, marketing) -----------------------------

  /**
   * Danh sách tài khoản (kể cả đang tắt). Không có secret nào trong payload —
   * chỉ tên biến token (`credential_env`), giá trị nằm ở `secrets.env`.
   */
  socialAccounts: (signal?: AbortSignal) =>
    requestJson<SocialAccountsListResponse>("/api/social/accounts", { signal }),

  /**
   * Thêm tài khoản (admin + step-up). Token chỉ đi qua request đúng một lần,
   * ghi vào `secrets.env`; server không bao giờ trả lại giá trị. Lỗi: 401
   * `invalid_password`, 429 `rate_limited`, 422 `invalid_platform`, 403
   * `admin_required`, 409 `credential_env_conflict`.
   */
  createSocialAccount: (request: SocialAccountCreateRequest) =>
    requestJson<SocialAccountMutationResponse>("/api/social/accounts", {
      method: "POST",
      body: request,
      // 401 ở đây là step-up mật khẩu sai / hết phiên — hiện lỗi tại form,
      // không điều hướng về /login (giống login/changePassword/setHostMode).
      redirectOnUnauthorized: false,
    }),

  /** Sửa tài khoản (label/handle/endpoint/notes/enabled, token mới tuỳ chọn) — admin + step-up. */
  patchSocialAccount: (id: number, request: SocialAccountPatchRequest) =>
    requestJson<SocialAccountMutationResponse>(`/api/social/accounts/${id}`, {
      method: "PATCH",
      body: request,
    }),

  /** Xoá tài khoản + gỡ token khỏi `secrets.env` (admin + step-up). */
  deleteSocialAccount: (id: number, password: string) =>
    requestJson<SocialDeleteResponse>(`/api/social/accounts/${id}`, {
      method: "DELETE",
      body: { password },
    }),

  /**
   * Bắt đầu luồng OAuth (M37.5): sinh `state` + PKCE và trả URL ủy quyền.
   * Chưa ghi gì vào `secrets.env` nên lỗi 401 ở đây điều hướng về /login bình
   * thường. Lỗi: 404 `account_not_found`, 409 `oauth_client_missing`, 422
   * `invalid_redirect`.
   */
  socialOauthStart: (request: SocialOauthStartRequest) =>
    requestJson<SocialOauthStartResponse>("/api/social/oauth/start", {
      method: "POST",
      body: request,
    }),

  /**
   * Hoàn tất luồng OAuth: dán URL callback, server đổi code lấy token rồi ghi
   * `secrets.env` (admin + step-up — 401 ở đây là mật khẩu sai / hết phiên,
   * hiện lỗi tại dialog, không điều hướng). Lỗi: 409 `oauth_state_unknown`,
   * 502 `oauth_exchange_failed`.
   */
  socialOauthComplete: (request: SocialOauthCompleteRequest) =>
    requestJson<SocialOauthCompleteResponse>("/api/social/oauth/complete", {
      method: "POST",
      body: request,
      redirectOnUnauthorized: false,
    }),

  /**
   * Làm mới access token từ refresh token đã lưu (admin + step-up — bước này
   * ghi `secrets.env`). 401 ở đây là mật khẩu sai / hết phiên — hiện lỗi tại
   * dialog, không điều hướng. Lỗi: 404 `account_not_found`, 409
   * `oauth_client_missing`, 502 `oauth_refresh_failed`.
   */
  socialOauthRefresh: (request: SocialOauthRefreshRequest) =>
    requestJson<SocialOauthRefreshResponse>("/api/social/oauth/refresh", {
      method: "POST",
      body: request,
      redirectOnUnauthorized: false,
    }),

  // --- Hàng đợi bài đăng mạng xã hội (M37 Phase 3) ---

  /** Liệt kê toàn bộ bài đăng trong hàng đợi. */
  socialPosts: (signal?: AbortSignal) =>
    requestJson<SocialPostsListResponse>("/api/social/posts", { signal }),

  /** Tạo bài đăng mới (draft). */
  createSocialPost: (request: SocialPostCreateRequest) =>
    requestJson<SocialPostDto>("/api/social/posts", {
      method: "POST",
      body: request,
    }),

  /** Sửa bài đăng (chỉ draft/failed) — admin + step-up. */
  updateSocialPost: (id: number, request: SocialPostUpdateRequest) =>
    requestJson<SocialPostDto>(`/api/social/posts/${id}`, {
      method: "PATCH",
      body: request,
      redirectOnUnauthorized: false,
    }),

  /** Duyệt bài đăng (draft/failed → queued) — admin + step-up. */
  approveSocialPost: (id: number, password: string) =>
    requestJson<SocialPostDto>(`/api/social/posts/${id}/approve`, {
      method: "POST",
      body: { password },
    }),

  /** Xoá bài đăng (admin + step-up). */
  deleteSocialPost: (id: number, password: string) =>
    requestJson<SocialPostDeleteResponse>(`/api/social/posts/${id}`, {
      method: "DELETE",
      body: { password },
    }),

  /**
   * (D52.1) Creator-info TikTok cho một tài khoản (admin, chỉ đọc) — UI dựng
   * form đăng đúng UX TikTok bắt buộc: nickname, privacy options, toggles bị
   * khoá, thời lượng video tối đa. Lỗi: 404 `account_not_found` /
   * `marketing_disabled`, 409 `missing_token`, 422 `creator_info_unsupported`,
   * 502 `upstream`.
   */
  socialTiktokCreatorInfo: (id: number, signal?: AbortSignal) =>
    requestJson<SocialTiktokCreatorInfoResponse>(`/api/social/accounts/${id}/tiktok-creator-info`, {
      signal,
    }),

  // --- Nháp marketing trong workspace (M24/M48) ---

  /**
   * Danh sách nháp agent lưu qua tool `marketing_draft` (`drafts/*.md`). Chỉ
   * đọc — đưa vào hàng đợi vẫn là hành động của người dùng qua
   * `createSocialPost` (admin + step-up).
   */
  socialDrafts: (signal?: AbortSignal) =>
    requestJson<SocialDraftsListResponse>("/api/social/drafts", { signal }),

  /** Nội dung một nháp theo tên (không đuôi `.md`). Lỗi 404 khi tên lạ/không tồn tại. */
  socialDraft: (name: string, signal?: AbortSignal) =>
    requestJson<SocialDraftContentResponse>(`/api/social/drafts/${encodeURIComponent(name)}`, {
      signal,
    }),

  /**
   * Secret slot: **không bao giờ** có giá trị — chỉ `set`/`source` và cờ bị env che.
   */
  secrets: (signal?: AbortSignal) => requestJson<SecretsListResponse>("/api/secrets", { signal }),

  /**
   * Lưu secret vào `secrets.env` (step-up mật khẩu, D19.5). Lỗi: 401
   * `invalid_password`, 429 `rate_limited`, 422 `unknown_slot`.
   */
  putSecret: (name: string, request: SecretPutRequestPayload) =>
    requestJson<SecretMutateResponse>(`/api/secrets/${encodeURIComponent(name)}`, {
      method: "PUT",
      body: request,
    }),

  /** Xoá secret khỏi `secrets.env` (step-up mật khẩu). */
  deleteSecret: (name: string, password: string) =>
    requestJson<SecretMutateResponse>(`/api/secrets/${encodeURIComponent(name)}`, {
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

  // --- Editor workspace (pha 1) ---------------------------------------------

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

  // --- Kế toán (M41) ---------------------------------------------------------

  /** Danh mục tài khoản, sort theo mã. */
  financeAccounts: (signal?: AbortSignal) =>
    requestJson<FinanceAccountsListResponse>("/api/finance/accounts", { signal }),

  /** Thêm/sửa một tài khoản (UPSERT theo mã, admin). */
  upsertFinanceAccount: (request: FinanceAccountUpsertRequest) =>
    requestJson<FinanceAccountActiveResponse>("/api/finance/accounts", {
      method: "PUT",
      body: request,
    }),

  /** Bật/tắt nhận bút toán của một tài khoản. */
  setFinanceAccountActive: (code: string, request: FinanceAccountActiveRequest) =>
    requestJson<FinanceAccountActiveResponse>(`/api/finance/accounts/${encodeURIComponent(code)}/active`, {
      method: "PUT",
      body: request,
    }),

  /** Sổ nhật ký, mới nhất trước; bỏ `status` = tất cả. */
  financeEntries: (status: string | null, limit: number | null, signal?: AbortSignal) =>
    requestJson<FinanceEntriesListResponse>(withQuery("/api/finance/entries", { status, limit }), { signal }),

  /** Tạo bút toán NHÁP (chưa vào sổ cái). Lệch Nợ/Có bị từ chối 422. */
  createFinanceEntry: (request: FinanceEntryDraftRequest) =>
    requestJson<FinanceEntryDto>("/api/finance/entries", { method: "POST", body: request }),

  /**
   * Đăng sổ/bỏ một bút toán nháp — step-up mật khẩu (D38.3): con đường duy nhất
   * draft → posted, quyết định của người đăng nhập.
   */
  decideFinanceEntry: (id: number, action: "approve" | "reject", request: FinanceEntryDecisionRequest) =>
    requestJson<FinanceEntryDecisionResponse>(`/api/finance/entries/${id}/${action}`, {
      method: "POST",
      body: request,
    }),

  /** Sổ hóa đơn, mới nhất trước. */
  financeInvoices: (limit: number | null, signal?: AbortSignal) =>
    requestJson<FinanceInvoicesListResponse>(withQuery("/api/finance/invoices", { limit }), {
      signal,
    }),

  /** Nhập một hóa đơn chứng từ. Trùng (kind, symbol, number) bị từ chối. */
  createFinanceInvoice: (request: FinanceInvoiceCreateRequest) =>
    requestJson<FinanceInvoiceDto>("/api/finance/invoices", { method: "POST", body: request }),

  /** Đổi trạng thái thanh toán hóa đơn (`unpaid` | `paid` | `void`). */
  setFinanceInvoiceStatus: (id: number, request: FinanceInvoiceStatusRequest) =>
    requestJson<FinanceInvoiceStatusResponse>(`/api/finance/invoices/${id}`, {
      method: "PATCH",
      body: request,
    }),

  /** Báo cáo theo kỳ — chỉ tính bút toán đã đăng sổ. */
  financeReport: (kind: string, period: string, signal?: AbortSignal) =>
    requestJson<FinanceReportResponse>(
      withQuery(`/api/finance/reports/${encodeURIComponent(kind)}`, { period }),
      { signal },
    ),

  /** Công nợ phải thu/phải trả (D38.9) — hóa đơn unpaid, tính lại mỗi lần gọi. */
  financeAging: (signal?: AbortSignal) => requestJson<FinanceAgingResponse>("/api/finance/aging", { signal }),

  /** Ghi hạn mức ngân sách một kỳ/tài khoản (UPSERT). */
  putFinanceBudget: (request: FinanceBudgetPutRequest) =>
    requestJson<FinanceBudgetPutResponse>("/api/finance/budgets", {
      method: "PUT",
      body: request,
    }),

  /** Tra tỷ giá một ngày (tự hoán ngày gần nhất); `rate` rỗng = chưa đặt. */
  financeFxRate: (currency: string, date: string, signal?: AbortSignal) =>
    requestJson<FinanceFxRateResponse>(withQuery("/api/finance/fx", { currency, date }), { signal }),

  /** Ghi tỷ giá một ngày (UPSERT, admin). */
  putFinanceFxRate: (request: FinanceFxRatePutRequest) =>
    requestJson<FinanceFxRatePutResponse>("/api/finance/fx", { method: "PUT", body: request }),

  /** Danh sách kỳ kế toán, tăng dần. */
  financePeriods: (signal?: AbortSignal) =>
    requestJson<FinancePeriodsListResponse>("/api/finance/periods", { signal }),

  /** Chốt kỳ — admin + step-up mật khẩu. Kỳ đã chốt không nhận bút toán mới. */
  closeFinancePeriod: (period: string, password: string) =>
    requestJson<FinancePeriodCloseResponse>(`/api/finance/periods/${period}/close`, {
      method: "POST",
      body: { password },
    }),

  // --- Pháp lý (M42) ---------------------------------------------------------

  /** Sổ hồ sơ pháp lý, id tăng dần; bỏ `kind`/`status` = tất cả. */
  legalDocuments: (kind: string | null, status: string | null, limit: number | null, signal?: AbortSignal) =>
    requestJson<LegalDocumentsListResponse>(withQuery("/api/legal/documents", { kind, status, limit }), {
      signal,
    }),

  /** Tạo hồ sơ NHÁP (chưa hiệu lực; duyệt là bước riêng của admin). */
  createLegalDocument: (request: LegalDocumentCreateRequest) =>
    requestJson<LegalDocumentDto>("/api/legal/documents", { method: "POST", body: request }),

  /** Duyệt hồ sơ draft → active — admin + step-up mật khẩu (D39.3), ghi audit. */
  approveLegalDocument: (id: number, request: LegalDocumentApproveRequest) =>
    requestJson<LegalDocumentApproveResponse>(`/api/legal/documents/${id}/approve`, {
      method: "POST",
      body: request,
    }),

  /** Đánh dấu kết vòng đời `expired` | `terminated` — không có đường xoá (D39.4). */
  setLegalDocumentStatus: (id: number, request: LegalDocumentStatusRequest) =>
    requestJson<LegalDocumentStatusResponse>(`/api/legal/documents/${id}`, {
      method: "PATCH",
      body: request,
    }),

  /** Hạn kê khai/nộp thuế tính từ `as_of` (`YYYY-MM-DD`; bỏ trống = hôm nay). */
  legalDeadlines: (asOf: string | null, signal?: AbortSignal) =>
    requestJson<LegalDeadlinesResponse>(withQuery("/api/legal/deadlines", { as_of: asOf }), { signal }),

  /** Đối chiếu hình thức hóa đơn sổ kế toán (tham khảo, không thay cơ quan thuế). */
  legalCheckInvoices: (limit: number | null, signal?: AbortSignal) =>
    requestJson<LegalCheckInvoicesResponse>(withQuery("/api/legal/check/invoices", { limit }), { signal }),

  /** Tra danh bạ CRM theo từ khóa — `q` bắt buộc khác rỗng (D40: không đọc toàn bộ). */
  crmContacts: (q: string, includeArchived: boolean, limit: number | null, signal?: AbortSignal) =>
    requestJson<CrmContactsListResponse>(
      withQuery("/api/crm/contacts", { q, include_archived: includeArchived || null, limit }),
      { signal },
    ),

  /** Lịch sử tiếp xúc của một liên hệ (mới nhất trước). */
  crmTouches: (id: number, signal?: AbortSignal) =>
    requestJson<CrmTouchesResponse>(`/api/crm/contacts/${id}/touches`, { signal }),

  /** Follow-up đến hạn trong `days` ngày tới (hoặc đã trễ), sớm nhất trước. */
  crmFollowups: (days: number, signal?: AbortSignal) =>
    requestJson<CrmFollowupsResponse>(withQuery("/api/crm/followups", { days }), { signal }),

  /** Lưu trữ liên hệ CRM — admin + step-up mật khẩu (D40), ghi audit. */
  crmArchiveContact: (id: number, request: CrmArchiveRequest) =>
    requestJson<CrmArchiveResponse>(`/api/crm/contacts/${id}/archive`, {
      method: "POST",
      body: request,
    }),
};

/**
 * Body PUT secret — viết tại đây thay vì dùng `SecretPutRequest` của generated vì
 * `api.putSecret` nhận tham số rời (value, password) và người gọi **không được** giữ
 * object này trong cache/state nào sau khi gửi.
 */
export interface SecretPutRequestPayload {
  value: string;
  password: string;
}
