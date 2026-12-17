import { useState } from "react";

import type { FinanceReportResponse } from "@/api/generated/FinanceReportResponse";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { EmptyState, ErrorState, LoadingState, Panel } from "@/components/ui/Page";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { useI18n } from "@/i18n";
import { formatMoney } from "./money";
import { FINANCE_REPORT_KINDS, type FinanceReportKind, useFinanceReport } from "./queries";

/** Kỳ hiện tại dạng YYYY-MM — mặc định của bộ chọn kỳ báo cáo. */
function currentPeriod(): string {
  const now = new Date();
  return `${now.getFullYear()}-${String(now.getMonth() + 1).padStart(2, "0")}`;
}

/**
 * Tab ④ **Báo cáo**: chọn loại (cân đối số phát sinh / lãi-lỗ / ngân sách) và kỳ
 * `YYYY-MM`. Server chỉ tính bút toán **đã đăng**; mỗi kind chỉ điền đúng phần
 * của nó trong `FinanceReportResponse`, phần còn lại rỗng.
 */
export function ReportsPanel() {
  const { t } = useI18n();
  const [kind, setKind] = useState<FinanceReportKind>("trial_balance");
  const [period, setPeriod] = useState(currentPeriod());
  const report = useFinanceReport(kind, period);

  return (
    <Panel className="flex max-h-[calc(100svh_-_16rem)] flex-col">
      <div className="flex shrink-0 flex-wrap items-center gap-2">
        <h2 className="text-sm font-semibold">{t("finance.reports.title")}</h2>
        <Select value={kind} onValueChange={(value) => setKind(value as FinanceReportKind)}>
          <SelectTrigger size="sm" aria-label={t("finance.reports.kindLabel")}>
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            {FINANCE_REPORT_KINDS.map((value) => (
              <SelectItem key={value} value={value}>
                {t(`finance.reports.kind.${value}`)}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
        <Input
          type="month"
          value={period}
          onChange={(e) => setPeriod(e.target.value)}
          aria-label={t("finance.reports.period")}
          className="w-40"
        />
        <Button type="button" size="sm" variant="outline" onClick={() => void report.refetch()}>
          {t("common.retry")}
        </Button>
      </div>
      <div className="mt-3 min-h-0 flex-1 overflow-y-auto pr-1">
        {report.isPending ? (
          <LoadingState label={t("common.loading")} />
        ) : report.isError ? (
          <ErrorState onRetry={() => void report.refetch()} />
        ) : (
          <ReportBody report={report.data} />
        )}
      </div>
    </Panel>
  );
}

/** Vẽ phần tương ứng với `kind` — server bảo đảm chỉ một phần có dữ liệu. */
function ReportBody({ report }: { report: FinanceReportResponse }) {
  const { t } = useI18n();
  if (report.kind === "pnl" && report.pnl !== null) {
    const pnl = report.pnl;
    return (
      <div className="grid gap-2 sm:grid-cols-3">
        <div className="rounded-xl border border-border p-3">
          <p className="text-xs text-ink-muted">{t("finance.reports.pnl.revenue")}</p>
          <p className="hub-num text-lg font-semibold">{formatMoney("VND", pnl.revenue_base_minor)}</p>
        </div>
        <div className="rounded-xl border border-border p-3">
          <p className="text-xs text-ink-muted">{t("finance.reports.pnl.expense")}</p>
          <p className="hub-num text-lg font-semibold">{formatMoney("VND", pnl.expense_base_minor)}</p>
        </div>
        <div className="rounded-xl border border-border p-3">
          <p className="text-xs text-ink-muted">{t("finance.reports.pnl.profit")}</p>
          {/* Lãi xanh/lỗ đỏ theo token trạng thái — không dùng màu trang trí. */}
          <p
            className={`hub-num text-lg font-semibold ${
              pnl.profit_base_minor < 0 ? "text-alert" : "text-live"
            }`}
          >
            {formatMoney("VND", pnl.profit_base_minor)}
          </p>
        </div>
      </div>
    );
  }
  if (report.kind === "budget") {
    if (report.budget.length === 0) {
      return (
        <EmptyState
          title={t("finance.reports.emptyTitle")}
          description={t("finance.reports.budget.emptyDesc")}
        />
      );
    }
    return (
      <table className="w-full text-sm">
        <thead>
          <tr className="border-b border-border text-left text-xs font-semibold text-muted-foreground">
            <th className="py-1 pr-2">{t("finance.reports.colAccount")}</th>
            <th className="py-1 pr-2 text-right">{t("finance.reports.budget.colBudget")}</th>
            <th className="py-1 pr-2 text-right">{t("finance.reports.budget.colActual")}</th>
            <th className="py-1 text-right">{t("finance.reports.budget.colUsage")}</th>
          </tr>
        </thead>
        <tbody className="divide-y divide-border">
          {report.budget.map((row) => {
            const usage =
              row.budget_base_minor > 0
                ? Math.round((row.actual_base_minor / row.budget_base_minor) * 100)
                : null;
            return (
              <tr key={`${row.period}-${row.account_code}`}>
                <td className="py-1 pr-2">
                  <span className="font-mono text-xs">{row.account_code}</span> {row.account_name}
                </td>
                <td className="hub-num py-1 pr-2 text-right">{formatMoney("VND", row.budget_base_minor)}</td>
                <td className="hub-num py-1 pr-2 text-right">{formatMoney("VND", row.actual_base_minor)}</td>
                <td className="hub-num py-1 text-right">{usage === null ? "—" : `${usage}%`}</td>
              </tr>
            );
          })}
        </tbody>
      </table>
    );
  }
  // `trial_balance` (và mọi kind lạ về sau: rơi về bảng cân đối).
  if (report.rows.length === 0) {
    return (
      <EmptyState
        title={t("finance.reports.emptyTitle")}
        description={t("finance.reports.trial.emptyDesc")}
      />
    );
  }
  return (
    <table className="w-full text-sm">
      <thead>
        <tr className="border-b border-border text-left text-xs font-semibold text-muted-foreground">
          <th className="py-1 pr-2">{t("finance.reports.colAccount")}</th>
          <th className="py-1 pr-2">{t("finance.reports.colName")}</th>
          <th className="py-1 pr-2 text-right">{t("finance.reports.colDebit")}</th>
          <th className="py-1 text-right">{t("finance.reports.colCredit")}</th>
        </tr>
      </thead>
      <tbody className="divide-y divide-border">
        {report.rows.map((row) => (
          <tr key={row.account_code}>
            <td className="py-1 pr-2 font-mono text-xs">{row.account_code}</td>
            <td className="py-1 pr-2">{row.account_name}</td>
            <td className="hub-num py-1 pr-2 text-right">{formatMoney("VND", row.debit_base_minor)}</td>
            <td className="hub-num py-1 text-right">{formatMoney("VND", row.credit_base_minor)}</td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}
