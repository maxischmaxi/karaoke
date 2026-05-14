use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, Result};
use indicatif::{MultiProgress, ProgressBar, ProgressStyle};
use tracing::info;

use crate::audio;
use crate::cache::ModelCache;
use crate::chunk;
use crate::cli::{Backend, Cli, Format};
use crate::encode::{Encoder, FfmpegEncoder};
use crate::render::{CaptionStyle, FrameRenderer};
use crate::transcribe::{Transcriber, openai::OpenAiBackend, parakeet::ParakeetBackend};

pub async fn run(cli: Cli) -> Result<()> {
    let width = cli.resolution.width;
    let height = cli.resolution.height;
    let fps = cli.fps;

    // Resolve the output format: explicit flag wins, otherwise infer from the
    // output file extension, falling back to MOV.
    let format = cli
        .format
        .or_else(|| Format::from_extension(&cli.output))
        .unwrap_or(Format::Mov);
    info!(
        output = %cli.output.display(),
        format = ?format,
        mux_audio = cli.mux_audio,
        "resolved output settings",
    );

    let mp = MultiProgress::new();

    // 1. Decode + resample audio.
    let input_path: PathBuf = cli.input.clone();
    let audio_pb = mp.add(ProgressBar::new_spinner());
    audio_pb.enable_steady_tick(Duration::from_millis(100));
    audio_pb.set_message(format!("decoding {}", input_path.display()));
    let audio = tokio::task::spawn_blocking(move || audio::load_for_asr(&input_path))
        .await
        .context("audio decode task panicked")??;
    let audio_duration_ms = audio.duration_ms();
    audio_pb.finish_with_message(format!("decoded {} ms of audio", audio_duration_ms));

    // 2. Build the transcription backend.
    let transcriber = build_transcriber(&cli).await?;
    info!(backend = transcriber.name(), "transcription backend ready");

    // 3. Transcribe → words.
    let trans_pb = mp.add(ProgressBar::new_spinner());
    trans_pb.enable_steady_tick(Duration::from_millis(100));
    trans_pb.set_message(format!("transcribing with {}", transcriber.name()));
    let words = transcriber
        .transcribe(audio, cli.language.as_deref())
        .await
        .context("transcription failed")?;
    trans_pb.finish_with_message(format!("transcribed {} words", words.len()));

    if words.is_empty() {
        anyhow::bail!("transcription returned no words — is the audio silent?");
    }

    // 4. Group words into 1-3-word display chunks.
    let chunks = chunk::group(words);
    info!(chunks = chunks.len(), "chunked words");

    // 5. Decide how much to render. Default to the longer of audio duration
    // and last chunk's display_end so trailing silence still gets blank frames.
    let last_chunk_end = chunks.last().map(|c| c.display_end_ms).unwrap_or(0);
    let total_ms = audio_duration_ms.max(last_chunk_end);
    let total_frames = ((total_ms as u64 * fps as u64) / 1000).max(1) as u64;

    // 6. Render + encode in a single blocking task — both are CPU-bound.
    let render_pb = mp.add(ProgressBar::new(total_frames));
    render_pb.set_style(
        ProgressStyle::default_bar()
            .template(
                "  {spinner:.green} rendering [{bar:40.cyan/blue}] {pos}/{len} frames ({percent}%) eta {eta}",
            )
            .unwrap()
            .progress_chars("=>-"),
    );

    let output = cli.output.clone();
    let audio_input = cli.mux_audio.then(|| cli.input.clone());
    let chunks_for_render = chunks;
    render_pb_run(render_pb.clone(), move |pb| {
        let style = CaptionStyle::tiktok(width, height);
        let mut renderer = FrameRenderer::new(width, height, style)?;
        let mut encoder = FfmpegEncoder::new(
            &output,
            format,
            width,
            height,
            fps,
            audio_input.as_deref(),
        )?;

        let mut buf: Vec<u8> = Vec::with_capacity((width as usize) * (height as usize) * 4);
        let mut chunk_idx = 0usize;
        for frame in 0..total_frames {
            let t_ms = (frame * 1000 / fps as u64) as u32;
            while chunk_idx < chunks_for_render.len()
                && chunks_for_render[chunk_idx].display_end_ms <= t_ms
            {
                chunk_idx += 1;
            }
            let active = if chunk_idx < chunks_for_render.len()
                && chunks_for_render[chunk_idx].display_start_ms <= t_ms
            {
                Some(&chunks_for_render[chunk_idx])
            } else {
                None
            };

            renderer.clear();
            if let Some(c) = active {
                renderer.render_caption(c, t_ms);
            }
            renderer.write_straight_rgba(&mut buf);
            encoder.write_frame(&buf)?;
            pb.inc(1);
        }
        encoder.finish()?;
        anyhow::Ok(())
    })
    .await?;

    render_pb.finish_with_message("done");
    info!("wrote {}", cli.output.display());
    Ok(())
}

async fn build_transcriber(cli: &Cli) -> Result<Transcriber> {
    match cli.backend {
        Backend::Parakeet => {
            let cache = ModelCache::new().context("initialise model cache")?;
            let backend = ParakeetBackend::new(&cli.parakeet_repo, &cache)
                .await
                .context("load Parakeet model")?;
            Ok(Transcriber::Parakeet(backend))
        }
        Backend::Openai => {
            let backend = OpenAiBackend::new(cli.openai_api_token.clone())
                .context("init OpenAI backend")?;
            Ok(Transcriber::OpenAi(backend))
        }
    }
}

/// Run a CPU-bound render closure on a blocking task while letting it report
/// progress via the shared [`ProgressBar`].
async fn render_pb_run<F>(pb: ProgressBar, f: F) -> Result<()>
where
    F: FnOnce(ProgressBar) -> Result<()> + Send + 'static,
{
    tokio::task::spawn_blocking(move || f(pb))
        .await
        .context("render task panicked")?
}
