"use client";

import { HelpHint } from "@/components/HelpHint";
import { Panel } from "@/components/ui/Page";
import { useSecrets } from "@/features/settings/queries";
import { SecretField } from "@/features/settings/SecretField";
import { useI18n } from "@/i18n";

/**
 * Mục **Tích hợp** — các khoá secret cho dịch vụ tích hợp (billing, marketing).
 * Không có endpoint kiểm tra kết nối cho nhóm này: chỉ quản lý `secrets.env`.
 */
export function IntegrationsPanel() {
  const { t } = useI18n();
  const { data: secrets } = useSecrets();

  const billingSlot = secrets?.slots.find((slot) => slot.name === "BILLING_API_KEY");
  const marketingSlot = secrets?.slots.find((slot) => slot.name === "MARKETING_API_KEY");
  // Khoá MCP server ([[mcp_servers]].inherit_env) — slot động theo cấu hình, mỗi slot
  // có `label` dạng "mcp: <tên server>" do backend sinh, không hardcode tên biến.
  const mcpSlots = (secrets?.slots ?? []).filter((slot) => slot.group === "mcp");

  return (
    <Panel>
      <div className="flex items-center gap-1.5">
        <h2 className="font-semibold">{t("settings.section.integrations")}</h2>
        <HelpHint
          title={t("settings.section.integrations")}
          text={t("settings.section.integrationsDescription")}
        />
      </div>
      <p className="mt-3 text-sm text-muted-foreground">{t("integrations.intro")}</p>

      {billingSlot ? (
        <>
          <h3 className="mt-5 mb-2 text-sm font-medium">{t("integrations.billing")}</h3>
          <SecretField slot={billingSlot} />
        </>
      ) : null}
      {marketingSlot ? (
        <>
          <h3 className="mt-5 mb-2 text-sm font-medium">{t("integrations.marketing")}</h3>
          <SecretField slot={marketingSlot} />
        </>
      ) : null}
      {mcpSlots.length > 0 ? (
        <>
          <h3 className="mt-5 mb-2 text-sm font-medium">{t("integrations.mcp")}</h3>
          {mcpSlots.map((slot) => (
            <div key={slot.name} className="mb-2">
              <p className="mb-1 text-xs text-muted-foreground">{slot.label}</p>
              <SecretField slot={slot} />
            </div>
          ))}
        </>
      ) : null}
    </Panel>
  );
}
