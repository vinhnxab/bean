/**
 * Finance domain: accounts, entries, invoices, reports, budgets, FX rates (M41).
 */

import { requestJson, withQuery } from "@/api/core";
import type { FinanceAccountActiveRequest } from "@/api/generated/FinanceAccountActiveRequest";
import type { FinanceAccountActiveResponse } from "@/api/generated/FinanceAccountActiveResponse";
import type { FinanceAccountsListResponse } from "@/api/generated/FinanceAccountsListResponse";
import type { FinanceAccountUpsertRequest } from "@/api/generated/FinanceAccountUpsertRequest";
import type { FinanceAgingResponse } from "@/api/generated/FinanceAgingResponse";
import type { FinanceBudgetPutRequest } from "@/api/generated/FinanceBudgetPutRequest";
import type { FinanceBudgetPutResponse } from "@/api/generated/FinanceBudgetPutResponse";
import type { FinanceEntriesListResponse } from "@/api/generated/FinanceEntriesListResponse";
import type { FinanceEntryDecisionRequest } from "@/api/generated/FinanceEntryDecisionRequest";
import type { FinanceEntryDecisionResponse } from "@/api/generated/FinanceEntryDecisionResponse";
import type { FinanceEntryDraftRequest } from "@/api/generated/FinanceEntryDraftRequest";
import type { FinanceEntryDto } from "@/api/generated/FinanceEntryDto";
import type { FinanceFxRatePutRequest } from "@/api/generated/FinanceFxRatePutRequest";
import type { FinanceFxRatePutResponse } from "@/api/generated/FinanceFxRatePutResponse";
import type { FinanceFxRateResponse } from "@/api/generated/FinanceFxRateResponse";
import type { FinanceInvoiceCreateRequest } from "@/api/generated/FinanceInvoiceCreateRequest";
import type { FinanceInvoiceDto } from "@/api/generated/FinanceInvoiceDto";
import type { FinanceInvoiceStatusRequest } from "@/api/generated/FinanceInvoiceStatusRequest";
import type { FinanceInvoiceStatusResponse } from "@/api/generated/FinanceInvoiceStatusResponse";
import type { FinanceInvoicesListResponse } from "@/api/generated/FinanceInvoicesListResponse";
import type { FinancePeriodCloseResponse } from "@/api/generated/FinancePeriodCloseResponse";
import type { FinancePeriodsListResponse } from "@/api/generated/FinancePeriodsListResponse";
import type { FinanceReportResponse } from "@/api/generated/FinanceReportResponse";

export const financeApi = {
  /** Danh mục tài khoản, sort theo mã. */
  financeAccounts: (signal?: AbortSignal) =>
    requestJson<FinanceAccountsListResponse>("/api/finance/accounts", { signal }),

  /** Thêm/sửa một tài khoản (UPSERT theo mã, admin). */
  upsertFinanceAccount: (request: FinanceAccountUpsertRequest) =>
    requestJson<FinanceAccountActiveResponse>("/api/finance/accounts", {
      method: "PUT",
      body: request,
    }),

  /** Bật/tắt nhận bút toán của một tài khoản. */
  setFinanceAccountActive: (code: string, request: FinanceAccountActiveRequest) =>
    requestJson<FinanceAccountActiveResponse>(`/api/finance/accounts/${encodeURIComponent(code)}/active`, {
      method: "PUT",
      body: request,
    }),

  /** Sổ nhật ký, mới nhất trước; bỏ `status` = tất cả. */
  financeEntries: (status: string | null, limit: number | null, signal?: AbortSignal) =>
    requestJson<FinanceEntriesListResponse>(withQuery("/api/finance/entries", { status, limit }), { signal }),

  /** Tạo bút toán NHÁP (chưa vào sổ cái). Lệch Nợ/Có bị từ chối 422. */
  createFinanceEntry: (request: FinanceEntryDraftRequest) =>
    requestJson<FinanceEntryDto>("/api/finance/entries", { method: "POST", body: request }),

  /**
   * Đăng sổ/bỏ một bút toán nháp — step-up mật khẩu (D38.3): con đường duy nhất
   * draft → posted, quyết định của người đăng nhập.
   */
  decideFinanceEntry: (id: number, action: "approve" | "reject", request: FinanceEntryDecisionRequest) =>
    requestJson<FinanceEntryDecisionResponse>(`/api/finance/entries/${id}/${action}`, {
      method: "POST",
      body: request,
    }),

  /** Sổ hóa đơn, mới nhất trước. */
  financeInvoices: (limit: number | null, signal?: AbortSignal) =>
    requestJson<FinanceInvoicesListResponse>(withQuery("/api/finance/invoices", { limit }), {
      signal,
    }),

  /** Nhập một hóa đơn chứng từ. Trùng (kind, symbol, number) bị từ chối. */
  createFinanceInvoice: (request: FinanceInvoiceCreateRequest) =>
    requestJson<FinanceInvoiceDto>("/api/finance/invoices", { method: "POST", body: request }),

  /** Đổi trạng thái thanh toán hóa đơn (`unpaid` | `paid` | `void`). */
  setFinanceInvoiceStatus: (id: number, request: FinanceInvoiceStatusRequest) =>
    requestJson<FinanceInvoiceStatusResponse>(`/api/finance/invoices/${id}`, {
      method: "PATCH",
      body: request,
    }),

  /** Báo cáo theo kỳ — chỉ tính bút toán đã đăng sổ. */
  financeReport: (kind: string, period: string, signal?: AbortSignal) =>
    requestJson<FinanceReportResponse>(
      withQuery(`/api/finance/reports/${encodeURIComponent(kind)}`, { period }),
      { signal },
    ),

  /** Công nợ phải thu/phải trả (D38.9) — hóa đơn unpaid, tính lại mỗi lần gọi. */
  financeAging: (signal?: AbortSignal) => requestJson<FinanceAgingResponse>("/api/finance/aging", { signal }),

  /** Ghi hạn mức ngân sách một kỳ/tài khoản (UPSERT). */
  putFinanceBudget: (request: FinanceBudgetPutRequest) =>
    requestJson<FinanceBudgetPutResponse>("/api/finance/budgets", {
      method: "PUT",
      body: request,
    }),

  /** Tra tỷ giá một ngày (tự hoán ngày gần nhất); `rate` rỗng = chưa đặt. */
  financeFxRate: (currency: string, date: string, signal?: AbortSignal) =>
    requestJson<FinanceFxRateResponse>(withQuery("/api/finance/fx", { currency, date }), { signal }),

  /** Ghi tỷ giá một ngày (UPSERT, admin). */
  putFinanceFxRate: (request: FinanceFxRatePutRequest) =>
    requestJson<FinanceFxRatePutResponse>("/api/finance/fx", { method: "PUT", body: request }),

  /** Danh sách kỳ kế toán, tăng dần. */
  financePeriods: (signal?: AbortSignal) =>
    requestJson<FinancePeriodsListResponse>("/api/finance/periods", { signal }),

  /** Chốt kỳ — admin + step-up mật khẩu. Kỳ đã chốt không nhận bút toán mới. */
  closeFinancePeriod: (period: string, password: string) =>
    requestJson<FinancePeriodCloseResponse>(`/api/finance/periods/${period}/close`, {
      method: "POST",
      body: { password },
    }),
};
