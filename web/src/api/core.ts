/**
 * Core API utilities: request handler, error class, unauthorized callback.
 * Tách từ client.ts để có thể reuse trong test/mock mà không phụ thuộc domain-specific logic.
 */

import type { ApiError as ApiErrorDto } from "@/api/generated/ApiError";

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

export async function requestJson<T>(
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

export function withQuery(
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
