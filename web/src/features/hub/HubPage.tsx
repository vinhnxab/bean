import { ErrorState } from "@/components/ui/Page";
import { ConfirmQueue } from "@/features/hub/ConfirmQueue";
import { useAgents } from "@/features/hub/queries";
import { TopologySvg } from "@/features/hub/TopologySvg";
import { useI18n } from "@/i18n";

/**
 * Trang chủ — Dashboard với sơ đồ tô pô agent và hàng đợi xác nhận.
 */
export function HubPage() {
  const { t } = useI18n();
  const agents = useAgents();

  return (
    <div className="relative mx-auto w-full max-w-7xl flex-1 px-4 py-6 sm:px-6 md:pb-10">
      {/* Holo grid background */}
      <div aria-hidden="true" className="holo-grid-bg pointer-events-none absolute inset-x-0 top-0 h-80" />

      <div className="relative space-y-6">
        <h1 className="sr-only">{t("hub.title")}</h1>

        {/* Main Content */}
        {agents.isError ? (
          <ErrorState onRetry={() => void agents.refetch()} />
        ) : (
          <div className="space-y-4">
            <TopologySvg agents={agents.data?.agents ?? []} />
            <ConfirmQueue />
          </div>
        )}
      </div>
    </div>
  );
}
