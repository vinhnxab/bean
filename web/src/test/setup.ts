// Thiết lập cho mọi test của Vitest (agents.md mục 3.2, 20).
// - jest-dom: matcher như `toBeInTheDocument()`, `toHaveTextContent()`.
// - KHÔNG bật `dangerouslySetInnerHTML` hay tài nguyên ngoài trong test (mục 0.9).
import "@testing-library/jest-dom/vitest";
import { cleanup, configure } from "@testing-library/react";
import { afterAll, afterEach, beforeAll, vi } from "vitest";

// Mặc định asyncUtilTimeout của Testing Library là 1000ms, quá sát khi 4 worker
// jsdom chạy song song nạp lazy route hoặc FileReader — nới lên 5000ms (vẫn nằm
// gọn trong testTimeout 30s của Vitest) để tránh flake giả.
configure({ asyncUtilTimeout: 5000 });

import { testServer } from "@/test/server";

/**
 * jsdom không có `navigator.clipboard`, mà component sao chép gọi
 * `navigator.clipboard?.writeText(...)`. Nếu không mock, lệnh đó rơi vào
 * `undefined` và test không phân biệt được "đã sao chép" với "hỏng".
 *
 * Dùng `stubGlobal` + khôi phục bằng `unstubAllGlobals` để không rò sang test
 * khác trong cùng file.
 */
beforeAll(() => {
  vi.stubGlobal("navigator", {
    ...navigator,
    clipboard: { writeText: vi.fn().mockResolvedValue(undefined) },
  });
});

/**
 * jsdom không cài `Element.prototype.scrollIntoView`, còn `@radix-ui/react-select`
 * gọi nó ở effect mount để cuộn mục đang chọn vào khung nhìn. Thiếu hàm này thì
 * `Select` **ném lỗi ngay khi mở**: test báo `Unable to find role="option"` chứ
 * không phải lý do thật, dễ khiến người đọc đi tìm ở component.
 *
 * Polyfill là hàm rỗng: cuộn không có ý nghĩa trong jsdom, nhưng việc nó **được
 * gọi** thì có — đó mới là thứ test đang cần khẳng định. Ghi lại ở đây thay vì
 * `vi.fn()` để không sinh thêm thứ cần dọn dẹp.
 */
beforeAll(() => {
  Element.prototype.scrollIntoView = function scrollIntoView() {};
});

/**
 * jsdom không có `Range.getClientRects/getBoundingClientRect`, mà CodeMirror
 * (editor màn Files) gọi chúng khi đo toạ độ để vẽ lớp highlight. Không polyfill
 * thì mỗi lần đo ném TypeError vào stderr (test vẫn pass nhưng log bẩn và có
 * rủi ro flake). Polyfill trả hình học rỗng: toạ độ vô nghĩa trong jsdom, điều
 * cần đảm bảo là lệnh đo **được gọi mà không ném**.
 */
beforeAll(() => {
  if (typeof Range === "undefined") return;
  const emptyRect = () => ({ x: 0, y: 0, width: 0, height: 0, top: 0, right: 0, bottom: 0, left: 0 });
  if (!Range.prototype.getClientRects) {
    Range.prototype.getClientRects = function getClientRects() {
      return { length: 0, item: () => null } as unknown as DOMRectList;
    };
  }
  if (!Range.prototype.getBoundingClientRect) {
    Range.prototype.getBoundingClientRect = function getBoundingClientRect() {
      return emptyRect() as DOMRect;
    };
  }
});

/**
 * jsdom KHÔNG có `window.matchMedia` (kiểm chứng được: `typeof matchMedia ===
 * "undefined"`), mà GSAP (`gsap.matchMedia`) gọi nó khi mount. Polyfill tối
 * giản, có chủ đích theo truy vấn:
 *
 * - `(prefers-reduced-motion: no-preference)` → `true`: đường animate CHẠY thật
 *   trong test, nên lỗi API GSAP sai sẽ lộ ra ngay thay vì bị che.
 * - `(prefers-reduced-motion: reduce)` → `false`: test riêng có thể override
 *   window.matchMedia để kiểm hành vi giảm chuyển động.
 *
 * Listener chỉ no-op: không test nào đổi cài đặt giữa chừng.
 */
beforeAll(() => {
  Object.defineProperty(window, "matchMedia", {
    configurable: true,
    writable: true,
    value: (query: string): MediaQueryList => ({
      matches: query.includes("no-preference"),
      media: query,
      onchange: null,
      addEventListener: () => {},
      removeEventListener: () => {},
      addListener: () => {},
      removeListener: () => {},
      dispatchEvent: () => false,
    }),
  });
});

/**
 * jsdom không có `ResizeObserver`, mà React Flow (`@xyflow/react`, sơ đồ
 * Topology của hub) dùng nó để đo khung chứa và từng node trước khi tính toạ
 * độ neo cho edge. Không polyfill thì mount ném ReferenceError ngay lập tức.
 * Polyfill rỗng: toạ độ vô nghĩa trong jsdom — điều test cần là component
 * mount được và testid/class trạng thái hiện diện trong DOM.
 */
beforeAll(() => {
  if (typeof globalThis.ResizeObserver === "undefined") {
    globalThis.ResizeObserver = class ResizeObserverStub {
      observe(): void {}
      unobserve(): void {}
      disconnect(): void {}
    };
  }
});

/**
 * Radix (dropdown, dialog) khi đóng một lớp phủ sẽ đặt
 * `document.body { pointer-events: none }` rồi **chỉ gỡ khi lớp phủ mở lại**.
 * Nếu test kết thúc đúng lúc menu đang đóng, thuộc tính này còn sót lại trên
 * `body` của jsdom — và mọi `user.click` ở test kế tiếp trong cùng file sẽ bị
 * chặn. Triệu chứng rất đáng ngờ: test chạy đơn lẻ thì xanh, chạy cả file thì
 * fail, và lỗi là "không tìm thấy phần tử" chứ không phải "bị chặn con trỏ".
 *
 * Dọn nó ở mọi test: đây là trạng thái do thư viện để lại, không phải trạng
 * thái mà test nào cố ý dựng, nên xoá là đúng.
 */
afterEach(() => {
  cleanup();
  document.body.style.removeProperty("pointer-events");
  testServer.resetHandlers();
});

afterAll(() => {
  vi.unstubAllGlobals();
  testServer.close();
});

beforeAll(() => testServer.listen({ onUnhandledRequest: "error" }));
