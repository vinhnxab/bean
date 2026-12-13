import { useState } from "react";

import { Badge, StatusDot } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { useI18n } from "@/i18n";
import { rtmpUrlIssue } from "./protocol";
import { useLiveRtmp } from "./useLiveRtmp";

/**
 * Khung **Cấu hình RTMPS** trên trang Livestream (M36.1) — dán URL RTMPS kèm
 * stream key (TikTok LIVE Center…) ngay trên UI thay vì sửa
 * `~/.config/bean-streamer/env` + `streamerctl restart` bằng tay.
 *
 * # Ranh giới bảo mật
 *
 * URL chứa stream key nên được xử lý như secret: input dạng password
 * (`autoComplete="off"`), **uncontrolled** — giá trị không nằm trong state nào,
 * clear input ngay khi lưu xong. PUT là admin + step-up mật khẩu (D19.5), lỗi
 * 401 `invalid_password` hiện tại dòng alert. Server không bao giờ trả lại giá
 * trị (GET chỉ có cờ `configured`) và không log.
 *
 * # Cảnh báo restart
 *
 * Lưu thành công sẽ restart bean-streamer → phiên camera/livestream đang chạy
 * bị ngắt — cảnh báo hiện sẵn dưới form để người dùng biết trước khi bấm.
 */
export function RtmpConfig() {
  const { t } = useI18n();
  const { configured, saving, saveError, outcome, save, clearOutcome } = useLiveRtmp();

  // Uncontrolled: chỉ giữ chuỗi rỗng/không-rỗng qua submit — không lưu URL trong state.
  const [urlInput, setUrlInput] = useState("");
  const [password, setPassword] = useState("");
  const [validationIssue, setValidationIssue] = useState<string | null>(null);

  const canSubmit = !saving && urlInput.trim() !== "" && password !== "";

  const submit = async (event: React.FormEvent) => {
    event.preventDefault();
    if (saving) return;
    const issue = rtmpUrlIssue(urlInput);
    if (issue !== null) {
      setValidationIssue(t(issue));
      return;
    }
    setValidationIssue(null);
    const ok = await save(urlInput, password);
    if (ok) {
      // Stream key không được sót lại trong DOM sau khi lưu.
      setUrlInput("");
      setPassword("");
    }
  };

  const outcomeText =
    outcome === "saved"
      ? t("live.rtmpSaved")
      : outcome === "saved_no_restart"
        ? t("live.rtmpSavedNoRestart")
        : null;

  return (
    <section className="rounded-lg border border-border p-4">
      <div className="flex items-center justify-between gap-4">
        <h3 className="text-sm font-medium">{t("live.rtmpTitle")}</h3>
        {configured !== null ? (
          <Badge tone={configured ? "working" : "idle"}>
            <StatusDot tone={configured ? "working" : "idle"} />
            {configured ? t("live.rtmpConfigured") : t("live.rtmpNotConfigured")}
          </Badge>
        ) : null}
      </div>

      <p className="mt-2 text-xs text-muted-foreground">{t("live.rtmpRestartWarning")}</p>

      <form
        className="mt-3 grid gap-2 sm:grid-cols-[1fr_auto] sm:items-start"
        onSubmit={(e) => void submit(e)}
      >
        <div className="grid gap-2 sm:col-span-2 sm:grid-cols-2">
          <Input
            type="password"
            value={urlInput}
            onChange={(e) => {
              setUrlInput(e.target.value);
              // Thông báo của lần lưu trước không nên treo lại khi người dùng gán URL mới.
              clearOutcome();
            }}
            autoComplete="off"
            spellCheck={false}
            placeholder={t("live.rtmpUrlPlaceholder")}
            aria-label={t("live.rtmpUrlLabel")}
            disabled={saving}
          />
          <Input
            type="password"
            value={password}
            onChange={(e) => setPassword(e.target.value)}
            autoComplete="current-password"
            placeholder={t("live.rtmpPasswordLabel")}
            aria-label={t("live.rtmpPasswordLabel")}
            disabled={saving}
          />
        </div>
        {saving ? (
          <p className="sm:col-span-2 sm:w-fit text-xs font-medium text-live" role="status">
            {t("live.rtmpSaving")}
          </p>
        ) : canSubmit ? (
          <Button type="submit" size="sm" className="sm:col-span-2 sm:w-fit">
            {t("live.rtmpSave")}
          </Button>
        ) : null}
      </form>

      {validationIssue !== null ? (
        <p className="mt-2 text-xs text-destructive font-medium" role="alert">
          {validationIssue}
        </p>
      ) : null}
      {saveError !== null ? (
        <p className="mt-2 text-xs text-destructive font-medium" role="alert">
          {saveError}
        </p>
      ) : null}
      {outcomeText !== null ? (
        <p className="mt-2 text-xs text-live font-medium" role="status">
          {outcomeText}
        </p>
      ) : null}
    </section>
  );
}
