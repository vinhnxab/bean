import { Check, Trash2 } from "lucide-react";
import { useMemo, useState } from "react";

import type { SocialAccountDto } from "@/api/generated/SocialAccountDto";
import type { SocialPostDto } from "@/api/generated/SocialPostDto";
import { HelpHint } from "@/components/HelpHint";
import { Badge, StatusDot } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { EmptyState, ErrorState, LoadingState, Panel } from "@/components/ui/Page";
import { type Translate, useI18n } from "@/i18n";
import type { MessageKey } from "@/i18n/vi";
import { EditPostDialog } from "./EditPostDialog";
import { StepUpDialog } from "./StepUpDialog";
import { useSocialPosts } from "./useSocialPosts";

/** Mã lỗi ở đầu chuỗi `error` — backend ghi dạng `[code] message` (vd. `[http_403]`). */
function errorCode(error: string): string | null {
  return /^\[([a-z0-9_]+)\]/.exec(error)?.[1] ?? null;
}

/** Mã lỗi ≠ `http_NNN` → khoá i18n. Whitelist tường minh: mã lạ hiển thị nguyên
 * dạng thay vì gọi `t()` với khoá không tồn tại (`t` trả `undefined`). */
const ERROR_CODE_KEYS: Record<string, MessageKey> = {
  account_not_found: "marketing.queue.errCode.account_not_found",
  http_error: "marketing.queue.errCode.http_error",
  missing_handle: "marketing.queue.errCode.missing_handle",
  missing_token: "marketing.queue.errCode.missing_token",
  no_endpoint: "marketing.queue.errCode.no_endpoint",
  not_configured: "marketing.queue.errCode.not_configured",
  not_utf8: "marketing.queue.errCode.not_utf8",
  store_error: "marketing.queue.errCode.store_error",
};

/** Nhãn hiển thị: `http_403` → "HTTP 403" (ngôn ngữ trung tính); mã khác qua
 * i18n; mã lạ (backend mới hơn UI) giữ nguyên dạng thay vì hiện trống. */
function errorCodeLabel(code: string, t: Translate): string {
  const http = /^http_(\d{3})$/.exec(code);
  if (http !== null) return `HTTP ${http[1]}`;
  const key = ERROR_CODE_KEYS[code];
  return key !== undefined ? t(key) : code;
}

/**
 * Bảng hàng đợi bài đăng mạng xã hội (M37 Phase 3).
 *
 * Cột: ID, tiêu đề (kèm dấu `?` — bấm mở popover nội dung, không chen chữ bài
 * đăng vào hàng; với bài draft/failed tiêu đề là nút mở hộp thoại sửa), trạng
 * thái (bài failed kèm chi tiết lỗi từ nền tảng), nền tảng, lên lịch, tài
 * khoản, hành động (Duyệt / Xoá — đều cần step-up mật khẩu) dạng nút icon
 * (`aria-label` + `title` mang nhãn gốc — truy cập bàn phím và tooltip giữ nguyên).
 *
 * # Lỗi hiển thị gọn
 *
 * Bài `failed` hiện **mã lỗi** trong badge (`HTTP 403`, `missing_token`…)
 * thay cho chữ "Lỗi" — mã do backend gắn đầu chuỗi `error` dạng `[code]`.
 * Thông báo đầy đủ chỉ ở tooltip hover trên badge, không chen vào bảng.
 *
 * # Màu trạng thái (không chỉ dựa vào màu)
 *
 * - draft → idle (chấm xám nét)
 * - queued → awaiting (viền tím, cần hành động)
 * - published → working (chấm xanh lá)
 * - failed → danger (chấm đỏ)
 *
 * # Progressive disclosure
 *
 * Nút "Duyệt" và "Xoá" chỉ hiện khi người dùng hover vào hàng bài đăng đó —
 * giảm nhiễu trên bảng khi không có ý định thao tác. Khung hành động luôn được
 * render với chiều cao cố định (`h-8`) nên hover không làm dòng nhảy lên xuống.
 */
export function SocialPostQueue({ accounts }: { accounts?: SocialAccountDto[] }) {
  const { t } = useI18n();
  const store = useSocialPosts();

  // Hành động đang chờ mật khẩu step-up: duyệt hoặc xoá một bài đăng.
  const [pending, setPending] = useState<
    { kind: "approve"; post: SocialPostDto } | { kind: "delete"; post: SocialPostDto } | null
  >(null);

  // ID bài đăng đang được hover để hiện nút hành động (progressive disclosure).
  const [hoveredId, setHoveredId] = useState<number | null>(null);

  // Bài đăng đang mở hộp thoại sửa — chỉ draft/failed (queued/published bất biến).
  const [editFor, setEditFor] = useState<SocialPostDto | null>(null);

  const accountLabel = useMemo(() => {
    const map = new Map(accounts?.map((a) => [a.id, a.label]) ?? []);
    return (id: number) => map.get(id) ?? String(id);
  }, [accounts]);

  const accountPlatform = useMemo(() => {
    const map = new Map(accounts?.map((a) => [a.id, a.platform]) ?? []);
    return (id: number) => map.get(id) ?? "";
  }, [accounts]);

  // Nhãn nền tảng theo i18n; platform lạ (không trong 4 nền tảng chuẩn) hiển
  // thị nguyên văn thay vì để key rỗng.
  const platformLabel = (platform: string): string => {
    switch (platform) {
      case "x":
        return t("settings.social.platform.x");
      case "facebook":
        return t("settings.social.platform.facebook");
      case "tiktok":
        return t("settings.social.platform.tiktok");
      case "youtube":
        return t("settings.social.platform.youtube");
      default:
        return platform;
    }
  };

  const statusTone = (status: string): "idle" | "working" | "awaiting" | "danger" => {
    switch (status) {
      case "draft":
        return "idle";
      case "queued":
        return "awaiting";
      case "published":
        return "working";
      case "failed":
        return "danger";
      default:
        return "idle";
    }
  };

  const statusLabel = (status: string): MessageKey => {
    switch (status) {
      case "draft":
        return "marketing.queue.statusDraft";
      case "queued":
        return "marketing.queue.statusQueued";
      case "published":
        return "marketing.queue.statusPublished";
      case "failed":
        return "marketing.queue.statusFailed";
      default:
        return "marketing.queue.statusDraft";
    }
  };

  const confirm = (password: string) => {
    if (pending === null) return;
    if (pending.kind === "approve") {
      void store.approve(pending.post.id, password).then((ok) => {
        if (ok) setPending(null);
      });
    } else {
      void store.remove(pending.post.id, password).then((ok) => {
        if (ok) setPending(null);
      });
    }
  };

  if (store.loadError) {
    return <ErrorState onRetry={() => void store.reload()} />;
  }
  if (store.posts === null) {
    return <LoadingState label={t("common.loading")} />;
  }
  if (store.posts.length === 0) {
    return (
      <Panel>
        <div className="flex items-center gap-2">
          <h2 className="text-sm font-semibold">{t("marketing.queue.title")}</h2>
          <HelpHint title={t("marketing.queue.title")} text={t("marketing.queue.help")} />
        </div>
        <EmptyState title={t("marketing.queue.emptyTitle")} description={t("marketing.queue.emptyDesc")} />
      </Panel>
    );
  }

  return (
    <Panel>
      <div className="flex items-center gap-2">
        <h2 className="text-sm font-semibold">{t("marketing.queue.title")}</h2>
        <HelpHint title={t("marketing.queue.title")} text={t("marketing.queue.help")} />
      </div>

      {store.mutationError !== null ? (
        <p className="mt-2 text-xs font-medium text-destructive" role="alert">
          {store.mutationError}
        </p>
      ) : null}

      <div className="mt-3 overflow-x-auto">
        <table className="w-full text-sm">
          <thead>
            {/* py-2 cho mọi ô: dòng một dòng chữ cũng cao hơn nút action (h-8)
                — nút không chạm border header hay hàng liền kề. */}
            <tr className="border-b border-border">
              <th className="py-2 text-left text-xs font-semibold text-muted-foreground w-12">ID</th>
              <th className="py-2 text-left text-xs font-semibold text-muted-foreground">
                {t("marketing.queue.colTitle")}
              </th>
              <th className="py-2 text-left text-xs font-semibold text-muted-foreground">
                {t("marketing.queue.colStatus")}
              </th>
              <th className="py-2 text-left text-xs font-semibold text-muted-foreground">
                {t("marketing.queue.colPlatform")}
              </th>
              <th className="py-2 text-left text-xs font-semibold text-muted-foreground">
                {t("marketing.queue.colScheduled")}
              </th>
              <th className="py-2 text-left text-xs font-semibold text-muted-foreground">
                {t("marketing.queue.colAccount")}
              </th>
              {/* min-w đủ chứa hai nút icon khi hover — cột không giãn làm các cột
                  khác bị đẩy (bảng dùng table-layout tự động). */}
              <th className="min-w-24 py-2 text-right text-xs font-semibold text-muted-foreground">
                {t("marketing.queue.colAction")}
              </th>
            </tr>
          </thead>
          <tbody className="divide-y divide-border">
            {store.posts.map((post) => {
              const hovered = hoveredId === post.id;
              const mutating = store.mutatingId === post.id;
              const failedCode = post.status === "failed" && post.error ? errorCode(post.error) : null;
              return (
                <tr
                  key={post.id}
                  onMouseEnter={() => setHoveredId(post.id)}
                  onMouseLeave={() => setHoveredId(null)}
                >
                  <td className="py-2 font-mono text-xs">{post.id}</td>
                  <td className="min-w-0 py-2">
                    <div className="flex items-center gap-1.5">
                      {post.status === "draft" || post.status === "failed" ? (
                        <button
                          type="button"
                          className="min-w-0 truncate text-left text-sm font-medium hover:underline"
                          onClick={() => setEditFor(post)}
                        >
                          {post.title ?? t("marketing.queue.untitled")}
                        </button>
                      ) : (
                        <span className="truncate text-sm font-medium">
                          {post.title ?? t("marketing.queue.untitled")}
                        </span>
                      )}
                      <HelpHint
                        title={post.title ?? t("marketing.queue.untitled")}
                        text={post.text}
                        label={t("marketing.queue.viewText")}
                        testId={`help-hint-post-${post.id}`}
                        className="size-4"
                      />
                    </div>
                  </td>
                  <td className="py-2">
                    <Badge
                      tone={statusTone(post.status)}
                      title={post.status === "failed" && post.error ? post.error : undefined}
                    >
                      <StatusDot tone={statusTone(post.status)} />
                      {failedCode !== null
                        ? errorCodeLabel(failedCode, t)
                        : t(statusLabel(post.status) as MessageKey)}
                    </Badge>
                  </td>
                  <td className="py-2 text-sm text-muted-foreground">
                    {platformLabel(accountPlatform(post.account_id)) || "—"}
                  </td>
                  <td className="py-2 font-mono text-xs text-muted-foreground">{post.scheduled_at}</td>
                  <td className="py-2 text-sm">{accountLabel(post.account_id)}</td>
                  <td className="py-2 text-right">
                    {/* Khung luôn render với chiều cao cố định để hover hiện nút
                        không làm dòng nhảy (min-height trên <tr> không hoạt động). */}
                    <div className="flex h-8 items-center justify-end gap-2">
                      {hovered && !mutating ? (
                        <>
                          {(post.status === "draft" || post.status === "failed") && (
                            <Button
                              type="button"
                              variant="outline"
                              size="icon"
                              className="size-8"
                              disabled={mutating}
                              aria-label={t("marketing.queue.approve")}
                              title={t("marketing.queue.approve")}
                              onClick={() => setPending({ kind: "approve", post })}
                            >
                              <Check />
                            </Button>
                          )}
                          <Button
                            type="button"
                            variant="outline"
                            size="icon"
                            className="size-8 border-alert text-alert hover:bg-alert/10"
                            disabled={mutating}
                            aria-label={t("common.delete")}
                            title={t("common.delete")}
                            onClick={() => setPending({ kind: "delete", post })}
                          >
                            <Trash2 />
                          </Button>
                        </>
                      ) : null}
                    </div>
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
      </div>

      {store.created ? (
        <p className="mt-3 text-xs font-medium text-live" role="status">
          {t("marketing.queue.created")}
        </p>
      ) : null}
      {store.createError !== null ? (
        <p className="mt-3 text-xs font-medium text-destructive" role="alert">
          {store.createError}
        </p>
      ) : null}

      <StepUpDialog
        open={pending !== null}
        title={
          pending === null
            ? ""
            : pending.kind === "approve"
              ? t("marketing.queue.approveTitle")
              : t("marketing.queue.deleteTitle")
        }
        description={
          pending === null
            ? ""
            : pending.kind === "delete"
              ? t("marketing.queue.deleteDesc", {
                  label: pending.post.title ?? t("marketing.queue.untitled"),
                })
              : t("marketing.queue.approveDesc", {
                  label: pending.post.title ?? t("marketing.queue.untitled"),
                })
        }
        confirmLabel={pending?.kind === "delete" ? t("common.delete") : t("common.save")}
        danger={pending?.kind === "delete"}
        pending={pending !== null && store.mutatingId === pending.post.id}
        onConfirm={confirm}
        onCancel={() => setPending(null)}
      />
      <EditPostDialog post={editFor} store={store} onClose={() => setEditFor(null)} />
    </Panel>
  );
}
