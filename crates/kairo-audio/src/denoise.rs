//! **Noise reduction** for the microphone: fans, traffic, keyboards and room
//! hum are taken out before Kairo listens for speech.
//!
//! Imagine headphones with "noise cancelling": a small neural network
//! (RNNoise, through the pure-Rust `nnnoiseless` crate) hears 10 ms at a time
//! and keeps only the voice. It works at 48 kHz, so the microphone is first
//! brought to 48 kHz, cleaned, then smoothed (a low-pass filter, so nothing
//! above what 16 kHz can hold folds back in as hiss) and thinned to 16 kHz.
//!
//! It costs well under 1 ms of CPU per 10 ms of sound.

use nnnoiseless::DenoiseState;

/// The rate RNNoise works at.
pub const DENOISE_RATE: u32 = 48_000;
/// 48 kHz → 16 kHz.
const FACTOR: usize = 3;
/// Low-pass taps (odd, so the filter is centred).
const TAPS: usize = 31;

/// Cleans 48 kHz mono audio and returns it at 16 kHz.
pub struct Denoiser {
    state: Box<DenoiseState<'static>>,
    /// 48 kHz input waiting for a full RNNoise frame.
    input: Vec<f32>,
    frame: Vec<f32>,
    /// The first frame out of RNNoise is a fade-in; drop it.
    warmed: bool,
    taps: [f32; TAPS],
    /// Last cleaned 48 kHz samples, for the filter.
    history: Vec<f32>,
    /// Where the next 16 kHz sample falls in `history`.
    phase: usize,
    /// Use the network (off: only the filter, for tests and weak machines).
    clean: bool,
    /// Highest "this is a voice" score since [`Denoiser::take_speech`].
    speech: Option<f32>,
}

impl Default for Denoiser {
    fn default() -> Self {
        Self::new(true)
    }
}

impl Denoiser {
    /// A fresh denoiser. With `clean` false it only resamples.
    pub fn new(clean: bool) -> Self {
        Self {
            state: DenoiseState::new(),
            input: Vec::with_capacity(DenoiseState::FRAME_SIZE * 2),
            frame: vec![0.0; DenoiseState::FRAME_SIZE],
            warmed: false,
            taps: low_pass(),
            history: vec![0.0; TAPS - 1],
            phase: 0,
            clean,
            speech: None,
        }
    }

    /// How sure RNNoise was that it heard a voice, at most, since the last
    /// call (0–1). `None` with noise removal off, or no new audio.
    pub fn take_speech(&mut self) -> Option<f32> {
        self.speech.take()
    }

    /// Feed 48 kHz samples (−1..1); 16 kHz samples are appended to `out`.
    pub fn push(&mut self, samples: &[f32], out: &mut Vec<f32>) {
        self.input.extend_from_slice(samples);
        let n = DenoiseState::FRAME_SIZE;
        let mut used = 0;
        while self.input.len() - used >= n {
            let chunk = &self.input[used..used + n];
            used += n;
            if self.clean {
                // RNNoise expects 16-bit sample values.
                let scaled: Vec<f32> = chunk.iter().map(|s| s * 32_767.0).collect();
                // RNNoise also says how sure it is that the frame is a voice.
                let p = self.state.process_frame(&mut self.frame, &scaled);
                self.speech = Some(self.speech.map_or(p, |s| s.max(p)));
                if !self.warmed {
                    self.warmed = true;
                    self.frame.iter_mut().for_each(|s| *s = 0.0);
                }
                for s in &mut self.frame {
                    *s /= 32_767.0;
                }
            } else {
                self.frame.copy_from_slice(chunk);
            }
            self.history.extend_from_slice(&self.frame);
            self.decimate(out);
        }
        self.input.drain(..used);
    }

    fn decimate(&mut self, out: &mut Vec<f32>) {
        while self.phase + TAPS <= self.history.len() {
            let w = &self.history[self.phase..self.phase + TAPS];
            out.push(w.iter().zip(&self.taps).map(|(a, b)| a * b).sum());
            self.phase += FACTOR;
        }
        // Keep only what the next output still needs.
        let keep_from = self.phase;
        self.history.drain(..keep_from);
        self.phase = 0;
    }
}

/// A windowed-sinc low-pass at 7 kHz (of 48 kHz), gain 1.
fn low_pass() -> [f32; TAPS] {
    let cutoff = 7_000.0 / DENOISE_RATE as f64;
    let mid = (TAPS / 2) as f64;
    let mut taps = [0.0f32; TAPS];
    let mut sum = 0.0;
    for (i, t) in taps.iter_mut().enumerate() {
        let x = i as f64 - mid;
        let sinc = if x == 0.0 {
            2.0 * cutoff
        } else {
            (2.0 * std::f64::consts::PI * cutoff * x).sin() / (std::f64::consts::PI * x)
        };
        let hann = 0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / (TAPS - 1) as f64).cos();
        let v = sinc * hann;
        *t = v as f32;
        sum += v;
    }
    for t in &mut taps {
        *t /= sum as f32;
    }
    taps
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: f64, secs: f64, amp: f32) -> Vec<f32> {
        (0..(DENOISE_RATE as f64 * secs) as usize)
            .map(|i| {
                amp * (2.0 * std::f64::consts::PI * hz * i as f64 / DENOISE_RATE as f64).sin()
                    as f32
            })
            .collect()
    }

    fn rms(s: &[f32]) -> f32 {
        (s.iter().map(|x| x * x).sum::<f32>() / s.len().max(1) as f32).sqrt()
    }

    #[test]
    fn three_to_one_and_keeps_speech_band() {
        let mut d = Denoiser::new(false);
        let mut out = Vec::new();
        let input = tone(400.0, 1.0, 0.5);
        for c in input.chunks(441) {
            d.push(c, &mut out);
        }
        // About a third as many samples (minus the frame still buffered).
        assert!((15_500..=16_000).contains(&out.len()), "{}", out.len());
        let r = rms(&out[1000..]);
        assert!((r - 0.5 / 2f32.sqrt()).abs() < 0.03, "{r}");
    }

    #[test]
    fn hiss_above_eight_khz_does_not_fold_back() {
        let mut d = Denoiser::new(false);
        let mut out = Vec::new();
        d.push(&tone(12_000.0, 0.5, 0.5), &mut out);
        assert!(rms(&out[500..]) < 0.02, "{}", rms(&out[500..]));
    }

    #[test]
    fn steady_noise_is_turned_down() {
        // White-ish noise from a fixed LCG: RNNoise should cut it a lot.
        let mut seed = 12345u32;
        let noise: Vec<f32> = (0..DENOISE_RATE as usize * 2)
            .map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                ((seed >> 8) as f32 / (1u32 << 24) as f32 - 0.5) * 0.1
            })
            .collect();
        let (mut raw, mut clean) = (Vec::new(), Vec::new());
        Denoiser::new(false).push(&noise, &mut raw);
        Denoiser::new(true).push(&noise, &mut clean);
        let half = clean.len() / 2;
        assert!(
            rms(&clean[half..]) < rms(&raw[half..]) * 0.5,
            "{} vs {}",
            rms(&clean[half..]),
            rms(&raw[half..])
        );
    }
}
