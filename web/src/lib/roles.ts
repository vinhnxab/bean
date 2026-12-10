import type { Translate } from "@/i18n";
import type { MessageKey } from "@/i18n/vi";

/**
 * Tên hiển thị gọn của tác nhân (role M21) thay cho định danh kỹ thuật trong
 * `[[roles]]` — node sơ đồ Dashboard và Bean World đọc dễ hơn, còn cấu hình,
 * RBAC và `spawn_agent` vẫn dùng định danh gốc.
 *
 * Role **không** có trong bảng (thêm mới qua cấu hình `[[roles]]`) giữ nguyên
 * định danh: UI không tự bịa tên cho thứ nó chưa biết — API trả gì hiển thị đó.
 */
const ROLE_NAME_KEYS: Readonly<Record<string, MessageKey>> = {
  admin: "hub.roleName.admin",
  monitor: "hub.roleName.monitor",
  developer: "hub.roleName.developer",
  marketing: "hub.roleName.marketing",
  qa: "hub.roleName.qa",
  "finance-readonly": "hub.roleName.finance-readonly",
  "it-security": "hub.roleName.it-security",
  "security-scan": "hub.roleName.security-scan",
};

/** Tên hiển thị của một tác nhân; role lạ ⇒ trả đúng định danh nhận được. */
export function roleName(t: Translate, role: string): string {
  const key = ROLE_NAME_KEYS[role];
  return key ? t(key) : role;
}
