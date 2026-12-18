//! Short-term memory: what you asked Kairo in the last 30 minutes, and how
//! it went, so a follow-up ("send the same to Sumit", "reply to him too",
//! "undo that") makes sense to the AI.
//!
//! It lives in memory only: never written to disk, gone when Kairo quits,
//! and each entry is forgotten 30 minutes after it happened. It travels to
//! the AI with the next task, the same way the task itself does.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// How long a task is remembered.
pub const WINDOW: Duration = Duration::from_secs(30 * 60);
/// At most this many tasks are remembered (the newest).
const MAX_ENTRIES: usize = 12;
/// Longer requests and notes are cut to this many letters.
const MAX_CHARS: usize = 300;

/// One remembered task.
#[derive(Debug, Clone)]
struct Recent {
    at: Instant,
    asked: String,
    outcome: String,
    note: Option<String>,
}

/// The remembered tasks, oldest first.
#[derive(Debug, Default)]
pub struct Memory(Mutex<VecDeque<Recent>>);

impl Memory {
    /// Remember a finished task. `outcome` is a few words ("done",
    /// "stopped: you took over"); `note` is what the AI said last, if anything.
    pub fn remember(&self, asked: &str, outcome: &str, note: Option<&str>) {
        self.remember_at(Instant::now(), asked, outcome, note);
    }

    fn remember_at(&self, at: Instant, asked: &str, outcome: &str, note: Option<&str>) {
        let mut m = self.0.lock().unwrap_or_else(|e| e.into_inner());
        m.push_back(Recent {
            at,
            asked: cut(asked),
            outcome: cut(outcome),
            note: note.map(str::trim).filter(|n| !n.is_empty()).map(cut),
        });
        while m.len() > MAX_ENTRIES {
            m.pop_front();
        }
    }

    /// Forget everything now.
    pub fn forget(&self) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }

    /// The task with what happened in the last 30 minutes in front of it,
    /// or the task alone when nothing is remembered.
    pub fn with_context(&self, task: &str) -> String {
        self.with_context_at(Instant::now(), task)
    }

    fn with_context_at(&self, now: Instant, task: &str) -> String {
        let mut m = self.0.lock().unwrap_or_else(|e| e.into_inner());
        m.retain(|r| now.saturating_duration_since(r.at) < WINDOW);
        if m.is_empty() {
            return task.to_string();
        }
        let mut out = String::from(
            "Earlier in this session (the last 30 minutes, oldest first). Use it to understand what \
             the new task refers to (\"him\", \"that email\", \"the same\", \"again\"). Tasks marked done \
             are finished: do not redo them unless the new task asks for it. If the new task is \
             \"continue\", \"go on\", \"carry on\", \"finish it\" or similar, it means the most recent \
             task marked NOT finished: look at the screen to see how far it got and do only what is \
             left (never type text again that is already there).\n",
        );
        for r in m.iter() {
            let mins = now.saturating_duration_since(r.at).as_secs() / 60;
            let when = match mins {
                0 => "just now".to_string(),
                1 => "1 minute ago".to_string(),
                n => format!("{n} minutes ago"),
            };
            out.push_str(&format!("- {when}: asked \"{}\" → {}", r.asked, r.outcome));
            if let Some(n) = &r.note {
                out.push_str(&format!(". Kairo said: \"{n}\""));
            }
            out.push('\n');
        }
        out.push_str("\nThe task now: ");
        out.push_str(task);
        out
    }
}

/// Cut to [`MAX_CHARS`] letters, on a letter boundary.
fn cut(s: &str) -> String {
    let s = s.trim();
    match s.char_indices().nth(MAX_CHARS) {
        Some((i, _)) => format!("{}…", &s[..i]),
        None => s.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_remembered_leaves_the_task_alone() {
        assert_eq!(Memory::default().with_context("open notes"), "open notes");
    }

    #[test]
    fn recent_tasks_come_first_and_old_ones_are_forgotten() {
        let m = Memory::default();
        let start = Instant::now();
        m.remember_at(
            start,
            "email Sumit the report",
            "done",
            Some("Sent it to Sumit."),
        );
        m.remember_at(
            start + Duration::from_secs(25 * 60),
            "open teams",
            "NOT finished (stopped when the user took over)",
            None,
        );

        let now = start + Duration::from_secs(28 * 60);
        let c = m.with_context_at(now, "send the same to Priya");
        assert!(c.contains("28 minutes ago: asked \"email Sumit the report\" → done. Kairo said: \"Sent it to Sumit.\""), "{c}");
        assert!(
            c.contains("3 minutes ago: asked \"open teams\" → NOT finished (stopped when the user took over)\n"),
            "{c}"
        );
        assert!(c.ends_with("The task now: send the same to Priya"), "{c}");

        // Past 30 minutes the first one is gone.
        let later = start + Duration::from_secs(31 * 60);
        let c = m.with_context_at(later, "x");
        assert!(!c.contains("Sumit"), "{c}");
        assert!(c.contains("open teams"));

        m.forget();
        assert_eq!(m.with_context_at(later, "x"), "x");
    }

    #[test]
    fn long_text_is_cut_and_only_the_newest_are_kept() {
        let m = Memory::default();
        let t = Instant::now();
        let long = "a".repeat(1_000);
        for i in 0..20 {
            m.remember_at(t, &format!("task {i} {long}"), "done", None);
        }
        let c = m.with_context_at(t, "x");
        assert!(!c.contains("task 7 "), "only the newest 12 are kept");
        assert!(c.contains("task 8 ") && c.contains("task 19 "));
        assert!(c.contains("…"));
        assert!(c.len() < 12 * 400 + 600);
    }
}
