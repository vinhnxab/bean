import { ChevronDownIcon, ShieldAlertIcon, ShieldIcon } from "lucide-react";
import { useEffect, useState } from "react";

import type { DecisionDto } from "@/api/bindings";
import { type Lang, useI18n } from "@/i18n";
import type { ConfirmState } from "@/store/chat";

function formatSeconds(seconds: number): string {
  const minutes = Math.floor(seconds / 60)
    .toString()
    .padStart(2, "0");
  const rest = (seconds % 60).toString().padStart(2, "0");
  return `${minutes}:${rest}`;
}

// (D27) Màu dòng diff trong thẻ xác nhận — mọi màu đi qua token CSS (mục 12.1).
// `+` = thêm (systemGreen), `-` = xoá (systemRed), header/hunk = mực mờ; dòng
// context (bắt đầu space) giữ màu chữ thường.
const DIFF_ADD_CLASS = "text-live";
const DIFF_DEL_CLASS = "text-alert";
const DIFF_META_CLASS = "text-ink-muted";

function diffLineClass(line: string): string | null {
  if (line.startsWith("--- a/") || line.startsWith("+++ b/")) return DIFF_META_CLASS;
  if (line.startsWith("@@")) return DIFF_META_CLASS;
  if (line.startsWith("+")) return DIFF_ADD_CLASS;
  if (line.startsWith("-")) return DIFF_DEL_CLASS;
  return null;
}

/**
 * Tìm vị trí bắt đầu khối diff trong prompt xác nhận: chỉ tin cậy cặp header
 * chuẩn `--- a/` + `+++ b/`. Trả -1 khi prompt không có diff (vd. `run_shell`)
 * — khi đó render nguyên văn như cũ, và phần mô tả phía trước header cũng
 * không bị tô màu oan (nội dung do người dùng/agent viết có thể bắt đầu `-`).
 */
function findDiffStart(lines: string[]): number {
  return lines.findIndex(
    (line, index) => line.startsWith("--- a/") && lines[index + 1]?.startsWith("+++ b/"),
  );
}

/**
 * Nhãn giải thích hành động theo tool — tiêu đề thẻ phải nói rõ "lệnh bên trong
 * làm gì" thay vì chỉ "cần xác nhận" (phản hồi UX 2026-12-30). Tên tool là dữ
 * liệu động (kể cả `mcp__<server>__<tool>` từ MCP) nên không thể làm khoá i18n
 * tĩnh; bản dịch đặt tại đây, tool lạ rơi về tiêu đề chung `confirm.title`.
 */
const TOOL_LABELS: Record<string, Record<Lang, string>> = {
  run_shell_bg: { vi: "Chạy lệnh shell nền", en: "Run background shell command" },
  write_file: { vi: "Ghi file", en: "Write file" },
  edit_file: { vi: "Sửa file", en: "Edit file" },
  apply_patch: { vi: "Áp dụng patch", en: "Apply patch" },
  rollback_workspace: { vi: "Hoàn tác thay đổi workspace", en: "Roll back workspace changes" },
  web_fetch: { vi: "Tải nội dung trang web", en: "Fetch web page" },
  web_search: { vi: "Tìm kiếm trên web", en: "Search the web" },
  marketing_publish: { vi: "Đăng bài lên mạng xã hội", en: "Publish to social media" },
  create_skill: { vi: "Tạo skill mới", en: "Create new skill" },
  schedule_task: { vi: "Tạo tác vụ định kỳ", en: "Create scheduled task" },
  cancel_task: { vi: "Huỷ tác vụ định kỳ", en: "Cancel scheduled task" },
  load_skill: { vi: "Nạp nội dung skill", en: "Load skill" },
  memory_save: { vi: "Lưu ghi nhớ dài hạn", en: "Save long-term memory" },
};

/**
 * Nhãn mô tả chương trình chính của lệnh shell (`RunShellParams.command`):
 * tiêu đề giải thích theo việc lệnh SẼ làm gì, không chỉ "chạy lệnh shell".
 * Đây là lớp gợi ý hiển thị — không ảnh hưởng quyết định risk/policy phía server.
 */
const SHELL_PROGRAM_LABELS: Record<string, Record<Lang, string>> = {
  ls: { vi: "liệt kê file/thư mục", en: "list files and directories" },
  cat: { vi: "xem nội dung file", en: "view file contents" },
  head: { vi: "xem phần đầu file", en: "view the start of a file" },
  tail: { vi: "xem phần cuối file", en: "view the end of a file" },
  rm: { vi: "xoá file/thư mục", en: "delete files or directories" },
  rmdir: { vi: "xoá thư mục rỗng", en: "remove an empty directory" },
  mkdir: { vi: "tạo thư mục", en: "create a directory" },
  cp: { vi: "sao chép file", en: "copy files" },
  mv: { vi: "di chuyển/đổi tên file", en: "move or rename files" },
  touch: { vi: "tạo file rỗng", en: "create an empty file" },
  chmod: { vi: "đổi quyền truy cập file", en: "change file permissions" },
  chown: { vi: "đổi chủ sở hữu file", en: "change file ownership" },
  grep: { vi: "tìm kiếm trong file", en: "search inside files" },
  rg: { vi: "tìm kiếm trong file", en: "search inside files" },
  find: { vi: "tìm file theo điều kiện", en: "find files" },
  fd: { vi: "tìm file theo tên", en: "find files by name" },
  sed: { vi: "chỉnh sửa văn bản theo lô", en: "transform text streams" },
  awk: { vi: "xử lý văn bản theo cột", en: "process columnar text" },
  tar: { vi: "đóng gói/giải nén", en: "archive or extract files" },
  zip: { vi: "nén file", en: "compress files" },
  unzip: { vi: "giải nén file", en: "extract files" },
  curl: { vi: "gọi HTTP request", en: "make an HTTP request" },
  wget: { vi: "tải file từ web", en: "download a file from the web" },
  ssh: { vi: "điều khiển máy qua mạng", en: "run commands on a remote host" },
  scp: { vi: "copy file qua mạng", en: "copy files over the network" },
  rsync: { vi: "đồng bộ file qua mạng", en: "synchronize files over the network" },
  cargo: { vi: "biên dịch/kiểm thử dự án Rust", en: "build and test the Rust project" },
  make: { vi: "chạy target trong Makefile", en: "run a Makefile target" },
  pnpm: { vi: "chạy lệnh pnpm (Node)", en: "run a pnpm command" },
  npm: { vi: "chạy lệnh npm (Node)", en: "run an npm command" },
  npx: { vi: "chạy gói Node", en: "run a Node package" },
  node: { vi: "chạy script Node.js", en: "run a Node.js script" },
  python: { vi: "chạy script Python", en: "run a Python script" },
  python3: { vi: "chạy script Python", en: "run a Python script" },
  pip: { vi: "cài đặt gói Python", en: "install Python packages" },
  pip3: { vi: "cài đặt gói Python", en: "install Python packages" },
  docker: { vi: "điều khiển container", en: "manage containers" },
  podman: { vi: "điều khiển container", en: "manage containers" },
  systemctl: { vi: "quản lý dịch vụ hệ thống", en: "manage system services" },
  journalctl: { vi: "xem log hệ thống", en: "view system logs" },
  ps: { vi: "xem tiến trình đang chạy", en: "list running processes" },
  top: { vi: "xem tiến trình và tài nguyên", en: "inspect processes and resources" },
  df: { vi: "xem dung lượng đĩa", en: "check disk usage" },
  du: { vi: "đo kích thước thư mục", en: "measure directory sizes" },
  free: { vi: "xem bộ nhớ trống", en: "check memory usage" },
  kill: { vi: "kết thúc tiến trình", en: "terminate a process" },
  pkill: { vi: "kết thúc tiến trình", en: "terminate processes" },
};

/**
 * Subcommand phổ biến của `git` — thao tác được duyệt thường nhất nên tách một
 * tầng mô tả riêng (vd. `git status` khác `git push` về bản chất hành động).
 * Chỉ heuristic hiển thị; lệnh không nhận diện được rơi về nhãn "git" chung.
 */
const GIT_SUB_LABELS: Record<string, Record<Lang, string>> = {
  status: { vi: "xem trạng thái thay đổi", en: "show working tree status" },
  log: { vi: "xem lịch sử commit", en: "show commit history" },
  diff: { vi: "so sánh thay đổi", en: "show changes" },
  show: { vi: "xem chi tiết một commit", en: "inspect a commit" },
  branch: { vi: "quản lý nhánh", en: "manage branches" },
  add: { vi: "đưa thay đổi vào staged", en: "stage changes" },
  commit: { vi: "ghi commit", en: "record a commit" },
  push: { vi: "đẩy commit lên remote", en: "push commits to the remote" },
  pull: { vi: "kéo thay đổi từ remote", en: "pull from the remote" },
  fetch: { vi: "tải dữ liệu từ remote", en: "fetch from the remote" },
  checkout: { vi: "chuyển nhánh", en: "switch branches" },
  switch: { vi: "chuyển nhánh", en: "switch branches" },
  merge: { vi: "gộp nhánh", en: "merge a branch" },
  rebase: { vi: "viết lại lịch sử commit", en: "rebase commits" },
  stash: { vi: "cất tạm thay đổi", en: "stash changes" },
  tag: { vi: "quản lý tag", en: "manage tags" },
  clone: { vi: "tải repository về máy", en: "clone a repository" },
  init: { vi: "khởi tạo repository", en: "initialize a repository" },
};

const SHELL_RUN_LABEL: Record<Lang, string> = {
  vi: "Chạy lệnh shell",
  en: "Run shell command",
};
const GIT_RUN_LABEL: Record<Lang, string> = { vi: "Chạy lệnh git", en: "Run git command" };

/** Dòng đầu của prompt luôn bắt đầu bằng tên tool (xem `build_confirm_prompt`). */
function confirmTool(prompt: string): string {
  return (prompt.split("\n")[0] ?? "").trim().split(/\s+/)[0] ?? "";
}

/**
 * Trích lệnh shell từ dòng đầu prompt: `args_preview` dựng `command=<giá trị>`
 * (các tham số khác nối bằng `; ` — xem `bean-core/src/agent/output.rs`). Trim
 * ngoặc kép mô model đôi khi bọc quanh giá trị.
 */
function shellCommand(prompt: string): string | null {
  const firstLine = prompt.split("\n")[0] ?? "";
  const match = firstLine.match(/command=([^;\n]+)/);
  if (!match) return null;
  const value = match[1].trim();
  return value.length > 0 ? value.replace(/^"|"$/g, "") : null;
}

/**
 * Nhãn tiêu đề cho tool shell: giải thích theo chương trình chính của lệnh
 * (`git status` → "Chạy lệnh git — xem trạng thái thay đổi"). Chương trình lấy
 * token đầu, đã lstrip đường dẫn; không nhận diện được thì hiện nguyên tên —
 * vẫn hữu ích hơn nhãn chung, và không bao giờ bịa ý nghĩa.
 */
function shellActionLabel(prompt: string, lang: Lang): string {
  const command = shellCommand(prompt);
  if (!command) return SHELL_RUN_LABEL[lang];
  const tokens = command.split(/\s+/);
  const program = (tokens[0] ?? "").split("/").pop() ?? "";
  if (program === "git") {
    const sub = tokens[1] && !tokens[1].startsWith("-") ? (GIT_SUB_LABELS[tokens[1]]?.[lang] ?? null) : null;
    return sub ? `${GIT_RUN_LABEL[lang]} — ${sub}` : GIT_RUN_LABEL[lang];
  }
  const phrase = SHELL_PROGRAM_LABELS[program]?.[lang];
  if (phrase) return `${SHELL_RUN_LABEL[lang]} — ${phrase}`;
  return program.length > 0 ? `${SHELL_RUN_LABEL[lang]} — ${program}` : SHELL_RUN_LABEL[lang];
}

/** Nhãn tiêu đề của thẻ xác nhận: tool thường → bản đồ; shell → đoán từ lệnh. */
function actionLabel(prompt: string, lang: Lang, fallback: string): string {
  const tool = confirmTool(prompt);
  if (tool === "run_shell" || tool === "run_shell_bg") return shellActionLabel(prompt, lang);
  return TOOL_LABELS[tool]?.[lang] ?? fallback;
}

export function ConfirmCard({
  confirm,
  onDecision,
  onExpire,
}: {
  confirm: ConfirmState;
  onDecision: (decision: DecisionDto) => void;
  onExpire: (confirmId: string) => void;
}) {
  const { t, lang } = useI18n();
  const [remaining, setRemaining] = useState(() =>
    Math.max(0, Math.ceil((confirm.receivedAt + confirm.timeout_seconds * 1000 - Date.now()) / 1000)),
  );
  // Thu gọn nội dung hành động: diff/lệnh dài chiếm nhiều chỗ trong luồng chat,
  // nhất là sau khi đã duyệt xong. `null` = chưa can thiệp tay — khi đó thẻ tự
  // thu gọn ngay khi được giải quyết, bấm tiêu đề để xem lại nguyên văn.
  const [manualCollapsed, setManualCollapsed] = useState<boolean | null>(null);

  useEffect(() => {
    const update = () => {
      const next = Math.max(
        0,
        Math.ceil((confirm.receivedAt + confirm.timeout_seconds * 1000 - Date.now()) / 1000),
      );
      setRemaining(next);
      if (next === 0 && confirm.resolution === "pending") onExpire(confirm.confirm_id);
    };
    update();
    const timer = window.setInterval(update, 1000);
    return () => window.clearInterval(timer);
  }, [confirm.confirm_id, confirm.receivedAt, confirm.resolution, confirm.timeout_seconds, onExpire]);

  const allowed = confirm.resolution === "allowed";
  const expired = confirm.resolution === "expired";
  const resolved = allowed || expired || confirm.resolution === "denied";
  const titleColor = allowed ? "text-live" : expired ? "text-ink-muted" : "";
  const status =
    confirm.resolution === "submitting"
      ? t("confirm.submitting")
      : resolved
        ? confirm.resolution === "allowed"
          ? t("confirm.allowed")
          : confirm.resolution === "denied"
            ? t("confirm.denied")
            : t("confirm.expired")
        : `${t("confirm.expires")} ${formatSeconds(remaining)}`;
  const riskClass = resolved
    ? "border-rule"
    : confirm.risk === "dangerous"
      ? "border-alert/30"
      : "border-need/30";
  const StatusIcon = resolved ? ShieldIcon : ShieldAlertIcon;
  const riskTextClass = confirm.risk === "dangerous" ? "text-alert" : "text-need";
  const riskDotClass = confirm.risk === "dangerous" ? "bg-alert" : "bg-need";
  const riskText = t(`confirm.risk.${confirm.risk}`);
  // Trạng thái sau khi giải quyết mang màu ngữ nghĩa: allowed = `--live` (xong),
  // denied/expired = mực mờ (đã đóng). Số đếm ngược dùng chữ số tabular để
  // không giật cột mỗi giây.
  const statusClass = resolved ? "text-ink-muted" : "";
  const collapsed = manualCollapsed ?? resolved;
  const firstPromptLine = confirm.prompt.split("\n")[0] ?? "";
  // (D50.1) Tiêu đề giải thích hành động: ưu tiên `purpose` do model viết theo
  // ngôn ngữ hệ thống; thu gọn khoảng trắng thừa. Thiếu thì rơi về nhãn suy từ
  // tool (dictionary) — chỉ là dự phòng, không phải rào chắn an toàn.
  const purpose = confirm.purpose?.trim().replace(/\s+/g, " ") ?? "";
  const title = purpose.length > 0 ? purpose : actionLabel(confirm.prompt, lang, t("confirm.title"));

  function decide(decision: DecisionDto) {
    if (confirm.resolution !== "pending" || remaining === 0) return;
    onDecision(decision);
  }

  return (
    <section
      className={`min-w-0 rounded-xl border bg-surface px-4 py-3 ${riskClass}`}
      role="alertdialog"
      aria-labelledby={`confirm-${confirm.confirm_id}`}
    >
      <div className="flex flex-wrap items-center justify-between gap-x-3 gap-y-2">
        {/* Nút thu gọn theo mẫu accordion (WAI-ARIA): nút nằm trong heading,
            `aria-expanded` báo trạng thái — không dùng phím tắt, không tự focus. */}
        <h2 id={`confirm-${confirm.confirm_id}`} className="flex min-w-0 items-center text-sm font-semibold">
          <button
            type="button"
            onClick={() => setManualCollapsed(!collapsed)}
            aria-expanded={!collapsed}
            title={collapsed ? t("confirm.expand") : t("confirm.collapse")}
            className="flex min-w-0 items-center gap-2 rounded-md text-left transition-colors hover:text-ink focus-visible:outline-ring"
          >
            <span
              className={`grid size-8 shrink-0 place-items-center rounded-lg bg-surface-raised ${resolved ? "text-ink-muted" : riskTextClass}`}
            >
              <StatusIcon className="size-4" aria-hidden="true" />
            </span>
            <ChevronDownIcon
              aria-hidden="true"
              className={`size-3.5 shrink-0 text-ink-muted transition-transform ${collapsed ? "-rotate-90" : ""}`}
            />
            <span className={`min-w-0 break-words ${titleColor}`}>{title}</span>
          </button>
        </h2>
        <span
          className={`inline-flex shrink-0 items-center gap-1.5 rounded-md bg-surface-raised px-2 py-1 text-xs font-medium ${riskTextClass}`}
        >
          <span aria-hidden="true" className={`size-1.5 rounded-md ${riskDotClass}`} />
          {riskText}
        </span>
      </div>
      {collapsed ? (
        // Dòng nhận diện gọn khi thu gọn: dòng đầu của prompt (lệnh/đường dẫn).
        // Nút quyết định và trạng thái vẫn hiện ở dưới — thẻ đang chờ thu gọn
        // bằng tay vẫn đủ để hành động.
        <p className="mt-1 truncate font-mono text-xs text-ink-muted" title={firstPromptLine}>
          {firstPromptLine}
        </p>
      ) : (
        <pre className="mt-3 whitespace-pre-wrap [overflow-wrap:anywhere] rounded-lg bg-surface-raised p-3 font-mono text-xs">
          {(() => {
            // (D27) Prompt có khối diff ⇒ tô màu từng dòng bằng <span> (React tự
            // escape, KHÔNG dangerouslySetInnerHTML — mục 12.3). Prompt thường
            // (run_shell…) giữ nguyên một text node. Key là offset ký tự của dòng
            // trong prompt — ổn định và duy nhất kể cả khi nội dung trùng nhau.
            const lines = confirm.prompt.split("\n");
            const diffStart = findDiffStart(lines);
            if (diffStart === -1) return confirm.prompt;
            let offset = 0;
            const items = lines.map((line) => {
              const item = { line, offset };
              offset += line.length + 1;
              return item;
            });
            return items.map((item, position) => {
              const kindClass = position >= diffStart ? diffLineClass(item.line) : null;
              const text = position < items.length - 1 ? `${item.line}\n` : item.line;
              return (
                <span key={item.offset} className={kindClass ?? undefined}>
                  {text}
                </span>
              );
            });
          })()}
        </pre>
      )}
      {allowed || expired ? (
        <span className="sr-only" role="status">
          {status}
        </span>
      ) : (
        <div className="mt-3 flex flex-wrap items-center justify-between gap-2 border-t border-rule pt-3">
          <span className={`hub-num text-xs font-medium ${statusClass}`} aria-live="polite">
            {status}
          </span>
          {!resolved ? (
            <div className="flex flex-wrap gap-2">
              <button
                type="button"
                onClick={() => decide("allow")}
                disabled={confirm.resolution === "submitting" || remaining === 0}
                className="rounded-md bg-brand px-3 py-1.5 text-xs font-medium text-brand-ink hover:bg-brand-strong disabled:opacity-50"
              >
                {t("confirm.allow")}
              </button>
              {confirm.allow_session_option && confirm.risk !== "dangerous" ? (
                <button
                  type="button"
                  onClick={() => decide("allow_in_session")}
                  disabled={confirm.resolution === "submitting" || remaining === 0}
                  className="rounded-md border border-brand px-3 py-1.5 text-xs font-medium text-brand hover:bg-brand-wash disabled:opacity-50"
                >
                  {t("confirm.allowSession")}
                </button>
              ) : null}
              {/* (D32) "Luôn cho phép (project)": bền vững theo project, sống qua restart.
                Server đã chặn Dangerous + deny-list + untrusted sóng, UI chỉ ẩn khi
                server báo không được phép. */}
              {confirm.allow_project_option && confirm.risk !== "dangerous" ? (
                <button
                  type="button"
                  onClick={() => decide("allow_in_project")}
                  disabled={confirm.resolution === "submitting" || remaining === 0}
                  className="rounded-md border border-brand px-3 py-1.5 text-xs font-medium text-brand hover:bg-brand-wash disabled:opacity-50"
                >
                  {t("confirm.allowProject")}
                </button>
              ) : null}
              <button
                type="button"
                onClick={() => decide("deny")}
                disabled={confirm.resolution === "submitting" || remaining === 0}
                className="rounded-md border border-border px-3 py-1.5 text-xs font-medium hover:bg-surface-hover disabled:opacity-50"
              >
                {t("confirm.deny")}
              </button>
            </div>
          ) : null}
        </div>
      )}
    </section>
  );
}
