import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import type { AuthMeResponse, LoginRequest } from "@/api/bindings";
import type { WorkTaskListQuery } from "@/api/client";
import { api } from "@/api/client";

export type AuthUser = AuthMeResponse;

export const queryKeys = {
  auth: ["auth", "me"] as const,
  /** Prefix dùng để invalidate mọi biến thể danh sách session. */
  sessions: ["sessions"] as const,
  sessionList: (q: string, archived: boolean) => ["sessions", { q, archived }] as const,
  messages: (sessionId: number) => ["messages", sessionId] as const,
  /** Mức dùng context của phiên — chỉ báo "còn bao nhiêu" trên composer. */
  contextUsage: (sessionId: number) => ["context-usage", sessionId] as const,
  memoryFiles: ["memory-files"] as const,
  memoryFile: (name: string) => ["memory-files", name] as const,
  memories: (q: string) => ["memories", { q }] as const,
  skills: ["skills"] as const,
  skill: (name: string) => ["skills", name] as const,
  skillDrafts: ["skills", "drafts"] as const,
  tasks: ["tasks"] as const,
  audit: ["audit"] as const,
  /**
   * Nguồn cấp 5 dòng audit đầu cho widget HUB. Tách khoá khỏi `audit` vì hai
   * chỗ dùng hai kiểu query khác nhau trên cùng endpoint: màn Audit cần phân
   * trang vô hạn, HUB chỉ cần một trang đầu. Dùng chung khoá sẽ khiến React
   * Query phải chọn giữa `InfiniteData` và mảng phẳng — nguồn của lỗi dữ liệu
   * kiểu "lần nào cũng rỗng ở trang 2".
   */
  auditFeed: ["audit", "feed"] as const,
  status: ["status"] as const,
  /** Báo cáo agent đã lọc RBAC ở server — không lọc lại ở client. */
  agents: ["agents"] as const,
  /** Danh sách tool (cũng đã lọc RBAC ở server). */
  tools: ["tools"] as const,
  /** Allowlist "Luôn cho phép (project)" (D32) — sống qua restart. */
  projectAllows: ["project-allows"] as const,
  /** MCP server đã khai báo + trạng thái suy ra từ registry. */
  mcp: ["mcp"] as const,
  /** Token theo ngày — `days` là một phần của khoá vì đáp án khác nhau theo nó. */
  usage: (days: number) => ["usage", { days }] as const,
  /** Cấu hình runtime đã khử secret. */
  system: ["system"] as const,
  /** Cấu hình LLM runtime — cùng nguồn với lệnh `/model`. */
  llmConfig: ["llm-config"] as const,
  /** Bảng thiết lập thống nhất (M29) — schema + giá trị hiệu lực, không secret. */
  settings: ["settings"] as const,
  /** Trạng thái LAN access (D21.x) — chế độ, IP LAN dò được, cổng, URL. */
  lanAccess: ["lan-access"] as const,
  /** Trạng thái host mode (D22.2) — mode đĩa vs đang chạy, cần mật khẩu OS không. */
  hostMode: ["host-mode"] as const,
  /** Bảng role RBAC + map gán identity (M38) — đọc từ đĩa, không secret. */
  roles: ["roles"] as const,
  /** Secret slot (M29) — chỉ cờ `set`/`source`, không giá trị nên cache được. */
  secrets: ["secrets"] as const,
  /** Trạng thái Web Push + danh sách subscription đã đăng ký (admin). */
  pushStatus: ["push-status"] as const,
  /**
   * Phần cứng (M39) — khoá **riêng**, không dùng chung với màn khác (K26):
   * snapshot/history/alerts là ba query khác biệt trên ba endpoint khác nhau,
   * invalidate tiền tố `hardware` là đánh trúng cả ba.
   */
  hardware: ["hardware"] as const,
  hardwareHistory: (metric: string, minutes: number, scope?: string | null) =>
    ["hardware", "history", { metric, minutes, scope: scope ?? null }] as const,
  hardwareAlerts: ["hardware", "alerts"] as const,
  // Bean World — bảng công việc `Project → Task → Note` dùng chung với agent
  // (tool `work_*`). Invalidate tiền tố `work` là đánh trúng cả ba khoá dưới.
  work: ["work"] as const,
  workProjects: ["work", "projects"] as const,
  /** Khoá kèm bộ lọc màn đang chọn — đổi filter là query riêng, không trộn cache. */
  workTasks: (filter: WorkTaskListQuery) => ["work", "tasks", filter] as const,
  workNotes: (taskId: number) => ["work", "tasks", taskId, "notes"] as const,
  // Editor workspace (pha 1): danh sách file + nội dung từng file. Khoá nội dung
  // kèm path nên mở file khác là query riêng; lưu xong invalidate cả hai tiền tố.
  workspaceFiles: ["workspace-files"] as const,
  workspaceFile: (path: string) => ["workspace-files", path] as const,
  // Kế toán (M41) — invalidate tiền tố `finance` là đánh trúng mọi query của
  // màn này: đăng sổ một bút toán làm đổi cả sổ nhật ký lẫn báo cáo.
  finance: ["finance"] as const,
  financeAccounts: ["finance", "accounts"] as const,
  financeEntries: (status: string | null) => ["finance", "entries", { status }] as const,
  financeInvoices: ["finance", "invoices"] as const,
  financeReport: (kind: string, period: string) => ["finance", "reports", kind, period] as const,
  financeAging: ["finance", "aging"] as const,
  financeFx: (currency: string, date: string) => ["finance", "fx", currency, date] as const,
  financePeriods: ["finance", "periods"] as const,
  /** Danh sách camera đã cấu hình trong bean-streamer (cameras.toml, D33.10). */
  streamerCameras: ["streamer-cameras"] as const,
};

export function useAuth() {
  return useQuery({
    queryKey: queryKeys.auth,
    queryFn: ({ signal }) => api.me(signal),
    retry: false,
    staleTime: 30_000,
  });
}

export function useLogin() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (request: LoginRequest) => api.login(request),
    onSuccess: (user) => queryClient.setQueryData(queryKeys.auth, user),
  });
}

export function useLogout() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: () => api.logout(),
    onSuccess: () => queryClient.clear(),
  });
}
