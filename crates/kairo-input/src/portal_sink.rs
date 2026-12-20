//! Wayland input through the shared portal RemoteDesktop session.

use std::time::Duration;

use async_trait::async_trait;
use kairo_core::action::{Action, MouseButton};
use kairo_core::geometry::Point;
use kairo_core::ports::InputSink;
use kairo_core::{Error, Result};
use kairo_portal::{button, PortalSession};
use tokio::sync::Mutex;

use crate::keys::{char_keysym, keysym, modifier_keysym};
use crate::{glide, InputOptions};

/// Mouse and keyboard through xdg-desktop-portal.
pub struct PortalSink {
    opts: InputOptions,
    /// Where we last put the pointer, for desktops that don't report it.
    last: Mutex<Option<Point>>,
}

impl PortalSink {
    /// Create; the portal session opens on first use.
    pub fn new(opts: InputOptions) -> Self {
        Self {
            opts,
            last: Mutex::new(None),
        }
    }

    async fn move_to(&self, s: &PortalSession, to: Point) -> Result<()> {
        let mut last = self.last.lock().await;
        let steps = (self.opts.move_duration.as_millis() / 12) as u32;
        // Glide from where the pointer really is (you may have moved it),
        // when the desktop reports it; otherwise from where Kairo left it.
        let from = kairo_portal::pointer::pointer().or(*last);
        match from {
            Some(from) if steps > 1 => {
                let pause = self.opts.move_duration / steps;
                for (x, y) in glide((from.x, from.y), (to.x, to.y), steps) {
                    s.move_to(Point::new(x, y)).await?;
                    tokio::time::sleep(pause).await;
                }
            }
            _ => s.move_to(to).await?,
        }
        *last = Some(to);
        Ok(())
    }

    async fn keys(&self, s: &PortalSession, syms: &[u32], press: bool) -> Result<()> {
        let list: Vec<u32> = if press {
            syms.to_vec()
        } else {
            syms.iter().rev().copied().collect()
        };
        for k in list {
            s.keysym(k, press).await?;
        }
        Ok(())
    }
}

fn code(b: MouseButton) -> i32 {
    match b {
        MouseButton::Left => button::LEFT,
        MouseButton::Right => button::RIGHT,
        MouseButton::Middle => button::MIDDLE,
    }
}

#[async_trait]
impl InputSink for PortalSink {
    async fn perform(&self, action: &Action) -> Result<()> {
        let s = PortalSession::shared().await?;
        let mods = |m: &[kairo_core::action::Modifier]| {
            m.iter().map(|m| modifier_keysym(*m)).collect::<Vec<_>>()
        };
        match action {
            Action::Move { to } => self.move_to(&s, *to).await,
            Action::Click {
                at,
                button: b,
                count,
                modifiers,
            } => {
                if let Some(p) = at {
                    self.move_to(&s, *p).await?;
                }
                let m = mods(modifiers);
                self.keys(&s, &m, true).await?;
                for i in 0..(*count).clamp(1, 3) {
                    if i > 0 {
                        tokio::time::sleep(Duration::from_millis(40)).await;
                    }
                    s.button(code(*b), true).await?;
                    s.button(code(*b), false).await?;
                }
                self.keys(&s, &m, false).await
            }
            Action::Drag {
                from,
                to,
                modifiers,
            } => {
                self.move_to(&s, *from).await?;
                let m = mods(modifiers);
                self.keys(&s, &m, true).await?;
                s.button(button::LEFT, true).await?;
                tokio::time::sleep(Duration::from_millis(40)).await;
                let r = self.move_to(&s, *to).await;
                s.button(button::LEFT, false).await?;
                self.keys(&s, &m, false).await?;
                r
            }
            Action::Scroll {
                at,
                dx,
                dy,
                modifiers,
            } => {
                if let Some(p) = at {
                    self.move_to(&s, *p).await?;
                }
                let m = mods(modifiers);
                self.keys(&s, &m, true).await?;
                let r = s.scroll(*dx, *dy).await;
                self.keys(&s, &m, false).await?;
                r
            }
            Action::Type { text } => {
                for c in text.chars() {
                    let k = char_keysym(c);
                    s.keysym(k, true).await?;
                    s.keysym(k, false).await?;
                }
                Ok(())
            }
            Action::Key { combo } => {
                let k = keysym(&combo.key)
                    .ok_or_else(|| Error::Platform(format!("unknown key {:?}", combo.key)))?;
                let m = mods(&combo.modifiers);
                self.keys(&s, &m, true).await?;
                s.keysym(k, true).await?;
                s.keysym(k, false).await?;
                self.keys(&s, &m, false).await
            }
            Action::Wait { ms } => {
                tokio::time::sleep(Duration::from_millis(*ms as u64)).await;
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
}
