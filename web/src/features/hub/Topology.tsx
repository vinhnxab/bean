import type { AgentReportDto } from "@/api/bindings";
import { BeanAvatar } from "@/components/brand/BeanAvatar";
import { HelpHint } from "@/components/HelpHint";
import { Badge, StatusDot } from "@/components/ui/badge";
import { statusTone } from "@/features/hub/queries";
import { useI18n } from "@/i18n";
import { cn } from "@/lib/utils";

/**
 * Node agent trong sơ đồ.
 *
 * Trạng thái nằm **trong chính node** (chấm + nhãn), không phải badge nhỏ ở góc:
 * "agent nào đang chờ bạn" là thông tin cần thấy ngay nhất màn hình.
 *
 * Nhận `animationIndex` để tính animation delay; không có index = không animation.
 */
function AgentNode({
  report,
  highlighted,
  animationIndex,
}: {
  report: AgentReportDto;
  highlighted: boolean;
  animationIndex?: number;
}) {
  const { t } = useI18n();
  const tone = statusTone(report.status);

  // Staggered animation delay (100ms per index)
  const animationDelay = animationIndex !== undefined ? `${animationIndex * 100}ms` : undefined;

  // Determine animation type by relation
  const getAnimationName = () => {
    switch (report.relation) {
      case "manages":
        return "agent-float";
      case "reviews":
        return "agent-pulse-scale";
      case "alerts_directly":
        return "agent-bounce-alert";
      default:
        return undefined;
    }
  };

  const animationName = getAnimationName();

  return (
    <div
      data-testid={`agent-node-${report.role}`}
      data-status={report.status}
      data-relation={report.relation}
      className={cn(
        "flex min-w-0 flex-col gap-1 rounded-md border bg-surface-raised px-3 py-2",
        highlighted ? "border-need" : "border-rule",
      )}
      style={
        animationName && animationDelay
          ? ({
              animation: `${animationName} var(--agent-animation-duration, 2s) ease-in-out infinite`,
              animationDelay,
            } as React.CSSProperties)
          : undefined
      }
    >
      <div className="flex items-center gap-2">
        <StatusDot tone={tone} />
        <span className="truncate text-sm font-medium">{report.role}</span>
        {report.summary ? (
          <HelpHint
            title={report.role}
            text={report.summary}
            label={t("hub.agent.helpAria", { role: report.role })}
            testId={`help-hint-${report.role}`}
          />
        ) : null}
      </div>
      <Badge tone={tone} className="self-start">
        {t(`hub.status.${report.status}`)}
      </Badge>
    </div>
  );
}

/**
 * Sơ đồ quan hệ giữa các agent — bố cục dọc (vertical stack) + flex-wrapped agents + staggered animations.
 *
 * # Cấu trúc từ trên xuống:
 *
 * * Manager ở trên
 * * Đường nối (line)
 * * Managed agents (flex-wrapped, animation: float)
 * * Mũi tên review (nếu có)
 * * Reviewers (flex-wrapped, animation: pulse-scale)
 * * Đường cảnh báo (nếu có)
 * * Watchmen (flex-wrapped, animation: bounce-alert)
 * * Đường cảnh báo
 * * You (target, animation: glow-pulse)
 */
export function Topology({ agents }: { agents: AgentReportDto[] }) {
  const { t } = useI18n();
  const managed = agents.filter((agent) => agent.relation === "manages");
  const reviewers = agents.filter((agent) => agent.relation === "reviews");
  const watchmen = agents.filter((agent) => agent.relation === "alerts_directly");
  const _hasWork = agents.some((agent) => agent.status !== "idle");

  const grid =
    agents.length === 0 ? null : (
      <div className="mt-6 flex flex-col gap-8">
        {/* Manager ở trên */}
        <div className="flex justify-center">
          <div className="max-w-xs rounded-md border border-rule px-4 py-3">
            <div className="flex items-center gap-2">
              <BeanAvatar size={28} title={t("hub.manager.name")} />
              <div className="min-w-0">
                <p className="truncate text-sm font-semibold">{t("hub.manager.name")}</p>
                <p className="truncate text-xs text-ink-muted">{t("hub.manager.role")}</p>
              </div>
            </div>
          </div>
        </div>

        {/* Lớp 1: Managed agents */}
        {managed.length > 0 && (
          <>
            <div className="flex justify-center">
              <div className="h-6 w-px bg-live opacity-50" />
            </div>
            <div className="flex flex-wrap justify-center gap-3 min-[900px]:gap-6">
              {managed.map((agent, idx) => (
                <AgentNode
                  key={agent.role}
                  report={agent}
                  highlighted={agent.status === "awaiting_you"}
                  animationIndex={idx}
                />
              ))}
            </div>
          </>
        )}

        {/* Lớp 2: Reviewers */}
        {reviewers.length > 0 && (
          <>
            <div className="flex justify-center gap-2">
              <span aria-hidden className="flex flex-col items-center">
                <span className="h-0 w-0 border-x-4 border-b-[5px] border-x-transparent border-b-ink-muted" />
                <span className="h-3 w-px bg-ink-muted" />
                <span className="h-0 w-0 border-x-4 border-t-[5px] border-x-transparent border-t-ink-muted" />
              </span>
              <p className="text-xs font-medium text-ink-muted uppercase tracking-wide">
                {t("hub.reviews.note")}
              </p>
            </div>
            <div className="flex flex-wrap justify-center gap-3 min-[900px]:gap-6">
              {reviewers.map((agent, idx) => (
                <AgentNode
                  key={agent.role}
                  report={agent}
                  highlighted={agent.status === "awaiting_you"}
                  animationIndex={idx}
                />
              ))}
            </div>
          </>
        )}

        {/* Lớp 3: Watchmen + You */}
        {watchmen.length > 0 && (
          <>
            <div className="flex justify-center border-t border-dashed border-alert pt-6">
              <div
                className="h-6 w-px"
                style={{
                  backgroundImage:
                    "repeating-linear-gradient(to bottom, var(--alert) 0 4px, transparent 4px 8px)",
                }}
              />
            </div>
            <div className="flex flex-wrap justify-center gap-3 min-[900px]:gap-6">
              {watchmen.map((agent, idx) => (
                <AgentNode
                  key={agent.role}
                  report={agent}
                  highlighted={agent.status === "awaiting_you"}
                  animationIndex={idx}
                />
              ))}
            </div>
            <div className="flex justify-center">
              <div
                className="h-6 w-px"
                style={{
                  backgroundImage:
                    "repeating-linear-gradient(to bottom, var(--alert) 0 4px, transparent 4px 8px)",
                }}
              />
            </div>
            <div
              className="flex justify-center"
              style={{
                animation: "agent-glow-pulse 2s ease-in-out infinite",
                animationDelay: `${watchmen.length * 100 + 100}ms`,
              }}
            >
              <div
                data-testid="hub-alert-target"
                className="flex flex-col items-center gap-1 rounded-md border border-alert bg-alert/5 px-4 py-2"
              >
                <p className="text-sm font-semibold text-alert">{t("hub.alerts.target")}</p>
                <p className="text-center text-xs text-ink-muted">{t("hub.alerts.note")}</p>
              </div>
            </div>
          </>
        )}

        {/* Keyframe animations */}
        <style>{`
          @keyframes agent-float {
            0%, 100% {
              transform: translateY(0px);
              opacity: 1;
            }
            50% {
              transform: translateY(-8px);
              opacity: 0.95;
            }
          }

          @keyframes agent-pulse-scale {
            0%, 100% {
              transform: scale(1);
              opacity: 1;
            }
            50% {
              transform: scale(1.05);
              opacity: 0.9;
            }
          }

          @keyframes agent-bounce-alert {
            0%, 100% {
              transform: translateX(0px);
              opacity: 1;
            }
            25% {
              transform: translateX(-6px);
            }
            75% {
              transform: translateX(6px);
            }
          }

          @keyframes agent-glow-pulse {
            0%, 100% {
              box-shadow: 0 0 0 0 rgba(239, 68, 68, 0.4);
            }
            50% {
              box-shadow: 0 0 0 8px rgba(239, 68, 68, 0);
            }
          }
        `}</style>
      </div>
    );

  return (
    <section
      aria-labelledby="hub-topology-title"
      data-testid="hub-topology"
      className="holo-panel rounded-md p-4 sm:p-5"
    >
      <div className="flex flex-wrap items-baseline justify-between gap-2">
        <h2 id="hub-topology-title" className="text-sm font-semibold">
          {t("hub.topology.title")}
        </h2>
        <p className="text-xs text-ink-muted">{t("hub.topology.hint")}</p>
      </div>
      {grid}
      {agents.length === 0 ? <TopologyEmpty /> : null}
    </section>
  );
}

/** Trạng thái rỗng là lời mời hành động, kèm mascot — không phải một dòng xám. */
function TopologyEmpty() {
  const { t } = useI18n();
  return (
    <div className="mt-4 flex flex-col items-center gap-2 py-6 text-center">
      <BeanAvatar size={56} />
      <p className="text-sm font-medium">{t("hub.empty.title")}</p>
      <p className="max-w-sm text-xs text-ink-muted">{t("hub.empty.description")}</p>
    </div>
  );
}
