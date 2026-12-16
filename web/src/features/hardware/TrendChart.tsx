import { useId } from "react";
import type { HwSeriesPointDto } from "@/api/bindings";
import { useI18n } from "@/i18n";
import { formatDateTime } from "@/lib/format";

/**
 * Biểu đồ xu hướng SVG thuần — **không** thêm dependency biểu đồ.
 *
 * # Vì sao SVG tay
 *
 * Một đường dữ liệu + trục nhãn tối thiểu: thư viện biểu đồ (recharts, chart.js)
 * kéo theo hàng trăm KB cho một use case, và quy tắc 15.10 cấm thêm dependency
 * web không cần thiết. SVG tay đủ cho: path dữ liệu, gradient dần mờ dưới đường,
 * nhãn đầu/cuối trục thời gian và giá trị max — mọi thứ ngoài phạm vi này là
 * dấu hiệu cần thư viện, không phải dấu hiệu cần thêm code tay.
 *
 * # Xử lý dữ liệu
 *
 * Điểm `v` có thể là 0 hợp lệ (metric %) — **không** lọc tại đây, server đã lọc
 * unavailable. Mảng dưới 2 điểm: hiện thông báo "chưa đủ dữ liệu" thay vì vẽ
 * đường hư.
 */
export function TrendChart({
  points,
  unit,
  label,
}: {
  points: HwSeriesPointDto[];
  unit: string;
  label: string;
}) {
  const { t } = useI18n();
  const gradientId = useId();

  if (points.length < 2) {
    return (
      <div className="flex h-40 items-center justify-center rounded-xl border border-dashed border-rule text-sm text-ink-muted">
        {t("hardware.chart.notEnough")}
      </div>
    );
  }

  const width = 600;
  const height = 160;
  const padX = 8;
  const padY = 12;
  const values = points.map((point) => point.v);
  const max = Math.max(...values);
  // Đáy 0 cho mọi metric có nghĩa vật lý (%, bytes/s); max == 0 ⇒ dựng trần 1
  // để không chia 0 (đường phẳng sát đáy, đúng dữ liệu).
  const low = 0;
  const high = max === low ? low + 1 : max;
  const spanX = width - padX * 2;
  const spanY = height - padY * 2;
  const x = (index: number) => padX + (index / (points.length - 1)) * spanX;
  const y = (value: number) => padY + spanY - ((value - low) / (high - low)) * spanY;
  const line = points.map((point, index) => `${index === 0 ? "M" : "L"}${x(index)},${y(point.v)}`).join(" ");
  const area = `${line} L${x(points.length - 1)},${height - padY} L${x(0)},${height - padY} Z`;
  const first = points[0];
  const last = points[points.length - 1];

  return (
    <figure aria-label={label}>
      <svg viewBox={`0 0 ${width} ${height}`} className="h-40 w-full" role="img" aria-hidden="true">
        <defs>
          <linearGradient id={gradientId} x1="0" y1="0" x2="0" y2="1">
            <stop offset="0%" stopColor="var(--brand)" stopOpacity="0.35" />
            <stop offset="100%" stopColor="var(--brand)" stopOpacity="0" />
          </linearGradient>
        </defs>
        <path d={area} fill={`url(#${gradientId})`} />
        <path
          d={line}
          fill="none"
          stroke="var(--brand)"
          strokeWidth="2"
          strokeLinejoin="round"
          strokeLinecap="round"
        />
      </svg>
      <figcaption className="mt-1 flex items-baseline justify-between gap-2 text-xs text-ink-muted">
        <span>{formatDateTime(first.t)}</span>
        <span className="hub-num font-medium text-ink">
          {formatValue(last.v)} {unit} · max {formatValue(max)} {unit}
        </span>
        <span>{formatDateTime(last.t)}</span>
      </figcaption>
    </figure>
  );
}

/** Định dạng giá trị số: nguyên giữ nguyên, thập phân tối đa 1 số lẻ. */
export function formatValue(value: number): string {
  if (Number.isInteger(value)) return value.toLocaleString();
  return value.toLocaleString(undefined, { maximumFractionDigits: 1 });
}

/** bytes/s quy đổi KB/s, MB/s cho dễ đọc (thẻ mạng + trục biểu đồ). */
export function formatBytesPerSecond(value: number): string {
  if (value >= 1024 * 1024) return `${formatValue(value / (1024 * 1024))} MB/s`;
  if (value >= 1024) return `${formatValue(value / 1024)} KB/s`;
  return `${formatValue(value)} B/s`;
}
