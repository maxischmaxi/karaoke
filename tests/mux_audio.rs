//! Render+encode with audio muxing: confirm the resulting MOV contains both
//! a ProRes-with-alpha video stream and an AAC audio stream.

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

fn w(text: &str, s: u32, e: u32) -> TimedWord {
    TimedWord {
        text: text.into(),
        start_ms: s,
        end_ms: e,
    }
}

#[test]
fn muxes_audio_into_output_mov() {
    if !have_tool("ffmpeg") || !have_tool("ffprobe") {
        eprintln!("skipping: ffmpeg/ffprobe unavailable");
        return;
    }

    let tmp = tempfile::tempdir().unwrap();
    // Generate a 2-second sine tone fixture with ffmpeg.
    let audio: PathBuf = tmp.path().join("tone.wav");
    let status = Command::new("ffmpeg")
        .args([
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=2.0:sample_rate=44100",
            "-ac",
            "1",
        ])
        .arg(&audio)
        .status()
        .expect("ffmpeg sine");
    assert!(status.success(), "ffmpeg fixture failed");

    // Render a short caption track and mux the tone into it.
    let words = vec![
        w("Test", 0, 400),
        w("audio", 420, 900),
        w("mux", 920, 1_400),
    ];
    let chunks = chunk::group(words);

    let (width, height, fps) = (480u32, 270u32, 24u32);
    let total_ms = 2_000u32; // match the audio length
    let total_frames = (total_ms as u64 * fps as u64 / 1000) as u32;

    let out: PathBuf = tmp.path().join("muxed.mov");
    let style = CaptionStyle::tiktok(width, height);
    let mut renderer = FrameRenderer::new(width, height, style).unwrap();
    let mut encoder =
        FfmpegEncoder::new(&out, Format::Mov, width, height, fps, Some(&audio)).unwrap();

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

    let probe = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "stream=codec_type,codec_name,pix_fmt",
            "-of",
            "default=noprint_wrappers=1",
        ])
        .arg(&out)
        .output()
        .unwrap();
    let info = String::from_utf8_lossy(&probe.stdout);
    eprintln!("ffprobe:\n{info}");
    assert!(info.contains("codec_type=video"));
    assert!(info.contains("codec_type=audio"), "audio stream missing");
    assert!(info.contains("codec_name=prores"));
    assert!(info.contains("codec_name=aac"));
    assert!(info.contains("pix_fmt=yuva444p"), "alpha lost when muxing");
}
