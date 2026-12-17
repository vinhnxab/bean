import { useState } from "react";

import { PageShell } from "@/components/ui/Page";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { useI18n } from "@/i18n";
import { CheckInvoicesPanel } from "./CheckInvoicesPanel";
import { DeadlinesPanel } from "./DeadlinesPanel";
import { DocumentsPanel } from "./DocumentsPanel";

/** Các tab của màn Pháp lý — thứ tự theo vòng đời: sổ → hạn → kiểm tra. */
const TABS = ["documents", "deadlines", "checkInvoices"] as const;
type LegalTab = (typeof TABS)[number];

/**
 * Trang **Pháp lý** (M42): sổ hồ sơ pháp lý, hạn kê khai/nộp thuế và kiểm tra
 * hình thức hóa đơn.
 *
 * # Quy ước hiển thị
 *
 * - Hồ sơ pháp lý là **bằng chứng**: không có đường xoá, kết vòng đời chỉ là đổi
 *   trạng thái; duyệt nháp là hành động của **người đăng nhập**, luôn qua
 *   step-up mật khẩu — agent không có đường này (D39.3).
 * - Hạn kê khai và kết quả kiểm hóa đơn là **tham khảo**, không thay cơ quan
 *   thuế/tư vấn pháp lý — ghi rõ trong mô tả trang.
 * - Trang không cuộn (AGENTS.md 12.1): PageShell `flex min-h-0 flex-col` → khung
 *   cha `flex-1 min-h-0 max-h-[calc(100svh_-_16rem)]` → mỗi Panel `flex max-h-…`
 *   `flex-col` → khung danh sách `min-h-0 flex-1 overflow-y-auto`.
 */
export function LegalPage() {
  const { t } = useI18n();
  const [tab, setTab] = useState<LegalTab>("documents");

  return (
    <PageShell title={t("legal.title")} description={t("legal.desc")} className="flex min-h-0 flex-col">
      <div className="flex min-h-0 flex-1 flex-col max-h-[calc(100svh_-_16rem)]">
        <Tabs
          value={tab}
          onValueChange={(value) => setTab(value as LegalTab)}
          className="flex min-h-0 flex-1 flex-col"
        >
          {/* Tab bar cố định trên cùng — chỉ khung dưới cuộn. */}
          <TabsList className="shrink-0 self-start">
            {TABS.map((value) => (
              <TabsTrigger key={value} value={value}>
                {t(`legal.tab.${value}`)}
              </TabsTrigger>
            ))}
          </TabsList>
          <TabsContent value="documents" className="flex min-h-0 flex-1 flex-col">
            <DocumentsPanel />
          </TabsContent>
          <TabsContent value="deadlines" className="flex min-h-0 flex-1 flex-col">
            <DeadlinesPanel />
          </TabsContent>
          <TabsContent value="checkInvoices" className="flex min-h-0 flex-1 flex-col">
            <CheckInvoicesPanel />
          </TabsContent>
        </Tabs>
      </div>
    </PageShell>
  );
}
