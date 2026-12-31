//! The directions X and Y go in during a move, and while a segment is drawn: the global ones or
//! the coordinate base's, and in a move a line's. A line rested on while moving (a smart guides source) changes nothing by itself: the
//! same key pressed again goes along it (X) or square to it (Y) (#774).

use super::*;
use crate::guides::LineSource;

/// The global X and Y.
pub const GLOBAL: [DVec2; 2] = [DVec2::X, DVec2::Y];

/// Along `line` and square to it, each the way that goes mostly right or up, so a positive
/// distance does too. For a level line that is the
/// global pair.
pub(super) fn along_line(line: &LineSource) -> Option<[DVec2; 2]> {
    // (As good as level or plumb: exactly so.)
    const TRUE: f64 = 1e-9;
    let mut u = (line.b - line.a).try_normalize()?;
    if u.y.abs() <= TRUE {
        return Some(GLOBAL);
    }
    if u.x.abs() <= TRUE {
        u = DVec2::Y;
    }
    let forward = |d: DVec2| {
        // (At 45° both ways are as much up as across: up.)
        let main = if d.x.abs() > d.y.abs() * (1.0 + TRUE) {
            d.x
        } else {
            d.y
        };
        if main < 0.0 { -d } else { d }
    };
    // (Adding zero turns a -0 into 0.)
    Some([forward(u), forward(u.perp())].map(|d| d + DVec2::ZERO))
}

/// The directions of the straight line a move's new base point was clicked on: along it and square
/// to it. At a corner, of a slanted line there if there is one (the global ones are had anyway),
/// and of several, the one nearest level: a rectangle's sides then all say the same.
pub(super) fn at_base_point(p: &Pointer, ed: &Editor) -> Option<[DVec2; 2]> {
    let on = p.exact_snap()?;
    let ends = match on.entity {
        Some(id) if ed.doc.get(id).is_some_and(|e| e.kind.is_point()) => ed
            .doc
            .users_of(id)
            .filter_map(|line| ed.doc.shape(line))
            .collect(),
        _ => Vec::from_iter(ed.curve_snapped(on)),
    };
    let rank = |[u, _]: &[DVec2; 2]| (u.x != 0.0 && u.y != 0.0, u.x.abs());
    ends.into_iter()
        .filter_map(|shape| match shape {
            Shape::Line { a, b } => along_line(&LineSource { a, b, entity: None }),
            _ => None,
        })
        .max_by(|a, b| {
            let (a, b) = (rank(a), rank(b));
            a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))
        })
}

/// What moves and segments drawn follow, one after another (Set as coordinate base): a line, or a
/// block copy's own turn.
/// It is looked up each time, so it follows edits, and counts for nothing while it is deleted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoordinateBase {
    Line(EntityId),
    Copy(drift_core::InstanceId),
}

impl CoordinateBase {
    /// The one picked thing with a direction: a straight line (or its middle), a wall of one
    /// straight piece, or a block copy. Of a chain picked by a click, the side clicked.
    pub fn picked(ed: &Editor) -> Option<Self> {
        let (curves, middles) = (&ed.selection, &ed.selected_midpoints);
        let copies = &ed.selected_instances;
        let one = match (curves.len(), middles.len(), copies.len()) {
            (1, 0, 0) => Self::of_curve(ed, *curves.first()?)?,
            (0, 1, 0) => Self::of_curve(ed, *middles.first()?)?,
            (0, 0, 1) => Self::Copy(*copies.first()?),
            (2.., 0, 0) => {
                let side = ed.active()?;
                ed.whole_chain(side).filter(|chain| **chain == *curves)?;
                Self::of_curve(ed, side)?
            }
            _ => return None,
        };
        one.axes(ed).map(|_| one)
    }

    /// The same, for what is under the pointer.
    pub fn under_pointer(ed: &Editor) -> Option<Self> {
        let curve = ed.hovered_midpoint.or(ed.hovered);
        let one = match curve.and_then(|id| Self::of_curve(ed, id)) {
            Some(line) => line,
            None => Self::Copy(ed.hovered_instance?),
        };
        one.axes(ed).map(|_| one)
    }

    /// A straight line; a wall's face gives the part of the centreline it runs along, as faces
    /// are made again with each edit.
    fn of_curve(ed: &Editor, id: EntityId) -> Option<Self> {
        let Shape::Line { a, b } = ed.doc.shape(id)? else {
            return None;
        };
        let Some(wall) = ed.wall_owners().wall(id) else {
            return Some(Self::Line(id));
        };
        let path = ed.doc.path(ed.doc.wall(wall)?.centre)?;
        let (u, middle) = ((b - a).try_normalize()?, (a + b) * 0.5);
        let mut best: Option<(f64, EntityId)> = None;
        for &c in &path.curves {
            let Some(shape @ Shape::Line { a, b }) = ed.doc.shape(c) else {
                continue;
            };
            let along = (b - a)
                .try_normalize()
                .is_some_and(|w| w.perp_dot(u).abs() < 1e-6);
            let off = drift_geom::nearest_point(&shape, middle).distance(middle);
            if along && best.is_none_or(|(d, _)| off < d) {
                best = Some((off, c));
            }
        }
        best.map(|(_, c)| Self::Line(c))
    }

    fn line(self, ed: &Editor) -> Option<LineSource> {
        let (a, b) = match self {
            Self::Line(id) => match ed.doc.shape(id)? {
                Shape::Line { a, b } => (a, b),
                _ => return None,
            },
            Self::Copy(id) => {
                let copy = ed.doc.instance(id)?;
                (copy.at, copy.at + exact_rotor(copy.angle))
            }
        };
        let entity = match self {
            Self::Line(id) => Some(id),
            Self::Copy(_) => None,
        };
        Some(LineSource { a, b, entity })
    }

    /// Where X and Y go, for the tool in hand.
    pub fn base_axes(self, ed: &Editor) -> Option<BaseAxes> {
        let line = self.line(ed)?;
        Some(BaseAxes {
            dirs: along_line(&line)?,
            of_wall: line.entity.is_some_and(|id| ed.is_build(id)),
            line: line.entity.map(|_| line),
        })
    }

    /// Where X and Y go.
    pub fn axes(self, ed: &Editor) -> Option<[DVec2; 2]> {
        along_line(&self.line(ed)?)
    }

    /// Where its axes are drawn: the end of a line that X comes from (its middle
    /// is where its length shows), a copy's base point.
    pub fn at(self, ed: &Editor) -> Option<DVec2> {
        let line = self.line(ed)?;
        Some(match self {
            Self::Line(_) => {
                let [x, _] = along_line(&line)?;
                if (line.b - line.a).dot(x) < 0.0 {
                    line.b
                } else {
                    line.a
                }
            }
            Self::Copy(_) => line.a,
        })
    }
}

/// The coordinate base as the tool in hand gets it: where X and Y go, and the line that says so.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BaseAxes {
    pub dirs: [DVec2; 2],
    /// The line a segment locked to it can be parallel or square to (none: a block copy's turn).
    pub line: Option<LineSource>,
    /// `line` is a wall's: walls relate only to walls, and the sketch to the sketch (#313).
    pub of_wall: bool,
}

impl BaseAxes {
    /// The same directions, with no line to relate to unless `keep`.
    pub(super) fn relating(self, keep: bool) -> Self {
        Self {
            line: self.line.filter(|_| keep),
            ..self
        }
    }
}

/// What X and Y do with a coordinate base set, for a tool's hint.
pub(super) const BASE_KEYS: &str = "X: along the base · Y: square to it";

/// A segment being drawn kept to one direction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct DrawLock {
    pub(super) axis: Axis,
    /// The pair `axis` is one of, as it was when the key was pressed.
    axes: [DVec2; 2],
    /// What the segment gets with automatic relations on ([`GuideKind::Direction`]: nothing).
    pub(super) relation: GuideKind,
}

impl DrawLock {
    /// The lock after the key for `axis`, for a segment from `from`: along the coordinate base
    /// or square to it (the global axis with none set), and with the same key again, none.
    pub(super) fn toggle(
        now: Option<Self>,
        axis: Axis,
        base: Option<BaseAxes>,
        from: DVec2,
    ) -> Option<Self> {
        if now.is_some_and(|l| l.axis == axis) {
            return None;
        }
        let axes = base.map_or(GLOBAL, |b| b.dirs);
        let mut lock = Self {
            axis,
            axes,
            relation: GuideKind::Direction,
        };
        let line = base.and_then(|b| b.line);
        let u = lock.dir();
        lock.relation = match (axis, line.and_then(|l| Some((l.a, l.entity?)))) {
            // (A plumb base's too: level and plumb have relations of their own.)
            _ if u == DVec2::X => GuideKind::Horizontal,
            _ if u == DVec2::Y => GuideKind::Vertical,
            // From a place on the line itself, along it is the line extended.
            (Axis::X, Some((a, _))) if on_line(from, a, u) => GuideKind::Direction,
            (Axis::X, Some((_, id))) => GuideKind::Parallel(id),
            (Axis::Y, Some((_, id))) => GuideKind::Perpendicular(id),
            (_, None) => GuideKind::Direction,
        };
        Some(lock)
    }

    pub(super) fn dir(&self) -> DVec2 {
        self.axes[usize::from(self.axis == Axis::Y)]
    }

    /// What it is locked to, for a tool's hint.
    pub(super) fn hint(&self) -> String {
        let axis = self.axis;
        let to = match axis {
            _ if self.axes == GLOBAL => format!("to the {axis:?} axis"),
            Axis::X => "along the base".to_owned(),
            Axis::Y => "square to the base".to_owned(),
        };
        format!("Locked {to} ({axis:?} again to unlock)")
    }

    /// [`Tool::axis_dirs`] of a tool that draws segments.
    pub(super) fn dirs(now: Option<Self>, base: Option<BaseAxes>) -> [DVec2; 2] {
        let base = base.map_or(GLOBAL, |b| b.dirs);
        now.map_or(base, |l| l.axes)
    }

    /// [`Tool::follows_base`] of a tool that draws segments: not while one is locked another way,
    /// from before the base was set.
    pub(super) fn follows(now: Option<Self>, base: Option<BaseAxes>) -> bool {
        now.is_none_or(|l| base.is_some_and(|b| b.dirs == l.axes))
    }
}

/// Whether `at` is on the line through `a` going `u`, as far as arithmetic can tell.
fn on_line(at: DVec2, a: DVec2, u: DVec2) -> bool {
    let extent = at.abs().max_element().max(a.abs().max_element());
    u.perp_dot(at - a).abs() <= drift_core::tolerance::same(extent)
}

/// A move kept to one direction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Lock {
    pub(super) axis: Axis,
    /// The pair `axis` is one of, as it was when the key was pressed.
    pub(super) axes: [DVec2; 2],
    /// `axes` are those of a line rested on (the second press).
    pub(super) by_line: bool,
}

impl Lock {
    /// Kept to the way `u` (a unit vector).
    pub(super) fn to(u: DVec2) -> Self {
        let [x, y] = GLOBAL;
        let (axis, axes) = if u.perp_dot(x) == 0.0 {
            (Axis::X, GLOBAL)
        } else if u.perp_dot(y) == 0.0 {
            (Axis::Y, GLOBAL)
        } else {
            (Axis::X, [u, u.perp()])
        };
        Self {
            axis,
            axes,
            by_line: axes != GLOBAL,
        }
    }

    pub(super) fn dir(&self) -> DVec2 {
        self.axes[self.slot()]
    }

    /// 0 for X, 1 for Y.
    pub(super) fn slot(&self) -> usize {
        usize::from(self.axis == Axis::Y)
    }

    /// Along or square to a line, not global.
    pub(super) fn is_local(&self) -> bool {
        self.axes != GLOBAL
    }

    /// The lock after the key for `axis`: first `base` (the coordinate base's axes, or the
    /// global ones), then `line` (those of the line rested on, if it goes another way), then
    /// none (#774).
    pub(super) fn next(
        now: Option<Self>,
        axis: Axis,
        base: [DVec2; 2],
        line: Option<[DVec2; 2]>,
    ) -> Option<Self> {
        match now.filter(|l| l.axis == axis) {
            None => Some(Self {
                axis,
                axes: base,
                by_line: false,
            }),
            Some(l) => l.along_line(line),
        }
    }

    /// What the same key goes to next, if that is the direction of `line`.
    pub(super) fn along_line(&self, line: Option<[DVec2; 2]>) -> Option<Self> {
        // (As good as the same way: nothing to press it for.)
        const SAME: f64 = 1e-9;
        let there = Self {
            axes: line?,
            by_line: true,
            ..*self
        };
        (!self.by_line && there.dir().distance(self.dir()) > SAME).then_some(there)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn axes(a: [f64; 2], b: [f64; 2]) -> Option<[DVec2; 2]> {
        along_line(&LineSource {
            a: a.into(),
            b: b.into(),
            entity: None,
        })
    }

    #[test]
    fn positive_goes_right_or_up_whichever_way_the_line_was_drawn() {
        let there = axes([0.0, 0.0], [40.0, 30.0]).unwrap();
        assert!(there[0].distance(DVec2::new(0.8, 0.6)) < 1e-12);
        assert!(there[1].distance(DVec2::new(-0.6, 0.8)) < 1e-12);
        assert_eq!(axes([40.0, 30.0], [0.0, 0.0]), Some(there));
        // Steep: along it is up, square to it right.
        let steep = axes([0.0, 0.0], [-30.0, 40.0]).unwrap();
        assert!(steep[0].distance(DVec2::new(-0.6, 0.8)) < 1e-12);
        assert!(steep[1].distance(DVec2::new(0.8, 0.6)) < 1e-12);
        assert_eq!(axes([5.0, 9.0], [5.0, 1.0]), Some([DVec2::Y, DVec2::X]));
        assert_eq!(axes([9.0, 2.0], [0.0, 2.0]), Some(GLOBAL));
        assert_eq!(axes([1.0, 2.0], [1.0, 2.0]), None);
    }

    #[test]
    fn a_key_goes_to_the_base_then_the_line_then_off() {
        let line = axes([0.0, 0.0], [40.0, 30.0]);
        let turned = axes([0.0, 0.0], [30.0, 40.0]).unwrap();
        for base in [GLOBAL, turned] {
            let first = Lock::next(None, Axis::X, base, line);
            assert_eq!(first.map(|l| l.axes), Some(base));
            let second = Lock::next(first, Axis::X, base, line);
            assert_eq!(second.map(|l| Some(l.axes)), Some(line));
            assert_eq!(Lock::next(second, Axis::X, base, line), None);
            // Another line rested on since: off all the same.
            let other = axes([0.0, 0.0], [10.0, 50.0]);
            assert_eq!(Lock::next(second, Axis::X, base, other), None);
            // The other key starts afresh.
            let y = Lock::next(second, Axis::Y, base, line);
            assert_eq!(y.map(|l| l.dir()), Some(base[1]));
            // With no line rested on, or one that goes the same way, on and off.
            for line in [None, Some(base)] {
                assert_eq!(Lock::next(first, Axis::X, base, line), None);
            }
        }
        // Nor does rounding make a parallel line another way.
        let first = Lock::next(None, Axis::X, turned, None);
        let parallel = axes([0.1, 0.7], [0.1 + 0.3, 0.7 + 0.4]);
        assert_eq!(Lock::next(first, Axis::X, turned, parallel), None);
    }
}
