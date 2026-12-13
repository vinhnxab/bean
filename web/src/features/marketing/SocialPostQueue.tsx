import { useMemo, useState } from "react";

import type { SocialAccountDto } from "@/api/generated/SocialAccountDto";
import type { SocialPostDto } from "@/api/generated/SocialPostDto";
import { HelpHint } from "@/components/HelpHint";
import { Badge, StatusDot } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { EmptyState, ErrorState, LoadingState, Panel } from "@/components/ui/Page";
import { useI18n } from "@/i18n";
import type { MessageKey } from "@/i18n/vi";
import { StepUpDialog } from "./StepUpDialog";
import { useSocialPosts } from "./useSocialPosts";

/**
 * Bảng hàng đợi bài đăng mạng xã hội (M37 Phase 3).
 *
 * Cột: ID, tiêu đề (kèm dấu `?` mở modal nội dung), trạng thái, lên lịch, tài
 * khoản, hành động (Duyệt / Xoá — đều cần step-up mật khẩu).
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
 * giảm nhiễu trên bảng khi không có ý định thao tác.
 */
export function SocialPostQueue({ accounts }: { accounts?: SocialAccountDto[] }) {
  const { t } = useI18n();
  const store = useSocialPosts();

  // Hành động đang chờ mật khẩu step-up: duyệt hoặc xoá một bài đăng.
  const [pending, setPending] = useState<
    { kind: "approve"; post: SocialPostDto } | { kind: "delete"; post: SocialPostDto } | null
  >(null);

  // Bài đang mở trong modal xem nội dung.
  const [viewing, setViewing] = useState<SocialPostDto | null>(null);

  // ID bài đăng đang được hover để hiện nút hành động (progressive disclosure).
  const [hoveredId, setHoveredId] = useState<number | null>(null);

  const accountLabel = useMemo(() => {
    const map = new Map(accounts?.map((a) => [a.id, a.label]) ?? []);
    return (id: number) => map.get(id) ?? String(id);
  }, [accounts]);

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
            <tr className="border-b border-border">
              <th className="text-left text-xs font-semibold text-muted-foreground w-12">ID</th>
              <th className="text-left text-xs font-semibold text-muted-foreground">
                {t("marketing.queue.colTitle")}
              </th>
              <th className="text-left text-xs font-semibold text-muted-foreground">
                {t("marketing.queue.colStatus")}
              </th>
              <th className="text-left text-xs font-semibold text-muted-foreground">
                {t("marketing.queue.colScheduled")}
              </th>
              <th className="text-left text-xs font-semibold text-muted-foreground">
                {t("marketing.queue.colAccount")}
              </th>
              <th className="text-right text-xs font-semibold text-muted-foreground w-24">
                {t("marketing.queue.colAction")}
              </th>
            </tr>
          </thead>
          <tbody className="divide-y divide-border">
            {store.posts.map((post) => {
              const hovered = hoveredId === post.id;
              const mutating = store.mutatingId === post.id;
              return (
                <tr
                  key={post.id}
                  className="group"
                  onMouseEnter={() => setHoveredId(post.id)}
                  onMouseLeave={() => setHoveredId(null)}
                >
                  <td className="font-mono text-xs">{post.id}</td>
                  <td className="min-w-0">
                    <div className="flex items-center gap-1.5">
                      <span className="truncate text-sm font-medium">
                        {post.title ?? t("marketing.queue.untitled")}
                      </span>
                      <Button
                        type="button"
                        variant="ghost"
                        size="sm"
                        className="h-5 w-5 p-0 opacity-0 group-hover:opacity-100"
                        onClick={() => setViewing(post)}
                        aria-label={t("marketing.queue.viewText")}
                      >
                        ?
                      </Button>
                    </div>
                    <p className="mt-0.5 truncate text-xs text-muted-foreground">{post.text}</p>
                  </td>
                  <td>
                    <Badge tone={statusTone(post.status)}>
                      <StatusDot tone={statusTone(post.status)} />
                      {t(statusLabel(post.status) as MessageKey)}
                    </Badge>
                  </td>
                  <td className="font-mono text-xs text-muted-foreground">{post.scheduled_at}</td>
                  <td className="text-sm">{accountLabel(post.account_id)}</td>
                  <td className="text-right">
                    {hovered && !mutating ? (
                      <>
                        {(post.status === "draft" || post.status === "failed") && (
                          <Button
                            type="button"
                            variant="outline"
                            size="sm"
                            disabled={mutating}
                            onClick={() => setPending({ kind: "approve", post })}
                          >
                            {t("marketing.queue.approve")}
                          </Button>
                        )}
                        <Button
                          type="button"
                          variant="outline"
                          size="sm"
                          className="border-alert text-alert hover:bg-alert/10"
                          disabled={mutating}
                          onClick={() => setPending({ kind: "delete", post })}
                        >
                          {t("common.delete")}
                        </Button>
                      </>
                    ) : null}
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

      <Dialog open={viewing !== null} onOpenChange={(next) => (!next ? setViewing(null) : undefined)}>
        <DialogContent className="sm:max-w-md">
          <DialogHeader>
            <DialogTitle>{t("marketing.queue.dialogTitle")}</DialogTitle>
            <DialogDescription>{viewing?.text ?? ""}</DialogDescription>
          </DialogHeader>
          <DialogFooter>
            <Button type="button" onClick={() => setViewing(null)}>
              {t("common.close")}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>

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
    </Panel>
  );
}
