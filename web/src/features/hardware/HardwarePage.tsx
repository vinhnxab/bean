import { useState } from "react";
import type { HwAlertEventDto, HwSnapshotDto } from "@/api/bindings";
import { ErrorState, LoadingState, PageShell, Panel } from "@/components/ui/Page";
import {
  HISTORY_RANGES,
  type HistoryMetricName,
  type HistoryRangeMinutes,
  isForbidden,
  isModuleDisabled,
  useHardwareAlerts,
  useHardwareHistory,
  useHardwareSnapshot,
} from "@/features/hardware/queries";
import { formatBytesPerSecond, formatValue, TrendChart } from "@/features/hardware/TrendChart";
import { useI18n } from "@/i18n";
import type { MessageKey } from "@/i18n/vi";
import { formatBytes, formatDateTime } from "@/lib/format";

/**
 * Màn **Phần cứng** (M39) — chỉ đọc: snapshot hiện tại + xu hướng + dịch vụ +
 * sự kiện cảnh báo. Không có hành động nào điều khiển phần cứng (quạt, ép xung,
 * kill, tắt máy) — đây là ranh giới thiết kế D36, không phải hạn chế UI.
 *
 * # Bố cục bốn lớp (mục 12.1)
 *
 * PageShell `flex min-h-0 flex-col` → khung cha `flex-1 min-h-0 max-h-…` → mỗi
 * Panel `flex max-h-… flex-col` → khung danh sách `min-h-0 flex-1 overflow-y-auto`.
 * Chỉ khung trong cùng cuộn; trang và panel không phình theo dữ liệu.
 *
 * # `unavailable`
 *
 * Nguồn không có (container thiếu /sys, không GPU, smartctl thiếu quyền) hiện
 * "—" kèm lý do — **không bao giờ 0** (K26): 0% pin hoặc 0°C là nói dối.
 */
export function HardwarePage() {
  const { t } = useI18n();
  const snapshot = useHardwareSnapshot();
  const alerts = useHardwareAlerts(!snapshot.isError && !isModuleDisabled(snapshot.error));

  if (snapshot.isPending) {
    return (
      <PageShell title={t("hardware.title")} description={t("hardware.description")}>
        <LoadingState label={t("common.loading")} />
      </PageShell>
    );
  }
  if (snapshot.isError && isModuleDisabled(snapshot.error)) {
    return (
      <PageShell title={t("hardware.title")} description={t("hardware.description")}>
        <Panel>
          <p className="font-semibold">{t("hardware.disabled.title")}</p>
          <p className="mt-1 text-sm text-ink-muted">{t("hardware.disabled.description")}</p>
        </Panel>
      </PageShell>
    );
  }
  if (snapshot.isError && isForbidden(snapshot.error)) {
    return (
      <PageShell title={t("hardware.title")} description={t("hardware.description")}>
        <Panel>
          <p className="font-semibold">{t("hardware.forbidden.title")}</p>
          <p className="mt-1 text-sm text-ink-muted">{t("hardware.forbidden.description")}</p>
        </Panel>
      </PageShell>
    );
  }
  if (snapshot.isError || !snapshot.data) {
    return (
      <PageShell title={t("hardware.title")} description={t("hardware.description")}>
        <ErrorState onRetry={() => void snapshot.refetch()} />
      </PageShell>
    );
  }

  const data = snapshot.data;
  const firingCount = alerts.data?.firing.length ?? 0;

  return (
    <PageShell
      title={t("hardware.title")}
      description={t("hardware.description")}
      className="flex min-h-0 flex-col"
    >
      {/* Huy hiệu rule đang firing — đặt cạnh tiêu đề để thấy ngay khi vào trang. */}
      {firingCount > 0 ? (
        <p
          className="mb-3 inline-flex w-fit items-center gap-2 rounded-full bg-alert/10 px-3 py-1 text-sm font-semibold text-alert"
          role="status"
        >
          {t("hardware.alerts.firingBadge", { count: firingCount })}
        </p>
      ) : null}
      <div className="grid flex-1 min-h-0 max-h-[calc(100svh_-_16rem)] gap-4 grid-cols-1 auto-rows-min lg:grid-cols-3">
        <div className="grid gap-3 grid-cols-2 sm:grid-cols-3 lg:col-span-3 xl:grid-cols-6">
          <CpuCard snapshot={data.snapshot} />
          <MemoryCard snapshot={data.snapshot} />
          <DiskCard snapshot={data.snapshot} />
          <NetworkCard snapshot={data.snapshot} />
          <GpuCard snapshot={data.snapshot} />
          <PowerCard snapshot={data.snapshot} />
        </div>
        <TrendPanel snapshot={data.snapshot} className="lg:col-span-2" />
        <AlertsPanel events={alerts.data?.events ?? []} loading={alerts.isPending} />
        <ServicesPanel snapshot={data.snapshot} className="lg:col-span-3" />
      </div>
    </PageShell>
  );
}

/** Màu theo ngưỡng cố định trong code (D36) — không dùng màu để trang trí. */
function percentTone(pct: number | null): "ok" | "need" | "alert" | "muted" {
  if (pct === null) return "muted";
  if (pct >= 95) return "alert";
  if (pct >= 85) return "need";
  return "ok";
}

/** Nhiệt độ: ≥90°C đỏ, ≥80°C cam — ranh giới đọc lướt được một cái là hiểu. */
function tempTone(temp: number | null): "ok" | "need" | "alert" | "muted" {
  if (temp === null) return "muted";
  if (temp >= 90) return "alert";
  if (temp >= 80) return "need";
  return "ok";
}

function MetricCard({
  title,
  value,
  tone,
  sub,
  reason,
}: {
  title: string;
  value: string;
  tone: "ok" | "need" | "alert" | "muted";
  sub?: string;
  reason?: string | null;
}) {
  const valueClass =
    tone === "alert"
      ? "text-alert"
      : tone === "need"
        ? "text-need"
        : tone === "ok"
          ? "text-ink"
          : "text-ink-muted";
  return (
    <div className="glass rounded-2xl border border-border p-3">
      <p className="text-xs text-ink-muted">{title}</p>
      <p className={`hub-num mt-1 text-xl font-bold ${valueClass}`}>{value}</p>
      {sub ? <p className="mt-0.5 truncate text-xs text-ink-muted">{sub}</p> : null}
      {reason ? <p className="mt-0.5 line-clamp-2 text-[11px] text-ink-muted">{reason}</p> : null}
    </div>
  );
}

function CpuCard({ snapshot }: { snapshot: HwSnapshotDto }) {
  const { t } = useI18n();
  if (!snapshot.cpu.available) {
    return (
      <MetricCard
        title={t("hardware.cards.cpu")}
        value="—"
        tone="muted"
        reason={snapshot.cpu.reason ?? t("hardware.unavailable")}
      />
    );
  }
  // Kiểu ts-rs sinh `field?: T` — chuẩn hoá về `?? null` trước khi so sánh/định dạng,
  // nếu không `undefined` lọt qua `!== null` và hiện "NaN%" (đúng kiểu, sai dữ liệu).
  const temp = snapshot.cpu.temp_c ?? null;
  const load = snapshot.cpu.load_pct ?? null;
  const tone = tempTone(temp);
  return (
    <MetricCard
      title={t("hardware.cards.cpu")}
      value={load !== null ? `${formatValue(load)}%` : "—"}
      tone={tone}
      sub={[
        temp !== null ? `${formatValue(temp)}°C` : null,
        snapshot.cpu.load_avg
          ? `${formatValue(snapshot.cpu.load_avg.one)} ${formatValue(snapshot.cpu.load_avg.five)} ${formatValue(snapshot.cpu.load_avg.fifteen)}`
          : null,
      ]
        .filter(Boolean)
        .join(" · ")}
    />
  );
}

function MemoryCard({ snapshot }: { snapshot: HwSnapshotDto }) {
  const { t } = useI18n();
  if (!snapshot.memory.available) {
    return (
      <MetricCard
        title={t("hardware.cards.ram")}
        value="—"
        tone="muted"
        reason={snapshot.memory.reason ?? t("hardware.unavailable")}
      />
    );
  }
  const used = snapshot.memory.used_pct ?? null;
  return (
    <MetricCard
      title={t("hardware.cards.ram")}
      value={used !== null ? `${formatValue(used)}%` : "—"}
      tone={percentTone(used)}
      sub={
        snapshot.memory.available_kb !== undefined && snapshot.memory.total_kb !== undefined
          ? `${formatBytes(snapshot.memory.available_kb * 1024)} ${t("hardware.of")} ${formatBytes(snapshot.memory.total_kb * 1024)}`
          : undefined
      }
    />
  );
}

function DiskCard({ snapshot }: { snapshot: HwSnapshotDto }) {
  const { t } = useI18n();
  if (!snapshot.disks.available) {
    return (
      <MetricCard
        title={t("hardware.cards.disk")}
        value="—"
        tone="muted"
        reason={snapshot.disks.reason ?? t("hardware.unavailable")}
      />
    );
  }
  // Mount đầy nhất đại diện cho thẻ — chi tiết từng mount ở biểu đồ xu hướng.
  const busiest = snapshot.disks.mounts.reduce<(typeof snapshot.disks.mounts)[number] | null>(
    (max, mount) => ((max?.used_pct ?? -1) >= (mount.used_pct ?? -1) ? max : mount),
    null,
  );
  const used = busiest?.used_pct ?? null;
  return (
    <MetricCard
      title={t("hardware.cards.disk")}
      value={used !== null ? `${formatValue(used)}%` : "—"}
      tone={percentTone(used)}
      sub={busiest ? busiest.mount : undefined}
    />
  );
}

function NetworkCard({ snapshot }: { snapshot: HwSnapshotDto }) {
  const { t } = useI18n();
  if (!snapshot.network.available) {
    return (
      <MetricCard
        title={t("hardware.cards.network")}
        value="—"
        tone="muted"
        reason={snapshot.network.reason ?? t("hardware.unavailable")}
      />
    );
  }
  // Loại `lo` — bộ đếm loopback không nói lên điều gì về mạng thật.
  const external = snapshot.network.interfaces.filter((iface) => iface.name !== "lo");
  const rx = external.reduce((sum, iface) => sum + (iface.rx_bps ?? 0), 0);
  const tx = external.reduce((sum, iface) => sum + (iface.tx_bps ?? 0), 0);
  return (
    <MetricCard
      title={t("hardware.cards.network")}
      value={external.length > 0 ? formatBytesPerSecond(rx) : "—"}
      tone="ok"
      sub={external.length > 0 ? `↓ ${formatBytesPerSecond(rx)} · ↑ ${formatBytesPerSecond(tx)}` : undefined}
    />
  );
}

function GpuCard({ snapshot }: { snapshot: HwSnapshotDto }) {
  const { t } = useI18n();
  if (!snapshot.gpu.available || snapshot.gpu.gpus.length === 0) {
    return (
      <MetricCard
        title={t("hardware.cards.gpu")}
        value="—"
        tone="muted"
        reason={snapshot.gpu.reason ?? t("hardware.unavailable")}
      />
    );
  }
  const hottest = snapshot.gpu.gpus.reduce((max, gpu) =>
    (max?.temp_c ?? -1) >= (gpu.temp_c ?? -1) ? max : gpu,
  );
  const temp = hottest.temp_c ?? null;
  return (
    <MetricCard
      title={t("hardware.cards.gpu")}
      value={temp !== null ? `${formatValue(temp)}°C` : "—"}
      tone={tempTone(temp)}
      sub={hottest.name}
    />
  );
}

function PowerCard({ snapshot }: { snapshot: HwSnapshotDto }) {
  const { t } = useI18n();
  if (!snapshot.power.available) {
    return (
      <MetricCard
        title={t("hardware.cards.power")}
        value="—"
        tone="muted"
        reason={snapshot.power.reason ?? t("hardware.unavailable")}
      />
    );
  }
  const battery = snapshot.power.sources.find((source) => source.kind === "battery");
  if (!battery) {
    return (
      <MetricCard title={t("hardware.cards.power")} value="AC" tone="ok" sub={t("hardware.power.acOnly")} />
    );
  }
  const pct = battery.capacity_pct ?? null;
  // Pin yếu màu cam, gần cạn màu đỏ — cùng ngôn ngữ với đĩa.
  const tone = pct === null ? "muted" : pct <= 10 ? "alert" : pct <= 20 ? "need" : "ok";
  return (
    <MetricCard
      title={t("hardware.cards.power")}
      value={pct !== null ? `${formatValue(pct)}%` : "—"}
      tone={tone}
      sub={battery.status ?? undefined}
    />
  );
}

/** Dải chọn metric + khoảng thời gian, biểu đồ vẽ bằng SVG thuần. */
function TrendPanel({ snapshot, className = "" }: { snapshot: HwSnapshotDto; className?: string }) {
  const { t } = useI18n();
  const [metric, setMetric] = useState<HistoryMetricName>("cpu_load");
  const [range, setRange] = useState<HistoryRangeMinutes>(60);
  const needsMount = metric === "disk_used_pct";
  const needsIface = metric === "net_rx_bps" || metric === "net_tx_bps";
  const mounts = snapshot.disks.available ? snapshot.disks.mounts.map((mount) => mount.mount) : [];
  const ifaces = snapshot.network.available
    ? snapshot.network.interfaces.filter((iface) => iface.name !== "lo").map((iface) => iface.name)
    : [];
  const [scope, setScope] = useState<string | null>(null);
  const effectiveScope = needsMount
    ? scope !== null && mounts.includes(scope)
      ? scope
      : (mounts[0] ?? "/")
    : needsIface
      ? scope !== null && ifaces.includes(scope)
        ? scope
        : (ifaces[0] ?? null)
      : null;
  const history = useHardwareHistory(metric, range, effectiveScope);
  const unit = metricUnit(metric);

  return (
    <Panel className={`flex max-h-[calc(100svh_-_16rem)] flex-col ${className}`}>
      <div className="flex shrink-0 flex-wrap items-center justify-between gap-2">
        <h2 className="text-sm font-semibold">{t("hardware.chart.title")}</h2>
        <fieldset className="flex flex-wrap gap-1">
          <legend className="sr-only">{t("hardware.chart.metricLabel")}</legend>
          {(["cpu_load", "cpu_temp", "ram_used_pct", "disk_used_pct", "net_rx_bps"] as const).map((name) => (
            <button
              key={name}
              type="button"
              onClick={() => setMetric(name)}
              aria-pressed={metric === name}
              className={`rounded-lg px-2.5 py-1 text-xs font-medium transition-colors ${
                metric === name ? "bg-brand text-brand-ink" : "text-ink-muted hover:bg-accent hover:text-ink"
              }`}
            >
              {t(`hardware.metric.${name}`)}
            </button>
          ))}
        </fieldset>
        <fieldset className="flex gap-1">
          <legend className="sr-only">{t("hardware.chart.rangeLabel")}</legend>
          {HISTORY_RANGES.map((minutes) => (
            <button
              key={minutes}
              type="button"
              onClick={() => setRange(minutes)}
              aria-pressed={range === minutes}
              className={`rounded-lg px-2.5 py-1 text-xs font-medium transition-colors ${
                range === minutes
                  ? "bg-brand text-brand-ink"
                  : "text-ink-muted hover:bg-accent hover:text-ink"
              }`}
            >
              {minutes === 15
                ? t("hardware.chart.range15m")
                : minutes === 60
                  ? t("hardware.chart.range1h")
                  : t("hardware.chart.range24h")}
            </button>
          ))}
        </fieldset>
      </div>
      {needsMount && mounts.length > 0 ? (
        <ScopeSelect
          label={t("hardware.scope.mount")}
          options={mounts}
          value={effectiveScope ?? "/"}
          onChange={setScope}
        />
      ) : null}
      {needsIface && ifaces.length > 0 ? (
        <ScopeSelect
          label={t("hardware.scope.interface")}
          options={ifaces}
          value={effectiveScope ?? ifaces[0] ?? ""}
          onChange={setScope}
        />
      ) : null}
      <div className="mt-3 min-h-0 flex-1">
        {history.isPending ? (
          <LoadingState label={t("common.loading")} />
        ) : history.isError ? (
          <ErrorState onRetry={() => void history.refetch()} />
        ) : (
          <TrendChart points={history.data?.points ?? []} unit={unit} label={t("hardware.chart.title")} />
        )}
      </div>
    </Panel>
  );
}

function ScopeSelect({
  label,
  options,
  value,
  onChange,
}: {
  label: string;
  options: string[];
  value: string;
  onChange: (value: string) => void;
}) {
  const { t } = useI18n();
  return (
    <label className="mt-2 flex shrink-0 items-center gap-2 text-xs text-ink-muted">
      {label}
      <select
        value={value}
        onChange={(event) => onChange(event.target.value)}
        className="field-input max-w-48 py-1 text-xs"
        aria-label={label}
      >
        {options.map((option) => (
          <option key={option} value={option}>
            {option}
          </option>
        ))}
      </select>
      {options.length === 0 ? <span>{t("hardware.unavailable")}</span> : null}
    </label>
  );
}

/** Bảng dịch vụ systemd — trạng thái, không có nút restart (chỉ đọc). */
function ServicesPanel({ snapshot, className = "" }: { snapshot: HwSnapshotDto; className?: string }) {
  const { t } = useI18n();
  if (!snapshot.services.available) {
    return (
      <Panel className={className}>
        <h2 className="text-sm font-semibold">{t("hardware.services.title")}</h2>
        <p className="mt-2 text-sm text-ink-muted">{snapshot.services.reason ?? t("hardware.unavailable")}</p>
      </Panel>
    );
  }
  return (
    <Panel className={`flex max-h-[calc(100svh_-_16rem)] flex-col ${className}`}>
      <h2 className="shrink-0 text-sm font-semibold">{t("hardware.services.title")}</h2>
      <div className="mt-2 min-h-0 flex-1 overflow-y-auto px-1 pb-1">
        <table className="w-full text-sm">
          <thead className="sticky top-0 bg-card text-left text-xs text-ink-muted">
            <tr>
              <th scope="col" className="px-2 py-1.5 font-medium">
                {t("hardware.services.name")}
              </th>
              <th scope="col" className="px-2 py-1.5 font-medium">
                {t("hardware.services.unit")}
              </th>
              <th scope="col" className="px-2 py-1.5 font-medium">
                {t("hardware.services.state")}
              </th>
            </tr>
          </thead>
          <tbody>
            {snapshot.services.services.map((service) => (
              <tr key={service.unit} className="border-t border-rule/60">
                <td className="px-2 py-1.5 font-medium">{service.name}</td>
                <td className="px-2 py-1.5 font-mono text-xs">{service.unit}</td>
                <td className="px-2 py-1.5">
                  {service.active === undefined ? (
                    <span className="text-ink-muted">{service.state ?? "—"}</span>
                  ) : service.active ? (
                    <span className="rounded-full bg-live/10 px-2 py-0.5 text-xs font-medium text-live">
                      {service.state ?? t("hardware.services.active")}
                    </span>
                  ) : (
                    <span className="rounded-full bg-alert/10 px-2 py-0.5 text-xs font-medium text-alert">
                      {service.state ?? t("hardware.services.inactive")}
                    </span>
                  )}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </Panel>
  );
}

/**
 * `event.severity`/`event.state` là `string` (DTO không ràng buộc enum phía client)
 * nên khoá i18n phải map tường minh — template literal không qua được union `MessageKey`.
 * Giá trị lạ hiển thị nguyên chuỗi thay vì khoá rỗng.
 */
const SEVERITY_KEYS: Record<string, MessageKey> = {
  low: "hardware.severity.low",
  medium: "hardware.severity.medium",
  high: "hardware.severity.high",
};

const STATE_KEYS: Record<string, MessageKey> = {
  firing: "hardware.state.firing",
  resolved: "hardware.state.resolved",
  data_lost: "hardware.state.data_lost",
};

/** Dải sự kiện cảnh báo gần đây + màu theo severity. */
function AlertsPanel({ events, loading }: { events: HwAlertEventDto[]; loading: boolean }) {
  const { t } = useI18n();
  return (
    <Panel className="flex max-h-[calc(100svh_-_16rem)] flex-col">
      <h2 className="shrink-0 text-sm font-semibold">{t("hardware.alerts.title")}</h2>
      <div className="mt-2 min-h-0 flex-1 overflow-y-auto px-1 pb-1">
        {loading ? <LoadingState label={t("common.loading")} /> : null}
        {!loading && events.length === 0 ? (
          <p className="py-6 text-center text-sm text-ink-muted">{t("hardware.alerts.empty")}</p>
        ) : null}
        <ul className="space-y-2">
          {events.map((event) => (
            <li
              key={event.id}
              className={`rounded-xl border p-2.5 text-sm ${
                event.severity === "high"
                  ? "border-alert/40 bg-alert/5"
                  : event.severity === "medium"
                    ? "border-need/40 bg-need/5"
                    : "border-rule bg-transparent"
              }`}
            >
              <div className="flex items-baseline justify-between gap-2">
                <span className="font-mono text-xs">{event.rule_key}</span>
                <span
                  className={`text-xs font-semibold ${
                    event.severity === "high"
                      ? "text-alert"
                      : event.severity === "medium"
                        ? "text-need"
                        : "text-ink-muted"
                  }`}
                >
                  {SEVERITY_KEYS[event.severity] ? t(SEVERITY_KEYS[event.severity]) : event.severity}
                </span>
              </div>
              <p className="mt-1">{event.message}</p>
              <p className="mt-1 text-xs text-ink-muted">
                <span>{STATE_KEYS[event.state] ? t(STATE_KEYS[event.state]) : event.state}</span> ·{" "}
                <span>{formatDateTime(event.at)}</span>
              </p>
            </li>
          ))}
        </ul>
      </div>
    </Panel>
  );
}

/** Đơn vị hiển thị theo metric. */
function metricUnit(metric: HistoryMetricName): string {
  if (metric === "cpu_temp" || metric === "gpu_temp") return "°C";
  if (metric === "net_rx_bps" || metric === "net_tx_bps") return "B/s";
  return "%";
}
