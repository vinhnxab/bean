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
  administrator: "hub.roleName.administrator",
  designer: "hub.roleName.designer",
  ops: "hub.roleName.ops",
  monitor: "hub.roleName.monitor",
  developer: "hub.roleName.developer",
  marketing: "hub.roleName.marketing",
  qa: "hub.roleName.qa",
  "finance-readonly": "hub.roleName.finance-readonly",
  legal: "hub.roleName.legal",
  "it-security": "hub.roleName.it-security",
  "security-scan": "hub.roleName.security-scan",
};

/** Mô tả vai trò (popover dấu hỏi `?` trên sơ đồ Dashboard) — cùng bảng vai trò
 *  với `ROLE_NAME_KEYS` để hai nơi không trôi nhau khi thêm role. */
const ROLE_DESC_KEYS: Readonly<Record<string, MessageKey>> = {
  admin: "hub.roleDesc.admin",
  administrator: "hub.roleDesc.administrator",
  designer: "hub.roleDesc.designer",
  ops: "hub.roleDesc.ops",
  monitor: "hub.roleDesc.monitor",
  developer: "hub.roleDesc.developer",
  marketing: "hub.roleDesc.marketing",
  qa: "hub.roleDesc.qa",
  "finance-readonly": "hub.roleDesc.finance-readonly",
  legal: "hub.roleDesc.legal",
  "it-security": "hub.roleDesc.it-security",
  "security-scan": "hub.roleDesc.security-scan",
};

/** Khoá i18n mô tả vai trò; role lạ ⇒ `undefined` (không hiện mô tả, đừng bịa). */
export function roleDescKey(role: string): MessageKey | undefined {
  return ROLE_DESC_KEYS[role];
}

/** Tên hiển thị của một tác nhân; role lạ ⇒ trả đúng định danh nhận được. */
export function roleName(t: Translate, role: string): string {
  const key = ROLE_NAME_KEYS[role];
  return key ? t(key) : role;
}
