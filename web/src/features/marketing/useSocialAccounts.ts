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

  /** Sửa một tài khoản (bật/tắt, đổi metadata, thay token tuỳ chọn). */
  const patch = useCallback(
    async (
      id: number,
      request: { password: string; enabled?: boolean; token?: string },
    ): Promise<boolean> => {
      setMutatingId(id);
      setMutationError(null);
      try {
        // Kiểu generated yêu cầu đủ trường (`T | null`): `null` = giữ nguyên, khớp
        // serde `Option` ở server. UI hiện tại chỉ đổi `enabled`/`token`.
        await api.patchSocialAccount(id, {
          label: null,
          handle: null,
          token: request.token !== undefined && request.token !== "" ? request.token : null,
          endpoint: null,
          notes: null,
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
    patch,
    remove,
  };
}
