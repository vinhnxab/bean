/**
 * Social media: account management, OAuth flow, post queue.
 */

import type {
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
} from "@/api/bindings";
import { requestJson } from "@/api/core";

export const socialApi = {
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

  /** Liệt kê toàn bộ bài đăng trong hàng đợi. */
  socialPosts: (signal?: AbortSignal) =>
    requestJson<SocialPostsListResponse>("/api/social/posts", { signal }),

  /**
   * Danh sách nháp marketing agent lưu trong workspace qua tool `marketing_draft`
   * (`drafts/*.md`). Chỉ đọc — đưa vào hàng đợi vẫn là hành động của người dùng
   * qua `createSocialPost` (admin + step-up).
   */
  socialDrafts: (signal?: AbortSignal) =>
    requestJson<SocialDraftsListResponse>("/api/social/drafts", { signal }),

  /** Nội dung một nháp theo tên (không đuôi `.md`). Lỗi 404 khi tên lạ/không tồn tại. */
  socialDraft: (name: string, signal?: AbortSignal) =>
    requestJson<SocialDraftContentResponse>(`/api/social/drafts/${encodeURIComponent(name)}`, {
      signal,
    }),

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
   * (D52.1) Creator-info TikTok cho một tài khoản (admin, chỉ đọc) — UI dùng để
   * dựng form đăng đúng UX TikTok bắt buộc: nickname, privacy options, toggles
   * bị khoá, thời lượng video tối đa. Lỗi: 404 `account_not_found` /
   * `marketing_disabled`, 409 `missing_token`, 422 `creator_info_unsupported`,
   * 502 `upstream`.
   */
  socialTiktokCreatorInfo: (id: number, signal?: AbortSignal) =>
    requestJson<SocialTiktokCreatorInfoResponse>(`/api/social/accounts/${id}/tiktok-creator-info`, {
      signal,
    }),
};
