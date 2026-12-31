import { Volume2Icon, VolumeXIcon } from "lucide-react";

import { setFreehandEnabled, useFreehandEnabled } from "@/features/chat/freehand";
import { useI18n } from "@/i18n";

export function FreehandButton() {
  const { t } = useI18n();
  const enabled = useFreehandEnabled();
  const Icon = enabled ? Volume2Icon : VolumeXIcon;

  return (
    <button
      type="button"
      aria-label={t("voice.freehand")}
      aria-pressed={enabled}
      title={t(enabled ? "voice.freehandDisable" : "voice.freehandEnable")}
      onClick={() => setFreehandEnabled(!enabled)}
      className="flex size-8 shrink-0 items-center justify-center rounded-full text-muted-foreground transition-colors hover:bg-surface-hover hover:text-ink aria-pressed:bg-brand-wash aria-pressed:text-brand"
    >
      <Icon className="size-4" aria-hidden="true" />
    </button>
  );
}
