//! Change a stream's sample rate (e.g. 48 kHz microphone → 16 kHz for speech
//! models) with linear interpolation. Good enough for speech, and it keeps
//! its place between chunks so there are no clicks at the seams.

pub(crate) struct Resampler {
    /// Input samples per output sample.
    step: f64,
    /// Where the next output sample falls, in input positions; -1 is `prev`.
    pos: f64,
    prev: f32,
}

impl Resampler {
    pub(crate) fn new(from_hz: u32, to_hz: u32) -> Self {
        Self {
            step: from_hz as f64 / to_hz as f64,
            pos: 0.0,
            prev: 0.0,
        }
    }

    pub(crate) fn push(&mut self, input: &[f32], out: &mut Vec<f32>) {
        let n = input.len();
        if n == 0 {
            return;
        }
        let at = |i: isize| if i < 0 { self.prev } else { input[i as usize] };
        loop {
            let i = self.pos.floor() as isize;
            if i + 1 > n as isize - 1 {
                break;
            }
            let frac = (self.pos - i as f64) as f32;
            let (a, b) = (at(i), at(i + 1));
            out.push(a + (b - a) * frac);
            self.pos += self.step;
        }
        self.pos -= n as f64;
        self.prev = input[n - 1];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_rate_passes_through() {
        let mut r = Resampler::new(16_000, 16_000);
        let mut out = Vec::new();
        r.push(&[0.1, 0.2, 0.3], &mut out);
        r.push(&[0.4, 0.5], &mut out);
        // The last sample of each chunk is emitted with the next one.
        assert_eq!(out.len(), 4);
        assert!((out[3] - 0.4).abs() < 1e-6);
    }

    #[test]
    fn three_to_one_keeps_a_third_across_chunks() {
        let mut r = Resampler::new(48_000, 16_000);
        let mut out = Vec::new();
        for _ in 0..10 {
            r.push(&vec![0.5; 480], &mut out); // 10 ms at 48 kHz
        }
        assert!((out.len() as i32 - 1600).abs() <= 1, "{}", out.len());
        assert!(out.iter().all(|s| (s - 0.5).abs() < 1e-6));
    }
}
