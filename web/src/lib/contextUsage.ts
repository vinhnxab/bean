/**
 * Toán tử cho chỉ báo "còn bao nhiêu context" dưới ô soạn.
 *
 * Server trả `used_tokens`/`budget_tokens` đã tính theo **cùng công thức** với vòng
 * lặp agent (văn bản `chars/4` + định phí ảnh cố định — xem `bean_core::context`),
 * nên client chỉ quy ra phần trăm và chọn màu, không tự ước lượng gì thêm.
 */

/** Phần trăm context còn trống, làm tròn xuống trong 0..100. */
export function contextLeftPercent(usedTokens: number, budgetTokens: number): number {
  if (!Number.isFinite(usedTokens) || !Number.isFinite(budgetTokens) || budgetTokens <= 0) {
    return 100;
  }
  const left = Math.max(0, budgetTokens - Math.max(0, usedTokens));
  return Math.floor((left / budgetTokens) * 100);
}

export type ContextTone = "muted" | "warn" | "alert";

/**
 * Màu theo mức còn lại: ≥50% bình thường, 20–49% cảnh báo (`--need`), <20% nguy
 * (`--alert`) — cùng ngưỡng tâm lý với các chỉ báo pin.
 */
export function contextLeftTone(percent: number): ContextTone {
  if (percent < 20) return "alert";
  if (percent < 50) return "warn";
  return "muted";
}
