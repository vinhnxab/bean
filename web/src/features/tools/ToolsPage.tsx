import { useMemo, useState } from "react";
import type { ToolDto, ToolListResponse } from "@/api/bindings";
import { HelpHint } from "@/components/HelpHint";
import { Badge, StatusDot } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { EmptyState, ErrorState, LoadingState, PageShell, Panel } from "@/components/ui/Page";
import { Switch } from "@/components/ui/switch";
import {
  riskTone,
  useProjectAllows,
  useRevokeProjectAllow,
  useSetToolEnabled,
  useTools,
} from "@/features/tools/queries";
import { type Lang, type Translate, useI18n } from "@/i18n";
import { formatDateTime } from "@/lib/format";

/**
 * Màn **Tools** — "Bean đang có những khả năng nào".
 *
 * # Vì sao màn này đáng tồn tại
 *
 * Trước khi có `GET /api/tools`, câu trả lời duy nhất nằm trong `bean.toml`. Đây là
 * màn duy nhất cho thấy **description mà model đang đọc** — thứ quyết định nó chọn
 * tool nào, và là thứ dễ sai nhất khi thêm tool.
 *
 * Description nằm sau dấu hỏi cạnh tên tool: độ dài các description chênh nhau
 * rất xa (một dòng so với cả đoạn) nên để dòng riêng khiến lưới card lệch hàng
 * mất thẩm mỹ. Tìm kiếm vẫn bao trùm cả description ẩn (`matches()` bên dưới) —
 * thu gọn hiển thị không làm mất dữ liệu tìm.
 *
 * # Vì sao có bộ lọc
 *
 * Lọc chỉ là tiện ích trên dữ liệu **đã được server lọc theo RBAC**. Client không
 * bao giờ là nơi phân quyền (xem `crates/bean-web/tests/hub_agents.rs`), nên lọc ký
 * tự ở đây an toàn: không tool nào bị ẩn vì quyền rồi hiện ra lại.
 */
export function ToolsPage() {
  const { t, lang } = useI18n();
  const tools = useTools();
  const [query, setQuery] = useState("");
  const data = tools.data;
  // Toggle chỉ dành cho admin: RBAC tắt (một người dùng) thì chủ sở hữu là admin;
  // bật thì role của người gọi phải là "admin" — cùng ngữ nghĩa với gate phía server.
  const isAdmin = data ? !data.rbac_enabled || data.viewer_role === "admin" : false;

  const visible = useMemo(() => {
    const list = data?.tools ?? [];
    const needle = query.trim().toLowerCase();
    if (needle === "") return list;
    return list.filter((tool) => matches(tool, needle));
  }, [data, query]);

  return (
    <PageShell title={t("tools.title")} description={t("tools.description")}>
      {tools.isPending ? <LoadingState label={t("common.loading")} /> : null}
      {tools.isError ? <ErrorState onRetry={() => void tools.refetch()} /> : null}
      {data ? (
        <div className="space-y-4">
          <Summary data={data} t={t} />
          <div className="flex flex-wrap items-center gap-3">
            <label className="min-w-64 flex-1 text-sm">
              <span className="sr-only">{t("tools.search")}</span>
              <input
                value={query}
                onChange={(event) => setQuery(event.target.value)}
                placeholder={t("tools.search")}
                className="field-input"
              />
            </label>
            <p className="text-xs text-muted-foreground">{t("tools.riskNote")}</p>
          </div>

          {visible.length === 0 ? (
            <EmptyState
              title={data.tools.length === 0 ? t("tools.empty.title") : t("tools.noMatch.title")}
              description={
                data.tools.length === 0 ? t("tools.empty.description") : t("tools.noMatch.description")
              }
            />
          ) : (
            <ul className="grid gap-3 lg:grid-cols-2">
              {visible.map((tool) => (
                <ToolCard key={tool.name} tool={tool} isAdmin={isAdmin} t={t} />
              ))}
            </ul>
          )}

          {/* (D32) Allowlist "Luôn cho phép (project)" — nơi người dùng nhìn thấy
              (và thu hồi) các tool đã được duyệt bền vững theo project. */}
          <ProjectAllowlist isAdmin={isAdmin} lang={lang} t={t} />
        </div>
      ) : null}
    </PageShell>
  );
}

/**
 * Danh sách allowlist "Luôn cho phép (project)" (D32).
 *
 * Đọc thẳng REST — nguồn sự thật là DB `project_tool_allows`, sống qua restart
 * và chia sẻ mọi user/agent con cùng project. Thu hồi chỉ dành cho admin;
 * server trả 403 `admin_required` khi RBAC bật mà role khác, client chỉ ẩn/
 * khoá nút cho đỡ bấm hụt chứ không tự phân quyền.
 */
function ProjectAllowlist({ isAdmin, lang, t }: { isAdmin: boolean; lang: Lang; t: Translate }) {
  const allows = useProjectAllows();
  const revoke = useRevokeProjectAllow();
  const rows = allows.data?.allows ?? [];

  return (
    <Panel className="flex flex-col gap-3">
      <div className="flex flex-wrap items-baseline justify-between gap-2">
        <h2 className="text-sm font-semibold">{t("tools.allowlist.title")}</h2>
        <p className="text-xs text-muted-foreground">{t("tools.allowlist.description")}</p>
      </div>
      {allows.isPending ? <LoadingState label={t("common.loading")} /> : null}
      {allows.isError ? <ErrorState onRetry={() => void allows.refetch()} /> : null}
      {allows.isSuccess && rows.length === 0 ? (
        <p className="text-xs text-muted-foreground">{t("tools.allowlist.empty")}</p>
      ) : null}
      {rows.length > 0 ? (
        <ul className="flex flex-col gap-2">
          {rows.map((row) => (
            <li
              key={`${row.project}/${row.tool}`}
              className="flex flex-wrap items-center gap-2 border-t border-rule pt-2 first:border-t-0 first:pt-0"
            >
              <span className="font-mono text-xs font-semibold break-all">{row.tool}</span>
              <span className="rounded-md border border-rule px-2 py-0.5 font-mono text-xs text-muted-foreground">
                {row.project}
              </span>
              <span className="text-xs text-muted-foreground">
                {formatDateTime(row.created_at, lang)} · {row.created_by}
              </span>
              <span className="ms-auto">
                <Button
                  variant="ghost"
                  size="sm"
                  className="rounded-full"
                  disabled={!isAdmin || revoke.isPending}
                  title={isAdmin ? undefined : t("tools.adminOnly")}
                  aria-label={t("tools.allowlist.revokeAria", { tool: row.tool, project: row.project })}
                  onClick={() => revoke.mutate({ tool: row.tool, project: row.project })}
                >
                  {t("tools.allowlist.revoke")}
                </Button>
              </span>
            </li>
          ))}
        </ul>
      ) : null}
      {revoke.isError ? <p className="text-xs text-alert">{t("tools.allowlist.revokeFailed")}</p> : null}
    </Panel>
  );
}

/** Đếm nhanh theo mức rủi ro + nguồn, và nói thẳng RBAC có đang cắt danh sách không. */
function Summary({ data, t }: { data: ToolListResponse; t: Translate }) {
  const dangerous = data.tools.filter((tool) => tool.risk === "dangerous").length;
  const confirm = data.tools.filter((tool) => tool.risk === "confirm").length;
  const safe = data.tools.filter((tool) => tool.risk === "safe").length;
  const mcp = data.tools.filter((tool) => tool.source === "mcp").length;
  // `total` là tổng registry: hai số lệch nhau là **tín hiệu**, không phải lỗi.
  const hidden = data.rbac_enabled && data.total > data.tools.length;

  return (
    <Panel className="flex flex-wrap items-center gap-x-6 gap-y-3">
      <Metric label={t("tools.count.visible")} value={data.tools.length} total={data.total} />
      <Metric label={t("tools.count.mcp")} value={mcp} />
      <RiskPill risk="dangerous" count={dangerous} t={t} />
      <RiskPill risk="confirm" count={confirm} t={t} />
      <RiskPill risk="safe" count={safe} t={t} />
      {hidden ? (
        <p className="w-full text-xs text-muted-foreground">
          {t("tools.hiddenByRole", {
            visible: data.tools.length,
            total: data.total,
            role: data.viewer_role,
          })}
        </p>
      ) : null}
    </Panel>
  );
}

function Metric({ label, value, total }: { label: string; value: number; total?: number }) {
  return (
    <div>
      <p className="text-xs text-muted-foreground">{label}</p>
      <p className="hub-num mt-1 text-xl font-bold">
        {value.toLocaleString()}
        {total !== undefined && total !== value ? (
          <span className="text-sm font-medium text-muted-foreground"> / {total.toLocaleString()}</span>
        ) : null}
      </p>
    </div>
  );
}

function RiskPill({ risk, count, t }: { risk: ToolDto["risk"]; count: number; t: Translate }) {
  const tone = riskTone(risk);
  return (
    <Badge tone={tone}>
      <StatusDot tone={tone} />
      {t(`confirm.risk.${risk}`)}
      <span className="hub-num font-semibold">{count}</span>
    </Badge>
  );
}

function ToolCard({ tool, isAdmin, t }: { tool: ToolDto; isAdmin: boolean; t: Translate }) {
  const tone = riskTone(tool.risk);
  const toggle = useSetToolEnabled();
  return (
    // Tool bị tắt vẫn hiển thị (để bật lại được) nhưng nhạt đi — không ẩn card,
    // vì ẩn là cách khiến người dùng không nhớ tool mình từng tắt.
    <Panel className={`flex flex-col gap-2 ${tool.enabled ? "" : "opacity-60"}`}>
      <div className="flex flex-wrap items-center gap-2">
        <h2 className="font-mono text-sm font-semibold break-all">{tool.name}</h2>
        {tool.description ? (
          <HelpHint
            title={tool.name}
            text={tool.description}
            label={t("tools.helpAria", { name: tool.name })}
            testId={`help-hint-tool-${tool.name}`}
          />
        ) : null}
        <Badge tone={tone}>
          <StatusDot tone={tone} />
          {t(`confirm.risk.${tool.risk}`)}
        </Badge>
        {tool.source === "mcp" && tool.mcp_server ? (
          <span className="font-mono text-xs text-muted-foreground">MCP · {tool.mcp_server}</span>
        ) : null}
        <span className="ms-auto flex items-center gap-2">
          <span className="text-xs text-muted-foreground">
            {tool.enabled ? t("tools.state.on") : t("tools.state.off")}
          </span>
          <Switch
            checked={tool.enabled}
            disabled={!isAdmin || toggle.isPending}
            aria-label={t("tools.toggleAria", { name: tool.name })}
            title={isAdmin ? undefined : t("tools.adminOnly")}
            onCheckedChange={(enabled) => {
              toggle.mutate({ name: tool.name, enabled });
            }}
          />
        </span>
      </div>
      {toggle.isError ? <p className="text-xs text-alert">{t("tools.toggleFailed")}</p> : null}
      <div className="flex flex-wrap items-center gap-1.5">
        {tool.untrusted ? (
          <span className="rounded-md border border-need/50 px-2 py-0.5 text-xs text-need">
            {t("tools.untrusted")}
          </span>
        ) : null}
        {tool.required_tags.map((tag) => (
          <span
            key={tag}
            className="rounded-md border border-rule px-2 py-0.5 font-mono text-xs text-muted-foreground"
          >
            {tag}
          </span>
        ))}
      </div>
    </Panel>
  );
}

/** Tìm theo tên, mô tả, tag hoặc tên MCP server — không phân biệt hoa thường. */
function matches(tool: ToolDto, needle: string): boolean {
  return (
    tool.name.toLowerCase().includes(needle) ||
    tool.description.toLowerCase().includes(needle) ||
    (tool.mcp_server?.toLowerCase().includes(needle) ?? false) ||
    tool.required_tags.some((tag) => tag.toLowerCase().includes(needle))
  );
}
