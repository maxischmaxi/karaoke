//! Integration smoke test for the audio decoder/resampler.
//!
//! Requires `ffmpeg` in PATH (used only to synthesise a test fixture).
//! Skips silently if ffmpeg or the fixture is unavailable.

use std::path::Path;
use std::process::Command;

#[test]
fn loads_real_wav_at_target_rate() {
    let fixture = std::env::temp_dir().join("karaoke_test_440hz.wav");
    let status = Command::new("ffmpeg")
        .args([
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=1.0:sample_rate=44100",
            "-ac",
            "1",
        ])
        .arg(&fixture)
        .status();
    let Ok(status) = status else {
        eprintln!("skipping: ffmpeg not available");
        return;
    };
    if !status.success() {
        eprintln!("skipping: ffmpeg failed");
        return;
    }

    let pcm = karaoke::audio::load_for_asr(Path::new(&fixture)).expect("load_for_asr");
    assert_eq!(pcm.sample_rate, karaoke::audio::TARGET_RATE);
    // ~1 second at 16 kHz = 16000 samples (resampler adds a small tail)
    let diff = (pcm.samples.len() as i64 - 16_000).unsigned_abs();
    assert!(
        diff < 500,
        "expected ~16000 samples, got {}",
        pcm.samples.len()
    );
    // Duration sanity (allow a few ms slack for resampler boundary)
    assert!(
        (pcm.duration_ms() as i64 - 1_000).abs() < 50,
        "duration_ms = {}",
        pcm.duration_ms()
    );
}
