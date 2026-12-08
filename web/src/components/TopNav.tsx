import { LogOutIcon, MenuIcon, PanelRightIcon } from "lucide-react";
import { useNavigate } from "react-router";

import { BeanAvatar } from "@/components/brand/BeanAvatar";
import { NotifyToggle } from "@/components/NotifyToggle";
import { SoundToggle } from "@/components/SoundToggle";
import { ThemeToggle } from "@/components/ThemeToggle";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { useLogout } from "@/features/auth/queries";
import { type Lang, useI18n } from "@/i18n";

/** Ngôn ngữ hỗ trợ, kèm tên hiển thị **viết tắt** — không dịch. */
const LANGUAGES: { code: Lang; label: string }[] = [
  { code: "vi", label: "VI" },
  { code: "en", label: "EN" },
];

/**
 * Chọn ngôn ngữ.
 *
 * Dùng `Select` chứ không phải `DropdownMenu`: hai ngôn ngữ là hai **trạng thái**
 * song song (chọn `en` thì `vi` tự tắt), không phải những hành động. Radix cho
 * mục `role="option"` + `aria-selected`, nên trình đọc màn hình đọc "đang chọn
 * Tiếng Việt" thay vì chỉ biết có một mục tên Tiếng Việt trong menu.
 *
 * Vì sao không phải `<select>` native: mở ra là giao diện của hệ điều hành —
 * không nhận token màu của app, nền trắng đụng nền tối.
 */
function LanguageSelect() {
  const { t, lang, setLang } = useI18n();
  const current = LANGUAGES.find((language) => language.code === lang) ?? LANGUAGES[0];

  return (
    <Select value={lang} onValueChange={(next) => setLang(next as Lang)}>
      <SelectTrigger
        size="sm"
        className="h-8 w-auto gap-2 px-2 text-sm"
        // Nhãn nói rõ đang ở ngôn ngữ nào, không bắt người dùng mở ra mới biết;
        // đây là nội dung của nút chứ không phải tooltip. `current` tra cùng
        // `LANGUAGES` với `SelectValue` nên không thể lệch với danh sách hiện ra.
        aria-label={`${t("common.language")}: ${current.label}`}
        data-slot="language-select"
      >
        <SelectValue />
      </SelectTrigger>
      <SelectContent>
        {LANGUAGES.map((language) => (
          <SelectItem key={language.code} value={language.code}>
            {language.label}
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  );
}

/**
 * Thanh điều hướng trên cùng — một "hòn đảo" kính độc lập ở đầu cột giữa
 * (bố cục đảo kiểu Telegram Web: mỗi khối chính nổi trên nền chung, cách mép
 * cửa sổ và cách hai sidebar bởi khe hở mà `ChatLayout` cấp). Trước đây nav là
 * overlay absolute phải tự trượt mép trái/phải theo hai sidebar; giờ nav nằm
 * trong luồng flex của cột giữa nên tự co giãn đúng — không còn cần đồng bộ
 * `md:left-*`/`md:right-*`, và cũng không còn nội dung cuộn chui dưới nav.
 *
 * Dưới `md` nav vẫn là đảo thường (ngăn kéo z-20/z-30 trượt ĐÈ lên — hành vi
 * sheet iOS giữ nguyên vì nav không còn z-index riêng).
 */
export function TopNav({
  onMenuOpen,
  onHistoryOpen,
  rightDrawerLabel,
}: {
  /** Mở ngăn kéo điều hướng (bên trái) — chỉ có trên mobile. */
  onMenuOpen: () => void;
  /** Mở ngăn kéo cột phải (hội thoại hoặc cài đặt) — mobile, và không có ở trang HUB. */
  onHistoryOpen?: () => void;
  /** Nhãn nút mở ngăn kéo cột phải, đổi theo ngữ cảnh trang hiện tại. */
  rightDrawerLabel?: string;
}) {
  const { t } = useI18n();
  const navigate = useNavigate();
  const logout = useLogout();

  async function signOut() {
    await logout.mutateAsync();
    navigate("/login", { replace: true });
  }

  return (
    <header
      className={
        // Đảo kính bo góc riêng: viền bao quanh định nghĩa mép trên nền tối,
        // `shrink-0` giữ nguyên 56px khi cột giữa co giãn.
        // `dash-anim-top` bất hoạt trừ khi tổ tiên có `.dash-enter` (ChatLayout
        // sau khi đăng nhập) — TopNav chỉ render trong ChatLayout nên an toàn.
        "glass dash-anim-top flex h-14 shrink-0 items-center justify-between gap-2 rounded-2xl border border-border px-3"
      }
    >
      <div className="flex min-w-0 items-center gap-1">
        <button
          type="button"
          className="shrink-0 rounded-lg p-2 text-muted-foreground transition-colors hover:bg-accent hover:text-foreground md:hidden"
          onClick={onMenuOpen}
          aria-label={t("common.menu")}
        >
          <MenuIcon className="size-5" aria-hidden="true" />
        </button>
        {onHistoryOpen ? (
          <button
            type="button"
            className="shrink-0 rounded-lg p-2 text-muted-foreground transition-colors hover:bg-accent hover:text-foreground md:hidden"
            onClick={onHistoryOpen}
            aria-label={rightDrawerLabel ?? t("sessions.openInSidebar")}
          >
            <PanelRightIcon className="size-5" aria-hidden="true" />
          </button>
        ) : null}
        <BeanAvatar size={32} title={t("app.title")} />
        <div className="ml-2 hidden min-w-0 sm:block">
          <p className="truncate text-sm font-bold">{t("app.title")}</p>
          <p className="truncate text-xs text-muted-foreground">{t("app.tagline")}</p>
        </div>
      </div>

      <div className="flex shrink-0 items-center gap-1">
        <LanguageSelect />
        {/* Icon trơn: top nav là hàng công cụ toàn icon, nhãn chữ sẽ phá nhịp —
            `aria-label` của `ThemeToggle` vẫn nói đủ "Chuyển sang giao diện sáng". */}
        <ThemeToggle className="size-8" />
        {/* Cùng nhóm lựa chọn toàn cục của thiết bị: thông báo nền + âm thanh
            gọi tên khi tab ẩn. Tên gọi cấu hình ở Cài đặt → Thông báo. */}
        <NotifyToggle className="size-8" />
        <SoundToggle className="size-8" />
        <DropdownMenu>
          <DropdownMenuTrigger asChild>
            <button
              type="button"
              className="flex size-9 shrink-0 items-center justify-center rounded-lg transition-colors hover:bg-accent"
              aria-label={t("common.account")}
            >
              {/* Ảnh đại diện: ứng dụng một người dùng, avatar chính là Bean. */}
              <BeanAvatar size={26} />
            </button>
          </DropdownMenuTrigger>
          <DropdownMenuContent align="end">
            <DropdownMenuItem onClick={() => void signOut()} disabled={logout.isPending} className="gap-2">
              <LogOutIcon className="size-4" aria-hidden="true" />
              {logout.isPending ? t("common.loading") : t("chat.logout")}
            </DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenu>
      </div>
    </header>
  );
}
