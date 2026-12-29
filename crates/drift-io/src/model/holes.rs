//! What a section hatches inside the holes of what it cuts. A hatch covers a drawing's area up to
//! whatever is wholly inside that, which it leaves to be hatched on its own. So where a hole of
//! one solid is wholly inside another (a peg a hair thicker than its hole, a sleeve cast into a
//! slab), nothing would be hatched in it, though the other solid is there: that takes a piece
//! of its own.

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
                let to = |p: DVec2, (a, b): (DVec2, DVec2)| {
                    let along = (p - a).dot(b - a) / a.distance_squared(b).max(f64::MIN_POSITIVE);
                    p.distance(a.lerp(b, along.clamp(0.0, 1.0)))
                };
                (side(*p, *q, *a) != side(*p, *q, *b) && side(*a, *b, *p) != side(*a, *b, *q))
                    || to(*p, (*a, *b)).min(to(*q, (*a, *b))) <= tol
                    || to(*a, (*p, *q)).min(to(*b, (*p, *q))) <= tol
            })
        })
    }

    /// Whether it is wholly inside `o`, clear of it.
    fn in_clear(&self, o: &Around, tol: f64) -> bool {
        self.sides.first().is_some_and(|(p, _)| o.has(*p)) && !self.meets(o, tol)
    }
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
    let mut out = Vec::new();
    for (i, own) in loops.iter().enumerate() {
        for (k, hole) in own.iter().enumerate().skip(1) {
            for (j, other) in loops.iter().enumerate() {
                if solid[i] == solid[j]
                    || !other[0].bounds.contains(&hole.bounds)
                    || !hole.in_clear(&other[0], tol * 3.0)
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
                    out.push((j, piece));
                }
            }
        }
    }
    out
}
