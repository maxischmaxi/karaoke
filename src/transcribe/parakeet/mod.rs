use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use parakeet_rs::{ParakeetTDT, TimestampMode, Transcriber as _};
use tracing::{debug, info};

use super::{TimedWord, TranscribeError};
use crate::audio::AudioPcm;
use crate::cache::{CacheError, ModelCache};

pub mod windowing;

/// Files we need to download from the HuggingFace repo for the Parakeet TDT ONNX export
/// (layout matches `istupakov/parakeet-tdt-0.6b-v{2,3}-onnx`).
const REQUIRED_FILES: &[&str] = &[
    "encoder-model.onnx",
    "encoder-model.onnx.data",
    "decoder_joint-model.onnx",
    "nemo128.onnx",
    "vocab.txt",
    "config.json",
];

async fn ensure_model_dir(cache: &ModelCache, repo: &str) -> Result<PathBuf, CacheError> {
    let mut snapshot_dir: Option<PathBuf> = None;
    for file in REQUIRED_FILES {
        let p = cache.get(repo, file).await?;
        if snapshot_dir.is_none() {
            snapshot_dir = p.parent().map(PathBuf::from);
        }
    }
    snapshot_dir.ok_or_else(|| {
        CacheError::Io(std::io::Error::new(
            std::io::ErrorKind::Other,
            "no parakeet files downloaded",
        ))
    })
}

pub struct ParakeetBackend {
    /// Wrapped in a Mutex because `transcribe_samples` takes `&mut self`.
    /// One instance per process; we'll get parallelism from windowing in Phase 6.
    model: Arc<Mutex<ParakeetTDT>>,
}

impl ParakeetBackend {
    pub async fn new(repo: &str, cache: &ModelCache) -> Result<Self, TranscribeError> {
        info!(repo, "loading Parakeet model");
        let model_dir = ensure_model_dir(cache, repo).await?;
        debug!(model_dir = %model_dir.display(), "model snapshot directory");

        let model = tokio::task::spawn_blocking(move || {
            ParakeetTDT::from_pretrained(&model_dir, None)
                .map_err(|e| TranscribeError::Parakeet(format!("from_pretrained: {e}")))
        })
        .await??;

        Ok(Self {
            model: Arc::new(Mutex::new(model)),
        })
    }

    pub async fn transcribe(
        &self,
        audio: AudioPcm,
        language: Option<&str>,
    ) -> Result<Vec<TimedWord>, TranscribeError> {
        // Parakeet v3 auto-detects language; v2 is English-only. We accept the hint
        // but do not pass it to the model — kept for log/UX symmetry with OpenAI.
        if let Some(lang) = language {
            debug!(lang, "language hint received (Parakeet auto-detects)");
        }

        let windows = windowing::split_windows(audio);
        info!(windows = windows.len(), "transcribing audio");
        let mut parts = Vec::with_capacity(windows.len());
        for (idx, (offset_ms, chunk)) in windows.into_iter().enumerate() {
            debug!(
                window = idx,
                offset_ms,
                samples = chunk.samples.len(),
                "transcribing window"
            );
            let words = self.transcribe_one(chunk).await?;
            parts.push((offset_ms, words));
        }
        Ok(windowing::merge_window_results(parts))
    }

    async fn transcribe_one(&self, audio: AudioPcm) -> Result<Vec<TimedWord>, TranscribeError> {
        let model = Arc::clone(&self.model);
        let samples = audio.samples;
        let sr = audio.sample_rate;

        let result = tokio::task::spawn_blocking(move || -> Result<_, TranscribeError> {
            let mut guard = model.lock().expect("parakeet model mutex poisoned");
            guard
                .transcribe_samples(samples, sr, 1, Some(TimestampMode::Words))
                .map_err(|e| TranscribeError::Parakeet(format!("transcribe_samples: {e}")))
        })
        .await??;

        let words: Vec<TimedWord> = result
            .tokens
            .into_iter()
            .filter(|t| !t.text.trim().is_empty())
            .map(|t| TimedWord {
                text: t.text,
                start_ms: (t.start * 1000.0).max(0.0).round() as u32,
                end_ms: (t.end * 1000.0).max(0.0).round() as u32,
            })
            .collect();
        Ok(fold_punctuation(words))
    }
}

/// Parakeet occasionally emits standalone punctuation tokens (".", "?", ",")
/// that would otherwise become their own caption chunk. Fold them into the
/// preceding word so "Hallo" + "." becomes "Hallo." — exactly the shape the
/// chunker expects (it looks for sentence-end punctuation at the end of a
/// word). Leading punctuation with no word before it is dropped.
fn fold_punctuation(mut words: Vec<TimedWord>) -> Vec<TimedWord> {
    let mut i = 0;
    while i < words.len() {
        if is_pure_punctuation(&words[i].text) {
            if i == 0 {
                words.remove(0);
                continue;
            }
            let punct = words.remove(i);
            let prev = &mut words[i - 1];
            prev.text.push_str(punct.text.trim());
            prev.end_ms = prev.end_ms.max(punct.end_ms);
            // i stays the same; the next element shifts into position i.
            continue;
        }
        i += 1;
    }
    words
}

fn is_pure_punctuation(s: &str) -> bool {
    let t = s.trim();
    !t.is_empty() && t.chars().all(|c| !c.is_alphanumeric())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(text: &str, s: u32, e: u32) -> TimedWord {
        TimedWord {
            text: text.into(),
            start_ms: s,
            end_ms: e,
        }
    }

    #[test]
    fn folds_trailing_period_into_previous_word() {
        let out = fold_punctuation(vec![w("Hallo", 0, 300), w(".", 310, 360)]);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].text, "Hallo.");
        assert_eq!(out[0].start_ms, 0);
        assert_eq!(out[0].end_ms, 360);
    }

    #[test]
    fn folds_question_mark() {
        let out = fold_punctuation(vec![
            w("Was", 0, 200),
            w("nun", 210, 400),
            w("?", 405, 450),
        ]);
        assert_eq!(out.len(), 2);
        assert_eq!(out[1].text, "nun?");
    }

    #[test]
    fn folds_comma_between_words() {
        let out = fold_punctuation(vec![
            w("Ja", 0, 200),
            w(",", 205, 220),
            w("klar", 240, 500),
        ]);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].text, "Ja,");
        assert_eq!(out[1].text, "klar");
    }

    #[test]
    fn drops_leading_punctuation() {
        let out = fold_punctuation(vec![w(".", 0, 50), w("Hallo", 60, 300)]);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].text, "Hallo");
    }

    #[test]
    fn passes_normal_words_through() {
        let input = vec![w("eins", 0, 100), w("zwei", 110, 220)];
        let out = fold_punctuation(input.clone());
        assert_eq!(out, input);
    }

    #[test]
    fn fold_chain_of_punctuation() {
        // "Hallo" + "!" + "?" → "Hallo!?"
        let out = fold_punctuation(vec![
            w("Hallo", 0, 200),
            w("!", 210, 240),
            w("?", 250, 280),
        ]);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].text, "Hallo!?");
        assert_eq!(out[0].end_ms, 280);
    }

    #[test]
    fn pure_punctuation_detector() {
        assert!(is_pure_punctuation("."));
        assert!(is_pure_punctuation("!?"));
        assert!(is_pure_punctuation(" , "));
        assert!(!is_pure_punctuation("Hallo."));
        assert!(!is_pure_punctuation("a"));
        assert!(!is_pure_punctuation(""));
        assert!(!is_pure_punctuation("   "));
    }
}
