import { useId } from "react";

import { type Lang, useI18n } from "@/i18n";

/**
 * Lá cờ **tự vẽ inline SVG** — không tải từ CDN (mục 15.7: CSP `default-src 'self'`,
 * không tài nguyên ngoài). Chỉ hai ngôn ngữ nên chỉ cần hai cờ; bản vẽ tối giản đủ
 * nhận diện ở cỡ 20px: cờ Việt là nền đỏ + sao vàng, cờ Anh hoá thành sọc + góc
 * xanh (vì sao thật của cả hai cờ quá nhỏ để vẽ đúng chi tiết).
 */

/** Cờ Việt Nam: nền đỏ #DA251D, sao vàng năm cánh #FFFF00 (tỷ lệ chuẩn 2:3 co vào tròn). */
function FlagVi({ className }: { className?: string }) {
  return (
    <svg viewBox="0 0 32 32" className={className} aria-hidden="true" focusable="false">
      <circle cx="16" cy="16" r="16" fill="#DA251D" />
      <path
        d="M16 8.6 L17.66 13.71 L23.04 13.71 L18.69 16.87 L20.35 21.99 L16 18.83 L11.65 21.99 L13.31 16.87 L8.96 13.71 L14.34 13.71 Z"
        fill="#FFFF00"
      />
    </svg>
  );
}

/** Cờ Hoa Kỳ rút gọn: 13 sọc đỏ trắng + góc xanh chấm sao, cắt tròn. */
function FlagEn({ className }: { className?: string }) {
  // `useId` để clip-path không đụng id khi component render hai lần trên một trang.
  const clipId = useId();
  const stripe = 32 / 13;
  return (
    <svg viewBox="0 0 32 32" className={className} aria-hidden="true" focusable="false">
      <defs>
        <clipPath id={clipId}>
          <circle cx="16" cy="16" r="16" />
        </clipPath>
      </defs>
      <g clipPath={`url(#${clipId})`}>
        <rect width="32" height="32" fill="#FFFFFF" />
        {[0, 2, 4, 6, 8, 10, 12].map((i) => (
          <rect key={i} y={i * stripe} width="32" height={stripe} fill="#B22234" />
        ))}
        <rect width="14.4" height={5 * stripe} fill="#3C3B6E" />
        {[3, 6, 9].map((y) =>
          [3, 6, 9, 12].map((x) => <circle key={`${x}-${y}`} cx={x} cy={y} r="0.9" fill="#FFFFFF" />),
        )}
      </g>
    </svg>
  );
}

const FLAGS: Record<Lang, (props: { className?: string }) => React.ReactElement> = {
  vi: FlagVi,
  en: FlagEn,
};

/**
 * Nút chuyển ngôn ngữ — **toggle một bấm** thay vì dropdown.
 *
 * Chỉ có hai ngôn ngữ nên dropdown là hai lần bấm cho một việc làm được trong một:
 * bấm là sang ngôn ngữ còn lại. Cờ tròn thể hiện **ngôn ngữ đang dùng** (cùng quy
 * ước với `ThemeToggle`: icon nói trạng thái hiện tại, `title`/`aria-label` nói
 * hành động), `ring-1 ring-border` giữ cờ nền trắng (EN) không tan vào nền sáng.
 *
 * `aria-label` theo mẫu "nhãn: giá trị hiện tại, hành động" của ThemeToggle — trình
 * đọc màn hình nghe được cả trạng thái lẫn việc sắp xảy ra.
 */
export function LanguageToggle({ className = "" }: { className?: string }) {
  const { t, lang, setLang } = useI18n();
  const next: Lang = lang === "vi" ? "en" : "vi";
  const Flag = FLAGS[lang];
  const action = next === "vi" ? t("lang.toVi") : t("lang.toEn");

  return (
    <button
      type="button"
      onClick={() => setLang(next)}
      aria-label={`${t("common.language")}: ${t(`lang.${lang}`)}, ${action}`}
      title={action}
      data-slot="language-toggle"
      data-lang={lang}
      className={`flex size-8 shrink-0 items-center justify-center rounded-full transition-colors hover:bg-accent ${className}`}
    >
      <span className="block size-5 overflow-hidden rounded-full ring-1 ring-border">
        <Flag className="size-full" />
      </span>
    </button>
  );
}
