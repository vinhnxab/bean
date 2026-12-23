import { Link2, Power, RefreshCw, SquarePen, Trash2 } from "lucide-react";
import { type FormEvent, useEffect, useMemo, useState } from "react";

import type { SocialAccountDto } from "@/api/generated/SocialAccountDto";
import { HelpHint } from "@/components/HelpHint";
import { Badge, StatusDot } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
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
    <PageShell title="" description="" className="flex min-h-0 flex-col">
      <div className="flex-1 min-h-0 grid items-start gap-4 lg:grid-cols-[2fr_3fr]">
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
  const {
    accounts,
    loadError,
    reload,
    mutatingId,
    mutationError,
    clearMutationError,
    patch,
    remove,
    connectingId,
    connectError,
    refreshingId,
    refreshError,
    clearRefreshError,
  } = store;
  const [pending, setPending] = useState<
    { kind: "toggle"; account: SocialAccountDto } | { kind: "delete"; account: SocialAccountDto } | null
  >(null);
  const [connectFor, setConnectFor] = useState<SocialAccountDto | null>(null);
  const [refreshFor, setRefreshFor] = useState<SocialAccountDto | null>(null);
  const [editFor, setEditFor] = useState<SocialAccountDto | null>(null);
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
    <Panel className="flex max-h-[calc(100svh_-_16rem)] flex-col">
      <div className="flex items-center gap-2 shrink-0">
        <h2 className="mb-3 shrink-0 font-semibold">{t("settings.social.accountsTitle")}</h2>
      </div>

      {mutationError !== null && editFor === null ? (
        <p className="mt-2 text-xs font-medium text-destructive" role="alert">
          {mutationError}
        </p>
      ) : null}

      <div className="mt-3 min-h-0 flex-1 overflow-y-auto px-2 pb-2">
        <ul className="grid gap-3">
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
                          {!account.has_token ? (
                            <Badge tone="idle">{t("settings.social.oauthNoToken")}</Badge>
                          ) : null}
                        </div>
                        <p className="mt-1 truncate font-mono text-xs text-muted-foreground">
                          {account.credential_env}
                          {account.endpoint !== "" ? ` · ${account.endpoint}` : ""}
                        </p>
                        {account.notes !== "" ? (
                          <p className="mt-1 truncate text-xs text-muted-foreground">{account.notes}</p>
                        ) : null}
                      </div>
                      {hovered && !mutating && connectingId !== account.id && refreshingId !== account.id ? (
                        <div className="flex shrink-0 items-center gap-2">
                          {account.has_token ? (
                            <Button
                              type="button"
                              variant="outline"
                              size="icon"
                              className="size-8"
                              aria-label={t("settings.social.refresh")}
                              title={t("settings.social.refresh")}
                              onClick={() => {
                                clearRefreshError();
                                setRefreshFor(account);
                              }}
                            >
                              <RefreshCw />
                            </Button>
                          ) : null}
                          {account.has_client ? (
                            <Button
                              type="button"
                              variant="outline"
                              size="icon"
                              className="size-8"
                              aria-label={t("settings.social.connect")}
                              title={t("settings.social.connect")}
                              onClick={() => setConnectFor(account)}
                            >
                              <Link2 />
                            </Button>
                          ) : null}
                          <Button
                            type="button"
                            variant="outline"
                            size="icon"
                            className="size-8"
                            aria-label={t("settings.social.edit")}
                            title={t("settings.social.edit")}
                            onClick={() => {
                              clearMutationError();
                              setEditFor(account);
                            }}
                          >
                            <SquarePen />
                          </Button>
                          <Button
                            type="button"
                            variant="outline"
                            size="icon"
                            className="size-8"
                            disabled={mutating}
                            aria-label={
                              account.enabled ? t("settings.social.disable") : t("settings.social.enable")
                            }
                            title={
                              account.enabled ? t("settings.social.disable") : t("settings.social.enable")
                            }
                            onClick={() => setPending({ kind: "toggle", account })}
                          >
                            <Power />
                          </Button>
                          <Button
                            type="button"
                            variant="outline"
                            size="icon"
                            className="size-8 border-alert text-alert hover:bg-alert/10"
                            disabled={mutating}
                            aria-label={t("common.delete")}
                            title={t("common.delete")}
                            onClick={() => setPending({ kind: "delete", account })}
                          >
                            <Trash2 />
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
      </div>

      <OauthConnectDialog
        account={connectFor}
        connecting={connectingId !== null}
        error={connectError}
        store={store}
        onClose={() => setConnectFor(null)}
      />

      <OauthRefreshDialog
        account={refreshFor}
        refreshing={refreshingId !== null}
        error={refreshError}
        store={store}
        onClose={() => setRefreshFor(null)}
      />

      <EditAccountDialog account={editFor} store={store} onClose={() => setEditFor(null)} />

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
  const [clientId, setClientId] = useState("");
  const [clientSecret, setClientSecret] = useState("");
  const [password, setPassword] = useState("");

  // Token và Client ID/Secret đều tuỳ chọn: tài khoản tạo trước, kết nối OAuth
  // sau từ danh sách (M37.5) — nút Add chỉ hiện khi đủ thông tin bắt buộc.
  const canSubmit = !store.creating && label.trim() !== "" && password !== "" && isSocialPlatform(platform);

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    if (!canSubmit) return;
    const ok = await store.create({
      platform,
      label: label.trim(),
      handle: handle.trim(),
      token: token.trim(),
      clientId: clientId.trim(),
      clientSecret: clientSecret.trim(),
      endpoint: endpoint.trim(),
      notes: notes.trim(),
      password,
    });
    if (ok) {
      setToken("");
      setClientId("");
      setClientSecret("");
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
              placeholder={t("settings.social.tokenPlaceholder")}
            />
          </div>
          <div className="grid gap-1.5">
            <div className="flex items-center gap-1">
              <label htmlFor="social-client-id" className="text-sm font-medium">
                {t(`settings.social.oauthId.${platform}` as MessageKey)}
              </label>
              <HelpHint
                title={t(`settings.social.oauthId.${platform}` as MessageKey)}
                text={t("settings.social.oauthHint")}
                testId="help-hint-social-client-id"
                className="size-4"
              />
            </div>
            <Input
              id="social-client-id"
              value={clientId}
              onChange={(e) => {
                setClientId(e.target.value);
                store.clearCreateOutcome();
              }}
              autoComplete="off"
              spellCheck={false}
              disabled={store.creating}
              placeholder={t("settings.social.oauthIdPlaceholder")}
            />
          </div>
          <div className="grid gap-1.5">
            <label htmlFor="social-client-secret" className="text-sm font-medium">
              {t(`settings.social.oauthSecret.${platform}` as MessageKey)}
            </label>
            <Input
              id="social-client-secret"
              type="password"
              value={clientSecret}
              onChange={(e) => {
                setClientSecret(e.target.value);
                store.clearCreateOutcome();
              }}
              autoComplete="off"
              spellCheck={false}
              disabled={store.creating}
              placeholder={t("settings.social.oauthSecretPlaceholder")}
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

/**
 * Dialog kết nối OAuth (M37.5) — thay luồng terminal: admin lấy token ngay
 * trong UI. Hai bước: (1) Callback URI đã đăng ký → server trả URL ủy quyền;
 * (2) mở URL, ủy quyền trên nền tảng rồi dán lại URL callback + mật khẩu Bean
 * (step-up vì bước này ghi token vào `secrets.env`).
 *
 * Triết lý UI: nút hành động chỉ hiện khi đủ điều kiện bấm, không disable mờ
 * trên màn hình; mật khẩu chỉ sống trong phạm vi dialog.
 */
function OauthConnectDialog({
  account,
  connecting,
  error,
  store,
  onClose,
}: {
  account: SocialAccountDto | null;
  connecting: boolean;
  error: string | null;
  store: SocialStore;
  onClose: () => void;
}) {
  const { t } = useI18n();
  const [phase, setPhase] = useState<"start" | "complete" | "done">("start");
  const [redirectUri, setRedirectUri] = useState("");
  const [callbackUrl, setCallbackUrl] = useState("");
  const [password, setPassword] = useState("");
  const [authorizeUrl, setAuthorizeUrl] = useState<string | null>(null);
  const [result, setResult] = useState<{ scope: string; expiresIn: number } | null>(null);

  const resetAndClose = () => {
    setPhase("start");
    setRedirectUri("");
    setCallbackUrl("");
    setPassword("");
    setAuthorizeUrl(null);
    setResult(null);
    store.clearConnectError();
    onClose();
  };

  const canStart = redirectUri.trim() !== "" && !redirectUri.trim().includes(" ");
  const canComplete = callbackUrl.trim() !== "" && password !== "";

  const start = async () => {
    if (account === null || !canStart) return;
    const outcome = await store.connectStart(account.id, redirectUri.trim());
    if (outcome.ok && outcome.authorizeUrl !== undefined) {
      setAuthorizeUrl(outcome.authorizeUrl);
      setPhase("complete");
    }
  };

  const complete = async () => {
    if (account === null || !canComplete) return;
    const outcome = await store.connectComplete(account.id, callbackUrl.trim(), password);
    if (outcome.ok) {
      setResult({ scope: outcome.scope ?? "", expiresIn: outcome.expiresIn ?? 0 });
      setPassword("");
      setPhase("done");
    }
  };

  return (
    <Dialog
      open={account !== null}
      onOpenChange={(next) => (!next && !connecting ? resetAndClose() : undefined)}
    >
      <DialogContent className="sm:max-w-md" aria-describedby={undefined}>
        <DialogHeader>
          <DialogTitle>
            {account === null ? "" : t("settings.social.connectTitle", { label: account.label })}
          </DialogTitle>
          <DialogDescription>
            {phase === "done" ? t("settings.social.oauthDone") : t("settings.social.connectDesc")}
          </DialogDescription>
        </DialogHeader>

        {phase === "start" ? (
          <form
            className="grid gap-3"
            onSubmit={(e) => {
              e.preventDefault();
              void start();
            }}
          >
            <div className="grid gap-1.5">
              <label htmlFor="oauth-redirect" className="text-sm font-medium">
                {t("settings.social.oauthCallbackLabel")}
              </label>
              <Input
                id="oauth-redirect"
                value={redirectUri}
                onChange={(e) => setRedirectUri(e.target.value)}
                autoComplete="off"
                spellCheck={false}
                inputMode="url"
                disabled={connecting}
                placeholder={t("settings.social.oauthCallbackPlaceholder")}
              />
            </div>
            {error !== null ? (
              <p className="text-xs font-medium text-destructive" role="alert">
                {error}
              </p>
            ) : null}
            <DialogFooter>
              <Button type="button" variant="outline" onClick={resetAndClose} disabled={connecting}>
                {t("common.cancel")}
              </Button>
            </DialogFooter>
            {connecting ? (
              <p className="text-xs font-medium text-live" role="status">
                {t("settings.social.oauthStarting")}
              </p>
            ) : canStart ? (
              <Button type="submit">{t("settings.social.oauthStart")}</Button>
            ) : null}
          </form>
        ) : null}

        {phase === "complete" && authorizeUrl !== null ? (
          <form
            className="grid gap-3"
            onSubmit={(e) => {
              e.preventDefault();
              void complete();
            }}
          >
            <p className="text-sm">
              <a
                href={authorizeUrl}
                target="_blank"
                rel="noopener noreferrer"
                className="font-medium underline underline-offset-4"
              >
                {t("settings.social.oauthOpenLink")}
              </a>
            </p>
            <div className="grid gap-1.5">
              <label htmlFor="oauth-callback" className="text-sm font-medium">
                {t("settings.social.oauthPasteLabel")}
              </label>
              <Input
                id="oauth-callback"
                value={callbackUrl}
                onChange={(e) => setCallbackUrl(e.target.value)}
                autoComplete="off"
                spellCheck={false}
                disabled={connecting}
                placeholder="https://example.com/callback?code=…&state=…"
              />
            </div>
            <div className="grid gap-1.5">
              <label htmlFor="oauth-password" className="text-sm font-medium">
                {t("settings.social.stepUpPassword")}
              </label>
              <Input
                id="oauth-password"
                type="password"
                value={password}
                onChange={(e) => setPassword(e.target.value)}
                autoComplete="current-password"
                disabled={connecting}
              />
            </div>
            {error !== null ? (
              <p className="text-xs font-medium text-destructive" role="alert">
                {error}
              </p>
            ) : null}
            <DialogFooter>
              <Button type="button" variant="outline" onClick={resetAndClose} disabled={connecting}>
                {t("common.cancel")}
              </Button>
            </DialogFooter>
            {connecting ? (
              <p className="text-xs font-medium text-live" role="status">
                {t("settings.social.oauthCompleting")}
              </p>
            ) : canComplete ? (
              <Button type="submit">{t("settings.social.oauthComplete")}</Button>
            ) : null}
          </form>
        ) : null}

        {phase === "done" ? (
          <div className="grid gap-3">
            {result !== null ? (
              <p className="truncate font-mono text-xs text-muted-foreground">
                {result.scope !== "" ? `${result.scope} · ` : ""}
                {result.expiresIn > 0 ? `${result.expiresIn}s` : ""}
              </p>
            ) : null}
            <DialogFooter>
              <Button type="button" onClick={resetAndClose}>
                {t("common.close")}
              </Button>
            </DialogFooter>
          </div>
        ) : null}
      </DialogContent>
    </Dialog>
  );
}

/**
 * Dialog làm mới access token (M37.6): dùng refresh token đã lưu trong
 * `secrets.env`, không cần đi lại luồng ủy quyền. Admin + step-up mật khẩu vì
 * bước này ghi secret — chỉ một ô mật khẩu; kết quả hiển thị scope/thời lượng
 * và cờ `refresh_rotated` (nền tảng đã cấp refresh token mới).
 */
function OauthRefreshDialog({
  account,
  refreshing,
  error,
  store,
  onClose,
}: {
  account: SocialAccountDto | null;
  refreshing: boolean;
  error: string | null;
  store: SocialStore;
  onClose: () => void;
}) {
  const { t } = useI18n();
  const [phase, setPhase] = useState<"ask" | "done">("ask");
  const [password, setPassword] = useState("");
  const [result, setResult] = useState<{
    scope: string;
    expiresIn: number;
    refreshRotated: boolean;
  } | null>(null);

  const resetAndClose = () => {
    setPhase("ask");
    setPassword("");
    setResult(null);
    store.clearRefreshError();
    onClose();
  };

  const canRefresh = password !== "";

  const refresh = async () => {
    if (account === null || !canRefresh) return;
    const outcome = await store.refresh(account.id, password);
    if (outcome.ok) {
      setResult({
        scope: outcome.scope ?? "",
        expiresIn: outcome.expiresIn ?? 0,
        refreshRotated: outcome.refreshRotated ?? false,
      });
      setPassword("");
      setPhase("done");
    }
  };

  return (
    <Dialog
      open={account !== null}
      onOpenChange={(next) => (!next && !refreshing ? resetAndClose() : undefined)}
    >
      <DialogContent className="sm:max-w-md" aria-describedby={undefined}>
        <DialogHeader>
          <DialogTitle>
            {account === null ? "" : t("settings.social.refreshTitle", { label: account.label })}
          </DialogTitle>
          <DialogDescription>
            {phase === "done" ? t("settings.social.refreshDone") : t("settings.social.refreshDesc")}
          </DialogDescription>
        </DialogHeader>

        {phase === "ask" ? (
          <form
            className="grid gap-3"
            onSubmit={(e) => {
              e.preventDefault();
              void refresh();
            }}
          >
            <div className="grid gap-1.5">
              <label htmlFor="oauth-refresh-password" className="text-sm font-medium">
                {t("settings.social.stepUpPassword")}
              </label>
              <Input
                id="oauth-refresh-password"
                type="password"
                value={password}
                onChange={(e) => setPassword(e.target.value)}
                autoComplete="current-password"
                disabled={refreshing}
              />
            </div>
            {error !== null ? (
              <p className="text-xs font-medium text-destructive" role="alert">
                {error}
              </p>
            ) : null}
            <DialogFooter>
              <Button type="button" variant="outline" onClick={resetAndClose} disabled={refreshing}>
                {t("common.cancel")}
              </Button>
            </DialogFooter>
            {refreshing ? (
              <p className="text-xs font-medium text-live" role="status">
                {t("settings.social.refreshing")}
              </p>
            ) : canRefresh ? (
              <Button type="submit">{t("settings.social.refresh")}</Button>
            ) : null}
          </form>
        ) : null}

        {phase === "done" ? (
          <div className="grid gap-3">
            {result !== null ? (
              <div className="grid gap-1">
                <p className="truncate font-mono text-xs text-muted-foreground">
                  {result.scope !== "" ? `${result.scope} · ` : ""}
                  {result.expiresIn > 0 ? `${result.expiresIn}s` : ""}
                </p>
                <p className="text-xs text-muted-foreground">
                  {result.refreshRotated
                    ? t("settings.social.refreshRotated")
                    : t("settings.social.refreshKept")}
                </p>
              </div>
            ) : null}
            <DialogFooter>
              <Button type="button" onClick={resetAndClose}>
                {t("common.close")}
              </Button>
            </DialogFooter>
          </div>
        ) : null}
      </DialogContent>
    </Dialog>
  );
}

/**
 * Dialog sửa tài khoản (M37): metadata (label/handle/endpoint/notes) và tuỳ chọn
 * token + cặp Client ID/Secret. Admin + step-up mật khẩu vì có thể ghi secret.
 *
 * Trường secret để rỗng nghĩa là "giữ nguyên giá trị hiện tại" — dialog chỉ gửi
 * khi người dùng nhập thật (server từ chối token rỗng, còn client rỗng sẽ xoá
 * slot chủ ý). Metadata thì gửi nguyên trạng: xoá trắng ô = xoá giá trị.
 */
function EditAccountDialog({
  account,
  store,
  onClose,
}: {
  account: SocialAccountDto | null;
  store: SocialStore;
  onClose: () => void;
}) {
  const { t } = useI18n();
  const { clearMutationError } = store;
  const [label, setLabel] = useState("");
  const [handle, setHandle] = useState("");
  const [endpoint, setEndpoint] = useState("");
  const [notes, setNotes] = useState("");
  const [token, setToken] = useState("");
  const [clientId, setClientId] = useState("");
  const [clientSecret, setClientSecret] = useState("");
  const [password, setPassword] = useState("");

  // Prefill metadata mỗi lần mở dialog; secret/password luôn bắt đầu rỗng.
  // Chỉ phụ thuộc `account` (object đổi khi mở/đóng) — không đưa `store` vào
  // deps vì identity đổi mỗi render sẽ reset form liên tục.
  useEffect(() => {
    if (account === null) return;
    setLabel(account.label);
    setHandle(account.handle);
    setEndpoint(account.endpoint);
    setNotes(account.notes);
    setToken("");
    setClientId("");
    setClientSecret("");
    setPassword("");
  }, [account]);

  const mutating = account !== null && store.mutatingId === account.id;
  const canSubmit = label.trim() !== "" && password !== "" && !mutating;

  const resetAndClose = () => {
    clearMutationError();
    onClose();
  };

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    if (account === null || !canSubmit) return;
    const ok = await store.patch(account.id, {
      password,
      label: label.trim(),
      handle: handle.trim(),
      endpoint: endpoint.trim(),
      notes: notes.trim(),
      ...(token !== "" ? { token } : {}),
      ...(clientId.trim() !== "" ? { clientId: clientId.trim() } : {}),
      ...(clientSecret !== "" ? { clientSecret } : {}),
    });
    if (ok) {
      clearMutationError();
      onClose();
    }
  };

  return (
    <Dialog
      open={account !== null}
      onOpenChange={(next) => (!next && !mutating ? resetAndClose() : undefined)}
    >
      <DialogContent className="sm:max-w-lg" aria-describedby={undefined}>
        <DialogHeader>
          <DialogTitle>
            {account === null ? "" : t("settings.social.editTitle", { label: account.label })}
          </DialogTitle>
          <DialogDescription>
            {account === null ? "" : t("settings.social.stepUpDesc", { label: account.label })}
          </DialogDescription>
        </DialogHeader>
        <form className="grid gap-3" onSubmit={(e) => void submit(e)}>
          <div className="grid gap-3 sm:grid-cols-2">
            <div className="grid gap-1.5">
              <label htmlFor="edit-social-label" className="text-sm font-medium">
                {t("settings.social.nameLabel")}
              </label>
              <Input
                id="edit-social-label"
                value={label}
                onChange={(e) => setLabel(e.target.value)}
                autoComplete="off"
                disabled={mutating}
                placeholder={t("settings.social.namePlaceholder")}
              />
            </div>
            <div className="grid gap-1.5">
              <label htmlFor="edit-social-handle" className="text-sm font-medium">
                {t("settings.social.handleLabel")}
              </label>
              <Input
                id="edit-social-handle"
                value={handle}
                onChange={(e) => setHandle(e.target.value)}
                autoComplete="off"
                spellCheck={false}
                disabled={mutating}
                placeholder={t("settings.social.handlePlaceholder")}
              />
            </div>
            <div className="grid gap-1.5">
              <div className="flex items-center gap-1">
                <label htmlFor="edit-social-endpoint" className="text-sm font-medium">
                  {t("settings.social.endpointLabel")}
                </label>
                <HelpHint
                  title={t("settings.social.endpointLabel")}
                  text={t("settings.social.endpointHint")}
                  testId="help-hint-social-edit-endpoint"
                  className="size-4"
                />
              </div>
              <Input
                id="edit-social-endpoint"
                value={endpoint}
                onChange={(e) => setEndpoint(e.target.value)}
                autoComplete="off"
                spellCheck={false}
                inputMode="url"
                disabled={mutating}
                placeholder={t("settings.social.endpointPlaceholder")}
              />
            </div>
            <div className="grid gap-1.5">
              <label htmlFor="edit-social-notes" className="text-sm font-medium">
                {t("settings.social.notesLabel")}
              </label>
              <Input
                id="edit-social-notes"
                value={notes}
                onChange={(e) => setNotes(e.target.value)}
                autoComplete="off"
                disabled={mutating}
              />
            </div>
            <div className="grid gap-1.5">
              <label htmlFor="edit-social-token" className="text-sm font-medium">
                {t("settings.social.tokenLabel")}
              </label>
              <Input
                id="edit-social-token"
                type="password"
                value={token}
                onChange={(e) => setToken(e.target.value)}
                autoComplete="off"
                spellCheck={false}
                disabled={mutating}
                placeholder={t("settings.social.editTokenPlaceholder")}
              />
            </div>
            {account !== null ? (
              <>
                <div className="grid gap-1.5">
                  <div className="flex items-center gap-1">
                    <label htmlFor="edit-social-client-id" className="text-sm font-medium">
                      {t(`settings.social.oauthId.${account.platform}` as MessageKey)}
                    </label>
                    <HelpHint
                      title={t(`settings.social.oauthId.${account.platform}` as MessageKey)}
                      text={t("settings.social.oauthHint")}
                      testId="help-hint-social-edit-client-id"
                      className="size-4"
                    />
                  </div>
                  <Input
                    id="edit-social-client-id"
                    value={clientId}
                    onChange={(e) => setClientId(e.target.value)}
                    autoComplete="off"
                    spellCheck={false}
                    disabled={mutating}
                    placeholder={t("settings.social.editClientPlaceholder")}
                  />
                </div>
                <div className="grid gap-1.5">
                  <label htmlFor="edit-social-client-secret" className="text-sm font-medium">
                    {t(`settings.social.oauthSecret.${account.platform}` as MessageKey)}
                  </label>
                  <Input
                    id="edit-social-client-secret"
                    type="password"
                    value={clientSecret}
                    onChange={(e) => setClientSecret(e.target.value)}
                    autoComplete="off"
                    spellCheck={false}
                    disabled={mutating}
                    placeholder={t("settings.social.editClientPlaceholder")}
                  />
                </div>
              </>
            ) : null}
            <div className="grid gap-1.5">
              <label htmlFor="edit-social-password" className="text-sm font-medium">
                {t("settings.social.stepUpPassword")}
              </label>
              <Input
                id="edit-social-password"
                type="password"
                value={password}
                onChange={(e) => setPassword(e.target.value)}
                autoComplete="current-password"
                disabled={mutating}
              />
            </div>
          </div>
          {store.mutationError !== null ? (
            <p className="text-xs font-medium text-destructive" role="alert">
              {store.mutationError}
            </p>
          ) : null}
          <DialogFooter>
            <Button type="button" variant="outline" onClick={resetAndClose} disabled={mutating}>
              {t("common.cancel")}
            </Button>
            {mutating ? (
              <p className="self-center text-xs font-medium text-live" role="status">
                {t("settings.social.saving")}
              </p>
            ) : canSubmit ? (
              <Button type="submit">{t("common.save")}</Button>
            ) : null}
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
