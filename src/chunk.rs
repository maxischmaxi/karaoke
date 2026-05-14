//! Group a stream of timed words into "TikTok-style" display chunks of 1–3 words.
//!
//! Rules of thumb:
//! - max 3 words per chunk
//! - max 1500 ms total duration
//! - break on a gap longer than 250 ms between words
//! - break on a word whose previous neighbor ends a sentence (. ! ?)
//! - break on a clause break (, ; :) when the chunk already has ≥ 2 words
//! - a long word (>600 ms) stands alone
//! - displayed slightly earlier and later than the word audio (PAD_PRE/POST)
//! - overlapping display windows are trimmed to the midpoint between adjacent
//!   spoken words so two chunks never fight for the screen at the same instant

use crate::transcribe::TimedWord;

const MAX_WORDS: usize = 3;
const MAX_DURATION_MS: u32 = 1_500;
const GAP_BREAK_MS: u32 = 250;
const LONG_WORD_MS: u32 = 600;
const PAD_PRE_MS: u32 = 50;
const PAD_POST_MS: u32 = 100;

const SENTENCE_END: &[char] = &['.', '!', '?', '。', '！', '？'];
const CLAUSE_BREAK: &[char] = &[',', ';', ':', '、', '，', '；', '：'];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chunk {
    pub words: Vec<TimedWord>,
    pub display_start_ms: u32,
    pub display_end_ms: u32,
}

fn ends_with_any(s: &str, set: &[char]) -> bool {
    s.chars()
        .next_back()
        .map(|c| set.contains(&c))
        .unwrap_or(false)
}

fn flush(words: Vec<TimedWord>) -> Chunk {
    let first_start = words.first().expect("flush called with empty words").start_ms;
    let last_end = words.last().unwrap().end_ms;
    Chunk {
        display_start_ms: first_start.saturating_sub(PAD_PRE_MS),
        display_end_ms: last_end.saturating_add(PAD_POST_MS),
        words,
    }
}

pub fn group(words: Vec<TimedWord>) -> Vec<Chunk> {
    if words.is_empty() {
        return Vec::new();
    }

    let mut out: Vec<Chunk> = Vec::new();
    let mut current: Vec<TimedWord> = Vec::new();

    for w in words {
        if current.is_empty() {
            current.push(w);
            continue;
        }
        let first = current.first().unwrap();
        let prev = current.last().unwrap();
        let gap = w.start_ms.saturating_sub(prev.end_ms);
        let dur = w.end_ms.saturating_sub(first.start_ms);
        let prev_ends_sentence = ends_with_any(&prev.text, SENTENCE_END);
        let prev_ends_clause = ends_with_any(&prev.text, CLAUSE_BREAK);
        let new_word_is_long = w.end_ms.saturating_sub(w.start_ms) > LONG_WORD_MS;
        // If the current chunk already contains a long word, the next word
        // must start a new chunk so the long word stays alone.
        let current_has_long = current
            .iter()
            .any(|cw| cw.end_ms.saturating_sub(cw.start_ms) > LONG_WORD_MS);

        let break_now = current.len() >= MAX_WORDS
            || dur >= MAX_DURATION_MS
            || gap >= GAP_BREAK_MS
            || prev_ends_sentence
            || (prev_ends_clause && current.len() >= 2)
            || new_word_is_long
            || current_has_long;

        if break_now {
            out.push(flush(std::mem::take(&mut current)));
        }
        current.push(w);
    }
    if !current.is_empty() {
        out.push(flush(current));
    }

    // Trim overlapping display windows to the midpoint of the silence gap.
    for i in 0..out.len().saturating_sub(1) {
        let a_end_word = out[i].words.last().unwrap().end_ms;
        let b_start_word = out[i + 1].words.first().unwrap().start_ms;
        if out[i].display_end_ms > out[i + 1].display_start_ms {
            let mid = (a_end_word + b_start_word) / 2;
            out[i].display_end_ms = mid;
            out[i + 1].display_start_ms = mid;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(text: &str, start: u32, end: u32) -> TimedWord {
        TimedWord {
            text: text.into(),
            start_ms: start,
            end_ms: end,
        }
    }

    #[test]
    fn empty_input() {
        assert!(group(vec![]).is_empty());
    }

    #[test]
    fn three_words_one_chunk() {
        let chunks = group(vec![
            w("hi", 0, 100),
            w("there", 110, 220),
            w("friend", 230, 400),
        ]);
        assert_eq!(chunks.len(), 1);
        assert_eq!(chunks[0].words.len(), 3);
    }

    #[test]
    fn breaks_on_max_words() {
        let chunks = group(vec![
            w("one", 0, 100),
            w("two", 110, 220),
            w("three", 230, 340),
            w("four", 350, 460),
        ]);
        assert_eq!(chunks.len(), 2);
        assert_eq!(chunks[0].words.len(), 3);
        assert_eq!(chunks[1].words.len(), 1);
    }

    #[test]
    fn breaks_on_gap() {
        let chunks = group(vec![w("hi", 0, 100), w("there", 500, 700)]);
        assert_eq!(chunks.len(), 2);
    }

    #[test]
    fn breaks_on_sentence_end() {
        let chunks = group(vec![
            w("Hallo.", 0, 100),
            w("Hier", 110, 220),
            w("bin", 230, 350),
        ]);
        assert_eq!(chunks.len(), 2);
        assert_eq!(chunks[0].words.len(), 1);
        assert_eq!(chunks[1].words.len(), 2);
    }

    #[test]
    fn clause_break_after_two_words() {
        let chunks = group(vec![
            w("ja,", 0, 100),
            w("dann", 110, 220),
            w("aber", 230, 340),
            w("nicht", 350, 460),
        ]);
        // First word ends with ",", but current chunk has only 1 word → don't break yet.
        // After "ja, dann", "aber" comes: prev "dann" doesn't end clause, but chunk now has 2 words.
        // Then "nicht": prev "aber" doesn't end clause; chunk has 3 words → MAX_WORDS break.
        assert_eq!(chunks.len(), 2);
    }

    #[test]
    fn long_word_stands_alone() {
        let chunks = group(vec![
            w("hi", 0, 100),
            w("supercaaaaaaaaalifragilistic", 110, 800),
            w("yeah", 810, 900),
        ]);
        assert_eq!(chunks.len(), 3);
        assert_eq!(chunks[1].words.len(), 1);
        assert_eq!(chunks[1].words[0].text, "supercaaaaaaaaalifragilistic");
    }

    #[test]
    fn pads_display_window() {
        let chunks = group(vec![w("hi", 100, 200)]);
        assert_eq!(chunks[0].display_start_ms, 50);
        assert_eq!(chunks[0].display_end_ms, 300);
    }

    #[test]
    fn pad_clamps_at_zero() {
        let chunks = group(vec![w("hi", 10, 100)]);
        // 10 - 50 saturates to 0
        assert_eq!(chunks[0].display_start_ms, 0);
    }

    #[test]
    fn trims_overlap_to_midpoint() {
        // Sentence-end break: word1="Hallo." at 0..100, word2="hier" at 130..220.
        let chunks = group(vec![w("Hallo.", 0, 100), w("hier", 130, 220)]);
        assert_eq!(chunks.len(), 2);
        // pre-trim: chunks[0].display_end = 200, chunks[1].display_start = 80 → overlap.
        // midpoint between word ends/starts: (100 + 130) / 2 = 115
        assert_eq!(chunks[0].display_end_ms, 115);
        assert_eq!(chunks[1].display_start_ms, 115);
    }

    #[test]
    fn breaks_on_max_duration() {
        // Two words, but second word ends > 1500 ms after first started.
        let chunks = group(vec![w("ehhh", 0, 50), w("yeah", 60, 1_600)]);
        // Second word is also long (>600 ms) — that triggers the long_word break.
        // Either way, two chunks.
        assert_eq!(chunks.len(), 2);
    }
}
