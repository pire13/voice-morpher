use std::f32::consts::TAU;

/// Parameters describing a complete voice morph preset.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Preset {
    pub name: &'static str,
    pub description: &'static str,
    /// Pitch shift in semitones (-24.0 .. +24.0).
    pub pitch_semitones: f32,
    /// Ring modulator carrier frequency in Hz (0 disables).
    pub ring_freq_hz: f32,
    /// Ring modulator wet mix (0.0 .. 1.0).
    pub ring_mix: f32,
    /// Optional LFO vibrato depth in semitones.
    pub vibrato_depth_semitones: f32,
    /// Optional LFO vibrato rate in Hz.
    pub vibrato_rate_hz: f32,
    /// Filter mode applied after modulation.
    pub filter_mode: FilterMode,
    /// Filter cutoff / center frequency in Hz.
    pub filter_freq_hz: f32,
    /// Filter Q factor.
    pub filter_q: f32,
    /// Pre-limiter soft drive (>= 1.0).
    pub drive: f32,
    /// Bit depth reduction (0 disables, else 2..=16).
    pub bitcrush_bits: u8,
    /// Output makeup gain (linear).
    pub output_gain: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterMode {
    Bypass,
    LowPass,
    BandPass,
}

pub const BUILT_IN_PRESETS: &[Preset] = &[
    Preset {
        name: "clean",
        description: "Bypass effects with safety soft-limiter",
        pitch_semitones: 0.0,
        ring_freq_hz: 0.0,
        ring_mix: 0.0,
        vibrato_depth_semitones: 0.0,
        vibrato_rate_hz: 0.0,
        filter_mode: FilterMode::Bypass,
        filter_freq_hz: 1000.0,
        filter_q: 0.707,
        drive: 1.0,
        bitcrush_bits: 0,
        output_gain: 1.0,
    },
    Preset {
        name: "giant",
        description: "Deep monster / giant voice",
        pitch_semitones: -7.0,
        ring_freq_hz: 0.0,
        ring_mix: 0.0,
        vibrato_depth_semitones: 0.0,
        vibrato_rate_hz: 0.0,
        filter_mode: FilterMode::LowPass,
        filter_freq_hz: 2400.0,
        filter_q: 0.8,
        drive: 1.6,
        bitcrush_bits: 0,
        output_gain: 1.15,
    },
    Preset {
        name: "chipmunk",
        description: "High helium / squirrel voice",
        pitch_semitones: 9.0,
        ring_freq_hz: 0.0,
        ring_mix: 0.0,
        vibrato_depth_semitones: 0.0,
        vibrato_rate_hz: 0.0,
        filter_mode: FilterMode::Bypass,
        filter_freq_hz: 1000.0,
        filter_q: 0.707,
        drive: 1.0,
        bitcrush_bits: 0,
        output_gain: 1.05,
    },
    Preset {
        name: "cyborg",
        description: "Robotic ring-modulated voice",
        pitch_semitones: -2.0,
        ring_freq_hz: 65.0,
        ring_mix: 0.65,
        vibrato_depth_semitones: 0.0,
        vibrato_rate_hz: 0.0,
        filter_mode: FilterMode::BandPass,
        filter_freq_hz: 1100.0,
        filter_q: 0.7,
        drive: 1.5,
        bitcrush_bits: 8,
        output_gain: 1.4,
    },
    Preset {
        name: "alien",
        description: "Wobbly extraterrestrial vibrato",
        pitch_semitones: 3.5,
        ring_freq_hz: 28.0,
        ring_mix: 0.35,
        vibrato_depth_semitones: 2.2,
        vibrato_rate_hz: 6.0,
        filter_mode: FilterMode::Bypass,
        filter_freq_hz: 1000.0,
        filter_q: 0.707,
        drive: 1.1,
        bitcrush_bits: 0,
        output_gain: 1.1,
    },
    Preset {
        name: "radio",
        description: "Walkie-talkie / pilot comms",
        pitch_semitones: 0.0,
        ring_freq_hz: 0.0,
        ring_mix: 0.0,
        vibrato_depth_semitones: 0.0,
        vibrato_rate_hz: 0.0,
        filter_mode: FilterMode::BandPass,
        filter_freq_hz: 1350.0,
        filter_q: 1.6,
        drive: 3.2,
        bitcrush_bits: 7,
        output_gain: 1.5,
    },
    Preset {
        name: "demon",
        description: "Very deep dark growl with subtle ring mod",
        pitch_semitones: -11.0,
        ring_freq_hz: 42.0,
        ring_mix: 0.45,
        vibrato_depth_semitones: 0.4,
        vibrato_rate_hz: 4.0,
        filter_mode: FilterMode::LowPass,
        filter_freq_hz: 1800.0,
        filter_q: 0.9,
        drive: 2.6,
        bitcrush_bits: 0,
        output_gain: 1.3,
    },
];

pub fn find_preset(name: &str) -> Option<Preset> {
    BUILT_IN_PRESETS
        .iter()
        .copied()
        .find(|p| p.name.eq_ignore_ascii_case(name))
}

/// Low-latency dual-tap time-domain pitch shifter with Hann crossfading.
/// All buffers are allocated once in `new`.
pub struct PitchShifter {
    buffer: Vec<f32>,
    write_idx: usize,
    phase: f32,
    window_samples: f32,
    sample_rate: f32,
}

impl PitchShifter {
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate.max(8_000.0);
        // ~24 ms window balances low latency with smooth pitch shifting for voice.
        let window_len = ((sr * 0.024) as usize).max(256);
        let buf_len = window_len + 16;
        Self {
            buffer: vec![0.0; buf_len],
            write_idx: 0,
            phase: 0.0,
            window_samples: window_len as f32,
            sample_rate: sr,
        }
    }

    pub fn latency_samples(&self) -> usize {
        (self.window_samples * 0.5) as usize
    }

    pub fn reset(&mut self) {
        self.buffer.fill(0.0);
        self.write_idx = 0;
        self.phase = 0.0;
    }

    #[inline]
    pub fn process_sample(&mut self, input: f32, semitones: f32) -> f32 {
        let buf_len = self.buffer.len();
        self.buffer[self.write_idx] = input;

        let out = if semitones.abs() < 0.001 {
            input
        } else {
            let ratio = 2.0_f32.powf(semitones / 12.0);
            // Advance phase so delay moves at (1 - ratio) samples/sample.
            let phase_delta = (1.0 - ratio) / self.window_samples;
            self.phase = (self.phase + phase_delta).rem_euclid(1.0);

            let phase_b = (self.phase + 0.5).rem_euclid(1.0);
            let delay_a = 2.0 + self.phase * self.window_samples;
            let delay_b = 2.0 + phase_b * self.window_samples;

            // Hann weights sum to 1.0 identically for two taps offset by 0.5.
            let weight_a = 0.5 - 0.5 * (TAU * self.phase).cos();
            let weight_b = 1.0 - weight_a;

            let sample_a = self.read_interpolated(delay_a);
            let sample_b = self.read_interpolated(delay_b);
            sample_a * weight_a + sample_b * weight_b
        };

        self.write_idx += 1;
        if self.write_idx >= buf_len {
            self.write_idx = 0;
        }
        out
    }

    #[inline]
    fn read_interpolated(&self, delay_samples: f32) -> f32 {
        let buf_len = self.buffer.len();
        let read_pos = (self.write_idx as f32 - delay_samples).rem_euclid(buf_len as f32);
        let idx0 = (read_pos as usize) % buf_len;
        let idx1 = if idx0 + 1 >= buf_len { 0 } else { idx0 + 1 };
        let frac = read_pos - idx0 as f32;
        self.buffer[idx0] * (1.0 - frac) + self.buffer[idx1] * frac
    }

    pub fn sample_rate(&self) -> f32 {
        self.sample_rate
    }
}

/// Simple biquad filter (direct form I) for tone shaping and radio effects.
pub struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    x1: f32,
    x2: f32,
    y1: f32,
    y2: f32,
    mode: FilterMode,
}

impl Biquad {
    pub fn new() -> Self {
        Self {
            b0: 1.0,
            b1: 0.0,
            b2: 0.0,
            a1: 0.0,
            a2: 0.0,
            x1: 0.0,
            x2: 0.0,
            y1: 0.0,
            y2: 0.0,
            mode: FilterMode::Bypass,
        }
    }

    pub fn reset(&mut self) {
        self.x1 = 0.0;
        self.x2 = 0.0;
        self.y1 = 0.0;
        self.y2 = 0.0;
    }

    pub fn configure(&mut self, sample_rate: f32, mode: FilterMode, freq_hz: f32, q: f32) {
        self.mode = mode;
        if mode == FilterMode::Bypass {
            return;
        }
        let nyquist = sample_rate * 0.45;
        let fc = freq_hz.clamp(40.0, nyquist.max(40.0));
        let q = q.clamp(0.2, 12.0);
        let omega = TAU * fc / sample_rate;
        let sin_w = omega.sin();
        let cos_w = omega.cos();
        let alpha = sin_w / (2.0 * q);

        let (b0, b1, b2, a0, a1, a2) = match mode {
            FilterMode::LowPass => {
                let b1 = 1.0 - cos_w;
                let b0 = b1 * 0.5;
                (b0, b1, b0, 1.0 + alpha, -2.0 * cos_w, 1.0 - alpha)
            }
            FilterMode::BandPass => (alpha, 0.0, -alpha, 1.0 + alpha, -2.0 * cos_w, 1.0 - alpha),
            FilterMode::Bypass => unreachable!(),
        };

        let inv_a0 = 1.0 / a0;
        self.b0 = b0 * inv_a0;
        self.b1 = b1 * inv_a0;
        self.b2 = b2 * inv_a0;
        self.a1 = a1 * inv_a0;
        self.a2 = a2 * inv_a0;
    }

    #[inline]
    pub fn process_sample(&mut self, x: f32) -> f32 {
        if self.mode == FilterMode::Bypass {
            return x;
        }
        let y = self.b0 * x + self.b1 * self.x1 + self.b2 * self.x2
            - self.a1 * self.y1
            - self.a2 * self.y2;
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }
}

impl Default for Biquad {
    fn default() -> Self {
        Self::new()
    }
}

/// Complete real-time mono voice processing chain.
/// Zero heap allocations occur inside `process_sample` or `process_block`.
pub struct VoiceProcessor {
    sample_rate: f32,
    preset: Preset,
    pitch_shifter: PitchShifter,
    filter: Biquad,
    ring_phase: f32,
    lfo_phase: f32,
}

impl VoiceProcessor {
    pub fn new(sample_rate: f32, preset: Preset) -> Self {
        let sr = sample_rate.max(8_000.0);
        let mut proc = Self {
            sample_rate: sr,
            preset,
            pitch_shifter: PitchShifter::new(sr),
            filter: Biquad::new(),
            ring_phase: 0.0,
            lfo_phase: 0.0,
        };
        proc.filter.configure(
            sr,
            preset.filter_mode,
            preset.filter_freq_hz,
            preset.filter_q,
        );
        proc
    }

    pub fn set_preset(&mut self, preset: Preset) {
        self.preset = preset;
        self.filter.configure(
            self.sample_rate,
            preset.filter_mode,
            preset.filter_freq_hz,
            preset.filter_q,
        );
    }

    pub fn preset(&self) -> Preset {
        self.preset
    }

    pub fn sample_rate(&self) -> f32 {
        self.sample_rate
    }

    pub fn latency_samples(&self) -> usize {
        if self.preset.pitch_semitones.abs() < 0.001
            && self.preset.vibrato_depth_semitones.abs() < 0.001
        {
            0
        } else {
            self.pitch_shifter.latency_samples()
        }
    }

    pub fn reset(&mut self) {
        self.pitch_shifter.reset();
        self.filter.reset();
        self.ring_phase = 0.0;
        self.lfo_phase = 0.0;
    }

    #[inline]
    pub fn process_sample(&mut self, input: f32) -> f32 {
        let clean_in = if input.is_finite() { input } else { 0.0 };

        // Optional LFO vibrato on pitch.
        let mut semitones = self.preset.pitch_semitones;
        if self.preset.vibrato_depth_semitones.abs() > 0.001 && self.preset.vibrato_rate_hz > 0.0 {
            self.lfo_phase =
                (self.lfo_phase + self.preset.vibrato_rate_hz / self.sample_rate).rem_euclid(1.0);
            semitones += self.preset.vibrato_depth_semitones * (TAU * self.lfo_phase).sin();
        }

        let mut x = self.pitch_shifter.process_sample(clean_in, semitones);

        // Optional ring modulator for cyborg/alien/demon textures.
        if self.preset.ring_mix > 0.001 && self.preset.ring_freq_hz > 0.0 {
            self.ring_phase =
                (self.ring_phase + self.preset.ring_freq_hz / self.sample_rate).rem_euclid(1.0);
            let mod_sig = (TAU * self.ring_phase).sin();
            let mix = self.preset.ring_mix.clamp(0.0, 1.0);
            x = x * (1.0 - mix) + (x * mod_sig) * mix;
        }

        // Tone shaping / radio filter.
        x = self.filter.process_sample(x);

        // Optional soft drive saturation.
        if self.preset.drive > 1.001 {
            x = (x * self.preset.drive).tanh();
        }

        // Optional bit depth reduction.
        if self.preset.bitcrush_bits > 0 {
            let bits = self.preset.bitcrush_bits.clamp(2, 16);
            let steps = (1_u32 << (bits - 1)) as f32;
            x = (x * steps).round() / steps;
        }

        // Makeup gain + safety soft limiter (strictly bounded to [-1.0, 1.0]).
        let out = soft_limit(x * self.preset.output_gain);
        if out.is_finite() {
            out
        } else {
            0.0
        }
    }

    pub fn process_block(&mut self, samples: &mut [f32]) {
        for s in samples.iter_mut() {
            *s = self.process_sample(*s);
        }
    }
}

/// Smooth soft-clipping guard guaranteeing finite output inside `[-1.0, 1.0]`.
#[inline]
pub fn soft_limit(x: f32) -> f32 {
    if !x.is_finite() {
        return 0.0;
    }
    x.tanh()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    fn sine_wave(freq_hz: f32, len: usize) -> Vec<f32> {
        (0..len)
            .map(|i| 0.5 * (TAU * freq_hz * i as f32 / SR).sin())
            .collect()
    }

    fn estimate_freq_zero_crossings(samples: &[f32], sr: f32) -> f32 {
        let mut crossings = 0usize;
        for pair in samples.windows(2) {
            if pair[0] <= 0.0 && pair[1] > 0.0 {
                crossings += 1;
            }
        }
        crossings as f32 * sr / samples.len() as f32
    }

    #[test]
    fn preset_lookup_is_case_insensitive() {
        assert_eq!(find_preset("GIANT").unwrap().name, "giant");
        assert!(find_preset("does-not-exist").is_none());
    }

    #[test]
    fn all_presets_are_finite_bounded_and_preserve_length() {
        let silence = vec![0.0; 2048];
        let sine = sine_wave(220.0, 4096);
        let mut impulse = vec![0.0; 2048];
        impulse[100] = 1.0;
        let hot = vec![5.0; 1024];

        for &preset in BUILT_IN_PRESETS {
            for signal in [&silence, &sine, &impulse, &hot] {
                let mut buf = signal.clone();
                let mut proc = VoiceProcessor::new(SR, preset);
                proc.process_block(&mut buf);

                assert_eq!(
                    buf.len(),
                    signal.len(),
                    "length mismatch for {}",
                    preset.name
                );
                for &s in &buf {
                    assert!(s.is_finite(), "non-finite sample for {}", preset.name);
                    assert!(
                        s.abs() <= 1.0,
                        "sample out of bounds ({s}) for {}",
                        preset.name
                    );
                }
            }
        }
    }

    #[test]
    fn nan_and_inf_inputs_are_sanitized() {
        let mut proc = VoiceProcessor::new(SR, find_preset("radio").unwrap());
        let mut buf = vec![f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 0.25];
        proc.process_block(&mut buf);
        assert!(buf.iter().all(|s| s.is_finite() && s.abs() <= 1.0));
    }

    #[test]
    fn pitch_shift_octave_up_doubles_frequency() {
        let input = sine_wave(220.0, 24_000);
        let mut output = input.clone();
        let mut shifter = PitchShifter::new(SR);
        for s in &mut output {
            *s = shifter.process_sample(*s, 12.0);
        }
        // Skip initial warm-up transient.
        let freq = estimate_freq_zero_crossings(&output[4000..22000], SR);
        assert!(
            (freq - 440.0).abs() < 35.0,
            "expected ~440 Hz after +12 semitones, got {freq:.1} Hz"
        );
    }

    #[test]
    fn pitch_shift_octave_down_halves_frequency() {
        let input = sine_wave(440.0, 24_000);
        let mut output = input.clone();
        let mut shifter = PitchShifter::new(SR);
        for s in &mut output {
            *s = shifter.process_sample(*s, -12.0);
        }
        let freq = estimate_freq_zero_crossings(&output[4000..22000], SR);
        assert!(
            (freq - 220.0).abs() < 25.0,
            "expected ~220 Hz after -12 semitones, got {freq:.1} Hz"
        );
    }

    #[test]
    fn clean_preset_preserves_silence_and_has_zero_latency() {
        let mut proc = VoiceProcessor::new(SR, find_preset("clean").unwrap());
        assert_eq!(proc.latency_samples(), 0);
        let mut buf = vec![0.0; 512];
        proc.process_block(&mut buf);
        assert!(buf.iter().all(|&s| s == 0.0));
    }

    #[test]
    fn soft_limiter_bounds_extreme_values() {
        assert!(soft_limit(1000.0) <= 1.0);
        assert!(soft_limit(-1000.0) >= -1.0);
        assert_eq!(soft_limit(f32::NAN), 0.0);
    }

    #[test]
    fn long_run_pitch_shift_never_panics() {
        let mut proc = VoiceProcessor::new(SR, find_preset("giant").unwrap());
        let mut buf = vec![0.25; 128];
        for _ in 0..2000 {
            proc.process_block(&mut buf);
        }
        assert!(buf.iter().all(|s| s.is_finite() && s.abs() <= 1.0));
    }
}
