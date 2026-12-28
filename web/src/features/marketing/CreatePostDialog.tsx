import { type FormEvent, useEffect, useState } from "react";

import type { SocialAccountDto } from "@/api/generated/SocialAccountDto";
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
import { useSocialPosts } from "./useSocialPosts";

/** Vị trí chọn sẵn trong ô tài khoản khi mở hộp thoại (chưa chọn gì). */
const NO_ACCOUNT = 0;

/**
 * Hộp thoại **tạo bài đăng từ nháp workspace** (M24/M48) — mở từ panel "Nháp
 * từ agent" (`WorkspaceDrafts`). Tiêu đề + nội dung prefill từ nháp; người
 * dùng chọn tài khoản đích và giờ đăng.
 *
 * Bài tạo ra ở trạng thái **nháp** (`social_posts.status = 'draft'`) — chưa
 * đăng đến khi được duyệt qua nút Duyệt trong hàng đợi (admin + step-up).
 * Lưu cần mật khẩu Bean (step-up, D19.5); mật khẩu là controlled trong phạm vi
 * hộp thoại, clear khi đóng — không lên state toàn trang (mục 15.6).
 */
export function CreatePostDialog({
  prefill,
  accounts,
  onClose,
}: {
  prefill: { name: string; text: string };
  accounts: SocialAccountDto[];
  onClose: () => void;
}) {
  const { t } = useI18n();
  const store = useSocialPosts();
  const [title, setTitle] = useState("");
  const [text, setText] = useState("");
  const [accountId, setAccountId] = useState(NO_ACCOUNT);
  const [scheduled, setScheduled] = useState("");
  const [password, setPassword] = useState("");

  // Prefill mỗi lần mở dialog; mật khẩu luôn bắt đầu rỗng. Chỉ phụ thuộc
  // `prefill` (object đổi khi mở/đóng).
  useEffect(() => {
    setTitle(prefill.name);
    setText(prefill.text);
    setAccountId(NO_ACCOUNT);
    setScheduled(defaultScheduleInput());
    setPassword("");
  }, [prefill]);

  const activeAccount = accountId !== NO_ACCOUNT;
  const canSubmit =
    activeAccount && text.trim() !== "" && scheduled !== "" && password !== "" && !store.creating;

  const resetAndClose = () => {
    store.clearCreateOutcome();
    onClose();
  };

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    if (!canSubmit) return;
    const ok = await store.create({
      account_id: accountId,
      text: text.trim(),
      title: title.trim(),
      scheduled_at: new Date(scheduled).toISOString(),
      password,
    });
    if (ok) {
      setPassword("");
      store.clearCreateOutcome();
      onClose();
    }
  };

  return (
    <Dialog open onOpenChange={(next) => (!next && !store.creating ? resetAndClose() : undefined)}>
      <DialogContent className="sm:max-w-lg" aria-describedby={undefined}>
        <DialogHeader>
          <DialogTitle>{t("marketing.drafts.createTitle", { label: prefill.name })}</DialogTitle>
          <DialogDescription>{t("marketing.drafts.createDesc")}</DialogDescription>
        </DialogHeader>
        <form className="grid gap-3" onSubmit={(e) => void submit(e)}>
          <div className="grid gap-1.5">
            <label htmlFor="create-post-account" className="text-sm font-medium">
              {t("marketing.queue.colAccount")}
            </label>
            <select
              id="create-post-account"
              value={accountId}
              onChange={(e) => setAccountId(Number(e.target.value))}
              className="rounded-md border border-border bg-transparent px-2 py-1.5 text-sm"
              disabled={store.creating}
            >
              <option value={NO_ACCOUNT}>—</option>
              {accounts
                .filter((account) => account.enabled)
                .map((account) => (
                  <option key={account.id} value={account.id}>
                    {account.label} ({account.platform})
                  </option>
                ))}
            </select>
          </div>
          <div className="grid gap-1.5">
            <label htmlFor="create-post-title" className="text-sm font-medium">
              {t("marketing.queue.colTitle")}
            </label>
            <Input
              id="create-post-title"
              value={title}
              onChange={(e) => setTitle(e.target.value)}
              autoComplete="off"
              disabled={store.creating}
            />
          </div>
          <div className="grid gap-1.5">
            <label htmlFor="create-post-text" className="text-sm font-medium">
              {t("marketing.queue.textLabel")}
            </label>
            <Textarea
              id="create-post-text"
              value={text}
              onChange={(e) => setText(e.target.value)}
              rows={6}
              disabled={store.creating}
              className="min-h-24"
            />
          </div>
          <div className="grid gap-3 sm:grid-cols-2">
            <div className="grid gap-1.5">
              <label htmlFor="create-post-scheduled" className="text-sm font-medium">
                {t("marketing.queue.colScheduled")}
              </label>
              <Input
                id="create-post-scheduled"
                type="datetime-local"
                value={scheduled}
                onChange={(e) => setScheduled(e.target.value)}
                autoComplete="off"
                disabled={store.creating}
              />
            </div>
            <div className="grid gap-1.5">
              <label htmlFor="create-post-password" className="text-sm font-medium">
                {t("marketing.stepUpPassword")}
              </label>
              <Input
                id="create-post-password"
                type="password"
                value={password}
                onChange={(e) => setPassword(e.target.value)}
                autoComplete="current-password"
                disabled={store.creating}
              />
            </div>
          </div>
          {store.createError !== null ? (
            <p className="text-xs font-medium text-destructive" role="alert">
              {store.createError}
            </p>
          ) : null}
          <DialogFooter>
            <Button type="button" variant="outline" onClick={resetAndClose} disabled={store.creating}>
              {t("common.cancel")}
            </Button>
            {store.creating ? (
              <p className="self-center text-xs font-medium text-live" role="status">
                {t("marketing.queue.saving")}
              </p>
            ) : canSubmit ? (
              <Button type="submit">{t("marketing.drafts.createPost")}</Button>
            ) : null}
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

/** Mặc định giờ đăng: +1 giờ kể từ bây giờ, làm tròn phút — người dùng sửa
 * được; định dạng cho `input[type="datetime-local"]` (giờ địa phương). */
function defaultScheduleInput(): string {
  const date = new Date(Date.now() + 60 * 60 * 1000);
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}T${pad(date.getHours())}:${pad(date.getMinutes())}`;
}
