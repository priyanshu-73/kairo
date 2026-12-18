//! # kairo-core
//!
//! The "brain" of Kairo. It has **no** operating-system code in it. It only
//! describes *what* Kairo can do and *in what order*:
//!
//! - [`agent`]: the agent loop: look → ask the AI → check safety → act → repeat.
//! - [`action`]: the small, fixed vocabulary of things Kairo can do
//!   (click, type, draw a circle…). Every AI provider is translated into it.
//! - [`geometry`]: points, rectangles, and converting between "model pixels"
//!   and real screen pixels.
//! - [`frame`]: a screenshot in memory, plus a cheap "did the screen change?"
//!   detector so we only send new pictures when something changed.
//! - [`session`]: the state machine (listening → planning → acting → …).
//! - [`space`]: finds empty, plain parts of the screen, where the overlay can
//!   write answers without covering what you are looking at.
//! - [`budget`]: stops a session before it spends more money than allowed.
//! - [`platform`]: detects Windows / X11 / Wayland from the environment.
//! - [`ports`]: the traits (plugs) that platform crates and providers
//!   implement: eyes ([`ports::ScreenSource`]), hands ([`ports::InputSink`]),
//!   and the AI ([`ports::ModelProvider`]).
//!
//! See `README.md` in this folder for the kid-friendly explanation.

pub mod action;
pub mod agent;
pub mod budget;
pub mod error;
pub mod frame;
pub mod geometry;
pub mod platform;
pub mod ports;
pub mod session;
pub mod space;

pub use error::{Error, Result};
