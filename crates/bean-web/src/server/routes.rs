//! Dung axum router: `/api` duoc bao ve, UI co fallback rieng (muc 11.3).
//!
//! # Bat bien khong duoc pham
//!
//! `/api/*` khong ton tai phai tra **404 JSON**, KHONG roo vao SPA fallback (muc
//! 22.17). Neu sai, giao dien hien thi HTML thay vi loi JSON va loi do rat kho chan.
//! Test `web_server.rs` kiem tra dung thu nay.

use axum::Router as AxumRouter;
use axum::extract::DefaultBodyLimit;
use axum::middleware;
use axum::routing::{any, delete, get, patch, post, put};
use tower::Layer;
use tower_http::services::{ServeDir, ServeFile};

use super::guard::security_headers;
use super::rest_agent_mode::{get_mode, set_mode};
use super::rest_audit_tools::{
    list_audit, list_mcp_servers, list_project_allows, list_tools, revoke_project_allow,
    set_tool_enabled,
};
use super::rest_auth_status::{auth_me, change_password, list_agents, login, logout, status};
use super::rest_bw::{
    add_work_note, create_work_project, create_work_task, delete_work_task, list_work_notes,
    list_work_projects, list_work_tasks, update_work_project, update_work_task,
};
use super::rest_config::{
    create_llm_provider_profile, delete_llm_provider_profile, get_llm_config, update_llm_model,
    update_llm_provider, update_llm_provider_profile,
};
use super::rest_crm::{crm_contact_archive, crm_contacts_list, crm_followups, crm_touches_list};
use super::rest_finance::{
    finance_aging, finance_entries_list, finance_entry_approve, finance_entry_draft,
    finance_entry_reject, finance_invoice_create, finance_invoice_set_status,
    finance_invoices_list, finance_report,
};
use super::rest_finance_catalog::{
    finance_account_set_active, finance_account_upsert, finance_accounts_list, finance_budget_put,
    finance_fx_get, finance_fx_put, finance_period_close, finance_periods_list,
};
use super::rest_hardware::{hardware_alerts, hardware_history, hardware_snapshot};
use super::rest_host_mode::{host_mode_status, host_mode_update};
use super::rest_lan_access::{lan_access_status, lan_access_update};
use super::rest_legal::{
    legal_check_invoices, legal_deadlines, legal_document_approve, legal_document_create,
    legal_document_status, legal_documents_list,
};
use super::rest_live::{live_offer, live_rtmp_settings, live_rtmp_url_put};
use super::rest_memories::{delete_memory, get_memory_file, list_memories, put_memory_file};
use super::rest_push::{push_key, push_status, push_subscribe, push_test, push_unsubscribe};
use super::rest_restart::system_restart;
use super::rest_roles::{roles_assignments, roles_create, roles_delete, roles_list, roles_update};
use super::rest_sessions::{
    create_session, delete_session, get_message, list_messages, list_sessions, session_context,
    update_session,
};
use super::rest_settings::{
    secret_delete, secret_put, secrets_list, settings_list, settings_patch, settings_test,
};
use super::rest_skills::{
    approve_skill_draft, get_skill, list_skill_drafts, list_skills, reject_skill_draft,
};
use super::rest_social::{
    social_account_create, social_account_delete, social_account_patch, social_accounts_list,
};
use super::rest_social_oauth::{
    oauth_callback_page, social_oauth_complete, social_oauth_refresh, social_oauth_start,
};
use super::rest_social_post::{
    social_post_approve, social_post_create, social_post_delete, social_post_update,
    social_posts_list,
};
use super::rest_streamer::{streamer_cameras, streamer_offer};
use super::rest_tasks::{create_task, delete_task, list_tasks, update_task};
use super::rest_update::update_check;
use super::rest_usage_system::{system_info, usage_history};
use super::rest_voice::{voice_status, voice_synthesize, voice_transcribe, voice_update};
use super::rest_workspace::{get_workspace_file, list_workspace_files, put_workspace_file};
use super::ui_assets::{StaticRoot, api_not_found, cache_control_layer, ui_handler};
use super::ws::ws_handler;
use super::{MAX_BODY_BYTES, VOICE_TRANSCRIBE_BODY_BYTES, WebState, request_guard};
/// Dựng toàn bộ axum router; route `/api` được bảo vệ, UI có fallback riêng.
pub fn build_router(state: WebState) -> AxumRouter {
    let api = AxumRouter::new()
        .route("/auth/login", post(login))
        .route("/auth/logout", post(logout))
        .route("/auth/me", get(auth_me))
        .route("/auth/change-password", post(change_password))
        .route("/status", get(status))
        .route("/system", get(system_info))
        // M31: nút "Khởi động lại ngay" — tắt êm rồi exec lại binary. Admin-only
        // (kiem tra trong handler), guard Origin/CSRF tầng /api áp sẵn.
        .route("/system/restart", post(system_restart))
        .route("/config/llm", get(get_llm_config))
        .route("/config/llm/model", put(update_llm_model))
        .route("/config/llm/provider", put(update_llm_provider))
        .route("/config/llm/providers", post(create_llm_provider_profile))
        .route(
            "/config/llm/providers/{name}",
            put(update_llm_provider_profile).delete(delete_llm_provider_profile),
        )
        .route("/tools", get(list_tools))
        .route("/tools/{name}/enabled", put(set_tool_enabled))
        // D32: allowlist "Luôn cho phép (project)" — xem danh sách, thu hồi (admin).
        .route("/project-allows", get(list_project_allows))
        .route("/project-allows/{tool}", delete(revoke_project_allow))
        .route("/settings", get(settings_list).patch(settings_patch))
        .route("/settings/agent-mode", get(get_mode).put(set_mode))
        .route(
            "/settings/lan-access",
            get(lan_access_status).post(lan_access_update),
        )
        .route(
            "/settings/host-mode",
            get(host_mode_status).post(host_mode_update),
        )
        // M38: CRUD role RBAC — GET mọi user đăng nhập; POST/PUT/DELETE admin +
        // step-up mật khẩu, ghi `bean.toml` + validate fail-closed, cần restart.
        .route("/settings/roles", get(roles_list).post(roles_create))
        .route("/settings/roles/assignments", post(roles_assignments))
        .route(
            "/settings/roles/{name}",
            put(roles_update).delete(roles_delete),
        )
        .route("/settings/test/{target}", post(settings_test))
        .route("/secrets", get(secrets_list))
        .route("/secrets/{name}", put(secret_put).delete(secret_delete))
        .route("/mcp", get(list_mcp_servers))
        // Web Push (VAPID): trạng thái/đăng ký/gỡ/gửi thử — guard Origin/CSRF áp
        // sẵn ở tầng `/api`; subscribe/test cần admin (rest_push.rs).
        .route("/push", get(push_status))
        .route("/push/key", get(push_key))
        .route("/push/subscribe", post(push_subscribe))
        .route("/push/unsubscribe", post(push_unsubscribe))
        .route("/push/test", post(push_test))
        // D33.8: proxy signaling cho trang Camera — SDP offer đi qua Bean để cookie
        // phiên là hàng rào duy nhất trước relay không-auth; media vẫn P2P qua LAN.
        .route("/streamer/offer", post(streamer_offer))
        // Đa camera: danh sách id/name phía relay để UI chọn trước khi offer.
        .route("/streamer/cameras", get(streamer_cameras))
        // M39: phần cứng chỉ đọc — snapshot, lịch sử một metric, sự kiện cảnh báo.
        // RBAC tag `hardware-read`; module tắt ⇒ 404 JSON (rest_hardware.rs).
        .route("/hardware", get(hardware_snapshot))
        .route("/hardware/history", get(hardware_history))
        .route("/hardware/alerts", get(hardware_alerts))
        // M36: proxy signaling cho trang Livestream — SDP offer forward tới
        // bean-streamer (`http://{live.http}/api/live/offer`), cookie phiên Bean
        // là hàng rào duy nhất.
        .route("/live/offer", post(live_offer))
        // M36.1: nhập URL RTMPS ngay trên trang Livestream — ghi env của
        // bean-streamer (admin + step-up, atomic 0600) rồi `streamerctl restart`;
        // người dùng không phải sửa env file bằng tay (D34.8 vẫn giữ: giá trị
        // URL không bao giờ log/trả lại).
        .route("/live/settings", get(live_rtmp_settings))
        .route("/live/rtmp-url", put(live_rtmp_url_put))
        // M37: sổ tài khoản mạng xã hội (marketing) — liệt kê cho mọi phiên đăng
        // nhập; tạo/sửa/xoá admin + step-up mật khẩu. Token nằm ở secrets.env,
        // API không bao giờ trả lại giá trị (rest_social.rs).
        .route(
            "/social/accounts",
            get(social_accounts_list).post(social_account_create),
        )
        .route(
            "/social/accounts/{id}",
            patch(social_account_patch).delete(social_account_delete),
        )
        // (M52/D52.1) creator-info TikTok — dữ liệu chỉ đọc để dựng form đăng
        // đúng UX TikTok yêu cầu; admin, không step-up (giống oauth/start).
        .route(
            "/social/accounts/{id}/tiktok-creator-info",
            get(crate::server::rest_social::social_tiktok_creator_info),
        )
        // M37.5: kết nối OAuth 2.0 cho tài khoản MXH — start sinh URL ủy quyền
        // (admin), complete dán callback đổi token (admin + step-up, ghi secret);
        // refresh làm mới token từ refresh token đã lưu (cùng bước step-up).
        .route("/social/oauth/start", post(social_oauth_start))
        .route("/social/oauth/complete", post(social_oauth_complete))
        .route("/social/oauth/refresh", post(social_oauth_refresh))
        // M37 Phase 3: hàng đợi bài đăng mạng xã hội.
        .route(
            "/social/posts",
            get(social_posts_list).post(social_post_create),
        )
        // M24/M48: nháp marketing do agent lưu trong workspace (`drafts/*.md`) —
        // chỉ đọc; đưa vào hàng đợi vẫn là hành động của người dùng qua POST
        // /social/posts (admin + step-up).
        .route(
            "/social/drafts",
            get(crate::server::rest_social_drafts::list_social_drafts),
        )
        .route(
            "/social/drafts/{name}",
            get(crate::server::rest_social_drafts::get_social_draft),
        )
        .route("/social/posts/{id}/approve", post(social_post_approve))
        .route(
            "/social/posts/{id}",
            patch(social_post_update).delete(social_post_delete),
        )
        // M41: sổ kế toán ghi sổ kép (D38) — draft do agent/UI tạo; **đăng sổ**
        // (approve) và chốt kỳ là hành động của người dùng, admin + step-up mật
        // khẩu; agent không có tool nào tạo trạng thái `posted` (D38.3).
        .route(
            "/finance/accounts",
            get(finance_accounts_list).put(finance_account_upsert),
        )
        .route(
            "/finance/accounts/{code}/active",
            put(finance_account_set_active),
        )
        .route(
            "/finance/entries",
            get(finance_entries_list).post(finance_entry_draft),
        )
        .route("/finance/entries/{id}/approve", post(finance_entry_approve))
        .route("/finance/entries/{id}/reject", post(finance_entry_reject))
        .route(
            "/finance/invoices",
            get(finance_invoices_list).post(finance_invoice_create),
        )
        .route("/finance/invoices/{id}", patch(finance_invoice_set_status))
        .route("/finance/reports/{kind}", get(finance_report))
        .route("/finance/aging", get(finance_aging))
        .route("/finance/budgets", put(finance_budget_put))
        .route("/finance/fx", get(finance_fx_get).put(finance_fx_put))
        .route("/finance/periods", get(finance_periods_list))
        .route(
            "/finance/periods/{period}/close",
            post(finance_period_close),
        )
        // M42 — pháp lý: hồ sơ (duyệt admin + step-up, D39.3), hạn kê khai,
        // kiểm chứng từ — chỉ đọc/draft, không tool agent nào approve (D39.5).
        .route(
            "/legal/documents",
            get(legal_documents_list).post(legal_document_create),
        )
        .route(
            "/legal/documents/{id}/approve",
            post(legal_document_approve),
        )
        .route("/legal/documents/{id}", patch(legal_document_status))
        .route("/legal/deadlines", get(legal_deadlines))
        .route("/legal/check/invoices", get(legal_check_invoices))
        // M43 — CRM giai đoạn 1: danh bạ (q bắt buộc, D40), lần tiếp xúc,
        // follow-up đến hạn; archive admin + step-up, không có đường xoá (D40).
        .route("/crm/contacts", get(crm_contacts_list))
        .route("/crm/contacts/{id}/touches", get(crm_touches_list))
        .route("/crm/contacts/{id}/archive", post(crm_contact_archive))
        .route("/crm/followups", get(crm_followups))
        .route("/usage", get(usage_history))
        .route("/voice", get(voice_status).patch(voice_update))
        // WAV 16 kHz nặng ~32 KB/giây (base64 ~43 KB/s) — nới riêng trần body cho
        // route này, các route khác vẫn giữ trần chung `MAX_BODY_BYTES`.
        .route(
            "/voice/transcribe",
            post(voice_transcribe).layer(DefaultBodyLimit::max(VOICE_TRANSCRIBE_BODY_BYTES)),
        )
        .route("/voice/synthesize", post(voice_synthesize))
        .route("/agents", get(list_agents))
        .route("/sessions", get(list_sessions).post(create_session))
        .route(
            "/sessions/{id}",
            patch(update_session).delete(delete_session),
        )
        .route("/sessions/{id}/messages", get(list_messages))
        // Chỉ báo "còn bao nhiêu context" trên UI (ước lượng chars/4, KHÔNG chạy LLM).
        .route("/sessions/{id}/context", get(session_context))
        .route("/messages/{id}", get(get_message))
        .route(
            "/memory/files/{name}",
            get(get_memory_file).put(put_memory_file),
        )
        // Workspace editor: file tree + đọc/ghi file — path jail ở tầng handler
        // (rest_workspace.rs), ghi còn qua audit `workspace.write`.
        .route("/workspace/files", get(list_workspace_files))
        .route(
            "/workspace/file",
            get(get_workspace_file).put(put_workspace_file),
        )
        .route("/memories", get(list_memories))
        .route("/memories/{id}", delete(delete_memory))
        .route("/skills", get(list_skills))
        .route("/skills/drafts", get(list_skill_drafts))
        .route("/skills/drafts/{id}/approve", post(approve_skill_draft))
        .route("/skills/drafts/{id}/reject", post(reject_skill_draft))
        .route("/skills/{name}", get(get_skill))
        .route("/tasks", get(list_tasks).post(create_task))
        .route("/tasks/{id}", patch(update_task).delete(delete_task))
        // Bean World (bảng công việc dùng chung người thật + agent): task notes
        // phải khai trước `/work/tasks/{id}` để không nuốt path `{id}/notes`.
        .route(
            "/work/projects",
            get(list_work_projects).post(create_work_project),
        )
        .route("/work/projects/{id}", patch(update_work_project))
        .route(
            "/work/tasks/{id}/notes",
            get(list_work_notes).post(add_work_note),
        )
        .route("/work/tasks", get(list_work_tasks).post(create_work_task))
        .route(
            "/work/tasks/{id}",
            patch(update_work_task).delete(delete_work_task),
        )
        .route("/audit", get(list_audit))
        // M30 (D23.6): kiểm tra bản mới — chỉ hỏi GitHub, không tải/cài; check
        // tay khi người dùng bấm nút, không tự gọi định kỳ.
        .route("/update/check", get(update_check))
        .route("/ws", any(ws_handler))
        .fallback(api_not_found)
        .method_not_allowed_fallback(api_not_found)
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES));

    // `[web].ui_dir` thắng bản nhúng: người dùng chủ ý trỏ UI sang thư mục riêng
    // để nâng cấp giao diện không cần build lại binary (mục 11.3).
    // M49.1: trang đích callback OAuth — nền tảng (TikTok, YouTube…) redirect
    // trình duyệt về đây sau khi ủy quyền; ngoài `/api` nên không cần cookie,
    // chỉ hiển thị URL cần dán, không tự đổi token (step-up vẫn ở complete).
    let router = AxumRouter::new()
        .route("/callback", get(oauth_callback_page))
        .nest("/api", api);
    let router =
        match StaticRoot::from_config(&state.config) {
            StaticRoot::Dir(dir) => {
                if !dir.is_dir() {
                    tracing::warn!(
                        dir = %dir.display(),
                        "Missing web.ui_dir, disk UI requests will return 404 until created"
                    );
                }
                router
                    .nest_service(
                        // Tên asset không còn hash (vite.config.ts): `immutable` một
                        // năm sẽ giữ bản cũ trong trình duyệt mãi dù `pnpm build` đã
                        // chạy. `no-cache` + ETag của ServeDir = luôn tươi, 304 rẻ.
                        "/assets",
                        cache_control_layer("no-cache").layer(ServeDir::new(dir.join("assets"))),
                    )
                    .fallback_service(cache_control_layer("no-cache").layer(
                        ServeDir::new(&dir).fallback(ServeFile::new(dir.join("index.html"))),
                    ))
            }
            StaticRoot::Embedded | StaticRoot::None => router.fallback(ui_handler),
        };

    router
        .layer(middleware::from_fn_with_state(state.clone(), request_guard))
        .layer(middleware::from_fn(security_headers))
        .with_state(state)
}
