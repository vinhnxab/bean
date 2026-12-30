import { type FormEvent, useEffect, useState } from "react";

import { api } from "@/api/client";
import type { SocialAccountDto } from "@/api/generated/SocialAccountDto";
import type { SocialTiktokCreatorInfoResponse } from "@/api/generated/SocialTiktokCreatorInfoResponse";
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
import { Textarea } from "@/components/ui/textarea";
import { useI18n } from "@/i18n";
import { useSocialPosts } from "./useSocialPosts";

/** Vị trí chọn sẵn trong ô tài khoản khi mở hộp thoại (chưa chọn gì). */
const NO_ACCOUNT = 0;

/** Giá trị privacy TikTok chấp nhận — fallback khi creator-info không trả danh sách. */
const TIKTOK_PRIVACY_FALLBACK = [
  "PUBLIC_TO_EVERYONE",
  "MUTUAL_FOLLOW_FRIENDS",
  "SELF_ONLY",
  "FOLLOWER_OF_CREATOR",
] as const;

/** Khóa i18n tĩnh cho từng giá trị privacy (i18n type không nhận key động). */
const TIKTOK_PRIVACY_KEYS: Record<
  string,
  | "marketing.tiktok.privacy.PUBLIC_TO_EVERYONE"
  | "marketing.tiktok.privacy.MUTUAL_FOLLOW_FRIENDS"
  | "marketing.tiktok.privacy.SELF_ONLY"
  | "marketing.tiktok.privacy.FOLLOWER_OF_CREATOR"
> = {
  PUBLIC_TO_EVERYONE: "marketing.tiktok.privacy.PUBLIC_TO_EVERYONE",
  MUTUAL_FOLLOW_FRIENDS: "marketing.tiktok.privacy.MUTUAL_FOLLOW_FRIENDS",
  SELF_ONLY: "marketing.tiktok.privacy.SELF_ONLY",
  FOLLOWER_OF_CREATOR: "marketing.tiktok.privacy.FOLLOWER_OF_CREATOR",
};

/**
 * Hộp thoại **tạo bài đăng từ nháp workspace** (M24/M48) — mở từ panel "Nháp
 * từ agent" (`WorkspaceDrafts`). Tiêu đề + nội dung prefill từ nháp; người
 * dùng chọn tài khoản đích và giờ đăng.
 *
 * (M52/D52.1) Tài khoản **TikTok** hiện thêm phần tuỳ chọn bắt buộc của TikTok
 * Content Posting API cho app review: creator-info (nickname + privacy được
 * phép), Privacy Status do người dùng chọn (không default), toggles
 * Comment/Duet/Stitch, công khai nội dung thương mại, file video (TikTok chỉ
 * nhận video) và câu khai báo trách nhiệm nội dung.
 *
 * Bài tạo ra ở trạng thái **nháp** (`social_posts.status = 'draft'`) — chưa
 * đăng đến khi được duyệt qua nút Duyệt trong hàng đợi (admin + step-up).
 * Lưu cần mật khẩu Bean (step-up, D19.5); mật khẩu là controlled trong phạm vi
 * hộp thoại, clear khi đóng — không lên state toàn trang (mục 15.6).
 */
export function CreatePostDialog({
  prefill,
  accounts,
  onClose,
}: {
  prefill: { name: string; text: string };
  accounts: SocialAccountDto[];
  onClose: () => void;
}) {
  const { t } = useI18n();
  const store = useSocialPosts();
  const [title, setTitle] = useState("");
  const [text, setText] = useState("");
  const [accountId, setAccountId] = useState(NO_ACCOUNT);
  const [scheduled, setScheduled] = useState("");
  const [password, setPassword] = useState("");

  // (D52.1) Tuỳ chọn TikTok — chỉ có nghĩa khi tài khoản là tiktok.
  const [filePath, setFilePath] = useState("");
  const [privacy, setPrivacy] = useState("");
  const [disableComment, setDisableComment] = useState(false);
  const [disableDuet, setDisableDuet] = useState(false);
  const [disableStitch, setDisableStitch] = useState(false);
  const [brandContent, setBrandContent] = useState(false);
  const [brandThirdParty, setBrandThirdParty] = useState(false);
  const [creatorInfo, setCreatorInfo] = useState<SocialTiktokCreatorInfoResponse | null>(null);
  const [creatorLoading, setCreatorLoading] = useState(false);
  const [creatorFailed, setCreatorFailed] = useState(false);

  const selectedAccount = accounts.find((account) => account.id === accountId) ?? null;
  const isTikTok = selectedAccount?.platform === "tiktok";

  // Prefill mỗi lần mở dialog; mật khẩu luôn bắt đầu rỗng. Chỉ phụ thuộc
  // `prefill` (object đổi khi mở/đóng).
  useEffect(() => {
    setTitle(prefill.name);
    setText(prefill.text);
    setAccountId(NO_ACCOUNT);
    setScheduled(defaultScheduleInput());
    setPassword("");
  }, [prefill]);

  // Đổi tài khoản ⇒ reset tuỳ chọn TikTok; tiktok ⇒ hỏi creator-info (admin,
  // chỉ đọc — thất bại không khoá form, chỉ hiện lỗi để người dùng kiểm tra).
  useEffect(() => {
    setFilePath("");
    setPrivacy("");
    setDisableComment(false);
    setDisableDuet(false);
    setDisableStitch(false);
    setBrandContent(false);
    setBrandThirdParty(false);
    setCreatorInfo(null);
    setCreatorFailed(false);
    if (accountId === NO_ACCOUNT || selectedAccount?.platform !== "tiktok") return;
    const controller = new AbortController();
    setCreatorLoading(true);
    api
      .socialTiktokCreatorInfo(accountId, controller.signal)
      .then((info) => {
        setCreatorInfo(info);
        setCreatorFailed(false);
      })
      .catch(() => {
        setCreatorInfo(null);
        setCreatorFailed(true);
      })
      .finally(() => setCreatorLoading(false));
    return () => controller.abort();
  }, [accountId, selectedAccount?.platform]);

  const privacyOptions =
    creatorInfo !== null && creatorInfo.privacy_level_options.length > 0
      ? creatorInfo.privacy_level_options
      : [...TIKTOK_PRIVACY_FALLBACK];

  const activeAccount = accountId !== NO_ACCOUNT;
  const canSubmit =
    activeAccount &&
    text.trim() !== "" &&
    scheduled !== "" &&
    password !== "" &&
    !store.creating &&
    // (D52.1) TikTok: privacy bắt buộc do người dùng chọn + bắt buộc có video.
    (!isTikTok || (privacy !== "" && filePath.trim() !== ""));

  const resetAndClose = () => {
    store.clearCreateOutcome();
    onClose();
  };

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    if (!canSubmit) return;
    const ok = await store.create({
      account_id: accountId,
      text: text.trim(),
      title: title.trim(),
      scheduled_at: new Date(scheduled).toISOString(),
      // (D52.1) TikTok: gửi đúng field mà server validate (`deny_unknown_fields`).
      ...(isTikTok
        ? {
            file_path: filePath.trim(),
            tiktok_options: {
              privacy_level: privacy,
              disable_comment: disableComment,
              disable_duet: disableDuet,
              disable_stitch: disableStitch,
              brand_content_toggle: brandContent,
              brand_content_commercially_third_party: brandContent && brandThirdParty,
            },
          }
        : {}),
      password,
    });
    if (ok) {
      setPassword("");
      store.clearCreateOutcome();
      onClose();
    }
  };

  return (
    <Dialog open onOpenChange={(next) => (!next && !store.creating ? resetAndClose() : undefined)}>
      <DialogContent className="sm:max-w-lg" aria-describedby={undefined}>
        <DialogHeader>
          <DialogTitle>{t("marketing.drafts.createTitle", { label: prefill.name })}</DialogTitle>
          <DialogDescription>{t("marketing.drafts.createDesc")}</DialogDescription>
        </DialogHeader>
        {/* Nội dung dài (phần TikTok) — hộp thoại tự cuộn bên trong, không phình trang. */}
        <div className="grid max-h-[calc(100svh_-_16rem)] gap-3 overflow-y-auto pr-1">
          <form className="grid gap-3" id="create-post-form" onSubmit={(e) => void submit(e)}>
            <div className="grid gap-1.5">
              <label htmlFor="create-post-account" className="text-sm font-medium">
                {t("marketing.queue.colAccount")}
              </label>
              <select
                id="create-post-account"
                value={accountId}
                onChange={(e) => setAccountId(Number(e.target.value))}
                className="rounded-md border border-border bg-transparent px-2 py-1.5 text-sm"
                disabled={store.creating}
              >
                <option value={NO_ACCOUNT}>—</option>
                {accounts
                  .filter((account) => account.enabled)
                  .map((account) => (
                    <option key={account.id} value={account.id}>
                      {account.label} ({account.platform})
                    </option>
                  ))}
              </select>
            </div>
            {isTikTok ? (
              <section className="grid gap-2 rounded-md border border-border p-2.5 text-sm">
                <p className="font-medium">{t("marketing.tiktok.section")}</p>
                {creatorLoading ? (
                  <p className="text-xs text-muted-foreground" role="status">
                    {t("marketing.tiktok.creatorLoading")}
                  </p>
                ) : null}
                {creatorFailed ? (
                  <p className="text-xs font-medium text-destructive" role="alert">
                    {t("marketing.tiktok.creatorFailed")}
                  </p>
                ) : null}
                {creatorInfo !== null ? (
                  <p className="text-xs text-muted-foreground">
                    {t("marketing.tiktok.creator", {
                      nickname: creatorInfo.creator_nickname || "—",
                      username: creatorInfo.creator_username || "—",
                    })}
                  </p>
                ) : null}
                <div className="grid gap-1.5">
                  <label htmlFor="create-post-file" className="font-medium">
                    {t("marketing.tiktok.fileLabel")}
                  </label>
                  <Input
                    id="create-post-file"
                    value={filePath}
                    onChange={(e) => setFilePath(e.target.value)}
                    placeholder={t("marketing.tiktok.filePlaceholder")}
                    autoComplete="off"
                    disabled={store.creating}
                  />
                  <p className="text-xs text-muted-foreground">{t("marketing.tiktok.fileRequired")}</p>
                  {creatorInfo !== null && creatorInfo.max_video_post_duration_sec > 0 ? (
                    <p className="text-xs text-muted-foreground">
                      {t("marketing.tiktok.duration", {
                        seconds: creatorInfo.max_video_post_duration_sec,
                      })}
                    </p>
                  ) : null}
                </div>
                <div className="grid gap-1.5">
                  <label htmlFor="create-post-privacy" className="font-medium">
                    {t("marketing.tiktok.privacy")}
                  </label>
                  <select
                    id="create-post-privacy"
                    value={privacy}
                    onChange={(e) => setPrivacy(e.target.value)}
                    className="rounded-md border border-border bg-transparent px-2 py-1.5 text-sm"
                    disabled={store.creating}
                  >
                    <option value="">{t("marketing.tiktok.privacyPlaceholder")}</option>
                    {privacyOptions.map((option) => (
                      <option key={option} value={option}>
                        {TIKTOK_PRIVACY_KEYS[option] !== undefined ? t(TIKTOK_PRIVACY_KEYS[option]) : option}
                      </option>
                    ))}
                  </select>
                  <p className="text-xs text-muted-foreground">{t("marketing.tiktok.privacyHint")}</p>
                </div>
                <fieldset className="grid gap-1">
                  <legend className="font-medium">{t("marketing.tiktok.interaction")}</legend>
                  <label className="flex items-center gap-2">
                    <input
                      type="checkbox"
                      checked={disableComment}
                      onChange={(e) => setDisableComment(e.target.checked)}
                      disabled={store.creating || (creatorInfo?.comment_disabled ?? false)}
                    />
                    {t("marketing.tiktok.disableComment")}
                  </label>
                  <label className="flex items-center gap-2">
                    <input
                      type="checkbox"
                      checked={disableDuet}
                      onChange={(e) => setDisableDuet(e.target.checked)}
                      disabled={store.creating || (creatorInfo?.duet_disabled ?? false)}
                    />
                    {t("marketing.tiktok.disableDuet")}
                  </label>
                  <label className="flex items-center gap-2">
                    <input
                      type="checkbox"
                      checked={disableStitch}
                      onChange={(e) => setDisableStitch(e.target.checked)}
                      disabled={store.creating || (creatorInfo?.stitch_disabled ?? false)}
                    />
                    {t("marketing.tiktok.disableStitch")}
                  </label>
                </fieldset>
                <fieldset className="grid gap-1">
                  <legend className="font-medium">{t("marketing.tiktok.commercial")}</legend>
                  <p className="text-xs text-muted-foreground">{t("marketing.tiktok.commercialHelp")}</p>
                  <label className="flex items-center gap-2">
                    <input
                      type="checkbox"
                      checked={brandContent}
                      onChange={(e) => {
                        setBrandContent(e.target.checked);
                        if (!e.target.checked) setBrandThirdParty(false);
                      }}
                      disabled={store.creating}
                    />
                    {t("marketing.tiktok.brandToggle")}
                  </label>
                  {brandContent ? (
                    <div className="grid gap-1 pl-6">
                      <label className="flex items-center gap-2">
                        <input
                          type="radio"
                          name="create-post-brand"
                          checked={!brandThirdParty}
                          onChange={() => setBrandThirdParty(false)}
                          disabled={store.creating}
                        />
                        {t("marketing.tiktok.brandYourself")}
                      </label>
                      <label className="flex items-center gap-2">
                        <input
                          type="radio"
                          name="create-post-brand"
                          checked={brandThirdParty}
                          onChange={() => setBrandThirdParty(true)}
                          disabled={store.creating}
                        />
                        {t("marketing.tiktok.brandThirdParty")}
                      </label>
                    </div>
                  ) : null}
                </fieldset>
              </section>
            ) : null}
            <div className="grid gap-1.5">
              <label htmlFor="create-post-title" className="text-sm font-medium">
                {t("marketing.queue.colTitle")}
              </label>
              <Input
                id="create-post-title"
                value={title}
                onChange={(e) => setTitle(e.target.value)}
                autoComplete="off"
                disabled={store.creating}
              />
            </div>
            <div className="grid gap-1.5">
              <label htmlFor="create-post-text" className="text-sm font-medium">
                {t("marketing.queue.textLabel")}
              </label>
              <Textarea
                id="create-post-text"
                value={text}
                onChange={(e) => setText(e.target.value)}
                rows={6}
                disabled={store.creating}
                className="min-h-24"
              />
            </div>
            {isTikTok ? (
              <div className="grid gap-1.5">
                <p className="text-sm font-medium">{t("marketing.tiktok.preview")}</p>
                <pre className="max-h-32 overflow-y-auto whitespace-pre-wrap break-words rounded-md border border-border p-2 text-xs text-muted-foreground">
                  {text.trim() === "" ? "—" : text}
                </pre>
                <p className="text-xs text-muted-foreground">{t("marketing.tiktok.processing")}</p>
                <p className="text-xs text-muted-foreground">{t("marketing.tiktok.declaration")}</p>
              </div>
            ) : null}
            <div className="grid gap-3 sm:grid-cols-2">
              <div className="grid gap-1.5">
                <label htmlFor="create-post-scheduled" className="text-sm font-medium">
                  {t("marketing.queue.colScheduled")}
                </label>
                <Input
                  id="create-post-scheduled"
                  type="datetime-local"
                  value={scheduled}
                  onChange={(e) => setScheduled(e.target.value)}
                  autoComplete="off"
                  disabled={store.creating}
                />
              </div>
              <div className="grid gap-1.5">
                <label htmlFor="create-post-password" className="text-sm font-medium">
                  {t("marketing.stepUpPassword")}
                </label>
                <Input
                  id="create-post-password"
                  type="password"
                  value={password}
                  onChange={(e) => setPassword(e.target.value)}
                  autoComplete="current-password"
                  disabled={store.creating}
                />
              </div>
            </div>
          </form>
        </div>
        {store.createError !== null ? (
          <p className="text-xs font-medium text-destructive" role="alert">
            {store.createError}
          </p>
        ) : null}
        <DialogFooter>
          <Button type="button" variant="outline" onClick={resetAndClose} disabled={store.creating}>
            {t("common.cancel")}
          </Button>
          {store.creating ? (
            <p className="self-center text-xs font-medium text-live" role="status">
              {t("marketing.queue.saving")}
            </p>
          ) : canSubmit ? (
            <Button type="submit" form="create-post-form">
              {t("marketing.drafts.createPost")}
            </Button>
          ) : null}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

/** Mặc định giờ đăng: +1 giờ kể từ bây giờ, làm tròn phút — người dùng sửa
 * được; định dạng cho `input[type="datetime-local"]` (giờ địa phương). */
function defaultScheduleInput(): string {
  const date = new Date(Date.now() + 60 * 60 * 1000);
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}T${pad(date.getHours())}:${pad(date.getMinutes())}`;
}
