import { PageShell } from "@/components/ui/Page";
import { useI18n } from "@/i18n";
import { SocialPostQueue } from "./SocialPostQueue";
import { useSocialAccounts } from "./useSocialAccounts";

/**
 * Trang **Marketing** — hàng đợi bài đăng mạng xã hội (M37 Phase 3).
 *
 * Sổ tài khoản mạng xã hội đã được tách ra mục **Cài đặt > Mạng xã hội**
 * (SocialAccountsPanel). Trang này chỉ còn bảng hàng đợi bài đăng: duyệt/xoá
 * bài đăng, mỗi bài cần step-up mật khẩu.
 */
export function MarketingPage() {
  const { t } = useI18n();
  const store = useSocialAccounts();

  return (
    <PageShell title={t("marketing.title")} description={t("marketing.desc")}>
      <SocialPostQueue accounts={store.accounts ?? []} />
    </PageShell>
  );
}
