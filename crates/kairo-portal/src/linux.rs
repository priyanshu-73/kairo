//! The Linux implementation: ashpd for the D-Bus portal calls, pipewire-rs
//! for the video streams.

use std::os::fd::OwnedFd;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ashpd::desktop::remote_desktop::{
    Axis, DeviceType, KeyState, RemoteDesktop, SelectDevicesOptions,
};
use ashpd::desktop::screencast::{CursorMode, Screencast, SelectSourcesOptions, SourceType};
use ashpd::desktop::{PersistMode, Session};
use kairo_core::frame::{Display, Frame, PixelFormat};
use kairo_core::geometry::{Point, Size};
use kairo_core::{Error, Result};
use tokio::sync::OnceCell;

use crate::pointer::{self, CursorImage, StreamGeometry};

/// Linux input button codes (from `linux/input-event-codes.h`).
pub mod button {
    /// Left mouse button.
    pub const LEFT: i32 = 0x110;
    /// Right mouse button.
    pub const RIGHT: i32 = 0x111;
    /// Middle mouse button.
    pub const MIDDLE: i32 = 0x112;
}

fn portal_err(e: impl std::fmt::Display) -> Error {
    Error::Platform(format!("desktop portal: {e}"))
}

/// A screen buffer the PipeWire thread is holding back from the compositor,
/// not yet copied. Kairo copies it only when it asks for a frame.
struct Held {
    buf: std::ptr::NonNull<pipewire::sys::pw_buffer>,
    /// The frame's pixels inside the buffer's mapped memory.
    pixels: *const u8,
    len: usize,
    size: Size,
    stride: usize,
    format: PixelFormat,
    at: Instant,
    seq: u64,
}

// SAFETY: the pointers are only read while `Slot`'s mutex is held, and the
// PipeWire thread gives the buffer back (or forgets it) under the same lock.
#[allow(unsafe_code)]
unsafe impl Send for Held {}

/// Where the pointer is on one stream, from the buffers' cursor metadata.
#[derive(Debug, Clone, Default)]
struct CursorState {
    /// Position in this stream's frame pixels, if it is on this stream.
    at: Option<Point>,
    /// Its picture. `None` while the compositor hides the pointer.
    image: Option<Arc<CursorImage>>,
}

/// One stream's newest picture, shared with the PipeWire thread.
#[derive(Default)]
struct Slot {
    /// The pointer, when the session uses metadata cursor mode. Drawn into
    /// copies, since the compositor leaves it out of the picture then.
    cursor: Option<CursorState>,
    /// Changes whenever `cursor` does, so a copy is redrawn when it moves.
    cursor_seq: u64,
    /// The newest buffer, still in PipeWire's memory.
    held: Option<Held>,
    /// The last copy made, and which buffer and pointer it came from.
    copied: Option<((u64, u64), Frame)>,
    /// Counts buffers, so a copy is never made twice from the same one.
    seq: u64,
    /// How many buffers the stream has. Holding the only one would stop the video.
    pool: usize,
}

impl Slot {
    /// A copy of the newest picture, copying only if it (or the pointer)
    /// changed since the last call.
    #[allow(unsafe_code)] // reads a held buffer; see `Held`
    fn snapshot(&mut self) -> Option<Frame> {
        if let Some(h) = &self.held {
            let key = (h.seq, self.cursor_seq);
            if self.copied.as_ref().map(|(k, _)| *k) != Some(key) {
                // SAFETY: the buffer is dequeued and mapped while it is in `held`.
                let pixels = unsafe { std::slice::from_raw_parts(h.pixels, h.len) };
                let mut data = pixels.to_vec();
                if let Some(CursorState {
                    at: Some(at),
                    image: Some(image),
                }) = &self.cursor
                {
                    pointer::draw_cursor(&mut data, h.size, h.stride, h.format, image, *at);
                }
                let frame = Frame {
                    display: 0,
                    size: h.size,
                    stride: h.stride,
                    format: h.format,
                    data: data.into(),
                    captured_at: h.at,
                };
                self.copied = Some((key, frame));
            }
        }
        self.copied.as_ref().map(|(_, f)| f.clone())
    }
}

impl std::fmt::Debug for Slot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Slot")
            .field("holding", &self.held.is_some())
            .field("seq", &self.seq)
            .finish()
    }
}

type Latest = Arc<Mutex<Slot>>;

/// One monitor shared through the portal.
#[derive(Debug, Clone)]
pub struct PortalStream {
    /// PipeWire node id (also used for absolute pointer motion).
    pub node_id: u32,
    /// Position in the compositor's logical layout.
    pub logical_origin: Point,
    /// Size in the compositor's logical layout.
    pub logical_size: Size,
    latest: Latest,
}

/// What the session can do.
enum Kind {
    /// Screen + pointer/keyboard (Wayland).
    Remote {
        proxy: RemoteDesktop,
        session: Session<RemoteDesktop>,
    },
    /// Screen only (X11 desktops whose compositor hides pixels from GetImage).
    /// The session is kept alive so the stream keeps running.
    Cast {
        #[allow(dead_code)]
        session: Session<Screencast>,
    },
    /// A Wayland desktop whose portal can't control mouse and keyboard. The
    /// streams belong to the shared screencast session, which stays open.
    NoInput,
}

/// An open portal session.
pub struct PortalSession {
    kind: Kind,
    streams: Vec<PortalStream>,
    /// Each stream's logical place and frame size, shared with the video thread.
    geometry: Geometry,
    started: Instant,
}

/// Every stream's geometry, filled in by the video thread as frames arrive.
type Geometry = Arc<Mutex<Vec<StreamGeometry>>>;

fn geometry_of(streams: &[PortalStream]) -> Geometry {
    Arc::new(Mutex::new(
        streams
            .iter()
            .map(|s| StreamGeometry {
                logical_origin: s.logical_origin,
                logical_size: s.logical_size,
                frame_size: None,
            })
            .collect(),
    ))
}

static SHARED: OnceCell<Arc<PortalSession>> = OnceCell::const_new();
static SHARED_CAST: OnceCell<Arc<PortalSession>> = OnceCell::const_new();

fn token_path(name: &str) -> PathBuf {
    let base = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state")))
        .unwrap_or_else(std::env::temp_dir);
    base.join("kairo").join(name)
}

fn load_token(file: &std::path::Path) -> Option<String> {
    std::fs::read_to_string(file)
        .ok()
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
}

fn save_token(file: &std::path::Path, token: Option<&str>) {
    if let Some(token) = token {
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(file, token);
    }
}

fn to_streams(list: &[ashpd::desktop::screencast::Stream]) -> Vec<PortalStream> {
    list.iter()
        .map(|s| {
            let (x, y) = s.position().unwrap_or((0, 0));
            let (w, h) = s.size().unwrap_or((0, 0));
            PortalStream {
                node_id: s.pipe_wire_node_id(),
                logical_origin: Point::new(x, y),
                logical_size: Size::new(w.max(1) as u32, h.max(1) as u32),
                latest: Arc::default(),
            }
        })
        .collect()
}

impl PortalSession {
    /// The one session for this process. The first call shows the portal
    /// dialog (unless a saved restore token is still valid).
    ///
    /// Desktops whose portal has no RemoteDesktop (Sway and Hyprland today)
    /// get a screen-only session instead: Kairo can still see the screen,
    /// and mouse and keyboard calls say why they can't work.
    pub async fn shared() -> Result<Arc<PortalSession>> {
        SHARED
            .get_or_try_init(|| async {
                match Self::open().await {
                    Err(Error::Unsupported(why)) => {
                        tracing::warn!(%why, "no remote control here: sharing the screen only");
                        Self::shared_screencast()
                            .await
                            .map(|s| Arc::new(s.screen_only_copy()))
                    }
                    other => other.map(Arc::new),
                }
            })
            .await
            .cloned()
    }

    /// The same streams with no input, for desktops without remote control.
    fn screen_only_copy(&self) -> Self {
        Self {
            kind: Kind::NoInput,
            streams: self.streams.clone(),
            geometry: self.geometry.clone(),
            started: self.started,
        }
    }

    /// A screen-only session (no input). Used on X11 when the compositor
    /// doesn't expose pixels to `GetImage`. Shows a "Share screen" dialog once.
    pub async fn shared_screencast() -> Result<Arc<PortalSession>> {
        SHARED_CAST
            .get_or_try_init(|| async { Self::open_cast().await.map(Arc::new) })
            .await
            .cloned()
    }

    async fn open_cast() -> Result<Self> {
        let token_file = token_path("portal-screencast-token");
        let saved = load_token(&token_file);
        let cast = Screencast::new().await.map_err(portal_err)?;
        let session = cast
            .create_session(Default::default())
            .await
            .map_err(portal_err)?;
        cast.select_sources(
            &session,
            SelectSourcesOptions::default()
                .set_sources(SourceType::MONITOR)
                .set_multiple(true)
                .set_cursor_mode(CursorMode::EMBEDDED)
                .set_persist_mode(PersistMode::ExplicitlyRevoked)
                .set_restore_token(saved.as_deref()),
        )
        .await
        .map_err(portal_err)?;
        let started = cast
            .start(&session, None, Default::default())
            .await
            .map_err(portal_err)?
            .response()
            .map_err(|e| Error::Platform(format!("screen sharing was not allowed ({e})")))?;
        save_token(&token_file, started.restore_token());
        let streams = to_streams(started.streams());
        if streams.is_empty() {
            return Err(Error::Platform("the portal shared no screens".into()));
        }
        let fd = cast
            .open_pipe_wire_remote(&session, Default::default())
            .await
            .map_err(portal_err)?;
        let geometry = geometry_of(&streams);
        spawn_pipewire(fd, &streams, geometry.clone(), false)?;
        tracing::info!(
            streams = streams.len(),
            "screencast-only portal session started"
        );
        Ok(Self {
            kind: Kind::Cast { session },
            streams,
            geometry,
            started: Instant::now(),
        })
    }

    async fn open() -> Result<Self> {
        let token_file = token_path("portal-restore-token");
        let saved = load_token(&token_file);

        let proxy = RemoteDesktop::new().await.map_err(|e| match e {
            ashpd::Error::PortalNotFound(_) => Error::Unsupported(
                "this desktop's portal can't control the mouse and keyboard \
                 (Sway and Hyprland can't yet, see docs/WAYLAND.md)"
                    .into(),
            ),
            e => portal_err(e),
        })?;
        let session = proxy
            .create_session(Default::default())
            .await
            .map_err(portal_err)?;
        proxy
            .select_devices(
                &session,
                SelectDevicesOptions::default()
                    .set_devices(DeviceType::KEYBOARD | DeviceType::POINTER)
                    .set_persist_mode(PersistMode::ExplicitlyRevoked)
                    .set_restore_token(saved.as_deref()),
            )
            .await
            .map_err(portal_err)?;

        let cast = Screencast::new().await.map_err(portal_err)?;
        // Ask for the pointer's position as data next to each frame, so Kairo
        // notices when you move the mouse (Wayland tells apps nothing else).
        // Kairo then draws the pointer into screenshots itself. Portals that
        // can't do this draw it into the frames, and Kairo can't notice you.
        let metadata = cast
            .available_cursor_modes()
            .await
            .is_ok_and(|m| m.contains(CursorMode::METADATA));
        cast.select_sources(
            &session,
            SelectSourcesOptions::default()
                .set_sources(SourceType::MONITOR)
                .set_multiple(true)
                .set_cursor_mode(if metadata {
                    CursorMode::METADATA
                } else {
                    CursorMode::EMBEDDED
                }),
        )
        .await
        .map_err(portal_err)?;

        let started = proxy
            .start(&session, None, Default::default())
            .await
            .map_err(portal_err)?
            .response()
            .map_err(|e| Error::Platform(format!("screen sharing was not allowed ({e})")))?;

        save_token(&token_file, started.restore_token());
        let streams = to_streams(started.streams());
        if streams.is_empty() {
            return Err(Error::Platform("the portal shared no screens".into()));
        }

        let fd = cast
            .open_pipe_wire_remote(&session, Default::default())
            .await
            .map_err(portal_err)?;
        let geometry = geometry_of(&streams);
        spawn_pipewire(fd, &streams, geometry.clone(), metadata)?;

        tracing::info!(
            streams = streams.len(),
            pointer_data = metadata,
            "portal session started"
        );
        if !metadata {
            tracing::warn!(
                "the screen-sharing portal can't report the pointer: moving the mouse won't stop Kairo"
            );
        }
        Ok(Self {
            kind: Kind::Remote { proxy, session },
            streams,
            geometry,
            started: Instant::now(),
        })
    }

    /// Streams in portal order.
    pub fn streams(&self) -> &[PortalStream] {
        &self.streams
    }

    /// The newest frame of stream `index`, waiting up to 2 s for the first one.
    pub async fn frame(&self, index: usize) -> Result<Frame> {
        let stream = self
            .streams
            .get(index)
            .ok_or_else(|| Error::Platform(format!("no stream {index}")))?;
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            let newest = stream.latest.lock().expect("frame lock").snapshot();
            if let Some(f) = newest {
                return Ok(Frame {
                    display: index as u32,
                    ..f
                });
            }
            if Instant::now() > deadline {
                return Err(Error::Platform(
                    "no video from the screen-sharing stream yet".into(),
                ));
            }
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
    }

    /// Displays in Kairo's physical-pixel space. Each display's physical size
    /// is its frame size; origins are logical origins scaled by the same factor.
    pub async fn displays(&self) -> Result<Vec<Display>> {
        let mut sizes = Vec::new();
        for i in 0..self.streams.len() {
            sizes.push(self.frame(i).await?.size);
        }
        let geometry: Vec<StreamGeometry> = self
            .streams
            .iter()
            .zip(&sizes)
            .map(|(s, size)| StreamGeometry {
                logical_origin: s.logical_origin,
                logical_size: s.logical_size,
                frame_size: Some(*size),
            })
            .collect();
        let origins = pointer::layout(&geometry);
        Ok(geometry
            .iter()
            .zip(origins)
            .enumerate()
            .map(|(i, (g, origin))| Display {
                id: i as u32,
                name: format!("screen {}", i + 1),
                origin,
                size: g.frame_size.unwrap_or(g.logical_size),
                scale_factor: g.scale(),
                primary: i == 0,
            })
            .collect())
    }

    /// Map a physical virtual-desktop point to (stream node, logical x, y).
    async fn locate(&self, p: Point) -> Result<(u32, f64, f64)> {
        let displays = self.displays().await?;
        let (i, p) = display_at(&displays, p)?;
        let d = &displays[i];
        let s = &self.streams[i];
        let sx = s.logical_size.width as f64 / d.size.width.max(1) as f64;
        let sy = s.logical_size.height as f64 / d.size.height.max(1) as f64;
        Ok((
            s.node_id,
            (p.x - d.origin.x) as f64 * sx,
            (p.y - d.origin.y) as f64 * sy,
        ))
    }

    fn remote(&self) -> Result<(&RemoteDesktop, &Session<RemoteDesktop>)> {
        match &self.kind {
            Kind::Remote { proxy, session } => Ok((proxy, session)),
            Kind::Cast { .. } | Kind::NoInput => Err(Error::Unsupported(
                "this desktop lets Kairo see the screen but not use the mouse and keyboard \
                 (see docs/WAYLAND.md)"
                    .into(),
            )),
        }
    }

    /// Index of the stream showing the given logical rectangle, if any.
    pub fn stream_for(&self, origin: Point, size: Size) -> Option<usize> {
        self.streams
            .iter()
            .position(|s| s.logical_origin == origin && s.logical_size == size)
            .or_else(|| {
                // A single shared monitor of the right size: use it.
                (self.streams.len() == 1 && self.streams[0].logical_size == size).then_some(0)
            })
    }

    /// Move the pointer to a physical point.
    pub async fn move_to(&self, p: Point) -> Result<()> {
        let (node, x, y) = self.locate(p).await?;
        let (proxy, session) = self.remote()?;
        // Before and after: the pointer reports in between are Kairo's own.
        pointer::kairo_moved(p);
        let r = proxy
            .notify_pointer_motion_absolute(session, node, x, y, Default::default())
            .await
            .map_err(portal_err);
        pointer::kairo_moved(p);
        r
    }

    /// Press or release a mouse button ([`button`] codes).
    pub async fn button(&self, code: i32, pressed: bool) -> Result<()> {
        let state = if pressed {
            KeyState::Pressed
        } else {
            KeyState::Released
        };
        let (proxy, session) = self.remote()?;
        proxy
            .notify_pointer_button(session, code, state, Default::default())
            .await
            .map_err(portal_err)
    }

    /// Scroll by wheel clicks. Positive `dy` scrolls down.
    pub async fn scroll(&self, dx: i32, dy: i32) -> Result<()> {
        let (proxy, session) = self.remote()?;
        if dy != 0 {
            proxy
                .notify_pointer_axis_discrete(session, Axis::Vertical, dy, Default::default())
                .await
                .map_err(portal_err)?;
        }
        if dx != 0 {
            proxy
                .notify_pointer_axis_discrete(session, Axis::Horizontal, dx, Default::default())
                .await
                .map_err(portal_err)?;
        }
        Ok(())
    }

    /// Press or release a key by X keysym.
    pub async fn keysym(&self, keysym: u32, pressed: bool) -> Result<()> {
        let state = if pressed {
            KeyState::Pressed
        } else {
            KeyState::Released
        };
        let (proxy, session) = self.remote()?;
        proxy
            .notify_keyboard_keysym(session, keysym as i32, state, Default::default())
            .await
            .map_err(portal_err)
    }

    /// How long this session has been open.
    pub fn age(&self) -> Duration {
        self.started.elapsed()
    }
}

/// How far outside a screen (in pixels) a point may land and still be moved
/// onto that screen's edge. Rounding when scaling can push a point just past it.
const EDGE_SLACK: i32 = 2;

/// Which display shows `p`, and the point to use on it. A point up to
/// [`EDGE_SLACK`] pixels outside a display is moved onto its edge; anything
/// further out is an error, so Kairo never clicks a different place.
fn display_at(displays: &[Display], p: Point) -> Result<(usize, Point)> {
    let rect = |d: &Display| {
        kairo_core::geometry::Rect::new(d.origin.x, d.origin.y, d.size.width, d.size.height)
    };
    if let Some(i) = displays.iter().position(|d| rect(d).contains(p)) {
        return Ok((i, p));
    }
    let clamp = |d: &Display| {
        let right = d.origin.x + d.size.width.max(1) as i32 - 1;
        let bottom = d.origin.y + d.size.height.max(1) as i32 - 1;
        Point::new(p.x.clamp(d.origin.x, right), p.y.clamp(d.origin.y, bottom))
    };
    displays
        .iter()
        .enumerate()
        .map(|(i, d)| {
            let q = clamp(d);
            (i, q, (q.x - p.x).abs().max((q.y - p.y).abs()))
        })
        .filter(|(_, _, off)| *off <= EDGE_SLACK)
        .min_by_key(|(_, _, off)| *off)
        .map(|(i, q, _)| (i, q))
        .ok_or_else(|| Error::Platform(format!("point ({}, {}) is outside every screen", p.x, p.y)))
}

/// Run a PipeWire main loop on its own thread, keeping the newest frame of
/// each stream in its `Latest` slot.
fn spawn_pipewire(
    fd: OwnedFd,
    streams: &[PortalStream],
    geometry: Geometry,
    metadata: bool,
) -> Result<()> {
    let targets: Vec<(u32, Latest)> = streams
        .iter()
        .map(|s| (s.node_id, s.latest.clone()))
        .collect();
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<()>>();
    std::thread::Builder::new()
        .name("kairo-pipewire".into())
        .spawn(move || {
            if let Err(e) = pipewire_thread(fd, targets, geometry, metadata, &ready_tx) {
                let _ = ready_tx.send(Err(e));
            }
        })
        .map_err(|e| Error::Platform(format!("could not start the video thread: {e}")))?;
    ready_rx
        .recv_timeout(Duration::from_secs(5))
        .map_err(|_| Error::Platform("PipeWire did not start".into()))?
}

#[allow(unsafe_code)] // raw buffer hand-off; each block says why it is sound
fn pipewire_thread(
    fd: OwnedFd,
    targets: Vec<(u32, Latest)>,
    geometry: Geometry,
    metadata: bool,
    ready: &std::sync::mpsc::Sender<Result<()>>,
) -> Result<()> {
    use pipewire::context::ContextRc;
    use pipewire::main_loop::MainLoopRc;
    use pipewire::properties::properties;
    use pipewire::spa::param::format::{FormatProperties, MediaSubtype, MediaType};
    use pipewire::spa::param::format_utils;
    use pipewire::spa::param::video::{VideoFormat, VideoInfoRaw};
    use pipewire::spa::param::ParamType;
    use pipewire::spa::pod::serialize::PodSerializer;
    use pipewire::spa::pod::{self, Pod};
    use pipewire::spa::utils::{Direction, Fraction, Rectangle, SpaTypes};
    use pipewire::stream::{StreamFlags, StreamRc};

    let pw = |e: pipewire::Error| Error::Platform(format!("PipeWire: {e}"));
    pipewire::init();
    let main_loop = MainLoopRc::new(None).map_err(pw)?;
    let context = ContextRc::new(&main_loop, None).map_err(pw)?;
    // Connect through the portal's file descriptor (works inside sandboxes too).
    let core = context.connect_fd_rc(fd, None).map_err(pw)?;

    let mut keep = Vec::new();
    let slots: Vec<Latest> = targets.iter().map(|(_, l)| l.clone()).collect();
    let meta_param = cursor_meta_param()?;
    for (index, (node_id, latest)) in targets.into_iter().enumerate() {
        let stream = StreamRc::new(
            core.clone(),
            "kairo-screen",
            properties! {
                *pipewire::keys::MEDIA_TYPE => "Video",
                *pipewire::keys::MEDIA_CATEGORY => "Capture",
                *pipewire::keys::MEDIA_ROLE => "Screen",
            },
        )
        .map_err(pw)?;

        let listener = stream
            .add_local_listener_with_user_data(VideoInfoRaw::default())
            .param_changed({
                let geometry = geometry.clone();
                let meta_param = meta_param.clone();
                move |stream, info, id, param| {
                    let Some(param) = param else { return };
                    if id != ParamType::Format.as_raw() {
                        return;
                    }
                    if let Ok((MediaType::Video, MediaSubtype::Raw)) =
                        format_utils::parse_format(param)
                    {
                        let _ = info.parse(param);
                        let size = info.size();
                        if let Some(g) = geometry.lock().expect("geometry lock").get_mut(index) {
                            g.frame_size = Some(Size::new(size.width, size.height));
                        }
                        if metadata {
                            // Ask for the pointer's position and picture with each buffer.
                            if let Some(pod) = Pod::from_bytes(&meta_param) {
                                if let Err(e) = stream.update_params(&mut [pod]) {
                                    tracing::warn!(error = %e, "could not ask for pointer data");
                                }
                            }
                        }
                    }
                }
            })
            .add_buffer({
                let latest = latest.clone();
                move |_, _, _| latest.lock().expect("frame lock").pool += 1
            })
            .remove_buffer({
                let latest = latest.clone();
                move |_, _, removed| {
                    // PipeWire is freeing this buffer: forget it, never give it back.
                    let mut slot = latest.lock().expect("frame lock");
                    slot.pool = slot.pool.saturating_sub(1);
                    if slot
                        .held
                        .as_ref()
                        .is_some_and(|h| h.buf.as_ptr() == removed)
                    {
                        slot.held = None;
                    }
                }
            })
            .process({
                let latest = latest.clone();
                let geometry = geometry.clone();
                move |stream, info| {
                    // SAFETY: called on the loop thread; the buffer is ours until queued.
                    let Some(raw) = std::ptr::NonNull::new(unsafe { stream.dequeue_raw_buffer() })
                    else {
                        return;
                    };
                    // Keep the newest buffer without copying it (a 1080p copy is
                    // 8 MB, up to 30 times a second). Kairo copies it only when it
                    // asks for a frame; the previous buffer goes back right away.
                    let cursor = if metadata {
                        // SAFETY: as above.
                        unsafe { read_cursor(raw, info) }
                    } else {
                        None
                    };
                    let held = unsafe { hold(raw, info) };
                    let mut slot = latest.lock().expect("frame lock");
                    if let Some(update) = cursor {
                        let size = info.size();
                        if let Some(at) = apply_cursor(&mut slot, update, size.width, size.height) {
                            drop(slot);
                            let origin = pointer::layout(&geometry.lock().expect("geometry lock"))
                                .get(index)
                                .copied()
                                .unwrap_or(Point::new(0, 0));
                            pointer::report(Point::new(origin.x + at.x, origin.y + at.y));
                            slot = latest.lock().expect("frame lock");
                        }
                    }
                    let old = match held {
                        Some(mut h) => {
                            slot.seq += 1;
                            h.seq = slot.seq;
                            let old = slot.held.replace(h).map(|h| h.buf);
                            if slot.pool < 2 {
                                // A one-buffer stream: copy now and give it back.
                                slot.snapshot();
                                if let Some(h) = slot.held.take() {
                                    // SAFETY: dequeued above and not queued since.
                                    unsafe { stream.queue_raw_buffer(h.buf.as_ptr()) };
                                }
                            }
                            old
                        }
                        None => Some(raw),
                    };
                    drop(slot);
                    if let Some(old) = old {
                        // SAFETY: `old` was dequeued from this stream and not queued since.
                        unsafe { stream.queue_raw_buffer(old.as_ptr()) };
                    }
                }
            })
            .register()
            .map_err(pw)?;

        let obj = pod::object!(
            SpaTypes::ObjectParamFormat,
            ParamType::EnumFormat,
            pod::property!(FormatProperties::MediaType, Id, MediaType::Video),
            pod::property!(FormatProperties::MediaSubtype, Id, MediaSubtype::Raw),
            pod::property!(
                FormatProperties::VideoFormat,
                Choice,
                Enum,
                Id,
                VideoFormat::BGRx,
                VideoFormat::BGRx,
                VideoFormat::RGBx,
                VideoFormat::BGRA,
                VideoFormat::RGBA
            ),
            pod::property!(
                FormatProperties::VideoSize,
                Choice,
                Range,
                Rectangle,
                Rectangle {
                    width: 1920,
                    height: 1080
                },
                Rectangle {
                    width: 1,
                    height: 1
                },
                Rectangle {
                    width: 8192,
                    height: 8192
                }
            ),
            pod::property!(
                FormatProperties::VideoFramerate,
                Choice,
                Range,
                Fraction,
                Fraction { num: 30, denom: 1 },
                Fraction { num: 0, denom: 1 },
                Fraction { num: 240, denom: 1 }
            ),
        );
        let bytes =
            PodSerializer::serialize(std::io::Cursor::new(Vec::new()), &pod::Value::Object(obj))
                .map_err(|e| Error::Platform(format!("PipeWire format: {e:?}")))?
                .0
                .into_inner();
        let mut params =
            [Pod::from_bytes(&bytes)
                .ok_or_else(|| Error::Platform("bad PipeWire format".into()))?];
        stream
            .connect(
                Direction::Input,
                Some(node_id),
                StreamFlags::AUTOCONNECT | StreamFlags::MAP_BUFFERS,
                &mut params,
            )
            .map_err(pw)?;
        keep.push((stream, listener));
    }

    let _ = ready.send(Ok(()));
    main_loop.run();
    for slot in &slots {
        // The streams are about to free their buffers.
        slot.lock().expect("frame lock").held = None;
    }
    drop(keep);
    Ok(())
}

/// Read where a just-dequeued buffer keeps its picture, without copying it.
/// `None` if the buffer holds nothing usable (it should be given back).
///
/// # Safety
/// `raw` must be a buffer just dequeued from a stream with mapped buffers.
#[allow(unsafe_code)]
unsafe fn hold(
    raw: std::ptr::NonNull<pipewire::sys::pw_buffer>,
    info: &pipewire::spa::param::video::VideoInfoRaw,
) -> Option<Held> {
    use pipewire::spa::param::video::VideoFormat;
    let format = match info.format() {
        VideoFormat::BGRx | VideoFormat::BGRA => PixelFormat::Bgra8,
        VideoFormat::RGBx | VideoFormat::RGBA => PixelFormat::Rgba8,
        _ => return None, // we only negotiate 4-byte formats
    };
    let size = info.size();
    let (w, h) = (size.width, size.height);
    if w == 0 || h == 0 {
        return None;
    }
    // SAFETY (caller): `raw` and its spa_buffer are valid while dequeued.
    let buffer = unsafe { raw.as_ref().buffer };
    if buffer.is_null() || unsafe { (*buffer).n_datas == 0 || (*buffer).datas.is_null() } {
        return None;
    }
    // `Data` is a transparent wrapper around `spa_data`.
    let data = unsafe { &mut *((*buffer).datas as *mut pipewire::spa::buffer::Data) };
    let chunk = data.chunk();
    // In metadata cursor mode a buffer may carry only the pointer: its
    // picture is marked damaged or empty. Keep the previous picture then.
    if chunk.size() == 0
        || chunk.as_raw().flags & pipewire::spa::sys::SPA_CHUNK_FLAG_CORRUPTED as i32 != 0
    {
        return None;
    }
    let offset = chunk.offset() as usize;
    let stride = if chunk.stride() > 0 {
        chunk.stride() as usize
    } else {
        w as usize * 4
    };
    let bytes = data.data()?;
    let need = offset + stride * h as usize;
    if bytes.len() < need {
        return None;
    }
    Some(Held {
        buf: raw,
        pixels: bytes[offset..].as_ptr(),
        len: need - offset,
        size: Size::new(w, h),
        stride,
        format,
        at: Instant::now(),
        seq: 0,
    })
}

/// What one buffer's cursor metadata says.
struct CursorUpdate {
    /// Where the pointer is, in this stream's frame pixels.
    at: Point,
    /// Its picture, if the buffer carries news about it.
    image: ImageUpdate,
}

enum ImageUpdate {
    /// No news: keep the picture we have.
    Same,
    /// The compositor hides the pointer.
    Hidden,
    /// A new picture.
    New(CursorImage),
}

/// Store a cursor update in the stream's slot. Returns the pointer's position
/// in frame pixels when it is on this stream (`w` x `h`).
fn apply_cursor(slot: &mut Slot, update: CursorUpdate, w: u32, h: u32) -> Option<Point> {
    let on_stream = update.at.x >= 0
        && update.at.y >= 0
        && (update.at.x as u32) < w
        && (update.at.y as u32) < h;
    let cursor = slot.cursor.get_or_insert_with(CursorState::default);
    let at = on_stream.then_some(update.at);
    let mut changed = cursor.at != at;
    cursor.at = at;
    match update.image {
        ImageUpdate::Same => {}
        ImageUpdate::Hidden => {
            changed |= cursor.image.is_some();
            cursor.image = None;
        }
        ImageUpdate::New(image) => {
            changed = true;
            cursor.image = Some(Arc::new(image));
        }
    }
    if changed {
        slot.cursor_seq += 1;
    }
    at
}

/// The PipeWire parameter that asks for cursor metadata (position plus a
/// picture of up to 1024x1024 pixels) with every buffer.
fn cursor_meta_param() -> Result<Vec<u8>> {
    use pipewire::spa::pod::{
        self, serialize::PodSerializer, ChoiceValue, Object, Property, Value,
    };
    use pipewire::spa::sys;
    use pipewire::spa::utils::{Choice, ChoiceEnum, ChoiceFlags, Id};
    let meta_size = |side: i32| {
        (std::mem::size_of::<sys::spa_meta_cursor>() + std::mem::size_of::<sys::spa_meta_bitmap>())
            as i32
            + side * side * 4
    };
    let object = Object {
        type_: sys::SPA_TYPE_OBJECT_ParamMeta,
        id: sys::SPA_PARAM_Meta,
        properties: vec![
            Property {
                key: sys::SPA_PARAM_META_type,
                flags: pod::PropertyFlags::empty(),
                value: Value::Id(Id(sys::SPA_META_Cursor)),
            },
            Property {
                key: sys::SPA_PARAM_META_size,
                flags: pod::PropertyFlags::empty(),
                value: Value::Choice(ChoiceValue::Int(Choice(
                    ChoiceFlags::empty(),
                    ChoiceEnum::Range {
                        default: meta_size(64),
                        min: meta_size(1),
                        max: meta_size(1024),
                    },
                ))),
            },
        ],
    };
    PodSerializer::serialize(std::io::Cursor::new(Vec::new()), &Value::Object(object))
        .map(|(c, _)| c.into_inner())
        .map_err(|e| Error::Platform(format!("PipeWire pointer data: {e:?}")))
}

/// Read a buffer's cursor metadata: where the pointer is and, when it
/// changed, its picture (turned into premultiplied RGBA).
///
/// # Safety
/// `raw` must be a buffer just dequeued from a stream.
#[allow(unsafe_code)]
unsafe fn read_cursor(
    raw: std::ptr::NonNull<pipewire::sys::pw_buffer>,
    _info: &pipewire::spa::param::video::VideoInfoRaw,
) -> Option<CursorUpdate> {
    use pipewire::spa::param::video::VideoFormat;
    use pipewire::spa::sys;
    use std::mem::size_of;
    // SAFETY (caller): `raw` and its spa_buffer are valid while dequeued.
    let buffer = unsafe { raw.as_ref().buffer };
    if buffer.is_null() {
        return None;
    }
    let meta = unsafe { sys::spa_buffer_find_meta(buffer, sys::SPA_META_Cursor) };
    if meta.is_null() {
        return None;
    }
    let (data, size) = unsafe { ((*meta).data as *const u8, (*meta).size as usize) };
    if data.is_null() || size < size_of::<sys::spa_meta_cursor>() {
        return None;
    }
    // SAFETY: `size` bytes at `data` belong to this meta; we never read past them.
    let cursor = unsafe { std::ptr::read_unaligned(data as *const sys::spa_meta_cursor) };
    if cursor.id == 0 {
        return None; // no cursor news in this buffer
    }
    let at = Point::new(cursor.position.x, cursor.position.y);
    let bitmap_at = cursor.bitmap_offset as usize;
    if bitmap_at < size_of::<sys::spa_meta_cursor>()
        || bitmap_at + size_of::<sys::spa_meta_bitmap>() > size
    {
        return Some(CursorUpdate {
            at,
            image: ImageUpdate::Same,
        });
    }
    let bitmap =
        unsafe { std::ptr::read_unaligned(data.add(bitmap_at) as *const sys::spa_meta_bitmap) };
    if bitmap.format == 0 {
        return Some(CursorUpdate {
            at,
            image: ImageUpdate::Same,
        });
    }
    if (bitmap.offset as usize) < size_of::<sys::spa_meta_bitmap>() {
        return Some(CursorUpdate {
            at,
            image: ImageUpdate::Hidden,
        });
    }
    let (w, h) = (bitmap.size.width as usize, bitmap.size.height as usize);
    let stride = if bitmap.stride > 0 {
        bitmap.stride as usize
    } else {
        w * 4
    };
    let start = bitmap_at + bitmap.offset as usize;
    if w == 0 || h == 0 || w > 1024 || h > 1024 || stride < w * 4 || start + stride * h > size {
        return Some(CursorUpdate {
            at,
            image: ImageUpdate::Same,
        });
    }
    // Byte positions of red, green, blue and alpha in each pixel.
    let order = match bitmap.format {
        f if f == VideoFormat::RGBA.as_raw() => [0, 1, 2, 3],
        f if f == VideoFormat::BGRA.as_raw() => [2, 1, 0, 3],
        f if f == VideoFormat::ARGB.as_raw() => [1, 2, 3, 0],
        f if f == VideoFormat::ABGR.as_raw() => [3, 2, 1, 0],
        _ => {
            return Some(CursorUpdate {
                at,
                image: ImageUpdate::Same,
            })
        }
    };
    // SAFETY: checked above that `start + stride * h <= size`.
    let src = unsafe { std::slice::from_raw_parts(data.add(start), stride * h) };
    let mut rgba = Vec::with_capacity(w * h * 4);
    for row in src.chunks_exact(stride).take(h) {
        for px in row[..w * 4].chunks_exact(4) {
            rgba.extend(order.map(|i| px[i]));
        }
    }
    Some(CursorUpdate {
        at,
        image: ImageUpdate::New(CursorImage {
            size: Size::new(w as u32, h as u32),
            hotspot: Point::new(cursor.hotspot.x, cursor.hotspot.y),
            rgba,
        }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn display(id: u32, x: i32, y: i32, w: u32, h: u32) -> Display {
        Display {
            id,
            name: format!("screen {id}"),
            origin: Point::new(x, y),
            size: Size::new(w, h),
            scale_factor: 1.0,
            primary: id == 0,
        }
    }

    fn two_screens() -> Vec<Display> {
        vec![
            display(0, 0, 0, 1920, 1080),
            display(1, 1920, 0, 2560, 1440),
        ]
    }

    #[test]
    fn point_inside_a_screen_is_used_as_is() {
        let d = two_screens();
        assert_eq!(
            display_at(&d, Point::new(10, 10)).unwrap(),
            (0, Point::new(10, 10))
        );
        assert_eq!(
            display_at(&d, Point::new(1920, 1200)).unwrap(),
            (1, Point::new(1920, 1200))
        );
    }

    #[test]
    fn point_just_outside_is_moved_onto_the_edge() {
        let d = two_screens();
        assert_eq!(
            display_at(&d, Point::new(-2, 5)).unwrap(),
            (0, Point::new(0, 5))
        );
        assert_eq!(
            display_at(&d, Point::new(100, 1081)).unwrap(),
            (0, Point::new(100, 1079))
        );
        assert_eq!(
            display_at(&d, Point::new(4481, 1441)).unwrap(),
            (1, Point::new(4479, 1439))
        );
    }

    #[test]
    fn point_outside_every_screen_is_refused() {
        let d = two_screens();
        // Below the smaller first screen, but beside the taller second one.
        assert!(display_at(&d, Point::new(500, 1300)).is_err());
        assert!(display_at(&d, Point::new(-3, 0)).is_err());
        assert!(display_at(&d, Point::new(9000, 9000)).is_err());
        assert!(display_at(&[], Point::new(0, 0)).is_err());
    }

    fn update(x: i32, y: i32, image: ImageUpdate) -> CursorUpdate {
        CursorUpdate {
            at: Point::new(x, y),
            image,
        }
    }

    fn arrow() -> CursorImage {
        CursorImage {
            size: Size::new(1, 1),
            hotspot: Point::new(0, 0),
            rgba: vec![255, 255, 255, 255],
        }
    }

    #[test]
    fn pointer_on_this_screen_is_reported() {
        let mut slot = Slot::default();
        let at = apply_cursor(
            &mut slot,
            update(10, 20, ImageUpdate::New(arrow())),
            100,
            100,
        );
        assert_eq!(at, Some(Point::new(10, 20)));
        assert!(slot.cursor.as_ref().unwrap().image.is_some());
    }

    #[test]
    fn pointer_on_another_screen_is_not_reported_or_drawn() {
        let mut slot = Slot::default();
        apply_cursor(
            &mut slot,
            update(10, 20, ImageUpdate::New(arrow())),
            100,
            100,
        );
        assert_eq!(
            apply_cursor(&mut slot, update(150, 20, ImageUpdate::Same), 100, 100),
            None
        );
        assert_eq!(slot.cursor.as_ref().unwrap().at, None);
    }

    #[test]
    fn a_moved_pointer_redraws_the_copy() {
        let mut slot = Slot::default();
        apply_cursor(&mut slot, update(1, 1, ImageUpdate::New(arrow())), 100, 100);
        let before = slot.cursor_seq;
        apply_cursor(&mut slot, update(1, 1, ImageUpdate::Same), 100, 100);
        assert_eq!(
            slot.cursor_seq, before,
            "same place, same picture: no redraw"
        );
        apply_cursor(&mut slot, update(2, 1, ImageUpdate::Same), 100, 100);
        assert!(slot.cursor_seq > before);
        let moved = slot.cursor_seq;
        apply_cursor(&mut slot, update(2, 1, ImageUpdate::Hidden), 100, 100);
        assert!(slot.cursor_seq > moved);
        assert!(slot.cursor.as_ref().unwrap().image.is_none());
    }

    #[test]
    fn the_pointer_data_request_serializes() {
        let bytes = cursor_meta_param().unwrap();
        assert!(pipewire::spa::pod::Pod::from_bytes(&bytes).is_some());
    }
}
