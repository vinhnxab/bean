use std::io::{self, Write};
use std::path::Path;

use serde::{Deserialize, Serialize};

/// System-wide delegation mode, read at the beginning of each turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentMode {
    Single,
    #[default]
    Multi,
}

impl AgentMode {
    const FILE: &str = "agent-mode.json";

    pub fn load(data_dir: &Path) -> io::Result<Self> {
        match std::fs::read(data_dir.join(Self::FILE)) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(io::Error::other),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error),
        }
    }

    pub fn save(self, data_dir: &Path) -> io::Result<()> {
        std::fs::create_dir_all(data_dir)?;
        let mut file = tempfile::NamedTempFile::new_in(data_dir)?;
        serde_json::to_writer(file.as_file_mut(), &self).map_err(io::Error::other)?;
        file.flush()?;
        file.as_file().sync_all()?;
        file.persist(data_dir.join(Self::FILE))
            .map_err(|error| error.error)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mode_persists_across_reads_and_defaults_to_multi() -> io::Result<()> {
        let data = tempfile::tempdir()?;
        assert_eq!(AgentMode::load(data.path())?, AgentMode::Multi);
        AgentMode::Single.save(data.path())?;
        assert_eq!(AgentMode::load(data.path())?, AgentMode::Single);
        AgentMode::Multi.save(data.path())?;
        assert_eq!(AgentMode::load(data.path())?, AgentMode::Multi);
        Ok(())
    }
}
