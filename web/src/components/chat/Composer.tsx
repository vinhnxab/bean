import gsap from "gsap";
import { ArrowUpIcon, ListTodoIcon, PaperclipIcon, SquareIcon, XIcon } from "lucide-react";
import { useLayoutEffect, useRef } from "react";
import type { ContextUsageDto } from "@/api/bindings";
import { ContextIndicator } from "@/components/chat/ContextIndicator";
import { FreehandButton } from "@/components/chat/FreehandButton";
import { VoiceButton } from "@/components/chat/VoiceButton";
import { useI18n } from "@/i18n";
import { Enter, useGsapAnimate } from "@/lib/anim";
import { cn } from "@/lib/utils";

/** Chiều cao tối đa trước khi khung bắt đầu cuộn bên trong. */
const MAX_HEIGHT_PX = 200;

/**
 * Ô soạn tin nhắn: tự giãn theo nội dung, nút gửi tròn bám góc phải.
 *
 * # Vì sao tự giãn thay vì `resize-y`
 *
 * Ở bản cũ textarea cao cố định 2 dòng và có tay nắm kéo. Ba vấn đề: (1) kéo
 * tay nắm bằng chuột trên điện thoại gần như không khả thi; (2) ô cao sẵn
 * chiếm màn hình dù chỉ có một dòng; (3) nút "Gửi" viết chữ nằm ngoài ô, xê
 * dịch theo chiều cao ô nên nhảy nhót mỗi lần gõ dòng thứ ba.
 *
 * Tự giãn theo `scrollHeight` giữ nút gửi **đứng yên ở đáy khung** và luôn nhìn
 * thấy kể cả khi đã cuộn hết vùng soạn.
 */
export type ComposerProps = {
  value: string;
  onChange: (value: string) => void;
  onSubmit: () => void;
  onStop: () => void;
  /** Đang chạy → hiện nút Dừng thay cho nút Gửi. */
  canStop: boolean;
  stopping: boolean;
  disabled: boolean;
  sendError: boolean;
  /** Bật nút mic push-to-talk (M27) — chỉ khi server đã bật voice. */
  voiceEnabled?: boolean;
  /** Kết quả STT được gửi thẳng như một lượt voice (Safe-only + trả lời ngắn). */
  onVoice?: (text: string) => void;
  /**
   * Ảnh đính kèm đang chờ gửi (gửi ảnh từ chat): `data:` URI cho thumbnail,
   * `null` khi không có. Tối đa một ảnh mỗi tin — chọn ảnh mới là thay ảnh cũ.
   */
  imagePreview?: string | null;
  /** Đang đọc/resize ảnh: nút gửi khoá, chip hiện trạng thái chờ. */
  imageBusy?: boolean;
  /** Lỗi ảnh (quá lớn, không đọc được) — hiển thị dưới khung soạn, viền khung đỏ. */
  imageError?: string | null;
  /** Nhận file từ nút đính kèm hoặc paste; không có thì ẩn nút đính kèm. */
  onPickImage?: (file: File) => void;
  /** Xoá ảnh đang đính kèm (nút ✕ trên chip). */
  onRemoveImage?: () => void;
  /** Mức dùng context cho chỉ báo dưới ô soạn; không truyền thì ẩn chỉ báo. */
  contextUsage?: ContextUsageDto | null;
  /** (D30) Plan mode đang bật: lượt kế tiếp chỉ thực thi sau khi người dùng duyệt kế hoạch. */
  planMode?: boolean;
  /** Bật/tắt plan mode; không truyền thì ẩn nút. */
  onTogglePlanMode?: () => void;
};

export function Composer({
  value,
  onChange,
  onSubmit,
  onStop,
  canStop,
  stopping,
  disabled,
  sendError,
  voiceEnabled = false,
  onVoice,
  imagePreview = null,
  imageBusy = false,
  imageError = null,
  onPickImage,
  onRemoveImage,
  contextUsage = null,
  planMode = false,
  onTogglePlanMode,
}: ComposerProps) {
  const { t } = useI18n();
  const ref = useRef<HTMLTextAreaElement>(null);
  const actionRef = useRef<HTMLButtonElement>(null);
  const fileRef = useRef<HTMLInputElement>(null);
  const hasImage = Boolean(imagePreview);
  // Gửi được khi có chữ HOẶC có ảnh; đang chuẩn bị ảnh thì khoá — ảnh chưa có
  // trong state, gửi bây giờ là mất ảnh (chuẩn bị xong mới enable lại).
  const canSend = !disabled && !imageBusy && (value.trim().length > 0 || hasImage);

  // Gửi ↔ Dừng là hai nút khác nhau (hai nhánh JSX), nên mỗi lần đổi là một
  // phần tử mới mount: bung nhẹ vào để mắt thấy cuộc trao đổi trạng thái, thay
  // vì nút "đột nhiên" đổi hình.
  useGsapAnimate(() => {
    const element = actionRef.current;
    if (!element) return;
    gsap.from(element, {
      opacity: 0,
      scale: 0.6,
      duration: 0.35,
      ease: "back.out(2.2)",
      clearProps: "opacity,transform",
    });
  }, [canStop]);

  /**
   * Tự giãn theo nội dung.
   *
   * Vì sao đọc `value` **bên trong** effect thay vì để dependency: hiệu ứng cần
   * chạy lại đúng khi `value` đổi, nhưng lại không dùng `value` để tính gì —
   * việc đo dựa trên `scrollHeight` của chính DOM. Khai báo `[value]` sẽ bị
   * `useExhaustiveDependencies` báo thừa; callback nội tuyến giữ đúng ý nghĩa
   * "đo lại khi nội dung đổi" mà không khai báo sai.
   *
   * Đặt lại `height = "auto"` trước khi đo là bắt buộc: nếu không, textarea giữ
   * chiều cao cũ và **không bao giờ co lại** khi người dùng xoá nhiều dòng.
   *
   * `useLayoutEffect` chứ không `useEffect`: phải căn chiều cao trước khi
   * trình duyệt vẽ, nếu không khung soạn nhấp nháy một nhịp mỗi lần gõ.
   *
   * `biome-ignore` phải nằm ngay dòng trên hook — comment nhiều dòng ở giữa
   * làm chỉ thị này không áp dụng (và lỗi lint quay lại).
   */
  // biome-ignore lint/correctness/useExhaustiveDependencies: `value` là điều kiện kích hoạt có chủ đích — đo lại khi nội dung đổi, dù thân effect đo bằng `scrollHeight` chứ không đọc `value`. Bỏ nó sẽ làm ô soạn chỉ tự giãn một lần rồi đứng yên.
  useLayoutEffect(() => {
    const element = ref.current;
    if (!element) return;
    element.style.height = "auto";
    element.style.height = `${Math.min(element.scrollHeight, MAX_HEIGHT_PX)}px`;
  }, [value]);

  return (
    // `pt-2 pb-3` (dọc): cụm soạn mỏng theo thanh tìm kiếm iOS; đáy 12px để
    // viên thuốc kính không chạm bo góc dưới của đảo nội dung. Trước đây wrapper
    // phủ gradient từ `--surface` lên vì khung soạn từng chồng lên vùng cuộn;
    // giờ nó nằm dưới vùng cuộn và trên kính của đảo — gradient nền đen sẽ hở
    // thành một vệt tối trên kính nên đã bỏ.
    <div className="px-3 pb-3 pt-2">
      <form
        className="mx-auto max-w-3xl"
        onSubmit={(event) => {
          event.preventDefault();
          onSubmit();
        }}
      >
        {/* Tỉ lệ mỏng theo thanh tìm kiếm iOS: `p-1.5` + textarea `min-h-8` cho
            một dòng cao 32px ĐÚNG bằng nút — tâm nút trùng tâm dòng chữ, không
            cần mẹo `mb-1` cũ. `rounded-3xl` (24px) trên khung 44px: quy tắc
            chồng tràn của border-radius tự co thành capsule trọn như search
            field Apple; khi textarea giãn nhiều dòng, bán kính giữ nguyên 24px
            nên hai đầu không phồng thành viên súng. Chip ảnh nằm TRONG khung kính
            (hàng trên), không đẩy trang dài ra. */}
        <div
          className={cn(
            "glass rounded-3xl border p-1.5 transition-colors",
            "focus-within:border-brand",
            sendError || imageError ? "border-alert" : "border-rule",
          )}
        >
          {imageBusy || hasImage ? (
            <div className="px-0.5 pb-1.5">
              <div className="flex items-center gap-2 rounded-2xl border border-rule bg-surface-raised p-1">
                {imageBusy ? (
                  <span className="px-1.5 py-2 text-xs text-muted-foreground" role="status">
                    {t("chat.image.processing")}
                  </span>
                ) : (
                  <>
                    <img
                      src={imagePreview ?? ""}
                      alt=""
                      className="size-12 shrink-0 rounded-lg border border-border object-cover"
                    />
                    <button
                      type="button"
                      onClick={onRemoveImage}
                      aria-label={t("chat.image.remove")}
                      title={t("chat.image.remove")}
                      className="flex size-6 shrink-0 items-center justify-center rounded-full text-muted-foreground transition-colors hover:bg-surface-hover hover:text-ink"
                    >
                      <XIcon className="size-3.5" />
                    </button>
                  </>
                )}
              </div>
            </div>
          ) : null}
          <div className="flex items-end gap-1.5">
            {onTogglePlanMode ? (
              <button
                type="button"
                onClick={onTogglePlanMode}
                disabled={disabled}
                aria-label={t("chat.plan.toggle")}
                title={t("chat.plan.toggle")}
                aria-pressed={planMode}
                className={cn(
                  "flex size-8 shrink-0 items-center justify-center rounded-full transition-colors disabled:pointer-events-none disabled:opacity-40",
                  planMode
                    ? "bg-brand/15 text-brand"
                    : "text-muted-foreground hover:bg-surface-hover hover:text-ink",
                )}
              >
                <ListTodoIcon className="size-4" />
              </button>
            ) : null}
            {onPickImage ? (
              <>
                {/* Input file ẩn: nút giấy kẹp chỉ gọi `click()` của nó. `sr-only`
                    thay `hidden` để userEvent.upload vươn tới được trong test. */}
                <input
                  ref={fileRef}
                  type="file"
                  accept="image/*"
                  className="sr-only"
                  aria-hidden="true"
                  tabIndex={-1}
                  onChange={(event) => {
                    const file = event.target.files?.[0];
                    // Reset để chọn lại CÙNG một file vẫn fire `change` lần nữa.
                    event.target.value = "";
                    if (file) onPickImage(file);
                  }}
                />
                <button
                  type="button"
                  disabled={disabled || imageBusy}
                  onClick={() => fileRef.current?.click()}
                  aria-label={t("chat.image.attach")}
                  title={t("chat.image.attach")}
                  className="flex size-8 shrink-0 items-center justify-center rounded-full text-muted-foreground transition-colors hover:bg-surface-hover hover:text-ink disabled:pointer-events-none disabled:opacity-40"
                >
                  <PaperclipIcon className="size-4" />
                </button>
              </>
            ) : null}
            {voiceEnabled && onVoice ? <VoiceButton disabled={disabled} onResult={onVoice} /> : null}
            {voiceEnabled && onVoice ? <FreehandButton /> : null}
            <textarea
              ref={ref}
              value={value}
              onChange={(event) => onChange(event.target.value)}
              onKeyDown={(event) => {
                // `isComposing`: IME tiếng Việt — Enter đang chọn dấu, gửi tin ở
                // giữa lúc gõ là mất dấu. Bỏ qua Enter khi đang compose.
                if (event.key === "Enter" && !event.shiftKey && !event.nativeEvent.isComposing) {
                  event.preventDefault();
                  onSubmit();
                }
              }}
              onPaste={(event) => {
                // Ảnh trong clipboard (screenshot chép vào) đi vào đường đính kèm;
                // clipboard chỉ có chữ thì giữ paste mặc định.
                const file = event.clipboardData?.files?.[0];
                if (file?.type.startsWith("image/")) {
                  event.preventDefault();
                  onPickImage?.(file);
                }
              }}
              rows={1}
              placeholder={t("chat.placeholder")}
              disabled={disabled}
              aria-label={t("chat.placeholder")}
              className="max-h-[200px] min-h-8 flex-1 resize-none bg-transparent px-2 py-1 text-sm leading-6 outline-none placeholder:text-muted-foreground"
            />
            {canStop ? (
              <button
                ref={actionRef}
                type="button"
                onClick={onStop}
                disabled={stopping}
                aria-label={stopping ? t("chat.stopping") : t("chat.stop")}
                title={stopping ? t("chat.stopping") : t("chat.stop")}
                className="flex size-8 shrink-0 items-center justify-center rounded-full border border-alert text-alert transition-colors hover:bg-alert hover:text-alert-ink disabled:opacity-50"
              >
                <SquareIcon className="size-3.5 fill-current" />
              </button>
            ) : (
              <button
                ref={actionRef}
                type="submit"
                disabled={!canSend}
                aria-label={t("chat.send")}
                title={t("chat.send")}
                // Nút tròn 32px đúng như Open WebUI: thao tác gửi lặp lại liên tục
                // nên phải là mục tiêu chạm lớn và không cần đọc nhãn.
                className="flex size-8 shrink-0 items-center justify-center rounded-full bg-brand text-brand-ink transition-colors hover:bg-brand-strong disabled:pointer-events-none disabled:opacity-40"
              >
                <ArrowUpIcon className="size-4" />
              </button>
            )}
          </div>
        </div>
        {imageError ? (
          <Enter kind="shake">
            <p className="mt-2 text-sm text-alert" role="alert">
              {imageError}
            </p>
          </Enter>
        ) : null}
        {sendError ? (
          <Enter kind="shake">
            <p className="mt-2 text-sm text-alert" role="alert">
              {t("chat.sendError")}
            </p>
          </Enter>
        ) : (
          <div className="mt-1.5 flex items-baseline justify-between gap-3">
            {/* Chỉ báo context nằm cạnh gợi ý phím tắt — cùng độ mờ thấp, không
                cạnh tranh với nội dung chat. */}
            {contextUsage ? (
              <ContextIndicator
                usedTokens={contextUsage.used_tokens}
                budgetTokens={contextUsage.budget_tokens}
              />
            ) : (
              <span />
            )}
            {/* Gợi ý phím tắt ở độ mờ thấp, chỉ đọc được khi người dùng chủ động
                tìm — không phải dòng chữ cạnh tranh với lời cuội. */}
            <p className="min-w-0 text-right text-xs text-muted-foreground/70">{t("chat.enterHint")}</p>
          </div>
        )}
      </form>
    </div>
  );
}
