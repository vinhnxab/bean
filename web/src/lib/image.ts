/**
 * Chuẩn bị ảnh đính kèm tin nhắn (gửi ảnh từ chat).
 *
 * Client chịu trách nhiệm đưa ảnh về kích thước server chấp nhận trước khi gửi
 * qua WS (trần base64 6 MB ở `bean-web::server::ws`):
 *
 * - Ảnh PNG/JPEG/WebP **nhỏ** (≤ `IMAGE_PASSTHROUGH_MAX_BYTES`) giữ nguyên byte
 *   gốc — không qua canvas nên không mất nét và không tốn CPU.
 * - Mọi ảnh khác (MIME lạ như gif/heic/avif, hoặc file lớn) được giải mã bằng
 *   canvas, downscale cạnh dài về ≤ 1568px và xuất **JPEG** — server chỉ nhận ba
 *   MIME `image/png | image/jpeg | image/webp`, nên MIME lạ bắt buộc convert.
 *
 * Hàm quyết định (`pickImagePlan`, `resizeDecision`, `base64FromDataUrl`) được
 * tách thuần để test được mà không cần canvas — jsdom không vẽ được ảnh.
 */

/** Ba MIME server chấp nhận — phải khớp `ALLOWED_IMAGE_MEDIA_TYPES` ở Rust. */
export type SendableImageMediaType = "image/png" | "image/jpeg" | "image/webp";

const SENDABLE_MEDIA_TYPES: readonly string[] = ["image/png", "image/jpeg", "image/webp"];

/** Ảnh đã sẵn sàng gửi lên WS: đúng shape `ImageDto` (base64 thuần, không prefix `data:`). */
export type PreparedImage = {
  media_type: SendableImageMediaType;
  data: string;
};

/** Cạnh dài tối đa sau downscale — bám giới hạn ảnh đầu vào của các LLM. */
export const MAX_IMAGE_EDGE_PX = 1568;

/** Chất lượng JPEG khi phải qua canvas (đề xuất của spec, mục gửi ảnh). */
export const JPEG_QUALITY = 0.85;

/** File gốc ở dưới ngưỡng này giữ nguyên byte (không re-encode, không mất nét). */
export const IMAGE_PASSTHROUGH_MAX_BYTES = 200 * 1024;

/**
 * Trần file gốc trước khi giải mã: ảnh to hơn thế thì từ chối sớm thay vì cố
 * decode (tốn RAM, có thể treo tab). Output sau convert vẫn bị chặn lần nữa ở
 * `MAX_IMAGE_B64_LENGTH` — đây chỉ là rào trước.
 */
export const MAX_IMAGE_FILE_BYTES = 20 * 1024 * 1024;

/** Trần chuỗi base64 server chấp nhận (`MAX_WS_IMAGE_B64_BYTES` ở Rust). */
export const MAX_IMAGE_B64_LENGTH = 6 * 1024 * 1024;

/**
 * Cách xử lý đã chọn cho một file ảnh.
 * `passthrough`: giữ nguyên byte và MIME gốc. `convert`: qua canvas, xuất JPEG.
 */
export type ImagePlan =
  | { action: "passthrough"; mediaType: SendableImageMediaType }
  | { action: "convert"; mediaType: "image/jpeg" };

/**
 * Chọn cách xử lý cho file ảnh (thuần, không I/O).
 *
 * Trả `null` với file không phải ảnh (`type` rỗng hoặc ngoài `image/*`) — người
 * gọi hiển thị lỗi thay vì gửi rác lên server.
 */
export function pickImagePlan(file: Pick<File, "type" | "size">): ImagePlan | null {
  if (SENDABLE_MEDIA_TYPES.includes(file.type) && file.size <= IMAGE_PASSTHROUGH_MAX_BYTES) {
    return { action: "passthrough", mediaType: file.type as SendableImageMediaType };
  }
  // MIME lạ (gif/heic/avif…) hoặc file lớn: bắt buộc qua canvas để vừa convert
  // sang MIME được phép, vừa downscale cho lọt trần kích thước.
  if (file.type.startsWith("image/")) return { action: "convert", mediaType: "image/jpeg" };
  return null;
}

/**
 * Kích thước đích khi vẽ canvas: giữ tỉ lệ, cạnh dài về tối đa `maxEdge`.
 * Ảnh nhỏ hơn giới hạn thì giữ nguyên (không phóng to). Làm tròn nhưng không
 * bao giờ cho kích thước 0.
 */
export function resizeDecision(
  width: number,
  height: number,
  maxEdge: number = MAX_IMAGE_EDGE_PX,
): { width: number; height: number; scaled: boolean } {
  const longest = Math.max(width, height);
  if (!Number.isFinite(longest) || longest <= maxEdge) {
    return {
      width: Math.max(1, Math.round(width)),
      height: Math.max(1, Math.round(height)),
      scaled: false,
    };
  }
  const scale = maxEdge / longest;
  return {
    width: Math.max(1, Math.round(width * scale)),
    height: Math.max(1, Math.round(height * scale)),
    scaled: true,
  };
}

/**
 * Tách phần base64 thuần khỏi `data:` URI (`canvas.toDataURL` / `FileReader`
 * đều trả kèm prefix `data:...;base64,` — server bắt buộc chuỗi thuần).
 */
export function base64FromDataUrl(dataUrl: string): string | null {
  const marker = ";base64,";
  const at = dataUrl.indexOf(marker);
  if (at < 0) return null;
  return dataUrl.slice(at + marker.length);
}

function readAsDataUrl(file: File): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => {
      if (typeof reader.result === "string") resolve(reader.result);
      else reject(new Error("kết quả đọc file không phải chuỗi data URL"));
    };
    reader.onerror = () => reject(reader.error ?? new Error("đọc file thất bại"));
    reader.readAsDataURL(file);
  });
}

/** Ảnh đã giải mã kèm hàm giải phóng tài nguyên (bitmap/native decode). */
type DecodedImage = {
  source: CanvasImageSource;
  width: number;
  height: number;
  release: () => void;
};

async function decodeImage(file: File): Promise<DecodedImage> {
  if (typeof createImageBitmap === "function") {
    const bitmap = await createImageBitmap(file);
    return { source: bitmap, width: bitmap.width, height: bitmap.height, release: () => bitmap.close() };
  }
  // Fallback trình duyệt cũ: giải mã qua <img> với object URL. Sau `load` ảnh đã
  // ở trong bộ nhớ giải mã nên revoke URL là an toàn trước khi vẽ.
  const url = URL.createObjectURL(file);
  const image = new Image();
  try {
    await new Promise<void>((resolve, reject) => {
      image.onload = () => resolve();
      image.onerror = () => reject(new Error("không giải mã được ảnh"));
      image.src = url;
    });
  } catch (error) {
    URL.revokeObjectURL(url);
    throw error;
  }
  return {
    source: image,
    width: image.naturalWidth,
    height: image.naturalHeight,
    release: () => URL.revokeObjectURL(url),
  };
}

/** Vẽ ảnh xuống canvas (downscale nếu cần) và xuất JPEG; `null` khi không vẽ được. */
async function renderToJpeg(file: File): Promise<string | null> {
  const decoded = await decodeImage(file);
  try {
    const { width, height } = resizeDecision(decoded.width, decoded.height);
    const canvas = document.createElement("canvas");
    canvas.width = width;
    canvas.height = height;
    const context = canvas.getContext("2d");
    if (!context) return null;
    context.drawImage(decoded.source, 0, 0, width, height);
    return canvas.toDataURL("image/jpeg", JPEG_QUALITY);
  } finally {
    decoded.release();
  }
}

/**
 * Chuẩn bị một file ảnh (từ nút đính kèm hoặc paste) thành `ImageDto` gửi được.
 *
 * Trả `null` với mọi lỗi (không phải ảnh, giải mã lỗi, output vượt trần server)
 * — người gọi chỉ cần hiển thị một thông báo lỗi chung, không phải phân nhánh.
 *
 * `maxBase64Length` chỉ dùng để test rào trần; mặc định là giới hạn của server.
 */
export async function prepareImageFile(
  file: File,
  { maxBase64Length = MAX_IMAGE_B64_LENGTH }: { maxBase64Length?: number } = {},
): Promise<PreparedImage | null> {
  const plan = pickImagePlan(file);
  if (!plan) return null;
  try {
    const dataUrl = plan.action === "passthrough" ? await readAsDataUrl(file) : await renderToJpeg(file);
    if (!dataUrl) return null;
    const data = base64FromDataUrl(dataUrl);
    if (!data || data.length > maxBase64Length) return null;
    return { media_type: plan.mediaType, data };
  } catch {
    return null;
  }
}
