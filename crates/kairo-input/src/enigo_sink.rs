//! X11 and Windows input through `enigo`, on a dedicated worker thread
//! (enigo's handle is not shared across threads; one thread also keeps
//! every action strictly in order).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::Duration;

use async_trait::async_trait;
use enigo::{Axis, Button, Coordinate, Direction, Enigo, Keyboard, Mouse, Settings};
use kairo_core::action::{Action, KeyCombo, Modifier, MouseButton};
use kairo_core::ports::InputSink;
use kairo_core::{Error, Result};
use tokio::sync::oneshot;

use crate::keys::{enigo_key, enigo_modifier};
use crate::{glide, InputOptions};

/// Work for the input thread.
enum Job {
    /// An action, where to send the result, and a flag raised if Kairo
    /// stopped waiting (you took over): long actions check it and stop early.
    Act(Action, oneshot::Sender<Result<()>>, Arc<AtomicBool>),
    /// Where is the mouse pointer?
    Where(oneshot::Sender<Option<(i32, i32)>>),
}

/// Mouse and keyboard through `enigo`.
pub struct EnigoSink {
    jobs: mpsc::Sender<Job>,
}

fn err(e: impl std::fmt::Display) -> Error {
    Error::Platform(format!("input: {e}"))
}

impl EnigoSink {
    /// Start the worker thread. Fails if the display can't be opened.
    pub fn start(opts: InputOptions) -> Result<Self> {
        let (jobs, rx) = mpsc::channel::<Job>();
        let (ready_tx, ready_rx) = mpsc::channel::<Result<()>>();
        thread::Builder::new()
            .name("kairo-input".into())
            .spawn(move || {
                let mut enigo = match Enigo::new(&Settings {
                    release_keys_when_dropped: true,
                    // X11 waits this many ms between events; 12 (the default) makes
                    // long text crawl. 4 is still reliable in the apps we tested.
                    linux_delay: 4,
                    ..Settings::default()
                }) {
                    Ok(e) => {
                        let _ = ready_tx.send(Ok(()));
                        e
                    }
                    Err(e) => {
                        let _ = ready_tx.send(Err(err(e)));
                        return;
                    }
                };
                while let Ok(job) = rx.recv() {
                    match job {
                        Job::Act(action, reply, abort) => {
                            let r = perform(&mut enigo, &abort, &action, opts);
                            let _ = reply.send(r);
                        }
                        Job::Where(reply) => {
                            let _ = reply.send(enigo.location().ok());
                        }
                    }
                }
            })
            .map_err(err)?;
        ready_rx.recv().map_err(err)??;
        Ok(Self { jobs })
    }
}

#[async_trait]
impl InputSink for EnigoSink {
    async fn perform(&self, action: &Action) -> Result<()> {
        /// Raises the abort flag if this future is dropped before the action finished.
        struct AbortOnDrop(Arc<AtomicBool>, bool);
        impl Drop for AbortOnDrop {
            fn drop(&mut self) {
                if !self.1 {
                    self.0.store(true, Ordering::Relaxed);
                }
            }
        }
        let abort = Arc::new(AtomicBool::new(false));
        let mut guard = AbortOnDrop(abort.clone(), false);
        let (tx, rx) = oneshot::channel();
        self.jobs
            .send(Job::Act(action.clone(), tx, abort))
            .map_err(|_| Error::Platform("input thread stopped".into()))?;
        let r = rx
            .await
            .map_err(|_| Error::Platform("input thread stopped".into()))?;
        guard.1 = true;
        r
    }

    fn can_paste(&self) -> bool {
        with_clipboard(|_| ()).is_some()
    }

    async fn pointer(&self) -> Option<kairo_core::geometry::Point> {
        let (tx, rx) = oneshot::channel();
        self.jobs.send(Job::Where(tx)).ok()?;
        let (x, y) = rx.await.ok()??;
        Some(kairo_core::geometry::Point::new(x, y))
    }

    async fn paste(&self, text: &str) -> Result<bool> {
        let text = text.to_string();
        // Put the text on the clipboard, remembering what was there.
        let swapped = tokio::task::spawn_blocking(move || {
            with_clipboard(|c| {
                let old = c.get_text().ok();
                c.set_text(text).map(|()| old)
            })
        })
        .await
        .ok()
        .flatten()
        .and_then(|r| r.ok());
        let Some(old) = swapped else {
            return Ok(false); // no clipboard here: type it instead
        };
        let combo = KeyCombo::parse("ctrl+v").expect("a valid combo");
        let pressed = self.perform(&Action::Key { combo }).await;
        // Apps fetch pasted text a moment after the key press.
        tokio::time::sleep(Duration::from_millis(300)).await;
        // Put back what you had copied (text only: a copied picture is lost).
        let _ = tokio::task::spawn_blocking(move || {
            with_clipboard(|c| match old {
                Some(t) => c.set_text(t),
                None => c.clear(),
            })
        })
        .await;
        pressed.map(|()| true)
    }
}

/// One clipboard handle for the whole run. On X11 the clipboard's contents
/// belong to whoever set them and vanish when that handle is dropped, so it
/// is kept for as long as Kairo runs.
fn with_clipboard<T>(f: impl FnOnce(&mut arboard::Clipboard) -> T) -> Option<T> {
    static CLIP: std::sync::OnceLock<std::sync::Mutex<Option<arboard::Clipboard>>> =
        std::sync::OnceLock::new();
    let lock = CLIP.get_or_init(|| std::sync::Mutex::new(arboard::Clipboard::new().ok()));
    let mut g = lock.lock().unwrap_or_else(|e| e.into_inner());
    g.as_mut().map(f)
}

fn move_to(
    enigo: &mut Enigo,
    abort: &AtomicBool,
    x: i32,
    y: i32,
    opts: InputOptions,
) -> Result<()> {
    let steps = (opts.move_duration.as_millis() / 12) as u32;
    if steps <= 1 {
        return enigo.move_mouse(x, y, Coordinate::Abs).map_err(err);
    }
    let from = enigo.location().map_err(err)?;
    let pause = opts.move_duration / steps;
    for (px, py) in glide(from, (x, y), steps) {
        if abort.load(Ordering::Relaxed) {
            return Err(Error::Interrupted);
        }
        enigo.move_mouse(px, py, Coordinate::Abs).map_err(err)?;
        thread::sleep(pause);
    }
    Ok(())
}

fn hold(enigo: &mut Enigo, mods: &[Modifier], dir: Direction) -> Result<()> {
    let list: Vec<Modifier> = if dir == Direction::Release {
        mods.iter().rev().copied().collect()
    } else {
        mods.to_vec()
    };
    for m in list {
        enigo.key(enigo_modifier(m), dir).map_err(err)?;
    }
    Ok(())
}

fn button(b: MouseButton) -> Button {
    match b {
        MouseButton::Left => Button::Left,
        MouseButton::Right => Button::Right,
        MouseButton::Middle => Button::Middle,
    }
}

fn perform(
    enigo: &mut Enigo,
    abort: &AtomicBool,
    action: &Action,
    opts: InputOptions,
) -> Result<()> {
    match action {
        Action::Move { to } => move_to(enigo, abort, to.x, to.y, opts),
        Action::Click {
            at,
            button: b,
            count,
            modifiers,
        } => {
            if let Some(p) = at {
                move_to(enigo, abort, p.x, p.y, opts)?;
            }
            hold(enigo, modifiers, Direction::Press)?;
            let mut r = Ok(());
            for i in 0..(*count).clamp(1, 3) {
                if i > 0 {
                    thread::sleep(Duration::from_millis(40));
                }
                r = enigo.button(button(*b), Direction::Click).map_err(err);
                if r.is_err() {
                    break;
                }
            }
            hold(enigo, modifiers, Direction::Release)?;
            r
        }
        Action::Drag {
            from,
            to,
            modifiers,
        } => {
            move_to(enigo, abort, from.x, from.y, opts)?;
            hold(enigo, modifiers, Direction::Press)?;
            enigo.button(Button::Left, Direction::Press).map_err(err)?;
            thread::sleep(Duration::from_millis(40));
            let r = move_to(
                enigo,
                abort,
                to.x,
                to.y,
                InputOptions {
                    move_duration: opts.move_duration.max(Duration::from_millis(200)),
                },
            );
            enigo
                .button(Button::Left, Direction::Release)
                .map_err(err)?;
            hold(enigo, modifiers, Direction::Release)?;
            r
        }
        Action::Scroll {
            at,
            dx,
            dy,
            modifiers,
        } => {
            if let Some(p) = at {
                move_to(enigo, abort, p.x, p.y, opts)?;
            }
            hold(enigo, modifiers, Direction::Press)?;
            let mut r = Ok(());
            if *dy != 0 {
                r = enigo.scroll(*dy, Axis::Vertical).map_err(err);
            }
            if r.is_ok() && *dx != 0 {
                r = enigo.scroll(*dx, Axis::Horizontal).map_err(err);
            }
            hold(enigo, modifiers, Direction::Release)?;
            r
        }
        Action::Type { text } => {
            // Type in small chunks so a takeover stops it within a few characters.
            let chars: Vec<char> = text.chars().collect();
            for chunk in chars.chunks(12) {
                if abort.load(Ordering::Relaxed) {
                    return Err(Error::Interrupted);
                }
                let piece: String = chunk.iter().collect();
                enigo.text(&piece).map_err(err)?;
            }
            Ok(())
        }
        Action::Key { combo } => {
            let key = enigo_key(&combo.key)
                .ok_or_else(|| Error::Platform(format!("unknown key {:?}", combo.key)))?;
            hold(enigo, &combo.modifiers, Direction::Press)?;
            let r = enigo.key(key, Direction::Click).map_err(err);
            hold(enigo, &combo.modifiers, Direction::Release)?;
            r
        }
        Action::Wait { ms } => {
            thread::sleep(Duration::from_millis(*ms as u64));
            Ok(())
        }
        Action::OpenApp { .. } => Err(Error::Unsupported(
            "open_app is handled by the app launcher, not the input sink".into(),
        )),
        Action::ClickElement { .. } => Err(Error::Unsupported(
            "click_element must be resolved before input".into(),
        )),
    }
}
