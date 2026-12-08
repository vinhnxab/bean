import { Eye, EyeOff, LoaderCircleIcon } from "lucide-react";
import { type FormEvent, useEffect, useState } from "react";
import { useLocation, useNavigate } from "react-router";

import { ApiRequestError } from "@/api/client";
import { BeanAvatar } from "@/components/brand/BeanAvatar";
import { ThemeToggle } from "@/components/ThemeToggle";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { Input } from "@/components/ui/input";
import { useLogin } from "@/features/auth/queries";
import { useI18n } from "@/i18n";
import { Enter, prefersReducedMotion } from "@/lib/anim";
import { cn } from "@/lib/utils";

/**
 * Máy trạng thái màn đăng nhập (theo tài liệu recreation "dot-to-button"):
 *
 * - `login` — form tương tác; ô chứa nút chỉ mở khi mật khẩu có nội dung.
 * - `authenticating` — khoá input/nút, nút hiện spinner + "Đang đăng nhập…".
 * - `transitioning` — đăng nhập thành công: thẻ mờ dần/trượt lên ~650 ms rồi mới
 *   điều hướng. **Thẻ phải còn mount suốt animation** — đổi màn ngay lập tức là
 *   mất luôn hiệu ứng thoát (lỗi phổ biến của mẫu này).
 */
type Phase = "login" | "authenticating" | "transitioning";

export function LoginPage() {
  const { t } = useI18n();
  const navigate = useNavigate();
  const location = useLocation();
  const login = useLogin();
  const [phase, setPhase] = useState<Phase>("login");
  const [password, setPassword] = useState("");
  const [showPassword, setShowPassword] = useState(false);
  const next = readNext(location.search);

  // Bean chỉ đăng nhập bằng mật khẩu (không có ô email như bản mẫu) nên điều
  // kiện mở ô nút gọn hơn: mật khẩu có nội dung.
  const canSubmit = password.trim().length > 0;
  const slotVisible = canSubmit;
  const busy = phase !== "login";

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!canSubmit || phase !== "login") return;
    setPhase("authenticating");
    try {
      await login.mutateAsync({ password });
      // Thành công: giữ thẻ mount thêm một nhịp cho animation thoát chạy xong;
      // điều hướng do effect dưới đảm nhiệm sau khi animation kết thúc.
      setPhase("transitioning");
    } catch (error) {
      setPhase("login");
      // Backend chỉ trả thông đoạp an toàn; không hiển thị chi tiết lỗi nội bộ.
      if (!(error instanceof ApiRequestError)) setPassword("");
    }
  }

  useEffect(() => {
    if (phase !== "transitioning") return undefined;
    // Giảm chuyển động: nhảy gần như ngay, nhưng vẫn đợi 1 tick để trạng thái
    // "đã đăng nhập" kịp đọc được (tài liệu mục accessibility).
    const wait = prefersReducedMotion() ? 50 : 650;
    // `state.dashEnter` bảo ChatLayout bật animation vào của các hòn đảo; cờ bị
    // ChatLayout xóa ngay sau khi áp dụng để F5 không phát lại.
    const timer = window.setTimeout(
      () => navigate(next, { replace: true, state: { dashEnter: true } }),
      wait,
    );
    return () => window.clearTimeout(timer);
  }, [phase, navigate, next]);

  const error = login.error instanceof ApiRequestError && phase === "login" ? login.error : null;
  return (
    // `grid h-svh place-items-center overflow-y-auto`: một màn hình, không để trình
    // duyệt cuộn. `grid` (không `flex`) + `place-items-center` canh giữa mà vẫn
    // cuộn được từ **đầu** khi khung quá thấp (bàn phím điện thoại) — flexbox
    // `justify-center` + `overflow` sẽ cắt mất mép trên, không cuộn tới được.
    <main className="relative grid h-svh place-items-center overflow-y-auto bg-background p-4">
      {/* Nút chủ đề đặt ở góc màn hình: màn đăng nhập là nơi người dùng hay đổi
          chủ đề lần đầu, không nên bắt họ đăng nhập mới đổi được. */}
      <ThemeToggle className="absolute top-4 right-4" />
      {/* Thẻ đăng nhập trượt lên khi vào màn: chào đón thay vì "đã có sẵn".
          Khi `transitioning`, thẻ còn mount nhưng mang class thoát (blur + trượt
          lên + thu nhỏ) — animation định nghĩa trong index.css `@keyframes login-exit`. */}
      <Enter kind="rise">
        <Card className={cn("w-full max-w-sm gap-7 py-7", phase === "transitioning" && "login-card-exit")}>
          <CardHeader>
            <BeanAvatar size={56} className="mb-3" title={t("login.title")} />
            <CardTitle className="text-2xl tracking-tight">{t("login.title")}</CardTitle>
            <CardDescription>{t("login.subtitle")}</CardDescription>
          </CardHeader>
          <CardContent>
            <form onSubmit={submit} className="space-y-4">
              <label className="block text-sm font-medium" htmlFor="password">
                {t("login.password")}
              </label>
              <div className="relative">
                <Input
                  id="password"
                  name="password"
                  type={showPassword ? "text" : "password"}
                  autoComplete="current-password"
                  value={password}
                  onChange={(event) => setPassword(event.target.value)}
                  className="h-11 pr-10"
                  required
                  disabled={busy}
                />
                <button
                  type="button"
                  onClick={() => setShowPassword(!showPassword)}
                  className="absolute right-3 top-1/2 -translate-y-1/2 text-muted-foreground hover:text-foreground"
                  tabIndex={-1}
                  disabled={busy}
                >
                  {showPassword ? <EyeOff className="h-4 w-4" /> : <Eye className="h-4 w-4" />}
                </button>
              </div>
              {error ? (
                <p className="rounded-md bg-destructive/10 px-3 py-2 text-sm text-destructive" role="alert">
                  {error.code === "rate_limited" ? t("login.rateLimited") : t("login.invalid")}
                </p>
              ) : null}
              {/* Ô chứa nút mở/rộng theo nội dung mật khẩu (`.login-slot` trong
                  index.css): nút sinh ra từ một "hạt" tròn gần như 0 kích thước,
                  nở chậm thành nút full-width rồi nhãn mới hiện. Giữ trong DOM cả
                  khi ẩn là chủ ý — transition mở/đóng mới mượt được. */}
              <div className={cn("login-slot", slotVisible && "is-visible")} aria-hidden={!slotVisible}>
                {/* Nút riêng, KHÔNG dùng `Button` chung: press-effect GSAP của
                    Button ghi inline `transform: scale(.96)` khi nhấn — đè đúng
                    thuộc tính `transform` mà animation nở đang chạy (tài liệu mục
                    "Important transform detail"). Hover chỉ đổi nền, không transform. */}
                <button
                  type="submit"
                  className="h-11 w-full rounded-full bg-brand text-sm font-medium text-brand-ink transition-colors hover:bg-brand-strong focus-visible:ring-2 focus-visible:ring-live/40 focus-visible:outline-none disabled:pointer-events-none"
                  disabled={!slotVisible || busy}
                  tabIndex={slotVisible ? 0 : -1}
                >
                  <span className="login-button-label inline-flex items-center justify-center gap-2">
                    {busy ? (
                      <>
                        <LoaderCircleIcon className="size-4 animate-spin" aria-hidden />
                        {t("login.signingIn")}
                      </>
                    ) : (
                      t("login.submit")
                    )}
                  </span>
                </button>
              </div>
            </form>
          </CardContent>
        </Card>
      </Enter>
    </main>
  );
}

function readNext(search: string): string {
  const value = new URLSearchParams(search).get("next");
  return value?.startsWith("/") && !value.startsWith("//") ? value : "/";
}
