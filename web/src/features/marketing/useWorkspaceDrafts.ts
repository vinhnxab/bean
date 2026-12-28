import { useCallback, useEffect, useRef, useState } from "react";

import { api } from "@/api/client";
import type { SocialDraftContentResponse } from "@/api/generated/SocialDraftContentResponse";
import type { SocialDraftsListResponse } from "@/api/generated/SocialDraftsListResponse";
import type { SocialWorkspaceDraftDto } from "@/api/generated/SocialWorkspaceDraftDto";

/**
 * State nháp marketing trong workspace (M24/M48) — tách khỏi component để
 * render chỉ là ánh xạ state → JSX (mục 0.10).
 *
 * Danh sách nháp tải một lần khi mở trang; nội dung từng nháp tải **theo nhu
 * cầu** khi người dùng bấm tên (progressive disclosure) — không đổ toàn bộ nội
 * dung mọi nháp vào UI chỉ để liệt kê.
 *
 * GET `/api/social/drafts` không chứa secret, mọi phiên đã đăng nhập đều xem
 * được; việc tạo bài đăng từ nháp vẫn qua `useSocialPosts.create` (admin +
 * step-up, server tự chặn 403).
 */
export function useWorkspaceDrafts() {
  const [drafts, setDrafts] = useState<SocialWorkspaceDraftDto[] | null>(null);
  const [loadError, setLoadError] = useState(false);

  // Nháp đang mở nội dung — null = tất cả đang đóng.
  const [openName, setOpenName] = useState<string | null>(null);
  const [content, setContent] = useState<SocialDraftContentResponse | null>(null);
  const [contentError, setContentError] = useState(false);

  // Khoá mounted chặn setState sau khi unmount (cùng quy ước useSocialPosts).
  const mounted = useRef(true);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);

  const reload = useCallback(async (signal?: AbortSignal) => {
    try {
      const data: SocialDraftsListResponse = await api.socialDrafts(signal);
      if (mounted.current) {
        setDrafts(data.drafts);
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

  /** Bấm tên nháp: mở (tải nội dung lần đầu) hoặc đóng nếu đang mở. */
  const toggle = useCallback(
    async (name: string) => {
      if (openName === name) {
        setOpenName(null);
        setContent(null);
        setContentError(false);
        return;
      }
      setOpenName(name);
      setContent(null);
      setContentError(false);
      try {
        const data = await api.socialDraft(name);
        if (mounted.current) setContent(data);
      } catch {
        if (mounted.current) setContentError(true);
      }
    },
    [openName],
  );

  return { drafts, loadError, reload, openName, content, contentError, toggle };
}
