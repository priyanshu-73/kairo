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

/// The newest frame of one stream, shared with the PipeWire thread.
type Latest = Arc<Mutex<Option<Frame>>>;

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
}

/// An open portal session.
pub struct PortalSession {
    kind: Kind,
    streams: Vec<PortalStream>,
    started: Instant,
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
                latest: Arc::new(Mutex::new(None)),
            }
        })
        .collect()
}

impl PortalSession {
    /// The one session for this process. The first call shows the portal
    /// dialog (unless a saved restore token is still valid).
    pub async fn shared() -> Result<Arc<PortalSession>> {
        SHARED
            .get_or_try_init(|| async { Self::open().await.map(Arc::new) })
            .await
            .cloned()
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
        spawn_pipewire(
            fd,
            streams
                .iter()
                .map(|s| (s.node_id, s.latest.clone()))
                .collect(),
        )?;
        tracing::info!(
            streams = streams.len(),
            "screencast-only portal session started"
        );
        Ok(Self {
            kind: Kind::Cast { session },
            streams,
            started: Instant::now(),
        })
    }

    async fn open() -> Result<Self> {
        let token_file = token_path("portal-restore-token");
        let saved = load_token(&token_file);

        let proxy = RemoteDesktop::new().await.map_err(portal_err)?;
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
        cast.select_sources(
            &session,
            SelectSourcesOptions::default()
                .set_sources(SourceType::MONITOR)
                .set_multiple(true)
                // Draw the real cursor into frames so the model sees it.
                .set_cursor_mode(CursorMode::EMBEDDED),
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
        spawn_pipewire(
            fd,
            streams
                .iter()
                .map(|s| (s.node_id, s.latest.clone()))
                .collect(),
        )?;

        tracing::info!(streams = streams.len(), "portal session started");
        Ok(Self {
            kind: Kind::Remote { proxy, session },
            streams,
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
            if let Some(f) = stream.latest.lock().expect("frame lock").clone() {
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
        let mut out = Vec::new();
        for (i, s) in self.streams.iter().enumerate() {
            let f = self.frame(i).await?;
            let scale = f.size.width as f64 / s.logical_size.width.max(1) as f64;
            out.push(Display {
                id: i as u32,
                name: format!("screen {}", i + 1),
                origin: Point::new(
                    (s.logical_origin.x as f64 * scale).round() as i32,
                    (s.logical_origin.y as f64 * scale).round() as i32,
                ),
                size: f.size,
                scale_factor: scale,
                primary: i == 0,
            });
        }
        Ok(out)
    }

    /// Map a physical virtual-desktop point to (stream node, logical x, y).
    async fn locate(&self, p: Point) -> Result<(u32, f64, f64)> {
        let displays = self.displays().await?;
        let (i, d) = displays
            .iter()
            .enumerate()
            .find(|(_, d)| {
                kairo_core::geometry::Rect::new(d.origin.x, d.origin.y, d.size.width, d.size.height)
                    .contains(p)
            })
            .or_else(|| displays.iter().enumerate().next())
            .ok_or_else(|| Error::Platform("no screens".into()))?;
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
            Kind::Cast { .. } => Err(Error::Unsupported(
                "this portal session shares the screen only".into(),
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
        proxy
            .notify_pointer_motion_absolute(session, node, x, y, Default::default())
            .await
            .map_err(portal_err)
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

/// Run a PipeWire main loop on its own thread, keeping the newest frame of
/// each stream in its `Latest` slot.
fn spawn_pipewire(fd: OwnedFd, targets: Vec<(u32, Latest)>) -> Result<()> {
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<()>>();
    std::thread::Builder::new()
        .name("kairo-pipewire".into())
        .spawn(move || {
            if let Err(e) = pipewire_thread(fd, targets, &ready_tx) {
                let _ = ready_tx.send(Err(e));
            }
        })
        .map_err(|e| Error::Platform(format!("could not start the video thread: {e}")))?;
    ready_rx
        .recv_timeout(Duration::from_secs(5))
        .map_err(|_| Error::Platform("PipeWire did not start".into()))?
}

fn pipewire_thread(
    fd: OwnedFd,
    targets: Vec<(u32, Latest)>,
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
    for (node_id, latest) in targets {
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
            .param_changed(|_, info, id, param| {
                let Some(param) = param else { return };
                if id != ParamType::Format.as_raw() {
                    return;
                }
                if let Ok((MediaType::Video, MediaSubtype::Raw)) = format_utils::parse_format(param)
                {
                    let _ = info.parse(param);
                }
            })
            .process(move |stream, info| {
                let Some(mut buffer) = stream.dequeue_buffer() else {
                    return;
                };
                let datas = buffer.datas_mut();
                let Some(data) = datas.first_mut() else {
                    return;
                };
                let size = info.size();
                let (w, h) = (size.width, size.height);
                if w == 0 || h == 0 {
                    return;
                }
                let chunk = data.chunk();
                let offset = chunk.offset() as usize;
                let stride = if chunk.stride() > 0 {
                    chunk.stride() as usize
                } else {
                    w as usize * 4
                };
                let format = match info.format() {
                    VideoFormat::BGRx | VideoFormat::BGRA => PixelFormat::Bgra8,
                    VideoFormat::RGBx | VideoFormat::RGBA => PixelFormat::Rgba8,
                    _ => return, // we only negotiate 4-byte formats
                };
                let Some(bytes) = data.data() else { return };
                let need = offset + stride * h as usize;
                if bytes.len() < need {
                    return;
                }
                let frame = Frame {
                    display: 0,
                    size: Size::new(w, h),
                    stride,
                    format,
                    data: bytes[offset..need].to_vec().into(),
                    captured_at: Instant::now(),
                };
                *latest.lock().expect("frame lock") = Some(frame);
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
    drop(keep);
    Ok(())
}
