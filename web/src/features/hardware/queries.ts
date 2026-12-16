import { useQuery, useQueryClient } from "@tanstack/react-query";
import type { HardwareHistoryResponse, HardwareSnapshotResponse } from "@/api/bindings";
import { ApiRequestError, api } from "@/api/client";
import { queryKeys } from "@/features/auth/queries";

/** Metric xem được trên biểu đồ xu hướng — khớp enum phía server (`rest_hardware.rs`). */
export const HISTORY_METRICS = [
  "cpu_load",
  "cpu_temp",
  "ram_used_pct",
  "swap_used_pct",
  "disk_used_pct",
  "gpu_temp",
  "battery_pct",
  "net_rx_bps",
  "net_tx_bps",
] as const;

export type HistoryMetricName = (typeof HISTORY_METRICS)[number];

/** Khoảng thời gian chọn được trên biểu đồ (phút). */
export const HISTORY_RANGES = [15, 60, 1440] as const;
export type HistoryRangeMinutes = (typeof HISTORY_RANGES)[number];

/** `true` khi lỗi là 404 `module_disabled` — màn hình hiện trạng thái tắt, không retry. */
export function isModuleDisabled(error: unknown): boolean {
  return error instanceof ApiRequestError && error.status === 404;
}

/** `true` khi lỗi là 403 thiếu tag `hardware-read`. */
export function isForbidden(error: unknown): boolean {
  return error instanceof ApiRequestError && error.status === 403;
}

/**
 * Snapshot hiện tại — refetch theo `sample_interval_seconds` trả về từ server
 * (không hardcode ở client: server đổi cấu hình thì nhịp đổi theo).
 *
 * Khoá cache `queryKeys.hardware` **riêng** (K26): không dùng chung với màn khác
 * để invalidate lẻ không đánh trúng dữ liệu màn khác.
 */
export function useHardwareSnapshot() {
  const previousInterval = useQueryClient().getQueryData<HardwareSnapshotResponse>(
    queryKeys.hardware,
  )?.sample_interval_seconds;
  return useQuery({
    queryKey: queryKeys.hardware,
    queryFn: ({ signal }) => api.hardwareSnapshot(signal),
    refetchInterval: (query) => {
      const interval = query.state.data?.sample_interval_seconds ?? previousInterval ?? 30;
      return interval * 1000;
    },
    // Tab ẩn thì dừng — tiết kiệm tài nguyên, dữ liệu refetch ngay khi quay lại.
    refetchIntervalInBackground: false,
  });
}

/** Chuỗi một metric đã downsample — `scope` cho đĩa (mount), mạng (interface). */
export function useHardwareHistory(
  metric: HistoryMetricName,
  minutes: HistoryRangeMinutes,
  scope?: string | null,
  enabled = true,
) {
  return useQuery({
    queryKey: queryKeys.hardwareHistory(metric, minutes, scope),
    queryFn: ({ signal }) => api.hardwareHistory(metric, minutes, scope, signal),
    enabled,
  });
}

/** Sự kiện cảnh báo gần đây + rule đang firing. */
export function useHardwareAlerts(enabled = true) {
  return useQuery({
    queryKey: queryKeys.hardwareAlerts,
    queryFn: ({ signal }) => api.hardwareAlerts(50, signal),
    // Cùng nhịp với snapshot để huy hiệu + dải sự kiện không lệch dữ liệu.
    refetchInterval: 30_000,
    refetchIntervalInBackground: false,
    enabled,
  });
}

export type { HardwareHistoryResponse, HardwareSnapshotResponse };
