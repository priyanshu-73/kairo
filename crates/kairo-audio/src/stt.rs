//! **Speech to text on this computer**, with OpenAI's open Whisper model
//! running in whisper.cpp. Nothing you say leaves the machine, and no API
//! key is needed.
//!
//! The model is a file downloaded once (see [`MODELS`]); the app checks it
//! against the SHA-256 below before using it. A short command takes about
//! 0.3-0.6 s on a laptop CPU with the `small` model.
//!
//! [`clean_transcript`] and [`is_stop`] work for any speech-to-text service.

/// A Whisper model Kairo can download.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModelInfo {
    /// Short id saved in settings ("base").
    pub id: &'static str,
    /// What the user sees.
    pub label: &'static str,
    /// File name on disk.
    pub file: &'static str,
    /// Where to get it: pinned to one revision of ggerganov/whisper.cpp on Hugging Face.
    pub url: &'static str,
    /// SHA-256 of the file, hex.
    pub sha256: &'static str,
    /// Size in bytes.
    pub bytes: u64,
    /// The smallest part of Whisper's 30 s window to read (50 steps a
    /// second). Below this, short words like "Stop." come out repeated or
    /// empty. Measured per model.
    pub min_audio_ctx: i32,
}

const REVISION: &str = "5359861c739e955e79d9a303bcbc70fb988958b1";

macro_rules! hf {
    ($file:literal) => {
        concat!(
            "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/",
            $file
        )
    };
}

/// The models offered, smallest first. All are multilingual.
pub const MODELS: &[ModelInfo] = &[
    ModelInfo {
        id: "base",
        label: "Base · 60 MB · fastest, makes more mistakes",
        file: "ggml-base-q5_1.bin",
        url: hf!("ggml-base-q5_1.bin"),
        sha256: "422f1ae452ade6f30a004d7e5c6a43195e4433bc370bf23fac9cc591f01a8898",
        bytes: 59_707_625,
        min_audio_ctx: 384,
    },
    ModelInfo {
        id: "small",
        label: "Small · 190 MB · recommended: quick and accurate",
        file: "ggml-small-q5_1.bin",
        url: hf!("ggml-small-q5_1.bin"),
        sha256: "ae85e4a935d7a567bd102fe55afc16bb595bdb618e11b2fc7591bc08120411bb",
        bytes: 190_085_487,
        min_audio_ctx: 256,
    },
    ModelInfo {
        id: "turbo",
        label: "Large v3 Turbo · 574 MB · most accurate, but slow without a GPU (3-4 s)",
        file: "ggml-large-v3-turbo-q5_0.bin",
        url: hf!("ggml-large-v3-turbo-q5_0.bin"),
        sha256: "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2",
        bytes: 574_041_195,
        min_audio_ctx: 512,
    },
];

/// Look a model up by id.
pub fn model(id: &str) -> Option<&'static ModelInfo> {
    MODELS.iter().find(|m| m.id == id)
}

// Keep the revision in one place for readers; the URLs above embed it.
const _: () = assert!(REVISION.len() == 40);

/// The spoken words only: drops the tags Whisper writes for noise
/// ("[BLANK_AUDIO]", "(music)", "*laughs*", "♪") and the phrases it is known
/// to invent from silence ("Thank you.", "Thanks for watching!").
/// Empty when nothing real was said.
pub fn clean_transcript(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut depth: Option<char> = None;
    for c in text.chars() {
        match (depth, c) {
            (None, '[') => depth = Some(']'),
            (None, '(') => depth = Some(')'),
            (None, '*') => depth = Some('*'),
            (Some(end), c) if c == end => {
                depth = None;
                out.push(' ');
            }
            (Some(_), _) => {}
            (None, '♪' | '♫') => out.push(' '),
            (None, c) => out.push(c),
        }
    }
    let words = collapse_repeats(&out);
    if !words.chars().any(char::is_alphanumeric) {
        return String::new();
    }
    let norm = normalize(&words);
    const INVENTED: &[&str] = &[
        "thank you",
        "thank you very much",
        "thanks for watching",
        "thank you for watching",
        "thanks for listening",
        "please subscribe",
        "subscribe to my channel",
        "you",
        "bye",
        "okay",
        "ok",
        "subtitles by the amara org community",
    ];
    if INVENTED.contains(&norm.as_str()) {
        return String::new();
    }
    words
}

/// Whisper sometimes gets stuck and repeats itself: "Stop. Stop. Stop.",
/// "go to go to go to". Keep the first copy of a repeated phrase. A single
/// word must repeat 3 times ("very very" is real speech); a phrase of 2-4
/// words only twice.
fn collapse_repeats(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    let key: Vec<String> = words.iter().map(|w| normalize(w)).collect();
    let mut out: Vec<&str> = Vec::with_capacity(words.len());
    let mut i = 0;
    'outer: while i < words.len() {
        for n in 1..=4 {
            let need = if n == 1 { 3 } else { 2 };
            let same = |k: usize| {
                i + (k + 1) * n <= words.len() && key[i + k * n..i + (k + 1) * n] == key[i..i + n]
            };
            if key[i].is_empty() || !(1..need).all(same) {
                continue;
            }
            let mut copies = need;
            while same(copies) {
                copies += 1;
            }
            out.extend_from_slice(&words[i..i + n]);
            i += copies * n;
            continue 'outer;
        }
        out.push(words[i]);
        i += 1;
    }
    out.join(" ")
}

/// Lower case, letters, digits, `'` and spaces only.
fn normalize(text: &str) -> String {
    let s: String = text
        .to_lowercase()
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '\'' {
                c
            } else {
                ' '
            }
        })
        .collect();
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Is this a spoken answer to "should I go ahead?": `Some(true)` for yes,
/// `Some(false)` for no, `None` for anything else. Only short replies count
/// ("yes", "yeah go ahead", "no don't"), so a new command that happens to
/// contain "no" is not taken as an answer. When it hears both, it's a no.
pub fn yes_or_no(text: &str) -> Option<bool> {
    const NO: &[&str] = &[
        "no",
        "nope",
        "nah",
        "don't",
        "dont",
        "do not",
        "cancel",
        "stop",
        "wait",
        "deny",
        "negative",
        "not now",
        "never mind",
        "nevermind",
        "nahi",
        "nahin",
        "nai",
        "mat",
        "ruko",
        "rehne do",
        "नहीं",
        "नही",
        "मत",
        "रुको",
        "रहने दो",
    ];
    const YES: &[&str] = &[
        "yes",
        "yeah",
        "yep",
        "yup",
        "ya",
        "sure",
        "ok",
        "okay",
        "go ahead",
        "go",
        "do it",
        "confirm",
        "confirmed",
        "allow",
        "approve",
        "proceed",
        "continue",
        "send it",
        "haan",
        "han",
        "haa",
        "ha",
        "ji",
        "haanji",
        "theek hai",
        "thik hai",
        "karo",
        "kar do",
        "हाँ",
        "हां",
        "हा",
        "जी",
        "ठीक है",
        "करो",
        "कर दो",
    ];
    let t = normalize(text);
    let words: Vec<&str> = t.split_whitespace().collect();
    if words.is_empty() || words.len() > 6 {
        return None;
    }
    // Whole words or whole phrases only: "go" must not match "google".
    let padded = format!(" {} ", words.join(" "));
    let has = |list: &[&str]| list.iter().any(|w| padded.contains(&format!(" {w} ")));
    if has(NO) {
        Some(false)
    } else if has(YES) {
        Some(true)
    } else {
        None
    }
}

/// Is the whole sentence a "stop"? Then the running task stops instead of a
/// new one starting. Only whole sentences count: "stop the timer" is a task.
pub fn is_stop(text: &str) -> bool {
    const STOP: &[&str] = &[
        "stop",
        "stop it",
        "stop now",
        "stop that",
        "stop stop",
        "kairo stop",
        "cancel",
        "cancel that",
        "cancel it",
        "abort",
        "halt",
        "never mind",
        "nevermind",
        "wait",
        "wait wait",
        // Hindi (written as Whisper usually writes it)
        "ruko",
        "ruk jao",
        "bas",
        "bas karo",
        "band karo",
        "रुको",
        "रुक जाओ",
        "बस",
        "बस करो",
        "बंद करो",
    ];
    STOP.contains(&normalize(text).as_str())
}

/// Is the sentence "stop listening"? Then live listening ends.
pub fn is_stop_listening(text: &str) -> bool {
    const END: &[&str] = &[
        "stop listening",
        "kairo stop listening",
        "go to sleep",
        "goodbye kairo",
        "bye kairo",
        "that's all",
        "that is all",
    ];
    END.contains(&normalize(text).as_str())
}

/// Language codes Whisper knows.
const WHISPER_LANGUAGES: &str = "en zh de es ru ko fr ja pt tr pl ca nl ar sv it id hi fi vi he uk el ms cs ro da hu ta no th ur hr bg lt la mi ml cy sk te fa lv bn sr az sl kn et mk br eu is hy ne mn bs kk sq sw gl mr pa si km sn yo so af oc ka be tg sd gu am yi lo uz fo ht ps tk nn mt sa lb my bo tl mg as tt haw ln ha ba jw su yue";

/// Read the language setting ("en", "hi", "en, hi", "auto", "") into what
/// Whisper needs: one known code, or `None` to let it detect the language.
/// Several languages (people who mix Hindi and English) also mean "detect".
pub fn whisper_language(setting: &str) -> Option<String> {
    let words: Vec<String> = setting
        .split(|c: char| !c.is_ascii_alphabetic())
        .filter(|w| !w.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    match words.as_slice() {
        [one] if WHISPER_LANGUAGES.split(' ').any(|l| l == one) => Some(one.clone()),
        _ => None,
    }
}

/// Every language the setting names that Whisper knows ("en, hi" → en, hi).
/// Speech in any other language (a colleague on a call, a video) is ignored.
pub fn whisper_languages(setting: &str) -> Vec<String> {
    setting
        .split(|c: char| !c.is_ascii_alphabetic())
        .filter(|w| !w.is_empty())
        .map(str::to_ascii_lowercase)
        .filter(|w| WHISPER_LANGUAGES.split(' ').any(|l| l == w))
        .collect()
}

/// The one of `spoken` that `probability` rates highest.
#[cfg(feature = "local-stt")]
fn likeliest(spoken: &[String], probability: impl Fn(&str) -> Option<f32>) -> Option<&str> {
    spoken
        .iter()
        .filter_map(|l| Some((l.as_str(), probability(l)?)))
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(l, _)| l)
}

#[cfg(feature = "local-stt")]
pub use local::LocalStt;

#[cfg(feature = "local-stt")]
mod local {
    use std::path::Path;

    use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};

    use super::{clean_transcript, likeliest};
    use crate::AudioError;

    /// A loaded Whisper model. Loading takes a moment; keep it and reuse it.
    pub struct LocalStt {
        ctx: WhisperContext,
        /// Whisper's working memory, made once and reused: building it for
        /// every sentence costs time with the bigger models.
        state: std::sync::Mutex<Option<whisper_rs::WhisperState>>,
        min_audio_ctx: i32,
        threads: usize,
    }

    /// How many threads whisper.cpp uses: three quarters of the CPU's, at most
    /// 8. Using them all is slower as soon as anything else runs, because
    /// every step waits for the slowest thread. On a 4-core, 8-thread i5, 6
    /// threads took 0.8-0.9 s for a short English command; 8 took 1.0-1.7 s.
    fn default_threads() -> usize {
        std::thread::available_parallelism().map_or(4, |n| {
            let n = n.get();
            (n - n / 4).clamp(1, 8)
        })
    }

    impl std::fmt::Debug for LocalStt {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("LocalStt")
        }
    }

    /// Below this average word confidence (0–1), a sentence is a guess, not
    /// something you clearly said. Clear speech scores about 0.7 and up;
    /// far-away talk and music about 0.3.
    const MIN_CONFIDENCE: f32 = 0.45;

    /// Whisper thinks this segment is not speech, and its words don't
    /// change its mind: a high no-speech guess with unsure words (or none).
    pub(super) fn not_speech(no_speech: f32, confidence: Option<f32>) -> bool {
        no_speech > 0.6 && confidence.is_none_or(|c| c < SURE_WORDS)
    }

    /// Words this sure are speech, whatever the no-speech guess says. Spoken
    /// commands that whisper still called "not speech" scored 0.59 and 0.85;
    /// noise with made-up words is below 0.45.
    const SURE_WORDS: f32 = 0.5;

    /// How sure whisper was of the words in a segment, on average (its
    /// markers such as `[_BEG_]` and `<|endoftext|>` don't count). `None` if
    /// it has no words.
    fn mean_word_confidence(seg: &whisper_rs::WhisperSegment<'_>) -> Option<f32> {
        let (mut sum, mut n) = (0.0f32, 0u32);
        for i in 0..seg.n_tokens() {
            let Some(t) = seg.get_token(i) else { continue };
            let special = t
                .to_str_lossy()
                .map(|s| s.starts_with("[_") || s.starts_with("<|"))
                .unwrap_or(true);
            if !special {
                sum += t.token_probability();
                n += 1;
            }
        }
        (n > 0).then(|| sum / n as f32)
    }

    /// How much of whisper's 30 s window (1500 steps, 50 a second) to use:
    /// the speech plus a second, rounded up to a multiple of 64, at least `min`.
    pub(super) fn audio_ctx(secs: f32, min: i32) -> i32 {
        let steps = ((secs + 1.0) * 50.0).ceil() as i32;
        (((steps + 63) / 64) * 64).max(min).min(1500)
    }

    impl LocalStt {
        /// Load a model file (checked by the caller).
        pub fn load(path: &Path, info: &super::ModelInfo) -> Result<Self, AudioError> {
            static HOOKS: std::sync::Once = std::sync::Once::new();
            // Send whisper.cpp's own chatter to our logs instead of stderr.
            HOOKS.call_once(whisper_rs::install_logging_hooks);
            let path = path.to_str().ok_or_else(|| {
                AudioError("the speech model's folder name isn't valid text".into())
            })?;
            let ctx = WhisperContext::new_with_params(path, WhisperContextParameters::default())
                .map_err(|e| AudioError(format!("could not load the speech model: {e}")))?;
            let stt = Self {
                ctx,
                state: std::sync::Mutex::new(None),
                min_audio_ctx: info.min_audio_ctx,
                threads: default_threads(),
            };
            // The first run sets whisper.cpp up and is several times slower
            // than the rest: do it now, while nobody is waiting.
            stt.transcribe(&[0.0; crate::SAMPLE_RATE as usize], Some("en"))?;
            Ok(stt)
        }

        /// Use this many threads (for timing; see `examples/transcribe.rs`).
        pub fn with_threads(mut self, threads: usize) -> Self {
            self.threads = threads.max(1);
            self
        }

        /// Turn 16 kHz mono samples into words. `language`: "en", "hi", …;
        /// `None` detects it. Runs on the CPU: call it off the UI thread.
        pub fn transcribe(
            &self,
            samples: &[f32],
            language: Option<&str>,
        ) -> Result<String, AudioError> {
            self.transcribe_among(samples, language, &[], false)
        }

        /// Like [`Self::transcribe`], but with no `language` it is the
        /// likeliest of `spoken` (when given), not of all 100 or so. With
        /// `only_spoken`, speech that sounds most like another language is
        /// someone else's: nothing comes back.
        pub fn transcribe_among(
            &self,
            samples: &[f32],
            language: Option<&str>,
            spoken: &[String],
            only_spoken: bool,
        ) -> Result<String, AudioError> {
            // Whisper needs at least a second of audio; pad short commands with quiet.
            let mut audio = samples.to_vec();
            let min = crate::SAMPLE_RATE as usize + crate::SAMPLE_RATE as usize / 10;
            if audio.len() < min {
                audio.resize(min, 0.0);
            }
            let mut slot = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if slot.is_none() {
                *slot = Some(
                    self.ctx
                        .create_state()
                        .map_err(|e| AudioError(format!("speech model: {e}")))?,
                );
            }
            let state = slot.as_mut().expect("just made");
            let secs = audio.len() as f32 / crate::SAMPLE_RATE as f32;
            let threads = self.threads;
            let mut language = language;
            if language.is_none() && !spoken.is_empty() {
                let detect = |e| AudioError(format!("speech model: {e}"));
                state.pcm_to_mel(&audio, threads).map_err(detect)?;
                let (top, probs) = state.lang_detect(0, threads).map_err(detect)?;
                let top = whisper_rs::get_lang_str(top);
                if only_spoken && top.is_some_and(|l| !spoken.iter().any(|s| s == l)) {
                    // The language code only, never the words.
                    tracing::info!(language = top, "ignored: other language");
                    return Ok(String::new());
                }
                language = likeliest(spoken, |l| {
                    let id = whisper_rs::get_lang_id(l)?;
                    probs.get(usize::try_from(id).ok()?).copied()
                });
            }
            let mut p = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
            // Whisper always reads a 30 s window. Telling it how much is really
            // there makes a short command 4-6x faster with the same words.
            p.set_audio_ctx(audio_ctx(secs, self.min_audio_ctx));
            // People speak ~3 words a second; a cap stops a stuck model from
            // repeating itself ("go to go to go to…") for seconds.
            p.set_max_tokens((secs * 8.0) as i32 + 16);
            p.set_n_threads(threads as i32);
            p.set_language(Some(language.unwrap_or("auto")));
            p.set_translate(false);
            p.set_no_context(true);
            p.set_single_segment(true);
            p.set_no_timestamps(true);
            p.set_suppress_blank(true);
            p.set_suppress_nst(true);
            p.set_print_special(false);
            p.set_print_progress(false);
            p.set_print_realtime(false);
            p.set_print_timestamps(false);
            state
                .full(p, &audio)
                .map_err(|e| AudioError(format!("speech model: {e}")))?;
            let mut text = String::new();
            for seg in state.as_iter() {
                let no_speech = seg.no_speech_probability();
                let confidence = mean_word_confidence(&seg);
                // Not speech, as whisper itself does it: the model thinks it is
                // not speech *and* the words are unsure. Its no-speech guess
                // alone is often high for clear, short commands (0.67 for a
                // spoken command at -16 dB), so on its own it isn't enough.
                if not_speech(no_speech, confidence) {
                    // Numbers only, never the words.
                    tracing::info!(
                        no_speech = %format!("{no_speech:.2}"),
                        confidence = %confidence.map_or("-".into(), |c| format!("{c:.2}")),
                        "dropped: not speech"
                    );
                    continue;
                }
                // Words the model was guessing at ("And what floats list"
                // from a video or a colleague across the room) are dropped:
                // a wrong command is worse than asking again.
                if confidence.is_some_and(|c| c < MIN_CONFIDENCE) {
                    tracing::info!(
                        confidence = %confidence.map_or("-".into(), |c| format!("{c:.2}")),
                        "dropped unsure speech"
                    );
                    continue;
                }
                if let Ok(s) = seg.to_str_lossy() {
                    text.push_str(&s);
                    text.push(' ');
                }
            }
            Ok(clean_transcript(&text))
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_stuck_model_repeating_itself_is_cut_to_one_copy() {
        assert_eq!(clean_transcript("Stop. Stop. Stop. Stop. Stop"), "Stop.");
        assert_eq!(
            clean_transcript("Open setting. Open setting."),
            "Open setting."
        );
        assert_eq!(
            clean_transcript("Send Hi to go to go to go to go to"),
            "Send Hi to go to"
        );
        assert_eq!(clean_transcript("... ... ... ..."), "");
        // Real speech stays as it is.
        assert_eq!(clean_transcript("very very good"), "very very good");
        assert_eq!(clean_transcript("no no no"), "no");
        assert_eq!(
            clean_transcript("Open Microsoft Teams and send hi to Sumit."),
            "Open Microsoft Teams and send hi to Sumit."
        );
    }

    #[cfg(feature = "local-stt")]
    #[test]
    fn picks_the_likeliest_spoken_language() {
        // Spanish scored highest overall, but you speak English and Hindi.
        let p = |l: &str| match l {
            "es" => Some(0.6),
            "hi" => Some(0.3),
            "en" => Some(0.1),
            _ => None,
        };
        let spoken = whisper_languages("en, hi");
        assert_eq!(super::likeliest(&spoken, p), Some("hi"));
        assert_eq!(super::likeliest(&[], p), None);
    }

    #[test]
    fn reads_the_language_setting() {
        assert_eq!(whisper_language("hi").as_deref(), Some("hi"));
        assert_eq!(whisper_language(" EN ").as_deref(), Some("en"));
        assert_eq!(whisper_language("en, hi"), None);
        assert_eq!(whisper_language("eh, hi"), None);
        assert_eq!(whisper_language("hindi"), None);
        assert_eq!(whisper_language("auto"), None);
        assert_eq!(whisper_languages("en, hi"), vec!["en", "hi"]);
        assert_eq!(whisper_languages("eh, hi"), vec!["hi"]);
        assert!(whisper_languages("auto").is_empty());
        assert_eq!(whisper_language(""), None);
    }

    #[cfg(feature = "local-stt")]
    #[test]
    fn whisper_reads_only_as_much_as_was_said() {
        assert_eq!(super::local::audio_ctx(1.1, 256), 256);
        assert_eq!(super::local::audio_ctx(4.6, 256), 320);
        assert_eq!(super::local::audio_ctx(4.6, 512), 512);
        assert_eq!(super::local::audio_ctx(60.0, 256), 1500);
    }

    #[cfg(feature = "local-stt")]
    #[test]
    fn clear_words_count_even_when_whisper_guesses_not_speech() {
        use super::local::not_speech;
        // A clear command whisper still scored 0.67 "not speech".
        assert!(!not_speech(0.67, Some(0.85)));
        assert!(!not_speech(0.73, Some(0.59)));
        // Noise: a high no-speech guess and unsure or no words.
        assert!(not_speech(0.94, Some(0.4)));
        assert!(not_speech(0.7, None));
        // A low no-speech guess never drops anything here.
        assert!(!not_speech(0.3, Some(0.2)));
    }

    use super::*;

    #[test]
    fn noise_tags_and_invented_phrases_are_dropped() {
        assert_eq!(clean_transcript(" [BLANK_AUDIO] "), "");
        assert_eq!(clean_transcript("(music) ♪ ♪"), "");
        assert_eq!(clean_transcript(" Thank you."), "");
        assert_eq!(
            clean_transcript(" (coughs) Send hi to Sumit Athani."),
            "Send hi to Sumit Athani."
        );
        assert_eq!(
            clean_transcript("Thank you, now open Teams"),
            "Thank you, now open Teams"
        );
    }

    #[test]
    fn stop_only_as_a_whole_sentence() {
        assert!(is_stop("Stop."));
        assert!(is_stop("Cancel that!"));
        assert!(is_stop("ruko"));
        assert!(!is_stop("stop the timer"));
        assert!(is_stop_listening("Stop listening."));
        assert!(!is_stop_listening("stop"));
    }

    #[test]
    fn catalog_is_pinned_and_hashed() {
        for m in MODELS {
            assert!(m.url.contains(REVISION) && m.url.ends_with(m.file));
            assert_eq!(m.sha256.len(), 64);
        }
        assert_eq!(model("base").unwrap().file, "ggml-base-q5_1.bin");
    }

    #[test]
    fn short_spoken_answers_are_yes_or_no() {
        for y in [
            "Yes.",
            "yeah go ahead",
            "Okay, do it",
            "haan",
            "हाँ",
            "theek hai",
        ] {
            assert_eq!(yes_or_no(y), Some(true), "{y}");
        }
        for n in ["No.", "no don't", "Nahi", "मत करो", "wait", "yes, no, stop"] {
            assert_eq!(yes_or_no(n), Some(false), "{n}");
        }
        for other in [
            "open google",
            "maybe later",
            "",
            "go to the downloads folder and open it now please",
        ] {
            assert_eq!(yes_or_no(other), None, "{other}");
        }
    }
}
