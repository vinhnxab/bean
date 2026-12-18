//! Patch nhiều hunk/nhiều file trong MỘT lần gọi (D41). Khác `edit_file` (một chuỗi
//! duy nhất mỗi lần gọi), tool này cho model sửa nhiều chỗ/nhiều file cùng lúc;
//! semantics nguyên tử: chỉ khi mọi hunk khớp đúng một lần mới ghi file.

use crate::error::ToolError;
use crate::workspace::WorkspaceFs;

/// Số file tối đa trong một patch — quá nhiều file một lần gọi khó review trong thẻ xác nhận.
pub const MAX_FILES: usize = 10;
/// Tổng số hunk tối đa (cộng dồn mọi file) trong một patch.
pub const MAX_TOTAL_HUNKS: usize = 50;
/// Trần tổng ký tự của mọi `old` + `new` — chặn patch khổng lồ làm nổ context.
pub const MAX_PATCH_CHARS: usize = 200_000;

/// Một hunk vá: thay lần xuất hiện duy nhất của `old` bằng `new`.
#[derive(
    Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
pub struct PatchHunk {
    /// Chuỗi hiện tại cần thay — phải duy nhất trong file tại thời điểm áp.
    pub old: String,
    /// Chuỗi thay thế (chuỗi rỗng = xoá).
    pub new: String,
}

/// Vá một file: áp các hunk theo thứ tự trên nội dung file.
#[derive(
    Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
pub struct FilePatch {
    /// Đường dẫn tương đối với workspace. File phải đã tồn tại.
    pub path: String,
    /// Các hunk áp theo thứ tự — hunk sau thấy kết quả của hunk trước.
    pub hunks: Vec<PatchHunk>,
}

/// Báo cáo kết quả vá thành công.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct PatchReport {
    /// Các path đã được ghi thành công, theo thứ tự ghi.
    pub files_changed: Vec<String>,
    /// Tổng số hunk đã áp.
    pub hunks_applied: usize,
}

impl PatchReport {
    /// Thông báo một dòng trả lại cho model sau khi patch thành công.
    #[must_use]
    pub fn render(&self) -> String {
        format!(
            "đã áp {} hunk vào {} file: {}",
            self.hunks_applied,
            self.files_changed.len(),
            self.files_changed.join(", ")
        )
    }
}

/// Lỗi của patch — message tiếng Việt nêu rõ cái gì sai và nên sửa thế nào.
#[derive(Debug, thiserror::Error)]
pub enum PatchError {
    #[error("patch rỗng: phải có ít nhất một file với ít nhất một hunk")]
    EmptyPatch,
    #[error("quá nhiều file trong một lần gọi: {count} (tối đa {max}); chia thành nhiều lần gọi")]
    TooManyFiles { count: usize, max: usize },
    #[error("quá nhiều hunk trong một lần gọi: {count} (tối đa {max})")]
    TooManyHunks { count: usize, max: usize },
    #[error("patch quá lớn: {chars} ký tự (tối đa {max})")]
    PatchTooLarge { chars: usize, max: usize },
    #[error(
        "đường dẫn trùng nhau trong một patch: `{0}` — gộp các hunk của cùng một file vào một mục duy nhất"
    )]
    DuplicatePath(String),
    #[error("hunk không hợp lệ (file `{path}`, hunk #{hunk_index}): {reason}")]
    InvalidHunk {
        path: String,
        hunk_index: usize,
        reason: String,
    },
    #[error("không đọc được file `{path}`: {source}")]
    ReadFailed { path: String, source: ToolError },
    #[error(
        "hunk #{hunk_index} trong `{path}` không áp được: chuỗi `old` xuất hiện {occurrences} lần (phải đúng 1). Hãy đọc lại file để lấy nội dung mới nhất, kèm đủ ngữ cảnh xung quanh để chuỗi duy nhất."
    )]
    HunkMismatch {
        path: String,
        hunk_index: usize,
        occurrences: usize,
    },
    // `written: Vec<String>` không có Display nên dùng biểu thức format trong thiserror.
    #[error("không ghi được file `{path}` sau khi {} file đã ghi thành công ({}): {source}. Dùng rollback_workspace để hoàn tác nếu cần.", written.len(), written.join(", "))]
    WriteFailed {
        path: String,
        written: Vec<String>,
        source: ToolError,
    },
}

impl From<PatchError> for ToolError {
    fn from(err: PatchError) -> Self {
        match err {
            // File không tồn tại → lỗi "tham số sai kiểu này" của model: report đúng
            // semantics `NotFound` để model biết path chưa có (tạo file bằng `write_file`).
            PatchError::ReadFailed {
                path,
                source: ToolError::NotFound(_),
            } => ToolError::NotFound(path),
            PatchError::ReadFailed { source, .. } | PatchError::WriteFailed { source, .. } => {
                ToolError::Io(source.to_string())
            }
            other => ToolError::InvalidArgs(other.to_string()),
        }
    }
}

/// Áp các hunk lên `content` theo thứ tự; mỗi hunk `old` phải xuất hiện đúng một lần
/// trong nội dung tại thời điểm áp (hunk sau thấy kết quả của hunk trước).
///
/// # Errors
/// [`PatchError::InvalidHunk`] khi `old` rỗng; [`PatchError::HunkMismatch`] khi `old`
/// không xuất hiện hoặc xuất hiện nhiều hơn một lần.
pub fn apply_hunks_to_content(
    path: &str,
    content: &str,
    hunks: &[PatchHunk],
) -> Result<String, PatchError> {
    let mut current = content.to_string();
    for (i, hunk) in hunks.iter().enumerate() {
        let hunk_index = i + 1;
        if hunk.old.is_empty() {
            return Err(PatchError::InvalidHunk {
                path: path.to_string(),
                hunk_index,
                reason: "chuỗi `old` rỗng".to_string(),
            });
        }
        let occurrences = current.matches(&hunk.old).count();
        if occurrences != 1 {
            return Err(PatchError::HunkMismatch {
                path: path.to_string(),
                hunk_index,
                occurrences,
            });
        }
        current = current.replacen(&hunk.old, &hunk.new, 1);
    }
    Ok(current)
}

/// Áp một patch nhiều file qua workspace — nguyên tử: đọc hết, tính hết, chỉ ghi khi mọi hunk khớp.
///
/// # Errors
/// Xem [`PatchError`].
pub fn apply_file_patches(
    ws: &dyn WorkspaceFs,
    files: &[FilePatch],
) -> Result<PatchReport, PatchError> {
    if files.is_empty() {
        return Err(PatchError::EmptyPatch);
    }
    if files.len() > MAX_FILES {
        return Err(PatchError::TooManyFiles {
            count: files.len(),
            max: MAX_FILES,
        });
    }
    let total_hunks: usize = files.iter().map(|f| f.hunks.len()).sum();
    if total_hunks > MAX_TOTAL_HUNKS {
        return Err(PatchError::TooManyHunks {
            count: total_hunks,
            max: MAX_TOTAL_HUNKS,
        });
    }
    let total_chars: usize = files
        .iter()
        .map(|f| {
            f.hunks
                .iter()
                .map(|h| h.old.chars().count() + h.new.chars().count())
                .sum::<usize>()
        })
        .sum();
    if total_chars > MAX_PATCH_CHARS {
        return Err(PatchError::PatchTooLarge {
            chars: total_chars,
            max: MAX_PATCH_CHARS,
        });
    }
    for (i, f) in files.iter().enumerate() {
        if files[..i].iter().any(|g| g.path == f.path) {
            return Err(PatchError::DuplicatePath(f.path.clone()));
        }
    }
    for f in files {
        if f.path.is_empty() {
            return Err(PatchError::InvalidHunk {
                path: String::new(),
                hunk_index: 0,
                reason: "đường dẫn rỗng".to_string(),
            });
        }
    }

    // Bước 1+2: đọc và tính nội dung mới cho **mọi** file trước khi ghi — hunk lệch
    // ở bất kỳ đâu là no-op hoàn toàn (chưa ghi gì).
    let mut computed: Vec<(&FilePatch, String)> = Vec::with_capacity(files.len());
    for f in files {
        let current = ws
            .read_text(&f.path)
            .map_err(|source| PatchError::ReadFailed {
                path: f.path.clone(),
                source,
            })?;
        let after = apply_hunks_to_content(&f.path, &current, &f.hunks)?;
        computed.push((f, after));
    }

    // Bước 3: mọi hunk đã khớp — ghi tuần tự. Ghi lỗi giữa chừng thì báo các file
    // đã ghi thành công để người dùng/model có thể rollback (D26).
    let mut written: Vec<String> = Vec::with_capacity(computed.len());
    for (f, after) in &computed {
        ws.write_text(&f.path, after)
            .map_err(|source| PatchError::WriteFailed {
                path: f.path.clone(),
                written: written.clone(),
                source,
            })?;
        written.push(f.path.clone());
    }

    Ok(PatchReport {
        files_changed: written,
        hunks_applied: total_hunks,
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use std::collections::HashMap;
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;

    use super::{
        FilePatch, MAX_FILES, PatchError, PatchHunk, apply_file_patches, apply_hunks_to_content,
    };
    use crate::error::ToolError;
    use crate::workspace::{DirEntryInfo, GrepMatch, WorkspaceFs};

    /// Workspace giả giữ file trong bộ nhớ — chỉ cài `read_text`/`write_text`;
    /// các method không dùng trả [`ToolError::Internal`] (pattern `Fs` của `rollback.rs`).
    #[derive(Debug)]
    struct FakeWs {
        files: Mutex<HashMap<String, String>>,
        fail_write: Vec<String>,
    }

    impl FakeWs {
        fn new(pairs: &[(&str, &str)]) -> Self {
            Self {
                files: Mutex::new(
                    pairs
                        .iter()
                        .map(|(k, v)| (k.to_string(), v.to_string()))
                        .collect(),
                ),
                fail_write: Vec::new(),
            }
        }

        fn with_failing_writes(mut self, paths: &[&str]) -> Self {
            self.fail_write = paths.iter().map(|p| (*p).to_string()).collect();
            self
        }

        fn get(&self, path: &str) -> Option<String> {
            self.files.lock().unwrap().get(path).cloned()
        }
    }

    impl WorkspaceFs for FakeWs {
        fn root(&self) -> &Path {
            Path::new("/tmp/fake-ws")
        }

        fn resolve(&self, rel: &str) -> Result<PathBuf, ToolError> {
            Ok(PathBuf::from(rel))
        }

        fn read_range(&self, _rel: &str, _offset: u64, _limit: u64) -> Result<Vec<u8>, ToolError> {
            Err(ToolError::Internal("không dùng trong test".into()))
        }

        fn read_text(&self, rel: &str) -> Result<String, ToolError> {
            self.files
                .lock()
                .unwrap()
                .get(rel)
                .cloned()
                .ok_or_else(|| ToolError::NotFound(rel.to_string()))
        }

        fn write_text(&self, rel: &str, content: &str) -> Result<(), ToolError> {
            if self.fail_write.iter().any(|p| p == rel) {
                return Err(ToolError::Io(format!("mô phỏng lỗi ghi `{rel}`")));
            }
            self.files
                .lock()
                .unwrap()
                .insert(rel.to_string(), content.to_string());
            Ok(())
        }

        fn edit_unique(&self, _rel: &str, _old: &str, _new: &str) -> Result<(), ToolError> {
            Err(ToolError::Internal("không dùng trong test".into()))
        }

        fn list_dir(&self, _rel: &str) -> Result<Vec<DirEntryInfo>, ToolError> {
            Err(ToolError::Internal("không dùng trong test".into()))
        }

        fn glob(&self, _pattern: &str, _limit: usize) -> Result<Vec<String>, ToolError> {
            Err(ToolError::Internal("không dùng trong test".into()))
        }

        fn grep(
            &self,
            _pattern: &str,
            _rel: Option<&str>,
            _limit: usize,
        ) -> Result<Vec<GrepMatch>, ToolError> {
            Err(ToolError::Internal("không dùng trong test".into()))
        }
    }

    fn hunk(old: &str, new: &str) -> PatchHunk {
        PatchHunk {
            old: old.to_string(),
            new: new.to_string(),
        }
    }

    fn file_patch(path: &str, hunks: Vec<PatchHunk>) -> FilePatch {
        FilePatch {
            path: path.to_string(),
            hunks,
        }
    }

    #[test]
    fn multi_file_multi_hunk_applies_sequentially() {
        let ws = FakeWs::new(&[("a.txt", "AA\nBB\n"), ("b.txt", "con mèo\n")]);
        let report = apply_file_patches(
            &ws,
            &[
                file_patch("a.txt", vec![hunk("AA", "XX"), hunk("XX\nBB", "YY\nZZ")]),
                file_patch("b.txt", vec![hunk("con mèo", "con chó")]),
            ],
        )
        .unwrap();
        assert_eq!(report.files_changed, ["a.txt", "b.txt"]);
        assert_eq!(report.hunks_applied, 3);
        assert_eq!(ws.get("a.txt").as_deref(), Some("YY\nZZ\n"));
        assert_eq!(ws.get("b.txt").as_deref(), Some("con chó\n"));
        assert_eq!(report.render(), "đã áp 3 hunk vào 2 file: a.txt, b.txt");
    }

    #[test]
    fn ambiguous_old_is_atomic_no_file_written() {
        let ws = FakeWs::new(&[("a.txt", "ok\n"), ("b.txt", "dup\ndup\n")]);
        let err = apply_file_patches(
            &ws,
            &[
                file_patch("a.txt", vec![hunk("ok", "đã đổi")]),
                file_patch("b.txt", vec![hunk("dup", "mới")]),
            ],
        )
        .unwrap_err();
        match err {
            PatchError::HunkMismatch {
                path, occurrences, ..
            } => {
                assert_eq!(path, "b.txt");
                assert_eq!(occurrences, 2);
            }
            other => panic!("phải là HunkMismatch: {other:?}"),
        }
        assert_eq!(
            ws.get("a.txt").as_deref(),
            Some("ok\n"),
            "nguyên tử: không ghi gì"
        );
        assert_eq!(ws.get("b.txt").as_deref(), Some("dup\ndup\n"));
    }

    #[test]
    fn missing_old_reports_zero_occurrences() {
        let ws = FakeWs::new(&[("a.txt", "nội dung\n")]);
        let err = apply_file_patches(&ws, &[file_patch("a.txt", vec![hunk("không có", "x")])])
            .unwrap_err();
        match err {
            PatchError::HunkMismatch { occurrences, .. } => assert_eq!(occurrences, 0),
            other => panic!("phải là HunkMismatch: {other:?}"),
        }
        assert_eq!(ws.get("a.txt").as_deref(), Some("nội dung\n"));
    }

    #[test]
    fn missing_file_is_read_failed() {
        let ws = FakeWs::new(&[]);
        let err =
            apply_file_patches(&ws, &[file_patch("nope.txt", vec![hunk("a", "b")])]).unwrap_err();
        assert!(
            matches!(err, PatchError::ReadFailed { ref path, .. } if path == "nope.txt"),
            "{err:?}"
        );
        assert!(matches!(ToolError::from(err), ToolError::NotFound(_)));
    }

    #[test]
    fn duplicate_path_is_rejected_without_writes() {
        let ws = FakeWs::new(&[("a.txt", "gốc\n")]);
        let err = apply_file_patches(
            &ws,
            &[
                file_patch("a.txt", vec![hunk("gốc", "đổi 1")]),
                file_patch("a.txt", vec![hunk("gốc", "đổi 2")]),
            ],
        )
        .unwrap_err();
        assert!(
            matches!(err, PatchError::DuplicatePath(ref p) if p == "a.txt"),
            "{err:?}"
        );
        assert_eq!(ws.get("a.txt").as_deref(), Some("gốc\n"), "không ghi gì");
    }

    #[test]
    fn too_many_files_is_rejected() {
        let ws = FakeWs::new(&[]);
        let files: Vec<FilePatch> = (0..=MAX_FILES)
            .map(|i| file_patch(&format!("f{i}.txt"), vec![hunk("a", "b")]))
            .collect();
        let err = apply_file_patches(&ws, &files).unwrap_err();
        assert!(
            matches!(err, PatchError::TooManyFiles { count, max } if count == MAX_FILES + 1 && max == MAX_FILES),
            "{err:?}"
        );
    }

    #[test]
    fn write_failure_reports_written_files_and_keeps_rest() {
        let ws =
            FakeWs::new(&[("a.txt", "một\n"), ("b.txt", "hai\n")]).with_failing_writes(&["b.txt"]);
        let err = apply_file_patches(
            &ws,
            &[
                file_patch("a.txt", vec![hunk("một", "MỘT")]),
                file_patch("b.txt", vec![hunk("hai", "HAI")]),
            ],
        )
        .unwrap_err();
        match err {
            PatchError::WriteFailed { path, written, .. } => {
                assert_eq!(path, "b.txt");
                assert_eq!(written, ["a.txt"]);
            }
            other => panic!("phải là WriteFailed: {other:?}"),
        }
        assert_eq!(
            ws.get("a.txt").as_deref(),
            Some("MỘT\n"),
            "file ghi trước giữ kết quả"
        );
        assert_eq!(
            ws.get("b.txt").as_deref(),
            Some("hai\n"),
            "file lỗi giữ nguyên"
        );
    }

    #[test]
    fn empty_old_is_invalid_hunk_one_based_index() {
        let err = apply_hunks_to_content("f.txt", "abc\n", &[hunk("abc", "x"), hunk("", "y")])
            .unwrap_err();
        match err {
            PatchError::InvalidHunk {
                path,
                hunk_index,
                reason,
            } => {
                assert_eq!(path, "f.txt");
                assert_eq!(hunk_index, 2);
                assert_eq!(reason, "chuỗi `old` rỗng");
            }
            other => panic!("phải là InvalidHunk: {other:?}"),
        }
    }

    #[test]
    fn empty_patch_is_rejected() {
        let ws = FakeWs::new(&[]);
        assert!(matches!(
            apply_file_patches(&ws, &[]).unwrap_err(),
            PatchError::EmptyPatch
        ));
    }

    #[test]
    fn render_formats_summary_line() {
        let report = super::PatchReport {
            files_changed: vec!["src/main.rs".to_string(), "lib.rs".to_string()],
            hunks_applied: 5,
        };
        assert_eq!(
            report.render(),
            "đã áp 5 hunk vào 2 file: src/main.rs, lib.rs"
        );
    }

    #[test]
    fn empty_path_is_invalid_hunk_with_index_zero() {
        let ws = FakeWs::new(&[]);
        let err = apply_file_patches(&ws, &[file_patch("", vec![hunk("a", "b")])]).unwrap_err();
        match err {
            PatchError::InvalidHunk {
                hunk_index, reason, ..
            } => {
                assert_eq!(hunk_index, 0);
                assert_eq!(reason, "đường dẫn rỗng");
            }
            other => panic!("phải là InvalidHunk: {other:?}"),
        }
    }
}
