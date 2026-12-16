//! One shared error type, so every crate speaks the same "something went wrong" language.

use crate::session::InvalidTransition;

/// Shorthand for `Result<T, kairo_core::Error>`.
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Everything that can go wrong inside Kairo, grouped by *who* caused it.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// This platform / display server / provider can't do that (yet).
    #[error("not supported here: {0}")]
    Unsupported(String),

    /// The operating system refused (permission denied, portal cancelled, …).
    #[error("platform error: {0}")]
    Platform(String),

    /// The AI provider failed (network, bad key, rate limit, bad response).
    #[error("provider error: {0}")]
    Provider(String),

    /// The session would cost more than the user allowed.
    #[error("budget exceeded: spent {spent_micro_usd} of {limit_micro_usd} micro-USD")]
    BudgetExceeded {
        /// What the session would have spent, in millionths of a US dollar.
        spent_micro_usd: u64,
        /// The cap, in millionths of a US dollar.
        limit_micro_usd: u64,
    },

    /// The safety engine blocked an action.
    #[error("blocked by safety policy: {0}")]
    Blocked(String),

    /// The human took over (moved the mouse, pressed the kill switch).
    #[error("interrupted by user")]
    Interrupted,

    /// A session event arrived in a state where it makes no sense.
    #[error(transparent)]
    InvalidTransition(#[from] InvalidTransition),

    /// Anything that doesn't fit above. Prefer a specific variant.
    #[error("{0}")]
    Other(String),
}
