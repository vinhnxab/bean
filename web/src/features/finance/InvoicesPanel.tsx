import { type ReactNode, useId, useState } from "react";

import type { FinanceInvoiceCreateRequest } from "@/api/generated/FinanceInvoiceCreateRequest";
import type { FinanceInvoiceDto } from "@/api/generated/FinanceInvoiceDto";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { EmptyState, ErrorState, LoadingState, Panel } from "@/components/ui/Page";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { useI18n } from "@/i18n";
import { formatMoney, parseMoney, vatMinor } from "./money";
import {
  financeErrorMessage,
  useCreateFinanceInvoice,
  useFinanceInvoices,
  useSetInvoiceStatus,
} from "./queries";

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
 * Tab ③ **Hóa đơn**: sổ hóa đơn mua/bán (chứng từ lưu sổ, Bean không phát hành
 * hóa đơn điện tử — D38.8) + form nhập mới + đổi trạng thái thanh toán.
 *
 * Số tiền nhập dạng chuỗi rồi parse qua `parseMoney`; tổng kiểm `net + vat`
 * **trước khi gửi** — server cũng kiểm và từ chối, nhưng báo trước cho người
 * dùng rõ hơn là đọc lỗi API.
 */
export function InvoicesPanel() {
  const { t } = useI18n();
  const invoices = useFinanceInvoices();
  const create = useCreateFinanceInvoice();
  const setStatus = useSetInvoiceStatus();
  const [formOpen, setFormOpen] = useState(false);

  const statusError = financeErrorMessage(setStatus.error);

  return (
    <Panel className="flex max-h-[calc(100svh_-_16rem)] flex-col">
      <div className="flex shrink-0 flex-wrap items-center gap-2">
        <h2 className="text-sm font-semibold">{t("finance.invoices.title")}</h2>
        <span className="hub-num text-xs text-ink-muted">{invoices.data?.invoices.length ?? 0}</span>
        <Button
          type="button"
          size="sm"
          variant="outline"
          className="ml-auto"
          onClick={() => setFormOpen((open) => !open)}
        >
          {t("finance.invoices.newButton")}
        </Button>
      </div>
      {statusError !== null ? (
        <p className="mt-2 shrink-0 text-xs font-medium text-destructive" role="alert">
          {statusError}
        </p>
      ) : null}
      {formOpen ? (
        <InvoiceForm
          pending={create.isPending}
          error={financeErrorMessage(create.error)}
          onSubmit={(request) =>
            create.mutate(request, {
              onSuccess: () => {
                setFormOpen(false);
                create.reset();
              },
            })
          }
          onCancel={() => {
            setFormOpen(false);
            create.reset();
          }}
        />
      ) : null}
      <div className="mt-3 min-h-0 flex-1 overflow-y-auto pr-1">
        {invoices.isPending ? (
          <LoadingState label={t("common.loading")} />
        ) : invoices.isError ? (
          <ErrorState onRetry={() => void invoices.refetch()} />
        ) : invoices.data.invoices.length === 0 ? (
          <EmptyState
            title={t("finance.invoices.emptyTitle")}
            description={t("finance.invoices.emptyDesc")}
          />
        ) : (
          <div className="grid gap-2">
            {invoices.data.invoices.map((invoice) => (
              <InvoiceRow
                key={invoice.id}
                invoice={invoice}
                pending={setStatus.isPending}
                onSetStatus={(status) => setStatus.mutate({ id: invoice.id, status })}
              />
            ))}
          </div>
        )}
      </div>
    </Panel>
  );
}

/** Một hàng hóa đơn: thông tin chứng từ + nút đổi trạng thái (trừ void đã void). */
function InvoiceRow({
  invoice,
  pending,
  onSetStatus,
}: {
  invoice: FinanceInvoiceDto;
  pending: boolean;
  onSetStatus: (status: "unpaid" | "paid" | "void") => void;
}) {
  const { t } = useI18n();
  const isVoid = invoice.status === "void";
  return (
    <article className={`rounded-xl border p-3 ${isVoid ? "border-border opacity-70" : "border-border"}`}>
      <header className="flex flex-wrap items-center gap-2">
        <span className="hub-num text-sm font-semibold">
          {invoice.symbol}/{invoice.number}
        </span>
        <Badge tone="idle">
          {invoice.kind === "sell" ? t("finance.invoices.kind.sell") : t("finance.invoices.kind.buy")}
        </Badge>
        <StatusBadge status={invoice.status} />
        <span className="text-sm font-medium">{invoice.partner_name}</span>
        <span className="ml-auto flex items-center gap-2">
          <span className="hub-num text-sm font-semibold">
            {formatMoney(invoice.currency, invoice.total_minor)}
            <span className="ml-1 text-xs font-normal text-ink-muted">{invoice.currency}</span>
          </span>
          {invoice.status === "unpaid" ? (
            <Button
              type="button"
              size="sm"
              variant="outline"
              disabled={pending}
              onClick={() => onSetStatus("paid")}
            >
              {t("finance.invoices.markPaid")}
            </Button>
          ) : null}
          {!isVoid ? (
            <Button
              type="button"
              size="sm"
              variant="ghost"
              disabled={pending}
              onClick={() => onSetStatus("void")}
            >
              {t("finance.invoices.void")}
            </Button>
          ) : null}
        </span>
      </header>
      <p className="mt-1 text-xs text-ink-muted">
        {t("finance.invoices.issueDate")}: {invoice.issue_date} · MST {invoice.partner_tax_id}
        {invoice.due_date !== "" ? ` · ${t("finance.invoices.dueDate")}: ${invoice.due_date}` : ""}
        {invoice.description !== "" ? ` · ${invoice.description}` : ""}
      </p>
    </article>
  );
}

/** Nhãn trạng thái thanh toán — hình khối + chữ, không chỉ dựa vào màu. */
function StatusBadge({ status }: { status: string }) {
  const { t } = useI18n();
  if (status === "paid") {
    return (
      <Badge tone="working">
        <span aria-hidden className="size-2 rounded-full bg-live" />
        {t("finance.invoices.status.paid")}
      </Badge>
    );
  }
  if (status === "void") {
    return <Badge tone="danger">{t("finance.invoices.status.void")}</Badge>;
  }
  return <Badge tone="awaiting">{t("finance.invoices.status.unpaid")}</Badge>;
}

/** Form nhập hóa đơn mới: chứng từ + tiền + thuế, kiểm tổng trước khi gửi. */
function InvoiceForm({
  pending,
  error,
  onSubmit,
  onCancel,
}: {
  pending: boolean;
  error: string | null;
  onSubmit: (request: FinanceInvoiceCreateRequest) => void;
  onCancel: () => void;
}) {
  const { t } = useI18n();
  const [kind, setKind] = useState("buy");
  const [symbol, setSymbol] = useState("");
  const [number, setNumber] = useState("");
  const [partnerTaxId, setPartnerTaxId] = useState("");
  const [partnerName, setPartnerName] = useState("");
  const [issueDate, setIssueDate] = useState("");
  const [dueDate, setDueDate] = useState("");
  const [currency, setCurrency] = useState("VND");
  const [netInput, setNetInput] = useState("");
  const [vatRatePct, setVatRatePct] = useState("8");
  const [totalInput, setTotalInput] = useState("");
  const [description, setDescription] = useState("");

  const ids = {
    kind: useId(),
    symbol: useId(),
    number: useId(),
    partnerTaxId: useId(),
    partnerName: useId(),
    issueDate: useId(),
    dueDate: useId(),
    currency: useId(),
    net: useId(),
    vatRate: useId(),
    total: useId(),
    description: useId(),
  };

  const net = parseMoney(netInput, currency);
  const total = parseMoney(totalInput, currency);
  const vatRate = Number.parseInt(vatRatePct, 10);
  // VAT server tự tính (D38.4) — preview để người dùng đối chiếu số đã in trên hóa đơn.
  const vatPreview = net !== null && Number.isFinite(vatRate) ? vatMinor(net, vatRate) : null;
  const totalValid = net !== null && total !== null && total === net + (vatPreview ?? 0);
  const formValid =
    kind !== "" &&
    symbol.trim() !== "" &&
    number.trim() !== "" &&
    /^\d{10}(\d{3})?$/.test(partnerTaxId.trim()) &&
    partnerName.trim() !== "" &&
    /^\d{4}-\d{2}-\d{2}$/.test(issueDate) &&
    net !== null &&
    totalValid;

  const submit = () => {
    if (pending || !formValid || net === null || total === null) return;
    onSubmit({
      kind,
      symbol: symbol.trim(),
      number: number.trim(),
      partner_tax_id: partnerTaxId.trim(),
      partner_name: partnerName.trim(),
      issue_date: issueDate,
      currency,
      net_minor: net,
      vat_rate_pct: vatRate,
      total_minor: total,
      due_date: dueDate.trim(),
      description: description.trim(),
    });
  };

  return (
    <div className="mt-3 shrink-0 rounded-xl border border-border p-3">
      <div className="grid gap-2 sm:grid-cols-4">
        <Field label={t("finance.invoices.kindLabel")} id={ids.kind}>
          <Select value={kind} onValueChange={setKind}>
            <SelectTrigger id={ids.kind} size="sm" aria-label={t("finance.invoices.kindLabel")}>
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="buy">{t("finance.invoices.kind.buy")}</SelectItem>
              <SelectItem value="sell">{t("finance.invoices.kind.sell")}</SelectItem>
            </SelectContent>
          </Select>
        </Field>
        <Field label={t("finance.invoices.symbol")} id={ids.symbol}>
          <Input id={ids.symbol} value={symbol} onChange={(e) => setSymbol(e.target.value)} maxLength={20} />
        </Field>
        <Field label={t("finance.invoices.number")} id={ids.number}>
          <Input id={ids.number} value={number} onChange={(e) => setNumber(e.target.value)} maxLength={20} />
        </Field>
        <Field label={t("finance.invoices.issueDate")} id={ids.issueDate}>
          <Input
            id={ids.issueDate}
            type="date"
            value={issueDate}
            onChange={(e) => setIssueDate(e.target.value)}
          />
        </Field>
        <Field label={t("finance.invoices.partnerTaxId")} id={ids.partnerTaxId}>
          <Input
            id={ids.partnerTaxId}
            value={partnerTaxId}
            onChange={(e) => setPartnerTaxId(e.target.value)}
            inputMode="numeric"
            maxLength={13}
          />
        </Field>
        <Field label={t("finance.invoices.partnerName")} id={ids.partnerName}>
          <Input
            id={ids.partnerName}
            value={partnerName}
            onChange={(e) => setPartnerName(e.target.value)}
            maxLength={200}
          />
        </Field>
        <Field label={t("finance.invoices.dueDate")} id={ids.dueDate}>
          <Input id={ids.dueDate} type="date" value={dueDate} onChange={(e) => setDueDate(e.target.value)} />
        </Field>
        <Field label={t("finance.invoices.description")} id={ids.description}>
          <Input
            id={ids.description}
            value={description}
            onChange={(e) => setDescription(e.target.value)}
            maxLength={500}
          />
        </Field>
      </div>
      <div className="mt-2 grid gap-2 sm:grid-cols-5">
        <Field label={t("finance.invoices.currency")} id={ids.currency}>
          <Select value={currency} onValueChange={setCurrency}>
            <SelectTrigger id={ids.currency} size="sm" aria-label={t("finance.invoices.currency")}>
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="VND">VND</SelectItem>
              <SelectItem value="USD">USD</SelectItem>
            </SelectContent>
          </Select>
        </Field>
        <Field label={t("finance.invoices.net")} id={ids.net}>
          <Input
            id={ids.net}
            inputMode="decimal"
            value={netInput}
            onChange={(e) => setNetInput(e.target.value)}
          />
        </Field>
        <Field label={t("finance.invoices.vatRate")} id={ids.vatRate}>
          <Select value={vatRatePct} onValueChange={setVatRatePct}>
            <SelectTrigger id={ids.vatRate} size="sm" aria-label={t("finance.invoices.vatRate")}>
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {["0", "5", "8", "10"].map((rate) => (
                <SelectItem key={rate} value={rate}>
                  {rate}%
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        </Field>
        <Field label={t("finance.invoices.total")} id={ids.total}>
          <Input
            id={ids.total}
            inputMode="decimal"
            value={totalInput}
            onChange={(e) => setTotalInput(e.target.value)}
          />
        </Field>
      </div>
      <div className="mt-2 flex flex-wrap items-center gap-3">
        {vatPreview !== null ? (
          <p className="text-xs text-ink-muted" role="status">
            {t("finance.invoices.vatPreview", {
              vat: formatMoney(currency, vatPreview),
              total: formatMoney(currency, net !== null ? net + vatPreview : 0),
            })}
          </p>
        ) : null}
        {totalInput.trim() !== "" && !totalValid ? (
          <p className="text-xs font-medium text-alert" role="alert">
            {t("finance.invoices.totalMismatch")}
          </p>
        ) : null}
        {error !== null ? (
          <p className="text-xs font-medium text-destructive" role="alert">
            {error}
          </p>
        ) : null}
        <div className="ml-auto flex items-center gap-2">
          <Button type="button" variant="ghost" size="sm" onClick={onCancel} disabled={pending}>
            {t("common.cancel")}
          </Button>
          <Button type="button" size="sm" onClick={submit} disabled={pending || !formValid}>
            {t("finance.invoices.submit")}
          </Button>
        </div>
      </div>
    </div>
  );
}
