import { useState } from "react";

import { Badge } from "@/components/ui/badge";
import { Input } from "@/components/ui/input";
import { EmptyState, ErrorState, LoadingState, Panel } from "@/components/ui/Page";
import { useI18n } from "@/i18n";
import { formatDay } from "@/lib/format";
import { useLegalDeadlines } from "./queries";

/** Ngày hôm nay dạng YYYY-MM-DD (múi giờ trình duyệt) — mặc định của ô mốc. */
function todayIso(): string {
  const now = new Date();
  const month = String(now.getMonth() + 1).padStart(2, "0");
  const day = String(now.getDate()).padStart(2, "0");
  return `${now.getFullYear()}-${month}-${day}`;
}

/**
 * Tab ② **Hạn kê khai**: các nghĩa vụ kê khai/nộp thuế còn hạn, tăng dần theo
 * hạn, tính từ ngày mốc (mặc định hôm nay — đổi được).
 *
 * Badge số ngày còn lại theo mức khẩn: ≤7 ngày `--alert` (đỏ), ≤30 ngày `--need`
 * (cam), còn lại `--live` (xanh). Kết quả chỉ mang tính tham khảo, không thay
 * được cơ quan thuế.
 */
export function DeadlinesPanel() {
  const { t, lang } = useI18n();
  const [asOf, setAsOf] = useState(todayIso());
  const asOfValid = /^\d{4}-\d{2}-\d{2}$/.test(asOf);
  const deadlines = useLegalDeadlines(asOfValid ? asOf : "");

  return (
    <Panel className="flex max-h-[calc(100svh_-_16rem)] flex-col">
      <div className="flex shrink-0 flex-wrap items-center gap-2">
        <h2 className="text-sm font-semibold">{t("legal.deadlines.title")}</h2>
        <span className="hub-num text-xs text-ink-muted">{deadlines.data?.deadlines.length ?? 0}</span>
        <div className="ml-auto flex items-center gap-2">
          <label htmlFor="legal-deadlines-as-of" className="text-xs font-medium text-ink-muted">
            {t("legal.deadlines.asOf")}
          </label>
          <Input
            id="legal-deadlines-as-of"
            type="date"
            value={asOf}
            onChange={(e) => setAsOf(e.target.value)}
            className="w-40"
          />
        </div>
      </div>
      <div className="mt-3 min-h-0 flex-1 overflow-y-auto pr-1">
        {deadlines.isPending ? (
          <LoadingState label={t("common.loading")} />
        ) : deadlines.isError ? (
          <ErrorState onRetry={() => void deadlines.refetch()} />
        ) : deadlines.data.deadlines.length === 0 ? (
          <EmptyState title={t("legal.deadlines.emptyTitle")} description={t("legal.deadlines.emptyDesc")} />
        ) : (
          <table className="w-full min-w-[44rem] text-left text-sm">
            <thead>
              <tr className="text-xs text-ink-muted">
                <th scope="col" className="pb-2 pr-3 font-medium">
                  {t("legal.deadlines.colObligation")}
                </th>
                <th scope="col" className="pb-2 pr-3 font-medium">
                  {t("legal.deadlines.colPeriod")}
                </th>
                <th scope="col" className="pb-2 pr-3 font-medium">
                  {t("legal.deadlines.colDue")}
                </th>
                <th scope="col" className="pb-2 pr-3 font-medium">
                  {t("legal.deadlines.colDaysLeft")}
                </th>
                <th scope="col" className="pb-2 font-medium">
                  {t("legal.deadlines.colBasis")}
                </th>
              </tr>
            </thead>
            <tbody>
              {deadlines.data.deadlines.map((deadline) => (
                <tr
                  key={`${deadline.obligation}-${deadline.due_date}`}
                  className="border-t border-border align-top"
                >
                  <td className="py-2 pr-3 font-medium">{deadline.obligation}</td>
                  <td className="py-2 pr-3 text-ink-muted">{deadline.period}</td>
                  <td className="py-2 pr-3">{formatDay(deadline.due_date, lang)}</td>
                  <td className="py-2 pr-3">
                    <DaysLeftBadge days={deadline.days_left} />
                  </td>
                  <td className="py-2 text-xs text-ink-muted">{deadline.legal_basis}</td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </div>
    </Panel>
  );
}

/**
 * Badge số ngày còn lại: hình khối + chữ đổi theo mức khẩn (không chỉ dựa vào
 * màu) — `danger` khi ≤7 ngày hoặc trễ, `awaiting` khi ≤30, `working` khi còn xa.
 */
function DaysLeftBadge({ days }: { days: number }) {
  const { t } = useI18n();
  if (days <= 0) {
    return <Badge tone="danger">{t("legal.deadlines.dueToday")}</Badge>;
  }
  if (days <= 7) {
    return <Badge tone="danger">{t("legal.deadlines.daysLeft", { days })}</Badge>;
  }
  if (days <= 30) {
    return <Badge tone="awaiting">{t("legal.deadlines.daysLeft", { days })}</Badge>;
  }
  return <Badge tone="working">{t("legal.deadlines.daysLeft", { days })}</Badge>;
}
