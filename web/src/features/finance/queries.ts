import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";

import { api } from "@/api/client";
import { queryKeys } from "@/features/auth/queries";

/**
 * Hooks TanStack Query của màn Kế toán (M41) — mọi endpoint `/api/finance/*`.
 *
 * # Quy ước
 *
 * - Dữ liệu đọc luôn lấy qua query với khoá `queryKeys.finance*`; sau mutation
 *   thành công thì invalidate **toàn bộ tiền tố `finance`**: đăng sổ một bút
 *   toán làm đổi cả sổ nhật ký lẫn báo cáo, tách lẻ dễ sót.
 * - Lỗi API giữ nguyên `{code, message}` từ `ApiRequestError` — component hiển
 *   thị `message` (đã tiếng Việt từ backend: lệch Nợ/Có, kỳ đã chốt…).
 * - Mật khẩu step-up chỉ đi qua tham số mutation, KHÔNG bao giờ nằm trong query
 *   key hay cache (mục 15.6).
 */

/** Loại báo cáo chọn được — khớp enum phía server (`rest_finance.rs`). */
export const FINANCE_REPORT_KINDS = ["trial_balance", "pnl", "budget"] as const;
export type FinanceReportKind = (typeof FINANCE_REPORT_KINDS)[number];

/** Bộ lọc trạng thái của sổ nhật ký. */
export const FINANCE_ENTRY_STATUSES = ["all", "draft", "posted"] as const;
export type FinanceEntryStatusFilter = (typeof FINANCE_ENTRY_STATUSES)[number];

/** Danh mục tài khoản. */
export function useFinanceAccounts(enabled = true) {
  return useQuery({
    queryKey: queryKeys.financeAccounts,
    queryFn: ({ signal }) => api.financeAccounts(signal),
    enabled,
  });
}

/** Sổ nhật ký theo bộ lọc trạng thái (`all` = không gửi `status`). */
export function useFinanceEntries(status: FinanceEntryStatusFilter, enabled = true) {
  return useQuery({
    queryKey: queryKeys.financeEntries(status === "all" ? null : status),
    queryFn: ({ signal }) => api.financeEntries(status === "all" ? null : status, null, signal),
    enabled,
  });
}

/** Sổ hóa đơn. */
export function useFinanceInvoices(enabled = true) {
  return useQuery({
    queryKey: queryKeys.financeInvoices,
    queryFn: ({ signal }) => api.financeInvoices(null, signal),
    enabled,
  });
}

/** Báo cáo một kỳ — chỉ bật khi period hợp lệ (form mới mở chưa có kỳ). */
export function useFinanceReport(kind: FinanceReportKind, period: string, enabled = true) {
  return useQuery({
    queryKey: queryKeys.financeReport(kind, period),
    queryFn: ({ signal }) => api.financeReport(kind, period, signal),
    enabled: enabled && period !== "",
  });
}

/** Công nợ phải thu/phải trả (hardening M41, D38.9) — hóa đơn unpaid. */
export function useFinanceAging(enabled = true) {
  return useQuery({
    queryKey: queryKeys.financeAging,
    queryFn: ({ signal }) => api.financeAging(signal),
    enabled,
  });
}

/** Tỷ giá một ngày; `rate` rỗng = chưa đặt (bút toán USD sẽ bị từ chối). */
export function useFinanceFxRate(currency: string, date: string, enabled = true) {
  return useQuery({
    queryKey: queryKeys.financeFx(currency, date),
    queryFn: ({ signal }) => api.financeFxRate(currency, date, signal),
    enabled: enabled && date !== "",
  });
}

/** Danh sách kỳ kế toán. */
export function useFinancePeriods(enabled = true) {
  return useQuery({
    queryKey: queryKeys.financePeriods,
    queryFn: ({ signal }) => api.financePeriods(signal),
    enabled,
  });
}

/**
 * Mutation gốc của feature: gọi xong thì invalidate mọi query `finance` —
 * đơn giản và không bao giờ sót dữ liệu cũ (dữ liệu kế toán phải nhất quán).
 */
function useFinanceInvalidate() {
  const queryClient = useQueryClient();
  return () => queryClient.invalidateQueries({ queryKey: queryKeys.finance });
}

/** Tạo bút toán nháp (tag finance-write). */
export function useCreateFinanceEntry() {
  const invalidate = useFinanceInvalidate();
  return useMutation({
    mutationFn: (request: Parameters<typeof api.createFinanceEntry>[0]) => api.createFinanceEntry(request),
    onSuccess: () => invalidate(),
  });
}

/** Đăng sổ/bỏ một bút toán nháp — step-up mật khẩu, quyết định của người dùng. */
export function useDecideFinanceEntry() {
  const invalidate = useFinanceInvalidate();
  return useMutation({
    mutationFn: (input: { id: number; action: "approve" | "reject"; password: string }) =>
      api.decideFinanceEntry(input.id, input.action, { password: input.password }),
    onSuccess: () => invalidate(),
  });
}

/** Nhập một hóa đơn chứng từ. */
export function useCreateFinanceInvoice() {
  const invalidate = useFinanceInvalidate();
  return useMutation({
    mutationFn: (request: Parameters<typeof api.createFinanceInvoice>[0]) =>
      api.createFinanceInvoice(request),
    onSuccess: () => invalidate(),
  });
}

/** Đổi trạng thái thanh toán hóa đơn. */
export function useSetInvoiceStatus() {
  const invalidate = useFinanceInvalidate();
  return useMutation({
    mutationFn: (input: { id: number; status: "unpaid" | "paid" | "void" }) =>
      api.setFinanceInvoiceStatus(input.id, { status: input.status }),
    onSuccess: () => invalidate(),
  });
}

/** Thêm/sửa tài khoản (admin). */
export function useUpsertFinanceAccount() {
  const invalidate = useFinanceInvalidate();
  return useMutation({
    mutationFn: (request: Parameters<typeof api.upsertFinanceAccount>[0]) =>
      api.upsertFinanceAccount(request),
    onSuccess: () => invalidate(),
  });
}

/** Bật/tắt nhận bút toán của một tài khoản. */
export function useSetFinanceAccountActive() {
  const invalidate = useFinanceInvalidate();
  return useMutation({
    mutationFn: (input: { code: string; active: boolean }) =>
      api.setFinanceAccountActive(input.code, { active: input.active }),
    onSuccess: () => invalidate(),
  });
}

/** Ghi hạn mức ngân sách một kỳ/tài khoản. */
export function usePutFinanceBudget() {
  const invalidate = useFinanceInvalidate();
  return useMutation({
    mutationFn: (request: Parameters<typeof api.putFinanceBudget>[0]) => api.putFinanceBudget(request),
    onSuccess: () => invalidate(),
  });
}

/** Ghi tỷ giá một ngày (admin). */
export function usePutFinanceFxRate() {
  const invalidate = useFinanceInvalidate();
  return useMutation({
    mutationFn: (request: Parameters<typeof api.putFinanceFxRate>[0]) => api.putFinanceFxRate(request),
    onSuccess: () => invalidate(),
  });
}

/** Chốt kỳ — admin + step-up mật khẩu. */
export function useCloseFinancePeriod() {
  const invalidate = useFinanceInvalidate();
  return useMutation({
    mutationFn: (input: { period: string; password: string }) =>
      api.closeFinancePeriod(input.period, input.password),
    onSuccess: () => invalidate(),
  });
}

/** Lấy `message` tiếng Việt từ lỗi API để hiển thị cho người dùng. */
export function financeErrorMessage(error: unknown): string | null {
  return error instanceof Error && error.message !== "" ? error.message : null;
}
