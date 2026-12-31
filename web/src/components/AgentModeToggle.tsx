import { UserIcon, UsersIcon } from "lucide-react";

import { useAgentMode, useSetAgentMode } from "@/features/agent-mode/queries";
import { useI18n } from "@/i18n";

export function AgentModeToggle() {
  const { t } = useI18n();
  const mode = useAgentMode();
  const update = useSetAgentMode();

  if (!mode.data) return null;

  const isMulti = mode.data === "multi";
  const ModeIcon = isMulti ? UsersIcon : UserIcon;

  return (
    <div className="relative shrink-0">
      <button
        type="button"
        role="switch"
        aria-label={t("agentMode.label")}
        aria-checked={isMulti}
        title={t(isMulti ? "agentMode.multi" : "agentMode.single")}
        disabled={update.isPending}
        className="flex size-8 items-center justify-center rounded-lg text-muted-foreground transition-colors hover:bg-accent hover:text-foreground aria-checked:bg-accent aria-checked:text-foreground disabled:opacity-50"
        onClick={() => update.mutate(isMulti ? "single" : "multi")}
      >
        <ModeIcon className="size-4" aria-hidden="true" />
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
