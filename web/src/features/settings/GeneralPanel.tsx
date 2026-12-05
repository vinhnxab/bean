"use client";

import { useState } from "react";
import { HelpHint } from "@/components/HelpHint";
import { Input } from "@/components/ui/input";
import { Panel } from "@/components/ui/Page";
import { Switch } from "@/components/ui/switch";
import type { SettingDto } from "@/features/settings/queries";
import { usePatchSetting, useSettings } from "@/features/settings/queries";
import { useI18n } from "@/i18n";

/**
 * Mục **Chung** (M29): các khoá tầng A chưa có panel chuyên biệt — ngân sách
 * token, giới hạn vòng lặp, múi giờ, học hỏi. Sửa xong bấm Lưu: server áp dụng
 * ngay (`apply = hot`) hoặc báo cần restart nếu khoá đó là `restart`.
 *
 * Các khoá đã có panel riêng (provider/voice/search…) không lặp lại ở đây.
 */
const GENERAL_KEYS = [
  "security.daily_token_budget",
  "security.tool_timeout_seconds",
  "agent.max_steps",
  "agent.context_budget_tokens",
  "agent.timezone",
  "agent.parallel_safe_tools",
  "tools.enabled",
  "telegram.rate_limit_per_minute",
  "learning.enabled",
  "learning.min_tool_calls",
  "learning.proposal_interval_minutes",
] as const;

/**
 * Chuẩn hoá để so sánh "đã đổi" và để gửi lên server: server render giá trị
 * list dạng `["a", "b"]` trong khi `parse_value` nhận cả phân tách phẩy —
 * quy về một dạng `a, b` cho hai phía.
 */
function normalizeValue(kind: string, raw: string): string {
  if (kind !== "str_list" && kind !== "i64_list") return raw.trim();
  return raw
    .replace(/[[\]]/g, "")
    .split(",")
    .map((part) => part.trim())
    .filter(Boolean)
    .join(", ");
}

function GeneralSettingRow({ row, disabled }: { row: SettingDto; disabled: boolean }) {
  const { t, lang } = useI18n();
  const patch = usePatchSetting();
  // `null` = đang xem giá trị server; chuỗi = đang sửa. Derived dirty: không cần
  // effect đồng bộ — sau khi lưu + refetch, draft trùng giá trị mới là tự hết dirty.
  const [draft, setDraft] = useState<string | null>(null);
  const current = draft ?? row.value;
  const isDirty = normalizeValue(row.kind, current) !== normalizeValue(row.kind, row.value);
  const isBool = row.kind === "bool";
  const isList = row.kind === "str_list" || row.kind === "i64_list";
  const numeric = row.kind === "u32" || row.kind === "u64" || row.kind === "f64";

  const save = () => {
    patch.mutate(
      { key: row.key, value: normalizeValue(row.kind, current) },
      {
        onSuccess: () => setDraft(null),
        // Lỗi thì giữ draft để người dùng sửa tiếp; thông báo hiện dưới row.
      },
    );
  };

  const label = lang === "vi" ? row.desc_vi : row.desc_en;

  return (
    <div data-testid={`general-row-${row.key}`} className="grid gap-1.5">
      <div className="flex items-baseline justify-between gap-2">
        <label htmlFor={`general-${row.key}`} className="text-sm font-medium">
          {label}
        </label>
        <code className="shrink-0 text-xs text-muted-foreground">{row.key}</code>
      </div>
      {isBool ? (
        <Switch
          id={`general-${row.key}`}
          checked={row.value === "true"}
          disabled={disabled}
          onCheckedChange={(checked) => patch.mutate({ key: row.key, value: checked ? "true" : "false" })}
        />
      ) : (
        <div className="flex items-center gap-2">
          <Input
            id={`general-${row.key}`}
            value={current}
            disabled={disabled}
            inputMode={numeric ? "numeric" : undefined}
            onChange={(event) => setDraft(event.target.value)}
            placeholder={isList ? t("general.listHint") : undefined}
          />
          <button
            type="button"
            className="shrink-0 rounded-lg border border-border px-3 py-2 text-sm font-medium transition-colors hover:bg-accent disabled:cursor-not-allowed disabled:opacity-50"
            disabled={disabled || !isDirty || patch.isPending}
            onClick={save}
            aria-label={`${t("common.save")}: ${row.key}`}
          >
            {t("common.save")}
          </button>
        </div>
      )}
      <div className="flex flex-wrap items-center gap-x-3 gap-y-0.5 text-xs text-muted-foreground">
        <span>{row.source}</span>
        <span>{row.apply}</span>
        {row.pending ? (
          <span className="text-amber-600 dark:text-amber-400">{t("general.pendingRestart")}</span>
        ) : null}
        {patch.isSuccess && !isDirty && !isBool ? <span>{t("general.saved")}</span> : null}
      </div>
      {patch.isError ? <p className="text-xs text-destructive">{patch.error.message}</p> : null}
    </div>
  );
}

export function GeneralPanel() {
  const { t } = useI18n();
  const { data: settings } = useSettings();

  const rows = GENERAL_KEYS.map((key) => settings?.settings.find((row) => row.key === key)).filter(
    (row): row is SettingDto => row !== undefined,
  );
  const writable = settings?.writable ?? false;

  return (
    <Panel>
      <div className="flex items-center gap-1.5">
        <h2 className="font-semibold">{t("settings.section.general")}</h2>
        <HelpHint title={t("settings.section.general")} text={t("settings.section.generalDescription")} />
      </div>
      {/* Chỉ hiện khi đã có dữ liệu: `writable` mặc định false khi đang load, hiển
          thị sớm sẽ nháy nhãn chỉ-xem cho admin ở server ghi được. */}
      {settings && !writable ? (
        <p className="mt-1 text-sm text-muted-foreground">{t("general.readonly")}</p>
      ) : null}
      <div className="mt-4 grid gap-5 border-t border-border pt-4">
        {rows.map((row) => (
          <GeneralSettingRow key={row.key} row={row} disabled={!writable || !row.editable_in_ui} />
        ))}
      </div>
    </Panel>
  );
}
