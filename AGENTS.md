# AGENTS.md

Low-latency cross-platform voice morpher (macOS + Windows) in Rust.

## Layout
- `crates/dsp` — Pure real-time DSP engine, presets, soft limiter (no I/O, no heavy deps).
- `crates/audio` — `cpal` I/O, WAV record/render/play, lock-free live passthrough.
- `crates/app` — CLI binary (`voice-morpher`).
- `.github/workflows/ci.yml` — Test + build on macOS and Windows.

## Commands (keep output short)
- Check: `cargo check --workspace --message-format=short`
- Test: `cargo test --workspace -q`
- Bench DSP budget: `cargo run -p voice-morpher --release -- bench`
- Format check: `cargo fmt --check`

## Real-time audio rules
- Zero heap allocations in `dsp` `process*` / `audio` callbacks.
- No mutexes, blocking calls, file I/O, or `println!` in audio callbacks.
- Always end the DSP chain with the soft limiter (`|sample| <= 1.0`).
- Keep `crates/dsp` I/O-free so it can later wrap into VST3/CLAP.

## Testing rules
- Every new effect/preset must pass the unit tests in `crates/dsp` (no NaN/Inf, bounded output, length preserved).
- Keep unit tests deterministic and microphone-free.

## Git rules
- One logical completed change per commit.
- Commit author: `pire13 <j@itp.li>`.
