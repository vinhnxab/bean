import { useState } from "react";

import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { EmptyState, ErrorState, LoadingState, Panel } from "@/components/ui/Page";
import { useI18n } from "@/i18n";
import { formatDay } from "@/lib/format";
import { crmErrorMessage, useArchiveCrmContact, useCrmContacts, useCrmTouches } from "./queries";
import { StepUpDialog } from "./StepUpDialog";

/**
 * Tab **Danh bạ**: tra theo từ khóa (khớp tên/công ty/email) — không có chế độ
 * đọc toàn bộ sổ (bất biến D40). Chọn liên hệ xem lịch sử tiếp xúc; lưu trữ
 * liên hệ là hành động admin + step-up mật khẩu.
 */
export function ContactsPanel() {
  const { t } = useI18n();
  const [query, setQuery] = useState("");
  const [includeArchived, setIncludeArchived] = useState(false);
  const [selectedId, setSelectedId] = useState<number | null>(null);
  // Liên hệ đang chờ step-up lưu trữ; mật khẩu chỉ sống trong dialog.
  const [archiveTarget, setArchiveTarget] = useState<number | null>(null);
  // Lưu trữ thất bại (sai mật khẩu/403) — lỗi chung chung.
  const [archiveFailed, setArchiveFailed] = useState(false);

  const contacts = useCrmContacts(query, includeArchived);
  const archive = useArchiveCrmContact();

  const confirmArchive = (password: string) => {
    if (archiveTarget === null) return;
    archive.mutate(
      { id: archiveTarget, password },
      {
        onSuccess: (result) => {
          if (result.updated) {
            setArchiveTarget(null);
            setArchiveFailed(false);
          } else {
            // `updated: false`: id không tồn tại hoặc đã archived trước đó.
            setArchiveFailed(true);
          }
        },
        onError: () => setArchiveFailed(true),
      },
    );
  };

  const queryError = crmErrorMessage(contacts.error);
  const noQuery = query.trim() === "";

  return (
    <Panel className="flex max-h-[calc(100svh_-_16rem)] flex-col">
      <div className="flex shrink-0 flex-wrap items-center gap-2">
        <h2 className="text-sm font-semibold">{t("crm.contacts.title")}</h2>
        <span className="hub-num text-xs text-ink-muted">{contacts.data?.contacts.length ?? 0}</span>
        <div className="ml-auto flex flex-wrap items-center gap-2">
          <Input
            type="search"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder={t("crm.contacts.searchPlaceholder")}
            aria-label={t("crm.contacts.searchLabel")}
            className="w-56"
          />
          <label className="flex items-center gap-1.5 text-xs text-ink-muted">
            <input
              type="checkbox"
              checked={includeArchived}
              onChange={(e) => setIncludeArchived(e.target.checked)}
              className="accent-[var(--brand)]"
            />
            {t("crm.contacts.includeArchived")}
          </label>
        </div>
      </div>
      {archiveFailed ? (
        <p className="mt-2 shrink-0 text-xs font-medium text-destructive" role="alert">
          {t("crm.archive.failed")}
        </p>
      ) : null}
      {noQuery ? <p className="mt-2 shrink-0 text-xs text-ink-muted">{t("crm.contacts.noQuery")}</p> : null}
      <div className="mt-3 grid min-h-0 flex-1 grid-cols-1 gap-3 lg:grid-cols-2">
        <div className="min-h-0 overflow-y-auto pr-1">
          {noQuery ? null : contacts.isPending ? (
            <LoadingState label={t("common.loading")} />
          ) : contacts.isError ? (
            <ErrorState message={queryError ?? undefined} onRetry={() => void contacts.refetch()} />
          ) : contacts.data.contacts.length === 0 ? (
            <EmptyState title={t("crm.contacts.emptyTitle")} description={t("crm.contacts.emptyDesc")} />
          ) : (
            <div className="grid gap-2">
              {contacts.data.contacts.map((contact) => (
                <ContactRow
                  key={contact.id}
                  contact={contact}
                  selected={contact.id === selectedId}
                  onSelect={() => setSelectedId(contact.id)}
                  onArchive={() => {
                    setArchiveFailed(false);
                    setArchiveTarget(contact.id);
                  }}
                />
              ))}
            </div>
          )}
        </div>
        <ContactDetail
          contactId={selectedId}
          onArchive={(id) => {
            setArchiveFailed(false);
            setArchiveTarget(id);
          }}
        />
      </div>
      <StepUpDialog
        open={archiveTarget !== null}
        title={t("crm.archive.title")}
        description={archiveTarget === null ? "" : t("crm.archive.desc", { id: archiveTarget })}
        confirmLabel={t("crm.archive.confirm")}
        pending={archive.isPending}
        onConfirm={confirmArchive}
        onCancel={() => {
          setArchiveTarget(null);
          setArchiveFailed(false);
        }}
      />
    </Panel>
  );
}

/** Một hàng liên hệ trong kết quả tra — click để xem chi tiết bên phải. */
function ContactRow({
  contact,
  selected,
  onSelect,
  onArchive,
}: {
  contact: { id: number; name: string; company: string; email: string; status: string };
  selected: boolean;
  onSelect: () => void;
  onArchive: () => void;
}) {
  const { t } = useI18n();
  const archived = contact.status === "archived";
  return (
    <div
      className={`w-full rounded-lg border border-border px-3 py-2 text-sm transition-colors hover:bg-[var(--glass-bg)] ${
        selected ? "bg-[var(--glass-bg)]" : ""
      }`}
    >
      <div className="flex items-center gap-2">
        <button
          type="button"
          onClick={onSelect}
          aria-pressed={selected}
          className="flex flex-1 flex-col text-left"
        >
          <span className="font-medium">
            {contact.name}
            <span className="ml-1 text-xs text-ink-muted">#{contact.id}</span>
          </span>
          <span className="mt-0.5 flex flex-wrap items-center gap-x-3 text-xs text-ink-muted">
            {contact.company !== "" ? <span>{contact.company}</span> : null}
            {contact.email !== "" ? <span>{contact.email}</span> : null}
          </span>
        </button>
        {archived ? <Badge tone="awaiting">{t("crm.contacts.statusArchived")}</Badge> : null}
        {!archived ? (
          <Button type="button" size="sm" variant="outline" onClick={onArchive}>
            {t("crm.archive.button")}
          </Button>
        ) : null}
      </div>
    </div>
  );
}

/** Chi tiết liên hệ: thông tin + lịch sử tiếp xúc (mới nhất trước). */
function ContactDetail({
  contactId,
  onArchive,
}: {
  contactId: number | null;
  onArchive: (id: number) => void;
}) {
  const { t, lang } = useI18n();
  const touches = useCrmTouches(contactId ?? 0);
  const archived = touches.data?.contact.status === "archived";

  if (contactId === null) {
    return (
      <div className="flex min-h-0 items-center justify-center rounded-lg border border-border p-4 text-sm text-ink-muted">
        {t("crm.contacts.detailEmpty")}
      </div>
    );
  }
  return (
    <div className="flex min-h-0 flex-col overflow-hidden rounded-lg border border-border">
      <div className="flex shrink-0 items-center gap-2 border-b border-border px-3 py-2">
        <span className="text-sm font-semibold">
          {touches.data ? touches.data.contact.name : `#${contactId}`}
        </span>
        {archived ? <Badge tone="awaiting">{t("crm.contacts.statusArchived")}</Badge> : null}
        {!archived && touches.data ? (
          <Button
            type="button"
            size="sm"
            variant="outline"
            className="ml-auto"
            onClick={() => onArchive(contactId)}
          >
            {t("crm.archive.button")}
          </Button>
        ) : null}
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto px-3 py-2">
        {touches.isPending ? (
          <LoadingState label={t("common.loading")} />
        ) : touches.isError ? (
          <ErrorState onRetry={() => void touches.refetch()} />
        ) : (
          <>
            <dl className="grid grid-cols-[auto_1fr] gap-x-3 gap-y-1 text-xs">
              {touches.data.contact.company !== "" ? (
                <>
                  <dt className="text-ink-muted">{t("crm.contacts.colCompany")}</dt>
                  <dd>{touches.data.contact.company}</dd>
                </>
              ) : null}
              {touches.data.contact.email !== "" ? (
                <>
                  <dt className="text-ink-muted">{t("crm.contacts.colEmail")}</dt>
                  <dd>{touches.data.contact.email}</dd>
                </>
              ) : null}
              {touches.data.contact.phone !== "" ? (
                <>
                  <dt className="text-ink-muted">{t("crm.contacts.colPhone")}</dt>
                  <dd>{touches.data.contact.phone}</dd>
                </>
              ) : null}
              {touches.data.contact.notes !== "" ? (
                <>
                  <dt className="text-ink-muted">{t("crm.contacts.colNotes")}</dt>
                  {/* Dữ liệu khách là không tin cậy — hiển thị văn bản thuần. */}
                  <dd className="whitespace-pre-wrap">{touches.data.contact.notes}</dd>
                </>
              ) : null}
            </dl>
            <h3 className="mt-3 text-xs font-semibold text-ink-muted">{t("crm.touches.title")}</h3>
            {touches.data.touches.length === 0 ? (
              <p className="mt-1 text-sm text-ink-muted">{t("crm.touches.empty")}</p>
            ) : (
              <ul className="mt-1 grid gap-2">
                {touches.data.touches.map((touch) => (
                  <li key={touch.id} className="rounded-lg border border-border px-3 py-2 text-sm">
                    <div className="flex flex-wrap items-center gap-2 text-xs text-ink-muted">
                      <span>{formatDay(touch.created_at, lang)}</span>
                      <span>· {touch.created_by}</span>
                      {touch.next_action !== "" ? (
                        <Badge tone="working">
                          {touch.next_action}
                          {touch.next_action_date !== "" ? ` · ${touch.next_action_date}` : ""}
                        </Badge>
                      ) : null}
                    </div>
                    {/* Tóm tắt từ khách/agent là không tin cậy — văn bản thuần. */}
                    <p className="mt-1 whitespace-pre-wrap">{touch.summary}</p>
                  </li>
                ))}
              </ul>
            )}
          </>
        )}
      </div>
    </div>
  );
}
