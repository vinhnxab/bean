import { PlayIcon, SquareIcon } from "lucide-react";
import { useRef } from "react";

import { Badge, StatusDot } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { PageShell, Panel } from "@/components/ui/Page";
import { useI18n } from "@/i18n";
import { LIVE_ERROR_KEY } from "./protocol";
import { RtmpConfig } from "./RtmpConfig";
import { useLiveStream } from "./useLiveStream";

/**
 * Màn **Livestream** — phát trực tiếp video từ trình duyệt lên nền tảng xã hội
 * (TikTok đầu tiên) qua bean-streamer (M36).
 *
 * # Vì sao trang này tồn tại
 *
 * bean-streamer (`127.0.0.1:8765`) không có xác thực và chỉ nghe loopback: mở thẳng
 * thì ai ngồi ở máy Bean cũng phát được mà không cần mật khẩu, còn từ điện thoại
 * thì `127.0.0.1` trỏ sai máy. Tại đây signaling đi qua proxy cùng nguồn gốc
 * `/api/live/offer` — cookie phiên của Bean là hàng rào duy nhất; video+H.264
 * vẫn push RTMPS trực tiếp từ bean-streamer lên nền tiếp nhận (không qua Bean).
 *
 * # Một stream
 *
 * bean-streamer chỉ hỗ trợ **một** stream tại một thời điểm: người thứ hai nhận
 * 501/409. Bấm "Dừng" trước khi chuyển thiết bị — phiên zombie tự dọn sau ~45s
 * nhưng chờ thì lâu.
 */
export function LivePage() {
  const { t } = useI18n();
  const videoRef = useRef<HTMLVideoElement>(null);
  const { status, errorCode, detail, start, stop } = useLiveStream(videoRef);
  const streaming = status === "streaming";

  const badgeTone = streaming ? "working" : status === "error" ? "danger" : "idle";
  const badgeLabel = streaming
    ? t("live.streaming")
    : status === "connecting"
      ? t("live.connecting")
      : status === "error"
        ? t("live.errorTitle")
        : t("live.idle");

  return (
    // Một màn hình (mục 12.1): PageShell ép thành cột flex, Panel chiếm phần cao
    // còn lại của viewport — video co theo chiều cao (không phải theo width qua
    // `aspect-video`, nguyên nhân khiến trang phải cuộn trên màn thấp/điện thoại).
    <PageShell
      title={t("live.title")}
      description={t("live.description")}
      className="max-w-7xl flex min-h-0 flex-col"
    >
      <Panel className="flex min-h-0 flex-1 flex-col gap-4">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <Badge tone={badgeTone}>
            <StatusDot tone={badgeTone} />
            {badgeLabel}
          </Badge>
          {status === "idle" || status === "error" ? (
            <div className="flex flex-wrap gap-2">
              <Button onClick={() => void start("camera")}>
                <PlayIcon />
                {t("live.sourceCamera")}
              </Button>
              <Button variant="outline" onClick={() => void start("screen")}>
                {t("live.sourceScreen")}
              </Button>
            </div>
          ) : (
            <Button variant="outline" onClick={stop}>
              <SquareIcon />
              {t("live.stop")}
            </Button>
          )}
        </div>

        <video
          ref={videoRef}
          className="min-h-0 w-full flex-1 rounded-lg border border-border bg-surface object-contain"
          autoPlay
          muted
          playsInline
          aria-label={t("live.title")}
        />

        {status === "error" && errorCode !== null ? (
          <div
            className="rounded-lg border border-destructive/40 bg-destructive/10 p-4 text-sm text-destructive flex flex-col gap-3"
            role="alert"
          >
            <p>{t(LIVE_ERROR_KEY[errorCode])}</p>
            {detail !== null && detail !== "" ? <p className="mt-1 text-xs opacity-80">{detail}</p> : null}
            <Button onClick={() => void start("screen")} size="sm">
              {t("live.retry")}
            </Button>
          </div>
        ) : null}

        {status === "streaming" ? (
          <p className="text-xs text-muted-foreground">{t("live.hintOnePeer")}</p>
        ) : null}

        <RtmpConfig />
      </Panel>
    </PageShell>
  );
}
