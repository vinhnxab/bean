import { type FormEvent, useMemo, useState } from "react";

import type { SocialAccountDto } from "@/api/generated/SocialAccountDto";
import { HelpHint } from "@/components/HelpHint";
import { Badge, StatusDot } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { EmptyState, ErrorState, LoadingState, PageShell, Panel } from "@/components/ui/Page";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { useI18n } from "@/i18n";
import type { MessageKey } from "@/i18n/vi";
import { SocialPostQueue } from "./SocialPostQueue";
import { StepUpDialog } from "./StepUpDialog";
import { groupByPlatform, isSocialPlatform, SOCIAL_PLATFORMS } from "./social";
import { useSocialAccounts } from "./useSocialAccounts";

/**
 * Trang **Marketing** — sổ tài khoản mạng xã hội (M37): X, Facebook, TikTok,
 * YouTube. Admin thêm tài khoản kèm token truy cập; token ghi vào `secrets.env`
 * qua server, UI không bao giờ hiển thị lại giá trị. Agent nhìn sổ qua tool
 * `social_accounts_list` rồi dùng `account_id` khi đăng (Phase 2).
 *
 * # Quy tắc bảo mật của trang này
 *
 * - Ô token và mật khẩu step-up là **password input**, xoá ngay sau khi gửi.
 * - Mọi mutation (bật/tắt, xoá) đều cần mật khẩu — hộp thoại `StepUpDialog`.
 * - GET chỉ trả metadata + **tên biến** token, nên danh sách an toàn để hiển thị
 *   cho mọi phiên đã đăng nhập; mutation là việc của admin (server tự chặn 403).
 *
 * # Progressive disclosure
 *
 * - Nút "Thêm tài khoản" **không hiển thị** cho đến khi form đã nhập đủ & hợp lệ
 *   (không để nút bị disable làm rườm rà giao diện).
 * - Nút "Bật/Tắt" và "Xoá" trên mỗi tài khoản chỉ hiện khi người dùng hover vào
 *   hàng đó (giảm nhiễu, chỉ hiện hành động khi có ý định).
 */
export function MarketingPage() {
  const { t } = useI18n();
  const store = useSocialAccounts();

  return (
    <PageShell title={t("marketing.title")} description={t("marketing.desc")}>
      <div className="grid gap-4 lg:grid-cols-2">
        <div className="lg:col-span-2">
          <AccountList store={store} />
          <CreateAccountForm store={store} />
        </div>
        <SocialPostQueue accounts={store.accounts ?? []} />
      </div>
    </PageShell>
  );
}

type SocialStore = ReturnType<typeof useSocialAccounts>;

function AccountList({ store }: { store: SocialStore }) {
  const { t } = useI18n();
  const { accounts, loadError, reload, mutatingId, mutationError, patch, remove } = store;
  // Hành động đang chờ mật khẩu step-up: bật/tắt hoặc xoá một tài khoản.
  const [pending, setPending] = useState<
    { kind: "toggle"; account: SocialAccountDto } | { kind: "delete"; account: SocialAccountDto } | null
  >(null);
  // ID tài khoản đang được hover để hiện nút hành động (progressive disclosure).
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
  if (accounts !== null && accounts.length === 0) {
    return <EmptyState title={t("marketing.emptyTitle")} description={t("marketing.emptyDesc")} />;
  }

  return (
    <Panel>
      <div className="flex items-center gap-2">
        <h2 className="text-sm font-semibold">{t("marketing.accountsTitle")}</h2>
        <HelpHint title={t("marketing.accountsTitle")} text={t("marketing.accountsHelp")} />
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
              {t(`marketing.platform.${group.platform}` as MessageKey)}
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
                            {t("marketing.enabled")}
                          </Badge>
                        ) : (
                          <Badge tone="idle">
                            <StatusDot tone="idle" />
                            {t("marketing.disabled")}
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
                          {account.enabled ? t("marketing.disable") : t("marketing.enable")}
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
              ? t(pending.account.enabled ? "marketing.disableTitle" : "marketing.enableTitle")
              : t("marketing.deleteTitle")
        }
        description={
          pending === null
            ? ""
            : pending.kind === "delete"
              ? t("marketing.deleteDesc", { label: pending.account.label })
              : t("marketing.stepUpDesc", { label: pending.account.label })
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
  // Token + mật khẩu: controlled ở mức form, clear ngay khi lưu xong — không giữ.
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
      // Secret không được sót lại trong DOM sau khi lưu.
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
        <h2 className="text-sm font-semibold">{t("marketing.addTitle")}</h2>
        <HelpHint title={t("marketing.addTitle")} text={t("marketing.addHelp")} />
      </div>

      <form className="mt-3 grid gap-3" onSubmit={(e) => void submit(e)}>
        <div className="grid gap-3 sm:grid-cols-2">
          <div className="grid gap-1.5">
            <label htmlFor="social-platform" className="text-sm font-medium">
              {t("marketing.platformLabel")}
            </label>
            <Select value={platform} onValueChange={setPlatform}>
              <SelectTrigger id="social-platform">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                {SOCIAL_PLATFORMS.map((value) => (
                  <SelectItem key={value} value={value}>
                    {t(`marketing.platform.${value}` as MessageKey)}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          </div>
          <div className="grid gap-1.5">
            <label htmlFor="social-label" className="text-sm font-medium">
              {t("marketing.nameLabel")}
            </label>
            <Input
              id="social-label"
              value={label}
              onChange={(e) => setLabel(e.target.value)}
              autoComplete="off"
              disabled={store.creating}
              placeholder={t("marketing.namePlaceholder")}
            />
          </div>
          <div className="grid gap-1.5">
            <label htmlFor="social-handle" className="text-sm font-medium">
              {t("marketing.handleLabel")}
            </label>
            <Input
              id="social-handle"
              value={handle}
              onChange={(e) => setHandle(e.target.value)}
              autoComplete="off"
              spellCheck={false}
              disabled={store.creating}
              placeholder={t("marketing.handlePlaceholder")}
            />
          </div>
          <div className="grid gap-1.5">
            <label htmlFor="social-endpoint" className="text-sm font-medium">
              {t("marketing.endpointLabel")}
            </label>
            <Input
              id="social-endpoint"
              value={endpoint}
              onChange={(e) => setEndpoint(e.target.value)}
              autoComplete="off"
              spellCheck={false}
              inputMode="url"
              disabled={store.creating}
              placeholder={t("marketing.endpointPlaceholder")}
            />
            <p className="text-xs text-muted-foreground">{t("marketing.endpointHint")}</p>
          </div>
          <div className="grid gap-1.5">
            <label htmlFor="social-token" className="text-sm font-medium">
              {t("marketing.tokenLabel")}
            </label>
            <Input
              id="social-token"
              type="password"
              value={token}
              onChange={(e) => {
                setToken(e.target.value);
                // Thông báo của lần lưu trước không treo lại khi nhập giá trị mới.
                store.clearCreateOutcome();
              }}
              autoComplete="off"
              spellCheck={false}
              disabled={store.creating}
            />
          </div>
          <div className="grid gap-1.5">
            <label htmlFor="social-notes" className="text-sm font-medium">
              {t("marketing.notesLabel")}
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
              {t("marketing.stepUpPassword")}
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
              {t("marketing.saving")}
            </p>
          ) : canSubmit ? (
            <Button type="submit">{t("marketing.addSubmit")}</Button>
          ) : null}
          {store.created ? (
            <p className="text-xs font-medium text-live" role="status">
              {t("marketing.saved")}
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
