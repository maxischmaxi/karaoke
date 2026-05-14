use std::io::{ErrorKind, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};

use tracing::debug;

use super::{EncodeError, Encoder};
use crate::cli::Format;

/// FFmpeg subprocess that consumes raw RGBA frames over stdin and writes a
/// video file with alpha channel.
pub struct FfmpegEncoder {
    child: Child,
    stdin: Option<ChildStdin>,
    expected_frame_bytes: usize,
}

impl FfmpegEncoder {
    pub fn new(
        output: &Path,
        format: Format,
        width: u32,
        height: u32,
        fps: u32,
        audio_input: Option<&Path>,
    ) -> Result<Self, EncodeError> {
        let mut cmd = Command::new("ffmpeg");
        cmd.arg("-hide_banner")
            .arg("-loglevel")
            .arg("warning")
            .arg("-y")
            // input 0: raw RGBA video from stdin
            .arg("-f")
            .arg("rawvideo")
            .arg("-pix_fmt")
            .arg("rgba")
            .arg("-s")
            .arg(format!("{width}x{height}"))
            .arg("-r")
            .arg(fps.to_string())
            .arg("-i")
            .arg("-");

        // Optional input 1: original audio for muxing.
        if let Some(audio) = audio_input {
            cmd.arg("-i").arg(audio);
        }

        match format {
            Format::Mov => {
                // ProRes 4444 with alpha, plus the well-known FCP/Resolve
                // alpha-channel compatibility flags.
                cmd.arg("-c:v")
                    .arg("prores_ks")
                    .arg("-profile:v")
                    .arg("4444")
                    .arg("-pix_fmt")
                    .arg("yuva444p10le")
                    .arg("-vendor")
                    .arg("apl0")
                    .arg("-bits_per_mb")
                    .arg("8000");
            }
            Format::Webm => {
                cmd.arg("-c:v")
                    .arg("libvpx-vp9")
                    .arg("-pix_fmt")
                    .arg("yuva420p")
                    .arg("-auto-alt-ref")
                    .arg("0")
                    .arg("-b:v")
                    .arg("2M");
            }
        }

        if audio_input.is_some() {
            // Re-encode audio with a container-appropriate codec so we don't
            // depend on the input's stream being compatible.
            match format {
                Format::Mov => cmd.arg("-c:a").arg("aac").arg("-b:a").arg("192k"),
                Format::Webm => cmd.arg("-c:a").arg("libopus").arg("-b:a").arg("128k"),
            };
            // Map first video stream from stdin, first audio stream from file.
            cmd.arg("-map").arg("0:v:0").arg("-map").arg("1:a:0");
            // Stop when video ends — caption track is the canonical length.
            cmd.arg("-shortest");
        } else {
            cmd.arg("-an");
        }

        cmd.arg(output);
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::inherit());

        debug!(?cmd, "spawning ffmpeg");
        let mut child = cmd.spawn().map_err(EncodeError::Io)?;
        let stdin = child.stdin.take();
        Ok(Self {
            child,
            stdin,
            expected_frame_bytes: (width as usize) * (height as usize) * 4,
        })
    }
}

impl Encoder for FfmpegEncoder {
    fn write_frame(&mut self, rgba: &[u8]) -> Result<(), EncodeError> {
        if rgba.len() != self.expected_frame_bytes {
            return Err(EncodeError::FrameSize {
                expected: self.expected_frame_bytes,
                got: rgba.len(),
            });
        }
        let stdin = self.stdin.as_mut().ok_or(EncodeError::PipeClosed)?;
        match stdin.write_all(rgba) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == ErrorKind::BrokenPipe => Err(EncodeError::PipeClosed),
            Err(e) => Err(EncodeError::Io(e)),
        }
    }

    fn finish(mut self) -> Result<(), EncodeError> {
        // Close stdin so ffmpeg drains and finalises the container.
        drop(self.stdin.take());
        let status = self.child.wait()?;
        if status.success() {
            Ok(())
        } else if let Some(code) = status.code() {
            Err(EncodeError::NonZeroExit(code))
        } else {
            Err(EncodeError::KilledBySignal)
        }
    }
}
