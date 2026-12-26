//! How far a view is turned on a sheet: by quarter turns, exactly.

use glam::{DVec2, Vec2Swizzles as _};

/// How far something is turned, counter-clockwise. (Exact: it swaps and negates coordinates, and
/// with no turn they are given back as they are. [`crate::blocks::exact_rotor`] is the same for a
/// copy of a block, which can lie at any angle.)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum QuarterTurn {
    #[default]
    None,
    /// A quarter turn counter-clockwise.
    Left,
    Half,
    /// A quarter turn clockwise.
    Right,
}

impl QuarterTurn {
    pub const ALL: [QuarterTurn; 4] = [
        QuarterTurn::None,
        QuarterTurn::Left,
        QuarterTurn::Half,
        QuarterTurn::Right,
    ];

    /// The direction `v`, turned.
    pub fn apply(self, v: DVec2) -> DVec2 {
        match self {
            QuarterTurn::None => v,
            QuarterTurn::Left => DVec2::new(-v.y, v.x),
            QuarterTurn::Half => -v,
            QuarterTurn::Right => DVec2::new(v.y, -v.x),
        }
    }

    /// The direction that is `v` once turned.
    pub fn undo(self, v: DVec2) -> DVec2 {
        self.back().apply(v)
    }

    /// A box's width and height, once turned.
    pub fn sides(self, size: DVec2) -> DVec2 {
        if self.is_sideways() { size.yx() } else { size }
    }

    /// The side of a box (which way, -1 to 1, in x and y) that is `side` once turned.
    pub fn side(self, side: (i8, i8)) -> (i8, i8) {
        let v = self.undo(DVec2::new(f64::from(side.0), f64::from(side.1)));
        (v.x as i8, v.y as i8)
    }

    /// Whether what ran across runs up.
    pub fn is_sideways(self) -> bool {
        matches!(self, QuarterTurn::Left | QuarterTurn::Right)
    }

    /// This turn, and then `by`.
    #[must_use]
    pub fn then(self, by: QuarterTurn) -> QuarterTurn {
        Self::ALL[(self as usize + by as usize) % 4]
    }

    /// The turn that undoes it.
    #[must_use]
    pub fn back(self) -> QuarterTurn {
        Self::ALL[(4 - self as usize) % 4]
    }

    pub fn degrees(self) -> f64 {
        90.0 * f64::from(self as u8)
    }

    pub fn radians(self) -> f64 {
        self.degrees().to_radians()
    }

    /// 0, 90, 180 or 270 degrees; none for any other.
    pub fn from_degrees(degrees: f64) -> Option<QuarterTurn> {
        Self::ALL.into_iter().find(|t| t.degrees() == degrees)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Bounds, PlacedView, View, ViewId, Viewport};
    use proptest::prelude::*;

    #[test]
    fn quarter_turns_are_exact() {
        let v = DVec2::new(0.1, -1e9 / 3.0);
        for t in QuarterTurn::ALL {
            assert_eq!(t.undo(t.apply(v)), v);
            assert_eq!(t.then(t.back()), QuarterTurn::None);
            assert_eq!(QuarterTurn::from_degrees(t.degrees()), Some(t));
            let rotor = crate::blocks::exact_rotor(t.degrees());
            assert_eq!(rotor.rotate(v), t.apply(v), "{t:?}");
            for u in QuarterTurn::ALL {
                assert_eq!(t.then(u).apply(v), u.apply(t.apply(v)));
            }
        }
        assert_eq!(QuarterTurn::Left.apply(DVec2::X), DVec2::Y);
        assert_eq!(QuarterTurn::Left.side((1, 0)), (0, -1));
        assert_eq!(QuarterTurn::from_degrees(45.0), None);
    }

    proptest! {
        #[test]
        fn to_world_undoes_to_paper_at_every_quarter_turn(
            scale in 0.01..1000.0_f64,
            center in (-1e6..1e6_f64, -1e6..1e6_f64),
            size in (1.0..1e5_f64, 1.0..1e5_f64),
            at in (0.0..800.0_f64, 0.0..800.0_f64),
            p in (-1e6..1e6_f64, -1e6..1e6_f64),
            turn in 0..4_usize,
        ) {
            let v = |(x, y): (f64, f64)| DVec2::new(x, y);
            let crop = Bounds::from_center_half_size(v(center), v(size) * 0.5);
            let mut view = View::new("Plan", crop, scale);
            let mut port = Viewport::new(ViewId(1), v(at));
            port.turn = QuarterTurn::ALL[turn];
            let placed = PlacedView::new(ViewId(1), &view, &port);
            let near = |a: DVec2, b: DVec2, of: f64| (a - b).length() <= 1e-9 * of;
            let p = v(p);
            prop_assert!(near(placed.to_world(placed.to_paper(p)), p, 1e7));
            // The crop's corners are the frame's.
            let (crop, frame) = (placed.crop(), placed.frame.bounds());
            let ends = [crop.min, crop.max].map(|c| placed.to_paper(c));
            let room = 1e7 / scale;
            prop_assert!(near(ends[0].min(ends[1]), frame.min, room));
            prop_assert!(near(ends[0].max(ends[1]), frame.max, room));
            // Written back and placed again, it is the same.
            placed.apply(&mut view, &mut port);
            let again = PlacedView::new(ViewId(1), &view, &port);
            prop_assert_eq!(again.turn, placed.turn);
            prop_assert!(near(again.frame.size, placed.frame.size, 1e7));
        }
    }
}
