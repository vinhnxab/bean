import { type FormEvent, useEffect, useId, useState } from "react";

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
import { useI18n } from "@/i18n";

/**
 * Hộp thoại **step-up mật khẩu** cho các quyết định kế toán (M41): đăng sổ bút
 * toán, chốt kỳ. Đăng sổ là hành động của **người đăng nhập** — agent không có
 * đường này — nên server luôn đòi mật khẩu (D38.3/D19.5).
 *
 * Mật khẩu là controlled **trong phạm vi hộp thoại** và clear ngay khi đóng/submit
 * xong — không lên state toàn trang, không vào cache nào (mục 15.6).
 */
export function StepUpDialog({
  open,
  title,
  description,
  confirmLabel,
  pending = false,
  onConfirm,
  onCancel,
}: {
  open: boolean;
  title: string;
  description: string;
  confirmLabel: string;
  pending?: boolean;
  onConfirm: (password: string) => void;
  onCancel: () => void;
}) {
  const { t } = useI18n();
  const [password, setPassword] = useState("");
  const inputId = useId();

  // Đổi nội dung hoặc mở lại là ô mật khẩu phải trống — không tái dùng giá trị cũ.
  useEffect(() => {
    if (open) setPassword("");
  }, [open]);

  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (pending || password === "") return;
    onConfirm(password);
  };

  return (
    <Dialog open={open} onOpenChange={(next) => (!next && !pending ? onCancel() : undefined)}>
      <DialogContent className="sm:max-w-sm" aria-describedby={undefined}>
        <DialogHeader>
          <DialogTitle>{title}</DialogTitle>
          <DialogDescription>{description}</DialogDescription>
        </DialogHeader>
        <form onSubmit={submit} className="grid gap-3">
          <div className="grid gap-1.5">
            <label htmlFor={inputId} className="text-sm font-medium">
              {t("finance.stepUpPassword")}
            </label>
            <Input
              id={inputId}
              type="password"
              value={password}
              onChange={(e) => setPassword(e.target.value)}
              autoComplete="current-password"
              autoFocus
              disabled={pending}
            />
          </div>
          <DialogFooter>
            <Button type="button" variant="outline" onClick={onCancel} disabled={pending}>
              {t("common.cancel")}
            </Button>
            <Button type="submit" disabled={pending || password === ""}>
              {confirmLabel}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
