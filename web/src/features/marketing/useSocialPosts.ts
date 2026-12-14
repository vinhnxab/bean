import { useCallback, useEffect, useRef, useState } from "react";

import { api } from "@/api/client";
import type { SocialPostCreateRequest } from "@/api/generated/SocialPostCreateRequest";
import type { SocialPostDto } from "@/api/generated/SocialPostDto";
import type { SocialPostsListResponse } from "@/api/generated/SocialPostsListResponse";
import type { SocialPostUpdateRequest } from "@/api/generated/SocialPostUpdateRequest";

/**
 * State của hàng đợi bài đăng mạng xã hội (M37 Phase 3) — tách khỏi component để
 * render chỉ là ánh xạ state → JSX (mục 0.10).
 *
 * # Quy tắc bảo mật
 *
 * - Mật khẩu step-up đi qua state cục bộ của form, clear ngay sau khi gửi — không
 *   lên store toàn trang, không vào query cache (mục 15.6).
 * - GET `/api/social/posts` không chứa secret, mọi phiên đã đăng nhập đều xem được.
 * - Mutation (tạo/duyệt/xoá) là admin + step-up (server tự chặn 403).
 *
 * # Vì sao không dùng TanStack Query
 *
 * Mỗi mutation cần mật khẩu step-up và UI cần giữ `outcome`/lỗi ngay sau khi lưu
 * rồi clear — query cache chỉ thêm phức tạp không cần thiết (cùng lý do với
 * `useSocialAccounts` / `useLiveRtmp`).
 */
export function useSocialPosts() {
  const [posts, setPosts] = useState<SocialPostDto[] | null>(null);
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
      const data: SocialPostsListResponse = await api.socialPosts(signal);
      if (mounted.current) {
        setPosts(data.posts);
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

  /** Tạo bài mới (draft) — admin + step-up. Caller clear secret inputs sau khi lưu. */
  const create = useCallback(
    async (request: SocialPostCreateRequest): Promise<boolean> => {
      setCreating(true);
      setCreateError(null);
      setCreated(false);
      try {
        await api.createSocialPost(request);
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

  /** Sửa bài (chỉ draft/failed) — admin + step-up. */
  const update = useCallback(
    async (id: number, request: SocialPostUpdateRequest): Promise<boolean> => {
      setMutatingId(id);
      setMutationError(null);
      try {
        await api.updateSocialPost(id, request);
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

  /** Duyệt bài (draft/failed → queued) — admin + step-up. */
  const approve = useCallback(
    async (id: number, password: string): Promise<boolean> => {
      setMutatingId(id);
      setMutationError(null);
      try {
        await api.approveSocialPost(id, password);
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

  /** Xoá bài — admin + step-up. */
  const remove = useCallback(
    async (id: number, password: string): Promise<boolean> => {
      setMutatingId(id);
      setMutationError(null);
      try {
        await api.deleteSocialPost(id, password);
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
    posts,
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
    approve,
    update,
    remove,
  };
}
