import { EditorState } from "@codemirror/state";
import { EditorView, keymap } from "@codemirror/view";
import { useEffect, useRef } from "react";

import { editorExtensions } from "@/features/files/editor";

type CodeEditorProps = {
  /** Đường dẫn file — chọn ngôn ngữ highlight theo đuôi. Cha mount bằng `key={path}`. */
  path: string;
  /** Nội dung ban đầu (từ REST). Sau khi lưu, cha cập nhật lại prop này. */
  initialContent: string;
  /** Báo cha mỗi khi trạng thái "có thay đổi chưa lưu" đổi. */
  onDirtyChange: (dirty: boolean) => void;
  /** Ctrl/Cmd+S — cha quyết định lưu thế nào. */
  onSave: () => void;
  /**
   * Bàn giao `EditorView` cho cha ngay sau khi dựng xong — test jsdom không gõ
   * phím được vào contenteditable nên dispatch thay đổi qua handle này.
   */
  onReady: (view: EditorView) => void;
};

/**
 * Wrapper React quanh CodeMirror 6.
 *
 * Cha render component này với `key={path}`: mỗi file một instance, nên effect
 * mount chỉ chạy đúng một lần với nội dung đã tải. Khi cha cập nhật
 * `initialContent` (refetch sau khi lưu), dispatch thay thế toàn bộ doc thay vì
 * dựng lại view — giữ được cursor.
 *
 * Callback nằm trong ref để listener luôn gọi bản mới nhất mà không phải dựng
 * lại view mỗi lần cha re-render (dựng lại view làm mất cursor và undo history).
 */
export function CodeEditor({ path, initialContent, onDirtyChange, onSave, onReady }: CodeEditorProps) {
  const hostRef = useRef<HTMLDivElement>(null);
  const viewRef = useRef<EditorView | null>(null);
  const callbacks = useRef({ initialContent, onDirtyChange, onSave, onReady });
  callbacks.current = { initialContent, onDirtyChange, onSave, onReady };

  // biome-ignore lint/correctness/useExhaustiveDependencies: dựng view đúng một lần; `path` bất biến vì cha mount bằng key, còn `initialContent` thay đổi sau đó xử lý ở effect dưới (dispatch thay doc, giữ cursor).
  useEffect(() => {
    const host = hostRef.current;
    if (!host) return;
    const view = new EditorView({
      state: EditorState.create({
        doc: initialContent,
        extensions: [
          editorExtensions(path),
          keymap.of([
            {
              key: "Mod-s",
              run: () => {
                callbacks.current.onSave();
                return true;
              },
            },
          ]),
          EditorView.updateListener.of((update) => {
            if (!update.docChanged) return;
            callbacks.current.onDirtyChange(update.state.doc.toString() !== callbacks.current.initialContent);
          }),
        ],
      }),
      parent: host,
    });
    viewRef.current = view;
    callbacks.current.onReady(view);
    return () => {
      view.destroy();
      viewRef.current = null;
    };
  }, []);

  useEffect(() => {
    const view = viewRef.current;
    if (!view) return;
    if (view.state.doc.toString() === initialContent) return;
    view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: initialContent } });
  }, [initialContent]);

  return (
    // `overflow-hidden` bó khung: CodeMirror tự quản lý cuộn bên trong
    // `.cm-scroller` — khung không được phình theo nội dung (mục 12.1).
    <div ref={hostRef} className="h-full min-h-0 overflow-hidden" data-testid="code-editor" />
  );
}
