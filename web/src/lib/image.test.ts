import { describe, expect, it } from "vitest";

import {
  base64FromDataUrl,
  IMAGE_PASSTHROUGH_MAX_BYTES,
  MAX_IMAGE_B64_LENGTH,
  pickImagePlan,
  prepareImageFile,
  resizeDecision,
} from "@/lib/image";

/** Một PNG nhỏ thật (header + IEND): chỉ cần byte hợp lệ để FileReader đọc. */
const PNG_BYTES = new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13]);

function pngFile(sizeOverride?: number): File {
  const file = new File([PNG_BYTES], "shot.png", { type: "image/png" });
  if (sizeOverride !== undefined) {
    // `size` của File là readonly — ghi đè có chủ đích để mô phỏng file lớn mà
    // không phải dựng megabyte dữ liệu trong test.
    Object.defineProperty(file, "size", { value: sizeOverride });
  }
  return file;
}

describe("pickImagePlan — chọn cách xử lý theo MIME và kích thước", () => {
  it("ba MIME được phép, nhỏ: giữ nguyên byte (passthrough)", () => {
    for (const type of ["image/png", "image/jpeg", "image/webp"]) {
      expect(pickImagePlan({ type, size: 1024 })).toEqual({ action: "passthrough", mediaType: type });
    }
  });

  it("PNG đúng bằng ngưỡng vẫn passthrough, vượt ngưỡng thì convert", () => {
    expect(pickImagePlan({ type: "image/png", size: IMAGE_PASSTHROUGH_MAX_BYTES })).toEqual({
      action: "passthrough",
      mediaType: "image/png",
    });
    expect(pickImagePlan({ type: "image/png", size: IMAGE_PASSTHROUGH_MAX_BYTES + 1 })).toEqual({
      action: "convert",
      mediaType: "image/jpeg",
    });
  });

  it("MIME lạ (gif/heic/avif/svg) bắt buộc convert sang JPEG", () => {
    for (const type of ["image/gif", "image/heic", "image/avif", "image/svg+xml"]) {
      expect(pickImagePlan({ type, size: 10 })).toEqual({ action: "convert", mediaType: "image/jpeg" });
    }
  });

  it("file không phải ảnh trả null — không gửi MIME lạ lên server", () => {
    for (const type of ["application/pdf", "text/plain", "", "video/mp4"]) {
      expect(pickImagePlan({ type, size: 10 })).toBeNull();
    }
  });
});

describe("resizeDecision — downscale cạnh dài về tối đa 1568px", () => {
  it("ảnh ngang quá lớn: cạnh dài về 1568, giữ tỉ lệ", () => {
    expect(resizeDecision(4000, 2000)).toEqual({ width: 1568, height: 784, scaled: true });
  });

  it("ảnh dọc quá lớn: chiều cao về 1568", () => {
    expect(resizeDecision(1000, 3000)).toEqual({ width: 523, height: 1568, scaled: true });
  });

  it("ảnh trong giới hạn giữ nguyên, không phóng to", () => {
    expect(resizeDecision(1200, 800)).toEqual({ width: 1200, height: 800, scaled: false });
    expect(resizeDecision(1568, 1000)).toEqual({ width: 1568, height: 1000, scaled: false });
  });

  it("làm tròn nhưng không bao giờ cho kích thước 0", () => {
    expect(resizeDecision(3000, 3)).toEqual({ width: 1568, height: 2, scaled: true });
    expect(resizeDecision(3, 3000)).toEqual({ width: 2, height: 1568, scaled: true });
    expect(resizeDecision(0, 0).width).toBeGreaterThanOrEqual(1);
  });
});

describe("base64FromDataUrl — cắt prefix `data:...;base64,`", () => {
  it("tách đúng phần base64 thuần", () => {
    expect(base64FromDataUrl("data:image/jpeg;base64,QUJD")).toBe("QUJD");
    expect(base64FromDataUrl("data:image/png;base64,iVBORw0KGgo=")).toBe("iVBORw0KGgo=");
  });

  it("chuỗi không có marker base64 trả null", () => {
    expect(base64FromDataUrl("data:image/svg+xml,<svg/>")).toBeNull();
    expect(base64FromDataUrl("")).toBeNull();
  });
});

describe("prepareImageFile", () => {
  it("ảnh nhỏ được phép: giữ nguyên byte, trả base64 không có prefix data:", async () => {
    const prepared = await prepareImageFile(pngFile());
    expect(prepared).toEqual({
      media_type: "image/png",
      // FileReader của jsdom mã hoá cùng cách `btoa` — so bằng cách tự mã hoá lại.
      data: btoa(String.fromCodePoint(...PNG_BYTES)),
    });
    expect(prepared?.data.startsWith("data:")).toBe(false);
  });

  it("file không phải ảnh trả null", async () => {
    const file = new File([PNG_BYTES], "doc.pdf", { type: "application/pdf" });
    await expect(prepareImageFile(file)).resolves.toBeNull();
  });

  it("output vượt trần base64 server trả null (rào sau)", async () => {
    // Passthrough 200 KB cho base64 ~267 KB — chạm trần thật là bất khả thi trong
    // test, nên siết trần qua tuỳ chọn để khẳng định rào sau có chạy.
    const prepared = await prepareImageFile(pngFile(), { maxBase64Length: 10 });
    expect(prepared).toBeNull();
    // Trần mặc định phải khớp giới hạn server đã biết.
    expect(MAX_IMAGE_B64_LENGTH).toBe(6 * 1024 * 1024);
  });

  it("ảnh cần convert nhưng môi trường không vẽ được canvas → null (không ném)", async () => {
    // jsdom không có canvas/createImageBitmap: đường convert phải đi vào nhánh
    // lỗi và trả null thay vì làm sập chỗ gọi.
    const gif = new File([PNG_BYTES], "anim.gif", { type: "image/gif" });
    await expect(prepareImageFile(gif)).resolves.toBeNull();
  });
});
