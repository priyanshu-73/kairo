//! # kairo-telemetry
//!
//! Sets up **logging** (what the app writes to the terminal / log file) and,
//! later (M6), **opt-in** anonymous metrics such as "how many ms from command to first click".
//!
//! Privacy rules, enforced by code review and tests:
//! - never log screen frames, audio, typed text or API keys;
//! - metrics are off unless the user turns them on in Settings.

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
