//! Split long audio into overlapping windows so Parakeet's bounded encoder
//! context (~4–5 min hard limit) is never exceeded, then merge the per-window
//! word lists back into a single timeline with boundary deduplication.

use crate::audio::AudioPcm;
use crate::transcribe::TimedWord;

const WINDOW_SECS: u32 = 60;
const OVERLAP_SECS: u32 = 3;
/// Same-text words whose absolute start is within this many ms are treated as
/// the same word transcribed twice across an overlap region.
const DEDUP_TOLERANCE_MS: u32 = 250;

/// Split audio into `(offset_ms, chunk)` windows. Returns a single
/// `(0, audio)` if the audio is shorter than [`WINDOW_SECS`].
pub fn split_windows(audio: AudioPcm) -> Vec<(u32, AudioPcm)> {
    let sr = audio.sample_rate;
    let total = audio.samples.len();
    let window_n = (WINDOW_SECS as usize) * (sr as usize);
    let overlap_n = (OVERLAP_SECS as usize) * (sr as usize);
    let stride_n = window_n.saturating_sub(overlap_n).max(1);

    if total <= window_n {
        return vec![(0, audio)];
    }

    let mut out = Vec::new();
    let mut start = 0usize;
    while start < total {
        let end = (start + window_n).min(total);
        let chunk = audio.samples[start..end].to_vec();
        let offset_ms = ((start as u64) * 1000 / sr as u64) as u32;
        out.push((
            offset_ms,
            AudioPcm {
                samples: chunk,
                sample_rate: sr,
            },
        ));
        if end == total {
            break;
        }
        start += stride_n;
    }
    out
}

/// Merge per-window word lists into a single absolute-time timeline,
/// dropping duplicates that appear inside the overlap region between windows.
pub fn merge_window_results(parts: Vec<(u32, Vec<TimedWord>)>) -> Vec<TimedWord> {
    let mut merged: Vec<TimedWord> = Vec::new();
    for (offset_ms, words) in parts {
        for w in words {
            let absolute = TimedWord {
                text: w.text,
                start_ms: w.start_ms.saturating_add(offset_ms),
                end_ms: w.end_ms.saturating_add(offset_ms),
            };
            // Look back only a handful of recent words — duplicates can only
            // appear in the overlap zone (a few words wide).
            let is_dup = merged.iter().rev().take(8).any(|m| {
                m.text == absolute.text
                    && m.start_ms.abs_diff(absolute.start_ms) < DEDUP_TOLERANCE_MS
            });
            if is_dup {
                continue;
            }
            merged.push(absolute);
        }
    }
    // Same-key order is preserved (stable sort).
    merged.sort_by_key(|w| w.start_ms);
    merged
}

#[cfg(test)]
mod tests {
    use super::*;

    fn silence(secs: f32, sr: u32) -> AudioPcm {
        AudioPcm {
            samples: vec![0.0; (secs * sr as f32) as usize],
            sample_rate: sr,
        }
    }

    #[test]
    fn short_audio_single_window() {
        let w = split_windows(silence(30.0, 16_000));
        assert_eq!(w.len(), 1);
        assert_eq!(w[0].0, 0);
    }

    #[test]
    fn equal_window_size_single_window() {
        let w = split_windows(silence(WINDOW_SECS as f32, 16_000));
        assert_eq!(w.len(), 1);
    }

    #[test]
    fn long_audio_multiple_windows() {
        let w = split_windows(silence(200.0, 16_000));
        let stride_ms = (WINDOW_SECS - OVERLAP_SECS) * 1000;
        for (i, (offset, _)) in w.iter().enumerate() {
            assert_eq!(*offset, (i as u32) * stride_ms, "window {i} offset");
        }
        let last_end_ms = w.last().unwrap().0 + (WINDOW_SECS * 1000);
        assert!(last_end_ms >= 200_000, "last window covers tail");
    }

    #[test]
    fn merge_dedups_overlapping_words() {
        let parts = vec![
            (
                0,
                vec![TimedWord {
                    text: "hallo".into(),
                    start_ms: 58_500,
                    end_ms: 59_000,
                }],
            ),
            (
                57_000,
                // After offset, absolute start_ms = 57_000 + 1_500 = 58_500
                vec![TimedWord {
                    text: "hallo".into(),
                    start_ms: 1_500,
                    end_ms: 2_000,
                }],
            ),
        ];
        let merged = merge_window_results(parts);
        assert_eq!(merged.len(), 1, "expected single dedup'd word, got {merged:?}");
        assert_eq!(merged[0].start_ms, 58_500);
    }

    #[test]
    fn merge_keeps_non_duplicates() {
        let parts = vec![
            (
                0,
                vec![TimedWord {
                    text: "hallo".into(),
                    start_ms: 100,
                    end_ms: 500,
                }],
            ),
            (
                57_000,
                vec![TimedWord {
                    text: "welt".into(),
                    start_ms: 1_000,
                    end_ms: 1_500,
                }],
            ),
        ];
        let merged = merge_window_results(parts);
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].text, "hallo");
        assert_eq!(merged[1].text, "welt");
        assert_eq!(merged[1].start_ms, 58_000);
    }

    #[test]
    fn merge_keeps_same_text_far_apart() {
        let parts = vec![
            (
                0,
                vec![TimedWord {
                    text: "ja".into(),
                    start_ms: 1_000,
                    end_ms: 1_200,
                }],
            ),
            (
                0,
                vec![TimedWord {
                    text: "ja".into(),
                    start_ms: 5_000,
                    end_ms: 5_200,
                }],
            ),
        ];
        let merged = merge_window_results(parts);
        // Same word, far apart in time: NOT a duplicate.
        assert_eq!(merged.len(), 2);
    }
}
