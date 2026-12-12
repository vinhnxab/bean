import type { EditorView } from "@codemirror/view";
import { useEffect, useRef, useState } from "react";

import { ApiRequestError } from "@/api/client";
import { EmptyState, ErrorState, LoadingState, PageShell, Panel } from "@/components/ui/Page";
import { CodeEditor } from "@/features/files/CodeEditor";
import { FileTree } from "@/features/files/FileTree";
import { useSaveWorkspaceFile, useWorkspaceFile, useWorkspaceFiles } from "@/features/files/queries";
import { type Translate, useI18n } from "@/i18n";
import { formatBytes } from "@/lib/format";

/**
 * Màn Files — editor tích hợp pha 1: file tree + CodeMirror + đọc/ghi qua REST
 * (`/api/workspace/file*`). Mọi thao tác đi qua path jail của server; mỗi lần
 * lưu được ghi audit `workspace.write` mà không chứa nội dung file.
 */
export function FilesPage() {
  const { t } = useI18n();
  const files = useWorkspaceFiles();
  const [selectedPath, setSelectedPath] = useState<string | null>(null);
  const [dirty, setDirty] = useState(false);
  const viewRef = useRef<EditorView | null>(null);
  const file = useWorkspaceFile(selectedPath ?? "", selectedPath !== null);
  const save = useSaveWorkspaceFile();

  // Đổi file là reset trạng thái dirty — editor mới mount sạch theo `key={path}`.
  // Điều chỉnh state lúc render (mẫu React khuyến nghị cho "state phụ thuộc
  // prop"): dùng effect ở đây sẽ chạy sau mỗi lượt gõ và xoá dirty vừa đặt.
  const [lastPath, setLastPath] = useState(selectedPath);
  if (lastPath !== selectedPath) {
    setLastPath(selectedPath);
    setDirty(false);
  }

  useEffect(() => {
    if (!dirty) return;
    const warn = (event: BeforeUnloadEvent) => {
      event.preventDefault();
      event.returnValue = "";
    };
    window.addEventListener("beforeunload", warn);
    return () => window.removeEventListener("beforeunload", warn);
  }, [dirty]);

  async function handleSave() {
    const view = viewRef.current;
    if (!view || !selectedPath || save.isPending) return;
    try {
      await save.mutateAsync({ path: selectedPath, content: view.state.doc.toString() });
      setDirty(false);
    } catch {
      // Lỗi hiển thị bên dưới; giữ dirty để người dùng thử lại không mất nội dung.
    }
  }

  return (
    <PageShell title={t("files.title")} description={t("files.description")} className="max-w-none">
      <div className="grid gap-4 lg:grid-cols-[18rem_minmax(0,1fr)]">
        {/* Cây file: panel bó chiều cao, tự cuộn bên trong (mục 12.1). */}
        <Panel className="flex max-h-[calc(100svh_-_16rem)] flex-col">
          <div className="mb-3 flex shrink-0 items-center justify-between gap-2">
            <h2 className="font-semibold">{t("files.treeTitle")}</h2>
            <span className="text-xs text-muted-foreground">
              {files.data ? files.data.files.length : "—"}
            </span>
          </div>
          <div className="min-h-0 flex-1 overflow-y-auto px-2 pb-2">
            {files.isPending ? <LoadingState label={t("common.loading")} /> : null}
            {files.isError ? <ErrorState onRetry={() => void files.refetch()} /> : null}
            {files.data?.files.length === 0 ? (
              <EmptyState title={t("files.emptyTitle")} description={t("files.emptyDescription")} />
            ) : null}
            {files.data && files.data.files.length > 0 ? (
              <>
                {files.data.truncated ? (
                  <p className="mb-2 rounded-md border border-need/40 bg-need/10 p-2 text-xs text-need">
                    {t("files.listTruncated")}
                  </p>
                ) : null}
                <FileTree paths={files.data.files} selectedPath={selectedPath} onSelect={setSelectedPath} />
              </>
            ) : null}
          </div>
        </Panel>

        {/* Editor: khung bó chiều cao, CodeMirror cuộn bên trong `.cm-scroller`. */}
        <Panel className="flex max-h-[calc(100svh_-_16rem)] flex-col">
          <div className="mb-3 flex shrink-0 flex-wrap items-center justify-between gap-2">
            <div className="min-w-0">
              <h2 className="truncate font-mono text-sm font-semibold">
                {selectedPath ?? t("files.noFile")}
              </h2>
              {file.data ? (
                <p className="text-xs text-muted-foreground">
                  {formatBytes(file.data.size)}
                  {file.data.truncated ? ` · ${t("files.readTruncated")}` : ""}
                </p>
              ) : null}
            </div>
            <div className="flex items-center gap-3">
              <span className={`text-xs font-semibold ${dirty ? "text-need" : "text-live"}`} role="status">
                {dirty ? t("files.unsaved") : t("files.saved")}
              </span>
              <button
                type="button"
                disabled={!dirty || save.isPending}
                onClick={() => void handleSave()}
                className="rounded-lg bg-brand px-3 py-2 text-sm font-semibold text-brand-ink hover:bg-brand-strong disabled:opacity-50"
              >
                {save.isPending ? t("files.saving") : t("files.save")}
              </button>
            </div>
          </div>

          {selectedPath === null ? (
            <EmptyState title={t("files.pickTitle")} description={t("files.pickDescription")} />
          ) : file.isPending ? (
            <LoadingState label={t("common.loading")} />
          ) : file.isError ? (
            <ErrorState message={readErrorMessage(file.error, t)} onRetry={() => void file.refetch()} />
          ) : file.data ? (
            <div className="min-h-0 flex-1 overflow-hidden rounded-lg border border-border">
              <CodeEditor
                key={selectedPath}
                path={selectedPath}
                initialContent={file.data.content}
                onDirtyChange={setDirty}
                onSave={() => void handleSave()}
                onReady={(view) => {
                  viewRef.current = view;
                }}
              />
            </div>
          ) : null}

          {save.isError ? (
            <p className="mt-2 shrink-0 text-sm text-destructive" role="alert">
              {saveErrorMessage(save.error)}
            </p>
          ) : null}
        </Panel>
      </div>
    </PageShell>
  );
}

/** Lỗi đọc file: map mã ổn định của server sang câu chẵn luật cho người dùng. */
function readErrorMessage(error: unknown, t: Translate): string {
  if (error instanceof ApiRequestError) {
    if (error.code === "binary_file") return t("files.binaryFile");
    if (error.code === "not_in_workspace") return t("files.notInWorkspace");
    if (error.code === "file_not_found") return t("files.notFound");
  }
  return t("common.error");
}

function saveErrorMessage(error: unknown): string {
  if (error instanceof ApiRequestError) {
    if (error.code === "content_too_large") return error.message;
    if (error.code === "not_in_workspace") return error.message;
  }
  return error instanceof Error ? error.message : String(error);
}
