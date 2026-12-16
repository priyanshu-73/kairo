//! Diagnostic: compare X11 capture strategies on the current display (prints statistics only).
//! Linux (X11) only; on other systems it just says so.

#[cfg(not(target_os = "linux"))]
fn main() {
    println!("x11_diag is for Linux (X11) only");
}

#[cfg(target_os = "linux")]
fn main() {
    imp::main();
}

#[cfg(target_os = "linux")]
mod imp {
    use x11rb::connection::Connection;
    use x11rb::protocol::composite::ConnectionExt as _;
    use x11rb::protocol::xproto::{ConnectionExt as _, CreateGCAux, ImageFormat, SubwindowMode};

    fn stats(data: &[u8], w: usize, h: usize) -> String {
        let (mut s, mut lit, mut n) = (0u64, 0u64, 0u64);
        for y in (0..h).step_by(9) {
            for x in (0..w).step_by(9) {
                let i = (y * w + x) * 4;
                if i + 3 > data.len() {
                    continue;
                }
                let l = (data[i] as u64 + data[i + 1] as u64 + data[i + 2] as u64) / 3;
                s += l;
                lit += (l > 8) as u64;
                n += 1;
            }
        }
        format!(
            "avg {}/255, {}% not black",
            s / n.max(1),
            lit * 100 / n.max(1)
        )
    }

    pub fn main() {
        let (conn, screen) = x11rb::connect(None).unwrap();
        let scr = conn.setup().roots[screen].clone();
        let (w, h) = (1920u16, 1080u16);
        let (x, y) = (0i16, 168i16);
        let t = std::time::Instant::now();
        let r = conn
            .get_image(ImageFormat::Z_PIXMAP, scr.root, x, y, w, h, !0)
            .unwrap()
            .reply()
            .unwrap();
        println!(
            "1. root GetImage           : {} ({} ms)",
            stats(&r.data, w as usize, h as usize),
            t.elapsed().as_millis()
        );

        match conn
            .composite_query_version(0, 4)
            .ok()
            .and_then(|c| c.reply().ok())
        {
            Some(v) => println!("   composite {}.{}", v.major_version, v.minor_version),
            None => println!("   no composite"),
        }
        let t = std::time::Instant::now();
        match conn.composite_get_overlay_window(scr.root).unwrap().reply() {
            Ok(cow) => {
                let r = conn
                    .get_image(ImageFormat::Z_PIXMAP, cow.overlay_win, x, y, w, h, !0)
                    .unwrap()
                    .reply();
                match r {
                    Ok(r) => println!(
                        "2. overlay-window GetImage : {} ({} ms)",
                        stats(&r.data, w as usize, h as usize),
                        t.elapsed().as_millis()
                    ),
                    Err(e) => println!("2. overlay-window GetImage : error {e}"),
                }
                let _ = conn.composite_release_overlay_window(scr.root);
            }
            Err(e) => println!("2. overlay window: error {e}"),
        }

        let t = std::time::Instant::now();
        let pix = conn.generate_id().unwrap();
        conn.create_pixmap(scr.root_depth, pix, scr.root, w, h)
            .unwrap();
        let gc = conn.generate_id().unwrap();
        conn.create_gc(
            gc,
            pix,
            &CreateGCAux::new().subwindow_mode(SubwindowMode::INCLUDE_INFERIORS),
        )
        .unwrap();
        conn.copy_area(scr.root, pix, gc, x, y, 0, 0, w, h).unwrap();
        let r = conn
            .get_image(ImageFormat::Z_PIXMAP, pix, 0, 0, w, h, !0)
            .unwrap()
            .reply()
            .unwrap();
        println!(
            "3. CopyArea IncludeInferiors: {} ({} ms)",
            stats(&r.data, w as usize, h as usize),
            t.elapsed().as_millis()
        );
    }
}
