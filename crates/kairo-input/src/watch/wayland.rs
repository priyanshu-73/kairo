//! Noticing *your* mouse on Wayland.
//!
//! Wayland doesn't tell apps about input, but the screen-sharing portal
//! reports where the pointer is (`kairo_portal::pointer`). Kairo knows where
//! it last put the pointer, so a pointer somewhere else means a person moved
//! it, and Kairo stops.
//!
//! Only the mouse can be noticed this way: typing on the keyboard still
//! doesn't stop Kairo on Wayland.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use kairo_core::geometry::Point;
use kairo_core::ports::HumanInputEvent;
use kairo_core::Result;

use crate::HumanWatcher;

/// How far (physical pixels) the pointer may be from where Kairo put it.
/// Scaling between the compositor's coordinates and ours rounds by a pixel
/// or two.
const TOLERANCE: i32 = 6;

/// After Kairo moves the pointer, the compositor reports the old and
/// in-between positions for a little while. Those are Kairo's, not yours.
const SETTLE: Duration = Duration::from_millis(150);

/// Decides, one pointer report at a time, whether a person moved it.
#[derive(Debug, Default)]
pub struct PointerJudge {
    /// The last position that is explained (by Kairo or already reported).
    known: Option<Point>,
}

impl PointerJudge {
    /// `p` was just reported. `kairo` is where and when Kairo last put the
    /// pointer. True when a person moved it.
    pub fn moved_by_person(
        &mut self,
        p: Point,
        now: Instant,
        kairo: Option<(Point, Instant)>,
    ) -> bool {
        let near = |a: Point, b: Point| (a.x - b.x).abs().max((a.y - b.y).abs()) <= TOLERANCE;
        let explained = match kairo {
            // Kairo is moving it, or just did: everything is Kairo's.
            Some((_, at)) if now.saturating_duration_since(at) < SETTLE => true,
            // Right where Kairo left it.
            Some((target, _)) if near(p, target) => true,
            _ => false,
        };
        let person = !explained && self.known.is_some_and(|k| !near(p, k));
        self.known = Some(p);
        person
    }
}

/// Feed pointer reports from the portal to `watcher`. The portal session
/// opens later, on first use; reports start then.
pub fn spawn(watcher: HumanWatcher) -> Result<()> {
    let judge = Mutex::new(PointerJudge::default());
    kairo_portal::pointer::on_pointer(move |p| {
        let person = judge
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .moved_by_person(p, Instant::now(), kairo_portal::pointer::last_kairo_move());
        if person {
            watcher.notify(HumanInputEvent::Mouse);
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(x: i32, y: i32) -> Point {
        Point::new(x, y)
    }

    #[test]
    fn a_person_moving_the_pointer_is_noticed() {
        let mut j = PointerJudge::default();
        let t = Instant::now();
        assert!(
            !j.moved_by_person(p(100, 100), t, None),
            "first report is the baseline"
        );
        assert!(j.moved_by_person(p(140, 100), t + Duration::from_millis(30), None));
    }

    #[test]
    fn tiny_jitter_is_not_a_person() {
        let mut j = PointerJudge::default();
        let t = Instant::now();
        j.moved_by_person(p(100, 100), t, None);
        assert!(!j.moved_by_person(p(103, 98), t, None));
    }

    #[test]
    fn kairo_s_own_glide_never_stops_it() {
        let mut j = PointerJudge::default();
        let t = Instant::now();
        j.moved_by_person(p(0, 0), t, None);
        // Kairo glides to (500, 300); reports arrive during and after.
        for (i, x) in [50, 200, 400, 500].iter().enumerate() {
            let now = t + Duration::from_millis(20 * i as u64);
            let kairo = Some((p(*x, 300), now));
            assert!(!j.moved_by_person(p(*x - 10, 290), now, kairo), "step {i}");
        }
        // A late report of where Kairo left it, long after the move.
        let late = t + Duration::from_secs(2);
        let kairo = Some((p(500, 300), t + Duration::from_millis(60)));
        assert!(!j.moved_by_person(p(501, 300), late, kairo));
    }

    #[test]
    fn a_person_moving_after_kairo_is_noticed() {
        let mut j = PointerJudge::default();
        let t = Instant::now();
        let kairo = Some((p(500, 300), t));
        j.moved_by_person(p(500, 300), t + Duration::from_millis(30), kairo);
        // A while later the pointer is somewhere Kairo didn't put it.
        let later = t + Duration::from_millis(400);
        assert!(j.moved_by_person(p(620, 340), later, kairo));
    }
}
