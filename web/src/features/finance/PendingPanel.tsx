import { useState } from "react";

import { Button } from "@/components/ui/button";
import { EmptyState, ErrorState, LoadingState, Panel } from "@/components/ui/Page";
import { useI18n } from "@/i18n";
import { JournalEntryCard } from "./JournalEntryCard";
import { financeErrorMessage, useDecideFinanceEntry, useFinanceEntries } from "./queries";
import { StepUpDialog } from "./StepUpDialog";

/**
 * Tab ① **Nháp chờ duyệt**: mọi bút toán `draft`, nút **Đăng sổ** / **Bỏ** —
 * mỗi quyết định mở StepUpDialog xin mật khẩu. Đây là hành động của người đăng
 * nhập, không phải của agent (D38.3): hộp thoại luôn nêu rõ bút toán nào và
 * hậu quả (vào sổ cái, không thể bỏ lại).
 */
export function PendingPanel() {
  const { t } = useI18n();
  const entries = useFinanceEntries("draft");
  const decision = useDecideFinanceEntry();

  // Bút toán đang chờ step-up + loại quyết định; mật khẩu chỉ sống trong dialog.
  const [pending, setPending] = useState<{ id: number; action: "approve" | "reject" } | null>(null);

  const confirm = (password: string) => {
    if (pending === null) return;
    decision.mutate(
      { id: pending.id, action: pending.action, password },
      { onSuccess: (result) => result.updated && setPending(null) },
    );
  };

  const decisionError = financeErrorMessage(decision.error);

  return (
    <Panel className="flex max-h-[calc(100svh_-_16rem)] flex-1 flex-col">
      <div className="flex shrink-0 items-center gap-2">
        <h2 className="text-sm font-semibold">{t("finance.pending.title")}</h2>
        <span className="hub-num text-xs text-ink-muted">{entries.data?.entries.length ?? 0}</span>
      </div>
      {decisionError !== null ? (
        <p className="mt-2 shrink-0 text-xs font-medium text-destructive" role="alert">
          {decisionError}
        </p>
      ) : null}
      <div className="mt-3 min-h-0 flex-1 overflow-y-auto pr-1">
        {entries.isPending ? (
          <LoadingState label={t("common.loading")} />
        ) : entries.isError ? (
          <ErrorState onRetry={() => void entries.refetch()} />
        ) : entries.data.entries.length === 0 ? (
          <EmptyState title={t("finance.pending.emptyTitle")} description={t("finance.pending.emptyDesc")} />
        ) : (
          <div className="grid gap-3">
            {entries.data.entries.map((entry) => (
              <JournalEntryCard
                key={entry.id}
                entry={entry}
                actions={
                  <>
                    <Button
                      type="button"
                      size="sm"
                      disabled={decision.isPending}
                      onClick={() => setPending({ id: entry.id, action: "approve" })}
                    >
                      {t("finance.approve")}
                    </Button>
                    <Button
                      type="button"
                      variant="outline"
                      size="sm"
                      disabled={decision.isPending}
                      onClick={() => setPending({ id: entry.id, action: "reject" })}
                    >
                      {t("finance.reject")}
                    </Button>
                  </>
                }
              />
            ))}
          </div>
        )}
      </div>
      <StepUpDialog
        open={pending !== null}
        title={pending?.action === "reject" ? t("finance.rejectTitle") : t("finance.approveTitle")}
        description={pending === null ? "" : t("finance.approveDesc", { id: pending.id })}
        confirmLabel={pending?.action === "reject" ? t("finance.reject") : t("finance.approve")}
        pending={decision.isPending}
        onConfirm={confirm}
        onCancel={() => setPending(null)}
      />
    </Panel>
  );
}
