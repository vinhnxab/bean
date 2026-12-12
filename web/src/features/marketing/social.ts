/**
 * Helper thuần của sổ tài khoản mạng xã hội (M37) — tách khỏi component để test
 * được mà không cần render (mục 0.10: logic tách khỏi component và I/O).
 *
 * Danh sách nền tảng phải **khớp `SOCIAL_PLATFORMS`** trong `bean-types/src/rbac.rs`
 * (server cũng validate riêng nên lệch nhau chỉ làm UX tệ, không phải lỗ hổng).
 */
export const SOCIAL_PLATFORMS = ["x", "facebook", "tiktok", "youtube"] as const;
export type SocialPlatform = (typeof SOCIAL_PLATFORMS)[number];

export function isSocialPlatform(value: string): value is SocialPlatform {
  return (SOCIAL_PLATFORMS as readonly string[]).includes(value);
}

/** Nhóm tài khoản theo nền tảng, giữ thứ tự list từ server (platform → label → id). */
export function groupByPlatform<T extends { platform: string }>(
  accounts: readonly T[],
): Array<{ platform: string; accounts: T[] }> {
  const groups = new Map<string, T[]>();
  for (const account of accounts) {
    const list = groups.get(account.platform);
    if (list) {
      list.push(account);
    } else {
      groups.set(account.platform, [account]);
    }
  }
  return Array.from(groups, ([platform, grouped]) => ({ platform, accounts: grouped }));
}
