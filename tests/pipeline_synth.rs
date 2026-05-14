//! End-to-end render + encode test with synthetic word timings.
//! Bypasses the speech-to-text step so it can run without downloading the
//! 2.5 GB Parakeet model.

use std::path::PathBuf;
use std::process::Command;

use karaoke::chunk;
use karaoke::cli::Format;
use karaoke::encode::{Encoder, FfmpegEncoder};
use karaoke::render::{CaptionStyle, FrameRenderer};
use karaoke::transcribe::TimedWord;

fn have_tool(name: &str) -> bool {
    Command::new(name).arg("-version").output().is_ok()
}

fn w(text: &str, start: u32, end: u32) -> TimedWord {
    TimedWord {
        text: text.into(),
        start_ms: start,
        end_ms: end,
    }
}

#[test]
fn renders_a_short_caption_video() {
    if !have_tool("ffmpeg") {
        eprintln!("skipping: ffmpeg unavailable");
        return;
    }

    let words = vec![
        w("Hallo", 0, 400),
        w("liebe", 420, 800),
        w("Welt", 820, 1_200),
        w("das", 1_400, 1_600),
        w("klappt!", 1_620, 2_100),
    ];
    let chunks = chunk::group(words);
    assert!(chunks.len() >= 2, "expected multiple chunks");

    let (width, height, fps) = (640u32, 360u32, 24u32);
    let total_ms = chunks.last().unwrap().display_end_ms;
    let total_frames = (total_ms as u64 * fps as u64 / 1000) as u32;
    assert!(total_frames > 0);

    let tmp = tempfile::tempdir().unwrap();
    let out: PathBuf = tmp.path().join("synth.mov");

    let style = CaptionStyle::tiktok(width, height);
    let mut renderer = FrameRenderer::new(width, height, style).unwrap();
    let mut encoder = FfmpegEncoder::new(&out, Format::Mov, width, height, fps, None).unwrap();

    let mut buf: Vec<u8> = Vec::with_capacity((width as usize) * (height as usize) * 4);
    let mut chunk_idx = 0usize;
    for frame in 0..total_frames {
        let t_ms = (frame as u64 * 1000 / fps as u64) as u32;
        while chunk_idx < chunks.len() && chunks[chunk_idx].display_end_ms <= t_ms {
            chunk_idx += 1;
        }
        let active = if chunk_idx < chunks.len() && chunks[chunk_idx].display_start_ms <= t_ms {
            Some(&chunks[chunk_idx])
        } else {
            None
        };
        renderer.clear();
        if let Some(c) = active {
            renderer.render_caption(c, t_ms);
        }
        renderer.write_straight_rgba(&mut buf);
        encoder.write_frame(&buf).unwrap();
    }
    encoder.finish().unwrap();

    let meta = std::fs::metadata(&out).expect("output exists");
    assert!(
        meta.len() > 10_000,
        "output suspiciously small: {} bytes",
        meta.len()
    );

    // Verify the produced file is a valid prores-with-alpha MOV.
    let probe = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=codec_name,pix_fmt,nb_frames",
            "-of",
            "default=noprint_wrappers=1",
        ])
        .arg(&out)
        .output()
        .unwrap();
    let info = String::from_utf8_lossy(&probe.stdout);
    eprintln!("ffprobe:\n{info}");
    assert!(info.contains("codec_name=prores"));
    assert!(info.contains("pix_fmt=yuva444p"), "expected alpha pix_fmt in:\n{info}");
}
