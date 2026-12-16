//! Blender's continuous grab: during a modal move, rotate or scale, a pointer that reaches the
//! canvas's edge is put back at the opposite edge, and the operation goes on as if it had
//! carried on past the edge. The operation reads the pointer itself, so a panel or the rail
//! under it never interrupts it either; and a pointer that leaves the window altogether (the
//! rail is narrow: a quick move crosses it between two frames) is brought back the same way.

use eframe::egui::{Pos2, Rect, Vec2};

/// How close to the canvas's edge (points) the pointer is put back at the other side.
const EDGE: f32 = 3.0;
/// How far inside the other side's edge zone it lands, so a small move back doesn't send it
/// straight round again.
const LAND: f32 = 12.0;
/// The narrowest canvas (points, along the axis) that wraps.
const ROOM: f32 = 120.0;
/// How many frames a cursor move is waited for before it is taken not to have happened.
const PATIENCE: u32 = 12;
/// How many moves in a row must not happen before the system is taken to refuse them (the
/// web build): wrapping then stops for the operation.
const TRIES: u32 = 3;

/// A put-back asked for and not yet seen: where from and to, and what it added to the offset.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Pending {
    from: Pos2,
    to: Pos2,
    added: Vec2,
    frames: u32,
}

impl Pending {
    /// Whether the real pointer at `raw` has been put back: on each axis it was moved along,
    /// it is nearer where it was sent than where it was. (Never "exactly there": by the next
    /// frame a moving mouse has already gone on from it; and until then the frames may still
    /// show it where it was.)
    fn arrived(&self, raw: Pos2) -> bool {
        let near =
            |raw: f32, from: f32, to: f32| from == to || (raw - to).abs() < (raw - from).abs();
        near(raw.x, self.from.x, self.to.x) && near(raw.y, self.from.y, self.to.y)
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Wrap {
    /// Added to the real pointer: how far the put-backs have carried it.
    offset: Vec2,
    pending: Option<Pending>,
    /// Where the operation's pointer was last.
    last: Option<Pos2>,
    /// Where the real pointer was last, and which way it last moved.
    seen: Option<Pos2>,
    heading: Vec2,
    /// The real pointer has been on the canvas: only then does it go round (an operation
    /// started from the rail or a menu doesn't pull the cursor off it).
    armed: bool,
    /// Put-backs in a row that didn't happen.
    failed: u32,
    /// Moving the cursor doesn't work here: the pointer is only read, never put back.
    off: bool,
}

impl Wrap {
    /// Whether the real pointer has been on the canvas yet in this operation.
    pub(crate) fn is_armed(&self) -> bool {
        self.armed
    }

    /// The operation's pointer for the real one at `raw` on a canvas `rect`, and where to
    /// put the real cursor when it has reached an edge.
    pub(crate) fn step(&mut self, rect: Rect, raw: Pos2) -> (Pos2, Option<Pos2>) {
        let mut put_back = false;
        if let Some(mut p) = self.pending {
            if p.arrived(raw) {
                self.failed = 0;
                put_back = true;
            } else {
                p.frames += 1;
                if p.frames <= PATIENCE {
                    // Not there yet: the operation holds where it was.
                    self.pending = Some(p);
                    return (self.last.unwrap_or(raw + self.offset), None);
                }
                // The cursor wasn't moved (it is still by where it was): what the put-back
                // added is taken off again, so nothing jumps.
                self.offset -= p.added;
                self.failed += 1;
                self.off = self.failed >= TRIES;
            }
            self.pending = None;
        }
        if let Some(seen) = self.seen
            && !put_back
            && raw != seen
        {
            self.heading = raw - seen;
        }
        self.seen = Some(raw);
        let at = raw + self.offset;
        self.last = Some(at);
        (at, self.put_back(rect, raw, sides(rect, raw)))
    }

    /// The pointer has left the `window` (during a modal operation with no button down the
    /// system stops reporting it): it is brought back in at the canvas's other side, as from
    /// the edge it left by. `moved` is the last place it was seen this frame, if it was.
    /// Returns the operation's pointer (held where it was) and where to put the cursor.
    pub(crate) fn left_window(
        &mut self,
        rect: Rect,
        window: Rect,
        moved: Option<Pos2>,
    ) -> (Option<Pos2>, Option<Pos2>) {
        if self.pending.is_some() {
            return (self.last, None);
        }
        if let Some(raw) = moved {
            if let Some(seen) = self.seen
                && raw != seen
            {
                self.heading = raw - seen;
            }
            self.seen = Some(raw);
            self.last = Some(raw + self.offset);
        }
        let Some(raw) = self.seen else {
            return (None, None);
        };
        // The edge it left by: the one it was heading for, else the nearest.
        let (mut sx, mut sy) = sides(rect, raw);
        let time = |from: f32, speed: f32, low: f32, high: f32| {
            if speed > 0.0 {
                ((high - from) / speed).max(0.0)
            } else if speed < 0.0 {
                ((low - from) / speed).max(0.0)
            } else {
                f32::INFINITY
            }
        };
        let tx = time(raw.x, self.heading.x, window.left(), window.right());
        let ty = time(raw.y, self.heading.y, window.top(), window.bottom());
        let (x_edge, toward_min) = if tx.is_finite() || ty.is_finite() {
            if tx <= ty {
                (true, self.heading.x < 0.0)
            } else {
                (false, self.heading.y < 0.0)
            }
        } else {
            let gaps = [
                (raw.x - window.left(), true, true),
                (window.right() - raw.x, true, false),
                (raw.y - window.top(), false, true),
                (window.bottom() - raw.y, false, false),
            ];
            let nearest = gaps
                .into_iter()
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .unwrap_or(gaps[0]);
            (nearest.1, nearest.2)
        };
        let side = if toward_min { -1 } else { 1 };
        if x_edge {
            sx = side;
        } else {
            sy = side;
        }
        (self.last, self.put_back(rect, raw, (sx, sy)))
    }

    /// Ask for the real pointer at `raw` to be put back at the other side from each edge in
    /// `sides` (-1: the left or top, 1: the right or bottom), and count what that carries the
    /// operation's pointer on by. None where nothing is to move, or moving doesn't work.
    fn put_back(&mut self, rect: Rect, raw: Pos2, (sx, sy): (i8, i8)) -> Option<Pos2> {
        if (sx, sy) == (0, 0) {
            self.armed = true;
        }
        if self.off || !self.armed {
            return None;
        }
        let inner = rect.shrink(EDGE);
        let mut to = raw;
        if inner.width() >= ROOM {
            match sx {
                -1 => to.x = inner.right() - LAND,
                1 => to.x = inner.left() + LAND,
                _ => {}
            }
        }
        if inner.height() >= ROOM {
            match sy {
                -1 => to.y = inner.bottom() - LAND,
                1 => to.y = inner.top() + LAND,
                _ => {}
            }
        }
        if to == raw {
            return None;
        }
        let added = raw - to;
        self.offset += added;
        self.pending = Some(Pending {
            from: raw,
            to,
            added,
            frames: 0,
        });
        Some(to)
    }

    /// Whether moving the cursor was found not to work.
    #[cfg(test)]
    pub(crate) fn is_off(&self) -> bool {
        self.off
    }
}

/// The edges of the canvas `rect` the pointer at `raw` has reached (or is past), per axis:
/// -1 the left or top, 1 the right or bottom, 0 neither.
fn sides(rect: Rect, raw: Pos2) -> (i8, i8) {
    let inner = rect.shrink(EDGE);
    let side = |at: f32, low: f32, high: f32| {
        if at <= low {
            -1
        } else if at >= high {
            1
        } else {
            0
        }
    };
    (
        side(raw.x, inner.left(), inner.right()),
        side(raw.y, inner.top(), inner.bottom()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{pos2, vec2};

    fn canvas() -> Rect {
        Rect::from_min_max(pos2(100.0, 50.0), pos2(900.0, 650.0))
    }

    fn window() -> Rect {
        Rect::from_min_max(pos2(0.0, 0.0), pos2(1200.0, 700.0))
    }

    /// A system's cursor, as the app sees it frame by frame: a put-back asked for in one
    /// frame is made `lag` frames later, and the mouse keeps moving all the while, so the
    /// cursor is never seen at the very spot it was put.
    struct System {
        cursor: Pos2,
        asked: Option<(Pos2, u32)>,
        lag: u32,
        /// A system that never moves the cursor.
        deaf: bool,
        put_backs: u32,
    }

    impl System {
        fn new(cursor: Pos2, lag: u32) -> Self {
            Self {
                cursor,
                asked: None,
                lag,
                deaf: false,
                put_backs: 0,
            }
        }

        /// One frame: the mouse moves by `motion` (half before a put-back that is due, half
        /// after), and the wrap reads the cursor. Returns the operation's pointer.
        fn frame(&mut self, wrap: &mut Wrap, motion: Vec2) -> Pos2 {
            self.cursor += motion * 0.5;
            if let Some((to, wait)) = self.asked {
                if wait == 0 {
                    self.cursor = to;
                    self.asked = None;
                    self.put_backs += 1;
                } else {
                    self.asked = Some((to, wait - 1));
                }
            }
            self.cursor += motion * 0.5;
            let (at, to) = wrap.step(canvas(), self.cursor);
            if let Some(to) = to
                && !self.deaf
            {
                assert!(self.asked.is_none(), "one put-back at a time");
                self.asked = Some((to, self.lag));
            }
            at
        }
    }

    /// Move steadily by `motion` a frame from the canvas's middle, and check the operation's
    /// pointer goes steadily on: never back, never a jump, several times round.
    fn goes_on_steadily(motion: Vec2, lag: u32) {
        let mut wrap = Wrap::default();
        let start = pos2(500.0, 350.0);
        let mut system = System::new(start, lag);
        let unit = motion.normalized();
        let step = motion.length();
        let mut was = wrap.step(canvas(), start).0;
        let frames = (8000.0 / step) as u32;
        for frame in 0..frames {
            let at = system.frame(&mut wrap, motion);
            let along = (at - was).dot(unit);
            let across = (at - was).dot(unit.rot90()).abs();
            assert!(
                along > -1e-3 && along < step * 1.5 + 1e-3 && across < 1e-3,
                "{motion:?} lag {lag} frame {frame}: {was:?} to {at:?}"
            );
            was = at;
        }
        assert!(!wrap.is_off());
        assert!(system.put_backs >= 4, "{motion:?}: {}", system.put_backs);
        // All but what was held while each put-back was made is travelled.
        let travelled = (was - start).dot(unit);
        let held = (system.put_backs + 1) as f32 * (lag + 2) as f32 * step;
        assert!(
            travelled > frames as f32 * step - held,
            "{motion:?} lag {lag}: {travelled}"
        );
    }

    #[test]
    fn inside_the_canvas_the_pointer_is_as_it_is() {
        let mut w = Wrap::default();
        assert_eq!(
            w.step(canvas(), pos2(400.0, 300.0)),
            (pos2(400.0, 300.0), None)
        );
        assert_eq!(
            w.step(canvas(), pos2(420.0, 310.0)),
            (pos2(420.0, 310.0), None)
        );
    }

    #[test]
    fn at_the_right_edge_it_goes_on_from_the_left_without_a_jump() {
        let mut w = Wrap::default();
        w.step(canvas(), pos2(800.0, 300.0));
        // Reaching the right edge: put back at the left, the operation where it was.
        let (at, to) = w.step(canvas(), pos2(898.0, 300.0));
        assert_eq!(at, pos2(898.0, 300.0));
        let to = to.expect("put back");
        assert!((to.x - 115.0).abs() < 1e-3 && to.y == 300.0, "{to:?}");
        // Until the cursor is seen there, the operation holds.
        assert_eq!(w.step(canvas(), pos2(899.0, 300.0)).0, pos2(898.0, 300.0));
        // There: it carries on past the right edge, as if the pointer had gone on.
        assert_eq!(w.step(canvas(), to).0, pos2(898.0, 300.0));
        let (at, none) = w.step(canvas(), to + vec2(50.0, 0.0));
        assert_eq!(at, pos2(948.0, 300.0));
        assert!(none.is_none());
    }

    /// The owner's report (#721): with a real mouse the cursor is never seen at the very
    /// spot it was put (it has moved on by the next frame), which used to count as "the
    /// system doesn't move the cursor" and stop the wrapping for the rest of the operation.
    #[test]
    fn a_moving_mouse_goes_round_again_and_again_each_way() {
        for lag in [0, 1, 3] {
            for motion in [
                vec2(37.0, 0.0),
                vec2(-37.0, 0.0),
                vec2(0.0, 29.0),
                vec2(0.0, -29.0),
                vec2(-180.0, 0.0),
                vec2(180.0, 0.0),
                vec2(-2.0, 0.0),
                vec2(0.0, 1.5),
            ] {
                goes_on_steadily(motion, lag);
            }
        }
    }

    #[test]
    fn left_then_right_then_up_and_down_in_one_operation() {
        let mut wrap = Wrap::default();
        let start = pos2(500.0, 350.0);
        let mut system = System::new(start, 1);
        wrap.step(canvas(), start);
        let mut at = start;
        let mut total = Vec2::ZERO;
        for motion in [
            vec2(-41.0, 0.0),
            vec2(41.0, 0.0),
            vec2(0.0, -33.0),
            vec2(0.0, 33.0),
            vec2(-41.0, 0.0),
        ] {
            let before = system.put_backs;
            for _ in 0..60 {
                at = system.frame(&mut wrap, motion);
            }
            assert!(system.put_backs >= before + 2, "{motion:?}");
            total += motion * 60.0;
        }
        assert!(!wrap.is_off());
        // (Held for a few frames at each put-back, it is a little short of the mouse.)
        let short = (start + total - at).length();
        assert!(short < system.put_backs as f32 * 4.0 * 41.0, "{short}");
    }

    #[test]
    fn it_wraps_on_both_axes_and_from_past_the_edge() {
        let mut w = Wrap::default();
        w.step(canvas(), pos2(300.0, 200.0));
        // Flicked out over a panel at the left in one move: back in at the right.
        let (at, to) = w.step(canvas(), pos2(40.0, 200.0));
        assert_eq!(at, pos2(40.0, 200.0));
        let to = to.unwrap();
        assert!(to.x > 880.0);
        assert_eq!(w.step(canvas(), to).0, pos2(40.0, 200.0));
        // Then off the top: back in at the bottom.
        let (_, to) = w.step(canvas(), pos2(to.x - 10.0, 51.0));
        let to = to.unwrap();
        assert!(to.y > 630.0);
        let (at, _) = w.step(canvas(), to);
        assert_eq!(at, pos2(30.0, 51.0));
    }

    #[test]
    fn a_small_move_back_after_a_put_back_doesnt_send_it_round_again() {
        let mut w = Wrap::default();
        w.step(canvas(), pos2(300.0, 200.0));
        let (_, to) = w.step(canvas(), pos2(101.0, 200.0));
        let to = to.unwrap();
        w.step(canvas(), to);
        let (at, again) = w.step(canvas(), to + vec2(5.0, 0.0));
        assert!(again.is_none());
        assert_eq!(at, pos2(106.0, 200.0));
    }

    /// An operation started from the rail or a menu doesn't pull the cursor off it: only a
    /// pointer that has been on the canvas goes round.
    #[test]
    fn a_pointer_not_yet_on_the_canvas_is_left_where_it_is() {
        let mut w = Wrap::default();
        assert_eq!(
            w.step(canvas(), pos2(40.0, 200.0)),
            (pos2(40.0, 200.0), None)
        );
        assert_eq!(w.left_window(canvas(), window(), None).1, None);
        assert_eq!(
            w.step(canvas(), pos2(60.0, 200.0)),
            (pos2(60.0, 200.0), None)
        );
        // On the canvas, then back out: now it goes round.
        w.step(canvas(), pos2(300.0, 200.0));
        assert!(w.step(canvas(), pos2(60.0, 200.0)).1.is_some());
    }

    /// The rail at the left is narrow: a quick move left crosses it between two frames and
    /// the pointer is out of the window, where the system stops reporting it. It comes back
    /// in at the right all the same.
    #[test]
    fn a_pointer_that_leaves_the_window_comes_back_at_the_other_side() {
        for (heading, last_seen) in [
            (vec2(-90.0, 0.0), pos2(130.0, 300.0)),
            (vec2(90.0, 4.0), pos2(870.0, 300.0)),
            (vec2(3.0, -80.0), pos2(500.0, 70.0)),
            (vec2(0.0, 80.0), pos2(500.0, 640.0)),
        ] {
            let mut w = Wrap::default();
            w.step(canvas(), pos2(500.0, 300.0));
            w.step(canvas(), last_seen - heading);
            // Seen once more this frame, then gone.
            let (at, to) = w.left_window(canvas(), window(), Some(last_seen));
            assert_eq!(at, Some(last_seen), "{heading:?}");
            let to = to.expect("brought back");
            assert!(canvas().shrink(EDGE).contains(to), "{to:?}");
            let far = if heading.x.abs() > heading.y.abs() {
                (to.x - last_seen.x) * heading.x
            } else {
                (to.y - last_seen.y) * heading.y
            };
            assert!(
                far < 0.0,
                "{heading:?}: at the side it didn't leave by, {to:?}"
            );
            // Still gone the next frame: held, and not asked for twice.
            assert_eq!(w.left_window(canvas(), window(), None), (at, None));
            // Back, and already moved on: the operation goes on from where it was.
            let (on, _) = w.step(canvas(), to + heading * 0.2);
            assert!((on - (last_seen + heading * 0.2)).length() < 1e-3, "{on:?}");
        }
    }

    /// It left the window with no move seen in that frame, and without ever moving: the
    /// nearest edge of the window is the one it left by.
    #[test]
    fn a_pointer_gone_without_a_heading_left_by_the_nearest_edge() {
        let mut w = Wrap::default();
        w.step(canvas(), pos2(140.0, 300.0));
        let (_, to) = w.left_window(canvas(), window(), None);
        assert!(to.unwrap().x > 880.0);
    }

    #[test]
    fn where_the_cursor_cant_be_moved_wrapping_stops_without_a_jump() {
        let mut wrap = Wrap::default();
        let mut system = System::new(pos2(800.0, 300.0), 0);
        system.deaf = true;
        let mut was = wrap.step(canvas(), system.cursor).0;
        // To the edge, and along it: the cursor is never put back.
        for frame in 0..(PATIENCE + 2) * (TRIES + 1) {
            let motion = if system.cursor.x < 897.0 {
                vec2(30.0, 0.0)
            } else {
                vec2(0.0, 1.0)
            };
            let at = system.frame(&mut wrap, motion);
            assert!(
                (at - was).length() <= 31.0,
                "frame {frame}: {was:?} to {at:?}"
            );
            was = at;
        }
        assert!(wrap.is_off());
        assert_eq!(was, system.cursor, "the real pointer again");
        assert_eq!(
            wrap.step(canvas(), pos2(899.5, 300.0)),
            (pos2(899.5, 300.0), None)
        );
    }

    /// One put-back that didn't happen (a hitch) doesn't stop the wrapping: the next does.
    #[test]
    fn one_missed_put_back_is_not_the_end_of_it() {
        let mut w = Wrap::default();
        w.step(canvas(), pos2(800.0, 300.0));
        assert!(w.step(canvas(), pos2(898.0, 300.0)).1.is_some());
        let mut again = None;
        for _ in 0..=PATIENCE {
            again = w.step(canvas(), pos2(898.0, 300.0)).1;
        }
        assert!(!w.is_off());
        let to = again.expect("asked again");
        assert_eq!(w.step(canvas(), to + vec2(6.0, 0.0)).0, pos2(904.0, 300.0));
    }
}
