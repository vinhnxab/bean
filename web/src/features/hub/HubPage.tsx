import { useState } from "react";

import { ErrorState } from "@/components/ui/Page";
import { ConfirmQueue } from "@/features/hub/ConfirmQueue";
import { useAgents } from "@/features/hub/queries";
import { TopologySvg } from "@/features/hub/TopologySvg";
import { useI18n } from "@/i18n";

/**
 * Trang chủ — Dashboard với sơ đồ tô pô và bảng điều khiển thời gian thực.
 */
export function HubPage() {
  const { t } = useI18n();
  const agents = useAgents();
  const [speed, setSpeed] = useState(1);
  const [simulateAlert, setSimulateAlert] = useState(false);

  // Mô phỏng metrics (thực tế sẽ lấy từ API)
  const metrics = {
    completed: 42,
    processing: 8,
    qaRetry: 2,
    securityAlert: 1,
  };

  const relationships = {
    managed: 5,
    reviewed: 3,
    alerting: 2,
  };

  const activityLog = [
    { time: "14:32:15", action: "Security scan completed", status: "success" },
    { time: "14:30:48", action: "Task reassigned to QA team", status: "info" },
    { time: "14:28:22", action: "High priority alert triggered", status: "alert" },
    { time: "14:25:10", action: "Agent manager review approved", status: "success" },
    { time: "14:20:35", action: "Background sync started", status: "info" },
  ];

  return (
    <div className="relative mx-auto w-full max-w-7xl flex-1 px-4 py-6 sm:px-6 md:pb-10">
      {/* Holo grid background */}
      <div aria-hidden="true" className="holo-grid-bg pointer-events-none absolute inset-x-0 top-0 h-80" />

      <div className="relative space-y-6">
        <h1 className="sr-only">{t("hub.title")}</h1>

        {/* Top Controls */}
        <div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-4">
          {/* Speed Control */}
          <div className="rounded-md border border-rule bg-surface-raised p-4">
            <p className="mb-2 text-xs font-semibold uppercase tracking-wide text-ink-muted">
              Tốc độ mô phỏng
            </p>
            <div className="flex gap-2">
              {[0.5, 1, 2, 4].map((s) => (
                <button
                  type="button"
                  key={s}
                  onClick={() => setSpeed(s)}
                  className={`flex-1 rounded px-2 py-1 text-xs font-medium transition-colors ${
                    speed === s
                      ? "bg-live text-ink-raised"
                      : "border border-rule bg-surface hover:bg-surface-raised"
                  }`}
                >
                  {s}×
                </button>
              ))}
            </div>
            <p className="mt-2 text-xs text-ink-muted">Hiện tại: {speed}×</p>
          </div>

          {/* Alert Simulation */}
          <div className="rounded-md border border-rule bg-surface-raised p-4">
            <p className="mb-2 text-xs font-semibold uppercase tracking-wide text-ink-muted">
              Giả lập cảnh báo
            </p>
            <button
              type="button"
              onClick={() => setSimulateAlert(!simulateAlert)}
              className={`w-full rounded px-3 py-2 text-xs font-medium transition-colors ${
                simulateAlert
                  ? "bg-alert text-ink-raised"
                  : "border border-rule bg-surface hover:bg-surface-raised"
              }`}
            >
              {simulateAlert ? "🔴 Cảnh báo ON" : "⚪ Cảnh báo OFF"}
            </button>
            {simulateAlert && <p className="mt-2 text-xs text-alert">⚠️ Hệ thống giả lập cảnh báo đang bật</p>}
          </div>

          {/* Quick Stats */}
          <div className="rounded-md border border-rule bg-surface-raised p-4">
            <p className="mb-2 text-xs font-semibold uppercase tracking-wide text-ink-muted">
              Agents hoạt động
            </p>
            <p className="text-2xl font-bold text-live">{agents.data?.agents.length || 0}</p>
            <p className="text-xs text-ink-muted">Tổng số agent</p>
          </div>

          {/* System Status */}
          <div className="rounded-md border border-rule bg-surface-raised p-4">
            <p className="mb-2 text-xs font-semibold uppercase tracking-wide text-ink-muted">
              Trạng thái hệ thống
            </p>
            <div className="flex items-center gap-2">
              <div className="h-3 w-3 rounded-full bg-live" />
              <p className="text-xs font-medium">Hoạt động bình thường</p>
            </div>
          </div>
        </div>

        {/* Main Content */}
        {agents.isError ? (
          <ErrorState onRetry={() => void agents.refetch()} />
        ) : (
          <>
            {/* Topology */}
            <div className="space-y-4">
              <TopologySvg agents={agents.data?.agents ?? []} />
              <ConfirmQueue />
            </div>

            {/* Metrics Grid */}
            <div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-4">
              <div className="rounded-md border border-live bg-surface-raised p-4">
                <p className="text-xs font-semibold uppercase tracking-wide text-ink-muted">
                  Việc hoàn thành
                </p>
                <p className="mt-2 text-3xl font-bold text-live">{metrics.completed}</p>
              </div>
              <div className="rounded-md border border-need bg-surface-raised p-4">
                <p className="text-xs font-semibold uppercase tracking-wide text-ink-muted">Đang xử lý</p>
                <p className="mt-2 text-3xl font-bold text-need">{metrics.processing}</p>
              </div>
              <div className="rounded-md border border-alert bg-surface-raised p-4">
                <p className="text-xs font-semibold uppercase tracking-wide text-ink-muted">
                  QA yêu cầu làm lại
                </p>
                <p className="mt-2 text-3xl font-bold text-alert">{metrics.qaRetry}</p>
              </div>
              <div className="rounded-md border border-alert bg-surface-raised p-4">
                <p className="text-xs font-semibold uppercase tracking-wide text-ink-muted">
                  Cảnh báo bảo mật
                </p>
                <p className="mt-2 text-3xl font-bold text-alert">{metrics.securityAlert}</p>
              </div>
            </div>

            {/* Relationship Stats */}
            <div className="rounded-md border border-rule bg-surface-raised p-4">
              <p className="mb-4 text-sm font-semibold">Quan hệ Agents</p>
              <div className="grid gap-4 sm:grid-cols-3">
                <div className="flex items-center justify-between">
                  <span className="text-xs text-ink-muted">Điều phối</span>
                  <span className="text-lg font-bold text-live">{relationships.managed}</span>
                </div>
                <div className="flex items-center justify-between">
                  <span className="text-xs text-ink-muted">Duyệt hai chiều</span>
                  <span className="text-lg font-bold text-need">{relationships.reviewed}</span>
                </div>
                <div className="flex items-center justify-between">
                  <span className="text-xs text-ink-muted">Cảnh báo thẳng đến bạn</span>
                  <span className="text-lg font-bold text-alert">{relationships.alerting}</span>
                </div>
              </div>
            </div>

            {/* Activity Log */}
            <div className="rounded-md border border-rule bg-surface-raised p-4">
              <p className="mb-4 text-sm font-semibold">Nhật ký hoạt động</p>
              <div className="space-y-2">
                {activityLog.map((log, _idx) => (
                  <div
                    key={`${log.time}-${log.action}`}
                    className="flex items-start gap-3 border-b border-rule pb-2 text-xs last:border-0"
                  >
                    <span className="shrink-0 font-mono text-ink-muted">{log.time}</span>
                    <div className="min-w-0 flex-1">
                      <p className="text-ink-raised">{log.action}</p>
                    </div>
                    <span
                      className={`shrink-0 rounded-full px-2 py-0.5 font-medium ${
                        log.status === "success"
                          ? "bg-live/20 text-live"
                          : log.status === "alert"
                            ? "bg-alert/20 text-alert"
                            : "bg-need/20 text-need"
                      }`}
                    >
                      {log.status === "success" ? "✓" : log.status === "alert" ? "⚠" : "ℹ"}
                    </span>
                  </div>
                ))}
              </div>
            </div>
          </>
        )}
      </div>
    </div>
  );
}
