//! Errors sent back to the web UI. Tauri needs them to be serializable, so
//! each one becomes a plain message string the UI can show.

use serde::Serialize;

/// An error a command returns to the UI.
#[derive(Debug, thiserror::Error)]
pub enum CmdError {
    /// From kairo-core / providers.
    #[error(transparent)]
    Core(#[from] kairo_core::Error),
    /// From the OS keyring.
    #[error(transparent)]
    Keys(#[from] kairo_keys::KeyError),
    /// Session rules said no.
    #[error(transparent)]
    Transition(#[from] kairo_core::session::InvalidTransition),
    /// Reading or writing the settings file.
    #[error("settings file: {0}")]
    Io(#[from] std::io::Error),
    /// Bad input from the UI.
    #[error("{0}")]
    Invalid(String),
}

impl Serialize for CmdError {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}

/// Result type for Tauri commands.
pub type CmdResult<T> = Result<T, CmdError>;
