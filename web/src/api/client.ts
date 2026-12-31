/**
 * Unified Web API client barrel.
 *
 * Domain endpoints live under `src/api/client/*`; this module preserves the
 * single `api` object and core helpers imported across the frontend.
 */

import { auditApi } from "@/api/client/audit";
import { authApi } from "@/api/client/auth";
import { crmApi } from "@/api/client/crm";
import { financeApi } from "@/api/client/finance";
import { legalApi } from "@/api/client/legal";
import { llmApi } from "@/api/client/llm";
import { mediaApi } from "@/api/client/media";
import { memoryApi } from "@/api/client/memory";
import { sessionsApi } from "@/api/client/sessions";
import { settingsApi } from "@/api/client/settings";
import { skillsApi } from "@/api/client/skills";
import { socialApi } from "@/api/client/social";
import { systemApi } from "@/api/client/system";
import { tasksApi } from "@/api/client/tasks";
import { toolsApi } from "@/api/client/tools";
import { workApi } from "@/api/client/work";
import { workspaceApi } from "@/api/client/workspace";

export type { SecretPutRequestPayload } from "@/api/client/settings";
export type { WorkTaskListQuery } from "@/api/client/work";
export { ApiRequestError, requestJson, setUnauthorizedHandler, withQuery } from "@/api/core";

export const api = {
  ...authApi,
  ...sessionsApi,
  ...memoryApi,
  ...skillsApi,
  ...tasksApi,
  ...auditApi,
  ...llmApi,
  ...settingsApi,
  ...toolsApi,
  ...systemApi,
  ...workspaceApi,
  ...workApi,
  ...financeApi,
  ...legalApi,
  ...socialApi,
  ...crmApi,
  ...mediaApi,
};
