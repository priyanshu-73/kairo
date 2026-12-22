//! The **microphone**: opens your default input device (or, if that one
//! turned out to send no sound, another one) and hands out
//! 20 ms chunks of 16 kHz mono audio, in memory only, with background
//! noise taken out (see [`crate::denoise`]).
//!
//! The audio library (cpal) wants its stream to stay on the thread that made
//! it, so [`Mic::open`] starts a small thread that owns the stream. Dropping
//! the [`Mic`] stops the thread and releases the device (and the system's
//! "microphone in use" indicator goes off).
//!
//! Linux: cpal talks ALSA, which PipeWire and PulseAudio both serve.
//! Windows: WASAPI.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SizedSample};

use crate::denoise::{Denoiser, DENOISE_RATE};
use crate::resample::Resampler;
use crate::{AudioChunk, AudioError, CHUNK};

/// An open microphone. Read chunks from [`Mic::chunks`].
pub struct Mic {
    chunks: Receiver<AudioChunk>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    /// Name of the device, for logs and the UI.
    pub device: String,
}

impl Mic {
    /// Open the default microphone. Fails with a readable message when there
    /// is none, or the system refuses access.
    pub fn open() -> Result<Self, AudioError> {
        Self::open_with(true)
    }

    /// Like [`Mic::open`]; `denoise` turns noise reduction (see
    /// [`crate::denoise`]) on or off.
    pub fn open_with(denoise: bool) -> Result<Self, AudioError> {
        let (tx, rx) = mpsc::sync_channel(256);
        let (ready_tx, ready_rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let stop2 = stop.clone();
        let thread = std::thread::Builder::new()
            .name("kairo-mic".into())
            .spawn(move || run(tx, ready_tx, stop2, denoise))
            .map_err(|e| AudioError(format!("could not start the microphone thread: {e}")))?;
        match ready_rx.recv_timeout(Duration::from_secs(5)) {
            Ok(Ok(device)) => Ok(Self {
                chunks: rx,
                stop,
                thread: Some(thread),
                device,
            }),
            Ok(Err(e)) => {
                let _ = thread.join();
                Err(e)
            }
            Err(_) => {
                stop.store(true, Ordering::Relaxed);
                Err(AudioError("the microphone did not start in time".into()))
            }
        }
    }

    /// Wait up to `timeout` for the next chunk. `None` on timeout or when the
    /// device went away.
    pub fn next(&self, timeout: Duration) -> Option<AudioChunk> {
        self.chunks.recv_timeout(timeout).ok()
    }
}

/// Microphones that opened but sent no sound since Kairo started (some
/// webcams do this), so the next try uses another one.
static SILENT: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// The first of `names` (the default one first) that isn't known to be
/// silent; the default one when they all are.
fn pick<'a>(names: &'a [String], silent: &[String]) -> Option<&'a String> {
    names
        .iter()
        .find(|n| !silent.contains(n))
        .or_else(|| names.first())
}

impl Mic {
    /// This microphone sent no sound: remember that, and say what happens next.
    pub fn gave_no_sound(&self) -> String {
        let mut silent = SILENT.lock().unwrap_or_else(|e| e.into_inner());
        if !silent.contains(&self.device) {
            silent.push(self.device.clone());
        }
        let names = input_names();
        match pick(&names, &silent) {
            Some(next) if !silent.contains(next) => format!(
                "\"{}\" sends no sound. Kairo will use \"{next}\" instead: try again.",
                self.device
            ),
            _ => {
                // Nothing else to try: start over, it may be plugged back in.
                silent.clear();
                format!(
                    "\"{}\" sends no sound. Check that it isn't muted, or choose another input in your sound settings.",
                    self.device
                )
            }
        }
    }
}

fn name_of(d: &cpal::Device) -> String {
    d.description()
        .map(|desc| desc.name().to_string())
        .unwrap_or_else(|_| "microphone".into())
}

/// Names of the microphones, the default one first. On Linux ALSA lists many
/// entries that aren't real microphones, so only the default counts there.
fn input_names() -> Vec<String> {
    let host = cpal::default_host();
    let mut names: Vec<String> = host.default_input_device().iter().map(name_of).collect();
    if cfg!(windows) {
        for d in host.input_devices().into_iter().flatten() {
            let n = name_of(&d);
            if !names.contains(&n) {
                names.push(n);
            }
        }
    }
    names
}

impl Drop for Mic {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn run(
    tx: SyncSender<AudioChunk>,
    ready: mpsc::Sender<Result<String, AudioError>>,
    stop: Arc<AtomicBool>,
    denoise: bool,
) {
    let started = build(tx, denoise).and_then(|(stream, name)| {
        stream
            .play()
            .map_err(|e| AudioError(format!("could not start the microphone: {e}")))?;
        Ok((stream, name))
    });
    let stream = match started {
        Ok((stream, name)) => {
            let _ = ready.send(Ok(name));
            stream
        }
        Err(e) => {
            let _ = ready.send(Err(e));
            return;
        }
    };
    // The stream's callback runs on cpal's own thread; this one only keeps it alive.
    while !stop.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(20));
    }
    drop(stream);
}

fn build(tx: SyncSender<AudioChunk>, denoise: bool) -> Result<(cpal::Stream, String), AudioError> {
    let host = cpal::default_host();
    let mut device = host.default_input_device().ok_or_else(|| {
        AudioError(
            "no microphone found: plug one in or choose an input in your sound settings".into(),
        )
    })?;
    let silent = SILENT.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if silent.contains(&name_of(&device)) {
        let names = input_names();
        let wanted = pick(&names, &silent);
        if let Some(d) = host
            .input_devices()
            .into_iter()
            .flatten()
            .find(|d| Some(&name_of(d)) == wanted)
        {
            device = d;
        }
    }
    let name = name_of(&device);
    let config = device
        .default_input_config()
        .map_err(|e| AudioError(format!("the microphone can't be used: {e}")))?;
    let format = config.sample_format();
    let config: cpal::StreamConfig = config.into();
    let stream = match format {
        cpal::SampleFormat::F32 => open::<f32>(&device, &config, tx, denoise),
        cpal::SampleFormat::I16 => open::<i16>(&device, &config, tx, denoise),
        cpal::SampleFormat::U16 => open::<u16>(&device, &config, tx, denoise),
        cpal::SampleFormat::I32 => open::<i32>(&device, &config, tx, denoise),
        other => Err(AudioError(format!(
            "unsupported microphone format {other:?}"
        ))),
    }?;
    Ok((stream, name))
}

/// Build an input stream that turns device samples into 16 kHz mono chunks.
fn open<T>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    tx: SyncSender<AudioChunk>,
    denoise: bool,
) -> Result<cpal::Stream, AudioError>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let channels = config.channels.max(1) as usize;
    // Device rate → 48 kHz → (noise removed) → 16 kHz.
    let mut resampler = Resampler::new(config.sample_rate, DENOISE_RATE);
    let mut cleaner = Denoiser::new(denoise);
    let mut wide = Vec::with_capacity(4096);
    let mut mono = Vec::with_capacity(4096);
    let mut pending: Vec<f32> = Vec::with_capacity(CHUNK * 4);
    // The latest "this is a voice" score, given to each chunk sent on.
    let mut speech: Option<f32> = None;
    device
        .build_input_stream(
            *config,
            move |data: &[T], _| {
                mono.clear();
                mono.extend(data.chunks(channels).map(|frame| {
                    frame.iter().map(|s| s.to_sample::<f32>()).sum::<f32>() / channels as f32
                }));
                wide.clear();
                resampler.push(&mono, &mut wide);
                cleaner.push(&wide, &mut pending);
                if let Some(p) = cleaner.take_speech() {
                    speech = Some(p);
                }
                while pending.len() >= CHUNK {
                    let rest = pending.split_off(CHUNK);
                    let samples = std::mem::replace(&mut pending, rest);
                    // Full queue: the reader is stuck; drop rather than block the audio thread.
                    let _ = tx.try_send(AudioChunk { samples, speech });
                }
            },
            |e| tracing::warn!(error = %e, "microphone stream error"),
            None,
        )
        .map_err(|e| AudioError(format!("could not open the microphone: {e}")))
}

#[cfg(test)]
mod tests {
    use super::pick;

    #[test]
    fn a_silent_microphone_is_skipped() {
        let names: Vec<String> = vec!["Webcam".into(), "Headset".into()];
        let silent = |n: &[&str]| n.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(pick(&names, &[]).unwrap(), "Webcam");
        assert_eq!(pick(&names, &silent(&["Webcam"])).unwrap(), "Headset");
        assert_eq!(
            pick(&names, &silent(&["Webcam", "Headset"])).unwrap(),
            "Webcam"
        );
        assert!(pick(&[], &[]).is_none());
    }
}
