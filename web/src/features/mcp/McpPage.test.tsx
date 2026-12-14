import { screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { HttpResponse, http } from "msw";
import { describe, expect, it } from "vitest";

import { McpPage } from "@/features/mcp/McpPage";
import { renderManagement } from "@/test/management";
import { MCP_FIXTURE, testServer } from "@/test/server";

describe("McpPage", () => {
  it("hiển thị số tool đã discovery, trạng thái, mức tin cậy; lệnh nằm trong dấu hỏi", async () => {
    const user = userEvent.setup();
    testServer.use(http.get("/api/mcp", () => HttpResponse.json(MCP_FIXTURE)));
    renderManagement(<McpPage />);

    expect(await screen.findByText("siem")).toBeInTheDocument();
    expect(screen.getByText("weather")).toBeInTheDocument();
    // Lệnh khởi động KHÔNG còn nằm trên card — chỉ hiện khi mở dấu hỏi.
    expect(screen.queryByText(/siem-mcp/)).not.toBeInTheDocument();

    expect(screen.getByText("Connected")).toBeInTheDocument();
    expect(screen.getByText("Not connected")).toBeInTheDocument();
    expect(screen.getByText("4 tools")).toBeInTheDocument();
    expect(screen.getByText("0 tools")).toBeInTheDocument();

    // trust=false → mỗi lời gọi phải xác nhận; trust=true → chạy thẳng (Safe).
    expect(screen.getByText("Every call needs confirmation")).toBeInTheDocument();
    expect(screen.getByText("Tools run directly (Safe)")).toBeInTheDocument();
    expect(screen.getByText("300 seconds")).toBeInTheDocument();
    expect(screen.getByText("Default 60 seconds")).toBeInTheDocument();
    expect(screen.getByText("infra-read")).toBeInTheDocument();

    // Mở dấu hỏi của card siem: nguyên văn lệnh + ý nghĩa trạng thái.
    // Mở dấu hỏi của card siem: nguyên văn lệnh khởi động.
    await user.click(screen.getByRole("button", { name: "Launch command for siem" }));
    expect(await screen.findByText(/docker run --rm siem-mcp/)).toBeInTheDocument();
  });

  it("câu giải thích liveness không còn hiển thị ở bất kỳ đâu", async () => {
    testServer.use(http.get("/api/mcp", () => HttpResponse.json(MCP_FIXTURE)));
    renderManagement(<McpPage />);
    await screen.findByText("siem");
    expect(screen.queryByText(/not a liveness check/)).not.toBeInTheDocument();
  });

  it("không có server nào thì hướng dẫn cách khai báo", async () => {
    renderManagement(<McpPage />);
    expect(await screen.findByText("No MCP servers")).toBeInTheDocument();
    expect(screen.getByText(/bean\.toml/)).toBeInTheDocument();
    expect(screen.queryByText(/Connected/)).not.toBeInTheDocument();
  });

  it("lỗi API hiển thị dạng alert, không im lặng", async () => {
    testServer.use(http.get("/api/mcp", () => HttpResponse.json({ code: "boom" }, { status: 500 })));
    renderManagement(<McpPage />);
    expect(await screen.findByRole("alert")).toBeInTheDocument();
  });
});
