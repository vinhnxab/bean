import { PlayIcon, SquareIcon } from "lucide-react";
import { useRef } from "react";

import { Badge, StatusDot } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { PageShell, Panel } from "@/components/ui/Page";
import { useI18n } from "@/i18n";
import { CAMERA_ERROR_KEY } from "./protocol";
import { useCameraStream } from "./useCameraStream";

/**
 * Màn **Camera** — xem trực tiếp luồng Bean Streamer ngay trong Bean (D33.8).
 *
 * # Vì sao trang này tồn tại
 *
 * Relay gốc (`127.0.0.1:8765`) không có xác thực và chỉ nghe loopback: mở thẳng
 * thì ai ngồi ở máy Bean cũng xem được mà không cần mật khẩu, còn từ điện thoại
 * thì `127.0.0.1` trỏ sai máy. Tại đây signaling đi qua proxy cùng nguồn gốc
 * `/api/streamer/offer` — cookie phiên của Bean là hàng rào duy nhất; video vẫn
 * nối P2P trong LAN nên không tốn băng thông qua Bean.
 *
 * # Một peer
 *
 * Relay chỉ hỗ trợ **một** người xem: người thứ hai nhận 409. Bấm "Ngắt" trước
 * khi chuyển thiết bị — phiên zombie relay tự dọn sau ~45s nhưng chờ thì lâu.
 */
export function CameraPage() {
  const { t } = useI18n();
  const videoRef = useRef<HTMLVideoElement>(null);
  const { status, errorCode, detail, start, stop } = useCameraStream(videoRef);
  const live = status === "connected";

  const badgeTone = live ? "working" : status === "error" ? "danger" : "idle";
  const badgeLabel = live
    ? t("camera.live")
    : status === "connecting"
      ? t("camera.connecting")
      : status === "error"
        ? t("camera.errorTitle")
        : t("camera.idle");

  return (
    // Một màn hình (mục 12.1): PageShell ép thành cột flex, Panel chiếm phần cao
    // còn lại của viewport — video co theo chiều cao (không phải theo width qua
    // `aspect-video`, nguyên nhân khiến trang phải cuộn trên màn thấp/điện thoại).
    <PageShell
      title={t("camera.title")}
      description={t("camera.description")}
      className="max-w-7xl flex min-h-0 flex-col"
    >
      <Panel className="flex min-h-0 flex-1 flex-col gap-4">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <Badge tone={badgeTone}>
            <StatusDot tone={badgeTone} />
            {badgeLabel}
          </Badge>
          {status === "idle" || status === "error" ? (
            <Button onClick={() => void start()}>
              <PlayIcon />
              {status === "error" ? t("camera.retry") : t("camera.watch")}
            </Button>
          ) : (
            <Button variant="outline" onClick={stop}>
              <SquareIcon />
              {t("camera.stop")}
            </Button>
          )}
        </div>

        <video
          ref={videoRef}
          className="min-h-0 w-full flex-1 rounded-lg border border-border bg-surface object-contain"
          autoPlay
          muted
          playsInline
          controls
          aria-label={t("camera.title")}
        />

        {status === "error" && errorCode !== null ? (
          <div
            className="rounded-lg border border-destructive/40 bg-destructive/10 p-4 text-sm text-destructive"
            role="alert"
          >
            <p>{t(CAMERA_ERROR_KEY[errorCode])}</p>
            {detail !== null && detail !== "" ? <p className="mt-1 text-xs opacity-80">{detail}</p> : null}
          </div>
        ) : null}

        {status === "connected" ? (
          <p className="text-xs text-muted-foreground">{t("camera.hintOnePeer")}</p>
        ) : null}
      </Panel>
    </PageShell>
  );
}
