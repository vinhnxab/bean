import { describe, expect, it, vi } from "vitest";

import type { ServerMsg } from "@/api/bindings";
import { parseServerMessage } from "@/api/ws";
import { useChatStore } from "@/store/chat";

const sync: Extract<ServerMsg, { type: "sync" }> = { type: "sync", running: [], pending_confirms: [] };

describe("chat event state", () => {
  it("xử lý chuỗi Queued → ToolStart → ToolEnd → Final và refetch Final", () => {
    useChatStore.getState().reset();
    const queued = useChatStore
      .getState()
      .applyServerMessage({ type: "queued", session_id: 1, run_id: "run-1", position: 1 });
    const started = useChatStore.getState().applyServerMessage({
      type: "tool_start",
      session_id: 1,
      run_id: "run-1",
      id: "call-1",
      tool: "read_file",
      summary: "read_file",
      args_preview: "path=a.txt",
    });
    const ended = useChatStore.getState().applyServerMessage({
      type: "tool_end",
      session_id: 1,
      run_id: "run-1",
      id: "call-1",
      ok: true,
      output_preview: "ok",
    });
    const final = useChatStore.getState().applyServerMessage({
      type: "final",
      session_id: 1,
      run_id: "run-1",
      message_id: 99,
      text: "xong",
    });

    expect(queued).toBeNull();
    expect(started?.sessionId).toBe(1);
    expect(ended?.sessionId).toBe(1);
    expect(final).toEqual({ sessionId: 1, messageId: 99, runId: "run-1" });
    expect(useChatStore.getState().runsBySession[1]?.status).toBe("idle");
    expect(
      useChatStore.getState().applyServerMessage({
        type: "final",
        session_id: 1,
        run_id: "run-1",
        message_id: 99,
        text: "xong",
      }),
    ).toBeNull();
  });

  it("ghép delta, giữ text khi reconnect và refetch Final", () => {
    useChatStore.getState().reset();
    useChatStore.getState().applyServerMessage({
      type: "text_delta",
      session_id: 1,
      run_id: "run-1",
      text: "",
      index: 0,
      reset: true,
    });
    useChatStore.getState().applyServerMessage({
      type: "text_delta",
      session_id: 1,
      run_id: "run-1",
      text: "Xin",
      index: 1,
      reset: false,
    });
    useChatStore.getState().applySync(
      {
        type: "sync",
        running: [{ session_id: 1, run_id: "run-1", role: null, plan: [] }],
        pending_confirms: [],
      },
      true,
    );
    expect(useChatStore.getState().runsBySession[1]?.streamText).toBe("Xin");

    useChatStore.getState().applyServerMessage({
      type: "text_delta",
      session_id: 1,
      run_id: "run-1",
      text: " chào",
      index: 2,
      reset: false,
    });
    expect(useChatStore.getState().runsBySession[1]?.streamText).toBe("Xin chào");

    useChatStore.getState().applyServerMessage({
      type: "text_delta",
      session_id: 1,
      run_id: "run-0",
      text: "delta cũ",
      index: 0,
      reset: true,
    });
    expect(useChatStore.getState().runsBySession[1]?.streamText).toBe("Xin chào");

    useChatStore.getState().applyServerMessage({
      type: "text_delta",
      session_id: 1,
      run_id: "run-1",
      text: "Lần sau",
      index: 0,
      reset: true,
    });
    expect(useChatStore.getState().runsBySession[1]?.streamText).toBe("Lần sau");

    const final = useChatStore.getState().applyServerMessage({
      type: "final",
      session_id: 1,
      run_id: "run-1",
      message_id: 42,
      text: "xong",
    });
    expect(final).toEqual({ sessionId: 1, messageId: 42, runId: "run-1" });
    expect(useChatStore.getState().runsBySession[1]?.streamText).toBe("");
  });

  it("reasoning_delta tích luỹ riêng, reset xóa, final xóa sạch — không lẫn vào streamText", () => {
    useChatStore.getState().reset();
    useChatStore.getState().applyServerMessage({
      type: "reasoning_delta",
      session_id: 1,
      run_id: "run-1",
      text: "",
      index: 0,
      reset: true,
    });
    useChatStore.getState().applyServerMessage({
      type: "reasoning_delta",
      session_id: 1,
      run_id: "run-1",
      text: "đang nghĩ",
      index: 1,
      reset: false,
    });
    useChatStore.getState().applyServerMessage({
      type: "reasoning_delta",
      session_id: 1,
      run_id: "run-1",
      text: " kỹ hơn",
      index: 2,
      reset: false,
    });
    expect(useChatStore.getState().runsBySession[1]?.reasoningText).toBe("đang nghĩ kỹ hơn");

    // Bước LLM mới: server phát reset — khung thinking phải trống lại.
    useChatStore.getState().applyServerMessage({
      type: "reasoning_delta",
      session_id: 1,
      run_id: "run-1",
      text: "vòng 2",
      index: 0,
      reset: true,
    });
    expect(useChatStore.getState().runsBySession[1]?.reasoningText).toBe("vòng 2");

    // Suy luận không được lẫn vào câu trả lời live.
    expect(useChatStore.getState().runsBySession[1]?.streamText).toBe("");

    useChatStore.getState().applyServerMessage({
      type: "final",
      session_id: 1,
      run_id: "run-1",
      message_id: 7,
      text: "xong",
    });
    expect(useChatStore.getState().runsBySession[1]?.reasoningText).toBe("");
  });

  it("bỏ event trùng theo run_id và chấp nhận Notification không có run_id", () => {
    useChatStore.getState().reset();
    expect(parseServerMessage({ type: "notification", session_id: 1, message_id: 3 })).not.toBeNull();
    expect(parseServerMessage(sync)).not.toBeNull();
    const first = useChatStore
      .getState()
      .applyServerMessage({ type: "text", session_id: 1, run_id: "run-2", text: "x" });
    const second = useChatStore
      .getState()
      .applyServerMessage({ type: "text", session_id: 1, run_id: "run-2", text: "x" });
    expect(first?.runId).toBe("run-2");
    expect(second).toBeNull();
  });

  it("error event (session_id number) đưa run về idle kèm thông báo lỗi", () => {
    useChatStore.getState().reset();
    useChatStore.getState().markSubmitting(7);
    useChatStore.getState().applyServerMessage({
      type: "error",
      session_id: 7,
      run_id: "run-7",
      code: "llm",
      message: "provider trả HTTP 401: User not found.",
    });
    const run = useChatStore.getState().runsBySession[7];
    expect(run?.status).toBe("idle");
    expect(run?.error).toBe("provider trả HTTP 401: User not found.");
    expect(run?.errorCode).toBe("llm");
    expect(run?.runId).toBeNull();
  });

  it("applySync reconcile reset run submitting (runId null) thành interrupted", () => {
    useChatStore.getState().reset();
    useChatStore.getState().markSubmitting(3);
    useChatStore.getState().applySync(sync, true);
    const run = useChatStore.getState().runsBySession[3];
    expect(run?.status).toBe("idle");
    expect(run?.errorCode).toBe("interrupted");
    expect(run?.error).toBeNull();
  });

  it("applySync giữ run submitting khi lần sync đầu (không reconcile)", () => {
    useChatStore.getState().reset();
    useChatStore.getState().markSubmitting(3);
    useChatStore.getState().applySync(sync, false);
    expect(useChatStore.getState().runsBySession[3]?.status).toBe("submitting");
  });

  it("applySync ghi đè interrupted bằng run thật server đang chạy", () => {
    useChatStore.getState().reset();
    useChatStore.getState().markSubmitting(3);
    useChatStore.getState().applySync(
      {
        type: "sync",
        running: [{ session_id: 3, run_id: "run-3", role: null, plan: [] }],
        pending_confirms: [],
      },
      true,
    );
    const run = useChatStore.getState().runsBySession[3];
    expect(run?.status).toBe("running");
    expect(run?.runId).toBe("run-3");
    expect(run?.errorCode).toBeNull();
  });

  it("startedAt: đặt mốc lúc gửi, giữ nguyên qua queued/tool, xoá khi final", () => {
    useChatStore.getState().reset();
    useChatStore.getState().markSubmitting(1);
    const startedAt = useChatStore.getState().runsBySession[1]?.startedAt;
    expect(startedAt).not.toBeNull();

    useChatStore
      .getState()
      .applyServerMessage({ type: "queued", session_id: 1, run_id: "run-1", position: 1 });
    expect(useChatStore.getState().runsBySession[1]?.startedAt).toBe(startedAt);

    useChatStore.getState().applyServerMessage({
      type: "tool_start",
      session_id: 1,
      run_id: "run-1",
      id: "call-1",
      tool: "read_file",
      summary: "read_file",
      args_preview: "",
    });
    expect(useChatStore.getState().runsBySession[1]?.startedAt).toBe(startedAt);

    // Run khởi động không qua gửi tay (scheduler, tab khác) vẫn phải có mốc giờ.
    useChatStore.getState().applyServerMessage({
      type: "tool_start",
      session_id: 2,
      run_id: "run-2",
      id: "call-2",
      tool: "web_fetch",
      summary: "web_fetch",
      args_preview: "",
    });
    expect(useChatStore.getState().runsBySession[2]?.startedAt).not.toBeNull();

    useChatStore
      .getState()
      .applyServerMessage({ type: "final", session_id: 1, run_id: "run-1", message_id: 9, text: "xong" });
    expect(useChatStore.getState().runsBySession[1]?.startedAt).toBeNull();
  });

  it("applySync: giữ mốc giờ của run đang chạy; run khác run_id thì lấy mốc mới", () => {
    vi.useFakeTimers();
    try {
      vi.setSystemTime(new Date("2026-10-21T08:00:00Z"));
      useChatStore.getState().reset();
      useChatStore.getState().markSubmitting(1);
      const startedAt = useChatStore.getState().runsBySession[1]?.startedAt;
      useChatStore.getState().applySync(
        {
          type: "sync",
          running: [{ session_id: 1, run_id: "run-1", role: null, plan: [] }],
          pending_confirms: [],
        },
        true,
      );
      expect(useChatStore.getState().runsBySession[1]?.startedAt).toBe(startedAt);

      vi.advanceTimersByTime(5000);
      useChatStore.getState().applySync(
        {
          type: "sync",
          running: [{ session_id: 1, run_id: "run-9", role: null, plan: [] }],
          pending_confirms: [],
        },
        true,
      );
      expect(useChatStore.getState().runsBySession[1]?.startedAt).toBe(Date.parse("2026-10-21T08:00:05Z"));
    } finally {
      vi.useRealTimers();
    }
  });
});

describe("chat plan state (D25)", () => {
  it("event plan ghi đè toàn bộ danh sách bước và final xoá sạch", () => {
    useChatStore.getState().reset();
    const effect = useChatStore.getState().applyServerMessage({
      type: "plan",
      session_id: 1,
      run_id: "run-1",
      steps: [
        { title: "Đọc bug report", status: "done" },
        { title: "Sửa code", status: "in_progress" },
        { title: "Chạy test", status: "pending" },
      ],
    });
    const run = useChatStore.getState().runsBySession[1];
    expect(effect?.runId).toBe("run-1");
    expect(run?.status).toBe("running");
    expect(run?.plan.map((step) => step.status)).toEqual(["done", "in_progress", "pending"]);

    // Snapshot thứ hai THAY THẾ (không nối): bước cũ bị gỡ.
    useChatStore.getState().applyServerMessage({
      type: "plan",
      session_id: 1,
      run_id: "run-1",
      steps: [{ title: "Sửa code", status: "done" }],
    });
    expect(useChatStore.getState().runsBySession[1]?.plan).toEqual([{ title: "Sửa code", status: "done" }]);

    useChatStore.getState().applyServerMessage({
      type: "final",
      session_id: 1,
      run_id: "run-1",
      message_id: 7,
      text: "xong",
    });
    const idle = useChatStore.getState().runsBySession[1];
    expect(idle?.status).toBe("idle");
    expect(idle?.plan).toEqual([]);
  });

  it("plan trùng nội dung bị dedupe theo event key (WS lag không nhân đôi)", () => {
    useChatStore.getState().reset();
    const message = {
      type: "plan",
      session_id: 2,
      run_id: "run-2",
      steps: [{ title: "Một bước", status: "pending" }],
    } as Extract<ServerMsg, { type: "plan" }>;
    useChatStore.getState().applyServerMessage(message);
    useChatStore.getState().applyServerMessage(message);
    expect(useChatStore.getState().runsBySession[2]?.plan).toHaveLength(1);
  });

  it("notification trả effect refetch, không tạo run, và dedupe khi lặp", () => {
    useChatStore.getState().reset();
    const message = {
      type: "notification",
      session_id: 9,
      message_id: 5,
    } as Extract<ServerMsg, { type: "notification" }>;
    const first = useChatStore.getState().applyServerMessage(message);
    expect(first).toEqual({ sessionId: 9, messageId: 5, runId: null });
    // Tin chủ động không thuộc một run — không được dựng trạng thái run ảo.
    expect(useChatStore.getState().runsBySession[9]).toBeUndefined();
    expect(useChatStore.getState().applyServerMessage(message)).toBeNull();
  });

  it("applySync khôi phục plan từ snapshot khi client nối lại giữa chừng", () => {
    useChatStore.getState().reset();
    useChatStore.getState().applySync(
      {
        type: "sync",
        running: [
          {
            session_id: 4,
            run_id: "run-4",
            role: null,
            plan: [{ title: "Bước còn dang", status: "in_progress" }],
          },
        ],
        pending_confirms: [],
      },
      true,
    );
    const run = useChatStore.getState().runsBySession[4];
    expect(run?.plan).toEqual([{ title: "Bước còn dang", status: "in_progress" }]);
  });
});

describe("confirm log S4", () => {
  const logRow = {
    session_id: 7,
    run_id: "run-7",
    confirm_id: "conf-7",
    tool: "write_file",
    risk: "confirm" as const,
    prompt: "write_file path=ghi-chu.md",
    outcome: "allowed",
    decided_by: "web:admin",
    role: "developer",
    created_at: "2026-11-30T01:00:00+00:00",
    resolved_at: "2026-11-30T01:00:05+00:00",
  };

  it("hydrateConfirms seed confirm đã chốt từ REST history", () => {
    useChatStore.getState().reset();
    useChatStore.getState().hydrateConfirms(7, [logRow]);
    const state = useChatStore.getState().confirmsById["conf-7"];
    expect(state).toBeDefined();
    expect(state.resolution).toBe("allowed");
    expect(state.session_id).toBe(7);
    expect(state.prompt).toBe(logRow.prompt);
    expect(state.receivedAt).toBe(Date.parse(logRow.resolved_at));
    expect(state.timeout_seconds).toBe(0);
    expect(state.allow_session_option).toBe(false);
    expect(state.allow_project_option).toBe(false);

    // Seed lặp lại (history refetch) không đổi trạng thái đã chốt.
    useChatStore.getState().hydrateConfirms(7, [logRow]);
    expect(useChatStore.getState().confirmsById["conf-7"].resolution).toBe("allowed");
  });

  it("hydrateConfirms bỏ qua confirm của session khác và không ghi đè confirm live", () => {
    useChatStore.getState().reset();
    useChatStore.getState().applyServerMessage({
      type: "confirm_request",
      session_id: 8,
      run_id: "run-8",
      confirm_id: "conf-8",
      prompt: "run_shell command=ls",
      risk: "safe",
      allow_session_option: true,
      allow_project_option: true,
      timeout_seconds: 60,
      role: null,
    });
    useChatStore.getState().hydrateConfirms(8, [
      { ...logRow, session_id: 8, confirm_id: "conf-8", prompt: "nội dung cũ từ REST" },
      { ...logRow, confirm_id: "conf-khác" },
    ]);
    const live = useChatStore.getState().confirmsById["conf-8"];
    expect(live.resolution).toBe("pending");
    expect(live.prompt).toBe("run_shell command=ls");
    expect(useChatStore.getState().confirmsById["conf-khác"]).toBeUndefined();
  });

  it("applySync reconcile xoá cả confirm submitting không còn trên server", () => {
    useChatStore.getState().reset();
    useChatStore.getState().applyServerMessage({
      type: "confirm_request",
      session_id: 1,
      run_id: "run-1",
      confirm_id: "conf-1",
      prompt: "run_shell command=ls",
      risk: "safe",
      allow_session_option: false,
      allow_project_option: false,
      timeout_seconds: 60,
      role: null,
    });
    useChatStore.getState().setConfirmSubmitting("conf-1", true);
    expect(useChatStore.getState().confirmsById["conf-1"].resolution).toBe("submitting");
    // Server không còn confirm này (đã giải quyết ở tab khác): không được kẹt "Đang gửi...".
    useChatStore.getState().applySync({ type: "sync", running: [], pending_confirms: [] }, true);
    expect(useChatStore.getState().confirmsById["conf-1"]).toBeUndefined();
  });
});
