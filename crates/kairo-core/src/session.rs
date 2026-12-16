//! The session **state machine**: one place that decides what Kairo is
//! doing right now and what may happen next.
//!
//! ```text
//!            command            plan ready          batch done
//!  Idle ─▶ Listening ─▶ Planning ─────────▶ Acting ─────────▶ Observing
//!                          ▲   │ finished     │  ▲ confirmed       │
//!                          │   ▼              ▼  │                 │
//!                          │  Done      AwaitingConfirm            │
//!                          │                  │ denied             │
//!                          └──────────────────┴────────────────────┘
//!
//!  Any active state ──(you move the mouse)──▶ Interrupted
//!  Any state ──(kill switch)──▶ Idle
//! ```

use serde::{Deserialize, Serialize};

/// What Kairo is doing right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// Waiting for you.
    Idle,
    /// Hearing you speak (or you are typing).
    Listening,
    /// Asking the AI what to do next.
    Planning,
    /// Moving the mouse and typing.
    Acting,
    /// Looking at the screen after acting, to see what happened.
    Observing,
    /// Paused: a risky action needs your OK.
    AwaitingConfirm,
    /// The task is finished.
    Done,
    /// You took over the mouse or keyboard.
    Interrupted,
    /// Something broke (bad key, network down, budget hit…).
    Failed,
}

impl State {
    /// Is Kairo busy with a task (so human input should interrupt it)?
    pub fn is_active(self) -> bool {
        matches!(
            self,
            State::Listening
                | State::Planning
                | State::Acting
                | State::Observing
                | State::AwaitingConfirm
        )
    }

    /// Can a new command start from here?
    pub fn accepts_command(self) -> bool {
        matches!(
            self,
            State::Idle | State::Listening | State::Done | State::Interrupted | State::Failed
        )
    }
}

/// Things that happen to a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Event {
    /// Hotkey pressed / mic opened.
    StartListening,
    /// You submitted a command (typed, or speech ended).
    Command,
    /// The AI returned steps to run.
    PlanReady,
    /// The safety engine wants your OK before the next action.
    NeedsConfirmation,
    /// You said yes.
    Confirmed,
    /// You said no (or the countdown ran out while you were away).
    Denied,
    /// All steps in the batch ran.
    BatchDone,
    /// A fresh look at the screen is ready.
    Observed,
    /// The AI says the task is done.
    Finished,
    /// You moved the mouse or typed.
    UserInterrupted,
    /// The kill-switch hotkey. Always works, from any state.
    KillSwitch,
    /// An error happened.
    Error,
    /// Go back to idle after Done/Interrupted/Failed.
    Reset,
}

/// Returned when an event makes no sense in the current state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("event {event:?} is not allowed in state {from:?}")]
pub struct InvalidTransition {
    /// State we were in.
    pub from: State,
    /// Event that was refused.
    pub event: Event,
}

/// Work out the next state. Pure function: easy to test, no surprises.
pub fn next(from: State, event: Event) -> Result<State, InvalidTransition> {
    use Event as E;
    use State as S;
    let to = match (from, event) {
        // Safety first: these work from anywhere.
        (_, E::KillSwitch) => S::Idle,
        (s, E::UserInterrupted) if s.is_active() => S::Interrupted,
        (s, E::Error) if s.is_active() => S::Failed,

        (S::Idle | S::Done | S::Interrupted | S::Failed, E::StartListening) => S::Listening,
        (s, E::Command) if s.accepts_command() => S::Planning,

        (S::Planning, E::PlanReady) => S::Acting,
        (S::Planning, E::Finished) => S::Done,

        (S::Acting, E::NeedsConfirmation) => S::AwaitingConfirm,
        (S::AwaitingConfirm, E::Confirmed) => S::Acting,
        // A "no" goes back to the AI with a note, so it can choose another way.
        (S::AwaitingConfirm, E::Denied) => S::Planning,

        (S::Acting, E::BatchDone) => S::Observing,
        (S::Acting, E::Finished) => S::Done,
        (S::Observing, E::Observed) => S::Planning,

        (S::Done | S::Interrupted | S::Failed, E::Reset) => S::Idle,

        (from, event) => return Err(InvalidTransition { from, event }),
    };
    Ok(to)
}

/// A session that tracks its state and refuses invalid events.
#[derive(Debug, Clone)]
pub struct Session {
    state: State,
}

impl Default for Session {
    fn default() -> Self {
        Self { state: State::Idle }
    }
}

impl Session {
    /// Current state.
    pub fn state(&self) -> State {
        self.state
    }

    /// Apply an event. On error the state doesn't change.
    pub fn apply(&mut self, event: Event) -> Result<State, InvalidTransition> {
        self.state = next(self.state, event)?;
        Ok(self.state)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Event as E;
    use State as S;

    #[test]
    fn happy_path() {
        let mut s = Session::default();
        for (e, want) in [
            (E::StartListening, S::Listening),
            (E::Command, S::Planning),
            (E::PlanReady, S::Acting),
            (E::BatchDone, S::Observing),
            (E::Observed, S::Planning),
            (E::Finished, S::Done),
            (E::Reset, S::Idle),
        ] {
            assert_eq!(s.apply(e).unwrap(), want);
        }
    }

    #[test]
    fn confirmation_flow() {
        assert_eq!(
            next(S::Acting, E::NeedsConfirmation),
            Ok(S::AwaitingConfirm)
        );
        assert_eq!(next(S::AwaitingConfirm, E::Confirmed), Ok(S::Acting));
        assert_eq!(next(S::AwaitingConfirm, E::Denied), Ok(S::Planning));
    }

    #[test]
    fn human_input_interrupts_every_active_state() {
        for s in [
            S::Listening,
            S::Planning,
            S::Acting,
            S::Observing,
            S::AwaitingConfirm,
        ] {
            assert_eq!(next(s, E::UserInterrupted), Ok(S::Interrupted), "{s:?}");
        }
        // But moving the mouse while idle is just… using your computer.
        assert!(next(S::Idle, E::UserInterrupted).is_err());
    }

    #[test]
    fn kill_switch_always_works() {
        for s in [S::Idle, S::Acting, S::AwaitingConfirm, S::Done, S::Failed] {
            assert_eq!(next(s, E::KillSwitch), Ok(S::Idle));
        }
    }

    #[test]
    fn invalid_event_keeps_state() {
        let mut s = Session::default();
        assert!(s.apply(E::PlanReady).is_err());
        assert_eq!(s.state(), S::Idle);
    }

    #[test]
    fn can_give_a_new_command_after_interrupting() {
        assert_eq!(next(S::Interrupted, E::Command), Ok(S::Planning));
    }
}
