//! X11: XInput2 **raw** events from every device, except the XTEST devices
//! that Kairo's own input goes through. So Kairo never interrupts itself.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use kairo_core::ports::HumanInputEvent;
use kairo_core::{Error, Result};
use x11rb::connection::Connection;
use x11rb::protocol::xinput::{self, ConnectionExt as _};
use x11rb::protocol::Event;

use crate::HumanWatcher;

/// Start watching on a background thread.
pub fn spawn(watcher: HumanWatcher) -> Result<()> {
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<()>>();
    std::thread::Builder::new()
        .name("kairo-x11-watch".into())
        .spawn(move || {
            if let Err(e) = run(&watcher, &ready_tx) {
                tracing::warn!(error = %e, "human-input watcher stopped");
                let _ = ready_tx.send(Err(e));
            }
        })
        .map_err(|e| Error::Platform(e.to_string()))?;
    ready_rx
        .recv_timeout(Duration::from_secs(3))
        .map_err(|_| Error::Platform("X11 watcher did not start".into()))?
}

fn x(e: impl std::fmt::Display) -> Error {
    Error::Platform(format!("X11 input watcher: {e}"))
}

fn run(watcher: &HumanWatcher, ready: &std::sync::mpsc::Sender<Result<()>>) -> Result<()> {
    let (conn, screen) = x11rb::connect(None).map_err(x)?;
    conn.xinput_xi_query_version(2, 2)
        .map_err(x)?
        .reply()
        .map_err(x)?;

    // Devices whose events Kairo itself creates (XTest) are ignored.
    let devices = conn
        .xinput_xi_query_device(xinput::Device::ALL)
        .map_err(x)?
        .reply()
        .map_err(x)?;
    let synthetic: HashSet<u16> = devices
        .infos
        .iter()
        .filter(|d| {
            String::from_utf8_lossy(&d.name)
                .to_ascii_uppercase()
                .contains("XTEST")
        })
        .map(|d| d.deviceid)
        .collect();

    let root = conn.setup().roots[screen].root;
    let mask = xinput::XIEventMask::RAW_MOTION
        | xinput::XIEventMask::RAW_BUTTON_PRESS
        | xinput::XIEventMask::RAW_KEY_PRESS;
    conn.xinput_xi_select_events(
        root,
        &[xinput::EventMask {
            deviceid: xinput::Device::ALL_MASTER.into(),
            mask: vec![mask],
        }],
    )
    .map_err(x)?;
    conn.flush().map_err(x)?;
    let _ = ready.send(Ok(()));
    tracing::info!(ignored = ?synthetic, "X11 human-input watcher running (ignoring XTEST devices)");

    // Mouse motion floods events; report at most every 40 ms.
    let mut last_mouse = Instant::now() - Duration::from_secs(1);
    loop {
        let event = conn.wait_for_event().map_err(x)?;
        let (source, kind) = match &event {
            Event::XinputRawMotion(e) => (e.sourceid, HumanInputEvent::Mouse),
            Event::XinputRawButtonPress(e) => (e.sourceid, HumanInputEvent::Mouse),
            Event::XinputRawKeyPress(e) => (e.sourceid, HumanInputEvent::Keyboard),
            _ => continue,
        };
        if synthetic.contains(&source) {
            tracing::trace!(source, "ignored Kairo's own input");
            continue;
        }
        if kind == HumanInputEvent::Mouse && matches!(event, Event::XinputRawMotion(_)) {
            if last_mouse.elapsed() < Duration::from_millis(40) {
                continue;
            }
            last_mouse = Instant::now();
        }
        tracing::debug!(source, ?kind, "human input");
        watcher.notify(kind);
    }
}
