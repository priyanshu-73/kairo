//! Collect **one spoken command** from the microphone.
//!
//! Two ways to end it:
//! - [`EndWhen::Released`] (push-to-talk): you hold the shortcut while you
//!   talk; the app calls [`Utterance::finish`] when you let go.
//! - [`EndWhen::Silence`] (hands-free, from the mic button): it ends by itself
//!   about a second after you stop talking.
//! - [`EndWhen::Live`] (live listening): like `Silence`, but it never gives up
//!   waiting. After each sentence call [`Utterance::next_sentence`] and keep
//!   feeding it; only the last second before speech is kept while it waits.
//!
//! Either way it gives up after [`MAX_SECONDS`], and after
//! [`WAIT_SECONDS`] if it never hears speech in hands-free mode.

use crate::{AdaptiveVad, AudioChunk, VadEvent, CHUNK, SAMPLE_RATE};

/// The longest command Kairo records.
pub const MAX_SECONDS: u32 = 60;
/// Hands-free: how long to wait for you to start talking.
pub const WAIT_SECONDS: u32 = 8;
/// Silence kept before and after the speech, so the first and last sounds aren't cut.
const PAD_CHUNKS: usize = 15;

/// How a recording ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndWhen {
    /// When you let go of the shortcut.
    Released,
    /// About a second after you stop talking.
    Silence,
    /// Live listening: sentence after sentence, until the app stops it.
    Live,
}

/// Where a recording is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// Still listening.
    Listening,
    /// Finished: there is speech to send.
    Ended,
    /// Finished without hearing anything worth sending.
    NothingHeard,
}

/// One command being recorded.
#[derive(Debug)]
pub struct Utterance {
    end: EndWhen,
    vad: AdaptiveVad,
    samples: Vec<f32>,
    /// Chunk index of the first and last speech heard.
    first: Option<usize>,
    last: usize,
    chunks: usize,
    /// Chunks heard while waiting for speech (for [`WAIT_SECONDS`]).
    waited: usize,
    level: f32,
}

impl Utterance {
    /// Start an empty recording.
    pub fn new(end: EndWhen) -> Self {
        Self {
            end,
            vad: AdaptiveVad::default(),
            samples: Vec::with_capacity(SAMPLE_RATE as usize * 8),
            first: None,
            last: 0,
            chunks: 0,
            waited: 0,
            level: 0.0,
        }
    }

    /// Loudness of the latest chunk, 0.0 to 1.0, for a level meter.
    pub fn level(&self) -> f32 {
        self.level
    }

    /// Quiet chunks since the last speech, while the sentence may still go
    /// on. Live listening starts writing down the sentence early on a pause
    /// (speculative start) and throws that away if you carry on talking.
    pub fn pause_chunks(&self) -> u32 {
        self.vad.quiet_chunks()
    }

    /// Has any speech been heard yet?
    pub fn heard_speech(&self) -> bool {
        self.first.is_some()
    }

    /// Add one chunk; says whether the recording should go on.
    pub fn push(&mut self, chunk: &AudioChunk) -> Status {
        self.chunks += 1;
        self.samples.extend_from_slice(&chunk.samples);
        // Speech sits around 0.02–0.2 RMS; stretch it so the meter moves.
        self.level = (chunk.rms() * 6.0).min(1.0);

        // Live, before anyone talks: keep only the last second of quiet.
        let per_second = SAMPLE_RATE as usize / CHUNK;
        if self.end == EndWhen::Live && self.first.is_none() && self.chunks > per_second {
            self.samples.drain(..CHUNK);
            self.chunks -= 1;
        }
        let idx = self.chunks - 1;
        if self.first.is_none() {
            self.waited += 1;
        }

        let ev = self.vad.push(chunk);
        if ev == VadEvent::SpeechStart {
            // The detector needs a few chunks to be sure: speech began then.
            let back = self.vad.start_chunks as usize - 1;
            self.first.get_or_insert(idx.saturating_sub(back));
        }
        if self.vad.voiced() {
            self.last = idx;
        }

        if self.chunks >= MAX_SECONDS as usize * per_second {
            return self.finish();
        }
        if matches!(self.end, EndWhen::Silence | EndWhen::Live) && ev == VadEvent::SpeechEnd {
            return Status::Ended;
        }
        if self.end == EndWhen::Silence
            && self.first.is_none()
            && self.waited >= WAIT_SECONDS as usize * per_second
        {
            return Status::NothingHeard;
        }
        Status::Listening
    }

    /// Stop now (you let go of the shortcut, or pressed stop).
    pub fn finish(&self) -> Status {
        if self.first.is_some() {
            Status::Ended
        } else {
            Status::NothingHeard
        }
    }

    /// Live: forget the sentence just handled and wait for the next one.
    /// The speech detector keeps what it learned about the room.
    pub fn next_sentence(&mut self) {
        self.samples.clear();
        self.first = None;
        self.last = 0;
        self.chunks = 0;
        self.waited = 0;
    }

    /// The speech with a little silence around it, ready for [`crate::wav::encode`].
    /// Empty if nothing was heard.
    pub fn speech(&self) -> &[f32] {
        let Some(first) = self.first else {
            return &[];
        };
        let start = first.saturating_sub(PAD_CHUNKS) * CHUNK;
        let end = ((self.last + 1 + PAD_CHUNKS) * CHUNK).min(self.samples.len());
        &self.samples[start.min(end)..end]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunk(level: f32) -> AudioChunk {
        AudioChunk {
            samples: vec![level; CHUNK],
            speech: None,
        }
    }

    #[test]
    fn hands_free_ends_after_silence_and_trims() {
        let mut u = Utterance::new(EndWhen::Silence);
        for _ in 0..100 {
            assert_eq!(u.push(&chunk(0.001)), Status::Listening);
        }
        for _ in 0..40 {
            assert_eq!(u.push(&chunk(0.2)), Status::Listening);
        }
        let mut status = Status::Listening;
        let mut n = 0;
        while status == Status::Listening {
            status = u.push(&chunk(0.001));
            n += 1;
        }
        assert_eq!(status, Status::Ended);
        assert_eq!(n, 35); // 0.7 s of quiet
                           // 40 speech chunks plus padding on both sides, not the 2 s of quiet before.
        let len = u.speech().len() / CHUNK;
        assert!((40..=40 + 2 * PAD_CHUNKS + 1).contains(&len), "{len}");
    }

    #[test]
    fn hands_free_gives_up_when_nobody_talks() {
        let mut u = Utterance::new(EndWhen::Silence);
        let mut last = Status::Listening;
        for _ in 0..(WAIT_SECONDS as usize * 50) {
            last = u.push(&chunk(0.001));
        }
        assert_eq!(last, Status::NothingHeard);
        assert!(u.speech().is_empty());
    }

    #[test]
    fn live_listens_sentence_after_sentence_and_never_gives_up() {
        let mut u = Utterance::new(EndWhen::Live);
        // A long quiet wait: no "nothing heard", and memory stays small.
        for _ in 0..(WAIT_SECONDS as usize * 50 * 3) {
            assert_eq!(u.push(&chunk(0.001)), Status::Listening);
        }
        assert!(u.samples.len() <= 51 * CHUNK);
        for sentence in 0..2 {
            for _ in 0..30 {
                assert_eq!(
                    u.push(&chunk(0.2)),
                    Status::Listening,
                    "sentence {sentence}"
                );
            }
            let mut s = Status::Listening;
            while s == Status::Listening {
                s = u.push(&chunk(0.001));
            }
            assert_eq!(s, Status::Ended);
            let len = u.speech().len() / CHUNK;
            assert!((30..=30 + 2 * PAD_CHUNKS + 1).contains(&len), "{len}");
            u.next_sentence();
            assert!(u.speech().is_empty());
        }
    }

    #[test]
    fn push_to_talk_waits_for_release() {
        let mut u = Utterance::new(EndWhen::Released);
        for _ in 0..10 {
            u.push(&chunk(0.001));
        }
        assert_eq!(u.finish(), Status::NothingHeard);
        for _ in 0..10 {
            u.push(&chunk(0.2));
        }
        // Long quiet doesn't end push-to-talk.
        for _ in 0..100 {
            assert_eq!(u.push(&chunk(0.001)), Status::Listening);
        }
        assert_eq!(u.finish(), Status::Ended);
        assert!(!u.speech().is_empty());
    }
}
