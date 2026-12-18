//! # kairo-telemetry
//!
//! Sets up **logging** (what the app writes to the terminal / log file) and,
//! later (M6), **opt-in** anonymous metrics such as "how many ms from command to first click".
//!
//! Privacy rules, enforced by code review and tests:
//! - never log screen frames, audio, typed text or API keys;
//! - metrics are off unless the user turns them on in Settings.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use tracing_subscriber::fmt::writer::MakeWriterExt;
use tracing_subscriber::{fmt, EnvFilter};

/// How logs should look.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogFormat {
    /// Human-friendly coloured lines (desktop dev).
    Pretty,
    /// One JSON object per line (cloud services, log collectors).
    Json,
}

/// Start logging. Level comes from `RUST_LOG` (default `info`; the input
/// library's per-keystroke warnings are hidden).
/// Safe to call more than once; later calls are ignored.
pub fn init(format: LogFormat) {
    let filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info,enigo=error"));
    let result = match format {
        LogFormat::Pretty => fmt().with_env_filter(filter).with_target(false).try_init(),
        LogFormat::Json => fmt().with_env_filter(filter).json().try_init(),
    };
    if result.is_err() {
        tracing::debug!("logging was already initialised");
    }
}

/// Like [`init`] (pretty lines), and also write the log to `file`, so the
/// desktop app has a log to read even when started from the menu. The
/// previous run's log is kept next to it as `<file>.1`; older ones are
/// deleted, so the log never grows past two runs.
/// Falls back to the terminal only if the file can't be created.
pub fn init_with_file(file: &Path) {
    let opened = (|| {
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        if file.exists() {
            let mut old = file.as_os_str().to_owned();
            old.push(".1");
            let _ = std::fs::rename(file, PathBuf::from(old));
        }
        std::fs::File::create(file)
    })();
    let Ok(f) = opened else {
        init(LogFormat::Pretty);
        return;
    };
    let filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info,enigo=error"));
    let result = fmt()
        .with_env_filter(filter)
        .with_target(false)
        .with_ansi(false)
        .with_writer(std::io::stderr.and(Mutex::new(f)))
        .try_init();
    if result.is_err() {
        tracing::debug!("logging was already initialised");
    }
}

/// Where the desktop app keeps its log: `~/.local/state/kairo/kairo.log` on
/// Linux (or `$XDG_STATE_HOME/kairo`), `%LOCALAPPDATA%\Kairo\kairo.log` on Windows.
pub fn default_log_file() -> Option<PathBuf> {
    let env = |k: &str| {
        std::env::var_os(k)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    if cfg!(windows) {
        return env("LOCALAPPDATA").map(|d| d.join("Kairo").join("kairo.log"));
    }
    env("XDG_STATE_HOME")
        .or_else(|| env("HOME").map(|h| h.join(".local").join("state")))
        .map(|d| d.join("kairo").join("kairo.log"))
}
