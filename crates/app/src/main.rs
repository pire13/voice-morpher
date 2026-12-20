use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

use anyhow::{anyhow, Result};
use clap::{Parser, Subcommand};
use dsp::{find_preset, VoiceProcessor, BUILT_IN_PRESETS};

#[derive(Parser)]
#[command(name = "voice-morpher", about = "Low-latency DSP voice morpher")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// List available voice presets.
    Presets,
    /// List audio input and output devices.
    Devices,
    /// Record mono WAV from an input device for offline testing.
    Record {
        /// Output WAV path.
        output: PathBuf,
        /// Duration in seconds.
        #[arg(long, default_value_t = 5.0)]
        seconds: f32,
        /// Substring of input device name (defaults to system default).
        #[arg(long)]
        input: Option<String>,
    },
    /// Render a WAV file through a preset.
    Render {
        /// Input WAV path.
        input: PathBuf,
        /// Preset name.
        #[arg(long, default_value = "giant")]
        preset: String,
        /// Output WAV path.
        #[arg(long)]
        out: PathBuf,
    },
    /// Play a WAV file through an output device.
    Play {
        /// Input WAV path.
        input: PathBuf,
        /// Substring of output device name (defaults to system default).
        #[arg(long)]
        output: Option<String>,
    },
    /// Run live low-latency passthrough (Ctrl+C to stop).
    Live {
        /// Preset name.
        #[arg(long, default_value = "cyborg")]
        preset: String,
        /// Substring of input device name (defaults to system default).
        #[arg(long)]
        input: Option<String>,
        /// Substring of output device name (e.g. "BlackHole 2ch" or "CABLE Input").
        #[arg(long)]
        output: Option<String>,
    },
    /// Benchmark DSP processing time against real-time block budget.
    Bench {
        /// Sample rate in Hz.
        #[arg(long, default_value_t = 48_000)]
        sample_rate: u32,
        /// Block size in samples.
        #[arg(long, default_value_t = 128)]
        block_size: usize,
        /// Number of blocks to process per preset.
        #[arg(long, default_value_t = 5_000)]
        blocks: usize,
    },
}

fn main() -> Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Command::Presets => {
            for p in BUILT_IN_PRESETS {
                println!("{:<10} {}", p.name, p.description);
            }
        }
        Command::Devices => {
            let devs = audio::list_devices()?;
            println!("Inputs:");
            for d in devs.inputs {
                println!("  - {d}");
            }
            println!("Outputs:");
            for d in devs.outputs {
                println!("  - {d}");
            }
        }
        Command::Record {
            output,
            seconds,
            input,
        } => {
            println!("Recording {seconds:.1}s to {}...", output.display());
            let (sr, frames) = audio::record_wav(&output, seconds, input.as_deref())?;
            println!("Saved {frames} samples @ {sr} Hz to {}", output.display());
        }
        Command::Render { input, preset, out } => {
            let p = find_preset(&preset).ok_or_else(|| anyhow!("unknown preset '{preset}'"))?;
            let (sr, frames, latency) = audio::render_wav(&input, &out, p)?;
            let lat_ms = latency as f32 * 1000.0 / sr as f32;
            println!(
                "Rendered {frames} samples @ {sr} Hz with '{}' (DSP latency ~{lat_ms:.1} ms) -> {}",
                p.name,
                out.display()
            );
        }
        Command::Play { input, output } => {
            println!("Playing {}...", input.display());
            audio::play_wav(&input, output.as_deref())?;
        }
        Command::Live {
            preset,
            input,
            output,
        } => {
            let p = find_preset(&preset).ok_or_else(|| anyhow!("unknown preset '{preset}'"))?;
            let running = Arc::new(AtomicBool::new(true));
            let flag = Arc::clone(&running);
            ctrlc::set_handler(move || {
                flag.store(false, Ordering::Relaxed);
            })?;

            println!(
                "Live mode active (preset: '{}'). Press Ctrl+C to stop.",
                p.name
            );
            let stats = audio::run_live(p, input.as_deref(), output.as_deref(), running)?;
            let lat_ms = stats.dsp_latency_samples as f32 * 1000.0 / stats.sample_rate as f32;
            println!(
                "Stopped. Rate: {} Hz, DSP latency: ~{lat_ms:.1} ms, Xruns: {}",
                stats.sample_rate, stats.xruns
            );
        }
        Command::Bench {
            sample_rate,
            block_size,
            blocks,
        } => {
            let budget_us = block_size as f64 * 1_000_000.0 / sample_rate as f64;
            println!(
                "Benchmarking {} blocks of {block_size} samples @ {sample_rate} Hz (budget: {budget_us:.1} us/block)",
                blocks
            );
            let mut block = vec![0.25_f32; block_size];
            for &p in BUILT_IN_PRESETS {
                let mut proc = VoiceProcessor::new(sample_rate as f32, p);
                let start = Instant::now();
                for _ in 0..blocks {
                    proc.process_block(&mut block);
                }
                let elapsed_us = start.elapsed().as_secs_f64() * 1_000_000.0;
                let per_block_us = elapsed_us / blocks as f64;
                let pct = per_block_us * 100.0 / budget_us;
                println!(
                    "  {:<10} {:>6.2} us/block  ({:>5.1}% of budget)",
                    p.name, per_block_us, pct
                );
            }
        }
    }

    Ok(())
}
