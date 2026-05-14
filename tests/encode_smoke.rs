//! End-to-end smoke test for the ffmpeg encoder: write a short transparent
//! ProRes 4444 video and verify the file is non-empty and ffprobe agrees the
//! alpha channel is present.
//!
//! Requires `ffmpeg` and `ffprobe` in PATH; skips otherwise.

use std::path::PathBuf;
use std::process::Command;

use karaoke::cli::Format;
use karaoke::encode::{Encoder, FfmpegEncoder};

fn have_tool(name: &str) -> bool {
    Command::new(name).arg("-version").output().is_ok()
}

#[test]
fn encodes_transparent_mov() {
    if !have_tool("ffmpeg") || !have_tool("ffprobe") {
        eprintln!("skipping: ffmpeg/ffprobe not available");
        return;
    }

    let tmp = tempfile::tempdir().unwrap();
    let out: PathBuf = tmp.path().join("out.mov");

    let (w, h, fps, frames) = (320u32, 240u32, 30u32, 30u32);
    let mut encoder =
        FfmpegEncoder::new(&out, Format::Mov, w, h, fps, None).expect("spawn ffmpeg");

    // Half-opaque red gradient frames.
    let frame_bytes = (w * h * 4) as usize;
    let mut buf = vec![0u8; frame_bytes];
    for f in 0..frames {
        for i in 0..(w * h) as usize {
            let base = i * 4;
            buf[base] = 255; // R
            buf[base + 1] = 0;
            buf[base + 2] = 0;
            // Alpha varies per frame so we can verify the channel is preserved.
            buf[base + 3] = ((f * 8) % 256) as u8;
        }
        encoder.write_frame(&buf).expect("write_frame");
    }
    encoder.finish().expect("finish");

    let meta = std::fs::metadata(&out).expect("output exists");
    assert!(meta.len() > 1_000, "output suspiciously small: {} bytes", meta.len());

    let probe = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=pix_fmt,codec_name,width,height",
            "-of",
            "default=noprint_wrappers=1",
        ])
        .arg(&out)
        .output()
        .expect("ffprobe");
    let info = String::from_utf8_lossy(&probe.stdout);
    eprintln!("ffprobe output:\n{info}");
    assert!(info.contains("codec_name=prores"), "expected ProRes codec");
    assert!(
        info.contains("pix_fmt=yuva444p"),
        "expected yuva444p* pix_fmt (with alpha) in:\n{info}"
    );
    assert!(info.contains("width=320"));
    assert!(info.contains("height=240"));
}
