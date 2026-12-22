//! Docker command args builder — tách riêng để unit-test được mà không cần daemon.

use super::helpers::current_uid_gid;
use super::types::{READONLY_ENV, SandboxInner};

impl SandboxInner {
    /// Dựng argv `docker run` cho một lệnh — tách riêng để **unit-test** được mà không
    /// cần docker daemon (kiểm tra đủ cờ bảo mật, không lọt env host).
    /// Các cờ `docker run` **chung** cho mọi lệnh: cô lập, non-root, giới hạn tài nguyên.
    ///
    /// Tách khỏi [`Self::docker_run_args`] để [`Self::run_argv`] dùng lại đúng bộ cờ này mà
    /// không phải sao chép (tránh tình trạng `run_shell` có cờ an toàn mà scanner thì không).
    pub(super) fn docker_run_prefix(&self, container_name: &str) -> Vec<String> {
        let mut args = self.docker_shared_flags(container_name);
        // Chỉ mount workspace — file ngoài workspace không nhìn thấy từ container.
        // KHÔNG có `:ro`: `run_shell` cần build/ghi (target/, node_modules...).
        args.push("--volume".into());
        args.push(format!("{}:/workspace", self.workspace.display()));
        args.push("--workdir".into());
        args.push("/workspace".into());
        args
    }

    /// Cờ `docker run` **không phụ thuộc cách mount** — dùng chung cho cả đường ghi được
    /// ([`Self::docker_run_prefix`]) và đường read-only ([`Self::docker_run_prefix_readonly`]).
    ///
    /// Tách riêng để "read-only" của M27 là **một** khác biệt duy nhất (`:ro` + cờ môi
    /// trường) thay vì nhân bản cả danh sách cờ bảo mật — nhân bản là cách chắc chắn nhất
    /// để từ nay `run_shell` có cờ mà `qa_test` mất (xem `run_argv_readonly`).
    pub(super) fn docker_shared_flags(&self, container_name: &str) -> Vec<String> {
        let cfg = &self.cfg;
        let mut args: Vec<String> = vec![
            "run".into(),
            "--rm".into(),
            "--name".into(),
            container_name.into(),
        ];
        // non-root: uid/gid của người chạy Bean (volume ghi được, không root).
        args.push("--user".into());
        args.push(current_uid_gid());
        args.push("--memory".into());
        args.push(cfg.memory.clone());
        args.push("--cpus".into());
        args.push(format!("{}", cfg.cpus));
        args.push("--pids-limit".into());
        args.push(cfg.pids_limit.to_string());
        args.push("--cap-drop".into());
        args.push("ALL".into());
        args.push("--security-opt".into());
        args.push("no-new-privileges".into());
        if !cfg.network {
            args.push("--network".into());
            args.push("none".into());
        }
        // KHÔNG có `-e`/`--env-file`: container không nhận biến môi trường của host.
        args
    }

    /// `docker run` cho đường **read-only** (M27 — `qa_test`).
    ///
    /// Khác [`Self::docker_run_prefix`] ở **đúng ba chỗ**, còn lại dùng chung
    /// [`Self::docker_shared_flags`]:
    ///
    /// 1. `--volume ws:/workspace:ro` — mount **read-only**. Đây là chốt chặn four-eyes
    ///    ở tầng code cho vai trò `qa`: kể cả `build.rs` hay test tự ghi cũng **không**
    ///    được chạm vào cây thư mục dự án, không chỉ "tay model không ghi".
    /// 2. `--workdir` trỏ vào `workdir` tương đối của suite (đã kiểm qua path jail ở
    ///    tầng `bean-qa` trước khi tới đây).
    /// 3. Cờ `-e` **tường minh, do code dựng** (không phải env host): `CARGO_TARGET_DIR`,
    ///    `CARGO_HOME`, `HOME` trỏ ra `/tmp` để build/test chạy được mà không ghi được
    ///    vào workspace. Container `--rm` nên `/tmp` bị huỷ ngay sau khi chạy.
    pub(super) fn docker_run_prefix_readonly(
        &self,
        container_name: &str,
        workdir: &str,
    ) -> Vec<String> {
        let mut args = self.docker_shared_flags(container_name);
        args.push("--volume".into());
        args.push(format!("{}:/workspace:ro", self.workspace.display()));
        args.push("--workdir".into());
        args.push(format!("/workspace/{workdir}"));
        // Chỉ những biến dưới đây; KHÔNG có `--env-file` và không truyền env host.
        for (key, value) in READONLY_ENV {
            args.push("-e".into());
            args.push(format!("{key}={value}"));
        }
        args
    }

    /// Dựng full argv `docker run` cho lệnh shell string (qua `sh -c`).
    pub(super) fn docker_run_args(&self, container_name: &str, command: &str) -> Vec<String> {
        let mut args = self.docker_run_prefix(container_name);
        args.push(self.cfg.image.clone());
        // sh -c để thực thi chuỗi lệnh (image chuẩn có /bin/sh — Debian slim, không Node).
        args.push("sh".into());
        args.push("-c".into());
        args.push(command.to_string());
        args
    }
}
