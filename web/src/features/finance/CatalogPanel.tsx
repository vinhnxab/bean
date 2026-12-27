import { type ReactNode, useId, useState } from "react";

import type { FinanceAccountUpsertRequest } from "@/api/generated/FinanceAccountUpsertRequest";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { EmptyState, ErrorState, LoadingState, Panel } from "@/components/ui/Page";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { useI18n } from "@/i18n";
import { todayIso } from "./dates";
import { formatRateScaled, parseRateScaled } from "./money";
import {
  financeErrorMessage,
  useCloseFinancePeriod,
  useFinanceAccounts,
  useFinanceFxRate,
  useFinancePeriods,
  usePutFinanceFxRate,
  useSetFinanceAccountActive,
  useUpsertFinanceAccount,
} from "./queries";
import { StepUpDialog } from "./StepUpDialog";

/** Các loại tài khoản kế toán — khớp enum phía server. */
const ACCOUNT_KINDS = ["asset", "liability", "equity", "revenue", "expense"] as const;

/** Thu hẹp `kind` từ server về enum đã biết — tiền lạ thì hiển thị nguyên văn. */
function isAccountKind(value: string): value is (typeof ACCOUNT_KINDS)[number] {
  return (ACCOUNT_KINDS as readonly string[]).includes(value);
}

/**
 * Ô nhập có nhãn: `<label htmlFor>` + control bên cạnh — quy ước a11y của repo,
 * qua được `lint/a11y/noLabelWithoutControl` vì `<Input>`/`<Select>` là component.
 */
function Field({ label, id, children }: { label: string; id: string; children: ReactNode }) {
  return (
    <div className="grid gap-1 text-xs font-medium">
      <label htmlFor={id}>{label}</label>
      {children}
    </div>
  );
}

/**
 * Tab ⑤ **Danh mục & FX & Kỳ**: ba khối cấu hình sổ sách —
 * - Danh mục tài khoản: thêm/sửa (UPSERT), bật/tắt nhận bút toán (không có xoá);
 * - Tỷ giá: tra một ngày (server tự hoán ngày gần nhất) và ghi tỷ giá ×10⁴;
 * - Kỳ kế toán: danh sách + chốt kỳ bằng **StepUpDialog** (admin + mật khẩu,
 *   D38.3 — chốt kỳ là hành động của người, không phải agent).
 */
export function CatalogPanel() {
  return (
    <div className="grid min-h-0 flex-1 gap-3 lg:grid-cols-2">
      <AccountsPanel />
      <div className="grid min-h-0 gap-3">
        <FxPanel />
        <PeriodsPanel />
      </div>
    </div>
  );
}

/** Danh mục tài khoản: bảng + form UPSERT. */
function AccountsPanel() {
  const { t } = useI18n();
  const accounts = useFinanceAccounts();
  const upsert = useUpsertFinanceAccount();
  const setActive = useSetFinanceAccountActive();
  const [formOpen, setFormOpen] = useState(false);

  const upsertError = financeErrorMessage(upsert.error);
  const activeError = financeErrorMessage(setActive.error);

  return (
    <Panel className="flex max-h-[calc(100svh_-_16rem)] flex-col">
      <div className="flex shrink-0 items-center gap-2">
        <h2 className="text-sm font-semibold">{t("finance.catalog.accountsTitle")}</h2>
        <span className="hub-num text-xs text-ink-muted">{accounts.data?.accounts.length ?? 0}</span>
        <Button
          type="button"
          size="sm"
          variant="outline"
          className="ml-auto"
          onClick={() => setFormOpen((open) => !open)}
        >
          {t("finance.catalog.accountNew")}
        </Button>
      </div>
      {upsertError !== null || activeError !== null ? (
        <p className="mt-2 shrink-0 text-xs font-medium text-destructive" role="alert">
          {upsertError ?? activeError}
        </p>
      ) : null}
      {formOpen ? (
        <AccountForm
          pending={upsert.isPending}
          onSubmit={(request) =>
            upsert.mutate(request, {
              onSuccess: () => {
                setFormOpen(false);
                upsert.reset();
              },
            })
          }
          onCancel={() => {
            setFormOpen(false);
            upsert.reset();
          }}
        />
      ) : null}
      <div className="mt-3 min-h-0 flex-1 overflow-y-auto pr-1">
        {accounts.isPending ? (
          <LoadingState label={t("common.loading")} />
        ) : accounts.isError ? (
          <ErrorState onRetry={() => void accounts.refetch()} />
        ) : accounts.data.accounts.length === 0 ? (
          <EmptyState
            title={t("finance.catalog.accountsEmptyTitle")}
            description={t("finance.catalog.accountsEmptyDesc")}
          />
        ) : (
          <table className="w-full text-sm">
            <thead>
              <tr className="border-b border-border text-left text-xs font-semibold text-muted-foreground">
                <th className="py-1 pr-2">{t("finance.catalog.colCode")}</th>
                <th className="py-1 pr-2">{t("finance.catalog.colName")}</th>
                <th className="py-1 pr-2">{t("finance.catalog.colKind")}</th>
                <th className="py-1 text-right">{t("finance.catalog.colActive")}</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-border">
              {accounts.data.accounts.map((account) => (
                <tr key={account.code}>
                  <td className="py-1 pr-2 font-mono text-xs">{account.code}</td>
                  <td className="py-1 pr-2">{account.name}</td>
                  <td className="py-1 pr-2 text-xs text-ink-muted">
                    {isAccountKind(account.kind) ? t(`finance.catalog.kind.${account.kind}`) : account.kind}
                  </td>
                  <td className="py-1 text-right">
                    <span className="inline-flex items-center gap-2">
                      {account.active ? (
                        <Badge tone="working">
                          <span aria-hidden className="size-2 rounded-full bg-live" />
                          {t("finance.catalog.active")}
                        </Badge>
                      ) : (
                        <Badge tone="idle">{t("finance.catalog.inactive")}</Badge>
                      )}
                      <Button
                        type="button"
                        size="sm"
                        variant="ghost"
                        disabled={setActive.isPending}
                        onClick={() => setActive.mutate({ code: account.code, active: !account.active })}
                      >
                        {account.active ? t("finance.catalog.deactivate") : t("finance.catalog.activate")}
                      </Button>
                    </span>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </div>
    </Panel>
  );
}

/** Form thêm/sửa tài khoản (UPSERT theo mã). */
function AccountForm({
  pending,
  onSubmit,
  onCancel,
}: {
  pending: boolean;
  onSubmit: (request: FinanceAccountUpsertRequest) => void;
  onCancel: () => void;
}) {
  const { t } = useI18n();
  const [code, setCode] = useState("");
  const [name, setName] = useState("");
  const [kind, setKind] = useState<string>("asset");
  const [parentCode, setParentCode] = useState("");
  const [ifrsMap, setIfrsMap] = useState("");

  const ids = {
    code: useId(),
    name: useId(),
    kind: useId(),
    parentCode: useId(),
    ifrsMap: useId(),
  };

  const valid = /^\d{2,6}$/.test(code.trim()) && name.trim() !== "";

  return (
    <div className="mt-3 shrink-0 rounded-xl border border-border p-3">
      <div className="grid gap-2 sm:grid-cols-5">
        <Field label={t("finance.catalog.colCode")} id={ids.code}>
          <Input
            id={ids.code}
            value={code}
            onChange={(e) => setCode(e.target.value)}
            inputMode="numeric"
            maxLength={6}
            placeholder="111"
          />
        </Field>
        <Field label={t("finance.catalog.colName")} id={ids.name}>
          <Input id={ids.name} value={name} onChange={(e) => setName(e.target.value)} maxLength={200} />
        </Field>
        <Field label={t("finance.catalog.colKind")} id={ids.kind}>
          <Select value={kind} onValueChange={setKind}>
            <SelectTrigger id={ids.kind} size="sm" aria-label={t("finance.catalog.colKind")}>
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {ACCOUNT_KINDS.map((value) => (
                <SelectItem key={value} value={value}>
                  {t(`finance.catalog.kind.${value}`)}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        </Field>
        <Field label={t("finance.catalog.parentCode")} id={ids.parentCode}>
          <Input
            id={ids.parentCode}
            value={parentCode}
            onChange={(e) => setParentCode(e.target.value)}
            inputMode="numeric"
            maxLength={6}
          />
        </Field>
        <Field label={t("finance.catalog.ifrsMap")} id={ids.ifrsMap}>
          <Input
            id={ids.ifrsMap}
            value={ifrsMap}
            onChange={(e) => setIfrsMap(e.target.value)}
            maxLength={20}
          />
        </Field>
      </div>
      <div className="mt-2 flex items-center gap-2">
        <Button type="button" variant="ghost" size="sm" onClick={onCancel} disabled={pending}>
          {t("common.cancel")}
        </Button>
        <Button
          type="button"
          size="sm"
          className="ml-auto"
          disabled={pending || !valid}
          onClick={() =>
            onSubmit({
              code: code.trim(),
              name: name.trim(),
              kind,
              parent_code: parentCode.trim(),
              ifrs_map: ifrsMap.trim(),
            })
          }
        >
          {t("finance.catalog.accountSubmit")}
        </Button>
      </div>
    </div>
  );
}

/** Tỷ giá: tra một ngày + ghi tỷ giá mới (×10⁴, số nguyên — không float). */
function FxPanel() {
  const { t } = useI18n();
  const today = todayIso();
  const [currency, setCurrency] = useState("USD");
  const [rateDate, setRateDate] = useState(today);
  const [rateInput, setRateInput] = useState("");
  // Tra/ghi là hành động bấm nút, không phải query tự chạy theo gõ phím.
  const [lookup, setLookup] = useState<{ currency: string; date: string } | null>(null);
  const rate = useFinanceFxRate(lookup?.currency ?? "USD", lookup?.date ?? "", lookup !== null);
  const putRate = usePutFinanceFxRate();

  const ids = {
    currency: useId(),
    date: useId(),
    rate: useId(),
  };

  const parsedRate = parseRateScaled(rateInput);
  const putError = financeErrorMessage(putRate.error);

  return (
    <Panel className="shrink-0">
      <div className="flex items-center gap-2">
        <h2 className="text-sm font-semibold">{t("finance.catalog.fxTitle")}</h2>
      </div>
      <div className="mt-2 grid gap-2 sm:grid-cols-4">
        <Field label={t("finance.catalog.fxCurrency")} id={ids.currency}>
          <Select value={currency} onValueChange={setCurrency}>
            <SelectTrigger id={ids.currency} size="sm" aria-label={t("finance.catalog.fxCurrency")}>
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="USD">USD</SelectItem>
            </SelectContent>
          </Select>
        </Field>
        <Field label={t("finance.catalog.fxDate")} id={ids.date}>
          <Input id={ids.date} type="date" value={rateDate} onChange={(e) => setRateDate(e.target.value)} />
        </Field>
        <Field label={t("finance.catalog.fxRate")} id={ids.rate}>
          <Input
            id={ids.rate}
            inputMode="decimal"
            value={rateInput}
            onChange={(e) => setRateInput(e.target.value)}
            placeholder={t("finance.catalog.fxRatePlaceholder")}
          />
        </Field>
        <div className="flex items-end gap-2">
          <Button
            type="button"
            size="sm"
            variant="outline"
            onClick={() => setLookup({ currency, date: rateDate })}
          >
            {t("finance.catalog.fxLookup")}
          </Button>
          <Button
            type="button"
            size="sm"
            disabled={putRate.isPending || parsedRate === null || parsedRate <= 0}
            onClick={() =>
              putRate.mutate(
                { currency, rate_date: rateDate, rate_scaled: parsedRate ?? 0 },
                { onSuccess: () => setRateInput("") },
              )
            }
          >
            {t("finance.catalog.fxSave")}
          </Button>
        </div>
      </div>
      <div className="mt-2 flex flex-wrap items-center gap-3">
        {lookup !== null ? (
          rate.isPending ? (
            <p className="text-xs text-ink-muted" role="status">
              {t("common.loading")}
            </p>
          ) : rate.isError ? (
            <ErrorState onRetry={() => void rate.refetch()} />
          ) : rate.data.rate ? (
            <p className="text-xs text-ink-muted" role="status">
              {t("finance.catalog.fxFound", {
                rate: formatRateScaled(rate.data.rate.rate_scaled),
                date: rate.data.rate.rate_date,
              })}
            </p>
          ) : (
            <p className="text-xs font-medium text-need" role="status">
              {t("finance.catalog.fxNotFound", { currency: lookup.currency, date: lookup.date })}
            </p>
          )
        ) : null}
        {putError !== null ? (
          <p className="text-xs font-medium text-destructive" role="alert">
            {putError}
          </p>
        ) : null}
        <p className="text-xs text-ink-muted">{t("finance.catalog.fxRateHint")}</p>
      </div>
    </Panel>
  );
}

/** Kỳ kế toán: danh sách + chốt kỳ bằng StepUpDialog. */
function PeriodsPanel() {
  const { t } = useI18n();
  const periods = useFinancePeriods();
  const close = useCloseFinancePeriod();
  // Kỳ đang chờ step-up; mật khẩu chỉ sống trong hộp thoại.
  const [closing, setClosing] = useState<string | null>(null);
  const [result, setResult] = useState<string | null>(null);

  const closeError = financeErrorMessage(close.error);

  return (
    <Panel className="flex min-h-0 flex-1 flex-col">
      <div className="flex shrink-0 items-center gap-2">
        <h2 className="text-sm font-semibold">{t("finance.catalog.periodsTitle")}</h2>
        <span className="hub-num text-xs text-ink-muted">{periods.data?.periods.length ?? 0}</span>
      </div>
      {closeError !== null ? (
        <p className="mt-2 shrink-0 text-xs font-medium text-destructive" role="alert">
          {closeError}
        </p>
      ) : null}
      {result !== null ? (
        <p className="mt-2 shrink-0 text-xs font-medium text-ink" role="status">
          {result}
        </p>
      ) : null}
      <div className="mt-3 min-h-0 flex-1 overflow-y-auto pr-1">
        {periods.isPending ? (
          <LoadingState label={t("common.loading")} />
        ) : periods.isError ? (
          <ErrorState onRetry={() => void periods.refetch()} />
        ) : periods.data.periods.length === 0 ? (
          <EmptyState
            title={t("finance.catalog.periodsEmptyTitle")}
            description={t("finance.catalog.periodsEmptyDesc")}
          />
        ) : (
          <table className="w-full text-sm">
            <thead>
              <tr className="border-b border-border text-left text-xs font-semibold text-muted-foreground">
                <th className="py-1 pr-2">{t("finance.catalog.colPeriod")}</th>
                <th className="py-1 pr-2">{t("finance.catalog.colStatus")}</th>
                <th className="py-1 text-right">{t("finance.catalog.colAction")}</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-border">
              {periods.data.periods.map((period) => (
                <tr key={period.period}>
                  <td className="hub-num py-1 pr-2">{period.period}</td>
                  <td className="py-1 pr-2">
                    {period.status === "closed" ? (
                      <Badge tone="idle">{t("finance.catalog.periodClosed")}</Badge>
                    ) : (
                      <Badge tone="working">
                        <span aria-hidden className="size-2 rounded-full bg-live" />
                        {t("finance.catalog.periodOpen")}
                      </Badge>
                    )}
                  </td>
                  <td className="py-1 text-right">
                    {period.status === "open" ? (
                      <Button
                        type="button"
                        size="sm"
                        variant="outline"
                        disabled={close.isPending}
                        onClick={() => {
                          setResult(null);
                          setClosing(period.period);
                        }}
                      >
                        {t("finance.catalog.closePeriod")}
                      </Button>
                    ) : null}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </div>
      <StepUpDialog
        open={closing !== null}
        title={closing === null ? "" : t("finance.catalog.closeTitle", { period: closing })}
        description={t("finance.catalog.closeDesc")}
        confirmLabel={t("finance.catalog.closePeriod")}
        pending={close.isPending}
        onConfirm={(password) => {
          if (closing === null) return;
          close.mutate(
            { period: closing, password },
            {
              onSuccess: (response) => {
                setResult(
                  response.closed
                    ? t("finance.catalog.closedOk", { period: closing })
                    : t("finance.catalog.closedNothing"),
                );
                setClosing(null);
              },
            },
          );
        }}
        onCancel={() => setClosing(null)}
      />
    </Panel>
  );
}
