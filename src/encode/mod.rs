use thiserror::Error;

pub mod ffmpeg;
pub use ffmpeg::FfmpegEncoder;

#[derive(Debug, Error)]
pub enum EncodeError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("frame size mismatch: expected {expected} bytes, got {got}")]
    FrameSize { expected: usize, got: usize },
    #[error("ffmpeg pipe closed unexpectedly")]
    PipeClosed,
    #[error("ffmpeg exited with status code {0}")]
    NonZeroExit(i32),
    #[error("ffmpeg was killed by signal")]
    KilledBySignal,
}

/// A sink that accepts straight (non-premultiplied) RGBA8 frames and writes a
/// video file.
pub trait Encoder {
    fn write_frame(&mut self, rgba: &[u8]) -> Result<(), EncodeError>;
    fn finish(self) -> Result<(), EncodeError>;
}
