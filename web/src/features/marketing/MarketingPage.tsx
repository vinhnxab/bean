import { useState } from "react";

import { PageShell } from "@/components/ui/Page";
import { useI18n } from "@/i18n";
import { CreatePostDialog } from "./CreatePostDialog";
import { SocialPostQueue } from "./SocialPostQueue";
import { useSocialAccounts } from "./useSocialAccounts";
import { WorkspaceDrafts } from "./WorkspaceDrafts";

/**
 * Trang **Marketing** — hàng đợi bài đăng mạng xã hội (M37 Phase 3) và nháp
 * agent trong workspace (M24/M48).
 *
 * Sổ tài khoản mạng xã hội đã được tách ra mục **Cài đặt > Mạng xã hội**
 * (SocialAccountsPanel). Trang này gồm hai panel: hàng đợi bài đăng (duyệt/xoá,
 * mỗi bài cần step-up mật khẩu) và nháp agent lưu qua `marketing_draft` — từ
 * nháp có thể tạo post draft, vẫn phải duyệt như mọi bài khác.
 */
export function MarketingPage() {
  const { t } = useI18n();
  const store = useSocialAccounts();
  // Nháp đang được đưa vào hộp thoại tạo post — hộp thoại chỉ mount khi có
  // prefill (không fetch posts trước khi người dùng bấm).
  const [prefill, setPrefill] = useState<{ name: string; text: string } | null>(null);

  return (
    <PageShell title={t("marketing.title")} description={t("marketing.desc")}>
      {/* Panel rỗng tự ẩn (queue/nháp), gap giữ khoảng cách đều khi cả hai cùng hiện. */}
      <div className="flex flex-col gap-6">
        <SocialPostQueue accounts={store.accounts ?? []} />
        <WorkspaceDrafts onCreatePost={(name, text) => setPrefill({ name, text })} />
      </div>
      {prefill !== null ? (
        <CreatePostDialog
          prefill={prefill}
          accounts={store.accounts ?? []}
          onClose={() => setPrefill(null)}
        />
      ) : null}
    </PageShell>
  );
}
