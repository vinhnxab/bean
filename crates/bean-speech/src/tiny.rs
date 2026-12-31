//! Local TinyASR transcription for the existing push-to-talk transport.
use std::{io::Write, process::Stdio, time::Duration};

use crate::{AudioInput, SpeechError};

static INFERENCE: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);

#[derive(Clone)]
pub(crate) struct TinyAsr {
    pub model: String,
    pub vad: String,
}

impl TinyAsr {
    pub async fn transcribe(
        &self,
        audio: &AudioInput,
        language: &str,
        timeout: Duration,
    ) -> Result<String, SpeechError> {
        let run = async {
            let permit = INFERENCE.acquire().await.map_err(failed)?;
            let mut input = tempfile::tempfile().map_err(failed)?;
            input.write_all(&audio.data).map_err(failed)?;
            std::io::Seek::rewind(&mut input).map_err(failed)?;
            let decoded = tokio::process::Command::new("ffmpeg")
                .args([
                    "-nostdin",
                    "-v",
                    "error",
                    "-protocol_whitelist",
                    "pipe",
                    "-i",
                    "pipe:0",
                    "-map",
                    "0:a:0",
                    "-t",
                    "120",
                    "-ac",
                    "1",
                    "-ar",
                    "16000",
                    "-f",
                    "f32le",
                    "pipe:1",
                ])
                .stdin(Stdio::from(input))
                .kill_on_drop(true)
                .output()
                .await
                .map_err(failed)?;
            if !decoded.status.success() {
                return Err(failed("FFmpeg could not decode the recording"));
            }
            let engine = self.clone();
            let language = language.to_owned();
            tokio::task::spawn_blocking(move || {
                let _permit = permit;
                engine.recognize(&decoded.stdout, &language)
            })
            .await
            .map_err(failed)?
        };
        tokio::time::timeout(timeout, run)
            .await
            .map_err(|_| SpeechError::Timeout(timeout))?
    }

    fn recognize(&self, pcm: &[u8], language: &str) -> Result<String, SpeechError> {
        let asr = std::fs::read(&self.model).map_err(failed)?;
        let vad = std::fs::read(&self.vad).map_err(failed)?;
        let models = tinyasr::Models::load(tinyasr::Files {
            asr: &asr,
            vad: &vad,
        })
        .map_err(failed)?;
        let (frames, remainder) = pcm.as_chunks::<4>();
        if !remainder.is_empty() {
            return Err(failed("FFmpeg returned an incomplete PCM sample"));
        }
        let samples: Vec<_> = frames.iter().copied().map(f32::from_le_bytes).collect();
        if !models
            .langs()
            .iter()
            .any(|code| code.eq_ignore_ascii_case(language))
        {
            return Err(failed(format!("The model does not support {language}")));
        }
        let transcription =
            tinyasr::Transcription::new(&models, &samples, &[language], tinyasr::DEFAULT_BEAM);
        let mut text = String::new();
        for word in transcription.flatten() {
            if !text.is_empty() && !word.join {
                text.push(' ');
            }
            text.push_str(&word.text);
        }
        Ok(text)
    }
}

fn failed(error: impl std::fmt::Display) -> SpeechError {
    SpeechError::Failed(format!("TinyASR: {error}"))
}
