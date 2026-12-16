//! # kairo-audio
//!
//! Kairo's **ears and mouth**:
//! - records your microphone (cpal) **into memory only**;
//! - detects when you start and stop talking (voice activity detection, "VAD");
//! - turns speech into text locally (whisper) for providers that can't hear;
//! - plays spoken replies.
//!
//! Real implementation lands in milestone M4. This file holds the shared
//! types and a tiny energy-based speech detector that needs no ML model.

/// 16 kHz mono audio: what speech models expect.
pub const SAMPLE_RATE: u32 = 16_000;

/// A chunk of microphone audio. Lives in memory only and is never written to disk.
#[derive(Clone)]
pub struct AudioChunk {
    /// Samples in -1.0..=1.0 at [`SAMPLE_RATE`].
    pub samples: Vec<f32>,
}

impl std::fmt::Debug for AudioChunk {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "AudioChunk({} samples)", self.samples.len())
    }
}

impl AudioChunk {
    /// Loudness (root mean square). Silence ≈ 0.0, normal speech ≈ 0.02–0.2.
    pub fn rms(&self) -> f32 {
        if self.samples.is_empty() {
            return 0.0;
        }
        (self.samples.iter().map(|s| s * s).sum::<f32>() / self.samples.len() as f32).sqrt()
    }
}

/// Simple "is someone talking?" detector based on loudness, with hangover so
/// short pauses between words don't end the utterance. M4 replaces the
/// decision with the Silero ML model but keeps this interface.
#[derive(Debug, Clone)]
pub struct EnergyVad {
    /// Loudness above which a chunk counts as speech.
    pub threshold: f32,
    /// How many quiet chunks in a row end the speech.
    pub hangover_chunks: u32,
    quiet: u32,
    speaking: bool,
}

/// What the detector noticed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VadEvent {
    /// Nothing changed.
    None,
    /// You started talking.
    SpeechStart,
    /// You stopped talking (send the command).
    SpeechEnd,
}

impl Default for EnergyVad {
    fn default() -> Self {
        Self {
            threshold: 0.015,
            hangover_chunks: 25,
            quiet: 0,
            speaking: false,
        }
    }
}

impl EnergyVad {
    /// Feed one chunk (e.g. 20 ms of audio).
    pub fn push(&mut self, chunk: &AudioChunk) -> VadEvent {
        let loud = chunk.rms() >= self.threshold;
        match (self.speaking, loud) {
            (false, true) => {
                self.speaking = true;
                self.quiet = 0;
                VadEvent::SpeechStart
            }
            (true, true) => {
                self.quiet = 0;
                VadEvent::None
            }
            (true, false) => {
                self.quiet += 1;
                if self.quiet >= self.hangover_chunks {
                    self.speaking = false;
                    VadEvent::SpeechEnd
                } else {
                    VadEvent::None
                }
            }
            (false, false) => VadEvent::None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunk(level: f32) -> AudioChunk {
        AudioChunk {
            samples: vec![level; 320],
        }
    }

    #[test]
    fn detects_start_and_end_with_hangover() {
        let mut v = EnergyVad {
            hangover_chunks: 3,
            ..Default::default()
        };
        assert_eq!(v.push(&chunk(0.0)), VadEvent::None);
        assert_eq!(v.push(&chunk(0.1)), VadEvent::SpeechStart);
        assert_eq!(v.push(&chunk(0.0)), VadEvent::None); // short pause
        assert_eq!(v.push(&chunk(0.1)), VadEvent::None); // still talking
        assert_eq!(v.push(&chunk(0.0)), VadEvent::None);
        assert_eq!(v.push(&chunk(0.0)), VadEvent::None);
        assert_eq!(v.push(&chunk(0.0)), VadEvent::SpeechEnd);
    }
}
