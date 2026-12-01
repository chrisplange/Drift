//! Door and window families hosted in walls: the symbol drawn in an opening, at the wall's
//! thickness (`docs/walls-design.md` §6). Each family's generator is the library's (doors.rs,
//! windows.rs) without its jambs, which the wall's cut draws.
//!
//! A symbol is drawn in the opening's frame (the library's convention): the base point on the
//! face it swings to (the room side) at the hinge jamb, the opening along +X, the wall above
//! (0 to its thickness). The opening is the cut in the wall; a door's leaf is drawn between
//! its frames, centred in it.

use drift_core::{Appearance, DVec2, Shape};

use super::{INCH, Sketch, doors, windows};

/// What a family is, for the tool bar's lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FamilyKind {
    Door,
    Window,
    /// An opening with no leaf (a cased opening).
    Opening,
}

/// A family of hosted symbols.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Family {
    /// Its id, stored in drawings: `door.single`.
    pub id: &'static str,
    /// Named as the library names its blocks: `Door – Single Swing`.
    pub name: &'static str,
    pub kind: FamilyKind,
}

/// Every hosted family, in the order the tool bar lists them.
pub const FAMILIES: &[Family] = &[
    Family {
        id: "door.single",
        name: "Door – Single Swing",
        kind: FamilyKind::Door,
    },
    Family {
        id: "door.double",
        name: "Door – Double Swing",
        kind: FamilyKind::Door,
    },
    Family {
        id: "door.french",
        name: "Door – French",
        kind: FamilyKind::Door,
    },
    Family {
        id: "door.pocket",
        name: "Door – Pocket",
        kind: FamilyKind::Door,
    },
    Family {
        id: "door.bypass",
        name: "Door – Bypass Closet",
        kind: FamilyKind::Door,
    },
    Family {
        id: "door.bifold",
        name: "Door – Bifold",
        kind: FamilyKind::Door,
    },
    Family {
        id: "door.exterior",
        name: "Door – Exterior",
        kind: FamilyKind::Door,
    },
    Family {
        id: "opening.cased",
        name: "Cased Opening",
        kind: FamilyKind::Opening,
    },
    Family {
        id: "window.double-hung",
        name: "Window – Double Hung",
        kind: FamilyKind::Window,
    },
    Family {
        id: "window.single-hung",
        name: "Window – Single Hung",
        kind: FamilyKind::Window,
    },
    Family {
        id: "window.casement",
        name: "Window – Casement",
        kind: FamilyKind::Window,
    },
    Family {
        id: "window.casement-pair",
        name: "Window – Casement Pair",
        kind: FamilyKind::Window,
    },
    Family {
        id: "window.slider",
        name: "Window – Slider",
        kind: FamilyKind::Window,
    },
    Family {
        id: "window.fixed",
        name: "Window – Fixed",
        kind: FamilyKind::Window,
    },
];

/// The family of an id.
pub fn family(id: &str) -> Option<&'static Family> {
    FAMILIES.iter().find(|f| f.id == id)
}

/// The symbol of family `id` in an opening `width` wide whose leaf (a door's, or a window's
/// nominal width) is `leaf`, in a wall `wall` thick (all in mm): lines and arcs in the
/// opening's frame, with their look. Empty for a family this build doesn't know (the opening
/// is drawn as a plain cut).
pub fn symbol(id: &str, width: f64, leaf: f64, wall: f64) -> Vec<(Shape, Appearance)> {
    // (The library draws in inches.)
    let (w, l, t) = (width / INCH, leaf.clamp(0.0, width) / INCH, wall / INCH);
    items(draw(id, w, l, t, true))
}

/// [`symbol`], and a door's jambs after it: a frame at each side of the cut, `jamb` (its face
/// width along the wall, its depth across it, in mm) centred on the wall. The wall's own cut
/// draws each frame's outer side where the wall is; the frame draws the rest. Only doors have
/// jambs; a jamb of no width draws nothing.
///
/// `cuts` is the way the wall's cut runs at each side (at x = 0, then at the opening's
/// width), a unit vector in the opening's frame from the face at y = 0 to the other face:
/// straight across (0, 1) in a straight wall, but radial in a curved one, where the frame's
/// x axis is the chord. Each frame is drawn square to its cut, its outer side along it, so it
/// meets the wall's cut at both faces.
pub fn symbol_with_jambs(
    id: &str,
    width: f64,
    leaf: f64,
    wall: f64,
    jamb: (f64, f64),
    cuts: [DVec2; 2],
) -> Vec<(Shape, Appearance)> {
    let door = family(id).is_some_and(|f| f.kind == FamilyKind::Door);
    let (jw, jd) = (jamb.0.clamp(0.0, width / 2.0) / INCH, jamb.1 / INCH);
    if !door || jw <= 1e-6 || jd <= 1e-6 {
        return symbol(id, width, leaf, wall);
    }
    let (w, l, t) = (width / INCH, leaf.clamp(0.0, width) / INCH, wall / INCH);
    let (y0, y1) = ((t - jd) / 2.0, (t + jd) / 2.0);
    let square = |d: DVec2| d.x.abs() < 1e-9 && d.y > 0.0;
    let straight = square(cuts[0]) && square(cuts[1]);
    // Bypass leaves' outer ends lie along the frames when they fill the space beside the
    // leaves: the frames draw them, so no curve is drawn twice (#354).
    let f = (w - l) / 2.0;
    let mid = t / 2.0;
    let frames_ends = straight
        && (jw - f).abs() < 1e-6
        && y0 <= mid - doors::INTERIOR_LEAF + 1e-6
        && y1 >= mid + doors::INTERIOR_LEAF - 1e-6;
    let mut s = draw(id, w, l, t, !frames_ends);
    // An exterior door's threshold runs along the outside face: a frame as deep as the wall
    // leaves its side there to it (in a straight wall, where the two lie along each other).
    let threshold = id == "door.exterior" && (y1 - t).abs() < 1e-6;
    s.pen(super::Pen::Normal);
    for ((x0, dir), cut) in [(0.0, 1.0), (w, -1.0)].into_iter().zip(cuts) {
        // A point `a` into the opening from the cut and `y` along it.
        let d = cut.try_normalize().unwrap_or(DVec2::Y);
        let e = DVec2::new(d.y, -d.x) * dir;
        let at = |a: f64, y: f64| {
            let p = DVec2::new(x0, 0.0) + e * a + d * y;
            (p.x, p.y)
        };
        uncovered(&mut s, at(jw, y0), at(jw, y1));
        uncovered(&mut s, at(0.0, y0), at(jw, y0));
        if !(threshold && square(d)) {
            uncovered(&mut s, at(0.0, y1), at(jw, y1));
        }
        // Past the wall's faces, its outer side (the wall's cut draws it within them).
        if y0 < -1e-6 {
            uncovered(&mut s, at(0.0, y0), at(0.0, 0.0));
        }
        if y1 > t + 1e-6 {
            uncovered(&mut s, at(0.0, t), at(0.0, y1));
        }
    }
    items(s)
}

/// A line from `a` to `b` (inches), less the parts lines already drawn lie along: a frame
/// deeper than the wall meets an open leaf along its inner side, which the leaf draws, so no
/// curve is drawn twice (#354).
fn uncovered(s: &mut Sketch, a: (f64, f64), b: (f64, f64)) {
    const TOL: f64 = 1e-6;
    let (pa, pb) = (DVec2::new(a.0, a.1) * INCH, DVec2::new(b.0, b.1) * INCH);
    let len = pa.distance(pb);
    if len <= TOL {
        return;
    }
    let d = (pb - pa) / len;
    let mut covered: Vec<(f64, f64)> = s
        .items
        .iter()
        .filter_map(|i| match i.shape {
            Shape::Line { a: r, b: q }
                if d.perp_dot(r - pa).abs() <= TOL && d.perp_dot(q - pa).abs() <= TOL =>
            {
                let (u, v) = (d.dot(r - pa), d.dot(q - pa));
                Some((u.min(v), u.max(v)))
            }
            _ => None,
        })
        .collect();
    covered.sort_by(|x, y| x.0.total_cmp(&y.0));
    let mut pieces = Vec::new();
    let mut at = 0.0_f64;
    for (lo, hi) in covered {
        let end = lo.min(len);
        if end - at > TOL {
            pieces.push((at, end));
        }
        at = at.max(hi);
    }
    if len - at > TOL {
        pieces.push((at, len));
    }
    for (u, v) in pieces {
        s.push(Shape::Line {
            a: pa + d * u,
            b: pa + d * v,
        });
    }
}

fn items(s: Sketch) -> Vec<(Shape, Appearance)> {
    s.items
        .into_iter()
        .map(|i| (i.shape, i.appearance))
        .collect()
}

/// A family's symbol in inches; `ends`: a bypass door draws its leaves' outer ends.
fn draw(id: &str, w: f64, l: f64, t: f64, ends: bool) -> Sketch {
    // A door's leaf sits centred between its frames.
    let f = (w - l) / 2.0;
    let mut s = Sketch::new();
    match id {
        "door.single" => doors::leaf(&mut s, f, l, doors::INTERIOR_LEAF, 90.0, true),
        "door.double" | "door.french" => {
            doors::leaf(&mut s, f, l / 2.0, doors::INTERIOR_LEAF, 90.0, true);
            doors::leaf(&mut s, w - f, l / 2.0, doors::INTERIOR_LEAF, 90.0, false);
        }
        "door.pocket" => {
            s.place(&pocket(l, t), (f, 0.0), 0.0);
        }
        "door.bypass" => {
            let mut b = Sketch::new();
            doors::bypass(&mut b, l, t, ends);
            s.place(&b, (f, 0.0), 0.0);
        }
        "door.bifold" => {
            let mut b = Sketch::new();
            doors::bifold(&mut b, l);
            s.place(&b, (f, 0.0), 0.0);
        }
        "door.exterior" => {
            doors::leaf(&mut s, f, l, doors::EXTERIOR_LEAF, 90.0, true);
            // The threshold, on the outside face.
            s.pen(super::Pen::Normal);
            s.line((0.0, t), (w, t));
        }
        "opening.cased" => doors::head(&mut s, 0.0, w, t),
        "window.double-hung" | "window.single-hung" => {
            windows::body(&mut s, w, t);
            windows::hung_sashes(&mut s, w, t);
        }
        "window.casement" | "window.casement-pair" => {
            windows::body(&mut s, w, t);
            let sashes = if id == "window.casement-pair" { 2 } else { 1 };
            windows::casement_sashes(&mut s, w, t, sashes);
        }
        "window.slider" => {
            windows::body(&mut s, w, t);
            windows::slider_sashes(&mut s, w, t);
        }
        "window.fixed" => {
            windows::body(&mut s, w, t);
            windows::fixed_glass(&mut s, w, t);
        }
        _ => {}
    }
    s
}

fn pocket(l: f64, t: f64) -> Sketch {
    let mut s = Sketch::new();
    doors::pocket(&mut s, l, t);
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_family_draws_inside_its_opening_and_wall() {
        let (w, l, t) = (36.0 * INCH, 34.0 * INCH, 4.5 * INCH);
        for f in FAMILIES {
            let items = symbol(f.id, w, l, t);
            assert!(!items.is_empty(), "{}", f.id);
            for (shape, _) in &items {
                assert!(
                    matches!(shape, Shape::Line { .. } | Shape::Arc { .. }),
                    "{}: {shape:?}",
                    f.id
                );
                let b = shape.bounds();
                // Along the wall: within the opening (a pocket's leaf slides into the wall
                // beside it, a sill reaches past the jambs).
                assert!(
                    b.min.x >= -w - 2.0 * INCH && b.max.x <= w + 2.0 * INCH,
                    "{}",
                    f.id
                );
                // Across: a swing reaches into the room by its leaf, a sill or a casement's
                // sash out past the wall.
                assert!(b.min.y >= -l - 1e-6 && b.max.y <= t + w, "{}", f.id);
            }
        }
        assert!(symbol("door.unknown", w, l, t).is_empty());
    }

    /// Whether two lines lie along each other for more than a hair (a curve drawn twice).
    fn overlap(a: &Shape, b: &Shape) -> bool {
        let (Shape::Line { a: p, b: q }, Shape::Line { a: r, b: t }) = (a, b) else {
            return false;
        };
        let d = (*q - *p).normalize();
        let off = |x: drift_core::DVec2| d.perp_dot(x - *p).abs();
        if off(*r) > 1e-6 || off(*t) > 1e-6 {
            return false;
        }
        let along = |x: drift_core::DVec2| d.dot(x - *p);
        let (lo, hi) = (along(*r).min(along(*t)), along(*r).max(along(*t)));
        hi.min(p.distance(*q)) - lo.max(0.0) > 1e-6
    }

    #[test]
    fn every_door_draws_its_jambs_and_nothing_twice() {
        let (w, l, t) = (38.0 * INCH, 36.0 * INCH, 4.5 * INCH);
        let f = (w - l) / 2.0;
        for fam in FAMILIES {
            for depth in [t, t + 2.0 * INCH, t - INCH] {
                let items = symbol_with_jambs(fam.id, w, l, t, (f, depth), [DVec2::Y; 2]);
                let plain = symbol(fam.id, w, l, t);
                if fam.kind != FamilyKind::Door {
                    assert_eq!(items, plain, "{}", fam.id);
                    continue;
                }
                // A frame's inner side across the wall at each side, as deep as it is set:
                // drawn whole, the frame's own line or a leaf along it (nothing is drawn
                // twice, below, so the lengths along it add up to its depth).
                let (y0, y1) = ((t - depth) / 2.0, (t + depth) / 2.0);
                for x in [f, w - f] {
                    let along: f64 = items
                        .iter()
                        .filter_map(|(s, _)| match s {
                            Shape::Line { a, b }
                                if (a.x - x).abs() < 1e-6 && (b.x - x).abs() < 1e-6 =>
                            {
                                let (lo, hi) = (a.y.min(b.y).max(y0), a.y.max(b.y).min(y1));
                                Some((hi - lo).max(0.0))
                            }
                            _ => None,
                        })
                        .sum();
                    assert!((along - depth).abs() < 1e-6, "{} at {x}, {depth}", fam.id);
                }
                for (i, (a, _)) in items.iter().enumerate() {
                    for (b, _) in &items[i + 1..] {
                        assert!(!overlap(a, b), "{} ({depth}): {a:?} and {b:?}", fam.id);
                    }
                }
            }
            // No width: no jambs.
            assert_eq!(
                symbol_with_jambs(fam.id, w, l, t, (0.0, t), [DVec2::Y; 2]),
                symbol(fam.id, w, l, t)
            );
        }
    }

    #[test]
    fn a_swing_door_is_hinged_at_its_frame() {
        let (w, l) = (38.0 * INCH, 36.0 * INCH);
        let items = symbol("door.single", w, l, 4.5 * INCH);
        let swing = items
            .iter()
            .find_map(|(s, _)| match s {
                Shape::Arc { center, radius, .. } => Some((*center, *radius)),
                _ => None,
            })
            .expect("a swing");
        assert!((swing.0.x - INCH).abs() < 1e-9 && swing.0.y.abs() < 1e-9);
        assert!((swing.1 - l).abs() < 1e-9);
    }
}
