import { useQuery } from "@tanstack/react-query";
import type { AgentReportDto, AgentStatusDto } from "@/api/bindings";
import { api } from "@/api/client";
import { HelpHint } from "@/components/HelpHint";
import { queryKeys } from "@/features/auth/queries";
import { type Translate, useI18n } from "@/i18n";
import { roleDescKey, roleName } from "@/lib/roles";

/**
 * Topology — sơ đồ tổ chức agent của Dashboard (hub), dữ liệu **thật**.
 *
 * Nguồn dữ liệu duy nhất: `/api/agents` — backend suy quan hệ kiến trúc
 * (`manages`/`reviews`/`alerts_directly`) từ tag RBAC của từng `[[roles]]`, nên
 * thêm/bớt/đổi tên agent là thay đổi cấu hình, không phải sửa code UI. Trạng
 * thái ô (rảnh/đang làm/chờ bạn duyệt) là trạng thái sống của tiến trình, poll
 * 10 giây một lần. Không có dữ liệu cấy: API trả gì, sơ đồ vẽ đó — danh sách
 * rỗng thì hiện trạng thái trống, không tự bịa hoạt động.
 *
 * Node "Administrator" và "Bean" là cấu trúc cố định của kiến trúc (không phải
 * dữ liệu) — Administrator là role chủ máy (hằng `ADMIN_ROLE`), đỉnh chuỗi uỷ
 * quyền; trạng thái của Bean suy từ số agent đang làm — vẫn là số liệu thật,
 * chỉ khác chỗ tổng hợp.
 *
 * Tầng trực tiếp (`alerts_directly`: bảo mật, pháp lý — tag `direct-to-user`,
 * D39.6) vẽ ở hàng dưới cùng, viền nét đứt (`topo-sec`), làm việc thẳng tới
 * Administrator qua hành lang đỏ dọc bên phải — KHÔNG qua Bean. Không vẽ nhãn
 * phân cách tầng: tầng thể hiện qua viền nét đứt + đường cảnh báo.
 */

const VIEW_W = 760;
const MARGIN = 24;

/** Hàng: 5 slot thực thi (y=222), hàng kiểm soát gộp reviews+observes (y=346),
 *  trực trật (bảo mật, pháp lý — y=472) — như spec gốc, mở rộng D43.6. */
const ROW_Y = { exec: 222, review: 346, sec: 472 } as const;
const EXEC_W = 130;
const SEC_W = 160;
const NODE_H = 72;

type RowKind = "exec" | "review" | "sec";

type AgentRow = {
  agent: AgentReportDto;
  kind: RowKind;
  x: number;
  y: number;
  w: number;
};

const STATUS_CLASS: Record<AgentStatusDto, string> = {
  idle: "s-idle",
  working: "s-working",
  awaiting_you: "s-await",
};

/** Xếp `count` ô cùng cỡ thành một hàng căn giữa trong viewBox, giãn cách ≤ 64. */
const rowXs = (count: number, w: number): number[] => {
  if (count === 0) return [];
  const gap = count > 1 ? Math.min(64, (VIEW_W - 2 * MARGIN - w * count) / (count - 1)) : 0;
  const total = w * count + gap * (count - 1);
  const start = (VIEW_W - total) / 2;
  return Array.from({ length: count }, (_, i) => start + i * (w + gap));
};

const placeRow = (list: AgentReportDto[], w: number, y: number, kind: RowKind): AgentRow[] => {
  const xs = rowXs(list.length, w);
  return list.map((agent, i) => ({ agent, kind, x: xs[i] ?? 0, y, w }));
};

const centerX = (row: AgentRow) => row.x + row.w / 2;

/** Đường nối gấp khúc vuông góc — hình học kiến trúc, không phụ thuộc dữ liệu. */
const ROOT_PATH = "M380 58V92";
const beanToAgent = (cx: number) => `M380 164V192H${cx}V222`;
const execToReview = (execCx: number, reviewCx: number) => `M${execCx} 294V320H${reviewCx}V346`;
/** Hành lang trái (D43.6): dispatch từ Bean xuống hàng kiểm soát `observes` —
 *  vòng qua mép trái (x=14, ngoài ô exec bắt đầu từ x≥24) thay vì xuyên dọc
 *  qua hàng exec (bị ô đè lên, mất nét). Comb ngang y=332 nằm trong khe
 *  294–346 giữa hai hàng; role `reviews` (qa) luôn xếp PHẢI cùng hàng để comb
 *  từ hành lang không cắt đường drop 320→346 của qa. */
const beanToOversightTrunk = "M380 164V192H14V332";
const beanToOversight = (cx: number) => `M14 332H${cx}V346`;
/** Hành lang đỏ dọc bên phải: x=752 chừa 16 cho mép phải hàng agent (x≤736)
 *  — bằng khoảng giãn giữa các agent thay vì sát hẳn mép ô ngoài cùng. */
const secToUser = (cx: number) => `M${cx} 472V456H752V36H450`;

/**
 * Chống tràn ô: chữ dài hơn khung thì nén khoảng cách chữ (chỉ `spacing`, giữ
 * nguyên hình glyph — nén cả glyph làm chữ biến dạng, nhìn như font khác).
 */
const fitProps = (text: string, maxW: number, size: number, weight = 400) => {
  const est = text.length * size * (weight >= 600 ? 0.58 : 0.53);
  return est > maxW ? { textLength: maxW, lengthAdjust: "spacing" as const } : {};
};

/** Ô agent: chỉ tên hiển thị gọn (roleName) — trạng thái mang bằng màu viền
 *  ô (chấm đã bỏ: viền + chú giải màu ở cuối sơ đồ là đủ). Nút `?` kèm mô tả
 *  vai trò mở popover kế bên (pattern HelpHint, không chặn trang). */
function AgentNode({ row, t }: { row: AgentRow; t: Translate }) {
  const { agent, kind, x, y, w } = row;
  const label = roleName(t, agent.role);
  const descKey = roleDescKey(agent.role);

  return (
    <g
      data-testid={`topo-node-${agent.role}`}
      data-sec={kind === "sec" ? "true" : undefined}
      className={`topo-node ${STATUS_CLASS[agent.status]}${kind === "sec" ? " topo-sec" : ""}`}
    >
      <rect x={x} y={y} width={w} height={NODE_H} rx={10} className="topo-box" />
      <text
        x={x + w / 2}
        y={y + 34}
        textAnchor="middle"
        className="topo-name"
        {...fitProps(label, w - 12, 10, 600)}
      >
        {label}
      </text>
      {/* Nút dấu hỏi mô tả vai trò agent — popover hiện kế bên nút; role lạ
          (thêm qua [[roles]]) không có mô tả nên không hiện nút. */}
      {descKey && (
        <foreignObject x={x + w - 24} y={y + 6} width={18} height={18}>
          <div>
            <HelpHint title={label} text={t(descKey)} testId={`help-hint-${agent.role}`} className="size-4" />
          </div>
        </foreignObject>
      )}
    </g>
  );
}

export function Topology() {
  const { t } = useI18n();
  const agentsQuery = useQuery({
    queryKey: queryKeys.agents,
    queryFn: ({ signal }) => api.listAgents(signal),
    // Trạng thái agent đổi theo run/confirm; 10 giây là đủ nhạy cho việc theo dõi
    // mà không dội API. `awaiting_you` còn có ConfirmQueue báo tức thời qua WS.
    refetchInterval: 10_000,
    refetchOnWindowFocus: true,
  });

  const agents = agentsQuery.data?.agents ?? [];
  const manages = agents.filter((a) => a.relation === "manages");
  // Hàng giữa = kiểm chứng & quan sát độc lập: `reviews` (four-eyes — nét đôi
  // từ exec) và `observes` (D43.6 — kiểm soát như ops/monitor/tài chính, nhận
  // việc từ Bean bằng đường thường).
  const reviews = agents.filter((a) => a.relation === "reviews" || a.relation === "observes");
  const alerts = agents.filter((a) => a.relation === "alerts_directly");

  // Trạng thái Bean suy từ số agent thật đang làm — không phải dữ liệu cấy.
  const workingCount = agents.filter((a) => a.status === "working").length;
  const beanWorking = workingCount > 0;

  // qa (`reviews`) luôn xếp CUỐI hàng kiểm soát: đường drop 320→346 của nét
  // đôi duyệt việc phải nối vào ô ngoài cùng bên phải, comb ngang y=332 từ
  // hành lang trái (cho `observes`) chạy trước nó nên không bao giờ cắt nhau.
  const oversight = [...reviews].sort(
    (a, b) => (a.relation === "reviews" ? 1 : 0) - (b.relation === "reviews" ? 1 : 0),
  );

  const execNodes = placeRow(manages, EXEC_W, ROW_Y.exec, "exec");
  const reviewNodes = placeRow(oversight, EXEC_W, ROW_Y.review, "review");
  const secNodes = placeRow(alerts, SEC_W, ROW_Y.sec, "sec");
  // Nét đôi duyệt việc chỉ nối tới role `reviews` thật sự — `observes` không
  // review sản phẩm của ai, chỉ nhận đường dispatch từ Bean.
  const hasReviewLine = execNodes.length > 0 && reviewNodes.some((r) => r.agent.relation === "reviews");

  return (
    <section
      data-testid="hub-topology"
      aria-label={t("hub.topology.title")}
      className="holo-panel rounded-md p-4 sm:p-5"
    >
      <div className="flex items-center gap-2">
        <h2 className="text-sm font-semibold">{t("hub.topology.title")}</h2>
        <HelpHint
          title={t("hub.topology.title")}
          text={t("hub.topo.subtitle")}
          testId="help-hint-topology"
          className="size-5 shrink-0"
        />
      </div>
      <p className="text-xs text-ink-muted">{t("hub.topo.subtitle")}</p>

      {agentsQuery.isPending ? (
        <p className="mt-4 text-xs text-ink-muted" role="status">
          {t("common.loading")}
        </p>
      ) : agentsQuery.isError ? (
        <p className="mt-4 text-xs text-alert" role="alert">
          {t("common.error")}
        </p>
      ) : agents.length === 0 ? (
        <div className="mt-4">
          <p className="text-sm font-medium">{t("hub.empty.title")}</p>
          <p className="mt-1 text-xs text-ink-muted">{t("hub.empty.description")}</p>
        </div>
      ) : (
        <div className="mt-4">
          <div className="min-w-0">
            <div className="overflow-x-auto">
              <svg
                viewBox="0 0 760 580"
                role="img"
                aria-label={t("hub.topo.svgAria")}
                className="topo-board min-w-[680px]"
              >
                {/* Đường nối vẽ trước để ô agent đè lên đầu nét. */}
                <path d={ROOT_PATH} className="topo-conn topo-teal" />
                {execNodes.map((row) => (
                  <path
                    key={`bean-${row.agent.role}`}
                    d={beanToAgent(centerX(row))}
                    className="topo-conn topo-teal"
                  />
                ))}
                {/* `observes` (D43.6): một thân dọc từ Bean vòng hành lang trái
                    (x=14, ngoài ô exec) rồi comb ngang y=332 rẽ xuống từng ô —
                    thay vì nối thẳng từ Bean xuyên băng hàng exec (bị ô đè). */}
                {reviewNodes.some((r) => r.agent.relation === "observes") ? (
                  <path d={beanToOversightTrunk} className="topo-conn topo-teal" />
                ) : null}
                {reviewNodes
                  .filter((row) => row.agent.relation === "observes")
                  .map((row) => (
                    <path
                      key={`bean-${row.agent.role}`}
                      d={beanToOversight(centerX(row))}
                      className="topo-conn topo-teal"
                    />
                  ))}
                {hasReviewLine
                  ? execNodes.flatMap((exec) =>
                      reviewNodes
                        .filter((review) => review.agent.relation === "reviews")
                        .map((review) => (
                          <g key={`review-${exec.agent.role}-${review.agent.role}`}>
                            {/* Đường đôi: viền dày vẽ trước, lõi màu nền đè lên sau. */}
                            <path
                              d={execToReview(centerX(exec), centerX(review))}
                              className="topo-qa-outer"
                            />
                            <path
                              d={execToReview(centerX(exec), centerX(review))}
                              className="topo-qa-inner"
                            />
                          </g>
                        )),
                    )
                  : null}
                {secNodes.map((row) => (
                  <path
                    key={`sec-${row.agent.role}`}
                    d={secToUser(centerX(row))}
                    className="topo-alert-line"
                  />
                ))}

                {/* Node cấu trúc: Administrator và Bean — luôn có mặt trong kiến trúc. */}
                <g data-testid="topo-node-user" className="topo-node s-idle">
                  <rect x="310" y="14" width="140" height="44" rx="10" className="topo-box" />
                  <text x="380" y="40" textAnchor="middle" className="topo-name">
                    {t("hub.user.name")}
                  </text>
                </g>
                <g
                  data-testid="topo-node-bean"
                  className={`topo-node ${beanWorking ? "s-working" : "s-idle"}`}
                >
                  <rect x="290" y="92" width="180" height="72" rx={10} className="topo-box" />
                  <text
                    x="380"
                    y="132"
                    textAnchor="middle"
                    className="topo-name"
                    {...fitProps(t("hub.manager.name"), 168, 12, 600)}
                  >
                    {t("hub.manager.name")}
                  </text>
                </g>

                {/* Node agent: thẳng từ /api/agents, xếp hàng theo relation. */}
                {execNodes.map((row) => (
                  <AgentNode key={row.agent.role} row={row} t={t} />
                ))}
                {reviewNodes.map((row) => (
                  <AgentNode key={row.agent.role} row={row} t={t} />
                ))}
                {secNodes.map((row) => (
                  <AgentNode key={row.agent.role} row={row} t={t} />
                ))}
              </svg>
            </div>
            {/* Hàng chú giải dưới sơ đồ: loại đường nối (trái) — trạng thái theo
                màu (phải). Trạng thái không viết trong ô node; màu viền ô mang
                nghĩa, chip ở đây là mẫu màu để đối chiếu. */}
            <div className="mt-3 flex flex-wrap items-center justify-between gap-x-4 gap-y-1 text-xs text-ink-muted">
              <ul className="flex flex-wrap items-center gap-x-4 gap-y-1">
                {execNodes.length > 0 ? (
                  <li className="flex items-center gap-1.5">
                    <svg aria-hidden="true" viewBox="0 0 28 8" className="h-2 w-7">
                      <line x1="1" y1="4" x2="27" y2="4" className="topo-conn topo-teal" />
                    </svg>
                    {t("hub.legend.dispatch")}
                  </li>
                ) : null}
                {hasReviewLine ? (
                  <li className="flex items-center gap-1.5">
                    <svg aria-hidden="true" viewBox="0 0 28 8" className="h-2 w-7">
                      <line x1="1" y1="4" x2="27" y2="4" className="topo-qa-outer" />
                      <line x1="1" y1="4" x2="27" y2="4" className="topo-qa-inner" />
                    </svg>
                    {t("hub.legend.review")}
                  </li>
                ) : null}
                {secNodes.length > 0 ? (
                  <li className="flex items-center gap-1.5">
                    <svg aria-hidden="true" viewBox="0 0 28 8" className="h-2 w-7">
                      <line x1="1" y1="4" x2="27" y2="4" className="topo-alert-line" />
                    </svg>
                    {t("hub.legend.alert")}
                  </li>
                ) : null}
              </ul>
              <ul className="flex flex-wrap items-center justify-end gap-x-4 gap-y-1">
                <li className="flex items-center gap-1.5">
                  <span aria-hidden="true" className="topo-chip" />
                  {t("hub.status.idle")}
                </li>
                <li className="flex items-center gap-1.5">
                  <span aria-hidden="true" className="topo-chip topo-chip-working" />
                  {t("hub.status.working")}
                </li>
                <li className="flex items-center gap-1.5">
                  <span aria-hidden="true" className="topo-chip topo-chip-await" />
                  {t("hub.status.awaiting_you")}
                </li>
              </ul>
            </div>
          </div>
        </div>
      )}
    </section>
  );
}
