use thiserror::Error;
use tokio::task::JoinError;

use crate::audio::AudioPcm;

pub mod openai;
pub mod parakeet;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimedWord {
    pub text: String,
    pub start_ms: u32,
    pub end_ms: u32,
}

#[derive(Debug, Error)]
pub enum TranscribeError {
    #[error(transparent)]
    Cache(#[from] crate::cache::CacheError),

    #[error("parakeet error: {0}")]
    Parakeet(String),

    #[error("OpenAI backend not yet implemented in v1 — use --backend parakeet")]
    OpenAiNotImplemented,

    #[error("missing OpenAI API token (set OPENAI_API_TOKEN env var or --openai-api-token)")]
    MissingOpenAiToken,

    #[error("background task join error: {0}")]
    Join(#[from] JoinError),
}

/// Static-dispatch enum over the available transcription backends.
pub enum Transcriber {
    Parakeet(parakeet::ParakeetBackend),
    OpenAi(openai::OpenAiBackend),
}

impl Transcriber {
    pub fn name(&self) -> &'static str {
        match self {
            Self::Parakeet(_) => "parakeet",
            Self::OpenAi(_) => "openai",
        }
    }

    pub async fn transcribe(
        &self,
        audio: AudioPcm,
        language: Option<&str>,
    ) -> Result<Vec<TimedWord>, TranscribeError> {
        match self {
            Self::Parakeet(b) => b.transcribe(audio, language).await,
            Self::OpenAi(b) => b.transcribe(audio, language).await,
        }
    }
}
