# voice-morpher

Low-latency cross-platform voice morpher (macOS + Windows) built in Rust. Uses classic real-time DSP (time-domain pitch shift, ring modulation, radio bandpass, drive/bitcrusher, soft limiter) instead of heavy AI models.

## Architecture
- `crates/dsp` — Pure real-time DSP engine, built-in presets, and soft clip limiter (zero audio I/O, reusable as a plugin later).
- `crates/audio` — Cross-platform `cpal` audio I/O (CoreAudio / WASAPI), WAV record/render/play, and lock-free live passthrough.
- `crates/app` — CLI binary (`voice-morpher`).

## Virtual Audio Routing Setup
- **macOS:** Install [BlackHole 2ch](https://existential.audio/blackhole/) (`brew install blackhole-2ch`). Select it as the output device for `voice-morpher live`, and select it as the microphone in Discord / your game.
- **Windows:** Install [VB-CABLE](https://vb-audio.com/Cable/). Select `CABLE Input` as the output device for `voice-morpher live`, and select `CABLE Output` as the microphone in Discord / your game.

## Usage
```bash
# List presets and audio devices
cargo run -p voice-morpher -- presets
cargo run -p voice-morpher -- devices

# Record -> render -> listen workflow (no virtual cable needed)
cargo run -p voice-morpher -- record --seconds 5 dry.wav
cargo run -p voice-morpher -- render dry.wav --preset giant --out giant.wav
cargo run -p voice-morpher -- play giant.wav

# Live passthrough (Ctrl+C to stop)
cargo run -p voice-morpher --release -- live --preset cyborg --output "BlackHole 2ch"

# Measure DSP processing time against real-time block budget
cargo run -p voice-morpher --release -- bench
```

## Testing & End-to-End Checklist
1. `cargo test --workspace -q` — deterministic DSP tests (no microphone required).
2. `cargo run -p voice-morpher --release -- bench` — verify DSP stays well below the 2.67 ms budget (128 samples @ 48 kHz).
3. Record a short voice sample and render/play each preset (`clean`, `giant`, `chipmunk`, `cyborg`, `alien`, `radio`, `demon`).
4. **macOS E2E:** `live` → BlackHole 2ch → Discord mic test.
5. **Windows E2E:** Download the Windows artifact from GitHub Actions → `live` → VB-CABLE → Discord mic test.

## License
MIT
