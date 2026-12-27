import { describe, expect, it } from "vitest";

import type { MessageDto } from "@/api/bindings";
import { MESSAGE_PAGE_SIZE, olderCursor } from "@/features/chat/queries";

/** Trang message mô phỏng thứ tự REST: seq DESC (mới nhất đầu danh sách). */
function page(seqs: number[]): { messages: MessageDto[]; confirms: [] } {
  return {
    messages: seqs.map((seq) => ({
      id: seq,
      session_id: 1,
      seq,
      message: { role: "user", text: `m${seq}`, tool_calls: [], tool_call_id: null, is_error: false },
      created_at: "2026-12-27T00:00:00Z",
    })),
    confirms: [],
  };
}

describe("olderCursor — phân trang lùi của lịch sử chat", () => {
  it("lấy seq của tin CUỐI trang (tin cũ nhất), không phải tin đầu", () => {
    // Trang 30 tin: seq 300 (mới nhất) → 271 (cũ nhất), đúng thứ tự DESC của REST.
    const seqs = Array.from({ length: MESSAGE_PAGE_SIZE }, (_, index) => 300 - index);
    expect(olderCursor(page(seqs))).toBe(271);
  });

  it("trang ngắn hơn PAGE_SIZE nghĩa là đã hết lịch sử — không còn trang", () => {
    expect(olderCursor(page([3, 2, 1]))).toBeUndefined();
  });

  it("trang đầy đủ nhưng thiếu seq (dữ liệu lạ) trả null — fetch trang cũ hơn 1 lần rồi dừng", () => {
    const broken = page(Array.from({ length: MESSAGE_PAGE_SIZE }, (_, index) => 300 - index));
    broken.messages[MESSAGE_PAGE_SIZE - 1].seq = undefined as unknown as number;
    expect(olderCursor(broken)).toBeNull();
  });
});
