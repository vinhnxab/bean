import { type FormEvent, useMemo, useState } from "react";

import type { SocialAccountDto } from "@/api/generated/SocialAccountDto";
import { HelpHint } from "@/components/HelpHint";
import { Badge, StatusDot } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { ErrorState, LoadingState, PageShell, Panel } from "@/components/ui/Page";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { StepUpDialog } from "@/features/marketing/StepUpDialog";
import { groupByPlatform, isSocialPlatform, SOCIAL_PLATFORMS } from "@/features/marketing/social";
import { useSocialAccounts } from "@/features/marketing/useSocialAccounts";
import { useI18n } from "@/i18n";
import type { MessageKey } from "@/i18n/vi";

/**
 * Panel quản lý sổ tài khoản mạng xã hội (M37) — đặt trong mục **Cài đặt**.
 *
 * Admin thêm/sửa/xoá tài khoản X, Facebook, TikTok, YouTube kèm token truy cập;
 * token ghi vào `secrets.env` qua server, UI không bao giờ hiển thị lại giá trị.
 * Agent nhìn sổ qua tool `social_accounts_list` rồi dùng `account_id` khi đăng.
 */
export function SocialAccountsPanel() {
  const store = useSocialAccounts();
  const hasAccounts = store.accounts !== null && store.accounts.length > 0;

  return (
    <PageShell title="" description="">
      <div className="grid items-start gap-4 lg:grid-cols-[2fr_3fr]">
        {store.loadError ? (
          <ErrorState onRetry={() => void store.reload()} />
        ) : hasAccounts ? (
          <AccountList store={store} />
        ) : null}
        <div className={store.loadError || hasAccounts ? "" : "lg:col-start-2"}>
          <CreateAccountForm store={store} />
        </div>
      </div>
    </PageShell>
  );
}

type SocialStore = ReturnType<typeof useSocialAccounts>;

function AccountList({ store }: { store: SocialStore }) {
  const { t } = useI18n();
  const { accounts, loadError, reload, mutatingId, mutationError, patch, remove } = store;
  const [pending, setPending] = useState<
    { kind: "toggle"; account: SocialAccountDto } | { kind: "delete"; account: SocialAccountDto } | null
  >(null);
  const [hoveredId, setHoveredId] = useState<number | null>(null);

  const grouped = useMemo(() => (accounts ? groupByPlatform(accounts) : null), [accounts]);

  const confirm = (password: string) => {
    if (pending === null) return;
    if (pending.kind === "toggle") {
      void patch(pending.account.id, { password, enabled: !pending.account.enabled }).then((ok) => {
        if (ok) setPending(null);
      });
    } else {
      void remove(pending.account.id, password).then((ok) => {
        if (ok) setPending(null);
      });
    }
  };

  if (loadError) {
    return <ErrorState onRetry={() => void reload()} />;
  }
  if (grouped === null) {
    return <LoadingState label={t("common.loading")} />;
  }
  return (
    <Panel>
      <div className="flex items-center gap-2">
        <h2 className="text-sm font-semibold">{t("settings.social.accountsTitle")}</h2>
      </div>

      {mutationError !== null ? (
        <p className="mt-2 text-xs font-medium text-destructive" role="alert">
          {mutationError}
        </p>
      ) : null}

      <ul className="mt-3 grid gap-3">
        {grouped.map((group) => (
          <li key={group.platform}>
            <p className="text-xs font-semibold tracking-wide text-muted-foreground uppercase">
              {t(`settings.social.platform.${group.platform}` as MessageKey)}
            </p>
            <ul className="mt-1.5 grid gap-2">
              {group.accounts.map((account) => {
                const hovered = hoveredId === account.id;
                const mutating = mutatingId === account.id;
                return (
                  <li
                    key={account.id}
                    className={`flex flex-wrap items-center justify-between gap-2 rounded-lg border border-border p-3 transition-colors ${
                      hovered ? "bg-muted/50" : ""
                    }`}
                    onMouseEnter={() => setHoveredId(account.id)}
                    onMouseLeave={() => setHoveredId(null)}
                  >
                    <div className="min-w-0">
                      <div className="flex flex-wrap items-center gap-2">
                        <span className="text-sm font-medium">{account.label}</span>
                        {account.handle !== "" ? (
                          <span className="truncate text-xs text-muted-foreground">@{account.handle}</span>
                        ) : null}
                        {account.enabled ? (
                          <Badge tone="working">
                            <StatusDot tone="working" />
                            {t("settings.social.enabled")}
                          </Badge>
                        ) : (
                          <Badge tone="idle">
                            <StatusDot tone="idle" />
                            {t("settings.social.disabled")}
                          </Badge>
                        )}
                      </div>
                      <p className="mt-1 truncate font-mono text-xs text-muted-foreground">
                        {account.credential_env}
                        {account.endpoint !== "" ? ` · ${account.endpoint}` : ""}
                      </p>
                      {account.notes !== "" ? (
                        <p className="mt-1 truncate text-xs text-muted-foreground">{account.notes}</p>
                      ) : null}
                    </div>
                    {hovered && !mutating ? (
                      <div className="flex shrink-0 items-center gap-2">
                        <Button
                          type="button"
                          variant="outline"
                          size="sm"
                          disabled={mutating}
                          onClick={() => setPending({ kind: "toggle", account })}
                        >
                          {account.enabled ? t("settings.social.disable") : t("settings.social.enable")}
                        </Button>
                        <Button
                          type="button"
                          variant="outline"
                          size="sm"
                          className="border-alert text-alert hover:bg-alert/10"
                          disabled={mutating}
                          onClick={() => setPending({ kind: "delete", account })}
                        >
                          {t("common.delete")}
                        </Button>
                      </div>
                    ) : null}
                  </li>
                );
              })}
            </ul>
          </li>
        ))}
      </ul>

      <StepUpDialog
        open={pending !== null}
        title={
          pending === null
            ? ""
            : pending.kind === "toggle"
              ? t(pending.account.enabled ? "settings.social.disableTitle" : "settings.social.enableTitle")
              : t("settings.social.deleteTitle")
        }
        description={
          pending === null
            ? ""
            : pending.kind === "delete"
              ? t("settings.social.deleteDesc", { label: pending.account.label })
              : t("settings.social.stepUpDesc", { label: pending.account.label })
        }
        confirmLabel={pending?.kind === "delete" ? t("common.delete") : t("common.save")}
        danger={pending?.kind === "delete"}
        pending={pending !== null && mutatingId === pending.account.id}
        onConfirm={confirm}
        onCancel={() => setPending(null)}
      />
    </Panel>
  );
}

function CreateAccountForm({ store }: { store: SocialStore }) {
  const { t } = useI18n();
  const [platform, setPlatform] = useState<string>("x");
  const [label, setLabel] = useState("");
  const [handle, setHandle] = useState("");
  const [endpoint, setEndpoint] = useState("");
  const [notes, setNotes] = useState("");
  const [token, setToken] = useState("");
  const [password, setPassword] = useState("");

  const canSubmit =
    !store.creating &&
    label.trim() !== "" &&
    token.trim() !== "" &&
    password !== "" &&
    isSocialPlatform(platform);

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    if (!canSubmit) return;
    const ok = await store.create({
      platform,
      label: label.trim(),
      handle: handle.trim(),
      token: token.trim(),
      endpoint: endpoint.trim(),
      notes: notes.trim(),
      password,
    });
    if (ok) {
      setToken("");
      setPassword("");
      setLabel("");
      setHandle("");
      setEndpoint("");
      setNotes("");
    }
  };

  return (
    <Panel>
      <div className="flex items-center gap-2">
        <h2 className="text-sm font-semibold">{t("settings.social.addTitle")}</h2>
      </div>

      <form className="mt-3 grid gap-3" onSubmit={(e) => void submit(e)}>
        <div className="grid gap-3 sm:grid-cols-2">
          <div className="grid gap-1.5">
            <label htmlFor="social-platform" className="text-sm font-medium">
              {t("settings.social.platformLabel")}
            </label>
            <Select value={platform} onValueChange={setPlatform}>
              <SelectTrigger id="social-platform">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                {SOCIAL_PLATFORMS.map((value) => (
                  <SelectItem key={value} value={value}>
                    {t(`settings.social.platform.${value}` as MessageKey)}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          </div>
          <div className="grid gap-1.5">
            <label htmlFor="social-label" className="text-sm font-medium">
              {t("settings.social.nameLabel")}
            </label>
            <Input
              id="social-label"
              value={label}
              onChange={(e) => setLabel(e.target.value)}
              autoComplete="off"
              disabled={store.creating}
              placeholder={t("settings.social.namePlaceholder")}
            />
          </div>
          <div className="grid gap-1.5">
            <label htmlFor="social-handle" className="text-sm font-medium">
              {t("settings.social.handleLabel")}
            </label>
            <Input
              id="social-handle"
              value={handle}
              onChange={(e) => setHandle(e.target.value)}
              autoComplete="off"
              spellCheck={false}
              disabled={store.creating}
              placeholder={t("settings.social.handlePlaceholder")}
            />
          </div>
          <div className="grid gap-1.5">
            <div className="flex items-center gap-1">
              <label htmlFor="social-endpoint" className="text-sm font-medium">
                {t("settings.social.endpointLabel")}
              </label>
              <HelpHint
                title={t("settings.social.endpointLabel")}
                text={t("settings.social.endpointHint")}
                testId="help-hint-social-endpoint"
                className="size-4"
              />
            </div>
            <Input
              id="social-endpoint"
              value={endpoint}
              onChange={(e) => setEndpoint(e.target.value)}
              autoComplete="off"
              spellCheck={false}
              inputMode="url"
              disabled={store.creating}
              placeholder={t("settings.social.endpointPlaceholder")}
            />
          </div>
          <div className="grid gap-1.5">
            <label htmlFor="social-token" className="text-sm font-medium">
              {t("settings.social.tokenLabel")}
            </label>
            <Input
              id="social-token"
              type="password"
              value={token}
              onChange={(e) => {
                setToken(e.target.value);
                store.clearCreateOutcome();
              }}
              autoComplete="off"
              spellCheck={false}
              disabled={store.creating}
            />
          </div>
          <div className="grid gap-1.5">
            <label htmlFor="social-notes" className="text-sm font-medium">
              {t("settings.social.notesLabel")}
            </label>
            <Input
              id="social-notes"
              value={notes}
              onChange={(e) => setNotes(e.target.value)}
              autoComplete="off"
              disabled={store.creating}
            />
          </div>
          <div className="grid gap-1.5">
            <label htmlFor="social-password" className="text-sm font-medium">
              {t("settings.social.stepUpPassword")}
            </label>
            <Input
              id="social-password"
              type="password"
              value={password}
              onChange={(e) => setPassword(e.target.value)}
              autoComplete="current-password"
              disabled={store.creating}
            />
          </div>
        </div>
        <div className="flex flex-wrap items-center gap-3">
          {store.creating ? (
            <p className="text-xs font-medium text-live" role="status">
              {t("settings.social.saving")}
            </p>
          ) : canSubmit ? (
            <Button type="submit">{t("settings.social.addSubmit")}</Button>
          ) : null}
          {store.created ? (
            <p className="text-xs font-medium text-live" role="status">
              {t("settings.social.saved")}
            </p>
          ) : null}
          {store.createError !== null ? (
            <p className="text-xs font-medium text-destructive" role="alert">
              {store.createError}
            </p>
          ) : null}
        </div>
      </form>
    </Panel>
  );
}
