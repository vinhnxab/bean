//! Startup-only credential lookup. Never export the store to child processes.
use std::path::Path;

use bean_settings::{SecretSnapshot, SecretStore};

pub(super) struct Credentials {
    current: SecretSnapshot,
    legacy: SecretSnapshot,
}

impl Credentials {
    pub(super) fn load(current: Option<&Path>, legacy: Option<&Path>) -> anyhow::Result<Self> {
        let read = |path: Option<&Path>| {
            path.map(|p| {
                SecretStore::new(p.to_owned())
                    .snapshot()
                    .map_err(|_| anyhow::anyhow!("Cannot read credentials from {}", p.display()))
            })
            .transpose()
            .map(Option::unwrap_or_default)
        };
        Ok(Self {
            current: read(current)?,
            legacy: read(legacy)?,
        })
    }

    pub(super) fn camera(&self, name: &str) -> Option<String> {
        // Preserve explicit environment variables for standalone camera setups.
        let env = std::env::var(name).ok().filter(|v| !v.is_empty());
        if !name.starts_with("BEAN_STREAMER_") || !name.ends_with("_PASSWORD") {
            return env.or_else(|| self.legacy.lookup_str(name));
        }
        self.lookup(name, env)
    }

    pub(super) fn live_url(&self) -> Option<String> {
        let key = "BEAN_LIVE_TIKTOK_RTMP_URL";
        self.lookup(key, std::env::var(key).ok())
    }

    pub(super) fn legacy_setting(&self, name: &str) -> Option<String> {
        std::env::var(name)
            .ok()
            .filter(|v| !v.is_empty())
            .or_else(|| self.legacy.lookup_str(name))
    }

    fn lookup(&self, name: &str, env: Option<String>) -> Option<String> {
        env.filter(|v| !v.is_empty())
            .or_else(|| self.current.lookup_str(name).filter(|v| !v.is_empty()))
            .or_else(|| self.legacy.lookup_str(name).filter(|v| !v.is_empty()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn store_precedence_and_camera_isolation() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let current = dir.path().join("secrets.env");
        let legacy = dir.path().join("env");
        let key = "BEAN_STREAMER_TEST_CAMERA_PASSWORD";
        std::fs::write(&legacy, format!("{key}=old\n"))?;
        std::fs::write(
            &current,
            format!("{key}=current\nBEAN_TEST_OTHER_KEY=private\n"),
        )?;
        let values = Credentials::load(Some(&current), Some(&legacy))?;
        assert_eq!(
            values.lookup(key, Some("env".into())).as_deref(),
            Some("env")
        );
        assert_eq!(values.lookup(key, None).as_deref(), Some("current"));
        assert!(values.camera("BEAN_TEST_OTHER_KEY").is_none());
        assert_eq!(
            Credentials::load(None, Some(&legacy))?
                .lookup(key, None)
                .as_deref(),
            Some("old")
        );
        Ok(())
    }
}
