import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { HttpResponse, http } from "msw";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { AgentListResponse } from "@/api/bindings";
import { AgentModeToggle } from "@/components/AgentModeToggle";
import { BeanAvatar } from "@/components/brand/BeanAvatar";
import { BeanMark } from "@/components/brand/BeanMark";
import { RealtimeProvider } from "@/features/chat/RealtimeProvider";
import { HubPage } from "@/features/hub/HubPage";
import { renderManagement } from "@/test/management";
import { testServer } from "@/test/server";

/**
 * Test HUB ở tầng UI.
 *
 * Sơ đồ topology đọc **dữ liệu thật** từ `/api/agents` — backend suy quan hệ
 * kiến trúc từ tag RBAC và lọc trước khi trả response; test phân quyền tầng API
 * nằm trong `crates/bean-web/tests/hub_agents.rs`. Ở đây chỉ test contract
 * hiển thị: node theo relation, trạng thái theo `AgentStatusDto`, trạng thái
 * rỗng — không test dữ liệu cấy vì sơ đồ không còn dữ liệu cấy.
 */

const AGENTS: AgentListResponse = {
  viewer_role: "admin",
  agents: [
    { role: "developer", status: "working", summary: "đang thực hiện lượt", risks: [], relation: "manages" },
    {
      role: "monitor",
      status: "awaiting_you",
      summary: "1 hành động đang chờ bạn duyệt",
      risks: ["chạy lệnhshell"],
      relation: "manages",
    },
    {
      role: "ops",
      status: "idle",
      summary: "không có việc nào đang chạy",
      risks: [],
      relation: "observes",
    },
    { role: "qa", status: "idle", summary: "không có việc nào đang chạy", risks: [], relation: "reviews" },
    {
      role: "security-scan",
      status: "idle",
      summary: "không có việc nào đang chạy",
      risks: [],
      relation: "alerts_directly",
    },
  ],
};

function mockAgents(list: AgentListResponse) {
  testServer.use(http.get("/api/agents", () => HttpResponse.json(list)));
}

/** jsdom không có WebSocket thật; socket im lặng để provider không mở kết nối. */
function stubWebSocket() {
  vi.stubGlobal(
    "WebSocket",
    class {
      readyState = 0;
      send() {}
      close() {}
    },
  );
}

function renderHub() {
  return renderManagement(
    <RealtimeProvider>
      <HubPage />
    </RealtimeProvider>,
  );
}

describe("HUB", () => {
  beforeEach(() => {
    stubWebSocket();
  });

  it("switches the shared dashboard to Bean only after saving Single", async () => {
    mockAgents(AGENTS);
    testServer.use(
      http.put("/api/settings/agent-mode", async ({ request }) => {
        expect(await request.json()).toBe("single");
        return HttpResponse.json("single");
      }),
    );
    renderManagement(
      <RealtimeProvider>
        <AgentModeToggle />
        <HubPage />
      </RealtimeProvider>,
    );
    const toggle = await screen.findByRole("switch");
    expect(toggle).toHaveAttribute("aria-checked", "true");
    await userEvent.click(toggle);
    expect(await screen.findByRole("heading", { name: "Bean" })).toBeInTheDocument();
    expect(toggle).toHaveAttribute("aria-checked", "false");
  });

  it("vẽ sơ đồ từ dữ liệu thật của /api/agents — node theo relation, không hardcode", async () => {
    mockAgents(AGENTS);
    renderHub();

    // Node cấu trúc luôn có; node agent chỉ có khi API trả về.
    await screen.findByTestId("topo-node-developer");
    expect(screen.getByTestId("topo-node-user")).toBeInTheDocument();
    expect(screen.getByTestId("topo-node-bean")).toBeInTheDocument();
    expect(screen.getByTestId("topo-node-qa")).toBeInTheDocument();
    // Tầng bảo mật (relation `alerts_directly`) là tầng độc lập, viền nét đứt
    // (`topo-sec`) — cảnh báo đi thẳng tới Bạn, không qua Bean. Nhãn phân cách
    // tầng đã bị bỏ: tầng thể hiện qua data-sec + đường cảnh báo.
    expect(screen.getByTestId("topo-node-security-scan")).toHaveAttribute("data-sec", "true");
    // `observes` (ops) là node thường ở hàng chuyên môn — không viền nét đứt.
    expect(screen.getByTestId("topo-node-ops")).not.toHaveAttribute("data-sec");

    // Agent KHÔNG có trong response phải vắng mặt — sơ đồ không tự bịa.
    expect(screen.queryByTestId("topo-node-finance-readonly")).not.toBeInTheDocument();
    // Nhãn phụ đề nói rõ dữ liệu sống.
    expect(screen.getByTestId("hub-topology")).toHaveTextContent("Live agent status");
  });

  it("trạng thái ô phản ánh AgentStatusDto, Bean suy từ số agent đang làm", async () => {
    mockAgents(AGENTS);
    renderHub();
    await screen.findByTestId("topo-node-developer");

    expect(screen.getByTestId("topo-node-developer")).toHaveClass("s-working");
    // awaiting_you dùng s-await (cam --need); chữ trạng thái đã bỏ khỏi ô —
    // nghĩa trạng thái mang bằng màu viền, chú giải màu ở cuối sơ đồ.
    expect(screen.getByTestId("topo-node-monitor")).toHaveClass("s-await");
    expect(screen.getByTestId("topo-node-qa")).toHaveClass("s-idle");
    // Có 1 agent working → Bean đang điều phối (viền xanh, không còn chữ).
    expect(screen.getByTestId("topo-node-bean")).toHaveClass("s-working");
    expect(screen.getByTestId("topo-node-bean")).not.toHaveTextContent("Coordinating");
  });

  it("chú giải trạng thái theo màu nằm ở cuối sơ đồ, bên phải", async () => {
    mockAgents(AGENTS);
    renderHub();
    await screen.findByTestId("topo-node-developer");

    // Ba chip trạng thái: viền màu khớp viền ô node (idle dim / working live / await need).
    expect(screen.getByText("Idle")).toBeInTheDocument();
    expect(screen.getByText("Running")).toBeInTheDocument();
    expect(screen.getByText("Waiting for you")).toBeInTheDocument();
    expect(document.querySelector(".topo-chip-working")).not.toBeNull();
    expect(document.querySelector(".topo-chip-await")).not.toBeNull();
  });

  it("danh sách agent rỗng hiện trạng thái trống, không bịa node nào", async () => {
    // msw mặc định trả `{ agents: [] }` — đúng kịch bản RBAC tắt/chưa có [[roles]].
    renderHub();
    expect(await screen.findByText("No agent is running")).toBeInTheDocument();
    expect(document.querySelector("[data-testid^='topo-node-']")).toBeNull();
  });

  it("không có control ghi dữ liệu — dấu hỏi HelpHint là nút duy nhất, chỉ mở popover", async () => {
    mockAgents(AGENTS);
    const { container } = renderHub();
    await screen.findByTestId("topo-node-developer");
    // Sơ đồ là **nội dung xem**: không ô nhập, không control ghi. Nút duy nhất
    // là dấu hỏi HelpHint (pattern description theo yêu cầu M-hub) — disclosure
    // không đụng dữ liệu; mọi nút khác trong khối này là sai thiết kế.
    expect(container.querySelector("input, select")).toBeNull();
    for (const button of Array.from(container.querySelectorAll("button"))) {
      expect(button.dataset.testid).toMatch(/^help-hint-/);
    }
  });

  it("node SVG không focusable — Tab chỉ tới dấu hỏi HelpHint, không tới node", async () => {
    mockAgents(AGENTS);
    renderHub();
    const user = userEvent.setup();
    await screen.findByTestId("topo-node-developer");

    // Node SVG là **nội dung**: không node nào gắn `tabIndex`. Nút dấu hỏi thì
    // focusable được — disclosure chuẩn a11y (Radix), không phải control ghi.
    const nodes = document.querySelectorAll("[data-testid^='topo-node-']");
    expect(nodes.length).toBe(7); // user + bean + developer + monitor + ops + qa + security-scan
    for (const node of nodes) {
      expect(node.getAttribute("tabindex")).toBeNull();
    }

    await user.tab();
    // Tab đầu tiên rơi vào nút dấu hỏi disclosure (HelpHint đầu trang), không
    // phải node SVG nào.
    expect(document.activeElement).toHaveAttribute("aria-label", "More info");
  });

  it("hàng chờ duyệt vắng mặt khi không có confirm nào", () => {
    renderHub();
    // Rỗng ⇒ không render khung trống nào cướp sự chú ý hay focus.
    expect(screen.queryByTestId("hub-confirm-queue")).not.toBeInTheDocument();
  });

  it("không tải tài nguyên từ domain ngoài", () => {
    const { container } = renderHub();
    // agents.md mục 12.3: không tài nguyên từ ngoài. Sơ đồ là SVG thuần, không
    // có img nào — nếu sau này thêm ảnh thì mọi `src` phải là đường dẫn cục bộ.
    for (const img of Array.from(container.querySelectorAll("img"))) {
      const src = img.getAttribute("src") ?? "";
      expect(src.startsWith("/") || src.startsWith("data:image/")).toBe(true);
      expect(src.startsWith("http")).toBe(false);
    }
    expect(container.querySelector("iframe")).toBeNull();
    expect(document.querySelector("script[src^='http']")).toBeNull();
  });

  it("BeanMark dùng currentColor, không gradient và không bóng", () => {
    const { container } = render(<BeanMark size={44} />);
    const svg = container.querySelector("svg");
    expect(svg?.getAttribute("stroke")).toBe("currentColor");
    expect(svg?.getAttribute("fill")).toBe("none");
    expect(container.querySelector("linearGradient")).toBeNull();
    expect(container.querySelector("filter")).toBeNull();
  });

  it("BeanAvatar trỏ tới ảnh thật, khai báo kích thước để chống layout shift", () => {
    const { container } = render(<BeanAvatar size={44} />);
    const img = container.querySelector("img");
    expect(img?.getAttribute("src")).toBe("/bean-avatar.png");
    // Không khai báo width/height thì ảnh đẩy layout khi tải xong.
    expect(img?.getAttribute("width")).toBe("44");
    expect(img?.getAttribute("height")).toBe("44");
    // Ảnh trang trí thì `alt` rỗng + aria-hidden, không đọc vấp trình đọc màn hình.
    expect(img?.getAttribute("alt")).toBe("");
    expect(img?.getAttribute("aria-hidden")).toBe("true");
  });

  // Lỗi thật: avatar trong tin Bean dài bị kéo giãn thành hình bầu dục.
  // Nguyên nhân: attribute width/height KHÔNG ràng buộc kích thước hiển thị, và
  // `<img>` trong flex container mặc định `align-items: stretch` nên bị kéo
  // theo chiều cao nội dung. `shrink-0` không cứu được vì chỉ chặn chiều ngang.
  it("BeanAvatar khoá cả width và height trong CSS để không bị kéo giãn", () => {
    const { container } = render(<BeanAvatar size={44} />);
    const img = container.querySelector<HTMLElement>("img");
    // Nếu một trong hai thiếu, trình duyệt sẽ suy ra chiều còn lại từ ảnh và
    // `align-items: stretch` sẽ nắm quyền chiều đó — tức là méo.
    expect(img?.style.width).toBe("44px");
    expect(img?.style.height).toBe("44px");
  });

  it("BeanAvatar giữ class nền tảng để không đổi hình dạng", () => {
    const { container } = render(<BeanAvatar size={44} />);
    const img = container.querySelector("img");
    // `shrink-0` chặn bóp ngang khi nội dung dài chiếm hết bề ngang;
    // `rounded-full` bo tròn. Không cần `object-fit`: ảnh và khung đều vuông,
    // đã so pixel trên Chrome thì mọi giá trị đều cho kết quả giống nhau.
    expect(img?.className).toContain("shrink-0");
    expect(img?.className).toContain("rounded-full");
  });

  it("BeanAvatar giữ CSS khoá kích thước ở mọi size dùng trong UI", () => {
    // 18 = "đang suy nghĩ", 26 = menu tài khoản, 28 = chat + node Manager,
    // 32 = TopNav, 56 = trang đăng nhập/trạng thái rỗng.
    for (const size of [18, 26, 28, 32, 56]) {
      const { container, unmount } = render(<BeanAvatar size={size} />);
      const img = container.querySelector<HTMLElement>("img");
      expect(img?.style.width).toBe(`${size}px`);
      expect(img?.style.height).toBe(`${size}px`);
      unmount();
    }
  });

  it("BeanAvatar có nhãn trợ năng khi được định danh", () => {
    const { container } = render(<BeanAvatar size={28} title="Bean" />);
    const img = container.querySelector("img");
    expect(img?.getAttribute("alt")).toBe("Bean");
    expect(img?.hasAttribute("aria-hidden")).toBe(false);
  });

  it("ảnh avatar tồn tại trong public/ và nhỏ hơn nhiều so với ảnh gốc", async () => {
    const { statSync } = await import("node:fs");
    // Ảnh gốc 500×500 ~264 KB; bản dùng trong UI phải nhẹ hơn hẳn.
    const generated = statSync("public/bean-avatar.png").size;
    const source = statSync("brand/bean.png").size;
    expect(generated).toBeLessThan(source);
    expect(generated).toBeLessThan(64 * 1024);
  });

  it("không mang nghĩa nào bằng chuyển động, và reduced-motion có lưới an toàn", async () => {
    const { container } = renderHub();

    // Trạng thái phải đọc được khi **tắt hẳn** chuyển động. Mọi chuyển động của
    // sơ đồ là keyframe tự đặt tên (topo-*), không qua utility Tailwind;
    // test này chặn utility `animate-*` (animate-pulse, animate-spin…) — nếu
    // sau này ai thêm vào để "cho sống", test đỏ và bắt họ cân nhắc lại.
    const moving = Array.from(container.querySelectorAll("*")).filter((el) =>
      Array.from(el.classList).some((c) => c.startsWith("animate-")),
    );
    expect(moving).toEqual([]);

    // Lưới an toàn toàn cục: tắt animation/transition/scroll khi người dùng
    // bật `prefers-reduced-motion`. Không có cái này thì lưới trên chỉ là ý thức.
    const { readFileSync } = await import("node:fs");
    const css = readFileSync("src/index.css", "utf8");
    const block = css.slice(css.indexOf("@media (prefers-reduced-motion: reduce)"));
    expect(block).toContain("animation-duration: 0.01ms");
    expect(block).toContain("transition-duration: 0.01ms");
    expect(block).toContain("scroll-behavior: auto");
  });

  it("index.html trỏ favicon vào badge PNG, không còn favicon.svg", async () => {
    const { existsSync, readFileSync } = await import("node:fs");
    const html = readFileSync("index.html", "utf8");

    // Icon chính là badge PNG sinh từ `brand/bean.png` (pnpm brand) — đúng hình
    // với avatar trong app, không có bản vector riêng để lệch. File favicon.svg
    // cũ phải biến mất hẳn: còn trong `public/` là vẫn bị nhúng vào bản build.
    expect(html).toContain('<link rel="icon" type="image/png" sizes="64x64" href="/bean-avatar-sm.png" />');
    expect(html).not.toContain("favicon.svg");
    expect(existsSync("public/favicon.svg")).toBe(false);

    // iOS bỏ qua PNG 64 và chỉ nhận apple-touch-icon đúng 180×180.
    expect(html).toContain('<link rel="apple-touch-icon" sizes="180x180" href="/apple-touch-icon.png" />');
  });

  it("mascot vector nằm trong viewBox của BeanMark, không bị cắt âm thầm", async () => {
    const { MARK_BOUNDS, MARK_NUDGE, MARK_VIEWBOX } = await import("@/components/brand/markPaths");
    const { container } = render(<BeanMark size={44} />);

    // SVG mặc định `overflow: hidden`: vượt `viewBox` là **bị cắt**, không báo
    // lỗi. Bản favicon cũ đẩy tai phải ra ngoài x=24 và mất tai mà không ai
    // nhận ra — component phải vẽ đúng viewBox khai báo của markPaths.
    const svg = container.querySelector("svg");
    expect(svg).toHaveAttribute("viewBox", MARK_VIEWBOX);

    const [, vbW, vbH] = /^0 0 ([\d.]+) ([\d.]+)$/.exec(MARK_VIEWBOX) ?? [];
    expect(vbW).toBe("24");

    // Mascot sau khi dịch (MARK_NUDGE) phải vẫn nằm trong ô.
    const moved = {
      minX: MARK_BOUNDS.minX + MARK_NUDGE.x,
      maxX: MARK_BOUNDS.maxX + MARK_NUDGE.x,
      minY: MARK_BOUNDS.minY + MARK_NUDGE.y,
      maxY: MARK_BOUNDS.maxY + MARK_NUDGE.y,
    };
    expect(moved.minX).toBeGreaterThanOrEqual(0);
    expect(moved.minY).toBeGreaterThanOrEqual(0);
    expect(moved.maxX).toBeLessThanOrEqual(Number(vbW));
    expect(moved.maxY).toBeLessThanOrEqual(Number(vbH));
  });
});
