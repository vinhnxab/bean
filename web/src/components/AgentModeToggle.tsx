import { useAgentMode, useSetAgentMode } from "@/features/agent-mode/queries";
import { useI18n } from "@/i18n";

export function AgentModeToggle() {
  const { t } = useI18n();
  const mode = useAgentMode();
  const update = useSetAgentMode();

  if (!mode.data) return null;

  return (
    <div className="relative shrink-0">
      <button
        type="button"
        role="switch"
        aria-label={t("agentMode.label")}
        aria-checked={mode.data === "multi"}
        disabled={update.isPending}
        className="rounded-lg border border-border px-2 py-1 text-xs font-medium hover:bg-accent disabled:opacity-50"
        onClick={() => update.mutate(mode.data === "multi" ? "single" : "multi")}
      >
        {t(mode.data === "multi" ? "agentMode.multi" : "agentMode.single")}
      </button>
      {update.isError && (
        <p
          role="alert"
          className="absolute right-0 top-full z-50 mt-1 w-48 rounded-lg border border-border bg-background p-2 text-xs"
        >
          {t("agentMode.updateError")}
        </p>
      )}
    </div>
  );
}
