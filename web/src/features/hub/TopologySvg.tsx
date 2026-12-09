import type { AgentReportDto } from "@/api/bindings";
import { Tooltip, TooltipContent, TooltipProvider, TooltipTrigger } from "@/components/ui/tooltip";
import { useI18n } from "@/i18n";

/**
 * SVG-based topology diagram showing agent relationships and hierarchy.
 * Displays manager, managed agents, reviewers, and security watchmen with tooltips.
 */
export function TopologySvg({ agents }: { agents: AgentReportDto[] }) {
  const { t } = useI18n();

  if (agents.length === 0) {
    return (
      <div className="holo-panel rounded-md p-4 sm:p-5">
        <h2 className="text-sm font-semibold text-ink">{t("hub.topology.title")}</h2>
        <div className="mt-4 flex flex-col items-center gap-2 py-6 text-center">
          <p className="text-sm font-medium text-ink">{t("hub.empty.title")}</p>
          <p className="max-w-sm text-xs text-ink-muted">{t("hub.empty.description")}</p>
        </div>
      </div>
    );
  }

  // Group agents by relation type
  const managed = agents.filter((a) => a.relation === "manages");
  const reviewers = agents.filter((a) => a.relation === "reviews");
  const security = agents.filter((a) => a.relation === "alerts_directly");

  // Prepare node data for SVG rendering
  const getStatusClass = (status: string) => {
    switch (status) {
      case "idle":
        return "s-idle";
      case "working":
      case "processing":
        return "s-working";
      case "awaiting_you":
        return "s-review";
      default:
        return "s-idle";
    }
  };

  const getStatusLabel = (status: string) => {
    switch (status) {
      case "idle":
        return t("hub.status.idle");
      case "working":
      case "processing":
        return t("hub.status.working");
      case "awaiting_you":
        return t("hub.status.awaiting_you");
      default:
        return status;
    }
  };

  // Helper component for SVG nodes with tooltip
  const NodeWithTooltip = ({
    agent,
    xPos,
    yPos,
    width = 130,
  }: {
    agent: AgentReportDto;
    xPos: number;
    yPos: number;
    width?: number;
  }) => (
    <Tooltip>
      <TooltipTrigger asChild>
        <g
          key={`agent-${agent.role}`}
          className={`node ${getStatusClass(agent.status)}`}
          transform={`translate(${xPos} ${yPos})`}
          style={{ cursor: "pointer" }}
        >
          <rect className="b" width={width} height="72" rx="10" fill="currentColor" fillOpacity="0.1" />
          <text className="t" x="14" y="20" fontSize="12" fontWeight="600" fill="currentColor">
            {agent.role}
          </text>
          <text className="s" x="14" y="34" fontSize="9" opacity="0.6" fill="currentColor">
            {agent.summary || ""}
          </text>
          <circle className="dot" cx="17" cy="50" r="2.5" fill="currentColor" />
          <text className="st" x="25" y="54" fontSize="9" fill="currentColor" opacity="0.7">
            {getStatusLabel(agent.status)}
          </text>
        </g>
      </TooltipTrigger>
      <TooltipContent>{agent.summary || agent.role}</TooltipContent>
    </Tooltip>
  );

  return (
    <TooltipProvider>
      <section
        aria-labelledby="hub-topology-title"
        data-testid="hub-topology"
        className="holo-panel rounded-md p-4 sm:p-5"
      >
        <div className="flex flex-wrap items-baseline justify-between gap-2">
          <h2 id="hub-topology-title" className="text-sm font-semibold text-ink">
            {t("hub.topology.title")}
          </h2>
          <p className="text-xs text-ink-muted">{t("hub.topology.hint")}</p>
        </div>

        <div className="mt-6 overflow-x-auto">
          <svg
            id="g"
            viewBox="0 0 760 580"
            role="img"
            aria-label="Sơ đồ hệ thống agent đang chạy"
            className="min-w-full"
            style={{ minHeight: "400px" }}
          >
            {/* Legend - Security Layer */}
            <g>
              <line
                className="sep"
                x1="16"
                x2="744"
                y1="438"
                y2="438"
                strokeWidth="1"
                stroke="currentColor"
              />
              <text className="s" x="16" y="430" fill="currentColor" fontSize="9" opacity="0.6">
                Tầng bảo mật độc lập, không qua Bean (Independent security layer, not via Bean)
              </text>
            </g>

            {/* Connection Paths */}
            <g strokeWidth="2" fill="none" stroke="currentColor" opacity="0.5">
              {/* Manager to managed agents */}
              {managed.length > 0 && (
                <>
                  <line x1="380" y1="58" x2="380" y2="92" />
                  <line x1="380" y1="164" x2="380" y2="192" />
                </>
              )}

              {/* Manager to reviewers */}
              {reviewers.length > 0 && (
                <>
                  <line x1="380" y1="164" x2="380" y2="192" />
                  <line x1="380" y1="294" x2="380" y2="346" />
                </>
              )}

              {/* Security alerts */}
              {security.length > 0 && (
                <>
                  <path
                    d="M230 472V456H742V36H450"
                    strokeDasharray="5,5"
                    stroke="currentColor"
                    opacity="0.6"
                  />
                  <path
                    d="M530 472V456H742V36H450"
                    strokeDasharray="5,5"
                    stroke="currentColor"
                    opacity="0.6"
                  />
                </>
              )}
            </g>

            {/* Manager Node */}
            <g className={`node ${getStatusClass("idle")}`} transform="translate(310 14)">
              <rect className="b" width="140" height="44" rx="10" fill="currentColor" fillOpacity="0.1" />
              <text
                className="t"
                x="70"
                y="27"
                textAnchor="middle"
                fontSize="12"
                fontWeight="600"
                fill="currentColor"
              >
                {t("hub.manager.name")}
              </text>
            </g>

            {/* Bean Agent Node */}
            <g className={`node ${getStatusClass("working")}`} transform="translate(290 92)">
              <rect className="b" width="180" height="72" rx="10" fill="currentColor" fillOpacity="0.1" />
              <text className="t" x="14" y="20" fontSize="12" fontWeight="600" fill="currentColor">
                Bean
              </text>
              <text className="s" x="14" y="34" fontSize="9" opacity="0.6" fill="currentColor">
                {t("hub.manager.role")}
              </text>
              <circle className="dot" cx="17" cy="50" r="2.5" fill="currentColor" />
              <text className="st" x="25" y="54" fontSize="9" fill="currentColor" opacity="0.7">
                {t("hub.topology.hint")}
              </text>
            </g>

            {/* Managed Agents */}
            {managed.map((agent, idx) => {
              const xPos = 50 + idx * 120;
              return <NodeWithTooltip key={`managed-${agent.role}`} agent={agent} xPos={xPos} yPos={222} />;
            })}

            {/* Reviewers */}
            {reviewers.map((agent, idx) => {
              const xPos = 290 + idx * 150;
              return (
                <NodeWithTooltip
                  key={`reviewer-${agent.role}`}
                  agent={agent}
                  xPos={xPos}
                  yPos={346}
                  width={180}
                />
              );
            })}

            {/* Security Watchmen */}
            {security.map((agent, idx) => {
              const xPos = 150 + idx * 300;
              return (
                <Tooltip key={`security-${agent.role}`}>
                  <TooltipTrigger asChild>
                    <g
                      className="node s-idle sec"
                      transform={`translate(${xPos} 472)`}
                      style={{ cursor: "pointer" }}
                    >
                      <rect
                        className="b"
                        width="160"
                        height="72"
                        rx="10"
                        fill="currentColor"
                        fillOpacity="0.1"
                      />
                      <text className="t" x="14" y="20" fontSize="12" fontWeight="600" fill="currentColor">
                        {agent.role}
                      </text>
                      <text className="s" x="14" y="34" fontSize="9" opacity="0.6" fill="currentColor">
                        {agent.summary || ""}
                      </text>
                      <circle className="dot" cx="17" cy="50" r="2.5" fill="currentColor" />
                      <text className="st" x="25" y="54" fontSize="9" fill="currentColor" opacity="0.7">
                        {getStatusLabel(agent.status)}
                      </text>
                    </g>
                  </TooltipTrigger>
                  <TooltipContent>{agent.summary || agent.role}</TooltipContent>
                </Tooltip>
              );
            })}
          </svg>
        </div>

        {/* Legend - Status Indicators */}
        <div className="mt-4 flex flex-wrap gap-6 text-xs text-ink">
          <div className="flex items-center gap-2">
            <div className="h-3 w-3 rounded-full bg-live" />
            <span>{t("hub.status.idle")} (Rảnh / Idle)</span>
          </div>
          <div className="flex items-center gap-2">
            <div className="h-3 w-3 rounded-full bg-need" />
            <span>{t("hub.status.working")} (Đang xử lý / Processing)</span>
          </div>
          <div className="flex items-center gap-2">
            <div className="h-3 w-3 rounded-full bg-alert" />
            <span>{t("hub.status.awaiting_you")} (Chờ bạn / Awaiting)</span>
          </div>
        </div>

        <style>{`
          #g line,
          #g path {
            stroke: var(--acc);
          }
          #g .sep {
            stroke: var(--mut);
            opacity: 0.3;
          }
          #g .node.s-idle .b {
            fill: rgba(99, 102, 241, 0.05);
            stroke: rgba(99, 102, 241, 0.3);
          }
          #g .node.s-working .b {
            fill: rgba(34, 197, 94, 0.05);
            stroke: rgba(34, 197, 94, 0.5);
          }
          #g .node.s-review .b {
            fill: rgba(239, 68, 68, 0.05);
            stroke: rgba(239, 68, 68, 0.5);
          }
          #g .node.sec .b {
            stroke: var(--alert);
            stroke-dasharray: 2, 2;
          }
        `}</style>
      </section>
    </TooltipProvider>
  );
}
