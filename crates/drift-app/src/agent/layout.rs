//! What is wrong with where library pieces stand: one on another, through a wall, or in the
//! way of a door. For assistants, which can't see that they have done it.

use drift_core::{DVec2, Document, InstanceId, OpeningId, Shape, Symbol, WallId};
use drift_edit::editor::Editor;
use drift_edit::library::cabinets::body;
use drift_geom::walls::{Seg, regen::centreline};

use super::library::{Role, role};

/// How far into something a piece must be to count (mm): pieces are put side by side, and
/// sizes are rounded.
const SLACK: f64 = 10.0;
/// The clear floor wanted in front of a door or an opening (mm).
const CLEAR: f64 = 500.0;

/// What a piece clashes with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum With {
    Piece(InstanceId),
    Wall(WallId),
    /// A door's swing.
    Swing(OpeningId),
    /// The way through a door or an opening.
    Way(OpeningId),
}

impl With {
    /// "overlaps …", with names for what it is.
    pub fn text(
        self,
        copy: impl Fn(InstanceId) -> String,
        opening: impl Fn(OpeningId) -> String,
    ) -> String {
        match self {
            With::Piece(i) => format!("overlaps {}", copy(i)),
            With::Wall(_) => "goes into a wall".to_owned(),
            With::Swing(o) => format!("is in the swing of {}", opening(o)),
            With::Way(o) => format!("stands in the way of {}", opening(o)),
        }
    }
}

/// The corners of a copy's extent as it is placed, a cabinet's without its open doors (none
/// for a copy of nothing).
pub(super) fn footprint(doc: &Document, id: InstanceId) -> Option<[DVec2; 4]> {
    let i = doc.instance(id)?;
    let b = body(doc.block(i.block)?, i.set);
    if b.is_empty() {
        return None;
    }
    let p = i.placement();
    Some(
        [
            b.min,
            DVec2::new(b.max.x, b.min.y),
            b.max,
            DVec2::new(b.min.x, b.max.y),
        ]
        .map(|c| p.apply(c)),
    )
}

/// Whether two convex shapes overlap by more than [`SLACK`] every way.
fn overlap(a: &[DVec2], b: &[DVec2]) -> bool {
    let axes = |p: &[DVec2]| -> Vec<DVec2> {
        (0..p.len())
            .filter_map(|i| (p[(i + 1) % p.len()] - p[i]).perp().try_normalize())
            .collect()
    };
    let span = |p: &[DVec2], n: DVec2| {
        p.iter().fold((f64::MAX, f64::MIN), |(lo, hi), q| {
            (lo.min(q.dot(n)), hi.max(q.dot(n)))
        })
    };
    axes(a).into_iter().chain(axes(b)).all(|n| {
        let ((a0, a1), (b0, b1)) = (span(a, n), span(b, n));
        a1.min(b1) - a0.max(b0) > SLACK
    })
}

/// A stretch of a straight wall from `u0` to `u1` along it, from `lo` to `hi` to its left.
fn strip(a: DVec2, d: DVec2, (u0, u1): (f64, f64), (lo, hi): (f64, f64)) -> [DVec2; 4] {
    let at = |u: f64, v: f64| a + d * u + d.perp() * v;
    [at(u0, lo), at(u1, lo), at(u1, hi), at(u0, hi)]
}

/// Whether one of these may stand where the other does.
fn together(a: Role, b: Role) -> bool {
    use Role::{Above, Seat, Top};
    a == Above || b == Above || matches!((a, b), (Seat, Top) | (Top, Seat))
}

/// A straight stretch of a wall.
pub(super) struct Stretch {
    pub wall: WallId,
    /// Its centreline.
    pub axis: [DVec2; 2],
    pub body: [DVec2; 4],
}

/// The walls' bodies, and the floor doors need: their swings, and the way through them.
#[derive(Default)]
pub(super) struct Floor {
    pub walls: Vec<Stretch>,
    pub doors: Vec<(With, Vec<DVec2>)>,
}

pub(super) fn floor(ed: &Editor) -> Floor {
    let doc = &ed.doc;
    let mut out = Floor::default();
    for (w, wall) in doc.walls() {
        let Ok((segs, ..)) = centreline(doc, wall) else {
            continue;
        };
        let (left, right) = wall.offsets();
        let straight = |s: &Seg| match *s {
            Seg::Line { a, b } => Some((a, (b - a).try_normalize()?, a.distance(b))),
            Seg::Arc { .. } => None,
        };
        for (a, d, len) in segs.iter().filter_map(straight) {
            out.walls.push(Stretch {
                wall: w,
                axis: [a, a + d * len],
                body: strip(a, d, (0.0, len), (right, left)),
            });
        }
        for (o, op) in doc.openings().filter(|(_, o)| o.wall == w) {
            if matches!(&op.symbol, Symbol::Library { family, .. } if family.starts_with("window."))
            {
                continue;
            }
            for c in op.made.curves.values() {
                if let Some(Shape::Arc {
                    center,
                    radius,
                    start,
                    sweep,
                }) = doc.shape(*c)
                {
                    let mut sector = vec![center];
                    sector.extend((0..=6).map(|k| {
                        center + DVec2::from_angle(start + sweep * f64::from(k) / 6.0) * radius
                    }));
                    out.doors.push((With::Swing(o), sector));
                }
            }
            if let Some((a, d, _)) = segs.get(usize::from(op.seg)).and_then(straight)
                && let Some(cut) = ed.opening_span(o)
            {
                for side in [(left, left + CLEAR), (right - CLEAR, right)] {
                    out.doors
                        .push((With::Way(o), strip(a, d, cut, side).to_vec()));
                }
            }
        }
    }
    out
}

/// What each of `copies` clashes with, of the library's pieces, the walls and the doors.
pub(super) fn clashes(ed: &Editor, copies: &[InstanceId]) -> Vec<(InstanceId, With)> {
    let doc = &ed.doc;
    let piece = |id: InstanceId| -> Option<(Role, [DVec2; 4])> {
        let block = doc.block(doc.instance(id)?.block)?;
        Some((role(&block.name)?, footprint(doc, id)?))
    };
    let all: Vec<_> = doc
        .instances()
        .filter_map(|(id, _)| Some((id, piece(id)?)))
        .collect();
    let floor = floor(ed);
    let doors = &floor.doors;
    let mut out = Vec::new();
    for &id in copies {
        let Some((role, at)) = piece(id) else {
            continue;
        };
        // (What hangs clear of the floor still can't be in a wall.)
        let mut with: Vec<With> = floor
            .walls
            .iter()
            .filter(|w| overlap(&at, &w.body))
            .map(|w| With::Wall(w.wall))
            .take(1)
            .collect();
        if role != Role::Above {
            // (Each pair once: by the later of two that are both asked about.)
            with.extend(
                all.iter()
                    .filter(|(other, _)| *other != id && !(copies.contains(other) && *other > id))
                    .filter(|(_, (r, p))| !together(role, *r) && overlap(&at, p))
                    .map(|(other, _)| With::Piece(*other)),
            );
            let swings: Vec<With> = doors
                .iter()
                .filter(|(_, floor)| overlap(&at, floor))
                .map(|(w, _)| *w)
                .collect();
            for w in &swings {
                // (In a door's swing is in its way: said once.)
                let said = matches!(w, With::Way(o) if swings.contains(&With::Swing(*o)));
                if !said && !with.contains(w) {
                    with.push(*w);
                }
            }
        }
        out.extend(with.into_iter().map(|w| (id, w)));
    }
    out
}
