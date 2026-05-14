use std::fs::File;
use std::path::Path;

use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::DecoderOptions;
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use thiserror::Error;

pub mod waveform;
pub use waveform::AudioPcm;

pub const TARGET_RATE: u32 = 16_000;

#[derive(Debug, Error)]
pub enum AudioError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("decode error: {0}")]
    Symphonia(#[from] SymphoniaError),
    #[error("no default audio track found in `{0}`")]
    NoTrack(String),
    #[error("track has no sample rate metadata")]
    MissingSampleRate,
    #[error("resampler error: {0}")]
    Resampler(String),
}

/// Load an audio file and return mono f32 PCM at [`TARGET_RATE`] (16 kHz).
pub fn load_for_asr(path: &Path) -> Result<AudioPcm, AudioError> {
    let raw = decode_audio(path)?;
    let mono = to_mono(raw);
    resample(mono, TARGET_RATE)
}

struct RawPcm {
    samples_per_channel: Vec<Vec<f32>>,
    sample_rate: u32,
}

fn decode_audio(path: &Path) -> Result<RawPcm, AudioError> {
    let file = File::open(path)?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());

    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|s| s.to_str()) {
        hint.with_extension(ext);
    }

    let probed = symphonia::default::get_probe().format(
        &hint,
        mss,
        &FormatOptions::default(),
        &MetadataOptions::default(),
    )?;
    let mut format = probed.format;

    let (track_id, codec_params) = {
        let track = format
            .default_track()
            .ok_or_else(|| AudioError::NoTrack(path.display().to_string()))?;
        (track.id, track.codec_params.clone())
    };
    let sample_rate = codec_params
        .sample_rate
        .ok_or(AudioError::MissingSampleRate)?;
    let channels = codec_params
        .channels
        .map(|c| c.count())
        .unwrap_or(1)
        .max(1);

    let mut decoder = symphonia::default::get_codecs()
        .make(&codec_params, &DecoderOptions::default())?;

    let mut samples_per_channel: Vec<Vec<f32>> = vec![Vec::new(); channels];

    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(SymphoniaError::IoError(e))
                if e.kind() == std::io::ErrorKind::UnexpectedEof =>
            {
                break;
            }
            Err(SymphoniaError::ResetRequired) => {
                // Stream reset (e.g. chained OGG): re-create decoder, continue.
                decoder = symphonia::default::get_codecs()
                    .make(&codec_params, &DecoderOptions::default())?;
                continue;
            }
            Err(e) => return Err(e.into()),
        };
        if packet.track_id() != track_id {
            continue;
        }
        let decoded = decoder.decode(&packet)?;
        let spec = *decoded.spec();
        let mut buf = SampleBuffer::<f32>::new(decoded.capacity() as u64, spec);
        buf.copy_interleaved_ref(decoded);
        let interleaved = buf.samples();
        let frames = interleaved.len() / channels;
        for frame in 0..frames {
            for ch in 0..channels {
                samples_per_channel[ch].push(interleaved[frame * channels + ch]);
            }
        }
    }

    Ok(RawPcm {
        samples_per_channel,
        sample_rate,
    })
}

fn to_mono(raw: RawPcm) -> AudioPcm {
    let channels = raw.samples_per_channel.len();
    if channels == 1 {
        return AudioPcm {
            samples: raw.samples_per_channel.into_iter().next().unwrap_or_default(),
            sample_rate: raw.sample_rate,
        };
    }
    let frames = raw.samples_per_channel[0].len();
    let mut mono = Vec::with_capacity(frames);
    let inv = 1.0 / channels as f32;
    for i in 0..frames {
        let mut sum = 0.0_f32;
        for ch in &raw.samples_per_channel {
            sum += ch.get(i).copied().unwrap_or(0.0);
        }
        mono.push(sum * inv);
    }
    AudioPcm {
        samples: mono,
        sample_rate: raw.sample_rate,
    }
}

fn resample(input: AudioPcm, target_rate: u32) -> Result<AudioPcm, AudioError> {
    if input.sample_rate == target_rate || input.samples.is_empty() {
        return Ok(AudioPcm {
            samples: input.samples,
            sample_rate: target_rate,
        });
    }

    use rubato::{FftFixedIn, Resampler};

    const CHUNK_IN: usize = 4096;

    let mut resampler = FftFixedIn::<f32>::new(
        input.sample_rate as usize,
        target_rate as usize,
        CHUNK_IN,
        2,
        1,
    )
    .map_err(|e| AudioError::Resampler(format!("{e}")))?;

    let mut out: Vec<f32> = Vec::with_capacity(
        input.samples.len() * target_rate as usize / input.sample_rate as usize + CHUNK_IN,
    );
    let mut pos = 0;
    while pos + CHUNK_IN <= input.samples.len() {
        let block = &input.samples[pos..pos + CHUNK_IN];
        let waves_in: Vec<&[f32]> = vec![block];
        let waves_out = resampler
            .process(&waves_in, None)
            .map_err(|e| AudioError::Resampler(format!("{e}")))?;
        out.extend_from_slice(&waves_out[0]);
        pos += CHUNK_IN;
    }
    if pos < input.samples.len() {
        let tail = &input.samples[pos..];
        let waves_in: Vec<&[f32]> = vec![tail];
        let waves_out = resampler
            .process_partial(Some(&waves_in), None)
            .map_err(|e| AudioError::Resampler(format!("{e}")))?;
        out.extend_from_slice(&waves_out[0]);
    } else {
        // Flush any internal state with an empty partial.
        let waves_in: Vec<&[f32]> = vec![&[]];
        if let Ok(waves_out) = resampler.process_partial(Some(&waves_in), None) {
            out.extend_from_slice(&waves_out[0]);
        }
    }

    Ok(AudioPcm {
        samples: out,
        sample_rate: target_rate,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resample_passthrough_same_rate() {
        let input = AudioPcm {
            samples: vec![1.0, 2.0, 3.0],
            sample_rate: 16_000,
        };
        let out = resample(input, 16_000).unwrap();
        assert_eq!(out.sample_rate, 16_000);
        assert_eq!(out.samples, vec![1.0, 2.0, 3.0]);
    }

    #[test]
    fn resample_44k_to_16k_length() {
        // ~1 s of 440 Hz sine at 44.1 kHz → expect ~16k samples at 16 kHz
        let in_rate = 44_100u32;
        let n = in_rate as usize;
        let input: Vec<f32> = (0..n)
            .map(|i| (i as f32 * 2.0 * std::f32::consts::PI * 440.0 / in_rate as f32).sin())
            .collect();
        let pcm = AudioPcm {
            samples: input,
            sample_rate: in_rate,
        };
        let out = resample(pcm, 16_000).unwrap();
        assert_eq!(out.sample_rate, 16_000);
        let diff = (out.samples.len() as i64 - 16_000).unsigned_abs();
        assert!(
            diff < 200,
            "got {} samples, expected ~16000",
            out.samples.len()
        );
    }

    #[test]
    fn mono_passthrough() {
        let raw = RawPcm {
            samples_per_channel: vec![vec![1.0, 2.0, 3.0]],
            sample_rate: 8_000,
        };
        let out = to_mono(raw);
        assert_eq!(out.samples, vec![1.0, 2.0, 3.0]);
        assert_eq!(out.sample_rate, 8_000);
    }

    #[test]
    fn stereo_to_mono_averages() {
        let raw = RawPcm {
            samples_per_channel: vec![vec![1.0, 0.0], vec![0.0, 1.0]],
            sample_rate: 8_000,
        };
        let out = to_mono(raw);
        assert_eq!(out.samples, vec![0.5, 0.5]);
    }
}
