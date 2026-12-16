//! Blender's continuous grab: during a modal move, rotate or scale, a pointer that reaches the
//! canvas's edge is put back at the opposite edge, and the operation goes on as if it had
//! carried on past the edge. The operation reads the pointer itself, so a panel or the rail
//! under it never interrupts it either.

use eframe::egui::{Pos2, Rect, Vec2};

/// How close to the canvas's edge (points) the pointer is put back at the other side.
const EDGE: f32 = 3.0;
/// How many frames a cursor move is waited for before it is taken not to work (the web
/// build, or a system that refuses it): wrapping then stops for the session.
const PATIENCE: u32 = 12;

/// A put-back asked for and not yet seen: where to, and what it added to the offset.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Pending {
    to: Pos2,
    added: Vec2,
    frames: u32,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Wrap {
    /// Added to the real pointer: how far the put-backs have carried it.
    offset: Vec2,
    pending: Option<Pending>,
    /// Where the operation's pointer was last.
    last: Option<Pos2>,
    /// Moving the cursor didn't work: the pointer is only read, never put back.
    off: bool,
}

impl Wrap {
    /// The operation's pointer for the real one at `raw` on a canvas `rect`, and where to
    /// put the real cursor when it has reached an edge.
    pub(crate) fn step(&mut self, rect: Rect, raw: Pos2) -> (Pos2, Option<Pos2>) {
        if let Some(mut p) = self.pending {
            if raw.distance(p.to) > 1.5 {
                p.frames += 1;
                if p.frames <= PATIENCE {
                    // Not there yet: the operation holds where it was.
                    self.pending = Some(p);
                    return (self.last.unwrap_or(raw + self.offset), None);
                }
                // The cursor didn't move: undo what the put-back added, and stop.
                self.offset -= p.added;
                self.off = true;
            }
            self.pending = None;
        }
        let at = raw + self.offset;
        self.last = Some(at);
        if self.off {
            return (at, None);
        }
        let inner = rect.shrink(EDGE);
        let mut to = raw;
        if raw.x <= inner.left() {
            to.x = inner.right() - 1.0;
        } else if raw.x >= inner.right() {
            to.x = inner.left() + 1.0;
        }
        if raw.y <= inner.top() {
            to.y = inner.bottom() - 1.0;
        } else if raw.y >= inner.bottom() {
            to.y = inner.top() + 1.0;
        }
        if to == raw || inner.width() < 4.0 || inner.height() < 4.0 {
            return (at, None);
        }
        let added = raw - to;
        self.offset += added;
        self.pending = Some(Pending {
            to,
            added,
            frames: 0,
        });
        (at, Some(to))
    }

    /// Whether moving the cursor was found not to work.
    #[cfg(test)]
    pub(crate) fn is_off(&self) -> bool {
        self.off
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::pos2;

    fn canvas() -> Rect {
        Rect::from_min_max(pos2(100.0, 50.0), pos2(900.0, 650.0))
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
        assert!((to.x - 104.0).abs() < 1e-3 && to.y == 300.0, "{to:?}");
        // Until the cursor is seen there, the operation holds.
        assert_eq!(w.step(canvas(), pos2(899.0, 300.0)).0, pos2(898.0, 300.0));
        // There: it carries on past the right edge, as if the pointer had gone on.
        assert_eq!(w.step(canvas(), to).0, pos2(898.0, 300.0));
        let (at, none) = w.step(canvas(), to + Vec2::new(50.0, 0.0));
        assert_eq!(at, pos2(948.0, 300.0));
        assert!(none.is_none());
    }

    #[test]
    fn it_wraps_both_ways_and_on_both_axes_and_from_past_the_edge() {
        let mut w = Wrap::default();
        // Flicked out over a panel at the left in one move: back in at the right.
        let (at, to) = w.step(canvas(), pos2(40.0, 200.0));
        assert_eq!(at, pos2(40.0, 200.0));
        let to = to.unwrap();
        assert!(to.x > 890.0);
        assert_eq!(w.step(canvas(), to).0, pos2(40.0, 200.0));
        // Then off the top: back in at the bottom.
        let (_, to) = w.step(canvas(), pos2(to.x - 10.0, 51.0));
        let to = to.unwrap();
        assert!(to.y > 640.0);
        let (at, _) = w.step(canvas(), to);
        assert_eq!(at, pos2(30.0, 51.0));
    }

    #[test]
    fn where_the_cursor_cant_be_moved_wrapping_stops_without_a_jump() {
        let mut w = Wrap::default();
        let (_, to) = w.step(canvas(), pos2(898.0, 300.0));
        assert!(to.is_some());
        // The cursor never arrives.
        let mut at = pos2(0.0, 0.0);
        for _ in 0..=PATIENCE {
            at = w.step(canvas(), pos2(899.0, 300.0)).0;
        }
        assert!(w.is_off());
        assert_eq!(at, pos2(899.0, 300.0), "the real pointer again");
        assert_eq!(
            w.step(canvas(), pos2(899.5, 300.0)),
            (pos2(899.5, 300.0), None)
        );
    }
}
