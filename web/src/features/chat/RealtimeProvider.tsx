import { useQueryClient } from "@tanstack/react-query";
import {
  createContext,
  type ReactNode,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import type { DecisionDto, ImageDto, ServerMsg } from "@/api/bindings";
import { api } from "@/api/client";
import { ChatSocket, type SocketStatus } from "@/api/ws";
import { queryKeys } from "@/features/auth/queries";
import { isFreehandEnabled } from "@/features/chat/freehand";
import {
  maybeAlertServerMessage,
  notifyPendingConfirms,
  type PendingConfirmNotice,
} from "@/features/chat/notifyEvents";
import { useI18n } from "@/i18n";
import { playBase64Audio } from "@/lib/audio";
import { useChatStore } from "@/store/chat";

type RealtimeValue = {
  status: SocketStatus;
  /**
   * Gửi một tin bắt đầu run.
   *
   * `voice = true` khi nội dung đến từ nút mic push-to-talk (M27): Router giới hạn
   * lượt chỉ chạy tool `Safe` và chèn hướng dẫn trả lời một câu ngắn để TTS đọc.
   *
   * `image` đính kèm ảnh tin nhắn (gửi ảnh từ chat): lượt voice luôn không ảnh.
   * Bỏ qua khi undefined — wire JSON không chứa khoá `image`.
   *
   * `planMode = true` (D30) chạy lượt ở plan mode: chặn tool ghi đến khi người
   * dùng duyệt kế hoạch qua `request_plan_approval`.
   */
  sendStart: (
    sessionId: number,
    text: string,
    voice?: boolean,
    image?: ImageDto,
    planMode?: boolean,
  ) => boolean;
  sendCancel: (sessionId: number) => boolean;
  sendConfirm: (confirmId: string, decision: DecisionDto) => boolean;
};

const RealtimeContext = createContext<RealtimeValue | null>(null);

/** Một socket cho toàn app; đóng/reconnect không gắn với một run cụ thể. */
export function RealtimeProvider({ children }: { children: ReactNode }) {
  const queryClient = useQueryClient();
  const [status, setStatus] = useState<SocketStatus>("idle");
  const [socket, setSocket] = useState<ChatSocket | null>(null);
  const markSubmitting = useChatStore((state) => state.markSubmitting);
  const markStopping = useChatStore((state) => state.markStopping);
  const applySync = useChatStore((state) => state.applySync);
  const applyServerMessage = useChatStore((state) => state.applyServerMessage);
  const setConfirmSubmitting = useChatStore((state) => state.setConfirmSubmitting);
  const { t, lang } = useI18n();

  // Thông báo nền đọc `t` qua ref: callback của socket nằm trong effect với deps
  // ổn định — đưa `t` thẳng vào sẽ dựng lại socket mỗi lần đổi ngôn ngữ. Như
  // `seeded` trong ChatPage, gán ref lúc render là pattern đã có của codebase.
  const tRef = useRef(t);
  tRef.current = t;
  // Âm thanh gọi tên cần ngôn ngữ UI để chọn giọng đọc khớp — đọc qua ref cùng
  // lý do với `t` (deps của effect phải ổn định, không dựng lại socket).
  const langRef = useRef(lang);
  langRef.current = lang;
  // Khoá các sự kiện đã bắn thông báo — tái dùng `eventKey` của store, giữ ở ref
  // để callback socket đọc/ghi mà không tạo lại (mảng bị biến đổi tại chỗ).
  const notifiedKeys = useRef<string[]>([]);
  // Confirm đã bắn thông báo thành công ít nhất một kênh — `alertPendingConfirms`
  // dùng tập này để không nhắc lại confirm mà người dùng đã được thông báo.
  const alertedConfirms = useRef<Set<string>>(new Set());

  /**
   * Nhắc các confirm đang treo khi người dùng vừa rời tab.
   *
   * Xử lý đúng lỗ hổng của luồng "gửi tin từ web rồi chuyển sang Zed": confirm
   * đến khi tab còn hiển thị thì không bắn (đang nhìn thẻ) — nhưng nếu rời đi
   * mà chưa duyệt thì phải được nhắc ngay lúc chuyển sang ẩn, nếu không run
   * treo đến hết `timeout_seconds` rồi tự DENY mà người dùng không hay biết.
   * Chỉ quét confirm chưa ai quyết (`resolution === "pending"`) — confirm đang
   * gửi quyết định (`submitting`) không cần nhắc.
   */
  const alertPendingConfirms = useCallback(() => {
    if (document.visibilityState === "visible" && document.hasFocus()) return;
    const pending: PendingConfirmNotice[] = Object.values(useChatStore.getState().confirmsById)
      .filter((confirm) => confirm.resolution === "pending")
      .map((confirm) => ({
        confirmId: confirm.confirm_id,
        prompt: confirm.prompt,
        sessionId: confirm.session_id,
      }));
    if (pending.length === 0) return;
    notifyPendingConfirms(pending, tRef.current, langRef.current, alertedConfirms.current);
  }, []);

  // Session đã phát một lượt `voice = true` và đang chờ `final` để đọc thành tiếng.
  // Là `ref` vì không tham gia render — chỉ là bộ nhớ giữa `sendStart` và sự kiện
  // `final` (tới sau đó, ở vòng select của socket).
  const voiceTurns = useRef<Set<number>>(new Set());

  /**
   * Đọc câu trả lời cuối bằng TTS (M27). Lỗi (voice tắt, mạng, autoplay bị chặn)
   * **không** được làm hỏng UI — người dùng vẫn đọc được tin nhắn trong khung chat.
   */
  const speakReply = useCallback(async (text: string) => {
    const spoken = text.trim();
    if (!spoken || !isFreehandEnabled()) return;
    try {
      const result = await api.synthesize({ text: spoken });
      if (isFreehandEnabled()) await playBase64Audio(result.audio_base64, result.mime);
    } catch {
      // Im lặng có chủ đích.
    }
  }, []);

  useEffect(() => {
    const instance = new ChatSocket({
      socketFactory: (url) => new WebSocket(url),
      onStatus: setStatus,
      onSync: (message, reason) => {
        applySync(message, reason !== "initial");
        // Confirm pending phục hồi sau khi nối lại: tab đang ẩn thì người dùng
        // không nhìn thấy thẻ nào cả — nhắc ngay (D32).
        alertPendingConfirms();
        if (reason === "reconnect" || reason === "resync") {
          void queryClient.invalidateQueries({ queryKey: ["messages"] });
          // M31: WS nối lại thành công nghĩa là tiến trình mới đã nghe port —
          // bấm refetch `/api/status` NGAY để banner restart tắt realtime thay
          // vì chờ chu kỳ refetch 30 giây.
          void queryClient.invalidateQueries({ queryKey: queryKeys.status });
        }
      },
      onMessage: (message: ServerMsg) => {
        if (message.type === "pong" || message.type === "sync") return;
        const effect = applyServerMessage(message);
        if (message.type === "confirm_request") {
          void queryClient.invalidateQueries({ queryKey: queryKeys.messages(message.session_id) });
        }
        if (effect) {
          void queryClient.invalidateQueries({ queryKey: queryKeys.messages(effect.sessionId) });
          if (message.type === "final" || message.type === "notification") {
            void queryClient.invalidateQueries({ queryKey: queryKeys.sessions });
            // Chỉ báo context cập nhật sau mỗi lượt chạy xong (context chỉ đổi khi
            // có message mới được ghi DB).
            void queryClient.invalidateQueries({
              queryKey: queryKeys.contextUsage(effect.sessionId),
            });
          }
          if (message.type === "notification") {
            void queryClient.invalidateQueries({ queryKey: queryKeys.skillDrafts });
          }
          // Lượt voice: đọc câu trả lời cuối bằng TTS. Chỉ đọc cho session vừa phát
          // `voice = true`, nên thông báo nền của session khác không bị đọc oan.
          if (message.type === "final" && voiceTurns.current.has(message.session_id)) {
            voiceTurns.current.delete(message.session_id);
            void speakReply(message.text);
          }
        }
        // Cảnh báo khi tab đang ẩn: thông báo hệ thống + âm thanh gọi tên. Phải
        // chạy cho MỌI sự kiện, không chỉ những sự kiện sinh `RefreshEffect` —
        // `confirm_request` và `error` không sinh effect nhưng lại là hai sự
        // kiện quan trọng nhất cần thông báo. Tự dedupe theo `eventKey` — bắn
        // trùng không xảy ra khi socket phát lại sự kiện.
        const alerted = maybeAlertServerMessage(message, tRef.current, langRef.current, notifiedKeys.current);
        // Confirm bắn thành công thì ghi nhớ: đường "rời tab" sẽ không nhắc lại
        // confirm này (chặn thông báo kép giữa hai kênh cùng một sự kiện).
        if (alerted && message.type === "confirm_request") {
          alertedConfirms.current.add(message.confirm_id);
        }
      },
    });
    setSocket(instance);
    instance.start();
    return () => {
      instance.stop();
      setSocket(null);
    };
  }, [alertPendingConfirms, applyServerMessage, applySync, queryClient, speakReply]);

  useEffect(() => {
    // Rời tab theo hai kiểu: đổi tab/thu nhỏ cửa sổ (`visibilitychange`) hoặc
    // chuyển sang ứng dụng khác kiểu alt-tab/Zed (`blur` — cửa sổ còn hiển thị
    // nhưng mất focus). Điều kiện bắn cuối cùng vẫn do `canNotifyNow` quyết.
    document.addEventListener("visibilitychange", alertPendingConfirms);
    window.addEventListener("blur", alertPendingConfirms);
    return () => {
      document.removeEventListener("visibilitychange", alertPendingConfirms);
      window.removeEventListener("blur", alertPendingConfirms);
    };
  }, [alertPendingConfirms]);

  const sendStart = useCallback(
    (sessionId: number, text: string, voice = false, image?: ImageDto, planMode = false) => {
      if (
        !socket?.send({
          type: "start",
          session_id: sessionId,
          text,
          voice,
          image,
          plan_mode: planMode,
        })
      )
        return false;
      // Nhớ session này để đọc câu trả lời khi `final` tới (xem `onMessage`).
      if (voice) voiceTurns.current.add(sessionId);
      markSubmitting(sessionId);
      return true;
    },
    [markSubmitting, socket],
  );
  const sendCancel = useCallback(
    (sessionId: number) => {
      if (!socket?.send({ type: "cancel", session_id: sessionId })) return false;
      markStopping(sessionId);
      return true;
    },
    [markStopping, socket],
  );
  const sendConfirm = useCallback(
    (confirmId: string, decision: DecisionDto) => {
      if (!socket?.send({ type: "confirm", confirm_id: confirmId, decision })) return false;
      setConfirmSubmitting(confirmId, true);
      return true;
    },
    [setConfirmSubmitting, socket],
  );

  const value = useMemo(
    () => ({ status, sendStart, sendCancel, sendConfirm }),
    [status, sendStart, sendCancel, sendConfirm],
  );
  return <RealtimeContext.Provider value={value}>{children}</RealtimeContext.Provider>;
}

export function useRealtime(): RealtimeValue {
  const value = useContext(RealtimeContext);
  if (!value) throw new Error("useRealtime phải được dùng trong RealtimeProvider");
  return value;
}
