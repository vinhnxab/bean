import { type FormEvent, useEffect, useState } from "react";

import type { SocialPostDto } from "@/api/generated/SocialPostDto";
import type { SocialPostUpdateRequest } from "@/api/generated/SocialPostUpdateRequest";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Textarea } from "@/components/ui/textarea";
import { useI18n } from "@/i18n";
import type { useSocialPosts } from "./useSocialPosts";

/** RFC3339 UTC → giá trị cho `input[type="datetime-local"]` (giờ địa phương). */
function rfc3339ToInput(value: string): string {
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return "";
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}T${pad(date.getHours())}:${pad(date.getMinutes())}`;
}

/**
 * Hộp thoại **sửa bài đăng** (M37 Phase 3) — mở từ tiêu đề bài trong hàng đợi.
 *
 * Chỉ bài `draft`/`failed` mới sửa được (server chặn 409 với `queued`/`published`
 * — bài đã ủy quyền đăng hoặc đã đăng thật là bất biến). Lưu cần mật khẩu Bean
 * (step-up, D19.5); mật khẩu là controlled trong phạm vi hộp thoại, clear khi
 * đóng — không lên state toàn trang (mục 15.6).
 *
 * Giờ đăng nhập theo giờ địa phương qua `datetime-local` rồi đổi sang RFC3339
 * UTC khi gửi — UI hiển thị giờ theo múi giờ trình duyệt (mục 12.1).
 */
export function EditPostDialog({
  post,
  store,
  onClose,
}: {
  post: SocialPostDto | null;
  store: ReturnType<typeof useSocialPosts>;
  onClose: () => void;
}) {
  const { t } = useI18n();
  const { clearMutationError } = store;
  const [title, setTitle] = useState("");
  const [text, setText] = useState("");
  const [scheduled, setScheduled] = useState("");
  const [password, setPassword] = useState("");

  // Prefill mỗi lần mở dialog; mật khẩu luôn bắt đầu rỗng. Chỉ phụ thuộc `post`
  // (object đổi khi mở/đóng) — không đưa `store` vào deps vì identity đổi mỗi
  // render sẽ reset form liên tục.
  useEffect(() => {
    if (post === null) return;
    setTitle(post.title ?? "");
    setText(post.text);
    setScheduled(rfc3339ToInput(post.scheduled_at));
    setPassword("");
  }, [post]);

  const mutating = post !== null && store.mutatingId === post.id;
  const canSubmit = text.trim() !== "" && scheduled !== "" && password !== "" && !mutating;

  const resetAndClose = () => {
    clearMutationError();
    onClose();
  };

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    if (post === null || !canSubmit) return;
    const request: SocialPostUpdateRequest = {
      password,
      title: title.trim(),
      text: text.trim(),
      scheduled_at: new Date(scheduled).toISOString(),
    };
    const ok = await store.update(post.id, request);
    if (ok) {
      setPassword("");
      clearMutationError();
      onClose();
    }
  };

  return (
    <Dialog open={post !== null} onOpenChange={(next) => (!next && !mutating ? resetAndClose() : undefined)}>
      <DialogContent className="sm:max-w-lg" aria-describedby={undefined}>
        <DialogHeader>
          <DialogTitle>
            {post === null
              ? ""
              : t("marketing.queue.editTitle", { label: post.title ?? t("marketing.queue.untitled") })}
          </DialogTitle>
          <DialogDescription>{post === null ? "" : t("marketing.queue.editDesc")}</DialogDescription>
        </DialogHeader>
        <form className="grid gap-3" onSubmit={(e) => void submit(e)}>
          <div className="grid gap-1.5">
            <label htmlFor="edit-post-title" className="text-sm font-medium">
              {t("marketing.queue.colTitle")}
            </label>
            <Input
              id="edit-post-title"
              value={title}
              onChange={(e) => setTitle(e.target.value)}
              autoComplete="off"
              disabled={mutating}
            />
          </div>
          <div className="grid gap-1.5">
            <label htmlFor="edit-post-text" className="text-sm font-medium">
              {t("marketing.queue.textLabel")}
            </label>
            <Textarea
              id="edit-post-text"
              value={text}
              onChange={(e) => setText(e.target.value)}
              rows={6}
              disabled={mutating}
              className="min-h-24"
            />
          </div>
          <div className="grid gap-3 sm:grid-cols-2">
            <div className="grid gap-1.5">
              <label htmlFor="edit-post-scheduled" className="text-sm font-medium">
                {t("marketing.queue.colScheduled")}
              </label>
              <Input
                id="edit-post-scheduled"
                type="datetime-local"
                value={scheduled}
                onChange={(e) => setScheduled(e.target.value)}
                autoComplete="off"
                disabled={mutating}
              />
            </div>
            <div className="grid gap-1.5">
              <label htmlFor="edit-post-password" className="text-sm font-medium">
                {t("marketing.stepUpPassword")}
              </label>
              <Input
                id="edit-post-password"
                type="password"
                value={password}
                onChange={(e) => setPassword(e.target.value)}
                autoComplete="current-password"
                disabled={mutating}
              />
            </div>
          </div>
          {store.mutationError !== null ? (
            <p className="text-xs font-medium text-destructive" role="alert">
              {store.mutationError}
            </p>
          ) : null}
          <DialogFooter>
            <Button type="button" variant="outline" onClick={resetAndClose} disabled={mutating}>
              {t("common.cancel")}
            </Button>
            {mutating ? (
              <p className="self-center text-xs font-medium text-live" role="status">
                {t("marketing.queue.saving")}
              </p>
            ) : canSubmit ? (
              <Button type="submit">{t("common.save")}</Button>
            ) : null}
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
