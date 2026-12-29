//! What a section hatches inside the holes of what it cuts. A hatch covers a drawing's area up to
//! whatever is wholly inside that, which it leaves to be hatched on its own. So where a hole of
//! one solid is wholly inside another (a peg a hair thicker than its hole, a sleeve cast into a
//! slab), nothing would be hatched in it, though the other solid is there: that takes a piece
//! of its own. But only where no third solid fills the hole, as a pipe does its sleeve's.

use drift_core::{Bounds, DVec2, Shape};

use super::project::{Piece, inside};

/// A loop as straight pieces, near enough to tell where it is.
struct Around {
    sides: Vec<(DVec2, DVec2)>,
    bounds: Bounds,
}

impl Around {
    fn new(shapes: &[Shape], tol: f64) -> Self {
        let sides = shapes.iter().flat_map(|s| {
            let points = s.flatten(tol);
            let sides: Vec<_> = points.windows(2).map(|w| (w[0], w[1])).collect();
            sides
        });
        Self {
            sides: sides.collect(),
            bounds: shapes.iter().map(Shape::bounds).collect(),
        }
    }

    fn has(&self, p: DVec2) -> bool {
        self.bounds.contains(&Bounds::from_point(p)) && inside(p, self.sides.iter().copied())
    }

    /// Whether all of it is inside `o` or within `tol` of its sides.
    fn within(&self, o: &Around, tol: f64) -> bool {
        let near = |p: DVec2| o.sides.iter().any(|side| apart(p, *side) <= tol);
        let mut points = self.sides.iter().flat_map(|(a, b)| [*a, (*a + *b) * 0.5]);
        points.all(|p| o.has(p) || near(p))
    }

    /// Whether they cross, or come within `tol` of each other.
    fn meets(&self, o: &Around, tol: f64) -> bool {
        let near = Bounds {
            min: self.bounds.min - tol,
            max: self.bounds.max + tol,
        };
        let there = |side: &&(DVec2, DVec2)| {
            let (a, b) = **side;
            near.intersects(&Bounds {
                min: a.min(b),
                max: a.max(b),
            })
        };
        o.sides.iter().filter(there).any(|(p, q)| {
            self.sides.iter().any(|(a, b)| {
                let side = |p: DVec2, q: DVec2, x: DVec2| (q - p).perp_dot(x - p) > 0.0;
                (side(*p, *q, *a) != side(*p, *q, *b) && side(*a, *b, *p) != side(*a, *b, *q))
                    || apart(*p, (*a, *b)).min(apart(*q, (*a, *b))) <= tol
                    || apart(*a, (*p, *q)).min(apart(*b, (*p, *q))) <= tol
            })
        })
    }

    /// Whether it is wholly inside `o`, clear of it.
    fn in_clear(&self, o: &Around, tol: f64) -> bool {
        self.sides.first().is_some_and(|(p, _)| o.has(*p)) && !self.meets(o, tol)
    }
}

/// How far a point is from a straight side.
fn apart(p: DVec2, (a, b): (DVec2, DVec2)) -> f64 {
    let along = (p - a).dot(b - a) / a.distance_squared(b).max(f64::MIN_POSITIVE);
    p.distance(a.lerp(b, along.clamp(0.0, 1.0)))
}

/// The pieces to hatch besides those a section cuts, each with which of those it is more of.
/// `solid` is the solid each of `cut` is of.
pub(super) fn covered(cut: &[Piece], solid: &[u32], size: f64) -> Vec<(usize, Piece)> {
    // (None has a hole, or there is only one solid.)
    if cut.iter().all(|piece| piece.len() < 2) || solid.windows(2).all(|w| w[0] == w[1]) {
        return Vec::new();
    }
    let tol = size * 1e-5;
    let around = |piece: &Piece| piece.iter().map(|l| Around::new(l, tol)).collect();
    let loops: Vec<Vec<Around>> = cut.iter().map(around).collect();
    let mut out: Vec<(usize, Piece)> = Vec::new();
    // (And their loops, so that what two solids have the same hole of is hatched once.)
    let mut taken: Vec<Vec<Around>> = Vec::new();
    for (i, own) in loops.iter().enumerate() {
        for (k, hole) in own.iter().enumerate().skip(1) {
            // Of those it is wholly inside, the inmost.
            let mut inmost: Option<(usize, Piece)> = None;
            let mut filled = false;
            for (j, other) in loops.iter().chain(&taken).enumerate() {
                if !other[0].bounds.intersects(&hole.bounds) {
                    continue;
                }
                let outer = &other[0];
                if !hole.in_clear(outer, tol * 3.0) {
                    // One that fits it, or fills some of it from side to side, isn't left out by
                    // a hatch here: the two would be one over the other.
                    let fits = hole.within(outer, tol * 3.0) || outer.within(hole, tol * 3.0);
                    filled |= j != i && fits && outer.meets(hole, tol * 3.0);
                    continue;
                }
                let further = |(j, _): &(usize, Piece)| !outer.in_clear(&loops[*j][0], tol);
                if solid.get(j).is_none_or(|of| *of == solid[i])
                    || inmost.as_ref().is_some_and(further)
                {
                    continue;
                }
                // The other's own holes there are holes in it still. (Where one crosses this
                // it is left.)
                let rest = other[1..].iter().zip(&cut[j][1..]);
                let (mut piece, mut clear) = (vec![cut[i][k].clone()], true);
                for (hole_there, shapes) in rest {
                    if hole_there.in_clear(hole, tol * 3.0) {
                        piece.push(shapes.clone());
                    } else if hole_there.meets(hole, tol * 3.0) || hole.in_clear(hole_there, 0.0) {
                        clear = false;
                    }
                }
                if clear {
                    inmost = Some((j, piece));
                }
            }
            if let Some((j, piece)) = inmost
                && !filled
            {
                taken.push(around(&piece));
                out.push((j, piece));
            }
        }
    }
    out
}
