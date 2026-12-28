import { FileText, Plus } from "lucide-react";
import { useState } from "react";

import { api } from "@/api/client";
import { HelpHint } from "@/components/HelpHint";
import { Button } from "@/components/ui/button";
import { EmptyState, ErrorState, LoadingState, Panel } from "@/components/ui/Page";
import { useI18n } from "@/i18n";

import { useWorkspaceDrafts } from "./useWorkspaceDrafts";

/** Byte → nhãn kích thước ngắn (ngôn ngữ trung tính: số + đơn vị); dưới 1 KB
 * hiển thị đúng số byte vì nháp marketing thường nhỏ. */
export function formatDraftSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  return `${(bytes / 1024).toFixed(1)} KB`;
}

/**
 * Panel **nháp từ agent** (M24/M48) — các file `drafts/*.md` agent lưu qua tool
 * `marketing_draft`, đọc trực tiếp từ workspace qua `GET /api/social/drafts`.
 *
 * Trước endpoint này nháp chỉ tồn tại trên đĩa: trang Marketing không hiện gì
 * và người dùng phải hỏi agent. Giờ nháp hiện tự động; hành động duy nhất là
 * "Tạo bài đăng" — mở hộp thoại tạo post draft (admin + step-up), bài vào hàng
 * đợi và **vẫn chờ duyệt** như mọi bài khác: nháp không bao giờ tự đăng.
 *
 * # Ứng dụng một màn hình (mục 12.1)
 *
 * Danh sách + nội dung nháp bó trong panel (`max-h` theo quy ước 4 lớp), chỉ
 * vùng danh sách cuộn bên trong — panel không phình theo số nháp hay nội dung.
 */
export function WorkspaceDrafts({ onCreatePost }: { onCreatePost: (name: string, text: string) => void }) {
  const { t } = useI18n();
  const store = useWorkspaceDrafts();
  // Nháp đang được đưa vào hộp thoại tạo post (nút bấm lần 2 nhấn nhá).
  const [busyName, setBusyName] = useState<string | null>(null);

  if (store.loadError) {
    return (
      <Panel>
        <PanelHeading />
        <ErrorState message={t("marketing.drafts.loadFailed")} onRetry={() => void store.reload()} />
      </Panel>
    );
  }
  if (store.drafts === null) {
    return (
      <Panel>
        <PanelHeading />
        <LoadingState label={t("common.loading")} />
      </Panel>
    );
  }

  return (
    <Panel className="flex max-h-[calc(100svh_-_16rem)] flex-col">
      <PanelHeading />
      {store.drafts.length === 0 ? (
        <EmptyState title={t("marketing.drafts.emptyTitle")} description={t("marketing.drafts.emptyDesc")} />
      ) : (
        <ul className="mt-2 min-h-0 flex-1 space-y-1 overflow-y-auto px-1 pb-2">
          {store.drafts.map((draft) => {
            const open = store.openName === draft.name;
            return (
              <li key={draft.name} className="rounded-md border border-border">
                <div className="flex items-center gap-2 px-2 py-1.5">
                  <FileText aria-hidden className="size-4 shrink-0 text-muted-foreground" />
                  <button
                    type="button"
                    className="min-w-0 flex-1 cursor-pointer truncate text-left text-sm font-medium transition-colors hover:text-live"
                    aria-expanded={open}
                    onClick={() => void store.toggle(draft.name)}
                  >
                    {draft.name}
                  </button>
                  <span className="shrink-0 font-mono text-xs text-muted-foreground">
                    {formatDraftSize(draft.size_bytes)}
                  </span>
                  <Button
                    type="button"
                    variant="outline"
                    size="sm"
                    className="h-8 shrink-0"
                    disabled={busyName === draft.name}
                    aria-label={t("marketing.drafts.createPost")}
                    title={t("marketing.drafts.createPost")}
                    onClick={() => {
                      setBusyName(draft.name);
                      // Nội dung nháp đang mở thì dùng luôn; chưa mở thì fetch
                      // nhẹ một lần rồi mới mở hộp thoại (người dùng thường
                      // đã đọc trước khi đưa lên hàng đợi).
                      if (store.openName === draft.name && store.content !== null) {
                        onCreatePost(draft.name, store.content.content);
                        setBusyName(null);
                      } else {
                        void api
                          .socialDraft(draft.name)
                          .then((data) => onCreatePost(draft.name, data.content))
                          .catch(() => undefined)
                          .finally(() => setBusyName(null));
                      }
                    }}
                  >
                    <Plus aria-hidden className="size-4" />
                    <span className="hidden sm:inline">{t("marketing.drafts.createPost")}</span>
                  </Button>
                </div>
                {open ? (
                  <div className="min-h-0 border-t border-border px-3 py-2">
                    {store.contentError ? (
                      <p className="text-xs font-medium text-destructive" role="alert">
                        {t("marketing.drafts.loadFailed")}
                      </p>
                    ) : store.content === null ? (
                      <LoadingState label={t("common.loading")} />
                    ) : (
                      <>
                        {store.content.truncated ? (
                          <p className="mb-1 text-xs font-medium text-need" role="status">
                            {t("marketing.drafts.truncated")}
                          </p>
                        ) : null}
                        {/* Nội dung nháp là văn bản agent soạn — render bằng text
                            thuần (`pre`), React tự escape, không bao giờ HTML. */}
                        <pre className="max-h-64 overflow-y-auto whitespace-pre-wrap break-words text-xs text-muted-foreground">
                          {store.content.content}
                        </pre>
                      </>
                    )}
                  </div>
                ) : null}
              </li>
            );
          })}
        </ul>
      )}
    </Panel>
  );
}

function PanelHeading() {
  const { t } = useI18n();
  return (
    <div className="flex shrink-0 items-center gap-2">
      <h2 className="text-sm font-semibold">{t("marketing.drafts.title")}</h2>
      <HelpHint title={t("marketing.drafts.title")} text={t("marketing.drafts.help")} />
    </div>
  );
}
