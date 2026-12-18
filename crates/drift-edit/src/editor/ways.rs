//! Which way round each relation sits (a side, a sign, a turn between two lines): what a
//! typed size's slide is checked by, and what the corpus sweep judges every frame by.

use drift_core::{Constraint, Document, EntityId, EntityKind};

/// Which way round a relation sits: a side or a sign, or for a pair of lines the turn from
/// one to the other.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Way {
    Side(f64),
    Turn(f64),
}

impl Way {
    pub(crate) fn flipped(self, now: Way) -> bool {
        use std::f64::consts::{FRAC_PI_2, PI, TAU};
        match (self, now) {
            (Way::Side(a), Way::Side(b)) => a != b,
            (Way::Turn(a), Way::Turn(b)) => ((b - a + PI).rem_euclid(TAU) - PI).abs() > FRAC_PI_2,
            _ => false,
        }
    }
}

/// The way round `c` sits in `doc`, where it has one and it is decided.
pub(crate) fn way_round(doc: &Document, c: &Constraint) -> Option<Way> {
    let ends = |line: EntityId| match doc.get(line)?.kind {
        EntityKind::Line { a, b } => Some((doc.point(a).ok()?, doc.point(b).ok()?)),
        _ => None,
    };
    let dir = |line: EntityId| ends(line).map(|(a, b)| b - a);
    // (A distance may be to a line's midpoint.)
    let at = |id: EntityId| match ends(id) {
        Some((a, b)) => Some((a + b) / 2.0),
        None => doc.point(id).ok(),
    };
    let round = |id: EntityId| match doc.get(id)?.kind {
        EntityKind::Circle { center, radius } => Some((doc.point(center).ok()?, radius)),
        EntityKind::Arc { center, start, .. } => {
            let c = doc.point(center).ok()?;
            Some((c, c.distance(doc.point(start).ok()?)))
        }
        _ => None,
    };
    let side = |v: f64| (v != 0.0 && v.is_finite()).then(|| Way::Side(v.signum()));
    let turn = |a: EntityId, b: EntityId| {
        let (u, v) = (dir(a)?, dir(b)?);
        (u.length() > 0.0 && v.length() > 0.0).then(|| Way::Turn(u.perp_dot(v).atan2(u.dot(v))))
    };
    match *c {
        Constraint::Tangent { a, b } => match (ends(a), ends(b), round(a), round(b)) {
            (Some((p, q)), _, _, Some((c, _))) | (_, Some((p, q)), Some((c, _)), _) => {
                side((q - p).perp_dot(c - p))
            }
            (_, _, Some((c1, r1)), Some((c2, r2))) => {
                let d = c1.distance(c2);
                side((d - (r1 - r2).abs()).abs() - (d - (r1 + r2)).abs())
            }
            _ => None,
        },
        Constraint::HorizontalDistance { a, b, value } if value != 0.0 => side(at(b)?.x - at(a)?.x),
        Constraint::VerticalDistance { a, b, value } if value != 0.0 => side(at(b)?.y - at(a)?.y),
        Constraint::PointLineDistance { point, line, value } if value != 0.0 => {
            let (a, b) = ends(line)?;
            side((b - a).perp_dot(at(point)? - a))
        }
        Constraint::Parallel { a, b }
        | Constraint::Perpendicular { a, b }
        | Constraint::Angle { a, b, .. } => turn(a, b),
        _ => None,
    }
}
