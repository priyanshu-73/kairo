//! **Voice**: talk to Kairo instead of typing.
//!
//! Ways to talk (Settings → Voice):
//! - **Live**: tap the open shortcut (Alt+Space) once and just
//!   talk, sentence after sentence, like talking to a person. Each sentence
//!   runs as soon as you pause. Talk while Kairo works and each command
//!   waits its turn (it starts when the running task ends); say "stop" to
//!   stop it and forget the waiting ones. Tap the shortcut again, say "stop listening", or stay
//!   quiet for three minutes to end.
//! - **Hold to talk** (the default): hold the shortcut while you speak. Each
//!   sentence runs as soon as you pause, while you still hold it; letting go
//!   sends what you were saying and turns the microphone off. Kairo keeps
//!   working after you let go. A quick tap still opens the type-in panel.
//! - **The microphone button** in the panel does the same as the shortcut.
//!
//! The microphone goes through noise reduction first (`kairo_audio::denoise`).
//! Live listening starts writing a sentence down during a short pause and
//! drops that draft if you carry on talking (speculative start).
//!
//! Speech becomes text **on this computer** with a Whisper model downloaded
//! once (nothing you say leaves the machine), or, if you prefer, with a
//! provider's speech-to-text API. Audio stays in memory only.
//!
//! While Kairo reads a reply aloud the microphone is ignored, so it never
//! takes its own voice for a command.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use kairo_audio::listen::{EndWhen, Status, Utterance};
use kairo_audio::mic::Mic;
use kairo_audio::stt::{clean_transcript, is_stop, is_stop_listening, yes_or_no};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::mpsc;

use crate::commands::session::MESSAGE_EVENT;
use crate::state::AppState;

/// Event: what the voice input is doing (payload [`VoiceState`]).
pub const STATE_EVENT: &str = "voice://state";
/// Event: microphone loudness 0.0–1.0, about 12 times a second, while listening.
pub const LEVEL_EVENT: &str = "voice://level";

/// A press shorter than this is a tap (open the panel), not push-to-talk.
const TAP: Duration = Duration::from_millis(350);
/// Audio still recorded after you let go or press stop.
const TAIL: Duration = Duration::from_millis(300);
/// A microphone that sends nothing for this many tries of 100 ms is not working.
const SILENT_AFTER: u32 = 20;
/// Live listening ends after this long without speech.
const LIVE_IDLE: Duration = Duration::from_secs(180);

/// Shown when you try to talk while voice is switched off.
const VOICE_OFF: &str = "Talk to Kairo is off. Turn it on in Settings → Voice.";

/// What the voice input is doing.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum VoiceState {
    /// Not listening.
    Idle,
    /// The microphone is on.
    Listening {
        /// Live listening (sentence after sentence) rather than one command.
        live: bool,
    },
    /// Turning one recording into words.
    Transcribing,
    /// These words were heard and are being run.
    Heard {
        /// What you said.
        text: String,
    },
}

/// The recording in progress, if any. Managed by Tauri.
#[derive(Default)]
pub struct Voice {
    active: Mutex<Option<Active>>,
    next: AtomicU64,
}

struct Active {
    id: u64,
    /// Hold to talk: when the shortcut went down.
    pressed_at: Option<Instant>,
    /// Live listening.
    live: bool,
    /// Stop recording and send what was said.
    finish: Arc<AtomicBool>,
    /// Throw the recording away / end live listening.
    cancel: Arc<AtomicBool>,
}

fn emit(app: &AppHandle, s: VoiceState) {
    let _ = app.emit(STATE_EVENT, s);
}

fn tell(app: &AppHandle, text: impl Into<String>) {
    let _ = app.emit(MESSAGE_EVENT, text.into());
}

/// Forget recording `id` if it is still the current one.
fn clear(app: &AppHandle, id: u64) {
    if let Some(v) = app.try_state::<Voice>() {
        let mut a = v.active.lock().expect("voice state");
        if a.as_ref().is_some_and(|a| a.id == id) {
            *a = None;
        }
    }
}

/// Is live listening on right now?
fn live_on(app: &AppHandle) -> bool {
    app.try_state::<Voice>().is_some_and(|v| {
        v.active
            .lock()
            .expect("voice state")
            .as_ref()
            .is_some_and(|a| a.live)
    })
}

// ---- Speech to text ---------------------------------------------------------

/// Where speech goes to become text, chosen in Settings → Voice.
#[derive(Clone)]
enum Stt {
    /// Whisper on this computer.
    Local {
        model: String,
        language: Option<String>,
        /// The languages you speak, when there are several.
        spoken: Vec<String>,
        /// Ignore speech in any other language.
        only_spoken: bool,
    },
    /// A provider's `/audio/transcriptions` API.
    Provider {
        profile: kairo_providers::ProviderProfile,
        key: Option<kairo_keys::ApiKey>,
        model: String,
        language: Option<String>,
    },
}

/// How voice is set up, read once when listening starts.
struct Setup {
    stt: Stt,
    live: bool,
}

/// Noise reduction on (from Settings; read when the microphone opens).
static DENOISE: AtomicBool = AtomicBool::new(true);

// ---- Near-voice gate ------------------------------------------------------------
//
// You sit about half a metre from the microphone; other people and speakers
// are further away, and every doubling of distance makes a voice about 6 dB
// quieter. Kairo learns how loud *your* commands are (every command it
// takes, and hold-to-talk) and in live listening ignores speech far quieter
// than that.

/// Near-voice gate on (from Settings; read when listening starts).
static NEAR: AtomicBool = AtomicBool::new(true);

/// Ignore speech this many dB below your usual level (about 4× further away).
const NEAR_MARGIN_DB: f32 = 12.0;

/// Commands needed before the gate trusts what it learned.
const NEAR_MIN_SAMPLES: u32 = 3;

/// How loud your commands usually are.
#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
struct VoiceLevel {
    /// Running average, dB.
    db: f32,
    /// How many commands it is based on.
    n: u32,
}

impl VoiceLevel {
    /// Fold in one more command: a plain average for the first few, then a
    /// slow-moving one, so one shout or whisper doesn't move it far.
    fn learn(self, db: f32) -> Self {
        let n = self.n.saturating_add(1);
        let weight = (1.0 / n as f32).max(0.15);
        Self {
            db: self.db + (db - self.db) * weight,
            n,
        }
    }

    /// Is `db` too quiet to be you?
    #[cfg(test)]
    fn far(&self, db: f32) -> bool {
        self.far_by(db, NEAR_MARGIN_DB)
    }

    fn far_by(&self, db: f32, margin: f32) -> bool {
        self.n >= NEAR_MIN_SAMPLES && db < self.db - margin
    }
}

static LEVEL: std::sync::Mutex<Option<VoiceLevel>> = std::sync::Mutex::new(None);

fn level_file(app: &AppHandle) -> Option<std::path::PathBuf> {
    use tauri::Manager as _;
    app.path()
        .app_config_dir()
        .ok()
        .map(|d| d.join("voice_level.json"))
}

/// Read the learned level once (it lives next to the settings).
fn load_level(app: &AppHandle) {
    let mut g = LEVEL.lock().unwrap_or_else(|e| e.into_inner());
    if g.is_none() {
        *g = level_file(app)
            .and_then(|f| std::fs::read(f).ok())
            .and_then(|b| serde_json::from_slice(&b).ok());
    }
}

/// Remember the level of a command that was surely you.
fn learn_level(app: &AppHandle, db: f32) {
    let next = {
        let mut g = LEVEL.lock().unwrap_or_else(|e| e.into_inner());
        let next = match *g {
            Some(l) => l.learn(db),
            None => VoiceLevel { db, n: 1 },
        };
        *g = Some(next);
        next
    };
    if let (Some(f), Ok(json)) = (level_file(app), serde_json::to_vec(&next)) {
        let _ = std::fs::write(f, json);
    }
}

/// Is this speech too quiet to be you (when the gate is on and has learned)?
/// `live`: hands-free listening. While you hold the shortcut you are surely
/// talking, but your level swings (−10 to −30 dB), so only speech far below
/// it, like a video in the background, is left out.
fn too_far(db: Option<f32>, live: bool) -> Option<(f32, f32)> {
    if !NEAR.load(Ordering::Relaxed) {
        return None;
    }
    let db = db?;
    let l = (*LEVEL.lock().unwrap_or_else(|e| e.into_inner()))?;
    let margin = if live { NEAR_MARGIN_DB } else { HOLD_MARGIN_DB };
    l.far_by(db, margin).then_some((db, l.db))
}

/// See [`too_far`].
const HOLD_MARGIN_DB: f32 = 18.0;

fn open_mic() -> Result<Mic, kairo_audio::AudioError> {
    Mic::open_with(DENOISE.load(Ordering::Relaxed))
}

/// At startup, load and warm up the local speech model in the background
/// (if voice uses it and it is downloaded), so the first sentence you say is
/// as quick as the rest. Says so if the model is missing or doesn't load.
pub fn warm_up(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let model = {
            let state = app.state::<AppState>();
            let s = state.settings.lock().await;
            // During first-run setup its own Voice page offers the download.
            (s.onboarded && s.voice_enabled && s.voice_engine == "local")
                .then(|| s.voice_local_model.clone())
        };
        let Some(model) = model else { return };
        let started = Instant::now();
        let a = app.clone();
        let loaded =
            tauri::async_runtime::spawn_blocking(move || crate::speech_model::load(&a, &model))
                .await
                .unwrap_or_else(|e| Err(e.to_string()));
        if let Err(why) = loaded {
            // Give the badge's page a moment to load, or it misses the message.
            tokio::time::sleep(Duration::from_millis(1500).saturating_sub(started.elapsed())).await;
            show_problem(&app, why);
        }
    });
}

async fn setup(app: &AppHandle) -> Result<Setup, String> {
    let state = app.state::<AppState>();
    let s = state.settings.lock().await;
    if !s.voice_enabled {
        return Err(VOICE_OFF.into());
    }
    let language = kairo_audio::stt::whisper_language(s.spoken_languages());
    let live = s.voice_mode != "hold";
    DENOISE.store(s.noise_reduction, Ordering::Relaxed);
    NEAR.store(s.voice_near_only, Ordering::Relaxed);
    load_level(app);
    if s.voice_engine != "provider" {
        let model = s.voice_local_model.clone();
        let m = kairo_audio::stt::model(&model).ok_or_else(|| {
            format!("unknown speech model {model:?}: choose one in Settings → Voice")
        })?;
        if !crate::speech_model::path(app, m).is_ok_and(|p| p.is_file()) {
            return Err(format!(
                "Voice works on this computer once its speech model is downloaded ({}). \
                 Open Settings → Voice and press Download.",
                m.label
            ));
        }
        return Ok(Setup {
            stt: Stt::Local {
                model,
                language,
                spoken: kairo_audio::stt::whisper_languages(s.spoken_languages()),
                // Only live listening ignores other languages: with hold to
                // talk it is always you, so the likeliest of yours is used
                // (Whisper once took a short command for Spanish).
                only_spoken: live,
            },
            live,
        });
    }
    let profile = s
        .voice_profile()
        .cloned()
        .ok_or_else(|| {
            "Voice through a provider needs an OpenAI or OpenAI-compatible profile with speech-to-text. \
             Or choose \"On this PC\" in Settings → Voice."
                .to_string()
        })?;
    // Cloud voice sends your voice to that company: only with the consent
    // from setup, and only to a speech model the server listed.
    if let Some(new) = crate::onboarding::not_agreed(&s) {
        crate::windows::onboarding::show_consent(app);
        return Err(format!(
            "Voice now goes to {new}. Agree to that in setup first (it just opened)."
        ));
    }
    if s.voice_model.trim().is_empty() {
        return Err(format!(
            "Pick a cloud speech model for \"{}\" in Settings → Voice. Kairo lists only the ones it has.",
            profile.name
        ));
    }
    let key = state.keys.get(&profile.id).map_err(|e| e.to_string())?;
    if key.is_none() && profile.kind.needs_key() {
        return Err(format!(
            "Voice uses the \"{}\" profile, which has no API key yet. Add it in Settings.",
            profile.name
        ));
    }
    Ok(Setup {
        stt: Stt::Provider {
            profile,
            key,
            model: s.voice_model.clone(),
            language,
        },
        live,
    })
}

/// Turn one recording into words ("" if nothing real was said).
async fn transcribe(app: &AppHandle, stt: &Stt, samples: Vec<f32>) -> Result<String, String> {
    let started = Instant::now();
    let audio_ms = samples.len() as u64 * 1000 / u64::from(kairo_audio::SAMPLE_RATE);
    let local = matches!(stt, Stt::Local { .. });
    let out = transcribe_now(app, stt, samples).await;
    // Timing only, never the words.
    tracing::info!(
        audio_ms,
        took_ms = started.elapsed().as_millis() as u64,
        local,
        "transcribed"
    );
    out
}

async fn transcribe_now(app: &AppHandle, stt: &Stt, samples: Vec<f32>) -> Result<String, String> {
    match stt {
        Stt::Local {
            model,
            language,
            spoken,
            only_spoken,
        } => {
            let app = app.clone();
            let model = model.clone();
            let language = language.clone();
            let spoken = spoken.clone();
            let only_spoken = *only_spoken;
            tauri::async_runtime::spawn_blocking(move || {
                let whisper = crate::speech_model::load(&app, &model)?;
                whisper
                    .transcribe_among(&samples, language.as_deref(), &spoken, only_spoken)
                    .map_err(|e| e.to_string())
            })
            .await
            .map_err(|e| e.to_string())?
        }
        Stt::Provider {
            profile,
            key,
            model,
            language,
        } => {
            let wav = kairo_audio::wav::encode(&samples);
            kairo_providers::transcribe::transcribe(
                profile,
                key.clone(),
                model,
                language.as_deref(),
                wav,
            )
            .await
            .map(|t| clean_transcript(&t))
            .map_err(|e| e.to_string())
        }
    }
}

// ---- Starting and stopping ---------------------------------------------------

/// Start a recording unless one is running.
fn begin(
    app: &AppHandle,
    pressed_at: Option<Instant>,
    live: bool,
) -> Option<(u64, Arc<AtomicBool>, Arc<AtomicBool>)> {
    let v = app.try_state::<Voice>()?;
    let mut a = v.active.lock().expect("voice state");
    if a.is_some() {
        return None;
    }
    let id = v.next.fetch_add(1, Ordering::Relaxed);
    let finish = Arc::new(AtomicBool::new(false));
    let cancel = Arc::new(AtomicBool::new(false));
    *a = Some(Active {
        id,
        pressed_at,
        live,
        finish: finish.clone(),
        cancel: cancel.clone(),
    });
    Some((id, finish, cancel))
}

/// Open the panel (without taking the keyboard) and say what went wrong. A
/// plain [`tell`] is easy to miss: with the panel shut and no task running,
/// nothing shows it.
fn show_problem(app: &AppHandle, why: impl Into<String>) {
    let why = why.into();
    tracing::warn!(error = %why, "voice problem");
    crate::windows::badge::set_open(app, true, false);
    tell(app, why);
}

/// The open shortcut went down (voice on).
/// - Live: start listening, or stop if already listening.
/// - Hold to talk: start recording at once, so the first word isn't lost.
pub async fn press(app: &AppHandle, at: Instant) {
    if live_on(app) {
        stop_live(app, "Stopped listening.");
        return;
    }
    let setup = match setup(app).await {
        Ok(s) => s,
        Err(why) => return show_problem(app, why),
    };
    if setup.live {
        start_live(app, setup.stt);
        return;
    }
    let Some((id, finish, cancel)) = begin(app, Some(at), false) else {
        return;
    };
    // Holding (or letting go of) the shortcut isn't you taking over: Kairo
    // may already be working on your first sentence.
    kairo_input::talk_key(true);
    run_sentences(app, setup.stt, Mode::Hold, id, finish, cancel);
}

/// The open shortcut came up (`at`: when the key was let go). Hold to talk:
/// a tap opens the panel, a hold sends what you said. Live: nothing.
pub fn release(app: &AppHandle, at: Instant) {
    kairo_input::talk_key(false);
    let Some(v) = app.try_state::<Voice>() else {
        return;
    };
    let mut a = v.active.lock().expect("voice state");
    let Some(active) = a.as_ref() else { return };
    let Some(pressed) = active.pressed_at else {
        return;
    };
    if at.saturating_duration_since(pressed) < TAP {
        active.cancel.store(true, Ordering::Relaxed);
        *a = None;
        drop(a);
        crate::windows::badge::toggle(app);
    } else {
        active.finish.store(true, Ordering::Relaxed);
    }
}

/// When the open shortcut went down while voice is off.
static OFF_PRESSED: Mutex<Option<Instant>> = Mutex::new(None);

/// The open shortcut went down while voice is off.
pub fn press_while_off(at: Instant) {
    *OFF_PRESSED.lock().unwrap_or_else(|e| e.into_inner()) = Some(at);
}

/// The open shortcut came up while voice is off. Holding it means you were
/// talking: say why nothing was heard.
pub fn release_while_off(app: &AppHandle, at: Instant) {
    let pressed = OFF_PRESSED.lock().unwrap_or_else(|e| e.into_inner()).take();
    if pressed.is_some_and(|p| at.saturating_duration_since(p) >= TAP) {
        show_problem(app, VOICE_OFF);
    }
}

/// Microphone button: in live mode start or stop live listening; otherwise
/// listen to one command until you stop talking.
pub async fn mic_button(app: &AppHandle) -> Result<(), String> {
    if live_on(app) {
        stop_live(app, "Stopped listening.");
        return Ok(());
    }
    let setup = setup(app).await?;
    if setup.live {
        start_live(app, setup.stt);
        return Ok(());
    }
    let Some((id, finish, cancel)) = begin(app, None, false) else {
        return Ok(()); // already listening
    };
    spawn_single(
        app.clone(),
        id,
        EndWhen::Silence,
        Duration::ZERO,
        finish,
        cancel,
        setup.stt,
    );
    Ok(())
}

/// Stop listening now and send what was said so far (one command), or end
/// live listening.
pub fn finish(app: &AppHandle) {
    if live_on(app) {
        stop_live(app, "Stopped listening.");
        return;
    }
    if let Some(v) = app.try_state::<Voice>() {
        if let Some(a) = v.active.lock().expect("voice state").as_ref() {
            a.finish.store(true, Ordering::Relaxed);
        }
    }
}

/// Throw the recording away and end live listening (kill switch, Escape).
pub fn cancel(app: &AppHandle) {
    kairo_audio::speech::stop();
    if let Some(v) = app.try_state::<Voice>() {
        if let Some(a) = v.active.lock().expect("voice state").take() {
            a.cancel.store(true, Ordering::Relaxed);
            emit(app, VoiceState::Idle);
        }
    }
}

fn stop_live(app: &AppHandle, why: &str) {
    cancel(app);
    tell(app, why);
}

/// Is the microphone on (live listening, or holding the shortcut)?
pub fn is_listening(app: &AppHandle) -> bool {
    app.try_state::<Voice>()
        .is_some_and(|v| v.active.lock().expect("voice state").is_some())
}

// ---- One command (hold to talk, or the mic button in that mode) ---------------

fn spawn_single(
    app: AppHandle,
    id: u64,
    end: EndWhen,
    announce_after: Duration,
    finish: Arc<AtomicBool>,
    cancel: Arc<AtomicBool>,
    stt: Stt,
) {
    let spawned = std::thread::Builder::new()
        .name("kairo-listen".into())
        .spawn(
            move || match record(&app, end, announce_after, &finish, &cancel) {
                Recording::Cancelled => clear(&app, id),
                Recording::Failed(why) => {
                    clear(&app, id);
                    emit(&app, VoiceState::Idle);
                    tracing::warn!(error = %why, "microphone");
                    show_problem(&app, format!("Microphone: {why}"));
                }
                Recording::Nothing { announced } => {
                    clear(&app, id);
                    emit(&app, VoiceState::Idle);
                    if announced {
                        show_problem(
                            &app,
                            "I didn't hear anything. Hold the shortcut while you talk.",
                        );
                    }
                }
                Recording::Speech(samples) => {
                    emit(&app, VoiceState::Transcribing);
                    let level = kairo_audio::speech_level_db(&samples);
                    tauri::async_runtime::spawn(async move {
                        let t = Instant::now();
                        let text = transcribe(&app, &stt, samples).await;
                        clear(&app, id);
                        emit(&app, VoiceState::Idle);
                        if cancel.load(Ordering::Relaxed) {
                            return;
                        }
                        match text {
                            Ok(text) if text.is_empty() => {
                                // How loud it was tells a quiet or broken
                                // microphone from a noisy room.
                                tracing::info!(
                                    level_db = ?level.map(f32::round),
                                    "no words in what was heard"
                                );
                                show_problem(
                                    &app,
                                    "I didn't catch that. Try again a little closer to the microphone.",
                                )
                            }
                            Ok(text) => {
                                tracing::info!(
                                    ms = t.elapsed().as_millis() as u64,
                                    chars = text.chars().count(),
                                    level_db = ?level.map(f32::round),
                                    "heard"
                                );
                                act_on(&app, text, false, false, level).await;
                            }
                            Err(e) => show_problem(
                                &app,
                                format!("Couldn't turn your voice into text: {e}"),
                            ),
                        }
                    });
                }
            },
        );
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "could not start listening");
    }
}

enum Recording {
    Cancelled,
    Failed(String),
    Nothing { announced: bool },
    Speech(Vec<f32>),
}

/// Runs on its own thread: the microphone hands out chunks every 20 ms.
fn record(
    app: &AppHandle,
    end: EndWhen,
    announce_after: Duration,
    finish: &AtomicBool,
    cancel: &AtomicBool,
) -> Recording {
    // Don't record Kairo's own voice.
    kairo_audio::speech::stop();
    let mic = match open_mic() {
        Ok(m) => m,
        Err(e) => return Recording::Failed(e.to_string()),
    };
    tracing::info!(device = %mic.device, "listening");
    let started = Instant::now();
    let mut u = Utterance::new(end);
    let mut announced = false;
    let mut chunks = 0u32;
    let mut silent_device = 0u32;
    let mut tail: Option<Instant> = None;
    let status = loop {
        if cancel.load(Ordering::Relaxed) {
            return Recording::Cancelled;
        }
        if !announced && started.elapsed() >= announce_after {
            announced = true;
            emit(app, VoiceState::Listening { live: false });
        }
        // People let go of the key on their last word: keep listening a moment.
        if finish.load(Ordering::Relaxed) {
            let until = *tail.get_or_insert_with(|| Instant::now() + TAIL);
            if Instant::now() >= until {
                break u.finish();
            }
        }
        let Some(chunk) = mic.next(Duration::from_millis(100)) else {
            silent_device += 1;
            if silent_device >= SILENT_AFTER {
                return Recording::Failed(mic.gave_no_sound());
            }
            continue;
        };
        silent_device = 0;
        chunks += 1;
        let s = u.push(&chunk);
        if announced && chunks % 4 == 0 {
            let _ = app.emit(LEVEL_EVENT, u.level());
        }
        if s != Status::Listening {
            break s;
        }
    };
    drop(mic); // microphone off before the (slower) transcription
    match status {
        Status::Ended => Recording::Speech(u.speech().to_vec()),
        _ => Recording::Nothing { announced },
    }
}

// ---- Live listening ------------------------------------------------------------

/// What the microphone loop tells the transcriber.
enum Heard {
    /// A pause that may end the sentence: start writing it down now.
    Draft { id: u64, samples: Vec<f32> },
    /// The sentence did end, with nothing said since draft `id`: use it.
    Commit { id: u64 },
    /// The sentence ended (no usable draft): write this down.
    Sentence(Vec<f32>),
}

/// A sentence being written down early: its id, when it started, how loud
/// it was, the job.
type Draft = (
    u64,
    Instant,
    Option<f32>,
    tauri::async_runtime::JoinHandle<Result<String, String>>,
);

/// Quiet chunks before a draft starts (12 × 20 ms = 0.24 s). The sentence
/// only ends after 0.7 s, so a draft saves about half a second per command.
const DRAFT_AFTER: u32 = 12;

fn start_live(app: &AppHandle, stt: Stt) {
    let Some((id, finish, cancel)) = begin(app, None, true) else {
        return;
    };
    run_sentences(app, stt, Mode::Live, id, finish, cancel);
}

/// How the sentence loop listens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// Live listening: until you stop it; hears the whole room.
    Live,
    /// Hold to talk: while you hold the shortcut; always meant for Kairo.
    Hold,
}

/// Listen sentence by sentence and run each one as soon as it ends (a
/// pause), while the microphone keeps listening.
fn run_sentences(
    app: &AppHandle,
    stt: Stt,
    mode: Mode,
    id: u64,
    finish: Arc<AtomicBool>,
    cancel: Arc<AtomicBool>,
) {
    let live = mode == Mode::Live;
    let (tx, mut rx) = mpsc::unbounded_channel::<Heard>();
    // Sentences are turned into text one after another, in order, while the
    // microphone keeps listening.
    {
        let app = app.clone();
        let cancel = cancel.clone();
        tauri::async_runtime::spawn(async move {
            // Load the model now, so the first sentence isn't slowed by it.
            if let Stt::Local { model, .. } = &stt {
                let (a, m) = (app.clone(), model.clone());
                let _ =
                    tauri::async_runtime::spawn_blocking(move || crate::speech_model::load(&a, &m))
                        .await;
            }
            let stt = Arc::new(stt);
            // The draft being written down, if any.
            let mut draft: Option<Draft> = None;
            // Hold to talk: once a command went through, a later noise that
            // holds no words isn't worth an "I didn't catch that".
            let mut acted = false;
            while let Some(msg) = rx.recv().await {
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
                let (t, level, result) = match msg {
                    Heard::Draft { id, samples } => {
                        if let Some((_, _, _, old)) = draft.take() {
                            old.abort();
                        }
                        let level = kairo_audio::speech_level_db(&samples);
                        let (a, s) = (app.clone(), stt.clone());
                        let job = tauri::async_runtime::spawn(async move {
                            transcribe(&a, &s, samples).await
                        });
                        draft = Some((id, Instant::now(), level, job));
                        continue;
                    }
                    Heard::Commit { id } => match draft.take() {
                        Some((d, t, level, job)) if d == id => {
                            (t, level, job.await.unwrap_or_else(|e| Err(e.to_string())))
                        }
                        other => {
                            // Can't happen (a commit always follows its draft); be safe.
                            if let Some((_, _, _, job)) = other {
                                job.abort();
                            }
                            continue;
                        }
                    },
                    Heard::Sentence(samples) => {
                        if let Some((_, _, _, old)) = draft.take() {
                            old.abort();
                        }
                        let level = kairo_audio::speech_level_db(&samples);
                        (Instant::now(), level, transcribe(&app, &stt, samples).await)
                    }
                };
                // Hold to talk: the microphone may be off by now.
                if !live && !is_listening(&app) {
                    emit(&app, VoiceState::Idle);
                }
                match result {
                    Ok(text) if text.is_empty() => {
                        if !live && acted {
                            tracing::info!("no words in a later sentence; ignored");
                        } else if !live {
                            tracing::info!(
                                level_db = ?level.map(f32::round),
                                "no words in what was heard"
                            );
                            show_problem(
                                &app,
                                "I didn't catch that. Try again a little closer to the microphone.",
                            );
                        }
                    }
                    Ok(text) => {
                        if cancel.load(Ordering::Relaxed) {
                            break;
                        }
                        tracing::info!(
                            ms = t.elapsed().as_millis() as u64,
                            chars = text.chars().count(),
                            level_db = ?level.map(f32::round),
                            "heard"
                        );
                        // Hold to talk: the first sentence is surely you; later ones
                        // (while you still hold) may be the room, so check them.
                        act_on(&app, text, live, live || acted, level).await;
                        acted = true;
                    }
                    Err(e) => {
                        let why = format!("Couldn't turn your voice into text: {e}");
                        if live {
                            stop_live(&app, &why);
                        } else {
                            cancel.store(true, Ordering::Relaxed);
                            show_problem(&app, why);
                        }
                        break;
                    }
                }
            }
        });
    }
    let app2 = app.clone();
    let spawned = std::thread::Builder::new()
        .name("kairo-listen".into())
        .spawn(move || {
            let why = live_loop(&app2, mode, &finish, &cancel, &tx);
            let flushing = why.is_none() && !live && !cancel.load(Ordering::Relaxed);
            clear(&app2, id);
            if !cancel.load(Ordering::Relaxed) {
                // Hold to talk: the last sentence may still be written down;
                // the transcriber says when it's done.
                if !flushing {
                    emit(&app2, VoiceState::Idle);
                }
                match why {
                    Some(why) if live => tell(&app2, why),
                    Some(why) => show_problem(&app2, why),
                    None => {}
                }
            }
        });
    if let Err(e) = spawned {
        clear(app, id);
        tracing::warn!(error = %e, "could not start listening");
    }
}

/// The microphone loop of live listening. Returns why it ended on its own.
fn live_loop(
    app: &AppHandle,
    mode: Mode,
    finish: &AtomicBool,
    cancel: &AtomicBool,
    sentences: &mpsc::UnboundedSender<Heard>,
) -> Option<String> {
    kairo_audio::speech::stop();
    let mic = match open_mic() {
        Ok(m) => m,
        Err(e) => return Some(format!("Microphone: {e}")),
    };
    let hold = mode == Mode::Hold;
    tracing::info!(device = %mic.device, hold, "listening");
    // Hold to talk shows "listening" only once it isn't a tap (a tap opens the panel).
    let started = Instant::now();
    let mut announced = !hold;
    if !hold {
        emit(app, VoiceState::Listening { live: true });
    }
    let mut tail: Option<Instant> = None;
    let mut sent = 0u32;
    let mut u = Utterance::new(EndWhen::Live);
    let mut last_voice = Instant::now();
    let mut chunks = 0u32;
    let mut silent_device = 0u32;
    let mut was_speaking = false;
    // Speculative start: the draft sent for the current pause, if any.
    let mut drafts = 0u64;
    let mut draft: Option<u64> = None;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        if !announced && started.elapsed() >= TAP {
            announced = true;
            emit(app, VoiceState::Listening { live: false });
        }
        // Hold to talk, let go: people let go on their last word, so listen
        // a moment longer, then send what was being said and stop.
        if hold && finish.load(Ordering::Relaxed) {
            let until = *tail.get_or_insert_with(|| Instant::now() + TAIL);
            if Instant::now() >= until {
                if u.heard_speech() {
                    emit(app, VoiceState::Transcribing);
                    let _ = sentences.send(match draft.take() {
                        Some(id) => Heard::Commit { id },
                        None => Heard::Sentence(u.speech().to_vec()),
                    });
                    return None;
                }
                return (sent == 0 && announced)
                    .then(|| "I didn't hear anything. Hold the shortcut while you talk.".into());
            }
        }
        let Some(chunk) = mic.next(Duration::from_millis(100)) else {
            silent_device += 1;
            if silent_device >= SILENT_AFTER {
                return Some(format!("Microphone: {}", mic.gave_no_sound()));
            }
            continue;
        };
        silent_device = 0;
        // Kairo is talking: don't listen to itself. Start fresh afterwards.
        if kairo_audio::speech::is_speaking() {
            was_speaking = true;
            continue;
        }
        if was_speaking {
            was_speaking = false;
            u.next_sentence();
            draft = None;
        }
        chunks += 1;
        let status = u.push(&chunk);
        if u.heard_speech() {
            last_voice = Instant::now();
        }
        if chunks % 4 == 0 {
            let _ = app.emit(LEVEL_EVENT, u.level());
        }
        match status {
            Status::Listening => {
                let pause = u.pause_chunks();
                if pause == 0 {
                    // Talking again: any draft is out of date.
                    draft = None;
                } else if pause >= DRAFT_AFTER && draft.is_none() {
                    drafts += 1;
                    draft = Some(drafts);
                    let _ = sentences.send(Heard::Draft {
                        id: drafts,
                        samples: u.speech().to_vec(),
                    });
                }
            }
            Status::Ended => {
                let _ = sentences.send(match draft.take() {
                    Some(id) => Heard::Commit { id },
                    None => Heard::Sentence(u.speech().to_vec()),
                });
                sent += 1;
                u.next_sentence();
                last_voice = Instant::now();
            }
            Status::NothingHeard => {
                draft = None;
                u.next_sentence();
            }
        }
        if !hold && last_voice.elapsed() >= LIVE_IDLE {
            return Some(
                "Stopped listening after three quiet minutes. Tap the shortcut to talk again."
                    .into(),
            );
        }
    }
}

// ---- What was said -----------------------------------------------------------

/// Run what was said: "stop" stops Kairo (and forgets what was waiting),
/// "stop listening" ends live listening, anything else is a command. Said
/// while Kairo works, it waits its turn and starts when the task ends, so
/// you can say several things in a row.
/// `check`: the room may have said this (live listening, or a later
/// sentence while you hold the shortcut), so skip fragments and far voices.
async fn act_on(app: &AppHandle, text: String, live: bool, check: bool, level: Option<f32>) {
    if is_stop_listening(&text) {
        stop_live(app, "Stopped listening.");
        return;
    }
    // Kairo asked "should I …?": this is the answer, not a new command.
    if crate::confirm::is_open(app) {
        if check && too_far(level, live).is_some() {
            tracing::info!("ignored: far-away voice");
            return;
        }
        match yes_or_no(&text) {
            Some(yes) => {
                tracing::info!(yes, "answered by voice");
                crate::confirm::answer_all(app, yes);
            }
            None => tell(app, "Say yes or no."),
        }
        return;
    }
    if is_stop(&text) {
        let dropped = crate::commands::session::clear_queue(app);
        if crate::commands::session::interrupt(app).await.is_some() || dropped > 0 {
            tell(app, "Stopped.");
        }
        return;
    }
    // Live listening hears the whole room, and so does a long hold.
    if check {
        // A lone word ("God", "okay") is someone else, or a sound.
        if !sounds_like_a_command(&text) {
            tracing::info!(words = word_count(&text), "ignored a fragment");
            return;
        }
        // Far quieter than you: someone across the room, or a video.
        if let Some((db, usual)) = too_far(level, live) {
            tracing::info!(
                db = db.round(),
                usual = usual.round(),
                "ignored: far-away voice"
            );
            return;
        }
    }
    // A command that got this far is you: it teaches how loud you are.
    if let Some(db) = level {
        learn_level(app, db);
    }
    emit(app, VoiceState::Heard { text: text.clone() });
    if let Err(e) = crate::commands::session::steer(app, text).await {
        if live {
            // Live: say why in the badge's note, without opening the panel.
            tell(app, e.to_string());
        } else {
            show_problem(app, e.to_string());
        }
    }
}

fn word_count(text: &str) -> usize {
    text.split_whitespace()
        .filter(|w| w.chars().any(char::is_alphanumeric))
        .count()
}

/// Is this long enough to be a command ("open notes", "how many views")?
fn sounds_like_a_command(text: &str) -> bool {
    word_count(text) >= 2
}

#[cfg(test)]
mod tests {
    use super::{sounds_like_a_command, VoiceLevel};

    #[test]
    fn far_away_voices_are_told_apart_after_a_few_commands() {
        let mut l = VoiceLevel { db: -24.0, n: 1 };
        // Too early to judge: nothing is ignored yet.
        assert!(!l.far(-45.0));
        l = l.learn(-26.0).learn(-22.0);
        assert_eq!(l.n, 3);
        assert!((l.db + 24.0).abs() < 0.5, "{}", l.db);
        assert!(l.far(-45.0), "someone across the room");
        assert!(!l.far(-30.0), "you, a bit softer");
        // Holding the shortcut: only far quieter speech (a video) is left out.
        assert!(!l.far_by(-38.0, super::HOLD_MARGIN_DB), "you, much softer");
        assert!(
            l.far_by(-45.0, super::HOLD_MARGIN_DB),
            "a video in the background"
        );
        // One whisper barely moves what Kairo knows about you.
        let later = (0..20).fold(l, |l, _| l.learn(-24.0)).learn(-50.0);
        assert!(later.db > -28.5, "{}", later.db);
    }

    #[test]
    fn lone_words_are_not_commands() {
        assert!(!sounds_like_a_command("God"));
        assert!(!sounds_like_a_command(" Okay. "));
        assert!(!sounds_like_a_command("… ?"));
        assert!(sounds_like_a_command("open notes"));
        assert!(sounds_like_a_command("How many views does it have?"));
    }
}
