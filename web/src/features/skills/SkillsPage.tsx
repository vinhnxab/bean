import { useNavigate, useParams } from "react-router";

import { HelpHint } from "@/components/HelpHint";
import { EmptyState, ErrorState, LoadingState, PageShell, Panel } from "@/components/ui/Page";
import {
  useApproveSkillDraft,
  useRejectSkillDraft,
  useSkill,
  useSkillDrafts,
  useSkills,
} from "@/features/skills/queries";
import { useI18n } from "@/i18n";

/**
 * Màn **Skills** — hai ngăn bo góc: danh sách bên trái, nội dung + nháp bên phải.
 *
 * # Bó chiều cao, cuộn bên trong (quy tắc 12.1)
 *
 * Mỗi `Panel` tự `max-h-[calc(100svh_-_16rem)] flex-col` (khớp padding + header của
 * `PageShell`), nội dung dài nằm trong `div.min-h-0.flex-1.overflow-y-auto` để
 * cuộn **độc lập bên trong khung** thay vì làm cả trang phình. Cùng mẫu với
 * `FilesPage` / `MemoryList`.
 */
export function SkillsPage() {
  const { t } = useI18n();
  const { name } = useParams();
  const skills = useSkills();
  const navigate = useNavigate();

  return (
    <PageShell title={t("skills.title")} description={t("skills.description")}>
      <div className="grid gap-6 lg:grid-cols-[minmax(16rem,0.7fr)_minmax(0,1.3fr)]">
        {/* Danh sách skill — cuộn bên trong nếu dài hơn màn hình. */}
        <Panel className="flex max-h-[calc(100svh_-_16rem)] flex-col">
          <h2 className="mb-3 shrink-0 font-semibold">{t("skills.listTitle")}</h2>
          {skills.isPending ? <LoadingState label={t("common.loading")} /> : null}
          {skills.isError ? <ErrorState onRetry={() => void skills.refetch()} /> : null}
          {skills.data?.skills.length === 0 ? (
            <EmptyState title={t("skills.empty")} description={t("skills.emptyDescription")} />
          ) : null}
          <div className="min-h-0 flex-1 overflow-y-auto px-2 pb-2">
            <ul className="space-y-1">
              {skills.data?.skills.map((skill) => (
                // Dấu hỏi là SIBLING của nút, không lồng vào: nút con trong nút là
                // HTML không hợp lệ và bấm dấu hỏi sẽ vừa mở popover vừa đổi skill.
                <li
                  key={skill.name}
                  className={`flex items-center gap-1.5 rounded-lg px-3 py-2 transition ${name === skill.name ? "brand-wash" : "hover:bg-accent"}`}
                >
                  <button
                    type="button"
                    onClick={() => navigate(`/skills/${encodeURIComponent(skill.name)}`)}
                    className={`min-w-0 flex-1 truncate text-left font-mono text-sm ${name === skill.name ? "font-semibold text-brand" : ""}`}
                  >
                    {skill.name}
                  </button>
                  {skill.description ? (
                    <HelpHint
                      title={skill.name}
                      text={skill.description}
                      testId={`help-hint-skill-${skill.name}`}
                    />
                  ) : null}
                </li>
              ))}
            </ul>
          </div>
        </Panel>

        {/* Nội dung skill (phải) và skill nháp — mỗi panel tự bó chiều cao trong
            cột (flex min-h-0) và cuộn BÊN TRONG khung của mình (quy tắc 12.1):
            không có scrollbar cấp cột, mỗi panel một thanh riêng. Chưa chọn skill
            thì ẩn khung xem (không placeholder chiếm chỗ), cột chỉ còn nháp khi
            có nháp — panel rỗng tự ẩn (cùng quy ước với trang Marketing). */}
        <div className="flex min-h-0 flex-col gap-6 max-h-[calc(100svh_-_16rem)]">
          {name ? <SkillDetail name={name} /> : null}
          <SkillDrafts />
        </div>
      </div>
    </PageShell>
  );
}

function SkillDrafts() {
  const { t } = useI18n();
  const drafts = useSkillDrafts();
  const approve = useApproveSkillDraft();
  const reject = useRejectSkillDraft();
  const busy = approve.isPending || reject.isPending;
  const mutationError = approve.error ?? reject.error;

  // Đang tải hoặc không có nháp nào → ẩn hẳn panel, không để placeholder chiếm
  // chỗ; giữ nguyên trạng thái lỗi (retry) vì đó là điều cần hành động.
  if (drafts.isPending || drafts.data?.drafts.length === 0) {
    return null;
  }

  return (
    <Panel className="flex min-h-0 shrink flex-col border-dashed">
      <h2 className="shrink-0 font-semibold">{t("skills.draftsTitle")}</h2>
      {drafts.isError ? <ErrorState onRetry={() => void drafts.refetch()} /> : null}
      {mutationError ? (
        <p role="alert" className="mt-3 shrink-0 text-sm text-destructive">
          {t("skills.draftActionError")}
        </p>
      ) : null}
      {drafts.data?.drafts.length ? (
        <div
          role="status"
          className="mt-3 shrink-0 rounded-lg border border-need bg-need/10 p-3 text-sm text-need"
        >
          {t("skills.draftsNewNotification")}
        </div>
      ) : null}
      {/* Danh sách nháp dài ⇒ cuộn bên trong panel, panel không phình. */}
      <div className="mt-4 min-h-0 flex-1 space-y-5 overflow-y-auto pr-1">
        {drafts.data?.drafts.map((draft) => (
          <article key={draft.id} className="rounded-lg border border-border p-4">
            <div className="flex flex-wrap items-start justify-between gap-2">
              <div>
                <h3 className="font-mono font-semibold">{draft.name}</h3>
                <p className="mt-1 text-xs uppercase tracking-wide text-muted-foreground">
                  {draft.kind === "update" ? t("skills.draftUpdate") : t("skills.draftNew")}
                </p>
              </div>
              <time className="text-xs text-muted-foreground" dateTime={draft.created_at}>
                {new Date(draft.created_at).toLocaleString()}
              </time>
            </div>
            <p className="mt-3 text-sm">{draft.description}</p>
            <p className="mt-2 text-xs text-muted-foreground">{draft.reason}</p>
            <pre className="mt-3 max-h-96 overflow-auto whitespace-pre-wrap break-words rounded-lg bg-card p-4 font-mono text-xs leading-5 text-foreground">
              {draft.content}
            </pre>
            {!busy ? (
              <div className="mt-3 flex flex-wrap gap-2">
                <button
                  type="button"
                  onClick={() => approve.mutate(draft.id)}
                  className="rounded-lg bg-brand px-3 py-2 text-sm font-semibold text-primary-foreground"
                >
                  {t("skills.draftApprove")}
                </button>
                <button
                  type="button"
                  onClick={() => reject.mutate(draft.id)}
                  className="rounded-lg border border-border px-3 py-2 text-sm font-semibold"
                >
                  {t("skills.draftReject")}
                </button>
              </div>
            ) : null}
          </article>
        ))}
      </div>
    </Panel>
  );
}

function SkillDetail({ name }: { name: string }) {
  const { t } = useI18n();
  const skill = useSkill(name);
  // flex-1: chiếm phần chiều cao còn lại của cột (min-h-0 cho phép co) — nội dung
  // skill dài cuộn trong div bên dưới, panel không đẩy cột phình.
  return (
    <Panel className="flex min-h-0 flex-1 flex-col">
      {skill.isPending ? <LoadingState label={t("common.loading")} /> : null}
      {skill.isError ? <ErrorState onRetry={() => void skill.refetch()} /> : null}
      {skill.data ? (
        <div className="min-h-0 flex-1 overflow-y-auto">
          <div className="mb-4">
            <div className="flex items-center gap-1.5">
              <h2 className="font-mono text-lg font-bold">{skill.data.name}</h2>
              <HelpHint
                title={skill.data.name}
                text={skill.data.description}
                testId="help-hint-skill-detail"
              />
            </div>
            <p className="mt-2 break-all text-xs text-muted-foreground">{skill.data.directory}</p>
          </div>
          <h3 className="mb-2 text-sm font-semibold">{t("skills.content")}</h3>
          <pre className="whitespace-pre-wrap break-words rounded-lg bg-card p-4 font-mono text-xs leading-5 text-foreground">
            {skill.data.content}
          </pre>
        </div>
      ) : null}
    </Panel>
  );
}
