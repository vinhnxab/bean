import { BeanAvatar } from "@/components/brand/BeanAvatar";
import { useAgentMode } from "@/features/agent-mode/queries";
import { ConfirmQueue } from "@/features/hub/ConfirmQueue";
import { Topology } from "@/features/hub/Topology";
import { useI18n } from "@/i18n";

/**
 * Trang chủ — Dashboard: sơ đồ tổ chức agent + hàng đợi xác nhận.
 *
 * Topology đọc dữ liệu thật từ `/api/agents` (status/relation do backend suy
 * từ RBAC); số liệu đo lường nằm ở `DashboardSidebar` — không widget nào trên
 * trang này bịa dữ liệu.
 */
export function HubPage() {
  const { t } = useI18n();
  const mode = useAgentMode();

  return (
    <div className="relative mx-auto w-full max-w-7xl flex-1 px-4 py-6 sm:px-6 md:pb-10">
      {/* Holo grid background */}
      <div aria-hidden="true" className="holo-grid-bg pointer-events-none absolute inset-x-0 top-0 h-80" />

      <div className="relative space-y-6">
        <h1 className="sr-only">{t("hub.title")}</h1>

        {/* Main Content */}
        <div className="space-y-4">
          {mode.data === "single" ? (
            <section className="glass flex items-center gap-4 rounded-2xl border border-border p-6">
              <BeanAvatar size={48} title="Bean" />
              <div>
                <h2 className="text-lg font-semibold">Bean</h2>
                <p className="text-sm text-muted-foreground">{t("agentMode.singleDescription")}</p>
              </div>
            </section>
          ) : (
            <Topology />
          )}
          <ConfirmQueue />
        </div>
      </div>
    </div>
  );
}
