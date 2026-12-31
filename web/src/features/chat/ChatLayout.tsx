import {
  ActivityIcon,
  BrainIcon,
  CalendarClockIcon,
  CpuIcon,
  FileCodeIcon,
  FolderKanbanIcon,
  GaugeIcon,
  LandmarkIcon,
  type LucideIcon,
  MegaphoneIcon,
  MessageSquareIcon,
  PanelLeftCloseIcon,
  PanelLeftOpenIcon,
  PlugIcon,
  ScaleIcon,
  ScrollTextIcon,
  SettingsIcon,
  SparklesIcon,
  UsersIcon,
  VideoIcon,
  WrenchIcon,
  XIcon,
} from "lucide-react";
import { Suspense, useEffect, useMemo, useState } from "react";
import { NavLink, Outlet, useLocation, useMatch, useNavigate } from "react-router";

import { ModelStatusPill } from "@/components/ModelStatusPill";
import { RestartBanner } from "@/components/RestartBanner";
import { TopNav } from "@/components/TopNav";
import { RouteFallback } from "@/components/ui/Page";
import { Tooltip, TooltipContent, TooltipProvider, TooltipTrigger } from "@/components/ui/tooltip";
import { RightSidebar } from "@/features/chat/RightSidebar";
import { groupSessions } from "@/features/chat/sessionGroups";
import { DashboardSidebar } from "@/features/hub/DashboardSidebar";
import { useCreateSession, useSessions } from "@/features/sessions/queries";
import { SettingsSidebar } from "@/features/settings/SettingsSidebar";
import { useI18n } from "@/i18n";
import type { MessageKey } from "@/i18n/vi";
import { Enter } from "@/lib/anim";
import { useSidebarCollapsed } from "@/lib/sidebar";

/**
 * Mục điều hướng chính.
 *
 * Icon lấy từ `lucide-react` (đã có sẵn trong `package.json`, không tải thêm tài
 * nguyên ngoài — agents.md mục 0.9). Trước đây là ký tự Unicode `◈ ◌ ◉ ◇ ◷ ⚙
 * ⧉ ≡ ●`: chúng **đổi hình dáng theo font của hệ điều hành**, nên cùng một mục
 * trông khác nhau giữa Windows/macOS/Linux, và nét mảnh biến mất ở kích thước nhỏ.
 * Icon vector vẽ bằng `currentColor` nên kế thừa đúng màu chữ của vùng chứa.
 *
 * Khai báo **một bảng** thay vì rải mười lệnh `NavItem` rời rạc: nhãn lấy từ
 * từ điển qua `labelKey`, nên thêm/bớt mục là thêm/bớt một dòng ở đây, không phải
 * sửa cả khối JSX cho cân bằng thẩm mỹ.
 */
const NAV_ITEMS: { to: string; labelKey: MessageKey; icon: LucideIcon; end?: boolean }[] = [
  // HUB là mục đầu tiên vì `/` (trang chủ) hiện trạng thái cả hệ agent; "Trò chuyện"
  // phải trỏ `/chat` vì `/` đã thuộc về HUB.
  { to: "/", labelKey: "nav.hub", icon: GaugeIcon, end: true },
  { to: "/chat", labelKey: "nav.chat", icon: MessageSquareIcon },
  { to: "/memory", labelKey: "nav.memory", icon: BrainIcon },
  { to: "/skills", labelKey: "nav.skills", icon: SparklesIcon },
  { to: "/tasks", labelKey: "nav.tasks", icon: CalendarClockIcon },
  { to: "/work", labelKey: "nav.work", icon: FolderKanbanIcon },
  { to: "/camera", labelKey: "nav.camera", icon: VideoIcon },
  { to: "/live", labelKey: "nav.live", icon: VideoIcon },
  { to: "/marketing", labelKey: "nav.marketing", icon: MegaphoneIcon },
  { to: "/finance", labelKey: "nav.finance", icon: LandmarkIcon },
  { to: "/legal", labelKey: "nav.legal", icon: ScaleIcon },
  { to: "/crm", labelKey: "nav.crm", icon: UsersIcon },
  { to: "/tools", labelKey: "nav.tools", icon: WrenchIcon },
  { to: "/mcp", labelKey: "nav.mcp", icon: PlugIcon },
  { to: "/audit", labelKey: "nav.audit", icon: ScrollTextIcon },
  { to: "/status", labelKey: "nav.status", icon: ActivityIcon },
  { to: "/hardware", labelKey: "nav.hardware", icon: CpuIcon },
  { to: "/files", labelKey: "nav.files", icon: FileCodeIcon },
];

/**
 * Khung ứng dụng: TopNav (ngôn ngữ, chủ đề, tài khoản) + sidebar trái (điều
 * hướng chính) + nội dung + sidebar phải (hội thoại).
 *
 * Sidebar phải đổi nội dung theo trang: hội thoại ở các trang chat, nav cài đặt
 * ở màn Cài đặt, bảng tổng quan ở trang chủ Dashboard.
 */
export function ChatLayout() {
  const { t } = useI18n();
  const navigate = useNavigate();
  const location = useLocation();
  const [mobileOpen, setMobileOpen] = useState(false);
  const [collapsed, toggleCollapsed] = useSidebarCollapsed();
  // Ngăn kéo hội thoại (bên phải) chỉ có ý nghĩa trên mobile — desktop sidebar
  // luôn nằm sẵn. Mặc định đóng: mở trang trên desktop không bị "nhớ" trạng thái
  // ngăn kéo đã mở ở lần dùng mobile trước.
  const [historyOpen, setHistoryOpen] = useState(false);
  const [search, setSearch] = useState("");
  const [archived, setArchived] = useState(false);
  const sessions = useSessions({ q: search, archived });
  // Màn Cài đặt: cột phải là **nav cài đặt** (SettingsSidebar). Trang chủ
  // (Dashboard): cột phải là **bảng tổng quan** (DashboardSidebar) — token,
  // audit, registry. Các trang còn lại: danh sách hội thoại (RightSidebar).
  // Hai ngăn kéo không cùng tồn tại trên cùng một màn.
  const isSettings = location.pathname.startsWith("/settings");
  const isDashboard = location.pathname === "/";
  const showSessions = !isSettings && !isDashboard;
  // Cơ sở route cho hoạt ảnh chuyển màn: đổi `/sessions/1 → /sessions/2` KHÔNG
  // phải là "chuyển trang" (cùng khung chat, chỉ đổi ngữ cảnh) — remount cả khung
  // sẽ phá cuộn và trạng thái phiên đang chạy, nên gộp hai pathname về một khoá.
  const routeBase = location.pathname.replace(/\/sessions\/\d+$/, "/sessions");
  const isConversation = routeBase === "/sessions";
  // Vào màn bằng animation chỉ khi tới từ đăng nhập: LoginPage truyền
  // `state: { dashEnter: true }` khi điều hướng. F5 hay mở tab mới không có
  // state này → khung hiện tạm thời (không phát lại hoạt ảnh gây mệt mắt).
  const dashEntrance = (location.state as { dashEnter?: boolean } | null)?.dashEnter === true;
  // Phát đúng MỘT LẦN: xóa state ngay khi đã áp dụng, vì browser giữ lại
  // history.state qua F5. Chỉ xóa đúng field `usr` của React Router (nơi nó
  // cất location.state), giữ nguyên `key`/`idx` mà router cần để điều hướng.
  useEffect(() => {
    if (!dashEntrance) return;
    const current = window.history.state as { usr?: unknown } | null;
    window.history.replaceState({ ...current, usr: undefined }, "");
  }, [dashEntrance]);
  const createSession = useCreateSession();
  const [actionError, setActionError] = useState(false);
  // Gom nhóm theo mốc thời gian. `useMemo` vì `Date.now()` trả về mỗi lần
  // render — nếu không, danh sách bị dựng lại liên tục và nhảy nhóm khi
  // người dùng đang đọc (tin chủ động hay về giữa lúc họ xem danh sách).
  const groups = useMemo(
    () => groupSessions(sessions.data?.sessions ?? [], new Date()),
    [sessions.data?.sessions],
  );

  // Rời các trang chat và cài đặt (về HUB) thì đóng ngăn kéo phải: khi quay lại,
  // mở đúng trạng thái người dùng vừa định hướng xong thay vì bắt họ đóng lại.
  useEffect(() => {
    if (!showSessions && !isSettings) setHistoryOpen(false);
  }, [showSessions, isSettings]);

  async function newSession() {
    if (createSession.isPending) return;
    setActionError(false);
    try {
      const session = await createSession.mutateAsync({ title: null });
      setHistoryOpen(false);
      setMobileOpen(false);
      navigate(`/sessions/${session.id}`);
    } catch {
      setActionError(true);
    }
  }

  function deleted(id: number) {
    setHistoryOpen(false);
    setMobileOpen(false);
    if (location.pathname === `/sessions/${id}`) navigate("/");
  }

  return (
    // Khung "hòn đảo" (kiểu Telegram Web): mọi khối chính — sidebar trái, TopNav,
    // nội dung, sidebar phải — là một tấm kính bo góc riêng, nổi trên nền chung.
    // Đệm `p-*` của khung và `gap-*` giữa các đảo chính là khoảng hở để nền đen
    // + quầng môi trường lộ ra; nhờ vậy backdrop-blur của từng tấm kính có "đồ
    // để làm mờ" và mắt đọc được ranh giới giữa các khối. `h-svh overflow-hidden`
    // giữ khung cao đúng một màn hình. `isolate` gói `-z-10` của lớp quầng trong
    // khung này — thiếu nó, quầng trôi sau `bg-background` và biến mất.
    // `.dash-enter` chỉ có khi tới từ màn đăng nhập (location.state.dashEnter —
    // LoginPage truyền khi điều hướng): bật animation vào lần lượt của các đảo.
    <div
      className={`relative isolate flex h-svh flex-col overflow-hidden bg-background p-2 text-foreground md:p-3 ${dashEntrance ? "dash-enter" : ""}`}
    >
      <div aria-hidden="true" className="pointer-events-none absolute inset-0 -z-10 overflow-hidden">
        <div className="orb -left-32 -top-24 size-[26rem]" />
        {/* Quầng bên phải: tấm kính của sidebar phải cần thứ gì đó phía sau để
            blur hiện ra — trước đây cột phải nằm sát mép, giờ là đảo riêng nên
            được cấp quầng riêng theo. */}
        <div className="orb -right-24 top-1/3 size-[22rem]" />
        <div className="orb -bottom-40 left-1/3 size-[30rem]" />
      </div>
      {/* Hàng ba đảo: điều hướng | (nav + nội dung) | hội thoại/cài đặt.
          Hai sidebar là `fixed` trên mobile (ngăn kéo, không tham gia flex). */}
      <div className="flex min-h-0 flex-1 gap-2 overflow-hidden md:gap-3">
        {mobileOpen ? (
          <button
            type="button"
            aria-label={t("common.close")}
            className="fixed inset-0 z-20 bg-black/60 md:hidden"
            onClick={() => setMobileOpen(false)}
          />
        ) : null}
        {/*
          Rail thu gọn = `md:w-20`. Ở `< md` vẫn `w-72` và `md:` bị bỏ qua nên
          ngăn kéo trên điện thoại không bao giờ thành rail icon (xem `lib/sidebar.ts`).
        */}
        <aside
          // Mobile: ngăn kéo trượt ép mép (viền phải là mép thị giác duy nhất).
          // Desktop: đảo kính bo góc riêng, viền bao quanh định nghĩa mép trên
          // nền tối (bóng `.glass` gần như vô hình trên nền đen).
          className={`glass dash-anim-left fixed inset-y-0 left-0 z-20 flex w-72 -translate-x-full flex-col border-r border-border transition-[width,transform] duration-200 md:static md:translate-x-0 md:rounded-2xl md:border ${collapsed ? "md:w-20" : "md:w-72"} ${mobileOpen ? "translate-x-0" : ""}`}
          aria-label={t("app.title")}
          data-testid="sidebar-shell"
        >
          {/* Nút đóng ngăn kéo ở đầu sidebar: chỉ có ở `< md`. Brand đã nằm ở
              TopNav nên đầu ngăn kéo chỉ còn nút đóng, căn phải. */}
          {/* `h-14`: cùng chiều cao đảo TopNav (56px) nên kẻ ngang đầu đảo này
              thẳng hàng kẻ ngang của hai đảo còn lại qua khe hở.
              Mobile không có trạng thái thu gọn nên luôn hiện chấm kết nối. */}
          <div className="flex h-14 shrink-0 items-center justify-between border-b border-border p-3 md:hidden">
            <ModelStatusPill />
            <button
              type="button"
              className="shrink-0 rounded-lg p-2 text-muted-foreground hover:bg-accent hover:text-foreground"
              onClick={() => setMobileOpen(false)}
              aria-label={t("common.close")}
            >
              <XIcon className="size-5" aria-hidden="true" />
            </button>
          </div>
          {/* Nút thu gọn rail: chỉ có ở desktop. Khi thu gọn, nút được **nền đậm
              hơn** (`bg-accent`) — thứ duy nhất đưa sidebar trở lại, mà trên nền
              tối một icon `text-muted-foreground` dễ bị bỏ qua. `justify-center`
              khi thu gọn để giữ cảm giác "cột icon". */}
          <div
            className={`hidden h-14 shrink-0 items-center border-b border-border p-3 md:flex ${collapsed ? "justify-center" : "justify-between"}`}
          >
            {/* Chỉ rail mở rộng mới hiện trạng thái kết nối — thu gọn thì ẩn để
                cột icon giữ đúng một nút, không phá cảm giác "cột icon". */}
            {!collapsed ? <ModelStatusPill /> : null}
            <button
              type="button"
              onClick={toggleCollapsed}
              // Nhãn mô tả **hành động sắp làm**, không phải trạng thái hiện tại.
              aria-label={collapsed ? t("nav.expand") : t("nav.collapse")}
              aria-expanded={!collapsed}
              title={collapsed ? t("nav.expand") : t("nav.collapse")}
              data-slot="sidebar-toggle"
              className={`shrink-0 rounded-lg p-2 text-muted-foreground transition-colors hover:bg-accent hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring/60 ${collapsed ? "bg-accent text-foreground" : ""}`}
            >
              {collapsed ? (
                <PanelLeftOpenIcon className="size-4" aria-hidden="true" />
              ) : (
                <PanelLeftCloseIcon className="size-4" aria-hidden="true" />
              )}
            </button>
          </div>
          {/* `TooltipProvider` bọc riêng `<nav>`: Radix `Tooltip.Root` bắt buộc
              phải có provider tổ tiên. Chỉ rail thu gọn mới dùng tooltip, nhưng
              provider đặt ở đây rẻ hơn và không phụ thuộc vào việc mục nào
              đang thu gọn. */}
          <TooltipProvider>
            <nav
              // `flex flex-col items-center` (khi thu gọn) là thứ **thực sự** canh
              // giữa các mục: `<a>` mặc định là `display:inline`, mà `inline` thì
              // `mx-auto` không có tác dụng — đo `getComputedStyle` ra
              // `display:inline`, `margin: 0px/0px`. `w-full` khi mở rộng để mục
              // trải hết chiều ngang.
              //
              // `gap-1` thay cho `space-y-1` cũ: `gap` là thuộc tính của cha,
              // không dựa vào display của con, nên ổn định ở cả hai trạng thái.
              className={`flex flex-col gap-1 md:flex-1 ${collapsed ? "items-center p-2" : "p-3"}`}
              aria-label={t("nav.main")}
            >
              {NAV_ITEMS.map((item) => (
                <NavItem
                  key={item.to}
                  to={item.to}
                  end={item.end}
                  label={t(item.labelKey)}
                  icon={item.icon}
                  collapsed={collapsed}
                  onNavigate={() => setMobileOpen(false)}
                />
              ))}
            </nav>
            {/* Footer điều hướng: các mục "hệ thống" nằm tách khỏi điều hướng
                chính, dưới cùng của sidebar. Cài đặt ít dùng hơn chat nên không
                chiếm chỗ giữa danh sách; sát đáy thì luôn biết tìm ở đâu.
                Khi thu gọn, `flex justify-center` là thứ canh giữa nút — footer
                là `div` riêng, không thừa hưởng `items-center` của `<nav>`. */}
            <div
              className={`mt-auto border-t border-border ${collapsed ? "flex justify-center p-2" : "p-3"}`}
            >
              <NavItem
                to="/settings"
                label={t("nav.settings")}
                icon={SettingsIcon}
                collapsed={collapsed}
                onNavigate={() => setMobileOpen(false)}
              />
            </div>
          </TooltipProvider>
        </aside>
        {/* Cột giữa: đảo nav phía trên, đảo nội dung phía dưới, cách nhau một
            khe hở — nav không còn là overlay nên nội dung KHÔNG chui dưới nav
            nữa, tin nhắn bị bo góc của đảo nội dung cắt tại mép trên. */}
        <div className="flex min-w-0 flex-1 flex-col gap-2 md:gap-3">
          <TopNav
            onMenuOpen={() => setMobileOpen(true)}
            onHistoryOpen={showSessions || isSettings || isDashboard ? () => setHistoryOpen(true) : undefined}
            rightDrawerLabel={
              isSettings ? t("settings.openInSidebar") : isDashboard ? t("hub.sidebar.open") : undefined
            }
          />
          {/* M31: banner "Cần khởi động lại" kiểu Ubuntu — nằm ngay dưới TopNav
              trên mọi màn, tự biến mất khi không còn gì chờ restart. `shrink-0`
              để nội dung (main) co lại, không phá quy tắc một màn hình. */}
          <RestartBanner />
          <main
            className={`glass dash-anim-main flex min-h-0 min-w-0 flex-1 flex-col rounded-2xl border border-border ${isConversation ? "overflow-hidden" : "overflow-y-auto"}`}
          >
            {/* `Suspense` đặt quanh `Outlet` chứ không quanh cả `ChatLayout` (ở `App.tsx`):
              khi đang tải chunk của màn, chỉ vùng nội dung được thay bằng skeleton —
              sidebar vẫn đứng yên. Bọc ở ngoài sẽ làm cả khung giao diện biến mất rồi
              nhảy lại, nhấp nháy rõ rệt khi bấm chuyển màn trên mạng chậm. */}
            <Suspense fallback={<RouteFallback />}>
              {/* Chuyển màn: nội dung mới trượt nhẹ lên để mắt theo được quãng đường
                điều hướng — còn đổi phiên trong cùng `/sessions/:id` thì không
                (cùng `routeBase`, không remount): khung chat đã có nhịp riêng. */}
              <Enter key={routeBase} kind="rise" className="flex min-h-0 flex-1 flex-col">
                <Outlet />
              </Enter>
            </Suspense>
          </main>
        </div>
        {isSettings ? (
          <SettingsSidebar
            open={historyOpen}
            onClose={() => setHistoryOpen(false)}
            onNavigate={() => setMobileOpen(false)}
          />
        ) : isDashboard ? (
          <DashboardSidebar open={historyOpen} onClose={() => setHistoryOpen(false)} />
        ) : showSessions ? (
          <RightSidebar
            open={historyOpen}
            onClose={() => setHistoryOpen(false)}
            onNavigate={() => setMobileOpen(false)}
            onDeleted={deleted}
            onNewSession={() => void newSession()}
            creating={createSession.isPending}
            actionError={actionError}
            search={search}
            onSearchChange={setSearch}
            archived={archived}
            onArchivedChange={setArchived}
            sessions={sessions}
            groups={groups}
          />
        ) : null}
      </div>
    </div>
  );
}

/**
 * Một mục trong thanh điều hướng.
 *
 * Khi thu gọn (`collapsed`), nhãn chữ **không bị xoá** mà chuyển thành
 * `sr-only`: như vậy trình đọc màn hình vẫn đọc đúng "Trò chuyện" thay vì
 * chỉ còn một biểu tượng vô danh — đây là lý do lớn nhất để có thanh rail.
 * Tooltip chỉ là **gợi ý thị giác** cho con trỏ; nó không thay thế được nhãn.
 */
function NavItem({
  to,
  label,
  icon: Icon,
  end = false,
  collapsed = false,
  onNavigate,
}: {
  to: string;
  label: string;
  icon: LucideIcon;
  end?: boolean;
  collapsed?: boolean;
  onNavigate: () => void;
}) {
  // # Vì sao `className` dạng hàm bị Radix xoá
  //
  // `NavItem` thu gọn được bọc trong `<TooltipTrigger asChild>`. Radix **clone**
  // phần tử con rồi **nối chuỗi** `className` của cả hai: `childProps.className`
  // rồi `triggerProps.className`. `className` dạng hàm của `NavLink` bị
  // `String()` hoá thành **nguồn văn bản dạng hàm**, ghép với chuỗi rỗng của
  // trigger ⇒ class trên DOM là `"({ isActive }) => ..."` chưa từng chạy.
  //
  // Hậu quả đo được: `display: block`, `padding-top: 0px`, chiều cao **16px** —
  // bằng đúng icon, tức `size-9`/`px-3`/`py-2` mất sạch. **Không có lỗi console
  // nào**; mắt cũng dễ nhầm là "cố tình bỏ padding".
  //
  // Cách sửa: class **chỉ nằm ở một chỗ mỗi nhánh**. `NavLink` nhận `className`
  // dạng **chuỗi** khi không có tooltip; khi có tooltip thì `NavLink` không đặt
  // class nào và `TooltipTrigger` giữ nó thay, để Radix nối chuỗi với chuỗi rỗng
  // — không sinh ra lần lặp.
  const isActive = useMatch({ path: to, end }) !== null;

  const itemClass = [
    "flex items-center rounded-lg text-sm transition-colors",
    // `mx-auto` không canh giữa được phần tử `display:inline` mà `<a>` mặc định
    // là; `<nav>` là `flex flex-col items-center` nên mục được cha canh giữa.
    collapsed ? "size-9 justify-center" : "w-full gap-3 px-3 py-2",
    isActive
      ? "bg-accent font-semibold text-foreground"
      : "text-muted-foreground hover:bg-background hover:text-foreground",
  ].join(" ");

  const navLink = (
    <NavLink
      to={to}
      end={end}
      onClick={onNavigate}
      title={collapsed ? label : undefined}
      // Nhánh **có tooltip** để trống: `TooltipTrigger` sẽ đặt `itemClass` thay,
      // tránh class bị Radix nối chồng hai lần.
      className={collapsed ? undefined : itemClass}
    >
      <Icon className="size-4 shrink-0" aria-hidden="true" />
      {collapsed ? <span className="sr-only">{label}</span> : <span className="truncate">{label}</span>}
    </NavLink>
  );

  // Rail 80px không chứa nổi chữ; tooltip là cách duy nhất để con trỏ biết icon
  // này là mục nào. Bọc bằng `TooltipProvider` vì Radix cần một provider.
  if (!collapsed) return navLink;
  return (
    <Tooltip>
      <TooltipTrigger asChild className={itemClass}>
        {navLink}
      </TooltipTrigger>
      <TooltipContent side="right">{label}</TooltipContent>
    </Tooltip>
  );
}
