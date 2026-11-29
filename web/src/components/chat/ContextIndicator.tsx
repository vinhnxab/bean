import { useI18n } from "@/i18n";
import { contextLeftPercent, contextLeftTone } from "@/lib/contextUsage";
import { cn } from "@/lib/utils";

export type ContextIndicatorProps = {
  usedTokens: number;
  budgetTokens: number;
};

/**
 * Chỉ báo một dòng "còn X% context" nằm cạnh gợi ý phím tắt dưới ô soạn.
 *
 * Giá trị đến từ `GET /api/sessions/{id}/context` (server ước lượng cùng công thức
 * vòng lặp agent), client chỉ chọn màu theo ngưỡng 50%/20% — không tự tính lại.
 * `role="status"` để trình đọc màn hình đọc thay đổi mà không chen ngang.
 */
export function ContextIndicator({ usedTokens, budgetTokens }: ContextIndicatorProps) {
  const { t } = useI18n();
  const percent = contextLeftPercent(usedTokens, budgetTokens);
  const tone = contextLeftTone(percent);
  return (
    <p
      role="status"
      title={t("chat.context.hint")}
      data-tone={tone}
      className={cn(
        "shrink-0 text-xs tabular-nums",
        tone === "alert" && "text-alert",
        tone === "warn" && "text-need",
        tone === "muted" && "text-muted-foreground/70",
      )}
    >
      {t("chat.context.left", { percent })}
    </p>
  );
}
