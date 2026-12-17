import { useState } from "react";

import { Badge } from "@/components/ui/badge";
import { EmptyState, ErrorState, LoadingState, Panel } from "@/components/ui/Page";
import { useI18n } from "@/i18n";
import { formatDay } from "@/lib/format";
import { useCrmFollowups } from "./queries";

/** Trần cửa sổ ngày của select — khớp server (0..=90). */
const DAY_OPTIONS = [3, 7, 14, 30, 90] as const;

/**
 * Tab **Follow-up đến hạn**: việc tiếp theo của từng liên hệ có `next_action_date`
 * trong N ngày tới (hoặc đã trễ), sớm nhất trước — khuôn tab công nợ M41.
 * Đây chỉ là nhắc việc: Bean không tự gửi email/nhắn tin cho khách (D40).
 */
export function FollowupsPanel() {
  const { t, lang } = useI18n();
  const [days, setDays] = useState<number>(7);
  const followups = useCrmFollowups(days);

  return (
    <Panel className="flex max-h-[calc(100svh_-_16rem)] flex-col">
      <div className="flex shrink-0 flex-wrap items-center gap-2">
        <h2 className="text-sm font-semibold">{t("crm.followups.title")}</h2>
        <span className="hub-num text-xs text-ink-muted">{followups.data?.followups.length ?? 0}</span>
        <div className="ml-auto flex items-center gap-2">
          <label htmlFor="crm-followups-days" className="text-xs font-medium text-ink-muted">
            {t("crm.followups.days")}
          </label>
          <select
            id="crm-followups-days"
            value={days}
            onChange={(e) => setDays(Number(e.target.value))}
            className="rounded-md border border-border bg-transparent px-2 py-1 text-sm"
          >
            {DAY_OPTIONS.map((option) => (
              <option key={option} value={option}>
                {t("crm.followups.daysOption", { days: option })}
              </option>
            ))}
          </select>
        </div>
      </div>
      <p className="mt-2 shrink-0 text-xs text-ink-muted">{t("crm.followups.note")}</p>
      <div className="mt-3 min-h-0 flex-1 overflow-y-auto pr-1">
        {followups.isPending ? (
          <LoadingState label={t("common.loading")} />
        ) : followups.isError ? (
          <ErrorState onRetry={() => void followups.refetch()} />
        ) : followups.data.followups.length === 0 ? (
          <EmptyState title={t("crm.followups.emptyTitle")} description={t("crm.followups.emptyDesc")} />
        ) : (
          <table className="w-full min-w-[40rem] text-left text-sm">
            <thead>
              <tr className="text-xs text-ink-muted">
                <th scope="col" className="pb-2 pr-3 font-medium">
                  {t("crm.followups.colContact")}
                </th>
                <th scope="col" className="pb-2 pr-3 font-medium">
                  {t("crm.followups.colAction")}
                </th>
                <th scope="col" className="pb-2 pr-3 font-medium">
                  {t("crm.followups.colDue")}
                </th>
                <th scope="col" className="pb-2 font-medium">
                  {t("crm.followups.colSummary")}
                </th>
              </tr>
            </thead>
            <tbody>
              {followups.data.followups.map((followup) => (
                <tr
                  key={`${followup.contact.id}-${followup.touch.id}`}
                  className="border-t border-border align-top"
                >
                  <td className="py-2 pr-3 font-medium">
                    {followup.contact.name}
                    <span className="ml-1 text-xs text-ink-muted">#{followup.contact.id}</span>
                  </td>
                  <td className="py-2 pr-3">{followup.touch.next_action}</td>
                  <td className="py-2 pr-3">
                    <DueBadge date={followup.touch.next_action_date} />
                    <span className="ml-1 text-xs text-ink-muted">
                      {formatDay(followup.touch.next_action_date, lang)}
                    </span>
                  </td>
                  {/* Tóm tắt từ khách/agent là không tin cậy — văn bản thuần. */}
                  <td className="py-2 text-xs text-ink-muted">{followup.touch.summary}</td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </div>
    </Panel>
  );
}

/** Badge hạn follow-up: đã trễ/hôm nay = `danger`, còn hạn = `awaiting`. */
function DueBadge({ date }: { date: string }) {
  const { t } = useI18n();
  const due = new Date(`${date}T00:00:00`);
  const today = new Date();
  today.setHours(0, 0, 0, 0);
  if (due <= today) {
    return <Badge tone="danger">{t("crm.followups.dueNow")}</Badge>;
  }
  return <Badge tone="awaiting">{t("crm.followups.dueSoon")}</Badge>;
}
