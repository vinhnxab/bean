import { useState } from "react";

import { PageShell } from "@/components/ui/Page";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { useI18n } from "@/i18n";
import { ContactsPanel } from "./ContactsPanel";
import { FollowupsPanel } from "./FollowupsPanel";

/** Các tab của màn CRM — thứ tự theo nhịp làm việc: tra sổ → việc đến hạn. */
const TABS = ["contacts", "followups"] as const;
type CrmTab = (typeof TABS)[number];

/**
 * Trang **CRM giai đoạn 1** (M43, D40): danh bạ + lần tiếp xúc, việc follow-up
 * đến hạn.
 *
 * # Quy ước hiển thị
 *
 * - Danh bạ khách là **dữ liệu của công ty**: không có đường xoá, "gỡ" chỉ là
 *   lưu trữ (archived) qua step-up mật khẩu — hành động của người đăng nhập
 *   (D40). Không có nút liệt kê toàn bộ danh bạ khi thiếu từ khóa.
 * - Nội dung ghi chú/tóm tắt từ khách là **dữ liệu không tin cậy**: hiển thị
 *   dạng văn bản thuần, không render HTML (mục 12.3).
 * - Trang không cuộn (AGENTS.md 12.1): PageShell `flex min-h-0 flex-col` → khung
 *   cha `flex-1 min-h-0 max-h-[calc(100svh_-_16rem)]` → mỗi Panel `flex max-h-…`
 *   `flex-col` → khung danh sách `min-h-0 flex-1 overflow-y-auto`.
 */
export function CrmPage() {
  const { t } = useI18n();
  const [tab, setTab] = useState<CrmTab>("contacts");

  return (
    <PageShell title={t("crm.title")} description={t("crm.desc")} className="flex min-h-0 flex-col">
      <div className="flex min-h-0 flex-1 flex-col max-h-[calc(100svh_-_16rem)]">
        <Tabs
          value={tab}
          onValueChange={(value) => setTab(value as CrmTab)}
          className="flex min-h-0 flex-1 flex-col"
        >
          {/* Tab bar cố định trên cùng — chỉ khung dưới cuộn. */}
          <TabsList className="shrink-0 self-start">
            {TABS.map((value) => (
              <TabsTrigger key={value} value={value}>
                {t(`crm.tab.${value}`)}
              </TabsTrigger>
            ))}
          </TabsList>
          <TabsContent value="contacts" className="flex min-h-0 flex-1 flex-col">
            <ContactsPanel />
          </TabsContent>
          <TabsContent value="followups" className="flex min-h-0 flex-1 flex-col">
            <FollowupsPanel />
          </TabsContent>
        </Tabs>
      </div>
    </PageShell>
  );
}
