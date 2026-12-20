use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{anyhow, Context, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Device, SampleFormat, StreamConfig};
use dsp::{Preset, VoiceProcessor};
use hound::{SampleFormat as WavSampleFormat, WavReader, WavSpec, WavWriter};
use ringbuf::traits::{Consumer, Producer, Split};
use ringbuf::HeapRb;

pub struct DeviceList {
    pub inputs: Vec<String>,
    pub outputs: Vec<String>,
}

pub fn list_devices() -> Result<DeviceList> {
    let host = cpal::default_host();
    let inputs = host
        .input_devices()?
        .filter_map(|d| d.name().ok())
        .collect();
    let outputs = host
        .output_devices()?
        .filter_map(|d| d.name().ok())
        .collect();
    Ok(DeviceList { inputs, outputs })
}

fn pick_input_device(name_substr: Option<&str>) -> Result<Device> {
    let host = cpal::default_host();
    if let Some(needle) = name_substr {
        let needle_lc = needle.to_lowercase();
        for dev in host.input_devices()? {
            if let Ok(name) = dev.name() {
                if name.to_lowercase().contains(&needle_lc) {
                    return Ok(dev);
                }
            }
        }
        return Err(anyhow!("input device matching '{needle}' not found"));
    }
    host.default_input_device()
        .ok_or_else(|| anyhow!("no default input device available"))
}

fn pick_output_device(name_substr: Option<&str>) -> Result<Device> {
    let host = cpal::default_host();
    if let Some(needle) = name_substr {
        let needle_lc = needle.to_lowercase();
        for dev in host.output_devices()? {
            if let Ok(name) = dev.name() {
                if name.to_lowercase().contains(&needle_lc) {
                    return Ok(dev);
                }
            }
        }
        return Err(anyhow!("output device matching '{needle}' not found"));
    }
    host.default_output_device()
        .ok_or_else(|| anyhow!("no default output device available"))
}

pub fn read_wav_mono(path: &Path) -> Result<(Vec<f32>, u32)> {
    let mut reader =
        WavReader::open(path).with_context(|| format!("failed to open {}", path.display()))?;
    let spec = reader.spec();
    let channels = spec.channels as usize;
    if channels == 0 {
        return Err(anyhow!("WAV file has 0 channels"));
    }

    let interleaved: Vec<f32> = match spec.sample_format {
        WavSampleFormat::Float => reader
            .samples::<f32>()
            .collect::<std::result::Result<Vec<_>, _>>()?,
        WavSampleFormat::Int => {
            let max_val = (1_i64 << (spec.bits_per_sample - 1)) as f32;
            reader
                .samples::<i32>()
                .map(|s| s.map(|v| v as f32 / max_val))
                .collect::<std::result::Result<Vec<_>, _>>()?
        }
    };

    let mono: Vec<f32> = interleaved
        .chunks_exact(channels)
        .map(|frame| frame.iter().sum::<f32>() / channels as f32)
        .collect();

    Ok((mono, spec.sample_rate))
}

pub fn write_wav_mono(path: &Path, samples: &[f32], sample_rate: u32) -> Result<()> {
    let spec = WavSpec {
        channels: 1,
        sample_rate,
        bits_per_sample: 32,
        sample_format: WavSampleFormat::Float,
    };
    let mut writer = WavWriter::create(path, spec)
        .with_context(|| format!("failed to create {}", path.display()))?;
    for &s in samples {
        writer.write_sample(s)?;
    }
    writer.finalize()?;
    Ok(())
}

pub fn render_wav(input: &Path, output: &Path, preset: Preset) -> Result<(u32, usize, usize)> {
    let (mut mono, sr) = read_wav_mono(input)?;
    let mut proc = VoiceProcessor::new(sr as f32, preset);
    let latency = proc.latency_samples();
    proc.process_block(&mut mono);
    write_wav_mono(output, &mono, sr)?;
    Ok((sr, mono.len(), latency))
}

pub fn record_wav(output: &Path, seconds: f32, input_name: Option<&str>) -> Result<(u32, usize)> {
    let device = pick_input_device(input_name)?;
    let supported = device.default_input_config()?;
    let sr = supported.sample_rate().0;
    let channels = supported.channels() as usize;
    let config: StreamConfig = supported.clone().into();
    let sample_format = supported.sample_format();

    let target_samples = (sr as f32 * seconds.max(0.1)) as usize;
    let recorded = Arc::new(Mutex::new(Vec::<f32>::with_capacity(target_samples)));
    let recorded_cb = Arc::clone(&recorded);
    let err_fn = |err| eprintln!("audio input error: {err}");

    let stream = match sample_format {
        SampleFormat::F32 => device.build_input_stream(
            &config,
            move |data: &[f32], _| {
                if let Ok(mut buf) = recorded_cb.try_lock() {
                    for frame in data.chunks_exact(channels) {
                        if buf.len() >= target_samples {
                            break;
                        }
                        let mono = frame.iter().sum::<f32>() / channels as f32;
                        buf.push(mono);
                    }
                }
            },
            err_fn,
            None,
        )?,
        SampleFormat::I16 => device.build_input_stream(
            &config,
            move |data: &[i16], _| {
                if let Ok(mut buf) = recorded_cb.try_lock() {
                    for frame in data.chunks_exact(channels) {
                        if buf.len() >= target_samples {
                            break;
                        }
                        let mono = frame
                            .iter()
                            .map(|&s| s as f32 / i16::MAX as f32)
                            .sum::<f32>()
                            / channels as f32;
                        buf.push(mono);
                    }
                }
            },
            err_fn,
            None,
        )?,
        SampleFormat::U16 => device.build_input_stream(
            &config,
            move |data: &[u16], _| {
                if let Ok(mut buf) = recorded_cb.try_lock() {
                    for frame in data.chunks_exact(channels) {
                        if buf.len() >= target_samples {
                            break;
                        }
                        let mono = frame
                            .iter()
                            .map(|&s| (s as f32 / u16::MAX as f32) * 2.0 - 1.0)
                            .sum::<f32>()
                            / channels as f32;
                        buf.push(mono);
                    }
                }
            },
            err_fn,
            None,
        )?,
        other => return Err(anyhow!("unsupported input sample format: {other:?}")),
    };

    stream.play()?;
    let deadline = Instant::now() + Duration::from_secs_f32(seconds + 0.5);
    while Instant::now() < deadline {
        if let Ok(buf) = recorded.lock() {
            if buf.len() >= target_samples {
                break;
            }
        }
        thread::sleep(Duration::from_millis(20));
    }
    drop(stream);

    let samples = recorded.lock().unwrap().clone();
    write_wav_mono(output, &samples, sr)?;
    Ok((sr, samples.len()))
}

pub fn play_wav(input: &Path, output_name: Option<&str>) -> Result<()> {
    let (mono, wav_sr) = read_wav_mono(input)?;
    let device = pick_output_device(output_name)?;
    let supported = device.default_output_config()?;
    let out_sr = supported.sample_rate().0;
    let channels = supported.channels() as usize;
    let config: StreamConfig = supported.clone().into();
    let sample_format = supported.sample_format();

    let samples = if out_sr != wav_sr {
        linear_resample(&mono, wav_sr, out_sr)
    } else {
        mono
    };
    let total = samples.len();
    let cursor = Arc::new(AtomicUsize::new(0));
    let cursor_cb = Arc::clone(&cursor);
    let data_arc = Arc::new(samples);
    let data_cb = Arc::clone(&data_arc);
    let err_fn = |err| eprintln!("audio output error: {err}");

    let stream = match sample_format {
        SampleFormat::F32 => device.build_output_stream(
            &config,
            move |out: &mut [f32], _| {
                let mut pos = cursor_cb.load(Ordering::Relaxed);
                for frame in out.chunks_exact_mut(channels) {
                    let s = data_cb.get(pos).copied().unwrap_or(0.0);
                    for ch in frame.iter_mut() {
                        *ch = s;
                    }
                    if pos < data_cb.len() {
                        pos += 1;
                    }
                }
                cursor_cb.store(pos, Ordering::Relaxed);
            },
            err_fn,
            None,
        )?,
        SampleFormat::I16 => device.build_output_stream(
            &config,
            move |out: &mut [i16], _| {
                let mut pos = cursor_cb.load(Ordering::Relaxed);
                for frame in out.chunks_exact_mut(channels) {
                    let s = data_cb.get(pos).copied().unwrap_or(0.0);
                    let v = (s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
                    for ch in frame.iter_mut() {
                        *ch = v;
                    }
                    if pos < data_cb.len() {
                        pos += 1;
                    }
                }
                cursor_cb.store(pos, Ordering::Relaxed);
            },
            err_fn,
            None,
        )?,
        other => return Err(anyhow!("unsupported output sample format: {other:?}")),
    };

    stream.play()?;
    while cursor.load(Ordering::Relaxed) < total {
        thread::sleep(Duration::from_millis(20));
    }
    thread::sleep(Duration::from_millis(80));
    Ok(())
}

pub struct LiveStats {
    pub xruns: usize,
    pub sample_rate: u32,
    pub dsp_latency_samples: usize,
}

/// Lock-free live passthrough: input device -> SPSC ring buffer -> DSP -> output device.
pub fn run_live(
    preset: Preset,
    input_name: Option<&str>,
    output_name: Option<&str>,
    running: Arc<AtomicBool>,
) -> Result<LiveStats> {
    let in_dev = pick_input_device(input_name)?;
    let out_dev = pick_output_device(output_name)?;

    let in_cfg = in_dev.default_input_config()?;
    let out_cfg = out_dev.default_output_config()?;
    let sr = in_cfg.sample_rate().0;
    if sr != out_cfg.sample_rate().0 {
        return Err(anyhow!(
            "sample rate mismatch: input is {sr} Hz, output is {} Hz (set both devices to the same rate)",
            out_cfg.sample_rate().0
        ));
    }

    let in_ch = in_cfg.channels() as usize;
    let out_ch = out_cfg.channels() as usize;
    let in_stream_cfg: StreamConfig = in_cfg.into();
    let out_stream_cfg: StreamConfig = out_cfg.into();

    // ~40 ms ring buffer to absorb scheduling jitter without adding audible lag.
    let rb_capacity = ((sr as usize) * 40 / 1000).max(512);
    let rb = HeapRb::<f32>::new(rb_capacity);
    let (mut prod, mut cons) = rb.split();

    let xruns = Arc::new(AtomicUsize::new(0));
    let xruns_in = Arc::clone(&xruns);
    let xruns_out = Arc::clone(&xruns);

    let mut proc = VoiceProcessor::new(sr as f32, preset);
    let dsp_latency_samples = proc.latency_samples();

    // Pre-warm buffer slightly with silence to avoid an immediate underrun.
    let prefill = (rb_capacity / 4).min(512);
    for _ in 0..prefill {
        let _ = prod.try_push(0.0);
    }

    let in_stream = in_dev.build_input_stream(
        &in_stream_cfg,
        move |data: &[f32], _| {
            for frame in data.chunks_exact(in_ch) {
                let mono = frame.iter().sum::<f32>() / in_ch as f32;
                if prod.try_push(mono).is_err() {
                    xruns_in.fetch_add(1, Ordering::Relaxed);
                }
            }
        },
        |err| eprintln!("audio input error: {err}"),
        None,
    )?;

    let out_stream = out_dev.build_output_stream(
        &out_stream_cfg,
        move |out: &mut [f32], _| {
            for frame in out.chunks_exact_mut(out_ch) {
                let dry = match cons.try_pop() {
                    Some(s) => s,
                    None => {
                        xruns_out.fetch_add(1, Ordering::Relaxed);
                        0.0
                    }
                };
                let wet = proc.process_sample(dry);
                for ch in frame.iter_mut() {
                    *ch = wet;
                }
            }
        },
        |err| eprintln!("audio output error: {err}"),
        None,
    )?;

    in_stream.play()?;
    out_stream.play()?;

    while running.load(Ordering::Relaxed) {
        thread::sleep(Duration::from_millis(50));
    }

    drop(out_stream);
    drop(in_stream);

    Ok(LiveStats {
        xruns: xruns.load(Ordering::Relaxed),
        sample_rate: sr,
        dsp_latency_samples,
    })
}

fn linear_resample(input: &[f32], from_sr: u32, to_sr: u32) -> Vec<f32> {
    if input.is_empty() || from_sr == 0 || to_sr == 0 || from_sr == to_sr {
        return input.to_vec();
    }
    let ratio = from_sr as f64 / to_sr as f64;
    let out_len = ((input.len() as f64) / ratio).round() as usize;
    let mut out = Vec::with_capacity(out_len);
    for i in 0..out_len {
        let src_pos = i as f64 * ratio;
        let idx = src_pos as usize;
        let frac = (src_pos - idx as f64) as f32;
        let s0 = input.get(idx).copied().unwrap_or(0.0);
        let s1 = input.get(idx + 1).copied().unwrap_or(s0);
        out.push(s0 * (1.0 - frac) + s1 * frac);
    }
    out
}
