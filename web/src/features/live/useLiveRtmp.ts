import { useCallback, useEffect, useState } from "react";

import { api } from "@/api/client";
import type { LiveRtmpSettingsResponse } from "@/api/generated/LiveRtmpSettingsResponse";

/**
 * State của khung Cấu hình RTMPS trên trang Livestream (M36.1) — tách khỏi
 * component để render chỉ là ánh xạ state → JSX (agents.md mục 0.10).
 *
 * # Vì sao không dùng TanStack Query
 *
 * Chỉ hai trạng thái rất nhỏ (GET lúc mount, PUT khi lưu) và cần giữ cờ
 * `outcome` ngay sau khi lưu thành công để hiện thông báo trước khi clear —
 * query cache chỉ thêm phức tạp không cần thiết.
 *
 * # Giá trị URL không được giữ lại
 *
 * Input là **uncontrolled**: component không lưu URL nào trong state, hook cũng
 * vậy — sau khi lưu xong hoặc rời trang, stream key không còn ở đâu trong bộ
 * nhớ của UI (giống cách xử lý mật khẩu step-up).
 */
export function useLiveRtmp() {
  const [configured, setConfigured] = useState<boolean | null>(null);
  const [saving, setSaving] = useState(false);
  const [saveError, setSaveError] = useState<string | null>(null);
  const [outcome, setOutcome] = useState<"saved" | "saved_no_restart" | null>(null);

  useEffect(() => {
    const controller = new AbortController();
    api
      .liveRtmpSettings(controller.signal)
      .then((data: LiveRtmpSettingsResponse) => setConfigured(data.configured))
      .catch(() => setConfigured(null)); // GET lỗi → ẩn badge, không chặn phần còn lại của trang
    return () => controller.abort();
  }, []);

  const save = useCallback(async (url: string, password: string): Promise<boolean> => {
    setSaving(true);
    setSaveError(null);
    setOutcome(null);
    try {
      const result = await api.putLiveRtmpUrl({ url: url.trim(), password });
      setConfigured(true);
      setOutcome(result.restarted ? "saved" : "saved_no_restart");
      return true;
    } catch (error) {
      setSaveError(error instanceof Error && error.message !== "" ? error.message : null);
      return false;
    } finally {
      setSaving(false);
    }
  }, []);

  const clearOutcome = useCallback(() => setOutcome(null), []);

  return { configured, saving, saveError, outcome, save, clearOutcome };
}
