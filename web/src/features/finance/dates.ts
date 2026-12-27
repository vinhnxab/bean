/**
 * Helper ngày dùng chung cho finance — **một** mốc "hôm nay" cho cả tab.
 *
 * Trước đây mỗi panel tự viết: JournalPanel dùng giờ máy, CatalogPanel (tỷ giá)
 * dùng `toISOString()` (UTC) — hai mốc lệch nhau giữa 00:00–07:00 ICT khiến ngày
 * tra tỷ giá không khớp ngày nhật ký. Giờ mọi panel hỏi cùng một helper, luôn
 * theo múi giờ trình duyệt (đồng bộ với hiển thị thời gian ở phần còn lại của UI).
 */

/** Ngày hôm nay dạng `YYYY-MM-DD` theo múi giờ trình duyệt. */
export function todayIso(): string {
  const now = new Date();
  return `${now.getFullYear()}-${pad(now.getMonth() + 1)}-${pad(now.getDate())}`;
}

/** Kỳ hiện tại dạng `YYYY-MM` theo múi giờ trình duyệt. */
export function currentPeriod(): string {
  return todayIso().slice(0, 7);
}

function pad(value: number): string {
  return String(value).padStart(2, "0");
}
