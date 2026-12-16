"use client";

import { SquarePen, Trash2 } from "lucide-react";
import { type FormEvent, useEffect, useId, useState } from "react";

import type { RoleDto } from "@/api/generated/RoleDto";
import { HelpHint } from "@/components/HelpHint";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Panel } from "@/components/ui/Page";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { StepUpDialog } from "@/features/marketing/StepUpDialog";
import {
  useCreateRole,
  useDeleteRole,
  useLlmConfig,
  useRoles,
  useSetRoleAssignments,
  useUpdateRole,
} from "@/features/settings/queries";
import { useI18n } from "@/i18n";
import type { MessageKey } from "@/i18n/vi";
import { roleDescKey, roleName } from "@/lib/roles";

/**
 * Mục **Vai trò / Subagent** (M38) — CRUD bảng `[[roles]]` và map gán
 * `agent.user_roles` từ UI. Mỗi role quyết định tool nào subagent của role đó
 * được thấy (tag RBAC), và do đó quyết định subagent đó có thể làm gì.
 *
 * Mutation cần **admin + step-up mật khẩu** (server quyết định — UI chỉ hiển
 * thị lỗi theo mã). Ghi vào `bean.toml` + validate fail-closed ở server;
 * hiệu lực sau restart Bean (banner restart tự hiện qua `/api/status`).
 * Đọc từ đĩa qua `GET /api/settings/roles` — nguồn sự thật sau khi ghi.
 */
export function RolesPanel() {
  const { t } = useI18n();
  const rolesQuery = useRoles();
  const [creating, setCreating] = useState(false);
  const [editing, setEditing] = useState<RoleDto | null>(null);
  const [deleting, setDeleting] = useState<RoleDto | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const roles = rolesQuery.data?.roles ?? [];
  const userRoles = rolesQuery.data?.user_roles ?? {};
  const rbacEnabled = rolesQuery.data?.rbac_enabled ?? false;

  return (
    <Panel>
      <div className="flex items-center justify-between gap-2">
        <div className="flex items-center gap-1.5">
          <h2 className="font-semibold">{t("settings.section.roles")}</h2>
          <HelpHint title={t("settings.section.roles")} text={t("settings.section.rolesDescription")} />
        </div>
        <Button type="button" size="sm" onClick={() => setCreating((v) => !v)}>
          {t("settings.roles.create")}
        </Button>
      </div>

      {notice ? (
        <p role="status" className="mt-3 text-sm text-live">
          {notice}
        </p>
      ) : null}

      {creating ? (
        <RoleForm
          mode="create"
          onDone={() => {
            setCreating(false);
            setNotice(t("settings.roles.savedRestart"));
          }}
          onCancel={() => setCreating(false)}
        />
      ) : null}

      {!rbacEnabled ? (
        <p className="mt-4 text-sm text-muted-foreground">{t("settings.roles.rbacOff")}</p>
      ) : roles.length === 0 ? (
        <p className="mt-4 text-sm text-muted-foreground">{t("settings.roles.noRoles")}</p>
      ) : (
        <div className="mt-4 overflow-x-auto border border-border rounded-lg">
          <table className="w-full text-left text-sm">
            <thead>
              <tr className="border-b border-border">
                <th className="font-medium text-muted-foreground px-3 py-2 w-1/4">
                  {t("settings.roles.column.name")}
                </th>
                <th className="font-medium text-muted-foreground px-3 py-2">
                  {t("settings.roles.column.toolTags")}
                </th>
                <th className="font-medium text-muted-foreground px-3 py-2">
                  {t("settings.roles.column.forbidTags")}
                </th>
                <th className="font-medium text-muted-foreground px-3 py-2">
                  {t("settings.roles.column.allowedToolTags")}
                </th>
                <th className="font-medium text-muted-foreground px-3 py-2">
                  {t("settings.roles.column.model")}
                </th>
                <th className="font-medium text-muted-foreground px-3 py-2">
                  {t("settings.roles.column.description")}
                </th>
                <th className="px-3 py-2 w-24" aria-label={t("settings.roles.edit")} />
              </tr>
            </thead>
            <tbody className="divide-y divide-border">
              {roles.map((role) => {
                const desc = roleDescKey(role.name);
                return (
                  <tr key={role.name} className="group">
                    <td className="px-3 py-3 font-medium truncate">{roleName(t, role.name)}</td>
                    <td className="px-3 py-3">
                      <div className="flex flex-wrap gap-1">
                        {role.tool_tags.map((tag) => (
                          <Chip key={tag} text={tag} />
                        ))}
                        {role.tool_tags.length === 0 && (
                          <span className="text-xs text-muted-foreground">{t("settings.roles.noTags")}</span>
                        )}
                      </div>
                    </td>
                    <td className="px-3 py-3">
                      <div className="flex flex-wrap gap-1">
                        {role.forbid_tags.map((tag) => (
                          <Chip key={`forbid-${tag}`} text={`¬${tag}`} alert />
                        ))}
                        {role.forbid_tags.length === 0 && (
                          <span className="text-xs text-muted-foreground">{t("settings.roles.noTags")}</span>
                        )}
                      </div>
                    </td>
                    <td className="px-3 py-3">
                      <div className="flex flex-wrap gap-1">
                        {role.allowed_tool_tags.map((tag) => (
                          <Chip key={tag} text={tag} />
                        ))}
                        {role.allowed_tool_tags.length === 0 && (
                          <span className="text-xs text-muted-foreground">{t("settings.roles.noTags")}</span>
                        )}
                      </div>
                    </td>
                    {/* (M40/D37) Provider/model chuyên trách — rỗng = dùng provider toàn cục. */}
                    <td className="px-3 py-3">
                      {role.provider ? (
                        <span className="font-mono text-xs">
                          {role.provider}
                          {" · "}
                          {role.model ?? t("settings.roles.field.modelDefault")}
                        </span>
                      ) : (
                        <span className="text-xs text-muted-foreground">—</span>
                      )}
                    </td>
                    <td className="px-3 py-3 truncate max-w-xs">
                      {desc ? t(desc) : t("settings.roles.noDescription")}
                    </td>
                    <td className="px-3 py-3">
                      <div className="flex items-center gap-1">
                        <Button
                          type="button"
                          variant="ghost"
                          size="icon"
                          aria-label={`${t("settings.roles.edit")} ${role.name}`}
                          onClick={() => setEditing(role)}
                        >
                          <SquarePen className="size-4" />
                        </Button>
                        <Button
                          type="button"
                          variant="ghost"
                          size="icon"
                          aria-label={`${t("settings.roles.delete")} ${role.name}`}
                          onClick={() => setDeleting(role)}
                        >
                          <Trash2 className="size-4 text-alert" />
                        </Button>
                      </div>
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      )}

      <AssignmentsSection
        roles={roles}
        userRoles={userRoles}
        onSaved={() => setNotice(t("settings.roles.savedRestart"))}
      />

      <p className="mt-3 text-xs text-muted-foreground truncate">{t("settings.roles.hint")}</p>

      {editing ? (
        <RoleEditDialog
          role={editing}
          onClose={() => setEditing(null)}
          onSaved={() => {
            setEditing(null);
            setNotice(t("settings.roles.savedRestart"));
          }}
        />
      ) : null}

      {deleting ? (
        <DeleteRoleDialog
          role={deleting}
          onClose={() => setDeleting(null)}
          onDeleted={() => {
            setDeleting(null);
            setNotice(t("settings.roles.savedRestart"));
          }}
        />
      ) : null}
    </Panel>
  );
}

function Chip({ text, alert = false }: { text: string; alert?: boolean }) {
  return (
    <span
      className={
        alert
          ? "rounded-md border border-alert/50 px-2 py-0.5 font-mono text-xs text-alert"
          : "rounded-md border border-rule px-2 py-0.5 font-mono text-xs text-muted-foreground"
      }
    >
      {text}
    </span>
  );
}

/** Parse chuỗi tag phân tách bằng dấu phẩy thành mảng (bỏ phần tử rỗng/trùng). */
function parseTags(raw: string): string[] {
  const seen = new Set<string>();
  const out: string[] = [];
  for (const part of raw.split(",")) {
    const tag = part.trim();
    if (tag !== "" && !seen.has(tag)) {
      seen.add(tag);
      out.push(tag);
    }
  }
  return out;
}

/** Dịch mã lỗi API role sang thông điệp i18n; mã lạ giữ nguyên message server. */
function roleErrorText(
  t: (key: MessageKey, values?: Record<string, string | number>) => string,
  error: unknown,
): string {
  const code =
    error !== null && typeof error === "object" && "code" in error
      ? String((error as { code: unknown }).code)
      : "";
  const message =
    error !== null && typeof error === "object" && "message" in error
      ? String((error as { message: unknown }).message)
      : "";
  switch (code) {
    case "role_exists":
      return t("settings.roles.error.roleExists");
    case "role_not_found":
      return t("settings.roles.error.roleNotFound");
    case "role_in_use":
      return t("settings.roles.error.roleInUse");
    case "last_admin":
      return t("settings.roles.error.lastAdmin");
    case "would_lock_out_admin":
      return t("settings.roles.error.wouldLockOut");
    case "invalid_password":
      return t("settings.roles.error.invalidPassword");
    case "admin_required":
      return t("settings.roles.error.adminRequired");
    case "config_rejected":
      return t("settings.roles.error.configRejected", { message });
    default:
      return message !== "" ? message : t("settings.roles.error.configRejected", { message: code });
  }
}

/**
 * Form tạo/sửa role — dùng chung cho cả hai chế độ. Tên role chỉ sửa được khi
 * tạo (sửa = đổi định danh, phải xoá + tạo lại). Mật khẩu step-up là trường
 * bắt buộc trong form, clear sau khi submit.
 */
function RoleForm({
  mode,
  initial,
  onDone,
  onCancel,
}: {
  mode: "create" | "edit";
  initial?: RoleDto;
  onDone: () => void;
  onCancel: () => void;
}) {
  const { t } = useI18n();
  const createRole = useCreateRole();
  const updateRole = useUpdateRole();
  const llmConfig = useLlmConfig();
  const nameId = useId();
  const toolTagsId = useId();
  const forbidTagsId = useId();
  const allowedTagsId = useId();
  const contextId = useId();
  const dailyId = useId();
  const providerId = useId();
  const modelId = useId();
  const passwordId = useId();

  const [name, setName] = useState(initial?.name ?? "");
  const [toolTags, setToolTags] = useState((initial?.tool_tags ?? []).join(", "));
  const [forbidTags, setForbidTags] = useState((initial?.forbid_tags ?? []).join(", "));
  const [allowedTags, setAllowedTags] = useState((initial?.allowed_tool_tags ?? []).join(", "));
  const [contextBudget, setContextBudget] = useState("");
  const [dailyBudget, setDailyBudget] = useState("");
  // (M40/D37) "" = không ghim (provider toàn cục / model mặc định của profile).
  const [provider, setProvider] = useState(initial?.provider ?? "");
  const [model, setModel] = useState(initial?.model ?? "");
  const [password, setPassword] = useState("");
  const [error, setError] = useState<string | null>(null);

  const pending = createRole.isPending || updateRole.isPending;

  // Model hợp lệ phụ thuộc profile đang chọn: "default" = `[llm]` runtime, còn lại
  // là allowed_models của profile (rỗng ⇒ chỉ model mặc định của profile).
  const profiles = llmConfig.data?.providers ?? [];
  const modelOptions = (() => {
    if (provider === "") {
      const config = llmConfig.data;
      return config ? Array.from(new Set([config.model, ...config.allowed_models])) : [];
    }
    const profile = profiles.find((item) => item.name === provider);
    if (!profile) return [];
    return profile.allowed_models.length > 0 ? profile.allowed_models : [profile.model];
  })();

  const submit = (event: FormEvent) => {
    event.preventDefault();
    setError(null);
    const payload = {
      tool_tags: parseTags(toolTags),
      forbid_tags: parseTags(forbidTags),
      allowed_tool_tags: parseTags(allowedTags),
      context_budget_tokens: contextBudget.trim() === "" ? null : Number.parseInt(contextBudget, 10),
      daily_token_budget: dailyBudget.trim() === "" ? null : Number.parseInt(dailyBudget, 10),
      provider: provider === "" ? null : provider,
      model: model === "" ? null : model,
      password,
    };
    const onError = (err: unknown) => {
      setError(roleErrorText(t, err));
      setPassword("");
    };
    if (mode === "create") {
      createRole.mutate(
        { name: name.trim(), ...payload },
        {
          onSuccess: () => {
            setPassword("");
            onDone();
          },
          onError,
        },
      );
    } else if (initial) {
      updateRole.mutate(
        { name: initial.name, request: payload },
        {
          onSuccess: () => {
            setPassword("");
            onDone();
          },
          onError,
        },
      );
    }
  };

  return (
    <form onSubmit={submit} className="mt-4 grid gap-3 rounded-lg border border-border p-4">
      <div className="grid gap-3 sm:grid-cols-2">
        <div className="grid gap-1.5">
          <label htmlFor={nameId} className="text-sm font-medium">
            {t("settings.roles.field.name")}
          </label>
          <Input
            id={nameId}
            value={name}
            onChange={(e) => setName(e.target.value)}
            disabled={mode === "edit" || pending}
            required
          />
          <p className="text-xs text-muted-foreground">{t("settings.roles.field.nameHint")}</p>
        </div>
        <div className="grid gap-1.5">
          <label htmlFor={passwordId} className="text-sm font-medium">
            {t("settings.roles.field.password")}
          </label>
          <Input
            id={passwordId}
            type="password"
            value={password}
            onChange={(e) => setPassword(e.target.value)}
            autoComplete="current-password"
            disabled={pending}
            required
          />
          <p className="text-xs text-muted-foreground">{t("settings.roles.field.passwordHint")}</p>
        </div>
      </div>
      <div className="grid gap-1.5">
        <label htmlFor={toolTagsId} className="text-sm font-medium">
          {t("settings.roles.field.toolTags")}
        </label>
        <Input
          id={toolTagsId}
          value={toolTags}
          onChange={(e) => setToolTags(e.target.value)}
          disabled={pending}
          className="font-mono"
        />
        <p className="text-xs text-muted-foreground">{t("settings.roles.field.toolTagsHint")}</p>
      </div>
      <div className="grid gap-3 sm:grid-cols-2">
        <div className="grid gap-1.5">
          <label htmlFor={forbidTagsId} className="text-sm font-medium">
            {t("settings.roles.field.forbidTags")}
          </label>
          <Input
            id={forbidTagsId}
            value={forbidTags}
            onChange={(e) => setForbidTags(e.target.value)}
            disabled={pending}
            className="font-mono"
          />
          <p className="text-xs text-muted-foreground">{t("settings.roles.field.forbidTagsHint")}</p>
        </div>
        <div className="grid gap-1.5">
          <label htmlFor={allowedTagsId} className="text-sm font-medium">
            {t("settings.roles.field.allowedToolTags")}
          </label>
          <Input
            id={allowedTagsId}
            value={allowedTags}
            onChange={(e) => setAllowedTags(e.target.value)}
            disabled={pending}
            className="font-mono"
          />
          <p className="text-xs text-muted-foreground">{t("settings.roles.field.allowedToolTagsHint")}</p>
        </div>
      </div>
      <div className="grid gap-3 sm:grid-cols-2">
        <div className="grid gap-1.5">
          <label htmlFor={contextId} className="text-sm font-medium">
            {t("settings.roles.field.contextBudget")}
          </label>
          <Input
            id={contextId}
            type="number"
            min={1000}
            value={contextBudget}
            onChange={(e) => setContextBudget(e.target.value)}
            disabled={pending}
          />
        </div>
        <div className="grid gap-1.5">
          <label htmlFor={dailyId} className="text-sm font-medium">
            {t("settings.roles.field.dailyBudget")}
          </label>
          <Input
            id={dailyId}
            type="number"
            min={0}
            value={dailyBudget}
            onChange={(e) => setDailyBudget(e.target.value)}
            disabled={pending}
          />
        </div>
      </div>
      {/* (M40/D37) Provider/model chuyên trách — select từ danh sách profile LLM. */}
      <div className="grid gap-3 sm:grid-cols-2">
        <div className="grid gap-1.5">
          <label htmlFor={providerId} className="text-sm font-medium">
            {t("settings.roles.field.provider")}
          </label>
          <Select
            value={provider === "" ? "default" : provider}
            onValueChange={(value) => {
              setProvider(value === "default" ? "" : value);
              setModel("");
            }}
            disabled={pending}
          >
            <SelectTrigger id={providerId} aria-label={t("settings.roles.field.provider")}>
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="default">{t("settings.roles.field.providerDefault")}</SelectItem>
              {profiles.map((profile) => (
                <SelectItem key={profile.name} value={profile.name}>
                  {profile.name}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
          <p className="text-xs text-muted-foreground">{t("settings.roles.field.providerHint")}</p>
        </div>
        <div className="grid gap-1.5">
          <label htmlFor={modelId} className="text-sm font-medium">
            {t("settings.roles.field.model")}
          </label>
          <Select
            value={model === "" ? "default" : model}
            onValueChange={(value) => setModel(value === "default" ? "" : value)}
            disabled={pending || provider === ""}
          >
            <SelectTrigger id={modelId} aria-label={t("settings.roles.field.model")}>
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="default">{t("settings.roles.field.modelDefault")}</SelectItem>
              {modelOptions.map((option) => (
                <SelectItem key={option} value={option}>
                  {option}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
          <p className="text-xs text-muted-foreground">{t("settings.roles.field.modelHint")}</p>
        </div>
      </div>
      {error ? (
        <p role="alert" className="text-sm text-alert">
          {error}
        </p>
      ) : null}
      <div className="flex justify-end gap-2">
        <Button type="button" variant="outline" onClick={onCancel} disabled={pending}>
          {t("settings.roles.cancel")}
        </Button>
        <Button type="submit" disabled={pending || password === ""}>
          {pending ? t("settings.roles.saving") : t("settings.roles.save")}
        </Button>
      </div>
    </form>
  );
}

/** Dialog sửa role — bọc `RoleForm` trong Dialog, prefill từ role hiện tại. */
function RoleEditDialog({
  role,
  onClose,
  onSaved,
}: {
  role: RoleDto;
  onClose: () => void;
  onSaved: () => void;
}) {
  const { t } = useI18n();
  return (
    <Dialog open onOpenChange={(next) => (!next ? onClose() : undefined)}>
      <DialogContent className="sm:max-w-lg max-h-[calc(100svh_-_4rem)] overflow-y-auto">
        <DialogHeader>
          <DialogTitle>
            {t("settings.roles.edit")} — {roleName(t, role.name)}
          </DialogTitle>
          <DialogDescription>{t("settings.roles.field.nameHint")}</DialogDescription>
        </DialogHeader>
        <RoleForm mode="edit" initial={role} onDone={onSaved} onCancel={onClose} />
      </DialogContent>
    </Dialog>
  );
}

/** Dialog xoá role — StepUpDialog dùng chung (mật khẩu + xác nhận). */
function DeleteRoleDialog({
  role,
  onClose,
  onDeleted,
}: {
  role: RoleDto;
  onClose: () => void;
  onDeleted: () => void;
}) {
  const { t } = useI18n();
  const deleteRole = useDeleteRole();
  const [error, setError] = useState<string | null>(null);

  return (
    <>
      <StepUpDialog
        open
        title={t("settings.roles.delete")}
        description={t("settings.roles.deleteConfirm", { name: role.name })}
        confirmLabel={t("settings.roles.delete")}
        danger
        pending={deleteRole.isPending}
        onConfirm={(password) => {
          setError(null);
          deleteRole.mutate(
            { name: role.name, password },
            {
              onSuccess: onDeleted,
              onError: (err) => setError(roleErrorText(t, err)),
            },
          );
        }}
        onCancel={onClose}
      />
      {error ? (
        <p role="alert" className="mt-2 text-sm text-alert">
          {error}
        </p>
      ) : null}
    </>
  );
}

type AssignmentRow = { id: number; user: string; role: string };

let nextRowId = 1;
function newRow(user: string, role: string): AssignmentRow {
  const row = { id: nextRowId, user, role };
  nextRowId += 1;
  return row;
}

/**
 * Section gán identity → role: các dòng sửa cục bộ, lưu toàn bộ map một lần
 * (API nhận map đầy đủ). Prefill từ `user_roles` trên đĩa mỗi khi dữ liệu đổi.
 */
function AssignmentsSection({
  roles,
  userRoles,
  onSaved,
}: {
  roles: RoleDto[];
  userRoles: Record<string, string>;
  onSaved: () => void;
}) {
  const { t } = useI18n();
  const setAssignments = useSetRoleAssignments();
  const passwordId = useId();
  const [rows, setRows] = useState<AssignmentRow[]>([]);
  const [password, setPassword] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [dirty, setDirty] = useState(false);

  // Prefill từ đĩa khi query refetch (sau mutation) — không ghi đè dòng đang sửa
  // dở nếu user đã chạm vào form.
  useEffect(() => {
    if (dirty) return;
    setRows(
      Object.entries(userRoles)
        .sort(([a], [b]) => a.localeCompare(b))
        .map(([user, role]) => newRow(user, role)),
    );
  }, [userRoles, dirty]);

  const updateRow = (index: number, patch: Partial<AssignmentRow>) => {
    setDirty(true);
    setRows((prev) => prev.map((row, i) => (i === index ? { ...row, ...patch } : row)));
  };

  const submit = (event: FormEvent) => {
    event.preventDefault();
    setError(null);
    const map: Record<string, string> = {};
    for (const row of rows) {
      const user = row.user.trim();
      if (user !== "") map[user] = row.role;
    }
    setAssignments.mutate(
      { user_roles: map, password },
      {
        onSuccess: () => {
          setPassword("");
          setDirty(false);
          onSaved();
        },
        onError: (err) => {
          setError(roleErrorText(t, err));
          setPassword("");
        },
      },
    );
  };

  return (
    <form onSubmit={submit} className="mt-6 grid gap-3">
      <h3 className="font-medium">{t("settings.roles.assignments")}</h3>
      <p className="text-xs text-muted-foreground">{t("settings.roles.assignmentsHint")}</p>
      <div className="grid gap-2">
        {rows.map((row, index) => (
          <div key={row.id} className="flex items-center gap-2">
            <Input
              aria-label={t("settings.roles.assignmentUser")}
              value={row.user}
              onChange={(e) => updateRow(index, { user: e.target.value })}
              disabled={setAssignments.isPending}
              className="font-mono"
              placeholder="web:admin"
            />
            <Select
              value={row.role}
              onValueChange={(value) => updateRow(index, { role: value })}
              disabled={setAssignments.isPending}
            >
              <SelectTrigger aria-label={t("settings.roles.assignmentRole")} className="w-44">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                {roles.map((role) => (
                  <SelectItem key={role.name} value={role.name}>
                    {roleName(t, role.name)}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
            <Button
              type="button"
              variant="ghost"
              size="sm"
              onClick={() => {
                setDirty(true);
                setRows((prev) => prev.filter((_, i) => i !== index));
              }}
              disabled={setAssignments.isPending}
            >
              {t("settings.roles.removeAssignment")}
            </Button>
          </div>
        ))}
      </div>
      <div className="flex flex-wrap items-end gap-2">
        <Button
          type="button"
          variant="outline"
          size="sm"
          onClick={() => {
            setDirty(true);
            setRows((prev) => [...prev, newRow("", roles[0]?.name ?? "")]);
          }}
          disabled={setAssignments.isPending}
        >
          {t("settings.roles.addAssignment")}
        </Button>
        <div className="grid gap-1.5">
          <label htmlFor={passwordId} className="text-sm font-medium">
            {t("settings.roles.field.password")}
          </label>
          <Input
            id={passwordId}
            type="password"
            value={password}
            onChange={(e) => setPassword(e.target.value)}
            autoComplete="current-password"
            disabled={setAssignments.isPending}
          />
        </div>
        <Button type="submit" disabled={setAssignments.isPending || password === ""}>
          {setAssignments.isPending ? t("settings.roles.saving") : t("settings.roles.save")}
        </Button>
      </div>
      {error ? (
        <p role="alert" className="text-sm text-alert">
          {error}
        </p>
      ) : null}
    </form>
  );
}
