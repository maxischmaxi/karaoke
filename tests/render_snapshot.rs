//! Renders a single karaoke caption frame and dumps it as PNG.
//!
//! Inspect the output manually: `target/render_snapshot.png` should show
//! white text with black outline, a yellow active word, and a soft drop shadow
//! on a fully transparent background.

use std::path::PathBuf;

use karaoke::chunk::Chunk;
use karaoke::render::{CaptionStyle, FrameRenderer};
use karaoke::transcribe::TimedWord;

fn w(text: &str, s: u32, e: u32) -> TimedWord {
    TimedWord {
        text: text.into(),
        start_ms: s,
        end_ms: e,
    }
}

#[test]
fn long_word_does_not_clip_off_left() {
    // A very long compound German word at 1080x1920 — without auto-shrink
    // the natural width is much wider than the frame and the left edge
    // would clip off-screen.
    let (width, height) = (1080u32, 1920u32);
    let style = CaptionStyle::tiktok(width, height);
    let mut renderer = FrameRenderer::new(width, height, style).expect("renderer");

    let chunk = Chunk {
        words: vec![w("Donaudampfschifffahrtsgesellschaftskapitän", 0, 2_000)],
        display_start_ms: 0,
        display_end_ms: 2_100,
    };

    renderer.clear();
    renderer.render_caption(&chunk, 1_000);

    let bytes = renderer.rgba_bytes();
    let sample = |x: u32, y: u32| {
        let i = ((y * width + x) * 4) as usize;
        bytes[i + 3]
    };

    // Strip just inside the left margin and just inside the right margin —
    // both must be transparent (text neither overruns nor clips into a tiny
    // strip).
    for y_band in [(height as f32 * 0.7) as u32..=(height as f32 * 0.8) as u32].into_iter() {
        for y in y_band {
            assert_eq!(sample(2, y), 0, "left edge x=2 y={y} should be transparent");
            assert_eq!(
                sample(width - 3, y),
                0,
                "right edge x={} y={y} should be transparent",
                width - 3
            );
        }
    }

    // And the word must actually be visible somewhere in the caption band.
    let mut painted = 0usize;
    for y in (height as f32 * 0.7) as u32..(height as f32 * 0.8) as u32 {
        for x in 0..width {
            if sample(x, y) > 0 {
                painted += 1;
            }
        }
    }
    assert!(painted > 5_000, "expected long word visible, got {painted} painted px");

    let out_path = std::env::var_os("CARGO_TARGET_TMPDIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("target"))
        .join("render_long_word.png");
    if let Some(parent) = out_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    renderer.pixmap().save_png(&out_path).expect("save_png failed");
    eprintln!("snapshot written to {}", out_path.display());
}

#[test]
fn renders_caption_frame_to_png() {
    let (width, height) = (1080u32, 1920u32);
    let style = CaptionStyle::tiktok(width, height);
    let mut renderer = FrameRenderer::new(width, height, style).expect("renderer");

    let chunk = Chunk {
        words: vec![
            w("Hallo", 1_000, 1_300),
            w("liebe", 1_320, 1_600),
            w("Welt", 1_620, 1_900),
        ],
        display_start_ms: 950,
        display_end_ms: 2_000,
    };

    renderer.clear();
    // Time during the middle word — that one should be highlighted.
    renderer.render_caption(&chunk, 1_400);

    let bytes = renderer.rgba_bytes();
    assert_eq!(bytes.len(), (width * height * 4) as usize);

    // At least some pixels must have been touched.
    let painted_alpha: usize = bytes.chunks_exact(4).filter(|p| p[3] > 0).count();
    assert!(
        painted_alpha > 1_000,
        "expected painted pixels > 1000, got {painted_alpha} (font missing?)"
    );

    // Background must remain transparent in regions far from the caption.
    let sample = |x: u32, y: u32| {
        let i = ((y * width + x) * 4) as usize;
        bytes[i + 3]
    };
    assert_eq!(sample(10, 10), 0, "top-left corner should be transparent");
    assert_eq!(sample(width - 10, 10), 0, "top-right should be transparent");
    assert_eq!(sample(10, 200), 0, "upper-left mid should be transparent");
    assert_eq!(
        sample(width / 2, height / 4),
        0,
        "above caption should be transparent"
    );

    let out_path: PathBuf = std::env::var_os("CARGO_TARGET_TMPDIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("target"))
        .join("render_snapshot.png");
    if let Some(parent) = out_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    renderer
        .pixmap()
        .save_png(&out_path)
        .expect("save_png failed");
    eprintln!("snapshot written to {}", out_path.display());
}
