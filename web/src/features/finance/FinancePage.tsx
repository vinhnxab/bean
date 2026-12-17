import { useState } from "react";

import { PageShell } from "@/components/ui/Page";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { useI18n } from "@/i18n";
import { AgingPanel } from "./AgingPanel";
import { CatalogPanel } from "./CatalogPanel";
import { InvoicesPanel } from "./InvoicesPanel";
import { JournalPanel } from "./JournalPanel";
import { PendingPanel } from "./PendingPanel";
import { ReportsPanel } from "./ReportsPanel";

/** Các tab của màn Kế toán — thứ tự theo tần suất dùng trong ngày. */
const TABS = ["pending", "journal", "invoices", "aging", "reports", "catalog"] as const;
type FinanceTab = (typeof TABS)[number];

/**
 * Trang **Kế toán** (M41): sổ nhật ký, hóa đơn chứng từ, báo cáo và danh mục —
 * quản lý từ UI những gì agent nhập qua tool `finance_*`.
 *
 * # Quy ước hiển thị
 *
 * - Dữ liệu kế toán là **bằng chứng sổ sách**: dòng bút toán luôn hiện nguyên
 *   vẹn, không gộp; số tiền quy VND là bất biến đã lưu (`amount_base_minor`).
 * - Mọi quyết định sổ sách (đăng sổ, chốt kỳ) là hành động của **người đăng
 *   nhập**, luôn qua step-up mật khẩu — agent không có đường này (D38.3).
 * - Trang không cuộn (AGENTS.md 12.1): PageShell `flex min-h-0 flex-col` → khung
 *   cha `flex-1 min-h-0 max-h-[calc(100svh_-_16rem)]` → mỗi Panel `flex max-h-…`
 *   `flex-col` → khung danh sách `min-h-0 flex-1 overflow-y-auto`.
 */
export function FinancePage() {
  const { t } = useI18n();
  const [tab, setTab] = useState<FinanceTab>("pending");

  return (
    <PageShell title={t("finance.title")} description={t("finance.desc")} className="flex min-h-0 flex-col">
      <div className="flex min-h-0 flex-1 flex-col max-h-[calc(100svh_-_16rem)]">
        <Tabs
          value={tab}
          onValueChange={(value) => setTab(value as FinanceTab)}
          className="flex min-h-0 flex-1 flex-col"
        >
          {/* Tab bar cố định trên cùng — chỉ khung dưới cuộn. */}
          <TabsList className="shrink-0 self-start">
            {TABS.map((value) => (
              <TabsTrigger key={value} value={value}>
                {t(`finance.tab.${value}`)}
              </TabsTrigger>
            ))}
          </TabsList>
          <TabsContent value="pending" className="flex min-h-0 flex-1 flex-col">
            <PendingPanel />
          </TabsContent>
          <TabsContent value="journal" className="flex min-h-0 flex-1 flex-col">
            <JournalPanel />
          </TabsContent>
          <TabsContent value="invoices" className="flex min-h-0 flex-1 flex-col">
            <InvoicesPanel />
          </TabsContent>
          <TabsContent value="aging" className="flex min-h-0 flex-1 flex-col">
            <AgingPanel />
          </TabsContent>
          <TabsContent value="reports" className="flex min-h-0 flex-1 flex-col">
            <ReportsPanel />
          </TabsContent>
          <TabsContent value="catalog" className="flex min-h-0 flex-1 flex-col">
            <CatalogPanel />
          </TabsContent>
        </Tabs>
      </div>
    </PageShell>
  );
}
