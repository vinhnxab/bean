import { useState } from "react";

import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { EmptyState, ErrorState, LoadingState, Panel } from "@/components/ui/Page";
import { useI18n } from "@/i18n";
import { legalErrorMessage, useLegalCheckInvoices } from "./queries";

/**
 * Tab ③ **Kiểm hóa đơn**: đối chiếu hình thức hóa đơn sổ kế toán với
 * NĐ 123/2020 + TT 78/2021 — số hóa đơn gần nhất kiểm được chỉnh 1..200
 * (mặc định 50). Kết luận chỉ mang tính tham khảo, không thay được cơ quan thuế.
 */
export function CheckInvoicesPanel() {
  const { t } = useI18n();
  const [limitInput, setLimitInput] = useState("50");
  const parsed = Number.parseInt(limitInput, 10);
  const limitValid = Number.isInteger(parsed) && parsed >= 1 && parsed <= 200;
  // Input chưa hợp lệ thì vẫn giữ truy vấn ở giá trị hợp lệ gần nhất (50) thay vì
  // tắt hẳn — người dùng thấy dữ liệu trong lúc sửa số.
  const check = useLegalCheckInvoices(limitValid ? parsed : 50);

  return (
    <Panel className="flex max-h-[calc(100svh_-_16rem)] flex-col">
      <div className="flex shrink-0 flex-wrap items-center gap-2">
        <h2 className="text-sm font-semibold">{t("legal.check.title")}</h2>
        <div className="ml-auto flex items-center gap-2">
          <label htmlFor="legal-check-limit" className="text-xs font-medium text-ink-muted">
            {t("legal.check.limit")}
          </label>
          <Input
            id="legal-check-limit"
            inputMode="numeric"
            value={limitInput}
            onChange={(e) => setLimitInput(e.target.value)}
            className="w-20"
            aria-invalid={!limitValid}
          />
          <Button type="button" size="sm" variant="outline" onClick={() => void check.refetch()}>
            {t("common.retry")}
          </Button>
        </div>
      </div>
      {!limitValid ? (
        <p className="mt-2 shrink-0 text-xs font-medium text-alert" role="alert">
          {t("legal.check.invalidLimit")}
        </p>
      ) : null}
      {check.data ? (
        <p className="hub-num mt-2 shrink-0 text-sm" role="status">
          {t("legal.check.summary", { checked: check.data.checked, ok: check.data.ok_count })}
        </p>
      ) : null}
      <div className="mt-3 min-h-0 flex-1 overflow-y-auto pr-1">
        {check.isPending ? (
          <LoadingState label={t("common.loading")} />
        ) : check.isError ? (
          <ErrorState
            message={legalErrorMessage(check.error) ?? undefined}
            onRetry={() => void check.refetch()}
          />
        ) : check.data.issues.length === 0 ? (
          <EmptyState title={t("legal.check.emptyTitle")} description={t("legal.check.emptyDesc")} />
        ) : (
          <div className="grid gap-2">
            {check.data.issues.map((issue) => (
              <article key={issue.invoice_id} className="rounded-xl border border-border p-3">
                <header className="flex items-center gap-2">
                  <span className="hub-num text-sm font-semibold">
                    {t("legal.check.invoiceId", { id: issue.invoice_id })}
                  </span>
                </header>
                <ul className="mt-1 grid gap-0.5">
                  {issue.problems.map((problem) => (
                    <li key={problem} className="text-xs text-ink-muted">
                      {problem}
                    </li>
                  ))}
                </ul>
              </article>
            ))}
          </div>
        )}
      </div>
    </Panel>
  );
}
