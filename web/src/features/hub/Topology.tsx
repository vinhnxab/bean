import { useQuery } from "@tanstack/react-query";
import {
  type Edge,
  type EdgeProps,
  type EdgeTypes,
  Handle,
  type Node,
  type NodeProps,
  type NodeTypes,
  Position,
  ReactFlow,
} from "@xyflow/react";
import { useEffect, useMemo, useState } from "react";
import "@xyflow/react/dist/style.css";
import type { AgentReportDto, AgentStatusDto } from "@/api/bindings";
import { api } from "@/api/client";
import { HelpHint } from "@/components/HelpHint";
import { queryKeys } from "@/features/auth/queries";
import { useI18n } from "@/i18n";
import { roleDescKey, roleName } from "@/lib/roles";

/**
 * Topology — sơ đồ tổ chức agent của Dashboard (hub), dữ liệu **thật**,
 * vẽ bằng React Flow (`@xyflow/react`) thay vì SVG tự viết (D43.7).
 *
 * Nguồn dữ liệu duy nhất: `/api/agents` — backend suy quan hệ kiến trúc
 * (`manages`/`reviews`/`observes`/`alerts_directly`) từ tag RBAC của từng
 * `[[roles]]`, nên thêm/bớt/đổi tên agent là thay đổi cấu hình, không phải sửa
 * code UI. Trạng thái ô (rảnh/đang làm/chờ bạn duyệt) là trạng thái sống của
 * tiến trình, poll 10 giây một lần. Không có dữ liệu cấy: API trả gì, sơ đồ vẽ
 * đó — danh sách rỗng thì hiện trạng thái trống, không tự bịa hoạt động.
 *
 * Node "Administrator" và "Bean" là cấu trúc cố định của kiến trúc (không phải
 * dữ liệu) — Administrator là role chủ máy (hằng `ADMIN_ROLE`), đỉnh chuỗi uỷ
 * quyền; trạng thái của Bean suy từ số agent đang làm — vẫn là số liệu thật,
 * chỉ khác chỗ tổng hợp.
 *
 * Vị trí node vẫn đặt thủ công theo hàng (`ROW_Y`) vì đây là sơ đồ tổ chức có
 * ngữ nghĩa tầng — React Flow không tự layout; giá trị nó mang lại là pan/zoom
 * trên bảng, không chặn cuộn trang, và lớp edge tự động nằm DƯỚI node (không
 * còn lỗi "nét bị ô đè che" phải giữ thứ tự vẽ tay như bản SVG).
 *
 * Đường nối là custom edge giữ nguyên hình học D43.6b: dispatch gấp khúc từ
 * Bean, corridor trái x=14 cho `observes`, nét đôi duyệt việc exec→qa, hành
 * lang đỏ bên phải cho `alerts_directly`. Toạ độ neo lấy từ Handle gắn trên
 * từng node, nên offset trong mỗi edge tính từ source/target thật thay vì hằng
 * tuyệt đối.
 *
 * Tầng trực tiếp (`alerts_directly`: bảo mật, pháp lý) vẽ ở hàng dưới cùng,
 * viền nét đứt (`topo-sec`), làm việc thẳng tới Administrator — KHÔNG qua Bean.
 *
 * Tương tác: kéo bảng để di chuyển, pinch để thu phóng; kéo node tắt
 * (`nodesDraggable = false`) vì vị trí suy từ dữ liệu mỗi lần poll 10 giây —
 * cho kéo thì vị trí người dùng vừa đặt bị xoá ngay, gây giật. Cuộn chuột
 * KHÔNG thu phóng (`zoomOnScroll = false`, `preventScrolling = false`) để
 * không hijack cuộn trang (quy tắc UI một màn hình).
 */

/** Bề ngang bảng đo thật từ panel bằng ResizeObserver (D43.8) — hết cảnh
 *  "bảng 760px cố định giữa panel nghìn px". Sàn 320 chỉ chống pane degenerate:
 *  hàng ô tự co giãn cách về 0 khi chật nên nội dung luôn vừa bảng, KHÔNG cần
 *  fitView (fit của React Flow chỉ tính bounds node, bỏ qua edge — corridor/alert
 *  bị cắt mép, và zoom chạy đua với node measurement cho kết quả không ổn định;
 *  đã xác minh thật trên Chrome 1440/1920). Trần 1280: ultrawide không giãn vô
 *  hạn — board căn giữa, khoảng trống là chủ ý thiết kế (gap đã cap 30%). */
const MIN_BOARD_W = 320;
const MAX_BOARD_W = 1280;
const BOARD_H = 580;
const MARGIN = 24;

/** Hàng: 5 slot thực thi (y=222), hàng kiểm soát gộp reviews+observes (y=346),
 *  trực trật (bảo mật, pháp lý — y=472) — như spec gốc, mở rộng D43.6. */
const ROW_Y = { exec: 222, review: 346, sec: 472 } as const;
const EXEC_W = 130;
const SEC_W = 160;
const NODE_H = 72;

/** Hằng hình học đường nối (D43.6b) — tính từ neo Handle, không phải toạ độ tuyệt đối. */
const STUB = 28; // Bean: đáy ô → hàng ngang dispatch (164+28 = 192)
const COMB_GAP = 14; // comb ngang cách đỉnh hàng kiểm soát (346-14 = 332)
const DROP = 26; // nửa khe exec→review (294+26 = 320 = 346-26)
const RISE = 16; // đường cảnh báo rời đỉnh ô trực trật (472-16 = 456)
const CORRIDOR_LEFT = 14; // hành lang trái, ngoài ô exec (luôn bắt đầu x≥24)
/** Hành lang đỏ bên phải: chừa 8 cho mép ô — phụ thuộc bề ngang bảng, truyền
 *  qua `data` của từng edge alert (xem `AlertEdge`). */
const corridorRight = (boardW: number) => boardW - 8;

type RowKind = "exec" | "review" | "observes" | "sec";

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

/** Xếp `count` ô cùng cỡ thành một hàng căn giữa trong bảng rộng `viewW`.
 *  Giãn cách: lấy hết khoảng trống còn lại nhưng không quá 30% bề ngang —
 *  hàng ít node vẫn trải gần đầy bảng thay vì cụm lại giữa (chỗ trống hai bên
 *  chính là điều người dùng phàn nàn), hàng đông node thì co giãn cách để không
 *  tràn. Âm (node nhiều hơn chỗ) kẹp về 0 để ô không chồng nhau. */
const rowXs = (count: number, w: number, viewW: number): number[] => {
  if (count === 0) return [];
  const usable = viewW - 2 * MARGIN;
  const remaining = usable - w * count;
  const gap = count > 1 ? Math.max(0, Math.min(usable * 0.3, remaining / (count - 1))) : 0;
  const total = w * count + gap * (count - 1);
  const start = (viewW - total) / 2;
  return Array.from({ length: count }, (_, i) => start + i * (w + gap));
};

const placeRow = (list: AgentReportDto[], w: number, y: number, kind: RowKind, viewW: number): AgentRow[] => {
  const xs = rowXs(list.length, w, viewW);
  return list.map((agent, i) => ({ agent, kind, x: xs[i] ?? 0, y, w }));
};

const centerX = (row: AgentRow) => row.x + row.w / 2;

/** Data type cho custom node — phải thỏa `Record<string, unknown>` của React Flow. */
type AgentAttrs = { role: string; status: AgentStatusDto; kind: RowKind };
type BeanAttrs = { working: boolean };
type AlertAttrs = { right: number };
type TopoNode = Node<AgentAttrs, "agent"> | Node<BeanAttrs, "bean"> | Node<Record<string, never>, "admin">;

/** Nút neo ẩn: chỉ là mốc toạ độ cho custom edge, không tương tác được. */
function Anchors({ source, target }: { source?: Position; target?: Position }) {
  return (
    <>
      {source ? (
        <Handle type="source" position={source} className="topo-handle" isConnectable={false} />
      ) : null}
      {target ? (
        <Handle type="target" position={target} className="topo-handle" isConnectable={false} />
      ) : null}
    </>
  );
}

/** Ô agent (thực thi / kiểm soát / trực trật): testid + class trạng thái là
 *  hợp đồng test — phải nằm trên cùng phần tử. */
function AgentNodeRF({ data }: NodeProps<Node<AgentAttrs, "agent">>) {
  const { t } = useI18n();
  const label = roleName(t, data.role);
  const descKey = roleDescKey(data.role);

  return (
    <div
      data-testid={`topo-node-${data.role}`}
      data-sec={data.kind === "sec" ? "true" : undefined}
      className={`topo-node ${STATUS_CLASS[data.status]}${
        data.kind === "sec" ? " topo-sec" : ""
      } relative flex h-full w-full items-center justify-center rounded-[10px]`}
    >
      <span className="topo-name max-w-full truncate px-1.5">{label}</span>
      {/* Nút dấu hỏi mô tả vai trò — popover portal ra body nên đặt đúng vị
          trí dù node đang bị transform scale của React Flow. */}
      {descKey && (
        <div className="absolute right-1 top-1.5">
          <HelpHint title={label} text={t(descKey)} testId={`help-hint-${data.role}`} className="size-4" />
        </div>
      )}
      <Anchors
        source={data.kind === "sec" ? Position.Top : data.kind === "exec" ? Position.Bottom : undefined}
        target={data.kind === "sec" ? undefined : Position.Top}
      />
    </div>
  );
}

function BeanNodeRF({ data }: NodeProps<Node<BeanAttrs, "bean">>) {
  const { t } = useI18n();
  return (
    <div
      data-testid="topo-node-bean"
      className={`topo-node ${data.working ? "s-working" : "s-idle"} relative flex h-full w-full items-center justify-center rounded-[10px]`}
    >
      <span className="topo-name topo-name-lg max-w-full px-2 text-center leading-tight">
        {t("hub.manager.name")}
      </span>
      <Anchors source={Position.Bottom} target={Position.Top} />
    </div>
  );
}

function AdminNodeRF() {
  const { t } = useI18n();
  return (
    <div
      data-testid="topo-node-user"
      className="topo-node s-idle relative flex h-full w-full items-center justify-center rounded-[10px]"
    >
      <span className="topo-name">{t("hub.user.name")}</span>
      <Anchors source={Position.Bottom} target={Position.Right} />
    </div>
  );
}

/* Custom edge — hình học D43.6b, toạ độ từ Handle của hai đầu. Nét vẽ trong
 * lớp edge của React Flow nên LUÔN nằm dưới node (không cần vẽ trước/đè sau). */

/** Administrator → Bean (đường trục dọc). */
function VLineEdge({ id, sourceX, sourceY, targetY }: EdgeProps) {
  return <path id={id} d={`M${sourceX} ${sourceY}V${targetY}`} className="topo-conn topo-teal" fill="none" />;
}

/** Bean → hàng thực thi: xuống STUB, rẽ ngang tới tâm ô, xuống đỉnh ô. */
function DispatchEdge({ id, sourceX, sourceY, targetX, targetY }: EdgeProps) {
  const d = `M${sourceX} ${sourceY}V${sourceY + STUB}H${targetX}V${targetY}`;
  return <path id={id} d={d} className="topo-conn topo-teal" fill="none" />;
}

/** Bean → observes ngoài cùng bên phải: nguyên thân hành lang trái (D43.6b). */
function CorridorEdge({ id, sourceX, sourceY, targetX, targetY }: EdgeProps) {
  const d = `M${sourceX} ${sourceY}V${sourceY + STUB}H${CORRIDOR_LEFT}V${targetY - COMB_GAP}H${targetX}V${targetY}`;
  return <path id={id} d={d} className="topo-conn topo-teal" fill="none" />;
}

/** Bean → observes giữa hàng: chỉ nhánh rẽ xuống từ comb (tránh vẽ đè đoạn
 *  ngang dùng chung — `.topo-conn` có opacity, chồng nét sẽ đậm hơn kế bên). */
function CorridorDropEdge({ id, targetX, targetY }: EdgeProps) {
  const d = `M${targetX} ${targetY - COMB_GAP}V${targetY}`;
  return <path id={id} d={d} className="topo-conn topo-teal" fill="none" />;
}

/** exec → qa: nét đôi duyệt việc (viền dày + lõi màu nền đè lên). */
function ReviewEdge({ id, sourceX, sourceY, targetX, targetY }: EdgeProps) {
  const d = `M${sourceX} ${sourceY}V${sourceY + DROP}H${targetX}V${targetY}`;
  return (
    <g>
      <path id={id} d={d} className="topo-qa-outer" fill="none" />
      <path d={d} className="topo-qa-inner" fill="none" />
    </g>
  );
}

/** trực trật → Administrator: hành lang đỏ dọc bên phải (D39.6) — mép phải
 *  phụ thuộc bề ngang bảng, truyền qua `data.right` của từng edge. */
function AlertEdge({ id, sourceX, sourceY, targetX, targetY, data }: EdgeProps<Edge<AlertAttrs, "alert">>) {
  const d = `M${sourceX} ${sourceY}V${sourceY - RISE}H${data?.right ?? corridorRight(MIN_BOARD_W)}V${targetY}H${targetX}`;
  return <path id={id} d={d} className="topo-alert-line" fill="none" />;
}

/* nodeTypes/edgeTypes phải là hằng module-level: tạo mới mỗi render khiến
 * React Flow remount toàn bộ node/edge (warning chính thức của thư viện). */
const nodeTypes = {
  agent: AgentNodeRF,
  bean: BeanNodeRF,
  admin: AdminNodeRF,
} satisfies NodeTypes;

const edgeTypes = {
  vline: VLineEdge,
  dispatch: DispatchEdge,
  corridor: CorridorEdge,
  corridorDrop: CorridorDropEdge,
  review: ReviewEdge,
  alert: AlertEdge,
} satisfies EdgeTypes;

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

  // Bề ngang bảng đo từ panel (D43.8) — node/edge giãn theo để không còn
  // khoảng trống vài trăm px hai bên khi màn rộng. Ref dạng callback: div bảng
  // chỉ mount khi query xong (nhánh non-empty), nên effect phải phụ thuộc
  // element — giữ boardRef trong object ref cũ thì observer gắn lúc render đầu
  // (el = null) và KHÔNG BAO GIỜ chạy lại, boardW kẹt ở MIN_BOARD_W vĩnh viễn.
  const [boardEl, setBoardEl] = useState<HTMLDivElement | null>(null);
  const [boardW, setBoardW] = useState(MIN_BOARD_W);
  useEffect(() => {
    if (!boardEl) return;
    const ro = new ResizeObserver((entries) => {
      const width = Math.round(entries[0]?.contentRect.width ?? MIN_BOARD_W);
      setBoardW(Math.min(Math.max(width, MIN_BOARD_W), MAX_BOARD_W));
    });
    ro.observe(boardEl);
    return () => ro.disconnect();
  }, [boardEl]);

  const execNodes = useMemo(() => placeRow(manages, EXEC_W, ROW_Y.exec, "exec", boardW), [manages, boardW]);
  const reviewNodes = useMemo(
    () => placeRow(oversight, EXEC_W, ROW_Y.review, "review", boardW),
    [oversight, boardW],
  );
  const secNodes = useMemo(() => placeRow(alerts, SEC_W, ROW_Y.sec, "sec", boardW), [alerts, boardW]);
  // Nét đôi duyệt việc chỉ nối tới role `reviews` thật sự — `observes` không
  // review sản phẩm của ai, chỉ nhận đường dispatch từ Bean.
  const hasReviewLine = execNodes.length > 0 && reviewNodes.some((r) => r.agent.relation === "reviews");

  const nodes = useMemo<TopoNode[]>(() => {
    const agent = (row: AgentRow, kind: RowKind): TopoNode => ({
      id: row.agent.role,
      type: "agent",
      position: { x: row.x, y: row.y },
      data: { role: row.agent.role, status: row.agent.status, kind },
      style: { width: row.w, height: NODE_H },
      draggable: false,
      selectable: false,
    });
    // Hai node cấu trúc neo giữa bảng theo boardW (trước đây cứng 310/290).
    return [
      {
        id: "user",
        type: "admin",
        position: { x: boardW / 2 - 70, y: 14 },
        data: {},
        style: { width: 140, height: 44 },
        draggable: false,
        selectable: false,
      },
      {
        id: "bean",
        type: "bean",
        position: { x: boardW / 2 - 90, y: 92 },
        data: { working: beanWorking },
        style: { width: 180, height: NODE_H },
        draggable: false,
        selectable: false,
      },
      ...execNodes.map((row) => agent(row, "exec")),
      ...reviewNodes.map((row) => agent(row, "review")),
      ...secNodes.map((row) => agent(row, "sec")),
    ];
  }, [execNodes, reviewNodes, secNodes, beanWorking, boardW]);

  const edges = useMemo<Edge[]>(() => {
    const list: Edge[] = [{ id: "root", source: "user", target: "bean", type: "vline" }];
    for (const row of execNodes) {
      list.push({ id: `bean-${row.agent.role}`, source: "bean", target: row.agent.role, type: "dispatch" });
    }
    // Corridor trái: cạnh ngoài cùng BÊN PHẢI vẽ nguyên thân (gồm đoạn ngang
    // comb), các observes giữa hàng chỉ vẽ nhánh rẽ xuống — .topo-conn có
    // opacity nên vẽ chồng đoạn dùng chung sẽ đậm hơn kế bên.
    const observers = reviewNodes.filter((row) => row.agent.relation === "observes");
    const lastObserver = observers.reduce<AgentRow | null>(
      (acc, row) => (!acc || centerX(row) > centerX(acc) ? row : acc),
      null,
    );
    for (const row of observers) {
      list.push({
        id: `bean-${row.agent.role}`,
        source: "bean",
        target: row.agent.role,
        type: row === lastObserver ? "corridor" : "corridorDrop",
      });
    }
    if (hasReviewLine) {
      for (const exec of execNodes) {
        for (const review of reviewNodes.filter((r) => r.agent.relation === "reviews")) {
          list.push({
            id: `review-${exec.agent.role}-${review.agent.role}`,
            source: exec.agent.role,
            target: review.agent.role,
            type: "review",
          });
        }
      }
    }
    for (const row of secNodes) {
      list.push({
        id: `sec-${row.agent.role}`,
        source: row.agent.role,
        target: "user",
        type: "alert",
        data: { right: corridorRight(boardW) },
      });
    }
    return list;
  }, [execNodes, reviewNodes, secNodes, hasReviewLine, boardW]);

  return (
    <section
      data-testid="hub-topology"
      aria-label={t("hub.topology.title")}
      className="topology holo-panel rounded-md p-4 sm:p-5"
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
        <div ref={setBoardEl} className="mt-4">
          {/* Board đúng bề ngang đo được (clamp 320–1280); khi panel rộng hơn
              trần 1280, board thu lại và căn giữa (marginInline auto) — khoảng
              trống hai bên là chủ ý thiết kế, không phải lỗi. Chiều cao ổn định
              BOARD_H để hình học D43.6b luôn khớp, vẫn trong quy tắc một màn
              hình. Transform mặc định (0,0,1) đã đúng: nội dung luôn được dựng
              vừa bảng nên không cần fitView. */}
          <div
            style={{
              width: boardW,
              maxWidth: "100%",
              marginInline: "auto",
              aspectRatio: `${boardW} / ${BOARD_H}`,
              maxHeight: BOARD_H,
            }}
          >
            <ReactFlow
              nodes={nodes}
              edges={edges}
              nodeTypes={nodeTypes}
              edgeTypes={edgeTypes}
              minZoom={0.4}
              maxZoom={1.5}
              nodesDraggable={false}
              nodesConnectable={false}
              elementsSelectable={false}
              zoomOnScroll={false}
              panOnScroll={false}
              preventScrolling={false}
              zoomOnPinch
              proOptions={{ hideAttribution: true }}
            />
          </div>
        </div>
      )}
      {/* Hàng chú giải dưới sơ đồ: loại đường nối (trái) — trạng thái theo
          màu (phải). Trạng thái không viết trong ô node; màu viền ô mang
          nghĩa, chip ở đây là mẫu màu để đối chiếu. Legend nằm ngoài ternary
          (hiện mọi nhánh) nhưng tự ẩn từng mục theo dữ liệu bên dưới. */}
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
    </section>
  );
}
