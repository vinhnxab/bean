import { useCallback, useEffect, useRef, useState } from "react";

import { api } from "@/api/client";
import type { SocialAccountDto } from "@/api/generated/SocialAccountDto";
import type { SocialAccountsListResponse } from "@/api/generated/SocialAccountsListResponse";

/**
 * State của sổ tài khoản mạng xã hội trên trang Marketing (M37) — tách khỏi
 * component để render chỉ là ánh xạ state → JSX (mục 0.10).
 *
 * # Vì sao không dùng TanStack Query
 *
 * Mỗi mutation (tạo/sửa/xoá) là admin + step-up mật khẩu: mật khẩu chỉ tồn tại
 * trong đúng một request và UI cần giữ `outcome`/lỗi ngay sau khi lưu rồi clear —
 * query cache chỉ thêm phức tạp không cần thiết (cùng lý do với `useLiveRtmp`).
 *
 * # Secret không được sót lại
 *
 * Token và mật khẩu step-up đi qua state cục bộ của form (giống `useLiveRtmp`):
 * sau khi lưu thành công caller **xóa trắng** ngay — chúng không lên store toàn
 * cục, không vào query cache nào.
 */
export function useSocialAccounts() {
  const [accounts, setAccounts] = useState<SocialAccountDto[] | null>(null);
  const [loadError, setLoadError] = useState(false);

  const [creating, setCreating] = useState(false);
  const [createError, setCreateError] = useState<string | null>(null);
  const [created, setCreated] = useState(false);

  const [mutatingId, setMutatingId] = useState<number | null>(null);
  const [mutationError, setMutationError] = useState<string | null>(null);

  const [connectingId, setConnectingId] = useState<number | null>(null);
  const [connectError, setConnectError] = useState<string | null>(null);

  const [refreshingId, setRefreshingId] = useState<number | null>(null);
  const [refreshError, setRefreshError] = useState<string | null>(null);

  // Khoá mounted chặn setState sau khi unmount (fetch trôi qua unmount là lỗi
  // React cảnh báo nhưng im lặng khác — must sửa ở nguồn).
  const mounted = useRef(true);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);

  const reload = useCallback(async (signal?: AbortSignal) => {
    try {
      const data: SocialAccountsListResponse = await api.socialAccounts(signal);
      if (mounted.current) {
        setAccounts(data.accounts);
        setLoadError(false);
      }
    } catch {
      if (mounted.current) setLoadError(true);
    }
  }, []);

  useEffect(() => {
    const controller = new AbortController();
    void reload(controller.signal);
    return () => controller.abort();
  }, [reload]);

  /** Thêm tài khoản; trả `true` khi thành công (caller clear secret inputs). */
  const create = useCallback(
    async (request: {
      platform: string;
      label: string;
      handle: string;
      token: string;
      clientId: string;
      clientSecret: string;
      endpoint: string;
      notes: string;
      password: string;
    }): Promise<boolean> => {
      setCreating(true);
      setCreateError(null);
      setCreated(false);
      try {
        await api.createSocialAccount({
          platform: request.platform,
          label: request.label,
          handle: request.handle,
          token: request.token,
          client_id: request.clientId,
          client_secret: request.clientSecret,
          endpoint: request.endpoint,
          notes: request.notes,
          password: request.password,
        });
        if (mounted.current) setCreated(true);
        await reload();
        return true;
      } catch (error) {
        if (mounted.current) {
          setCreateError(error instanceof Error && error.message !== "" ? error.message : null);
        }
        return false;
      } finally {
        if (mounted.current) setCreating(false);
      }
    },
    [reload],
  );

  /**
   * Bắt đầu luồng OAuth (M37.5): lấy URL ủy quyền. Trả kết quả cho dialog —
   * secret không bao giờ đi qua đây, chỉ URL public.
   */
  const connectStart = useCallback(
    async (
      accountId: number,
      redirectUri: string,
    ): Promise<{ ok: boolean; authorizeUrl?: string; error?: string | null }> => {
      setConnectingId(accountId);
      setConnectError(null);
      try {
        const data = await api.socialOauthStart({
          account_id: accountId,
          redirect_uri: redirectUri,
        });
        return { ok: true, authorizeUrl: data.authorize_url };
      } catch (error) {
        const message = error instanceof Error && error.message !== "" ? error.message : null;
        if (mounted.current) setConnectError(message);
        return { ok: false, error: message };
      } finally {
        if (mounted.current) setConnectingId(null);
      }
    },
    [],
  );

  /**
   * Hoàn tất luồng OAuth: dán callback + step-up mật khẩu; server ghi token vào
   * `secrets.env`. Thành công thì reload danh sách (cờ `has_token` đổi).
   */
  const connectComplete = useCallback(
    async (
      accountId: number,
      callbackUrl: string,
      password: string,
    ): Promise<{ ok: boolean; scope?: string; expiresIn?: number; error?: string | null }> => {
      setConnectingId(accountId);
      setConnectError(null);
      try {
        const data = await api.socialOauthComplete({
          account_id: accountId,
          callback_url: callbackUrl,
          password,
        });
        if (mounted.current) await reload();
        return { ok: true, scope: data.scope, expiresIn: data.expires_in };
      } catch (error) {
        const message = error instanceof Error && error.message !== "" ? error.message : null;
        if (mounted.current) setConnectError(message);
        return { ok: false, error: message };
      } finally {
        if (mounted.current) setConnectingId(null);
      }
    },
    [reload],
  );

  /**
   * Làm mới access token từ refresh token đã lưu (M37.6): admin + step-up mật
   * khẩu vì server ghi `secrets.env`. Thành công thì reload danh sách. Trả kết
   * quả cho dialog: `refreshRotated` báo nền tảng đã cấp refresh token mới.
   */
  const refresh = useCallback(
    async (
      accountId: number,
      password: string,
    ): Promise<{
      ok: boolean;
      scope?: string;
      expiresIn?: number;
      refreshRotated?: boolean;
      error?: string | null;
    }> => {
      setRefreshingId(accountId);
      setRefreshError(null);
      try {
        const data = await api.socialOauthRefresh({ account_id: accountId, password });
        if (mounted.current) await reload();
        return {
          ok: true,
          scope: data.scope,
          expiresIn: data.expires_in,
          refreshRotated: data.refresh_rotated,
        };
      } catch (error) {
        const message = error instanceof Error && error.message !== "" ? error.message : null;
        if (mounted.current) setRefreshError(message);
        return { ok: false, error: message };
      } finally {
        if (mounted.current) setRefreshingId(null);
      }
    },
    [reload],
  );

  const clearConnectError = useCallback(() => setConnectError(null), []);
  const clearRefreshError = useCallback(() => setRefreshError(null), []);

  /**
   * Sửa một tài khoản (admin + step-up). Trường không có mặt trong `request`
   * gửi `null` = **giữ nguyên** phía server; chuỗi rỗng của client_id/secret là
   * xoá slot chủ ý nên dialog chỉ gửi khi người dùng thực sự nhập.
   */
  const patch = useCallback(
    async (
      id: number,
      request: {
        password: string;
        enabled?: boolean;
        token?: string;
        label?: string;
        handle?: string;
        endpoint?: string;
        notes?: string;
        clientId?: string;
        clientSecret?: string;
      },
    ): Promise<boolean> => {
      setMutatingId(id);
      setMutationError(null);
      try {
        // Kiểu generated yêu cầu đủ trường (`T | null`): `null` = giữ nguyên,
        // khớp serde `Option` ở server.
        await api.patchSocialAccount(id, {
          label: request.label !== undefined ? request.label : null,
          handle: request.handle !== undefined ? request.handle : null,
          token: request.token !== undefined && request.token !== "" ? request.token : null,
          client_id: request.clientId !== undefined ? request.clientId : null,
          client_secret: request.clientSecret !== undefined ? request.clientSecret : null,
          endpoint: request.endpoint !== undefined ? request.endpoint : null,
          notes: request.notes !== undefined ? request.notes : null,
          enabled: request.enabled ?? null,
          password: request.password,
        });
        await reload();
        return true;
      } catch (error) {
        if (mounted.current) {
          setMutationError(error instanceof Error && error.message !== "" ? error.message : null);
        }
        return false;
      } finally {
        if (mounted.current) setMutatingId(null);
      }
    },
    [reload],
  );

  /** Xoá tài khoản (kèm gỡ token khỏi secrets.env ở server). */
  const remove = useCallback(
    async (id: number, password: string): Promise<boolean> => {
      setMutatingId(id);
      setMutationError(null);
      try {
        await api.deleteSocialAccount(id, password);
        await reload();
        return true;
      } catch (error) {
        if (mounted.current) {
          setMutationError(error instanceof Error && error.message !== "" ? error.message : null);
        }
        return false;
      } finally {
        if (mounted.current) setMutatingId(null);
      }
    },
    [reload],
  );

  const clearCreateOutcome = useCallback(() => setCreated(false), []);
  const clearMutationError = useCallback(() => setMutationError(null), []);

  return {
    accounts,
    loadError,
    reload,
    creating,
    createError,
    created,
    create,
    clearCreateOutcome,
    mutatingId,
    mutationError,
    clearMutationError,
    patch,
    remove,
    connectingId,
    connectError,
    connectStart,
    connectComplete,
    clearConnectError,
    refreshingId,
    refreshError,
    refresh,
    clearRefreshError,
  };
}
