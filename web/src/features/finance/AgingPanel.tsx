import type { FinanceAgingItemDto } from "@/api/generated/FinanceAgingItemDto";
import { EmptyState, ErrorState, LoadingState, Panel } from "@/components/ui/Page";
import { useI18n } from "@/i18n";
import type { MessageKey } from "@/i18n/vi";
import { formatMoney } from "./money";
import { financeErrorMessage, useFinanceAging } from "./queries";

/**
 * Tab ⑤ **Công nợ** (hardening M41, D38.9): hóa đơn chưa thanh toán — phải thu
 * (`ar`, bán) và phải trả (`ap`, mua), nhóm theo ngày quá hạn. Chỉ đọc: trả
 * tiền đi qua bút toán nháp ở tab Sổ nhật ký rồi đăng sổ, không có nút đổi
 * trạng thái ở đây.
 */
export function AgingPanel() {
  const { t } = useI18n();
  const aging = useFinanceAging();

  return (
    <Panel className="flex max-h-[calc(100svh_-_16rem)] flex-col">
      <div className="flex shrink-0 flex-wrap items-center gap-2">
        <h2 className="text-sm font-semibold">{t("finance.aging.title")}</h2>
        <p className="text-xs text-ink-muted">{t("finance.aging.desc")}</p>
      </div>
      <div className="mt-3 min-h-0 flex-1 overflow-y-auto pr-1">
        {aging.isPending ? (
          <LoadingState label={t("common.loading")} />
        ) : aging.isError ? (
          <ErrorState onRetry={() => void aging.refetch()} />
        ) : (
          <AgingBody error={financeErrorMessage(aging.error)} data={aging.data ?? null} />
        )}
      </div>
    </Panel>
  );
}

function AgingBody({
  data,
  error,
}: {
  data: Awaited<ReturnType<typeof useFinanceAging>>["data"];
  error: string | null;
}) {
  const { t } = useI18n();
  if (error !== null && error !== "" && data === null) {
    return <ErrorState onRetry={() => undefined} />;
  }
  if (!data) {
    return <LoadingState label={t("common.loading")} />;
  }
  if (data.items.length === 0) {
    return <EmptyState title={t("finance.aging.emptyTitle")} description={t("finance.aging.emptyDesc")} />;
  }

  const sumVnd = (side: string) =>
    data.totals
      .filter((total) => total.side === side)
      .reduce((acc, total) => acc + total.total_base_minor, 0);
  const count = (side: string) =>
    data.totals.filter((total) => total.side === side).reduce((acc, total) => acc + total.count, 0);

  return (
    <div className="flex flex-col gap-3">
      <div className="grid gap-2 sm:grid-cols-2">
        <div className="rounded-xl border border-border p-3">
          <p className="text-xs text-ink-muted">{t("finance.aging.ar")}</p>
          <p className="hub-num text-lg font-semibold">{formatMoney("VND", sumVnd("ar"))}</p>
          <p className="text-xs text-ink-muted">{t("finance.aging.invoiceCount", { count: count("ar") })}</p>
        </div>
        <div className="rounded-xl border border-border p-3">
          <p className="text-xs text-ink-muted">{t("finance.aging.ap")}</p>
          <p className="hub-num text-lg font-semibold">{formatMoney("VND", sumVnd("ap"))}</p>
          <p className="text-xs text-ink-muted">{t("finance.aging.invoiceCount", { count: count("ap") })}</p>
        </div>
      </div>

      <table className="w-full text-sm">
        <thead>
          <tr className="border-b border-border text-left text-xs font-semibold text-muted-foreground">
            <th className="py-1 pr-2">{t("finance.aging.colInvoice")}</th>
            <th className="py-1 pr-2">{t("finance.aging.colPartner")}</th>
            <th className="py-1 pr-2">{t("finance.aging.colDue")}</th>
            <th className="py-1 pr-2 text-right">{t("finance.aging.colTotal")}</th>
            <th className="py-1 text-right">{t("finance.aging.colVnd")}</th>
          </tr>
        </thead>
        <tbody className="divide-y divide-border">
          {data.items.map((item) => (
            <AgingRow key={item.invoice_id} item={item} />
          ))}
        </tbody>
      </table>

      {data.missing_fx.length > 0 && (
        <div className="rounded-xl border border-need/40 p-3 text-xs text-ink-muted">
          <p className="font-semibold text-need">{t("finance.aging.missingFxTitle")}</p>
          <ul className="mt-1 list-inside list-disc">
            {data.missing_fx.map((note) => (
              <li key={note}>{note}</li>
            ))}
          </ul>
        </div>
      )}
      <p className="text-xs text-ink-muted">{t("finance.aging.asOf", { asOf: data.as_of })}</p>
    </div>
  );
}

/** Nhóm ageing → khoá i18n (bảng tường minh thay khoá nội suy — TS strict). */
const BUCKET_KEYS: Record<string, MessageKey> = {
  not_due: "finance.aging.bucket.not_due",
  d1_30: "finance.aging.bucket.d1_30",
  d31_60: "finance.aging.bucket.d31_60",
  d61_90: "finance.aging.bucket.d61_90",
  d90p: "finance.aging.bucket.d90p",
  no_due: "finance.aging.bucket.no_due",
};

function AgingRow({ item }: { item: FinanceAgingItemDto }) {
  const { t } = useI18n();
  const bucketLabel = t(BUCKET_KEYS[item.bucket] ?? "finance.aging.bucket.no_due");
  const due =
    item.due_date === ""
      ? bucketLabel
      : item.days_overdue !== undefined && item.days_overdue !== null
        ? `${bucketLabel} (+${item.days_overdue})`
        : `${bucketLabel} (${item.due_date})`;
  return (
    <tr>
      <td className="py-1 pr-2">
        <span
          className={`mr-1 inline-block rounded px-1 text-[10px] font-semibold ${
            item.side === "ar" ? "bg-live/15 text-live" : "bg-need/15 text-need"
          }`}
        >
          {item.side === "ar" ? "AR" : "AP"}
        </span>
        <span className="font-mono text-xs">
          {item.symbol}/{item.number}
        </span>
      </td>
      <td className="py-1 pr-2">{item.partner_name}</td>
      <td className="py-1 pr-2 text-xs">{due}</td>
      <td className="hub-num py-1 pr-2 text-right">{formatMoney(item.currency, item.total_minor)}</td>
      <td className="hub-num py-1 text-right">
        {item.total_base_minor === undefined || item.total_base_minor === null
          ? "—"
          : formatMoney("VND", item.total_base_minor)}
      </td>
    </tr>
  );
}
