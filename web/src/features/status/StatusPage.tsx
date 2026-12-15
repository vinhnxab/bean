import type { SystemResponse } from "@/api/bindings";
import { ErrorState, LoadingState, PageShell, Panel } from "@/components/ui/Page";
import { useStatus } from "@/features/status/queries";
import { useSystem } from "@/features/system/queries";
import { useUsage } from "@/features/usage/queries";
import { UsageBars } from "@/features/usage/UsageBars";
import { useI18n } from "@/i18n";
import { formatUptime } from "@/lib/format";
import { roleName } from "@/lib/roles";

/**
 * Màn **Trạng thái** — ba lớp thông tin khác nhau, đặt cạnh nhau nhưng không trộn:
 *
 * * `/api/status` — nhịp sống (phiên bản, model, token hôm nay, uptime, kênh đang chạy)
 * * `/api/usage` — xu hướng 14 ngày, thứ mà một con số hôm nay không kể được
 * * `/api/system` — cấu hình vận hành (sandbox, kênh, role), **đã khử secret**
 *
 * # Vì sao mọi thứ đều chữ nhỏ
 *
 * Trang này là **bảng tham chiếu**, không phải trang hành động: người dùng đọc
 * lướt để trả lời "đang chạy gì, tốn bao nhiêu, cấu hình ra sao". Con số to
 * (`text-2xl` bold) là ngôn ngữ của trang cần ra quyết định; ở đây nó chỉ thêm
 * chiều cao mà không thêm thông tin — nên mọi giá trị dừng ở `text-sm` với
 * `hub-num` (chữ số tabular) để vẫn đọc được cột.
 *
 * # Vì sao model/budget không lặp lại ở panel cấu hình
 *
 * Một sự thật, một chỗ hiển thị. Lặp lại nghĩa là hai nơi có thể lệch nhau khi API
 * đổi, và người dùng không biết ô nào đúng.
 */
export function StatusPage() {
  const { t } = useI18n();
  const status = useStatus();
  const usage = useUsage();
  const system = useSystem();
  const data = status.data;

  return (
    <PageShell title={t("status.title")} description={t("status.description")}>
      {status.isPending ? <LoadingState label={t("common.loading")} /> : null}
      {status.isError ? <ErrorState onRetry={() => void status.refetch()} /> : null}
      {data ? (
        <div className="space-y-4">
          <Panel>
            <dl className="grid grid-cols-2 gap-x-6 gap-y-4 sm:grid-cols-4">
              <Stat label={t("status.version")} value={data.version} mono />
              <Stat label={t("status.model")} value={data.model} mono />
              <Stat label={t("status.uptime")} value={formatUptime(data.uptime_seconds)} mono />
              <Stat label={t("status.maxSteps")} value={data.max_steps.toLocaleString()} mono />
            </dl>
            <div className="mt-4 border-t border-border/60 pt-3">
              <p className="text-xs font-medium text-muted-foreground">{t("status.channels")}</p>
              {data.channels.length > 0 ? (
                <ul className="mt-1.5 flex flex-wrap gap-1.5">
                  {data.channels.map((channel) => (
                    <li
                      key={channel}
                      className="rounded-full bg-live/10 px-2.5 py-0.5 text-xs font-medium text-live"
                    >
                      {channel}
                    </li>
                  ))}
                </ul>
              ) : (
                <p className="mt-1 text-xs text-muted-foreground">{t("status.noChannels")}</p>
              )}
            </div>
          </Panel>

          <div className="grid gap-4 lg:grid-cols-2">
            <Panel>
              <div className="space-y-3">
                <BudgetBar
                  label={t("status.tokenUsage")}
                  used={data.tokens_used}
                  budget={data.daily_token_budget}
                  exceededLabel={t("status.budgetExceeded")}
                />
                {data.role !== undefined ? (
                  <BudgetBar
                    label={t("status.roleTokenUsage", { role: data.role })}
                    used={data.role_tokens_used ?? 0}
                    budget={data.role_daily_token_budget ?? 0}
                    exceededLabel={t("status.budgetExceeded")}
                  />
                ) : null}
              </div>
            </Panel>
            {usage.data ? <UsageBars days={usage.data.days} budget={usage.data.daily_token_budget} /> : null}
          </div>
        </div>
      ) : null}

      {system.data ? (
        <div className="mt-4">
          <SystemPanel system={system.data} />
        </div>
      ) : null}
    </PageShell>
  );
}

/** Ô số liệu nhỏ trong dải runtime — nhãn `text-xs`, giá trị `text-sm`. */
function Stat({ label, value, mono = false }: { label: string; value: string; mono?: boolean }) {
  return (
    <div>
      <dt className="text-xs text-muted-foreground">{label}</dt>
      <dd className={`mt-0.5 break-words text-sm ${mono ? "font-mono" : "hub-num font-semibold"}`}>
        {value}
      </dd>
    </div>
  );
}

/**
 * Thanh ngân sách token — dùng chung cho toàn instance và cho role (M21.7).
 *
 * # Vì sao hai thanh thay vì một thanh gộp
 *
 * Agent loop chặn lượt bằng **hai** trần độc lập (`ensure_daily_budget` +
 * `ensure_role_daily_budget`): một thanh gộp không thể nói "còn dư nhưng role
 * của bạn đã cạn" — đúng trường hợp Developer làm hết hạn mức riêng của mình
 * dù toàn instance còn nhiều.
 */
function BudgetBar({
  label,
  used,
  budget,
  exceededLabel,
}: {
  label: string;
  used: number;
  budget: number;
  exceededLabel: string;
}) {
  const percent = budget > 0 ? Math.min(100, Math.round((used / budget) * 100)) : 0;
  const overBudget = used > budget;

  return (
    <div>
      <div className="flex flex-wrap items-baseline justify-between gap-x-3 gap-y-0.5">
        <p className="text-xs font-medium text-muted-foreground">{label}</p>
        <p className="hub-num text-sm font-semibold">
          {used.toLocaleString()}{" "}
          <span className="font-normal text-muted-foreground">/ {budget.toLocaleString()}</span>
        </p>
      </div>
      <div
        className="mt-1.5 h-1.5 overflow-hidden rounded-full bg-accent"
        role="progressbar"
        aria-valuenow={percent}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-label={label}
      >
        <div
          className={`h-full rounded-full ${overBudget ? "bg-alert" : "bg-live"}`}
          style={{ width: `${percent}%` }}
        />
      </div>
      <p
        className={`mt-1 text-right text-xs ${overBudget ? "font-semibold text-alert" : "text-muted-foreground"}`}
      >
        {overBudget ? exceededLabel : `${percent}%`}
      </p>
    </div>
  );
}

/**
 * Cấu hình vận hành từ `/api/system`.
 *
 * Panel này tồn tại để trả lời câu hỏi mà log mới trả lời được: "lệnh shell có đang
 * chạy trong sandbox không, có mạng không, ai được vào". Vì dữ liệu đã được server
 * khử secret, ở đây **không có** chỗ nào để vô tình in API key hay bot token — và
 * cũng không có lý do gì để thêm vào.
 *
 * # Bố cục
 *
 * Sandbox và kênh đặt cạnh nhau (cùng là "cấu hình tĩnh"); panel RBAC trải rộng
 * với lưới hai cột bên trong — roles/projects bên trái, tool groups/features bên
 * phải — để panel không chạy dài xuống dưới khi role nhiều.
 */
function SystemPanel({ system }: { system: SystemResponse }) {
  const { t } = useI18n();
  const yes = t("system.on");
  const no = t("system.off");

  return (
    <div className="grid gap-4 lg:grid-cols-2">
      <Panel>
        <h2 className="text-sm font-semibold">{t("system.sandbox")}</h2>
        <dl className="mt-2.5 space-y-1 text-sm">
          <Row
            label={t("system.sandboxMode")}
            value={
              system.sandbox.mode === "host"
                ? `${system.sandbox.mode} · ${t("system.hostWarning")}`
                : system.sandbox.mode
            }
            mono
          />
          <Row label={t("system.sandboxNetwork")} value={system.sandbox.network ? yes : no} />
          <Row label={t("system.image")} value={system.sandbox.image} mono />
          <Row
            label={t("system.limits")}
            value={`${system.sandbox.memory} · ${system.sandbox.cpus} CPU · ${system.sandbox.pids_limit} proc`}
          />
          <Row
            label={t("system.commandTimeout")}
            value={t("system.seconds", { seconds: system.sandbox.timeout_seconds })}
          />
        </dl>
      </Panel>

      <Panel>
        <h2 className="text-sm font-semibold">{t("system.channels")}</h2>
        <dl className="mt-2.5 space-y-1 text-sm">
          <Row label={t("system.web")} value={system.web.enabled ? system.web.bind : no} mono />
          <Row
            label={t("system.allowRemote")}
            value={system.web.allow_remote ? `${yes} · ${t("system.allowRemoteHint")}` : no}
          />
          <Row
            label={t("system.sessionTtl")}
            value={t("system.hours", { hours: system.web.session_ttl_hours })}
          />
          <Row
            label={t("system.telegram")}
            value={
              system.telegram.enabled
                ? t("system.telegramUsers", { count: system.telegram.allowed_users })
                : no
            }
          />
          <Row label={t("system.timezone")} value={system.timezone} mono />
          <Row label={t("system.provider")} value={system.provider} mono />
          <Row label={t("system.apiKeyEnv")} value={system.api_key_env} mono />
        </dl>
      </Panel>

      <Panel className="lg:col-span-2">
        <div className="grid gap-x-8 gap-y-5 sm:grid-cols-2">
          <div>
            <h2 className="text-sm font-semibold">{t("system.roles")}</h2>
            {system.rbac_enabled ? (
              <ul className="mt-2 space-y-1.5">
                {system.roles.map((role) => (
                  <li key={role.name} className="flex flex-wrap items-center gap-1.5 text-sm">
                    <span className="font-mono text-xs font-semibold">{roleName(t, role.name)}</span>
                    {role.tool_tags.map((tag) => (
                      <Chip key={tag} text={tag} />
                    ))}
                    {role.forbid_tags.map((tag) => (
                      <Chip key={`forbid-${tag}`} text={`¬${tag}`} alert />
                    ))}
                  </li>
                ))}
              </ul>
            ) : (
              <p className="mt-2 text-sm text-muted-foreground">{t("system.rbacOff")}</p>
            )}

            <h3 className="mt-4 text-sm font-semibold">{t("system.projects")}</h3>
            <div className="mt-1.5 flex flex-wrap gap-1.5">
              {system.projects.map((project) => (
                <Chip key={project} text={project} />
              ))}
            </div>
          </div>

          <div>
            <h2 className="text-sm font-semibold">{t("system.toolGroups")}</h2>
            <div className="mt-1.5 flex flex-wrap gap-1.5">
              {system.tool_groups.map((group) => (
                <Chip key={group} text={group} />
              ))}
            </div>

            <h3 className="mt-4 text-sm font-semibold">{t("system.features")}</h3>
            <dl className="mt-1.5 grid gap-1 text-sm sm:grid-cols-2">
              <Row label={t("system.learning")} value={system.learning_enabled ? yes : no} />
              <Row label={t("system.mcpServer")} value={system.mcp_server_enabled ? yes : no} />
              <Row label={t("system.browser")} value={system.browser_enabled ? yes : no} />
              <Row label={t("system.mcpClients")} value={system.mcp_clients.toLocaleString()} />
            </dl>
          </div>
        </div>
      </Panel>
    </div>
  );
}

function Row({ label, value, mono = false }: { label: string; value: string; mono?: boolean }) {
  return (
    <div className="flex flex-wrap items-baseline justify-between gap-2">
      <dt className="text-muted-foreground">{label}</dt>
      <dd className={mono ? "text-right font-mono text-xs break-all" : "text-right font-medium"}>{value}</dd>
    </div>
  );
}

function Chip({ text, alert = false }: { text: string; alert?: boolean }) {
  return (
    <span
      className={
        alert
          ? "rounded-md border border-alert/50 px-2 py-0.5 font-mono text-xs text-alert"
          : "rounded-md border border-rule px-2 py-0.5 font-mono text-xs text-muted-foreground"
      }
    >
      {text}
    </span>
  );
}
