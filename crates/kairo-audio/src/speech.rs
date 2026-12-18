//! **Spoken replies** with the voice your computer already has. No API key,
//! no cost, and the text never leaves the machine.
//!
//! - Linux: speech-dispatcher (`spd-say`, installed on Ubuntu and most
//!   desktops), falling back to `espeak-ng`.
//! - Windows: SAPI, the built-in Windows voices.
//!
//! A new reply cuts off the previous one, so Kairo never talks over itself.

/// Make text pleasant to hear: drop Markdown symbols and links, squeeze
/// spaces, and keep it short (long answers are on screen anyway).
pub fn for_speech(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for word in text.split_whitespace() {
        if word.starts_with("http://") || word.starts_with("https://") {
            continue;
        }
        let w: String = word
            .chars()
            .filter(|c| !matches!(c, '*' | '`' | '#' | '_' | '>' | '|'))
            .collect();
        if w.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&w);
    }
    const MAX: usize = 400;
    if out.chars().count() > MAX {
        let cut: String = out.chars().take(MAX).collect();
        // End at the last full sentence, else the last word.
        let end = cut
            .rfind(['.', '!', '?'])
            .map(|i| i + 1)
            .or_else(|| cut.rfind(' '))
            .unwrap_or(cut.len());
        out = cut[..end].to_string();
    }
    out
}

/// Say `text` out loud, interrupting anything Kairo is already saying.
/// Returns at once; errors are logged, never shown (the text is on screen).
pub fn speak(text: &str) {
    let text = for_speech(text);
    if text.is_empty() {
        return;
    }
    busy_for(&text);
    imp::speak(text);
}

/// Stop talking now (you started speaking, or pressed stop).
pub fn stop() {
    imp::stop();
    SPEAKING_UNTIL.store(0, Ordering::Relaxed);
}

/// Is Kairo talking right now (plus a short echo tail)? Live listening
/// ignores the microphone meanwhile, so Kairo never hears itself as a command.
pub fn is_speaking() -> bool {
    imp::busy() || now_ms() < SPEAKING_UNTIL.load(Ordering::Relaxed)
}

use std::sync::atomic::{AtomicU64, Ordering};

/// Until when (ms since the Unix epoch) to treat the speaker as busy.
static SPEAKING_UNTIL: AtomicU64 = AtomicU64::new(0);

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// Mark the speaker busy for about as long as `text` takes to say, plus an
/// echo tail (rooms ring for a moment after the voice stops).
fn busy_for(text: &str) {
    let words = text.split_whitespace().count() as u64;
    SPEAKING_UNTIL.store(now_ms() + 600 + words * 400, Ordering::Relaxed);
}

#[cfg(target_os = "linux")]
mod imp {
    use std::process::{Command, Stdio};
    use std::sync::atomic::{AtomicU32, Ordering};

    /// Replies being spoken right now (speech-dispatcher's `-w` waits until done).
    static RUNNING: AtomicU32 = AtomicU32::new(0);

    pub(super) fn busy() -> bool {
        RUNNING.load(Ordering::Relaxed) > 0
    }

    /// Run and count it as speaking until it exits.
    fn run_tracked(program: &str, args: &[&str]) -> bool {
        match Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(mut child) => {
                RUNNING.fetch_add(1, Ordering::Relaxed);
                std::thread::spawn(move || {
                    let _ = child.wait();
                    RUNNING.fetch_sub(1, Ordering::Relaxed);
                });
                true
            }
            Err(_) => false,
        }
    }

    fn run(program: &str, args: &[&str]) -> bool {
        match Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(mut child) => {
                // Reap it in the background so no zombie process is left.
                std::thread::spawn(move || {
                    let _ = child.wait();
                });
                true
            }
            Err(_) => false,
        }
    }

    pub(super) fn speak(text: String) {
        // `--` ends the options, so text starting with "-" is read, not parsed.
        if run("spd-say", &["--cancel"]) {
            // spd-say queues; the cancel above clears the old reply first.
            std::thread::sleep(std::time::Duration::from_millis(30));
            if run_tracked("spd-say", &["--wait", "--", &text]) {
                return;
            }
        }
        if !run_tracked("espeak-ng", &["--", &text]) {
            tracing::warn!("no speech engine found: install speech-dispatcher or espeak-ng");
        }
    }

    pub(super) fn stop() {
        run("spd-say", &["--cancel"]);
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod imp {
    //! SAPI wants its COM object used from one thread, so a small thread owns it.
    use std::sync::mpsc::{self, Sender};
    use std::sync::OnceLock;

    use windows::core::HSTRING;
    use windows::Win32::Media::Speech::{
        ISpVoice, SpVoice, SPF_ASYNC, SPF_IS_NOT_XML, SPF_PURGEBEFORESPEAK,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED,
    };

    fn voice() -> Option<&'static Sender<String>> {
        static TX: OnceLock<Option<Sender<String>>> = OnceLock::new();
        TX.get_or_init(|| {
            let (tx, rx) = mpsc::channel::<String>();
            let started = std::thread::Builder::new()
                .name("kairo-voice".into())
                .spawn(move || {
                    // SAFETY: COM is initialised on this thread before use, and
                    // the voice object never leaves it.
                    let v: ISpVoice = unsafe {
                        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                        match CoCreateInstance(&SpVoice, None, CLSCTX_ALL) {
                            Ok(v) => v,
                            Err(e) => {
                                tracing::warn!(error = %e, "Windows speech is not available");
                                return;
                            }
                        }
                    };
                    let flags = (SPF_ASYNC.0 | SPF_PURGEBEFORESPEAK.0 | SPF_IS_NOT_XML.0) as u32;
                    for text in rx {
                        let h = HSTRING::from(text.as_str());
                        // SAFETY: `h` outlives the call; SAPI copies the text when asynchronous.
                        if let Err(e) = unsafe { v.Speak(&h, flags, None) } {
                            tracing::warn!(error = %e, "could not speak");
                        }
                    }
                })
                .is_ok();
            started.then_some(tx)
        })
        .as_ref()
    }

    pub(super) fn speak(text: String) {
        if let Some(tx) = voice() {
            let _ = tx.send(text);
        }
    }

    /// SAPI speaks asynchronously; the length estimate in `busy_for` covers it.
    pub(super) fn busy() -> bool {
        false
    }

    pub(super) fn stop() {
        // Speaking nothing with "purge" stops the current reply.
        if let Some(tx) = voice() {
            let _ = tx.send(String::new());
        }
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
mod imp {
    pub(super) fn busy() -> bool {
        false
    }
    pub(super) fn speak(_text: String) {}
    pub(super) fn stop() {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_and_links_are_not_read_out() {
        assert_eq!(
            for_speech("**Done.** Saved to `~/Downloads/a.txt` — see https://x.y/z"),
            "Done. Saved to ~/Downloads/a.txt — see"
        );
    }

    #[test]
    fn long_text_ends_at_a_sentence() {
        let s = format!("{} Last bit.", "Word word word word.".repeat(40));
        let out = for_speech(&s);
        assert!(out.len() <= 400);
        assert!(out.ends_with('.'));
    }
}
