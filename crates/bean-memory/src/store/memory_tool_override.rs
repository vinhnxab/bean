//! [`ToolOverrideStore`] cho [`MemoryStore`] — bật/tắt tool lúc chạy (M21).

use super::MemoryStore;
use super::types::StoreError;
use crate::traits::traits::{ToolOverride, ToolOverrideStore};

#[async_trait::async_trait]
impl ToolOverrideStore for MemoryStore {
    async fn set_tool_enabled(
        &self,
        name: &str,
        enabled: bool,
        _updated_by: &str,
    ) -> Result<(), StoreError> {
        self.tool_overrides
            .write()
            .await
            .insert(name.to_string(), enabled);
        Ok(())
    }

    async fn tool_overrides(&self) -> Result<Vec<ToolOverride>, StoreError> {
        Ok(self
            .tool_overrides
            .read()
            .await
            .iter()
            .map(|(name, enabled)| ToolOverride {
                name: name.clone(),
                enabled: *enabled,
            })
            .collect())
    }
}
