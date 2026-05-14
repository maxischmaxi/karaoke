use tracing::warn;

use super::{TimedWord, TranscribeError};
use crate::audio::AudioPcm;

/// Stub backend that validates token plumbing but does not call OpenAI yet.
/// Full implementation tracked for v1.1.
pub struct OpenAiBackend {
    #[allow(dead_code)]
    token: String,
}

impl OpenAiBackend {
    pub fn new(token: Option<String>) -> Result<Self, TranscribeError> {
        let token = token.ok_or(TranscribeError::MissingOpenAiToken)?;
        warn!("OpenAI backend selected — only token validation runs in v1");
        Ok(Self { token })
    }

    pub async fn transcribe(
        &self,
        _audio: AudioPcm,
        _language: Option<&str>,
    ) -> Result<Vec<TimedWord>, TranscribeError> {
        Err(TranscribeError::OpenAiNotImplemented)
    }
}
