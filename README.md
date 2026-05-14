# karaoke

Generate TikTok / Instagram-style **transparent karaoke caption videos** from an audio file. Words appear in sync with what's spoken — usually 1–3 words at a time, with the active word highlighted — over a fully transparent background, so you can drop the output into Premiere, DaVinci Resolve, Final Cut, CapCut Desktop, etc. as an overlay.

## What you get

A single video file (`.mov` ProRes 4444 + alpha by default) containing only the moving captions; the rest is transparent.

```
audio.mp3 ──►  ┌─────────────┐  ──►  ┌──────────────┐  ──►  out.mov
               │ speech-to-  │       │ word-grouped │       (ProRes 4444
               │ text +      │       │ frames over  │        + alpha,
               │ word-times  │       │ transparent  │        drop into any
               └─────────────┘       │ background   │        video editor)
                                     └──────────────┘
```

## Quick start — Docker (recommended)

```bash
docker run --rm \
  -v karaoke-cache:/cache \
  -v "$PWD":/work \
  ghcr.io/YOUR-USER/karaoke:latest \
  input.mp3 -r 1080x1920 -o out.mov --language de
```

The named `karaoke-cache` volume persists the speech-to-text model across runs — the first run downloads ~2.5 GB of Parakeet weights from Hugging Face; subsequent runs are instant.

For an English video, omit `--language` (Parakeet v3 auto-detects 25 European languages including German, French, Italian, Spanish, Dutch, …).

## Quick start — local build

Requirements:

- Rust `1.85+` (`rustup toolchain install stable`)
- `ffmpeg` in `$PATH` (Debian/Ubuntu: `apt install ffmpeg`; macOS: `brew install ffmpeg`)
- ~3 GB free disk for the Parakeet model on first run

```bash
git clone https://github.com/YOUR-USER/karaoke
cd karaoke
cargo build --release
./target/release/karaoke input.mp3 -r 1080x1920 -o out.mov
```

## Usage

```
karaoke [OPTIONS] --resolution <WxH> <INPUT>

Arguments:
  <INPUT>                          Input audio file (wav/mp3/m4a/flac/ogg/...)

Options:
  -o, --output <PATH>              Output video file [default: out.mov].
                                   Format inferred from the extension if
                                   --format is not given.
  -r, --resolution <WxH>           Target resolution, e.g. 1080x1920
      --format <FORMAT>            mov | webm. Optional — derived from the
                                   output extension otherwise; falls back to mov.
      --mux-audio                  Embed the original input audio into the
                                   output for a self-contained preview.
      --backend <BACKEND>          parakeet | openai  [default: parakeet]
      --language <LANG>            ISO 639-1 (e.g. de, en, fr); auto-detect if omitted
      --fps <FPS>                  Frames per second [default: 30]
      --style <PRESET>             Caption style preset [default: tiktok]
      --parakeet-repo <REPO>       HuggingFace repo [default: istupakov/parakeet-tdt-0.6b-v3-onnx]
      --openai-api-token <TOKEN>   Falls back to OPENAI_API_TOKEN env var
  -h, --help
  -V, --version
```

### Verifying the output quickly

Add `--mux-audio` to embed the input audio into the output video — handy for previewing the result in any player without first compositing in an editor:

```bash
karaoke voice.m4a -r 1080x1920 -o preview.mov --mux-audio
```

The default (no flag) keeps the output as a pure transparent overlay, which is what you want for the actual production pass.

### Output formats

| `--format` | Container | Codec        | Alpha | Notes                                                 |
|------------|-----------|--------------|-------|-------------------------------------------------------|
| `mov`      | QuickTime | ProRes 4444  | yes   | Best editor compatibility. Larger files (~100 MB/min). |
| `webm`     | WebM      | VP9 + alpha  | yes   | Smaller files, works in browsers. Less editor support. |

`.mov` is the safe default for video editing workflows. Switch by either writing `-o out.webm` (the extension is enough — `--format` is inferred) or by passing `--format webm` explicitly.

### Caption style

The default `tiktok` preset:

- White fill, black outline, soft drop shadow
- Yellow highlight on the currently-spoken word
- Centered horizontally, ~75 % down vertically
- Font size scales with output height

See `src/render/style.rs` for the parameters.

## Backends

| Backend    | Status     | Notes                                                              |
|------------|------------|--------------------------------------------------------------------|
| `parakeet` | shipping   | Local ONNX inference. Downloads ~2.5 GB on first run. Multilingual. |
| `openai`   | stub       | Token plumbing validates; actual API call lands in v1.1.            |

The architecture is trait-based — adding more remote APIs (e.g. AssemblyAI, Deepgram) is a one-file change.

## Where models are cached

| OS      | Path                                                       |
|---------|------------------------------------------------------------|
| Linux   | `~/.cache/karaoke/hf/`                                      |
| macOS   | `~/Library/Caches/dev.karaoke.karaoke/hf/`                  |
| Windows | `%LOCALAPPDATA%\karaoke\karaoke\cache\hf\`                  |

Override the root with `KARAOKE_CACHE_DIR=/some/path`.

## Long-audio handling

Parakeet TDT has a single-pass length limit (~4–5 min). For longer audio, the tool automatically chunks the input into 60-second windows with 3-second overlap and stitches per-window word lists back together, deduplicating words that appear in both windows of an overlap. Songs (3–4 min) usually fit a single pass.

## Examples

```bash
# Vertical TikTok / Reels format from a German voice memo
karaoke recording.m4a -r 1080x1920 --language de

# Horizontal 16:9 web-friendly WebM (format inferred from .webm)
karaoke podcast.mp3 -r 1920x1080 -o overlay.webm

# Quick verification pass: produces a self-contained playable preview
karaoke recording.m4a -r 1080x1920 -o preview.mov --mux-audio

# Pin to a specific Parakeet revision (e.g. for reproducibility)
karaoke audio.wav -r 1080x1920 \
    --parakeet-repo istupakov/parakeet-tdt-0.6b-v3-onnx
```

## License

Dual-licensed under either [MIT](./LICENSE-MIT) or [Apache 2.0](./LICENSE-APACHE) at your option.
