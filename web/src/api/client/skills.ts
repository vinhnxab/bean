/**
 * Skills: library and draft approval workflow.
 */

import type {
  SkillDetail,
  SkillDraftDecisionRequest,
  SkillDraftDecisionResponse,
  SkillDraftListResponse,
  SkillListResponse,
} from "@/api/bindings";
import { requestJson } from "@/api/core";

export const skillsApi = {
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
};
