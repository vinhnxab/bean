import { PlayIcon, SquareIcon } from "lucide-react";
import { useEffect, useRef, useState } from "react";

import { Badge, StatusDot } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { PageShell, Panel } from "@/components/ui/Page";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { useI18n } from "@/i18n";
import { CAMERA_ERROR_KEY } from "./protocol";
import { useStreamerCameras } from "./queries";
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
 * # Đa camera (D33.10)
 *
 * Nguồn chân lý camera là `cameras.toml` phía relay, lấy qua
 * `GET /api/streamer/cameras` (proxy). Mỗi camera có một slot riêng nên chọn
 * camera khác là phiên khác; đổi camera giữa chừng thì bấm Ngắt rồi Xem lại.
 * Danh sách rỗng (legacy `--rtsp-url` hoặc chưa cấu hình) thì ẩn bộ chọn —
 * offer không mang `camera` sẽ được relay ghép vào luồng mặc định.
 */
export function CameraPage() {
  const { t } = useI18n();
  const videoRef = useRef<HTMLVideoElement>(null);
  const { status, errorCode, detail, start, stop } = useCameraStream(videoRef);
  const camerasQuery = useStreamerCameras();
  const cameras = camerasQuery.data?.cameras ?? [];
  const [cameraId, setCameraId] = useState<string>("");
  const live = status === "connected";

  // Camera mặc định = camera đầu trong danh sách; chỉ tự chọn lần đầu (khi chưa
  // từng set) để không đè lựa chọn của người dùng khi danh sách refetch.
  useEffect(() => {
    setCameraId((current) => current || cameras[0]?.id || "");
  }, [cameras]);

  const activeCamera = cameras.find((camera) => camera.id === cameraId);

  const badgeTone = live ? "working" : status === "error" ? "danger" : "idle";
  const badgeLabel = live
    ? t("camera.live")
    : status === "connecting"
      ? t("camera.connecting")
      : status === "error"
        ? t("camera.errorTitle")
        : t("camera.idle");

  const watch = () => void start(cameraId === "" ? undefined : cameraId);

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
          <div className="flex flex-wrap items-center gap-3">
            <Badge tone={badgeTone}>
              <StatusDot tone={badgeTone} />
              {badgeLabel}
            </Badge>
            {cameras.length > 0 ? (
              <Select
                value={cameraId}
                onValueChange={(next) => {
                  setCameraId(next);
                  // Đổi camera khi đang xem thì nhả slot cũ ngay — mỗi camera
                  // một slot, nhưng peer đang mở trỏ tới camera cũ thì vô ích.
                  if (status === "connected" || status === "connecting") stop();
                }}
              >
                <SelectTrigger size="sm" aria-label={t("camera.selectCamera")} className="min-w-40">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  {cameras.map((camera) => (
                    <SelectItem key={camera.id} value={camera.id}>
                      {camera.name}
                      {camera.active ? ` · ${t("camera.active")}` : ""}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            ) : null}
          </div>
          {status === "idle" || status === "error" ? (
            <Button onClick={watch} disabled={camerasQuery.isPending}>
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
          aria-label={
            activeCamera !== undefined ? `${t("camera.title")} — ${activeCamera.name}` : t("camera.title")
          }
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
