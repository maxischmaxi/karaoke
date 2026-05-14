use clap::{Parser, ValueEnum};
use std::path::PathBuf;
use std::str::FromStr;

#[derive(Debug, Clone, Copy, ValueEnum, PartialEq, Eq)]
pub enum Backend {
    Parakeet,
    Openai,
}

#[derive(Debug, Clone, Copy, ValueEnum, PartialEq, Eq)]
pub enum Format {
    /// QuickTime MOV with ProRes 4444 + alpha (yuva444p10le)
    Mov,
    /// WebM with VP9 + alpha (yuva420p)
    Webm,
}

impl Format {
    /// Derive an output format from a file extension. Returns `None` for
    /// unrecognised extensions — callers fall back to a sensible default.
    pub fn from_extension(path: &std::path::Path) -> Option<Self> {
        match path
            .extension()
            .and_then(|s| s.to_str())?
            .to_ascii_lowercase()
            .as_str()
        {
            "mov" => Some(Format::Mov),
            "webm" => Some(Format::Webm),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Resolution {
    pub width: u32,
    pub height: u32,
}

impl FromStr for Resolution {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let (w, h) = s
            .split_once(|c: char| c == 'x' || c == 'X')
            .ok_or_else(|| format!("expected WxH, got `{s}`"))?;
        let width: u32 = w
            .trim()
            .parse()
            .map_err(|e: std::num::ParseIntError| format!("width: {e}"))?;
        let height: u32 = h
            .trim()
            .parse()
            .map_err(|e: std::num::ParseIntError| format!("height: {e}"))?;
        if width == 0 || height == 0 {
            return Err("resolution dimensions must be > 0".into());
        }
        Ok(Self { width, height })
    }
}

#[derive(Debug, Parser)]
#[command(
    name = "karaoke",
    version,
    about = "Generate TikTok-style transparent karaoke caption videos from audio"
)]
pub struct Cli {
    /// Path to the input audio file (wav, mp3, m4a, flac, ogg, ...)
    pub input: PathBuf,

    /// Output video file. Format inferred from the extension if `--format`
    /// is not given (.mov → ProRes 4444, .webm → VP9 with alpha).
    #[arg(short, long, default_value = "out.mov")]
    pub output: PathBuf,

    /// Target resolution as WxH, e.g. 1080x1920
    #[arg(short, long, value_parser = clap::value_parser!(Resolution))]
    pub resolution: Resolution,

    /// Output container & codec. If omitted, derived from the output file
    /// extension; falls back to `mov`.
    #[arg(long, value_enum)]
    pub format: Option<Format>,

    /// Mux the original input audio into the output video. Useful for quick
    /// verification — produces a self-contained preview without an editor.
    #[arg(long)]
    pub mux_audio: bool,

    /// Speech-to-text backend
    #[arg(long, value_enum, default_value_t = Backend::Parakeet)]
    pub backend: Backend,

    /// ISO 639-1 language code (e.g. en, de). Defaults to autodetect when supported.
    #[arg(long)]
    pub language: Option<String>,

    /// Frames per second of the output video
    #[arg(long, default_value_t = 30)]
    pub fps: u32,

    /// Caption style preset
    #[arg(long, default_value = "tiktok")]
    pub style: String,

    /// HuggingFace repository for the Parakeet model
    #[arg(long, default_value = "istupakov/parakeet-tdt-0.6b-v3-onnx")]
    pub parakeet_repo: String,

    /// OpenAI API token (falls back to OPENAI_API_TOKEN env var)
    #[arg(long, env = "OPENAI_API_TOKEN", hide_env_values = true)]
    pub openai_api_token: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolution_parses() {
        let r: Resolution = "1080x1920".parse().unwrap();
        assert_eq!((r.width, r.height), (1080, 1920));
    }

    #[test]
    fn resolution_accepts_capital_x() {
        let r: Resolution = "640X480".parse().unwrap();
        assert_eq!((r.width, r.height), (640, 480));
    }

    #[test]
    fn resolution_rejects_zero() {
        assert!("0x100".parse::<Resolution>().is_err());
        assert!("100x0".parse::<Resolution>().is_err());
    }

    #[test]
    fn resolution_rejects_garbage() {
        assert!("foo".parse::<Resolution>().is_err());
        assert!("100".parse::<Resolution>().is_err());
    }

    #[test]
    fn format_from_extension() {
        use std::path::Path;
        assert_eq!(Format::from_extension(Path::new("out.mov")), Some(Format::Mov));
        assert_eq!(Format::from_extension(Path::new("OUT.MOV")), Some(Format::Mov));
        assert_eq!(Format::from_extension(Path::new("clip.webm")), Some(Format::Webm));
        assert_eq!(Format::from_extension(Path::new("clip.WebM")), Some(Format::Webm));
        assert_eq!(Format::from_extension(Path::new("clip.mp4")), None);
        assert_eq!(Format::from_extension(Path::new("noextension")), None);
    }
}
