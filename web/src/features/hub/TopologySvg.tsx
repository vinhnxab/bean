import type { AgentReportDto } from "@/api/bindings";
import { Tooltip, TooltipContent, TooltipProvider, TooltipTrigger } from "@/components/ui/tooltip";
import { useI18n } from "@/i18n";

/**
 * SVG-based topology diagram showing agent relationships and hierarchy.
 * Displays manager, managed agents, reviewers, and security watchmen with clear line styles.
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
    width = 140,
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
          <rect className="b" width={width} height="80" rx="8" fill="currentColor" fillOpacity="0.1" />
          <text className="t" x="12" y="22" fontSize="13" fontWeight="600" fill="currentColor">
            {agent.role}
          </text>
          <text className="s" x="12" y="38" fontSize="10" opacity="0.6" fill="currentColor">
            {agent.summary || ""}
          </text>
          <circle className="dot" cx="18" cy="58" r="3" fill="currentColor" />
          <text className="st" x="28" y="62" fontSize="10" fill="currentColor" opacity="0.7">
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

        {/* Legend */}
        <div className="mt-4 mb-6 flex flex-wrap gap-6 text-xs text-ink">
          <div className="flex items-center gap-2">
            <div className="h-0.5 w-6 bg-current" />
            <span>Điều phối (Coordination)</span>
          </div>
          <div className="flex items-center gap-2">
            <svg width="24" height="4" className="text-current" aria-label="Solid line">
              <line x1="0" y1="2" x2="24" y2="2" stroke="currentColor" strokeWidth="2" />
              <line x1="0" y1="2" x2="24" y2="2" stroke="currentColor" strokeWidth="2" />
            </svg>
            <span>Duyệt hai chiều (Two-way review)</span>
          </div>
          <div className="flex items-center gap-2">
            <svg width="24" height="4" className="text-current" aria-label="Dashed line">
              <line
                x1="0"
                y1="2"
                x2="24"
                y2="2"
                stroke="currentColor"
                strokeWidth="2"
                strokeDasharray="4,4"
              />
            </svg>
            <span>Cảnh báo thẳng đến bạn (Alert)</span>
          </div>
        </div>

        <div className="mt-6 overflow-x-auto">
          <svg
            id="g"
            viewBox="0 0 1000 700"
            role="img"
            aria-label="Sơ đồ hệ thống agent đang chạy"
            className="min-w-full"
            style={{ minHeight: "500px" }}
          >
            {/* Manager Node at top */}
            <g className="node s-idle" transform="translate(430 20)">
              <rect className="b" width="140" height="60" rx="8" fill="currentColor" fillOpacity="0.1" />
              <text
                className="t"
                x="70"
                y="38"
                textAnchor="middle"
                fontSize="14"
                fontWeight="600"
                fill="currentColor"
              >
                {t("hub.manager.name")}
              </text>
            </g>

            {/* Vertical line from Manager down */}
            <line x1="500" y1="80" x2="500" y2="130" stroke="currentColor" strokeWidth="2" opacity="0.4" />

            {/* Managed Agents - Row 1 */}
            <g>
              {/* Horizontal line across managed agents */}
              <line
                x1="80"
                y1="160"
                x2="920"
                y2="160"
                stroke="currentColor"
                strokeWidth="1.5"
                opacity="0.3"
              />

              {/* Connections from manager to each managed agent */}
              {managed.map((agent, idx) => {
                const totalWidth = managed.length > 0 ? (managed.length - 1) * 180 : 0;
                const startX = 500 - totalWidth / 2 + 90;
                const xPos = startX + idx * 180;
                return (
                  <line
                    key={`line-managed-${agent.role}`}
                    x1="500"
                    y1="160"
                    x2={xPos}
                    y2="180"
                    stroke="currentColor"
                    strokeWidth="2"
                    opacity="0.3"
                  />
                );
              })}

              {/* Managed agent nodes */}
              {managed.map((agent, idx) => {
                const totalWidth = managed.length > 0 ? (managed.length - 1) * 180 : 0;
                const startX = 500 - totalWidth / 2;
                const xPos = startX + idx * 180;
                return <NodeWithTooltip key={`managed-${agent.role}`} agent={agent} xPos={xPos} yPos={180} />;
              })}
            </g>

            {/* Reviewers - Row 2 */}
            <g>
              {/* Horizontal line across reviewers */}
              <line
                x1="80"
                y1="340"
                x2="920"
                y2="340"
                stroke="currentColor"
                strokeWidth="1.5"
                opacity="0.3"
              />

              {/* Double line connections from managed to reviewers */}
              {reviewers.map((agent, idx) => {
                const totalWidth = reviewers.length > 0 ? (reviewers.length - 1) * 200 : 0;
                const startX = 500 - totalWidth / 2 + 100;
                const xPos = startX + idx * 200;
                return (
                  <g key={`double-line-${agent.role}`}>
                    <line
                      x1="500"
                      y1="260"
                      x2={xPos}
                      y2="340"
                      stroke="currentColor"
                      strokeWidth="2.5"
                      opacity="0.4"
                    />
                    <line
                      x1="510"
                      y1="260"
                      x2={xPos + 10}
                      y2="340"
                      stroke="currentColor"
                      strokeWidth="2.5"
                      opacity="0.4"
                    />
                  </g>
                );
              })}

              {/* Reviewer nodes */}
              {reviewers.map((agent, idx) => {
                const totalWidth = reviewers.length > 0 ? (reviewers.length - 1) * 200 : 0;
                const startX = 500 - totalWidth / 2;
                const xPos = startX + idx * 200;
                return (
                  <NodeWithTooltip
                    key={`reviewer-${agent.role}`}
                    agent={agent}
                    xPos={xPos}
                    yPos={360}
                    width={160}
                  />
                );
              })}
            </g>

            {/* Security Watchmen - Row 3 */}
            <g>
              {/* Dashed lines from reviewers/managed to security layer */}
              {security.map((agent, idx) => {
                const xPos = 150 + idx * 350;
                return (
                  <line
                    key={`dashed-line-${agent.role}`}
                    x1="500"
                    y1="440"
                    x2={xPos + 100}
                    y2="560"
                    stroke="currentColor"
                    strokeWidth="2"
                    strokeDasharray="6,4"
                    opacity="0.5"
                  />
                );
              })}

              {/* Security watchmen nodes */}
              {security.map((agent, idx) => {
                const xPos = 100 + idx * 350;
                return (
                  <Tooltip key={`security-${agent.role}`}>
                    <TooltipTrigger asChild>
                      <g
                        className="node s-idle sec"
                        transform={`translate(${xPos} 560)`}
                        style={{ cursor: "pointer" }}
                      >
                        <rect
                          className="b"
                          width="160"
                          height="80"
                          rx="8"
                          fill="currentColor"
                          fillOpacity="0.1"
                        />
                        <text className="t" x="12" y="22" fontSize="13" fontWeight="600" fill="currentColor">
                          {agent.role}
                        </text>
                        <text className="s" x="12" y="38" fontSize="10" opacity="0.6" fill="currentColor">
                          {agent.summary || ""}
                        </text>
                        <circle className="dot" cx="18" cy="58" r="3" fill="currentColor" />
                        <text className="st" x="28" y="62" fontSize="10" fill="currentColor" opacity="0.7">
                          {getStatusLabel(agent.status)}
                        </text>
                      </g>
                    </TooltipTrigger>
                    <TooltipContent>{agent.summary || agent.role}</TooltipContent>
                  </Tooltip>
                );
              })}
            </g>

            {/* Security layer label */}
            <text x="16" y="690" fill="currentColor" fontSize="10" opacity="0.6">
              Tầng bảo mật độc lập, không qua Bean (Independent security layer, not via Bean)
            </text>
          </svg>
        </div>

        <style>{`
          #g line,
          #g path {
            stroke: var(--acc);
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
