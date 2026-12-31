use std::path::Path;

use bean_settings::ProbeOutcome;
use bean_types::config::VoiceConfig;

pub(super) fn probe_local_voice(voice: &VoiceConfig) -> ProbeOutcome {
    let mut missing = Vec::new();
    if voice.tinyasr_models.is_empty() {
        check_command(&mut missing, "Whisper", &voice.whisper_command);
        check_file(&mut missing, "Whisper model", Some(&voice.whisper_model));
    } else {
        check_command(&mut missing, "FFmpeg", "ffmpeg");
        check_file(&mut missing, "Silero VAD model", Some(&voice.tinyasr_vad));
        check_file(
            &mut missing,
            "TinyASR model for the selected language",
            voice.tinyasr_models.get(&voice.language),
        );
    }
    check_command(&mut missing, "Piper", &voice.piper_command);
    let model = voice
        .piper_models
        .get(&voice.language)
        .unwrap_or(&voice.piper_model);
    check_file(&mut missing, "Piper model", Some(model));
    if !model.is_empty() {
        let config = format!("{model}.json");
        check_file(&mut missing, "Piper model configuration", Some(&config));
    }
    if missing.is_empty() {
        ProbeOutcome::ok("Local voice binaries and model files are available.")
            .with_hint("Use the chat microphone to test recognition and playback.")
    } else {
        ProbeOutcome::warn(format!("Local voice is missing {}.", missing.join(", ")))
            .with_hint("Use bean doctor and review the [voice] configuration.")
    }
}

fn check_command(missing: &mut Vec<&'static str>, label: &'static str, command: &str) {
    let path = Path::new(command);
    let found = if path.components().count() == 1 {
        std::env::var_os("PATH").is_some_and(|paths| {
            std::env::split_paths(&paths).any(|dir| executable(&dir.join(path)))
        })
    } else {
        executable(path)
    };
    if !found {
        missing.push(label);
    }
}

fn executable(path: &Path) -> bool {
    #[cfg(windows)]
    if path.extension().is_none() && path.with_extension("exe").is_file() {
        return true;
    }
    path.metadata().is_ok_and(|metadata| {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            metadata.is_file() && metadata.permissions().mode() & 0o111 != 0
        }
        #[cfg(not(unix))]
        metadata.is_file()
    })
}

fn check_file(missing: &mut Vec<&'static str>, label: &'static str, path: Option<&String>) {
    if !path.is_some_and(|path| Path::new(path).is_file() && std::fs::File::open(path).is_ok()) {
        missing.push(label);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_probe_reports_ready_only_with_piper_metadata() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let model = dir.path().join("voice.onnx");
        std::fs::write(&model, b"fixture")?;
        let command = std::env::current_exe()?.display().to_string();
        let voice = VoiceConfig {
            whisper_command: command.clone(),
            piper_command: command,
            whisper_model: model.display().to_string(),
            piper_model: model.display().to_string(),
            ..VoiceConfig::default()
        };
        assert!(
            probe_local_voice(&voice)
                .message
                .contains("Piper model configuration")
        );
        std::fs::write(model.with_extension("onnx.json"), b"{}")?;
        assert_eq!(probe_local_voice(&voice).level.as_str(), "ok");
        Ok(())
    }
}
