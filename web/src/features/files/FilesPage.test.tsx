import { EditorView } from "@codemirror/view";
import { act, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { HttpResponse, http } from "msw";
import { describe, expect, it } from "vitest";

import { FilesPage } from "@/features/files/FilesPage";
import { renderManagement } from "@/test/management";
import { testServer } from "@/test/server";

const FILES_FIXTURE = ["README.md", "notes/todo.md", "src/main.rs"];

/** Fixture chuẩn: danh sách file + nội dung `src/main.rs`. */
function stubWorkspace() {
  testServer.use(
    http.get("/api/workspace/files", () => HttpResponse.json({ files: FILES_FIXTURE, truncated: false })),
    http.get("/api/workspace/file", ({ request }) => {
      const path = new URL(request.url).searchParams.get("path");
      if (path === "src/main.rs") {
        return HttpResponse.json({ path, content: "fn main() {}\n", truncated: false, size: 13 });
      }
      return HttpResponse.json({ code: "file_not_found", message: "không tìm thấy" }, { status: 404 });
    }),
  );
}

/** Lấy `EditorView` từ DOM — jsdom không gõ được vào contenteditable của CM6. */
function currentView(): EditorView {
  const host = screen.getByTestId("code-editor");
  const dom = host.querySelector(".cm-editor");
  expect(dom).not.toBeNull();
  const view = EditorView.findFromDOM(dom as HTMLElement);
  expect(view).not.toBeNull();
  return view as EditorView;
}

describe("FilesPage", () => {
  it("workspace trống hiện trạng thái rỗng", async () => {
    renderManagement(<FilesPage />);
    expect(await screen.findByText("Workspace is empty")).toBeInTheDocument();
  });

  it("hiển thị cây file và mở được nội dung", async () => {
    stubWorkspace();
    renderManagement(<FilesPage />);
    // Cây mặc định mở hết: file gốc và file trong thư mục đều thấy ngay.
    expect(await screen.findByRole("button", { name: /README\.md/ })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /main\.rs/ })).toBeInTheDocument();

    const user = userEvent.setup();
    await user.click(screen.getByRole("button", { name: /main\.rs/ }));
    await waitFor(() => {
      const content = screen.getByTestId("code-editor").querySelector(".cm-content");
      expect(content).toHaveTextContent("fn main() {}");
    });
  });

  it("chưa sửa thì ẩn nút Lưu, sửa qua view thì hiện và PUT đúng body", async () => {
    stubWorkspace();
    let putBody: { path?: string; content?: string } | null = null;
    testServer.use(
      http.put("/api/workspace/file", async ({ request }) => {
        putBody = (await request.json()) as { path?: string; content?: string };
        return HttpResponse.json({ path: "src/main.rs", size: 20 });
      }),
    );
    const user = userEvent.setup();
    renderManagement(<FilesPage />);
    await user.click(await screen.findByRole("button", { name: /main\.rs/ }));
    await waitFor(() => {
      const content = screen.getByTestId("code-editor").querySelector(".cm-content");
      expect(content).toHaveTextContent("fn main() {}");
    });

    // Chưa sửa → nút Lưu ẩn (ẩn thay vì disable).
    expect(screen.queryByRole("button", { name: "Save" })).not.toBeInTheDocument();

    // Dispatch qua handle view (đường duy nhất jsdom hỗ trợ cho CM6).
    const view = currentView();
    act(() => {
      view.dispatch({
        changes: { from: 0, to: view.state.doc.length, insert: 'fn main() { println!("hi"); }\n' },
      });
    });
    const save = await screen.findByRole("button", { name: "Save" });
    expect(save).toBeEnabled();

    await user.click(save);
    await waitFor(() => {
      expect(putBody).toEqual({ path: "src/main.rs", content: 'fn main() { println!("hi"); }\n' });
    });
    // Sau khi lưu xong, dirty reset → nút Lưu ẩn lại.
    await waitFor(() => expect(screen.queryByRole("button", { name: "Save" })).not.toBeInTheDocument());
  });

  it("file nhị phân (422) hiện lỗi riêng, không mở editor", async () => {
    stubWorkspace();
    testServer.use(
      http.get("/api/workspace/file", () =>
        HttpResponse.json({ code: "binary_file", message: "không phải text" }, { status: 422 }),
      ),
    );
    const user = userEvent.setup();
    renderManagement(<FilesPage />);
    await user.click(await screen.findByRole("button", { name: /main\.rs/ }));
    expect(await screen.findByRole("alert")).toHaveTextContent("File is not UTF-8 text");
  });

  it("danh sách bị cắt hiện cảnh báo", async () => {
    testServer.use(
      http.get("/api/workspace/files", () => HttpResponse.json({ files: ["README.md"], truncated: true })),
    );
    renderManagement(<FilesPage />);
    expect(
      await screen.findByText("Workspace has too many files — the list is truncated, browse by folder."),
    ).toBeInTheDocument();
  });
});
