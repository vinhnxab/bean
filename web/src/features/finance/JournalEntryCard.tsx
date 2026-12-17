import type { ReactNode } from "react";

import type { FinanceEntryDto } from "@/api/generated/FinanceEntryDto";
import { Badge } from "@/components/ui/badge";
import { useI18n } from "@/i18n";
import { formatMoney, formatRateScaled } from "./money";

/**
 * Thẻ một bút toán: thông tin chung (ngày, kỳ, diễn giải, trạng thái, người
 * tạo/đăng) + bảng **nguyên vẹn** các dòng Nợ/Có — số tiền gốc theo tiền tệ của
 * dòng và số quy VND bất biến đã lưu (`amount_base_minor`). Bảng dòng luôn hiện
 * đủ, không gộp: đây là bằng chứng sổ sách người dùng duyệt.
 *
 * Trạng thái hiển thị theo hình khối + chữ (không chỉ màu): `draft` = viền cam
 * `--need` (chờ bạn duyệt), `posted` = chấm xanh `--live`.
 */
export function JournalEntryCard({
  entry,
  actions,
}: {
  entry: FinanceEntryDto;
  /** Nút hành động (Đăng sổ / Bỏ) đặt cạnh tiêu đề — panel gọi truyền vào. */
  actions?: ReactNode;
}) {
  const { t } = useI18n();
  const isPosted = entry.status === "posted";

  return (
    <article className={`rounded-xl border p-3 ${isPosted ? "border-rule" : "border-need bg-need/5"}`}>
      <header className="flex flex-wrap items-center gap-2">
        <span className="hub-num text-sm font-semibold">{t("finance.entry.id", { id: entry.id })}</span>
        {isPosted ? (
          <Badge tone="working">
            <span aria-hidden className="size-2 rounded-full bg-live" />
            {t("finance.status.posted")}
          </Badge>
        ) : (
          <Badge tone="awaiting">{t("finance.status.draft")}</Badge>
        )}
        <span className="hub-num text-xs text-ink-muted">{entry.entry_date}</span>
        <span className="truncate text-sm font-medium">{entry.description}</span>
        <div className="ml-auto flex items-center gap-2">{actions}</div>
      </header>
      <p className="mt-1 text-xs text-ink-muted">
        {t("finance.entry.by", { by: entry.created_by })}
        {isPosted && entry.approved_by !== ""
          ? ` · ${t("finance.entry.approvedBy", { by: entry.approved_by })}`
          : ""}
      </p>
      <table className="mt-2 w-full text-sm">
        <thead>
          <tr className="border-b border-border text-left text-xs font-semibold text-muted-foreground">
            <th className="py-1 pr-2">{t("finance.entry.colAccount")}</th>
            <th className="py-1 pr-2">{t("finance.entry.colSide")}</th>
            <th className="py-1 pr-2 text-right">{t("finance.entry.colAmount")}</th>
            <th className="py-1 pr-2 text-right">{t("finance.entry.colRate")}</th>
            <th className="py-1 text-right">{t("finance.entry.colBase")}</th>
          </tr>
        </thead>
        <tbody className="divide-y divide-border">
          {entry.lines.map((line) => (
            <tr key={line.id}>
              <td className="py-1 pr-2 font-mono text-xs">{line.account_code}</td>
              <td className="py-1 pr-2">
                {line.side === "debit" ? t("finance.side.debit") : t("finance.side.credit")}
              </td>
              <td className="hub-num py-1 pr-2 text-right">
                {formatMoney(line.currency, line.amount_minor)}
                <span className="ml-1 text-xs text-ink-muted">{line.currency}</span>
              </td>
              <td className="hub-num py-1 pr-2 text-right text-xs text-ink-muted">
                {line.currency === "VND" ? "—" : formatRateScaled(line.rate_scaled)}
              </td>
              <td className="hub-num py-1 text-right">{formatMoney("VND", line.amount_base_minor)}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </article>
  );
}
