//! Sidebar phải cho màn **Cài đặt**: điều hướng giữa các section.

import {
  BellRingIcon,
  Building2Icon,
  CpuIcon,
  GaugeIcon,
  KeyRoundIcon,
  type LucideIcon,
  MessageCircleIcon,
  MicIcon,
  SearchIcon,
  ShieldCheckIcon,
  SlidersIcon,
  XIcon,
} from "lucide-react";
import { NavLink } from "react-router";

import { useI18n } from "@/i18n";
import type { MessageKey } from "@/i18n/vi";

/**
 * Các mục cài đặt. Thêm/bớt mục là thêm/bớt một dòng — sau đó khai báo route
 * tại `SettingsPage`.
 *
 * Chỉ còn label: description của từng section nằm sau dấu hỏi ở **đầu panel**
 * tương ứng (HelpHint) — nav một dòng mỗi mục, và mô tả đọc đúng ngữ cảnh khi
 * đang ở trong section.
 */
const SETTINGS_SECTIONS: {
  to: string;
  labelKey: MessageKey;
  icon: LucideIcon;
}[] = [
  {
    to: "/settings/general",
    labelKey: "settings.section.general",
    icon: GaugeIcon,
  },
  {
    to: "/settings/providers",
    labelKey: "settings.section.providers",
    icon: CpuIcon,
  },
  {
    to: "/settings/voice",
    labelKey: "settings.section.voice",
    icon: MicIcon,
  },
  {
    to: "/settings/password",
    labelKey: "settings.section.password",
    icon: KeyRoundIcon,
  },
  {
    to: "/settings/notifications",
    labelKey: "settings.section.notifications",
    icon: BellRingIcon,
  },
  {
    to: "/settings/channels",
    labelKey: "settings.section.channels",
    icon: MessageCircleIcon,
  },
  {
    to: "/settings/search",
    labelKey: "settings.section.search",
    icon: SearchIcon,
  },
  {
    to: "/settings/integrations",
    labelKey: "settings.section.integrations",
    icon: Building2Icon,
  },
  {
    to: "/settings/social",
    labelKey: "settings.section.social",
    icon: XIcon,
  },
  {
    to: "/settings/roles",
    labelKey: "settings.section.roles",
    icon: ShieldCheckIcon,
  },
  {
    to: "/settings/advanced",
    labelKey: "settings.section.advanced",
    icon: SlidersIcon,
  },
];

/**
 * Sidebar phải cho màn **Cài đặt**: điều hướng giữa các section, thay thế ngăn
 * kéo hội thoại (hai thứ không cùng tồn tại — đang cài đặt thì không cần danh
 * sách hội thoại chiếm cột phải).
 *
 * Cùng pattern với `RightSidebar`: desktop là cột thường trú, mobile là ngăn
 * kéo trượt từ mép phải kèm overlay bấm ra ngoài để đóng.
 */
export function SettingsSidebar({
  open,
  onClose,
  onNavigate,
}: {
  open: boolean;
  onClose: () => void;
  onNavigate: () => void;
}) {
  const { t } = useI18n();

  return (
    <>
      {open ? (
        <button
          type="button"
          aria-label={t("common.close")}
          className="fixed inset-0 z-20 bg-black/60 md:hidden"
          onClick={onClose}
        />
      ) : null}
      <aside
        data-testid="settings-sidebar"
        data-open={open || undefined}
        aria-label={t("settings.title")}
        // Cùng pattern đảo kính với `RightSidebar`: mobile là ngăn kéo ép mép,
        // desktop là đảo bo góc riêng viền bao quanh.
        className={`glass dash-anim-right fixed inset-y-0 right-0 z-30 flex w-72 flex-col border-l border-border transition-transform duration-200 md:static md:translate-x-0 md:rounded-2xl md:border ${open ? "translate-x-0" : "translate-x-full"}`}
      >
        {/* `h-14`: cùng chiều cao đảo TopNav nên kẻ ngang đầu ba đảo thẳng hàng qua khe hở. */}
        <div className="flex h-14 shrink-0 items-center justify-between gap-2 border-b border-border p-3">
          <h2 className="text-base font-bold">{t("settings.title")}</h2>
          <button
            type="button"
            className="shrink-0 rounded-lg p-2 text-muted-foreground transition-colors hover:bg-accent hover:text-foreground md:hidden"
            onClick={onClose}
            aria-label={t("settings.closeSidebar")}
          >
            <XIcon className="size-5" aria-hidden="true" />
          </button>
        </div>
        <nav
          aria-label={t("settings.nav")}
          className="flex min-h-0 flex-1 flex-col gap-1 overflow-y-auto p-3"
        >
          {SETTINGS_SECTIONS.map((section) => (
            <NavLink
              key={section.to}
              to={section.to}
              onClick={onNavigate}
              className={({ isActive }) =>
                [
                  "flex items-start gap-3 rounded-lg px-3 py-2 text-sm transition-colors",
                  isActive
                    ? "bg-accent font-semibold text-foreground"
                    : "text-muted-foreground hover:bg-background hover:text-foreground",
                ].join(" ")
              }
            >
              <section.icon className="mt-0.5 size-4 shrink-0" aria-hidden="true" />
              <span className="block min-w-0 truncate">{t(section.labelKey)}</span>
            </NavLink>
          ))}
        </nav>
      </aside>
    </>
  );
}
