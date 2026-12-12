import { css } from "@codemirror/lang-css";
import { html } from "@codemirror/lang-html";
import { javascript } from "@codemirror/lang-javascript";
import { json } from "@codemirror/lang-json";
import { markdown } from "@codemirror/lang-markdown";
import { python } from "@codemirror/lang-python";
import { rust } from "@codemirror/lang-rust";
import { HighlightStyle, syntaxHighlighting } from "@codemirror/language";
import type { Extension } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { tags as t } from "@lezer/highlight";
import { basicSetup } from "codemirror";

/**
 * Chọn ngôn ngữ highlight theo đuôi file. Chỉ các đuôi editor thực sự mở
 * thường xuyên; đuôi lạ thì không highlight (vẫn sửa text được) — không tự
 * cài thêm package cho mỗi định dạng.
 */
function languageExtension(path: string): Extension[] {
  const name = path.toLowerCase();
  if (name.endsWith(".rs")) return [rust()];
  if (name.endsWith(".ts") || name.endsWith(".tsx")) return [javascript({ typescript: true })];
  if (name.endsWith(".js") || name.endsWith(".jsx") || name.endsWith(".mjs")) return [javascript()];
  if (name.endsWith(".json")) return [json()];
  if (name.endsWith(".md")) return [markdown()];
  if (name.endsWith(".html") || name.endsWith(".htm")) return [html()];
  if (name.endsWith(".css")) return [css()];
  if (name.endsWith(".py")) return [python()];
  // Đuôi lạ/TOML không có gói highlight — trả rỗng: file vẫn mở và sửa được,
  // chỉ không có màu cú pháp.
  return [];
}

/**
 * Màu highlight theo token của theme Bean — mọi giá trị đi qua CSS var
 * (`--live`, `--brand`…), không hardcode màu. Đổi chủ đề là editor đổi theo
 * vì CodeMirror theme nhận chuỗi CSS thuần.
 */
const highlightStyle = HighlightStyle.define([
  { tag: t.comment, color: "var(--ink-muted)", fontStyle: "italic" },
  {
    tag: [t.keyword, t.modifier, t.operatorKeyword, t.controlKeyword, t.moduleKeyword],
    color: "var(--brand-strong)",
  },
  { tag: [t.string, t.special(t.string)], color: "var(--live-strong)" },
  { tag: [t.number, t.bool, t.null], color: "var(--need-strong)" },
  { tag: [t.function(t.variableName), t.function(t.propertyName)], color: "var(--brand)" },
  { tag: [t.typeName, t.className, t.namespace], color: "var(--live)" },
  { tag: [t.propertyName, t.attributeName], color: "var(--ink)" },
  { tag: [t.variableName, t.definition(t.variableName)], color: "var(--ink)" },
  { tag: t.punctuation, color: "var(--ink-muted)" },
  { tag: t.invalid, color: "var(--alert)" },
]);

/**
 * Theme khung editor đi theo chất liệu kính của app: nền trong suốt trên panel,
 * viền/bề mặt qua token, font mono của hệ thống. `&` là selector gốc của
 * CodeMirror (`EditorView`).
 */
const editorTheme = EditorView.theme({
  "&": {
    color: "var(--ink)",
    backgroundColor: "var(--surface)",
    fontSize: "13px",
    height: "100%",
  },
  ".cm-content": {
    fontFamily: "var(--font-mono)",
    caretColor: "var(--brand)",
  },
  ".cm-cursor, .cm-dropCursor": { borderLeftColor: "var(--brand)" },
  "&.cm-focused": { outline: "none" },
  ".cm-gutters": {
    backgroundColor: "var(--surface)",
    color: "var(--ink-muted)",
    border: "none",
    borderRight: "1px solid var(--rule)",
  },
  ".cm-activeLine": { backgroundColor: "color-mix(in srgb, var(--surface-raised) 60%, transparent)" },
  ".cm-activeLineGutter": { backgroundColor: "color-mix(in srgb, var(--surface-raised) 60%, transparent)" },
  ".cm-selectionBackground, &.cm-focused .cm-selectionBackground": {
    backgroundColor: "color-mix(in srgb, var(--brand) 25%, transparent)",
  },
  ".cm-lineNumbers .cm-gutterElement": { padding: "0 8px 0 12px" },
});

/** Bộ extension dùng chung cho mọi file: setup cơ bản + theme + màu cú pháp. */
export function editorExtensions(path: string): Extension[] {
  return [basicSetup, editorTheme, syntaxHighlighting(highlightStyle), ...languageExtension(path)];
}
