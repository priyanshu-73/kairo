//! # kairo-audio
//!
//! Kairo's **ears and mouth**:
//! - records your microphone (cpal) **into memory only**;
//! - detects when you start and stop talking (voice activity detection, "VAD");
//! - turns speech into text locally (whisper) for providers that can't hear;
//! - plays spoken replies.
//!
//! Pieces:
//! - [`mic`]: opens the microphone and hands out 20 ms chunks at 16 kHz;
//! - [`AdaptiveVad`]: "is someone talking?", learning how loud the room is;
//! - [`listen::Utterance`]: collects one spoken command and says when it ended;
//! - [`wav`]: packs the samples into a WAV file **in memory** for speech-to-text;
//! - [`stt`]: speech to text on this computer (Whisper), plus transcript clean-up;
//! - [`speech`]: reads replies aloud with the system voice.

pub mod denoise;
pub mod listen;
pub mod mic;
mod resample;
pub mod speech;
pub mod stt;
pub mod wav;

/// 16 kHz mono audio: what speech models expect.
pub const SAMPLE_RATE: u32 = 16_000;

/// Samples in one chunk: 20 ms at [`SAMPLE_RATE`].
pub const CHUNK: usize = 320;

/// Something went wrong with the microphone or speaker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioError(pub String);

impl std::fmt::Display for AudioError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for AudioError {}

/// A chunk of microphone audio. Lives in memory only and is never written to disk.
#[derive(Clone)]
pub struct AudioChunk {
    /// Samples in -1.0..=1.0 at [`SAMPLE_RATE`].
    pub samples: Vec<f32>,
    /// How sure the noise remover (RNNoise) is that this is a voice, 0–1.
    /// `None` when noise removal is off.
    pub speech: Option<f32>,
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

/// Chunks at the start used only to learn the background (5 × 20 ms).
const CALIBRATION_CHUNKS: u32 = 5;

/// A speech detector that learns the room's background noise, so a fan or
/// a quiet office both work. Speech must last 60 ms to count (a click or a
/// key press doesn't), and ends after [`AdaptiveVad::hangover_chunks`] quiet chunks.
#[derive(Debug, Clone)]
pub struct AdaptiveVad {
    /// Never treat anything quieter than this as speech.
    pub min_threshold: f32,
    /// Speech must be this many times louder than the background.
    pub ratio: f32,
    /// Loud chunks in a row needed to start speech.
    pub start_chunks: u32,
    /// Quiet chunks in a row that end speech (50 × 20 ms = 1 s).
    pub hangover_chunks: u32,
    /// To *start* speech, the noise remover must also be at least this sure
    /// it hears a voice: a keyboard, a door or a cough is loud but isn't one.
    pub start_speech: f32,
    /// To *keep* speech going, a little surer than this (lower: the ends of
    /// words are less voice-like).
    pub keep_speech: f32,
    floor: Option<f32>,
    seen: u32,
    voiced: bool,
    loud: u32,
    quiet: u32,
    speaking: bool,
}

impl Default for AdaptiveVad {
    fn default() -> Self {
        Self {
            min_threshold: 0.012,
            ratio: 3.0,
            start_chunks: 3,
            hangover_chunks: 35, // 0.7 s: long enough for a pause between words, short enough to feel quick
            start_speech: 0.6,
            keep_speech: 0.3,
            floor: None,
            seen: 0,
            voiced: false,
            loud: 0,
            quiet: 0,
            speaking: false,
        }
    }
}

impl AdaptiveVad {
    /// The loudness that counts as speech right now.
    pub fn threshold(&self) -> f32 {
        // The background counts up to 0.04, so speaking right away can't
        // teach it that speech is "background".
        self.floor.map_or(self.min_threshold, |f| {
            (f.min(0.04) * self.ratio).max(self.min_threshold)
        })
    }

    /// Was the latest chunk speech (louder than the threshold, during speech)?
    pub fn voiced(&self) -> bool {
        self.voiced
    }

    /// Is someone talking right now?
    pub fn speaking(&self) -> bool {
        self.speaking
    }

    /// While someone talks: how many quiet chunks in a row so far (a pause
    /// that may be the end). 0 when nobody talks.
    pub fn quiet_chunks(&self) -> u32 {
        if self.speaking {
            self.quiet
        } else {
            0
        }
    }

    /// Feed one chunk.
    pub fn push(&mut self, chunk: &AudioChunk) -> VadEvent {
        let level = chunk.rms();
        self.seen += 1;
        // The first 100 ms only teach the detector the room's sound: the
        // quietest of them is the starting background.
        if self.seen <= CALIBRATION_CHUNKS {
            self.floor = Some(self.floor.map_or(level, |f| f.min(level)));
            self.voiced = false;
            return VadEvent::None;
        }
        let energy = level >= self.threshold();
        // Loud *and* a voice (when the noise remover's score is known).
        let need = if self.speaking {
            self.keep_speech
        } else {
            self.start_speech
        };
        let loud = energy && chunk.speech.is_none_or(|p| p >= need);
        self.voiced = self.speaking && loud;
        // The background is learned from quiet moments only: loud noise
        // that isn't a voice (typing) must not raise the bar for speech.
        if !self.speaking && !energy {
            // Learn the background, slowly, only while nobody talks.
            self.floor = Some(match self.floor {
                None => level,
                Some(f) => f * 0.95 + level * 0.05,
            });
        }
        if self.speaking {
            // A pause only restarts once the voice is back for real (as long
            // as it takes to start speech): one noisy chunk in a pause, a
            // breath or a click, mustn't make the pause count from zero.
            if loud {
                self.loud += 1;
                if self.loud >= self.start_chunks {
                    self.quiet = 0;
                    return VadEvent::None;
                }
            } else {
                self.loud = 0;
            }
            self.quiet += 1;
            if self.quiet >= self.hangover_chunks {
                self.speaking = false;
                self.quiet = 0;
                self.loud = 0;
                return VadEvent::SpeechEnd;
            }
            return VadEvent::None;
        }
        if loud {
            self.loud += 1;
            if self.loud >= self.start_chunks {
                self.speaking = true;
                self.voiced = true;
                self.quiet = 0;
                return VadEvent::SpeechStart;
            }
        } else {
            self.loud = 0;
        }
        VadEvent::None
    }
}

/// How loud the *speech* in a sentence is, in dB (0 = the loudest a
/// microphone can record, so values are negative; normal talking close to a
/// laptop is roughly −30 to −20).
///
/// Each 20 ms piece is measured, and the loud end is taken (the 80th
/// percentile): the pauses between words don't drag it down, and one click
/// can't push it up. Someone across the room comes out 10–20 dB lower than
/// you, which is how Kairo tells your voice from background talk.
/// `None` for silence or less than 0.2 s of sound.
pub fn speech_level_db(samples: &[f32]) -> Option<f32> {
    let mut levels: Vec<f32> = samples
        .chunks_exact(CHUNK)
        .map(|c| (c.iter().map(|s| s * s).sum::<f32>() / c.len() as f32).sqrt())
        .collect();
    if levels.len() < 10 {
        return None;
    }
    levels.sort_by(f32::total_cmp);
    let loud = levels[levels.len() * 4 / 5];
    (loud > 1e-5).then(|| 20.0 * loud.log10())
}

#[cfg(test)]
mod tests {
    #[test]
    fn speech_level_follows_loudness_and_ignores_pauses() {
        let tone = |amp: f32, secs: f32| -> Vec<f32> {
            (0..(super::SAMPLE_RATE as f32 * secs) as usize)
                .map(|i| amp * (i as f32 * 0.07).sin())
                .collect()
        };
        let near = super::speech_level_db(&tone(0.2, 1.0)).unwrap();
        let far = super::speech_level_db(&tone(0.02, 1.0)).unwrap();
        assert!((near - far - 20.0).abs() < 0.5, "{near} {far}");
        // The same voice with long pauses between words keeps its level.
        let mut gappy = tone(0.2, 0.5);
        gappy.extend(vec![0.0; 4000]);
        gappy.extend(tone(0.2, 0.5));
        let g = super::speech_level_db(&gappy).unwrap();
        assert!((g - near).abs() < 1.0, "{g} {near}");
        assert_eq!(super::speech_level_db(&[0.0; 16_000]), None);
        assert_eq!(super::speech_level_db(&tone(0.2, 0.1)), None);
    }

    use super::*;

    fn chunk(level: f32) -> AudioChunk {
        AudioChunk {
            samples: vec![level; 320],
            speech: None,
        }
    }

    #[test]
    fn loud_sounds_that_are_not_a_voice_never_start_speech() {
        let mut v = AdaptiveVad::default();
        let at = |level: f32, speech: f32| AudioChunk {
            samples: vec![level; 320],
            speech: Some(speech),
        };
        for _ in 0..10 {
            v.push(&at(0.001, 0.0));
        }
        // Typing: loud, but RNNoise says "not a voice".
        for _ in 0..30 {
            assert_eq!(v.push(&at(0.2, 0.05)), VadEvent::None);
        }
        assert!(!v.speaking());
        // A voice: loud and voice-like.
        let started = (0..5).any(|_| v.push(&at(0.2, 0.95)) == VadEvent::SpeechStart);
        assert!(started);
        // The end of a word (less voice-like) keeps the sentence going.
        v.push(&at(0.2, 0.4));
        assert_eq!(v.quiet_chunks(), 0);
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

    #[test]
    fn a_noisy_blip_in_a_pause_does_not_restart_it() {
        let mut v = AdaptiveVad {
            hangover_chunks: 10,
            ..Default::default()
        };
        for _ in 0..10 {
            v.push(&chunk(0.001));
        }
        let started = (0..5).any(|_| v.push(&chunk(0.3)) == VadEvent::SpeechStart);
        assert!(started);
        // A pause with a one-chunk click in the middle still ends on time.
        let mut events = Vec::new();
        for i in 0..10 {
            let level = if i == 5 { 0.3 } else { 0.001 };
            events.push(v.push(&chunk(level)));
        }
        assert_eq!(events.last(), Some(&VadEvent::SpeechEnd));
        // But talking again does restart it.
        let started = (0..5).any(|_| v.push(&chunk(0.3)) == VadEvent::SpeechStart);
        assert!(started);
        for _ in 0..5 {
            v.push(&chunk(0.001));
        }
        for _ in 0..3 {
            v.push(&chunk(0.3));
        }
        assert_eq!(v.quiet_chunks(), 0);
    }

    #[test]
    fn adaptive_vad_ignores_a_click_and_follows_the_room() {
        let mut v = AdaptiveVad {
            hangover_chunks: 2,
            ..Default::default()
        };
        // A noisy room at 0.02 is not speech once learned.
        for _ in 0..20 {
            assert_eq!(v.push(&chunk(0.02)), VadEvent::None);
        }
        assert!(v.threshold() > 0.05);
        // One loud chunk (a key press) doesn't start speech.
        assert_eq!(v.push(&chunk(0.3)), VadEvent::None);
        assert_eq!(v.push(&chunk(0.02)), VadEvent::None);
        // Three in a row do.
        assert_eq!(v.push(&chunk(0.3)), VadEvent::None);
        assert_eq!(v.push(&chunk(0.3)), VadEvent::None);
        assert_eq!(v.push(&chunk(0.3)), VadEvent::SpeechStart);
        assert_eq!(v.push(&chunk(0.02)), VadEvent::None);
        assert_eq!(v.push(&chunk(0.02)), VadEvent::SpeechEnd);
    }
}
