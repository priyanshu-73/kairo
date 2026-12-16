//! Platform hooks that report *real* human input to a [`crate::HumanWatcher`].

#[cfg(target_os = "linux")]
pub mod x11;

#[cfg(windows)]
pub mod windows;
