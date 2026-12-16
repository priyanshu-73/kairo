//! `kairo-probe`: poke the platform layer by hand.
//!
//! ```text
//! kairo-probe env                       # display server, OS
//! kairo-probe displays                  # list monitors
//! kairo-probe capture [--out shot.png]  # time a screenshot (+ save a downscaled PNG)
//! kairo-probe watch --secs 10           # print real mouse/keyboard activity
//! kairo-probe move 100 200              # glide the pointer (3 s countdown first)
//! kairo-probe click 100 200             # click at a physical pixel (3 s countdown first)
//! kairo-probe type "hello"              # type into the focused window (3 s countdown)
//! kairo-probe key ctrl+s                # press a shortcut (3 s countdown)
//! kairo-probe a11y                      # dump the accessibility tree
//! ```

use std::time::{Duration, Instant};

use clap::{Parser, Subcommand};
use kairo_core::action::{Action, KeyCombo, MouseButton};
use kairo_core::geometry::{Point, Size};
use kairo_core::platform::DisplayServer;
use kairo_core::ports::{FrameEncoder, HumanInputWatcher};

#[derive(Parser)]
#[command(
    name = "kairo-probe",
    version,
    about = "Test Kairo's eyes and hands on this machine"
)]
struct Cli {
    /// Act immediately, without the 3-second countdown.
    #[arg(long, global = true)]
    now: bool,
    #[command(subcommand)]
    cmd: Cmd,
}

static NOW: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[derive(Subcommand)]
enum Cmd {
    /// Show which display server and backends Kairo will use.
    Env,
    /// List monitors.
    Displays,
    /// Capture the primary monitor and report timing.
    Capture {
        /// Also save a PNG (shrunk to fit 1280x800) here.
        #[arg(long)]
        out: Option<std::path::PathBuf>,
        /// Number of captures to time.
        #[arg(long, default_value_t = 5)]
        repeat: u32,
        /// Which display (see `displays`); default: the primary one.
        #[arg(long)]
        display: Option<u32>,
    },
    /// Print real (human) mouse/keyboard activity; Kairo's own input is ignored.
    Watch {
        /// How long to watch.
        #[arg(long, default_value_t = 10)]
        secs: u64,
    },
    /// Glide the pointer to physical pixel X Y.
    Move {
        /// Pixels from the left of the virtual desktop.
        x: i32,
        /// Pixels from the top.
        y: i32,
    },
    /// Click at physical pixel X Y.
    Click {
        /// Pixels from the left of the virtual desktop.
        x: i32,
        /// Pixels from the top.
        y: i32,
    },
    /// Type text into the focused window.
    Type {
        /// The text to type.
        text: String,
    },
    /// Press a key or shortcut, e.g. `ctrl+s`.
    Key {
        /// The combo.
        combo: String,
    },
    /// Dump the accessibility tree.
    A11y,
    /// List installed apps, or show which app a name resolves to (opens nothing).
    Apps {
        /// A name to resolve, e.g. "notepad".
        query: Option<String>,
    },
    /// Open an installed app by name.
    Open {
        /// e.g. "Text Editor" or "notepad".
        name: String,
    },
}

async fn countdown() {
    if NOW.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    for i in (1..=3).rev() {
        eprintln!("acting in {i}… (switch to the target window)");
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

async fn act(a: Action) -> anyhow::Result<()> {
    countdown().await;
    let t = Instant::now();
    kairo_input::default_sink()?.perform(&a).await?;
    println!("done: {} ({} ms)", a.describe(), t.elapsed().as_millis());
    Ok(())
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    kairo_telemetry::init(kairo_telemetry::LogFormat::Pretty);
    kairo_input::init_platform();
    let cli = Cli::parse();
    NOW.store(cli.now, std::sync::atomic::Ordering::Relaxed);
    match cli.cmd {
        Cmd::Env => {
            println!("display server: {:?}", DisplayServer::detect());
            println!("os: {} / {}", std::env::consts::OS, std::env::consts::ARCH);
        }
        Cmd::Displays => {
            for d in kairo_capture::default_source()?.displays().await? {
                println!(
                    "#{} {:<12} at ({}, {}) {}x{} scale {}{}",
                    d.id,
                    d.name,
                    d.origin.x,
                    d.origin.y,
                    d.size.width,
                    d.size.height,
                    d.scale_factor,
                    if d.primary { " (primary)" } else { "" }
                );
            }
        }
        Cmd::Capture {
            out,
            repeat,
            display,
        } => {
            let src = kairo_capture::default_source()?;
            let displays = src.displays().await?;
            let d = match display {
                Some(id) => displays
                    .iter()
                    .find(|d| d.id == id)
                    .ok_or_else(|| anyhow::anyhow!("no display {id}"))?
                    .clone(),
                None => displays
                    .iter()
                    .find(|d| d.primary)
                    .unwrap_or(&displays[0])
                    .clone(),
            };
            let mut times = Vec::new();
            let mut last = None;
            for _ in 0..repeat.max(1) {
                let t = Instant::now();
                last = Some(src.capture(d.id).await?);
                times.push(t.elapsed().as_millis());
            }
            let frame = last.expect("at least one capture");
            println!(
                "display #{} {}x{} · capture ms: {:?} (min {} ms)",
                d.id,
                frame.size.width,
                frame.size.height,
                times,
                times.iter().min().unwrap()
            );
            // Content check without looking at the picture: brightness and how much isn't black.
            let (mut sum, mut lit, mut n) = (0u64, 0u64, 0u64);
            for y in (0..frame.size.height as usize).step_by(7) {
                for x in (0..frame.size.width as usize).step_by(7) {
                    let i = y * frame.stride + x * 4;
                    let px = &frame.data[i..i + 3];
                    let l = (px[0] as u64 + px[1] as u64 + px[2] as u64) / 3;
                    sum += l;
                    lit += (l > 8) as u64;
                    n += 1;
                }
            }
            println!(
                "content: average brightness {}/255, {:.0}% of pixels not black",
                sum / n.max(1),
                lit as f64 * 100.0 / n.max(1) as f64
            );
            let t = Instant::now();
            let target = frame.size.fit_within(Size::new(1280, 800));
            let png = kairo_capture::encode::PngEncoder.encode(&frame, target)?;
            println!(
                "encode {}x{} PNG: {} KB in {} ms",
                target.width,
                target.height,
                png.bytes.len() / 1024,
                t.elapsed().as_millis()
            );
            if let Some(path) = out {
                std::fs::write(&path, &png.bytes)?;
                println!("saved {}", path.display());
            }
        }
        Cmd::Watch { secs } => {
            let w = kairo_input::HumanWatcher::default();
            let mut rx = w.subscribe();
            if !kairo_input::start_watching(&w)? {
                println!("this platform doesn't let apps watch input (Wayland). The kill switch still works.");
                return Ok(());
            }
            println!("watching for {secs} s: move the mouse or press a key…");
            let started = Instant::now();
            let end = tokio::time::Instant::now() + Duration::from_secs(secs);
            let mut count = 0;
            while let Ok(Ok(ev)) = tokio::time::timeout_at(end, rx.recv()).await {
                count += 1;
                println!("{:>6} ms  {ev:?}", started.elapsed().as_millis());
            }
            println!("{count} events");
        }
        Cmd::Move { x, y } => {
            act(Action::Move {
                to: Point::new(x, y),
            })
            .await?
        }
        Cmd::Click { x, y } => {
            act(Action::Click {
                at: Some(Point::new(x, y)),
                button: MouseButton::Left,
                count: 1,
                modifiers: vec![],
            })
            .await?
        }
        Cmd::Type { text } => act(Action::Type { text }).await?,
        Cmd::Key { combo } => {
            let combo = KeyCombo::parse(&combo)
                .ok_or_else(|| anyhow::anyhow!("bad key combo {combo:?}"))?;
            act(Action::Key { combo }).await?
        }
        Cmd::Apps { query } => {
            let apps = kairo_apps::installed();
            match query {
                None => {
                    println!("{} apps:", apps.len());
                    for a in &apps {
                        println!("  {}", a.name);
                    }
                }
                Some(q) => match kairo_apps::resolve(&apps, &q) {
                    Some(a) => println!("\"{q}\" → {} ({:?})", a.name, a.launch),
                    None => println!(
                        "\"{q}\" → no match. Similar: {:?}",
                        kairo_apps::suggest(&apps, &q, 6)
                    ),
                },
            }
        }
        Cmd::Open { name } => {
            use kairo_core::ports::AppLauncher;
            let opened = kairo_apps::SystemLauncher.open(&name).await?;
            println!("opened {opened}");
        }
        Cmd::A11y => {
            let tree = kairo_a11y::default_tree();
            match tree.focused_app().await? {
                Some(title) => println!("window in front: {title}"),
                None => println!("window in front: (unknown on this desktop)"),
            }
            let started = std::time::Instant::now();
            let els = tree.snapshot().await?;
            println!(
                "{} elements in {} ms",
                els.len(),
                started.elapsed().as_millis()
            );
            if els.is_empty() {
                println!("(none: no accessibility bus, Wayland, or no active window)");
            }
            print!("{}", kairo_a11y::to_prompt(&els, |r| r));
        }
    }
    Ok(())
}
