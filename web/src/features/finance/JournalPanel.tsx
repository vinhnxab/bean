import { type ReactNode, useId, useMemo, useRef, useState } from "react";

import type { FinanceEntryDraftRequest } from "@/api/generated/FinanceEntryDraftRequest";
import type { FinanceEntryLineRequest } from "@/api/generated/FinanceEntryLineRequest";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { EmptyState, ErrorState, LoadingState, Panel } from "@/components/ui/Page";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { useI18n } from "@/i18n";
import { JournalEntryCard } from "./JournalEntryCard";
import { amountBaseMinor, parseMoney } from "./money";
import {
  FINANCE_ENTRY_STATUSES,
  type FinanceEntryStatusFilter,
  financeErrorMessage,
  useCreateFinanceEntry,
  useFinanceAccounts,
  useFinanceEntries,
} from "./queries";

/**
 * Ô nhập có nhãn: `<label htmlFor>` + control bên cạnh (không lồng nhau) — bám
 * quy ước a11y của repo (TasksPage, ChannelsPanel) và qua được
 * `lint/a11y/noLabelWithoutControl` vì `<Input>`/`<Select>` là component.
 */
function Field({ label, id, children }: { label: string; id: string; children: ReactNode }) {
  return (
    <div className="grid gap-1 text-xs font-medium">
      <label htmlFor={id}>{label}</label>
      {children}
    </div>
  );
}

/** Một dòng đang soạn trên form tạo bút toán nháp: số tiền giữ dạng **chuỗi**
 * người dùng gõ, chỉ parse lúc submit/preview — không mất phép tính float. */
type DraftLine = {
  /** Id ổn định sinh lúc thêm dòng — dùng làm key, không dùng index mảng. */
  key: string;
  accountCode: string;
  currency: string;
  side: string;
  amountInput: string;
};

/** Bút toán mới luôn có 2 dòng rỗng — người dùng xoá/thêm tùy sổ. */
function emptyLine(key: string): DraftLine {
  return { key, accountCode: "", currency: "VND", side: "debit", amountInput: "" };
}

/** Ngày hôm nay dạng YYYY-MM-DD (múi giờ trình duyệt) — mặc định của form. */
function todayIso(): string {
  const now = new Date();
  const month = String(now.getMonth() + 1).padStart(2, "0");
  const day = String(now.getDate()).padStart(2, "0");
  return `${now.getFullYear()}-${month}-${day}`;
}

/**
 * Tab ② **Sổ nhật ký**: toàn bộ bút toán draft + posted với bộ lọc trạng thái,
 * kèm form tạo bút toán nháp (agent tạo qua tool, người dùng bổ sung qua UI).
 *
 * Form có **preview cân đối quy VND**: server từ chối nháp lệch Nợ/Có (D38.4),
 * nên UI nói trước thay vì để backend trả lỗi. Tỷ giá ngoại tệ lấy theo ngày
 * chứng từ — chưa ghi tỷ giá thì preview cảnh báo, vẫn cho submit để backend chặn.
 */
export function JournalPanel() {
  const { t } = useI18n();
  const [status, setStatus] = useState<FinanceEntryStatusFilter>("all");
  const [formOpen, setFormOpen] = useState(false);
  const entries = useFinanceEntries(status);
  const create = useCreateFinanceEntry();

  return (
    <Panel className="flex max-h-[calc(100svh_-_16rem)] flex-col">
      <div className="flex shrink-0 flex-wrap items-center gap-2">
        <h2 className="text-sm font-semibold">{t("finance.journal.title")}</h2>
        <span className="hub-num text-xs text-ink-muted">{entries.data?.entries.length ?? 0}</span>
        <div className="ml-auto flex items-center gap-2">
          {/* Lọc trạng thái: nhóm nút như tab con — trạng thái sổ chỉ có 3 giá trị. */}
          <div className="flex overflow-hidden rounded-lg border border-border">
            {FINANCE_ENTRY_STATUSES.map((value) => (
              <button
                key={value}
                type="button"
                onClick={() => setStatus(value)}
                aria-pressed={status === value}
                className={`px-2.5 py-1 text-xs font-medium transition-colors ${
                  status === value ? "bg-accent text-accent-foreground" : "hover:bg-accent/50"
                }`}
              >
                {t(`finance.journal.filter.${value}`)}
              </button>
            ))}
          </div>
          <Button type="button" size="sm" variant="outline" onClick={() => setFormOpen((open) => !open)}>
            {t("finance.journal.newButton")}
          </Button>
        </div>
      </div>
      {formOpen ? (
        <DraftEntryForm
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
        {entries.isPending ? (
          <LoadingState label={t("common.loading")} />
        ) : entries.isError ? (
          <ErrorState onRetry={() => void entries.refetch()} />
        ) : entries.data.entries.length === 0 ? (
          <EmptyState title={t("finance.journal.emptyTitle")} description={t("finance.journal.emptyDesc")} />
        ) : (
          <div className="grid gap-3">
            {entries.data.entries.map((entry) => (
              <JournalEntryCard key={entry.id} entry={entry} />
            ))}
          </div>
        )}
      </div>
    </Panel>
  );
}

/** Form tạo bút toán nháp: header (ngày, diễn giải) + bảng dòng Nợ/Có. */
function DraftEntryForm({
  pending,
  error,
  onSubmit,
  onCancel,
}: {
  pending: boolean;
  error: string | null;
  onSubmit: (request: FinanceEntryDraftRequest) => void;
  onCancel: () => void;
}) {
  const { t } = useI18n();
  const [entryDate, setEntryDate] = useState(todayIso());
  const [description, setDescription] = useState("");
  // Bộ đếm cho key ổn định của dòng: thêm/xoá dòng không làm React nhầm dòng.
  const lineKeyRef = useRef(3);
  const [lines, setLines] = useState<DraftLine[]>(() => [emptyLine("1"), emptyLine("2")]);
  const accounts = useFinanceAccounts();
  const dateId = useId();
  const descId = useId();

  const activeAccounts = useMemo(
    () => (accounts.data?.accounts ?? []).filter((account) => account.active),
    [accounts.data],
  );

  // Preview cân đối: mọi dòng quy về VND minor bằng BigInt (money.ts) — server
  // vẫn là nguồn sự thật, đây chỉ để người dùng thấy lệch trước khi gửi.
  const totals = useMemo(() => {
    let debit = 0;
    let credit = 0;
    let missingFx = false;
    for (const line of lines) {
      if (line.accountCode === "" || line.amountInput.trim() === "") continue;
      const amount = parseMoney(line.amountInput, line.currency);
      if (amount === null) continue;
      if (line.currency === "VND") {
        const base = amountBaseMinor(amount, 10_000);
        if (line.side === "debit") debit += base;
        else credit += base;
      } else {
        missingFx = true;
      }
    }
    return { debit, credit, missingFx };
  }, [lines]);
  const balanced = totals.debit === totals.credit;
  const hasAmount = lines.some((line) => line.amountInput.trim() !== "");

  const setLine = (key: string, patch: Partial<DraftLine>) => {
    setLines((current) => current.map((line) => (line.key === key ? { ...line, ...patch } : line)));
  };

  const submit = () => {
    if (pending || description.trim() === "" || !balanced) return;
    const requestLines: FinanceEntryLineRequest[] = [];
    for (const line of lines) {
      if (line.accountCode === "") continue;
      const amount = parseMoney(line.amountInput, line.currency);
      if (amount === null || amount === 0) continue;
      requestLines.push({
        account_code: line.accountCode,
        currency: line.currency,
        amount_minor: amount,
        side: line.side,
      });
    }
    if (requestLines.length < 2) return;
    onSubmit({ entry_date: entryDate, description: description.trim(), lines: requestLines });
  };

  return (
    <div className="mt-3 shrink-0 rounded-xl border border-border p-3">
      <div className="grid gap-2 sm:grid-cols-[10rem_1fr]">
        <Field label={t("finance.journal.entryDate")} id={dateId}>
          <Input id={dateId} type="date" value={entryDate} onChange={(e) => setEntryDate(e.target.value)} />
        </Field>
        <Field label={t("finance.journal.description")} id={descId}>
          <Input
            id={descId}
            value={description}
            onChange={(e) => setDescription(e.target.value)}
            placeholder={t("finance.journal.descriptionPlaceholder")}
            maxLength={500}
          />
        </Field>
      </div>
      <div className="mt-2 grid gap-2">
        {lines.map((line) => (
          <div key={line.key} className="grid gap-2 sm:grid-cols-[9rem_6rem_7rem_1fr_auto]">
            <Select
              value={line.accountCode}
              onValueChange={(value) => setLine(line.key, { accountCode: value })}
            >
              <SelectTrigger size="sm" aria-label={t("finance.journal.lineAccount")}>
                <SelectValue placeholder={t("finance.journal.lineAccount")} />
              </SelectTrigger>
              <SelectContent>
                {activeAccounts.map((account) => (
                  <SelectItem key={account.code} value={account.code}>
                    {account.code} · {account.name}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
            <Select value={line.currency} onValueChange={(value) => setLine(line.key, { currency: value })}>
              <SelectTrigger size="sm" aria-label={t("finance.journal.lineCurrency")}>
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value="VND">VND</SelectItem>
                <SelectItem value="USD">USD</SelectItem>
              </SelectContent>
            </Select>
            <Select value={line.side} onValueChange={(value) => setLine(line.key, { side: value })}>
              <SelectTrigger size="sm" aria-label={t("finance.journal.lineSide")}>
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value="debit">{t("finance.side.debit")}</SelectItem>
                <SelectItem value="credit">{t("finance.side.credit")}</SelectItem>
              </SelectContent>
            </Select>
            <Input
              inputMode="decimal"
              value={line.amountInput}
              onChange={(e) => setLine(line.key, { amountInput: e.target.value })}
              placeholder={t("finance.journal.lineAmount")}
              aria-label={t("finance.journal.lineAmount")}
            />
            <Button
              type="button"
              variant="outline"
              size="sm"
              disabled={lines.length <= 2}
              onClick={() => setLines((current) => current.filter((item) => item.key !== line.key))}
            >
              {t("finance.journal.removeLine")}
            </Button>
          </div>
        ))}
      </div>
      <div className="mt-2 flex flex-wrap items-center gap-3">
        <Button
          type="button"
          variant="outline"
          size="sm"
          onClick={() => {
            const key = `line-${lineKeyRef.current}`;
            lineKeyRef.current += 1;
            setLines((current) => [...current, emptyLine(key)]);
          }}
        >
          {t("finance.journal.addLine")}
        </Button>
        {/* Preview cân đối quy VND — số 0 báo "chưa có gì để cân", lệch thì đỏ. */}
        {hasAmount ? (
          <p className={`text-xs font-medium ${balanced ? "text-ink-muted" : "text-alert"}`} role="status">
            {t("finance.journal.debitBase")} {totals.debit.toLocaleString()} ·{" "}
            {t("finance.journal.creditBase")} {totals.credit.toLocaleString()}
            {balanced ? "" : ` — ${t("finance.journal.unbalanced")}`}
          </p>
        ) : null}
        {totals.missingFx ? (
          <p className="text-xs font-medium text-need" role="status">
            {t("finance.journal.noFx", { date: entryDate })}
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
          <Button type="button" size="sm" onClick={submit} disabled={pending || !balanced}>
            {t("finance.journal.submit")}
          </Button>
        </div>
      </div>
    </div>
  );
}
