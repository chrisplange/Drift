//! The directions X and Y go in during a move: the global ones, or a line's. A line rested on while
//! moving (a smart guides source) lends the move its direction: X runs along it and Y square to
//! it, until the move ends.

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

/// What moves follow, one after another (Set as coordinate base): a line, or a block copy's
/// own turn.
/// It is looked up each time, so it follows edits, and counts for nothing while it is deleted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoordinateBase {
    Line(EntityId),
    Copy(drift_core::InstanceId),
}

impl CoordinateBase {
    /// The one picked thing with a direction: a straight line (or its middle), a wall of one
    /// straight piece, or a block copy.
    pub fn picked(ed: &Editor) -> Option<Self> {
        let (curves, middles) = (&ed.selection, &ed.selected_midpoints);
        let copies = &ed.selected_instances;
        let one = match (curves.len(), middles.len(), copies.len()) {
            (1, 0, 0) => Self::of_curve(ed, *curves.first()?)?,
            (0, 1, 0) => Self::of_curve(ed, *middles.first()?)?,
            (0, 0, 1) => Self::Copy(*copies.first()?),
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
        let entity = None;
        Some(LineSource { a, b, entity })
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

/// A move kept to one direction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Lock {
    pub(super) axis: Axis,
    /// The pair `axis` is one of, as it was when the key was pressed.
    pub(super) axes: [DVec2; 2],
    /// The line's direction was passed on the way here: the same key lets go next.
    passed: bool,
}

impl Lock {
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

    /// The lock after the key for `axis`, with `line` the axes of the line rested on: that
    /// line's direction, then the global one, then none.
    pub(super) fn next(now: Option<Self>, axis: Axis, line: Option<[DVec2; 2]>) -> Option<Self> {
        let local = line.map(|axes| Self {
            axis,
            axes,
            passed: false,
        });
        let global = |passed| Self {
            axis,
            axes: GLOBAL,
            passed,
        };
        let Some(l) = now.filter(|l| l.axis == axis) else {
            return Some(local.unwrap_or(global(false)));
        };
        // (Another line rested on since: that one's.)
        let other = local.filter(|new| !l.passed && new.axes != l.axes);
        other.or(l.is_local().then(|| global(true)))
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
    fn a_key_goes_to_the_line_then_global_then_off() {
        let line = axes([0.0, 0.0], [40.0, 30.0]);
        let first = Lock::next(None, Axis::X, line);
        assert_eq!(first.map(|l| Some(l.axes)), Some(line));
        let second = Lock::next(first, Axis::X, line);
        assert_eq!(second.map(|l| l.dir()), Some(DVec2::X));
        assert_eq!(Lock::next(second, Axis::X, line), None);
        // A level line is global already: on and off.
        let level = Lock::next(None, Axis::X, Some(GLOBAL));
        assert_eq!(level.map(|l| l.dir()), Some(DVec2::X));
        assert_eq!(Lock::next(level, Axis::X, Some(GLOBAL)), None);
        // The other key starts afresh.
        assert_eq!(
            Lock::next(second, Axis::Y, line).map(|l| l.dir()),
            line.map(|l| l[1])
        );
        // With no line rested on, on and off as ever.
        let global = Lock::next(None, Axis::Y, None);
        assert_eq!(global.map(|l| l.dir()), Some(DVec2::Y));
        assert_eq!(Lock::next(global, Axis::Y, None), None);
        // A line rested on after the global lock: the same key takes it.
        assert_eq!(
            Lock::next(global, Axis::Y, line).map(|l| l.dir()),
            line.map(|l| l[1])
        );
    }
}
