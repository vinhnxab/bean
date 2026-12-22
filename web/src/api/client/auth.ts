/**
 * Authentication endpoints: login, logout, password change, verify session.
 */

import type {
  AuthMeResponse,
  ChangePasswordRequest,
  ChangePasswordResponse,
  LoginRequest,
  LoginResponse,
  LogoutResponse,
} from "@/api/bindings";
import { requestJson } from "@/api/core";

export const authApi = {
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
};
