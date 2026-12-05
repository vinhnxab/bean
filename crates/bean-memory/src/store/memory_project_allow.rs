//! [`ProjectAllowStore`] cho [`MemoryStore`] — allowlist tool theo project (D32).

use super::MemoryStore;
use super::shared::now_rfc3339;
use super::types::StoreError;
use crate::traits::traits::{ProjectAllowStore, ProjectToolAllow};

#[async_trait::async_trait]
impl ProjectAllowStore for MemoryStore {
    async fn allow_tool_for_project(
        &self,
        project: &str,
        tool: &str,
        created_by: &str,
    ) -> Result<(), StoreError> {
        self.project_tool_allows.write().await.insert(
            (project.to_string(), tool.to_string()),
            (now_rfc3339(), created_by.to_string()),
        );
        Ok(())
    }

    async fn project_tool_allowed(&self, project: &str, tool: &str) -> Result<bool, StoreError> {
        Ok(self
            .project_tool_allows
            .read()
            .await
            .contains_key(&(project.to_string(), tool.to_string())))
    }

    async fn project_tool_allows(&self) -> Result<Vec<ProjectToolAllow>, StoreError> {
        let map = self.project_tool_allows.read().await;
        let mut rows: Vec<ProjectToolAllow> = map
            .iter()
            .map(
                |((project, tool), (created_at, created_by))| ProjectToolAllow {
                    project: project.clone(),
                    tool: tool.clone(),
                    created_at: created_at.clone(),
                    created_by: created_by.clone(),
                },
            )
            .collect();
        // BTreeMap đã sort theo khoá (project, tool) — sort tường minh giữ nguyên
        // hợp đồng "sort theo project, tool" nếu sau này đổi cấu trúc lưu.
        rows.sort_by(|left, right| (&left.project, &left.tool).cmp(&(&right.project, &right.tool)));
        Ok(rows)
    }

    async fn revoke_project_tool_allow(
        &self,
        project: &str,
        tool: &str,
    ) -> Result<bool, StoreError> {
        Ok(self
            .project_tool_allows
            .write()
            .await
            .remove(&(project.to_string(), tool.to_string()))
            .is_some())
    }
}
