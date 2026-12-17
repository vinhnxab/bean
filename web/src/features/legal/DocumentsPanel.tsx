import { type ReactNode, useId, useState } from "react";

import type { LegalDocumentCreateRequest } from "@/api/generated/LegalDocumentCreateRequest";
import type { LegalDocumentDto } from "@/api/generated/LegalDocumentDto";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { EmptyState, ErrorState, LoadingState, Panel } from "@/components/ui/Page";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { useI18n } from "@/i18n";
import { formatDay } from "@/lib/format";
import {
  LEGAL_DOCUMENT_KINDS,
  LEGAL_DOCUMENT_STATUSES,
  type LegalDocumentKind,
  type LegalDocumentStatus,
  legalErrorMessage,
  useApproveLegalDocument,
  useCreateLegalDocument,
  useLegalDocuments,
  useSetLegalDocumentStatus,
} from "./queries";
import { StepUpDialog } from "./StepUpDialog";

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

/** Ngày hôm nay dạng YYYY-MM-DD (múi giờ trình duyệt) — mặc định của form. */
function todayIso(): string {
  const now = new Date();
  const month = String(now.getMonth() + 1).padStart(2, "0");
  const day = String(now.getDate()).padStart(2, "0");
  return `${now.getFullYear()}-${month}-${day}`;
}

/**
 * Tab ① **Hồ sơ**: sổ hồ sơ pháp lý (hợp đồng, giấy phép, biên bản) với bộ lọc
 * loại/trạng thái, form tạo nháp và vòng đời — duyệt nháp bằng step-up mật khẩu,
 * đánh dấu hết hiệu lực/chấm dứt trên hồ sơ đang chạy.
 *
 * # Quy tắc vòng đời (D39.3/D39.4)
 *
 * - Hồ sơ mới luôn là **nháp**; `draft → active` chỉ qua nút **Duyệt** — hành động
 *   admin + step-up mật khẩu, sai mật khẩu chỉ hiện lỗi chung chung (không tiết
 *   lộ chi tiết cho kẻ dò mật khẩu).
 * - **KHÔNG có nút xoá bao giờ**: hồ sơ pháp lý là bằng chứng, kết vòng đời chỉ
 *   là đổi trạng thái `expired`/`terminated` trên hồ sơ đang hiệu lực.
 */
export function DocumentsPanel() {
  const { t } = useI18n();
  const [kindFilter, setKindFilter] = useState<LegalDocumentKind | "all">("all");
  const [statusFilter, setStatusFilter] = useState<LegalDocumentStatus | "all">("all");
  const [formOpen, setFormOpen] = useState(false);
  // Hồ sơ đang chờ step-up duyệt; mật khẩu chỉ sống trong dialog.
  const [approveTarget, setApproveTarget] = useState<number | null>(null);
  // Duyệt thất bại (sai mật khẩu/403/hồ sơ không còn nháp) — lỗi chung chung.
  const [approveFailed, setApproveFailed] = useState(false);

  const documents = useLegalDocuments(kindFilter, statusFilter);
  const create = useCreateLegalDocument();
  const approve = useApproveLegalDocument();
  const setStatus = useSetLegalDocumentStatus();

  const statusError =
    legalErrorMessage(setStatus.error) ?? (setStatus.isError ? t("legal.documents.statusError") : null);

  const confirmApprove = (password: string) => {
    if (approveTarget === null) return;
    approve.mutate(
      { id: approveTarget, password },
      {
        onSuccess: (result) => {
          if (result.updated) {
            setApproveTarget(null);
            setApproveFailed(false);
          } else {
            // `updated: false`: id không tồn tại hoặc đã rời trạng thái nháp.
            setApproveFailed(true);
          }
        },
        onError: () => setApproveFailed(true),
      },
    );
  };

  return (
    <Panel className="flex max-h-[calc(100svh_-_16rem)] flex-col">
      <div className="flex shrink-0 flex-wrap items-center gap-2">
        <h2 className="text-sm font-semibold">{t("legal.documents.title")}</h2>
        <span className="hub-num text-xs text-ink-muted">{documents.data?.documents.length ?? 0}</span>
        <div className="ml-auto flex flex-wrap items-center gap-2">
          <Select
            value={kindFilter}
            onValueChange={(value) => setKindFilter(value as LegalDocumentKind | "all")}
          >
            <SelectTrigger size="sm" aria-label={t("legal.documents.filterKind")} className="w-36">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="all">{t("legal.documents.filterAll")}</SelectItem>
              {LEGAL_DOCUMENT_KINDS.map((kind) => (
                <SelectItem key={kind} value={kind}>
                  {t(`legal.documents.kind.${kind}`)}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
          <Select
            value={statusFilter}
            onValueChange={(value) => setStatusFilter(value as LegalDocumentStatus | "all")}
          >
            <SelectTrigger size="sm" aria-label={t("legal.documents.filterStatus")} className="w-36">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="all">{t("legal.documents.filterAll")}</SelectItem>
              {LEGAL_DOCUMENT_STATUSES.map((status) => (
                <SelectItem key={status} value={status}>
                  {t(`legal.documents.status.${status}`)}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
          <Button type="button" size="sm" variant="outline" onClick={() => setFormOpen((open) => !open)}>
            {t("legal.documents.newButton")}
          </Button>
        </div>
      </div>
      {approveFailed ? (
        <p className="mt-2 shrink-0 text-xs font-medium text-destructive" role="alert">
          {t("legal.documents.approveError")}
        </p>
      ) : statusError !== null ? (
        <p className="mt-2 shrink-0 text-xs font-medium text-destructive" role="alert">
          {statusError}
        </p>
      ) : null}
      {formOpen ? (
        <DocumentForm
          pending={create.isPending}
          error={legalErrorMessage(create.error)}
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
        {documents.isPending ? (
          <LoadingState label={t("common.loading")} />
        ) : documents.isError ? (
          <ErrorState onRetry={() => void documents.refetch()} />
        ) : documents.data.documents.length === 0 ? (
          <EmptyState title={t("legal.documents.emptyTitle")} description={t("legal.documents.emptyDesc")} />
        ) : (
          <div className="grid gap-2">
            {documents.data.documents.map((document) => (
              <DocumentRow
                key={document.id}
                document={document}
                approvePending={approve.isPending}
                statusPending={setStatus.isPending}
                onApprove={() => {
                  setApproveFailed(false);
                  setApproveTarget(document.id);
                }}
                onSetStatus={(status) => setStatus.mutate({ id: document.id, status })}
              />
            ))}
          </div>
        )}
      </div>
      <StepUpDialog
        open={approveTarget !== null}
        title={t("legal.documents.approveTitle")}
        description={approveTarget === null ? "" : t("legal.documents.approveDesc", { id: approveTarget })}
        confirmLabel={t("legal.documents.approve")}
        pending={approve.isPending}
        onConfirm={confirmApprove}
        onCancel={() => {
          setApproveTarget(null);
          setApproveFailed(false);
        }}
      />
    </Panel>
  );
}

/**
 * Nhãn loại văn bản: `kind` từ server là chuỗi tự do, giá trị lạ hiển thị nhãn
 * "Khác" thay vì tra i18n hỏng.
 */
function KindLabel({ kind }: { kind: string }) {
  const { t } = useI18n();
  return LEGAL_DOCUMENT_KINDS.includes(kind as LegalDocumentKind)
    ? t(`legal.documents.kind.${kind as LegalDocumentKind}`)
    : t("legal.documents.kind.other");
}

/** Nhãn trạng thái vòng đời — hình khối + chữ, không chỉ dựa vào màu. */
function StatusBadge({ status }: { status: string }) {
  const { t } = useI18n();
  if (status === "active") {
    return (
      <Badge tone="working">
        <span aria-hidden className="size-2 rounded-full bg-live" />
        {t("legal.documents.status.active")}
      </Badge>
    );
  }
  if (status === "terminated") {
    return <Badge tone="danger">{t("legal.documents.status.terminated")}</Badge>;
  }
  if (status === "expired") {
    return <Badge tone="awaiting">{t("legal.documents.status.expired")}</Badge>;
  }
  return <Badge tone="idle">{t("legal.documents.status.draft")}</Badge>;
}

/** Một hàng hồ sơ: thông tin văn bản + nút vòng đời (không có nút xoá). */
function DocumentRow({
  document,
  approvePending,
  statusPending,
  onApprove,
  onSetStatus,
}: {
  document: LegalDocumentDto;
  approvePending: boolean;
  statusPending: boolean;
  onApprove: () => void;
  onSetStatus: (status: "expired" | "terminated") => void;
}) {
  const { t, lang } = useI18n();
  const isDraft = document.status === "draft";
  const isActive = document.status === "active";
  const showDay = (day: string) => (day === "" ? "—" : formatDay(day, lang));

  return (
    <article className={`rounded-xl border border-border p-3 ${isActive ? "" : "opacity-80"}`}>
      <header className="flex flex-wrap items-center gap-2">
        <span className="text-sm font-semibold">{document.title}</span>
        <Badge tone="idle">
          <KindLabel kind={document.kind} />
        </Badge>
        <StatusBadge status={document.status} />
        <span className="ml-auto flex items-center gap-2">
          {isDraft ? (
            <Button type="button" size="sm" disabled={approvePending} onClick={onApprove}>
              {t("legal.documents.approve")}
            </Button>
          ) : null}
          {isActive ? (
            <>
              <Button
                type="button"
                size="sm"
                variant="outline"
                disabled={statusPending}
                onClick={() => onSetStatus("expired")}
              >
                {t("legal.documents.markExpired")}
              </Button>
              <Button
                type="button"
                size="sm"
                variant="ghost"
                disabled={statusPending}
                onClick={() => onSetStatus("terminated")}
              >
                {t("legal.documents.markTerminated")}
              </Button>
            </>
          ) : null}
        </span>
      </header>
      <p className="mt-1 text-xs text-ink-muted">
        {t("legal.documents.number")}: {document.number === "" ? "—" : document.number}
        {document.counterparty !== "" ? ` · ${document.counterparty}` : ""}
      </p>
      <p className="mt-1 text-xs text-ink-muted">
        {t("legal.documents.signedDate")}: {showDay(document.signed_date)} ·{" "}
        {t("legal.documents.effectiveDate")}: {showDay(document.effective_date)} ·{" "}
        {t("legal.documents.expiryDate")}:{" "}
        {document.expiry_date === "" ? t("legal.documents.noExpiry") : showDay(document.expiry_date)}
      </p>
      {document.file_path !== "" ? (
        <p className="mt-1 truncate text-xs text-ink-muted">
          {t("legal.documents.filePath")}: <span className="font-mono">{document.file_path}</span>
        </p>
      ) : null}
      {document.notes !== "" ? <p className="mt-1 text-xs text-ink-muted">{document.notes}</p> : null}
      <p className="mt-1 text-xs text-ink-muted">
        {t("legal.documents.createdBy", { by: document.created_by })}
        {document.approved_by !== ""
          ? ` · ${t("legal.documents.approvedBy", { by: document.approved_by })}`
          : ""}
      </p>
    </article>
  );
}

/** Form tạo hồ sơ nháp: loại + tên bắt buộc, các trường còn lại tuỳ chọn. */
function DocumentForm({
  pending,
  error,
  onSubmit,
  onCancel,
}: {
  pending: boolean;
  error: string | null;
  onSubmit: (request: LegalDocumentCreateRequest) => void;
  onCancel: () => void;
}) {
  const { t } = useI18n();
  const [kind, setKind] = useState<LegalDocumentKind>("contract");
  const [title, setTitle] = useState("");
  const [number, setNumber] = useState("");
  const [counterparty, setCounterparty] = useState("");
  const [signedDate, setSignedDate] = useState(todayIso());
  const [effectiveDate, setEffectiveDate] = useState("");
  const [expiryDate, setExpiryDate] = useState("");
  const [filePath, setFilePath] = useState("");
  const [notes, setNotes] = useState("");

  const ids = {
    kind: useId(),
    title: useId(),
    number: useId(),
    counterparty: useId(),
    signedDate: useId(),
    effectiveDate: useId(),
    expiryDate: useId(),
    filePath: useId(),
    notes: useId(),
  };

  const titleValid = title.trim().length >= 1 && title.trim().length <= 300;
  // Server từ chối expiry trước effective — báo trước thay vì để backend trả lỗi.
  const datesValid = effectiveDate === "" || expiryDate === "" || expiryDate >= effectiveDate;
  const formValid = titleValid && datesValid;

  const submit = () => {
    if (pending || !formValid) return;
    onSubmit({
      kind,
      title: title.trim(),
      number: number.trim(),
      counterparty: counterparty.trim(),
      signed_date: signedDate,
      effective_date: effectiveDate,
      expiry_date: expiryDate,
      file_path: filePath.trim(),
      notes: notes.trim(),
    });
  };

  return (
    <div className="mt-3 shrink-0 rounded-xl border border-border p-3">
      <p className="text-xs font-semibold">{t("legal.documents.formTitle")}</p>
      <div className="mt-2 grid gap-2 sm:grid-cols-3">
        <Field label={t("legal.documents.kindLabel")} id={ids.kind}>
          <Select value={kind} onValueChange={(value) => setKind(value as LegalDocumentKind)}>
            <SelectTrigger id={ids.kind} size="sm" aria-label={t("legal.documents.kindLabel")}>
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {LEGAL_DOCUMENT_KINDS.map((value) => (
                <SelectItem key={value} value={value}>
                  {t(`legal.documents.kind.${value}`)}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        </Field>
        <Field label={t("legal.documents.titleLabel")} id={ids.title}>
          <Input
            id={ids.title}
            value={title}
            onChange={(e) => setTitle(e.target.value)}
            maxLength={300}
            placeholder={t("legal.documents.titlePlaceholder")}
          />
        </Field>
        <Field label={t("legal.documents.number")} id={ids.number}>
          <Input id={ids.number} value={number} onChange={(e) => setNumber(e.target.value)} maxLength={100} />
        </Field>
        <Field label={t("legal.documents.counterparty")} id={ids.counterparty}>
          <Input
            id={ids.counterparty}
            value={counterparty}
            onChange={(e) => setCounterparty(e.target.value)}
            maxLength={200}
          />
        </Field>
        <Field label={t("legal.documents.signedDate")} id={ids.signedDate}>
          <Input
            id={ids.signedDate}
            type="date"
            value={signedDate}
            onChange={(e) => setSignedDate(e.target.value)}
          />
        </Field>
        <Field label={t("legal.documents.effectiveDate")} id={ids.effectiveDate}>
          <Input
            id={ids.effectiveDate}
            type="date"
            value={effectiveDate}
            onChange={(e) => setEffectiveDate(e.target.value)}
          />
        </Field>
        <Field label={t("legal.documents.expiryDate")} id={ids.expiryDate}>
          <Input
            id={ids.expiryDate}
            type="date"
            value={expiryDate}
            onChange={(e) => setExpiryDate(e.target.value)}
          />
        </Field>
        <Field label={t("legal.documents.filePath")} id={ids.filePath}>
          <Input
            id={ids.filePath}
            value={filePath}
            onChange={(e) => setFilePath(e.target.value)}
            maxLength={300}
            placeholder={t("legal.documents.filePathPlaceholder")}
          />
        </Field>
        <Field label={t("legal.documents.notes")} id={ids.notes}>
          <Input id={ids.notes} value={notes} onChange={(e) => setNotes(e.target.value)} maxLength={1000} />
        </Field>
      </div>
      <div className="mt-2 flex flex-wrap items-center gap-3">
        {title.trim() !== "" && !titleValid ? (
          <p className="text-xs font-medium text-alert" role="alert">
            {t("legal.documents.titleMissing")}
          </p>
        ) : null}
        {!datesValid ? (
          <p className="text-xs font-medium text-alert" role="alert">
            {t("legal.documents.expiryBeforeEffective")}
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
            {t("legal.documents.submit")}
          </Button>
        </div>
      </div>
    </div>
  );
}
