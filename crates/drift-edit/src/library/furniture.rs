//! Furniture in plan. Pieces that stand against a wall (beds, sofas, chairs, desks,
//! dressers) are based at the middle of their back, on the wall, facing down into the
//! room; tables and stools at their centre.
//!
//! Each family is one parametric block ([`par`](super::par)): its sizes are types of it,
//! and a copy takes any width, depth or length. A copy's values move and size curves; they
//! don't add or remove any, so a family whose sizes differ in what is drawn (a sofa's
//! seats, a table's chairs, a bed's pillows and nightstands) is one block for each count.
//! A table's end chairs are ticked on a copy, which goes from one such block to another
//! ([`end_chairs`]).

use drift_core::Block;
use drift_core::blocks::AS_DRAWN;

use super::par::{self, Lin, Par, Value, pt, value};
use super::{Category, Entry, Pen, Sketch, inches, metric, metric_by};

/// Nightstands beside a bed: their width, depth and the gap to the bed.
const NIGHTSTAND: (f64, f64) = (22.0, 18.0);
const NIGHTSTAND_GAP: f64 = 2.0;
/// The headboard's depth.
const HEADBOARD: f64 = 2.0;
/// A dining chair: its width and depth. At a table its front is flush with the edge, or
/// tucked under it by the table's overhang.
const CHAIR: (f64, f64) = (20.0, 22.0);
/// A task chair: its width across the arms and its depth. At a desk its front is flush with
/// the desk's front edge, or tucked under it by the desk's overhang.
const TASK_CHAIR: (f64, f64) = (24.18, 21.505);

/// A bed size: its name, and the mattress's width and length.
type BedSize = (&'static str, f64, f64);
/// Beds of one pillow count: the pillows, the block's name, its US sizes, and its metric
/// sizes (width and length in millimetres).
type BedGroup<'a> = (usize, &'a str, &'a [BedSize], &'a [(f64, f64)]);

/// A bed Width × Length (the mattress), with its headboard, `pillows` pillows and
/// turned-down sheet, and nightstands either side if asked.
fn bed(pillows: usize, nightstands: bool) -> Par {
    let (width, length) = (value(0), value(1));
    let mut s = Par::new();
    let (x0, x1) = (-width / 2.0, width / 2.0);
    s.rect(x0, -HEADBOARD, x1, 0.0);
    // The mattress, open at the top: the headboard's side is its edge there (#354).
    s.polyline(&[
        pt(x0, -HEADBOARD),
        pt(x0, -length - HEADBOARD),
        pt(x1, -length - HEADBOARD),
        pt(x1, -HEADBOARD),
    ]);
    s.pen(Pen::Thin);
    let gap = 2.0;
    let pw = (width - 4.0 - gap * (pillows - 1) as f64) / pillows as f64;
    for k in 0..pillows {
        let px = x0 + 2.0 + (pw + gap) * k as f64;
        s.rounded(px, -HEADBOARD - 16.0, px + pw, -HEADBOARD - 2.0, 3.0);
        s.paper(pt(px + pw / 2.0, -HEADBOARD - 9.0));
    }
    // The sheet turned down, one corner folded back.
    let fold = -HEADBOARD - 22.0;
    // Opaque: the headboard, the mattress above the sheet (round the pillows), below it,
    // and the folded corner.
    s.paper(pt(0.0, -HEADBOARD / 2.0));
    s.paper(pt(0.0, -HEADBOARD - 19.0));
    s.paper(pt(x0 + 2.0, fold - 2.0));
    s.paper(pt(x1 - 4.0, fold - 5.0));
    s.line(pt(x0, fold), pt(x1, fold));
    s.polyline(&[
        pt(x1 - 14.0, fold),
        pt(x1 - 8.0, fold - 10.0),
        pt(x1, fold - 10.0),
    ]);
    if nightstands {
        let (w, d) = NIGHTSTAND;
        for side in [-1.0, 1.0] {
            let near = (width / 2.0 + NIGHTSTAND_GAP) * side;
            let far = (width / 2.0 + NIGHTSTAND_GAP + w) * side;
            s.pen(Pen::Normal);
            s.rect(near, -d, far, 0.0);
            s.pen(Pen::Thin);
            s.circle(pt((near + far) / 2.0, -d / 2.0), 5.0);
            s.paper(pt(near + 2.0 * side, -2.0));
            s.paper(pt((near + far) / 2.0, -d / 2.0));
        }
    }
    s
}

/// An upholstered seat (sofa, loveseat or lounge chair) Width × Depth, with arms, a back
/// and `seats` cushions.
fn upholstered(seats: usize, arm: f64, back: f64) -> Par {
    let (width, depth) = (value(0), value(1));
    let mut s = Par::new();
    let (x0, x1) = (-width / 2.0, width / 2.0);
    s.rounded(x0, -depth, x1, 0.0, 2.0);
    // Arms full depth, the back between them.
    let (a0, a1) = (x0 + arm, x1 - arm);
    s.line(pt(a0, 0.0), pt(a0, -depth + 1.0));
    s.line(pt(a1, 0.0), pt(a1, -depth + 1.0));
    s.line(pt(a0, -back), pt(a1, -back));
    s.pen(Pen::Thin);
    let cushion = (a1 - a0) / seats as f64;
    for k in 1..seats {
        let x = a0 + cushion * k as f64;
        s.line(pt(x, -back), pt(x, -depth + 1.0));
    }
    // Opaque: the back, and the seat with the arms (their lines stop short of the front).
    s.paper(pt(0.0, -back / 2.0));
    s.paper(pt(a0 + 1.0, -(depth + back) / 2.0));
    s
}

/// The arc from `a` to `b` that passes through `via`.
fn arc_through(s: &mut Par, a: (f64, f64), via: (f64, f64), b: (f64, f64)) {
    let d = 2.0 * (a.0 * (via.1 - b.1) + via.0 * (b.1 - a.1) + b.0 * (a.1 - via.1));
    let sq = |p: (f64, f64)| p.0 * p.0 + p.1 * p.1;
    let cx = (sq(a) * (via.1 - b.1) + sq(via) * (b.1 - a.1) + sq(b) * (a.1 - via.1)) / d;
    let cy = (sq(a) * (b.0 - via.0) + sq(via) * (a.0 - b.0) + sq(b) * (via.0 - a.0)) / d;
    let angle = |p: (f64, f64)| (p.1 - cy).atan2(p.0 - cx).to_degrees();
    let ccw = |from: f64, to: f64| (to - from).rem_euclid(360.0);
    let (mut from, mut to) = (angle(a), angle(b));
    // Counter-clockwise from whichever end reaches `via` first.
    if ccw(from, angle(via)) > ccw(from, to) {
        (from, to) = (to, from);
    }
    s.arc(pt(cx, cy), (a.0 - cx).hypot(a.1 - cy), from, ccw(from, to));
}

/// The dining chair in plan, 20″ × 22″, based at the middle of its back and facing down: a
/// curved back between its posts, a gap, and a seat with a bowed front, the splayed feet
/// showing past the frame. Kept to few curves, none drawn over or across another: a table
/// holds up to eight.
fn dining_chair() -> Par {
    let mut s = Par::new();
    let line = |s: &mut Par, a: (f64, f64), b: (f64, f64)| {
        s.line(pt(a.0, a.1), pt(b.0, b.1));
    };
    let (head, foot) = ((6.45, -0.95), (7.114, -5.3));
    let (shoulder, toe, front) = ((7.45, -7.5), (8.1, -20.7), (7.5, -21.3));
    // The back's two faces, and the seat's bowed rear and front.
    arc_through(&mut s, (-head.0, head.1), (0.0, 0.0), head);
    arc_through(&mut s, (-foot.0, foot.1), (0.0, -4.2), foot);
    arc_through(&mut s, (-shoulder.0, shoulder.1), (0.0, -5.25), shoulder);
    arc_through(&mut s, (-front.0, front.1), (0.0, -CHAIR.1), front);
    for side in [-1.0, 1.0] {
        let m = |p: (f64, f64)| (p.0 * side, p.1);
        arc_through(&mut s, m(toe), m((7.94, -21.13)), m(front));
        // The post's inner edge and the seat's side, in two at the heel of the front foot
        // (which ends there, so the frame's side closes round an area).
        let along = (shoulder.1 + 20.0) / (shoulder.1 - toe.1);
        let heel = (shoulder.0 + (toe.0 - shoulder.0) * along, -20.0);
        line(&mut s, m(head), m(shoulder));
        line(&mut s, m(shoulder), m(heel));
        line(&mut s, m(heel), m(toe));
        // The post's top and the frame's outer edge, down to where the front foot flares.
        let (top, rear, flare) = ((7.4, -0.7), (8.2, -5.65), (9.0, -18.6));
        let run = |s: &mut Par, points: &[(f64, f64)]| {
            let points: Vec<_> = points.iter().map(|&p| m(p)).map(|p| pt(p.0, p.1)).collect();
            s.polyline(&points);
        };
        run(&mut s, &[head, top, rear, flare]);
        // The splayed front foot, back to the seat's side.
        run(
            &mut s,
            &[flare, (10.0, -20.3), (9.9, -21.15), (9.4, -21.25), heel],
        );
        // The splayed back foot, from the frame round to the post.
        let knee = (7.61, -2.0);
        run(
            &mut s,
            &[rear, (9.0, -1.4), (8.85, -0.5), (8.35, -0.35), knee],
        );
        // Opaque (at a table): the post's cap, and the frame's side.
        s.paper(pt(8.24 * side, -2.09));
        s.paper(pt(8.724 * side, -19.645));
    }
    // The back with the gap, and the seat.
    s.paper(pt(3.03, -2.93));
    s.paper(pt(0.0, -14.0));
    s
}

/// The chair that stands at a table: a size of its own, whatever the table's.
fn table_chair() -> Par {
    dining_chair()
}

/// The dining chair as the library's own block.
fn dining_chair_entry() -> Entry {
    let sketch = Sketch {
        items: dining_chair().items(&[]),
        ..Sketch::default()
    };
    Entry::new(Category::Furniture, "Chair", "Dining", CHAIR, sketch)
}

/// A swivel desk chair Width across: a round seat and a curved back.
fn desk_chair() -> Par {
    let mut s = Par::new();
    let r = value(0) / 2.0;
    let c = pt(0.0, -r);
    s.circle(c, r - 2.0);
    // The back: a band along the top of the seat (the seat's circle is its inner edge,
    // #354).
    let a = 35.0;
    s.arc(c, r, 90.0 - a, 2.0 * a);
    let end = |deg: f64, rad: Lin| {
        let t = deg.to_radians();
        pt(rad * t.cos(), -r + rad * t.sin())
    };
    s.line(end(90.0 - a, r - 2.0), end(90.0 - a, r));
    s.line(end(90.0 + a, r - 2.0), end(90.0 + a, r));
    // Opaque: the seat and the back.
    s.paper(c);
    s.paper(pt(0.0, -1.0));
    s
}

/// One side of the task chair (the left; the right mirrors it), facing down from its back
/// at the origin: lines from one point to another.
const TASK_SIDE_LINES: [[(f64, f64); 2]; 24] = [
    [(-9.311, -2.721), (-8.181, -4.177)],
    [(-8.181, -4.177), (-7.416, -5.163)],
    [(-7.416, -5.163), (-7.2, -5.441)],
    [(-7.2, -5.441), (-6.384, -5.833)],
    [(-6.384, -5.833), (-5.39, -5.833)],
    [(-5.39, -5.833), (-1.0, -5.833)],
    [(-6.274, -6.959), (-6.384, -5.833)],
    [(-5.39, -5.833), (-5.39, -6.749)],
    [(-6.907, -6.959), (-6.274, -6.959)],
    [(-6.274, -6.959), (-5.39, -6.749)],
    [(-8.236, -7.022), (-7.745, -6.802)],
    [(-7.745, -6.802), (-6.907, -6.959)],
    [(-8.045, -18.303), (-8.382, -16.703)],
    [(-8.853, -16.821), (-10.933, -16.821)],
    [(-11.932, -15.872), (-12.089, -12.806)],
    [(-11.934, -11.109), (-11.062, -7.447)],
    [(-10.112, -6.679), (-9.64, -6.668)],
    [(-9.64, -6.668), (-9.034, -6.654)],
    [(-9.64, -6.668), (-9.383, -5.571)],
    [(-9.383, -5.571), (-8.696, -4.384)],
    [(-8.696, -4.384), (-8.181, -4.177)],
    [(-9.034, -6.654), (-8.883, -6.009)],
    [(-8.883, -6.009), (-8.196, -5.196)],
    [(-8.196, -5.196), (-7.416, -5.163)],
];
/// Its arcs, each from one end through a point to the other.
const TASK_SIDE_ARCS: [[(f64, f64); 3]; 11] = [
    [(-9.311, -2.721), (-7.401, -1.244), (-5.121, -0.448)],
    [(-8.045, -18.303), (-6.489, -19.972), (-4.425, -20.946)],
    [(-5.39, -6.749), (-3.454, -6.174), (-1.0, -5.833)],
    [(-9.034, -6.654), (-8.592, -6.746), (-8.236, -7.022)],
    [(-8.236, -7.022), (-8.034, -7.439), (-8.043, -7.902)],
    [(-8.043, -7.902), (-8.405, -11.463), (-7.873, -15.625)],
    [(-7.873, -15.625), (-7.949, -16.248), (-8.382, -16.703)],
    [(-8.382, -16.703), (-8.61, -16.791), (-8.853, -16.821)],
    [(-10.933, -16.821), (-11.622, -16.546), (-11.932, -15.872)],
    [(-12.089, -12.806), (-12.072, -11.952), (-11.934, -11.109)],
    [(-11.062, -7.447), (-10.718, -6.901), (-10.112, -6.679)],
];
/// What crosses the middle once: the back's rear and the seat's front (arcs), and the
/// back's front between where the seat's rear meets it (a line).
const TASK_MIDDLE_ARCS: [[(f64, f64); 3]; 2] = [
    [(-5.121, -0.448), (0.0, -0.0), (5.121, -0.448)],
    [(-4.425, -20.946), (0.0, -21.505), (4.425, -20.946)],
];
const TASK_MIDDLE_LINE: [(f64, f64); 2] = [(-1.0, -5.833), (1.0, -5.833)];
/// A point in each area of one side (mirrored too where off the middle): each gets a paper
/// fill, so the chair hides the floor beneath it.
const TASK_PAPER: [(f64, f64); 7] = [
    (0.0, -1.703),
    (0.0, -12.203),
    (-10.0, -11.703),
    (-9.15, -5.903),
    (-5.85, -6.353),
    (-3.2, -5.953),
    (-7.6, -6.303),
];

/// The task chair in plan, 24.18″ across its arms and 21.505″ deep, based at the middle of
/// its back and facing down: the back's curved rear and its front, a gap bridged to a seat
/// with a bowed rear and front, padded arms either side on bars back to the back's slopes.
/// Every area is opaque. No curve is drawn over or across another; one that another curve
/// ends on is in two there, so the areas close.
fn task_chair() -> Par {
    let mut s = Par::new();
    for side in [1.0, -1.0] {
        let m = |p: (f64, f64)| (p.0 * side, p.1);
        for [a, b] in TASK_SIDE_LINES {
            let (a, b) = (m(a), m(b));
            s.line(pt(a.0, a.1), pt(b.0, b.1));
        }
        for [a, via, b] in TASK_SIDE_ARCS {
            arc_through(&mut s, m(a), m(via), m(b));
        }
    }
    for [a, via, b] in TASK_MIDDLE_ARCS {
        arc_through(&mut s, a, via, b);
    }
    let [a, b] = TASK_MIDDLE_LINE;
    s.line(pt(a.0, a.1), pt(b.0, b.1));
    for (x, y) in TASK_PAPER {
        s.paper(pt(x, y));
        if x != 0.0 {
            s.paper(pt(-x, y));
        }
    }
    s
}

/// The task chair as the library's own block.
fn task_chair_entry() -> Entry {
    let sketch = Sketch {
        items: task_chair().items(&[]),
        ..Sketch::default()
    };
    Entry::new(Category::Furniture, "Chair", "Task", TASK_CHAIR, sketch)
}

/// A rectangular dining table Width × Depth, centred, with `per_side` chairs along each
/// long side and one at each of its left and right `ends` asked for, each tucked Overhang
/// under the top, which hides what is beneath it. (The end chairs are drawn last, the left
/// one first: see [`end_chairs`].)
fn dining_table(per_side: usize, ends: [bool; 2]) -> Par {
    let (width, depth, overhang) = (value(0), value(1), value(2));
    let mut s = Par::new();
    s.rect(-width / 2.0, -depth / 2.0, width / 2.0, depth / 2.0);
    s.paper(pt(0.0, 0.0));
    let chair = table_chair();
    // (A chair's base is its back, its depth out from where its front is.)
    let out = -overhang + CHAIR.1;
    let pitch = width / per_side as f64;
    for k in 0..per_side {
        let x = -width / 2.0 + pitch * (k as f64 + 0.5);
        s.place_under(&chair, pt(x, depth / 2.0 + out), 0.0);
        s.place_under(&chair, pt(x, -depth / 2.0 - out), 180.0);
    }
    if ends[0] {
        s.place_under(&chair, pt(-width / 2.0 - out, 0.0), 90.0);
    }
    if ends[1] {
        s.place_under(&chair, pt(width / 2.0 + out, 0.0), -90.0);
    }
    s
}

/// A round table Diameter across, centred, with `seats` chairs around it, each tucked
/// Overhang under the top, which hides what is beneath it.
fn round_table(seats: usize) -> Par {
    let mut s = Par::new();
    let (r, overhang) = (value(0) / 2.0, value(1));
    s.circle(pt(0.0, 0.0), r);
    s.paper(pt(0.0, 0.0));
    let chair = table_chair();
    let out = r - overhang + CHAIR.1;
    for k in 0..seats {
        let phi = 90.0 + 360.0 * k as f64 / seats as f64;
        let u = drift_core::blocks::exact_rotor(phi);
        s.place_under(&chair, pt(out * u.x, out * u.y), phi - 90.0);
    }
    s
}

/// A desk Width × Depth with a drawer pedestal at the right.
fn desk() -> Par {
    let (width, depth) = (value(0), value(1));
    let mut s = Par::new();
    s.rect(-width / 2.0, -depth, width / 2.0, 0.0);
    s.pen(Pen::Thin);
    s.line(pt(width / 2.0 - 16.0, 0.0), pt(width / 2.0 - 16.0, -depth));
    // Opaque: the top and the pedestal.
    s.paper(pt(-width / 2.0 + 1.0, -depth / 2.0));
    s.paper(pt(width / 2.0 - 8.0, -depth / 2.0));
    s
}

/// A desk Width × Depth, its corners rounded 1/2″, with its task chair in front, facing it,
/// centred, and tucked Overhang under the top, which hides what is beneath it.
fn desk_with_chair() -> Par {
    let (width, depth, overhang) = (value(0), value(1), value(2));
    let mut s = Par::new();
    s.rounded(-width / 2.0, -depth, width / 2.0, 0.0, 0.5);
    s.paper(pt(0.0, -depth / 2.0));
    // (A chair's base is its back, its depth out from its front.)
    s.place_under(
        &task_chair(),
        pt(0.0, -depth - TASK_CHAIR.1 + overhang),
        180.0,
    );
    s
}

/// A case piece (dresser, nightstand, bookcase) Width × Depth, its top's edge drawn in
/// from the front.
fn case_piece() -> Par {
    let (width, depth) = (value(0), value(1));
    let mut s = Par::new();
    s.rect(-width / 2.0, -depth, width / 2.0, 0.0);
    s.pen(Pen::Thin);
    s.line(
        pt(-width / 2.0, -depth + 1.0),
        pt(width / 2.0, -depth + 1.0),
    );
    // Opaque: the top and its front edge.
    s.paper(pt(0.0, -depth / 2.0));
    s.paper(pt(0.0, -depth + 0.5));
    s
}

/// A coffee or side table Width × Depth, centred, its corners rounded.
fn low_table() -> Par {
    let (width, depth) = (value(0), value(1));
    let mut s = Par::new();
    s.rounded(-width / 2.0, -depth / 2.0, width / 2.0, depth / 2.0, 2.0);
    s.paper(pt(0.0, 0.0));
    s
}

/// A stool Diameter across, centred.
fn stool() -> Par {
    let r = value(0) / 2.0;
    let mut s = Par::new();
    s.circle(pt(0.0, 0.0), r);
    s.pen(Pen::Thin);
    s.circle(pt(0.0, 0.0), r - 2.0);
    // Opaque: the seat and its rim.
    s.paper(pt(0.0, 0.0));
    s.paper(pt(0.0, r - 1.0));
    s
}

/// One size of a family.
pub(super) struct Size {
    /// What the library calls it within its family (`Queen`, `4 Seats 48" × 36"`).
    pub tile: String,
    /// What the block calls it, as a type (`Queen`, `48" × 36"`); empty for a block that
    /// comes in one size, which is the block as drawn.
    pub type_name: String,
    /// The block's values for it, in inches.
    pub values: Vec<f64>,
    /// Its nominal size in inches.
    pub nominal: (f64, f64),
    /// One of the family's metric sizes (see [`Entry::metric`]).
    pub metric: bool,
}

impl Size {
    pub fn new(
        tile: impl Into<String>,
        type_name: impl Into<String>,
        values: &[f64],
        nominal: (f64, f64),
    ) -> Self {
        Self {
            tile: tile.into(),
            type_name: type_name.into(),
            values: values.to_vec(),
            nominal,
            metric: false,
        }
    }

    /// A metric size: its values and nominal size in millimetres.
    pub fn metric(
        tile: impl Into<String>,
        type_name: impl Into<String>,
        values: &[f64],
        nominal: (f64, f64),
    ) -> Self {
        const MM: f64 = 25.4;
        Self {
            tile: tile.into(),
            type_name: type_name.into(),
            values: values.iter().map(|v| v / MM).collect(),
            nominal: (nominal.0 / MM, nominal.1 / MM),
            metric: true,
        }
    }
}

/// The entries of one parametric block: `family` is how the library groups them, `block`
/// the block's name, `names` its values and `sizes` its types (the first is the block as
/// drawn).
pub(super) fn family(
    v: &mut Vec<Entry>,
    category: Category,
    family: &'static str,
    block: &str,
    par: &Par,
    names: &[&'static str],
    sizes: Vec<Size>,
) {
    let master = family_block(block, par, names, &sizes);
    // (A family with metric sizes: each of its sizes is for metric or for US drawings.)
    let both = sizes.iter().any(|s| s.metric);
    for size in sizes {
        let set = master
            .sets
            .iter()
            .find(|(_, s)| !size.type_name.is_empty() && s.name == size.type_name)
            .map_or(AS_DRAWN, |(id, _)| *id);
        v.push(Entry::of_type(
            category,
            family,
            size.tile,
            size.nominal,
            master.clone(),
            set,
            both.then_some(size.metric),
        ));
    }
}

/// The parametric block called `block`: `names` its values and `sizes` its types (the first
/// is the block as drawn).
fn family_block(block: &str, par: &Par, names: &[&'static str], sizes: &[Size]) -> Block {
    let values: Vec<Value> = names
        .iter()
        .zip(&sizes[0].values)
        .map(|(name, drawn)| Value {
            name,
            drawn: *drawn,
        })
        .collect();
    let types: Vec<(String, Vec<f64>)> = sizes
        .iter()
        .filter(|s| !s.type_name.is_empty())
        .map(|s| (s.type_name.clone(), s.values.clone()))
        .collect();
    par::master(block.to_owned(), par, &values, &types)
}

/// A restaurant table that comes with chairs along its long sides only: its block's name
/// after the family's, its seats, its chairs a side, and its sizes.
type LongTable = (&'static str, usize, usize, &'static [(f64, f64)]);
const LONG_TABLES: [LongTable; 4] = [
    ("2 Top", 2, 1, &[(24.0, 30.0), (30.0, 30.0)]),
    ("4 Top", 4, 2, &[(48.0, 30.0), (60.0, 30.0)]),
    ("6 Top", 6, 3, &[(72.0, 30.0)]),
    ("8 Top", 8, 4, &[(96.0, 30.0)]),
];
const TABLE_VALUES: [&str; 3] = ["Width", "Depth", "Overhang"];

/// A restaurant table's sizes, its chairs flush with the edge.
fn table_sizes(seats: usize, sizes: &[(f64, f64)]) -> Vec<Size> {
    sizes
        .iter()
        .map(|&(w, d)| {
            let by = format!("{} × {}", inches(w), inches(d));
            Size::new(format!("{seats} Seats {by}"), by, &[w, d, 0.0], (w, d))
        })
        .collect()
}

/// The blocks of each table that takes chairs at its ends: with none (the library's own),
/// one at the left, one at the right, and both (by [`end_index`](super::end_index)). A curve
/// has the same lasting id in all four, so a dimension on one stays on it when a copy goes
/// from one to another.
pub(super) fn end_chairs() -> Vec<[Block; 4]> {
    let chair = table_chair().items(&[]).len() as u32;
    LONG_TABLES
        .iter()
        .map(|&(block, seats, per_side, sizes)| {
            [
                ([false, false], ""),
                ([true, false], ", Left End"),
                ([false, true], ", Right End"),
                ([true, true], ", Both Ends"),
            ]
            .map(|(ends, suffix)| {
                let mut b = family_block(
                    &format!("Dining Table – {block}{suffix}"),
                    &dining_table(per_side, ends),
                    &TABLE_VALUES,
                    &table_sizes(seats, sizes),
                );
                if ends == [false, true] {
                    // (The right chair's ids come after the left one's, which isn't here.)
                    let n = b.items.len() as u32;
                    b.curve_ids = (0..n)
                        .map(|k| if k < n - chair { k } else { k + chair })
                        .collect();
                }
                b
            })
        })
        .collect()
}

pub fn entries() -> Vec<Entry> {
    let c = Category::Furniture;
    let mut v = Vec::new();
    const SIZE: [&str; 2] = ["Width", "Depth"];
    let by = |w: f64, d: f64| format!("{} × {}", inches(w), inches(d));

    let singles = [("Twin", 39.0, 75.0), ("Twin XL", 39.0, 80.0)];
    let doubles = [
        ("Full", 54.0, 75.0),
        ("Queen", 60.0, 80.0),
        ("King", 76.0, 80.0),
        ("California King", 72.0, 84.0),
    ];
    // (European sizes, in millimetres.)
    let metric_singles = [(900.0, 2000.0)];
    let metric_doubles = [
        (1400.0, 2000.0),
        (1600.0, 2000.0),
        (1800.0, 2000.0),
        (2000.0, 2000.0),
    ];
    let stands = 2.0 * (NIGHTSTAND.0 + NIGHTSTAND_GAP);
    for nightstands in [false, true] {
        let groups: [BedGroup; 2] = [
            (1, "Bed – One Pillow", &singles, &metric_singles),
            (2, "Bed – Two Pillows", &doubles, &metric_doubles),
        ];
        for (pillows, block, sizes, metric_sizes) in groups {
            let block = if nightstands {
                format!("{block} with Nightstands")
            } else {
                block.to_owned()
            };
            let sizes = sizes
                .iter()
                .map(|&(name, w, l)| {
                    let (tile, wide) = if nightstands {
                        (format!("{name} with Nightstands"), w + stands)
                    } else {
                        (name.to_owned(), w)
                    };
                    Size::new(tile, name, &[w, l], (wide, l + HEADBOARD))
                })
                .chain(metric_sizes.iter().map(|&(w, l)| {
                    const MM: f64 = 25.4;
                    let name = metric_by(w, l);
                    let (tile, wide) = if nightstands {
                        (format!("{name} with Nightstands"), w + stands * MM)
                    } else {
                        (name.clone(), w)
                    };
                    Size::metric(tile, name, &[w, l], (wide, l + HEADBOARD * MM))
                }))
                .collect();
            family(
                &mut v,
                c,
                "Bed",
                &block,
                &bed(pillows, nightstands),
                &["Width", "Length"],
                sizes,
            );
        }
    }

    family(
        &mut v,
        c,
        "Sofa",
        "Sofa – 3 Seats",
        &upholstered(3, 6.0, 9.0),
        &SIZE,
        [84.0, 96.0]
            .map(|w| Size::new(inches(w), inches(w), &[w, 36.0], (w, 36.0)))
            .into_iter()
            .chain(
                [2100.0, 2400.0]
                    .map(|w| Size::metric(metric(w), metric(w), &[w, 900.0], (w, 900.0))),
            )
            .collect(),
    );
    family(
        &mut v,
        c,
        "Loveseat",
        "Loveseat",
        &upholstered(2, 6.0, 9.0),
        &SIZE,
        vec![
            Size::new(inches(64.0), inches(64.0), &[64.0, 36.0], (64.0, 36.0)),
            Size::metric(
                metric(1600.0),
                metric(1600.0),
                &[1600.0, 900.0],
                (1600.0, 900.0),
            ),
        ],
    );
    v.push(dining_chair_entry());
    family(
        &mut v,
        c,
        "Chair",
        "Chair – Lounge",
        &upholstered(1, 5.0, 8.0),
        &SIZE,
        vec![Size::new(
            "Lounge",
            by(32.0, 34.0),
            &[32.0, 34.0],
            (32.0, 34.0),
        )],
    );
    v.push(task_chair_entry());
    family(
        &mut v,
        c,
        "Chair",
        "Chair – Desk",
        &desk_chair(),
        &["Width"],
        vec![Size::new("Desk", inches(24.0), &[24.0], (20.0, 22.0))],
    );
    // Restaurant tables, in US sizes: 30″ deep, the squares and rounds their own.
    let square: LongTable = ("Square 4 Top", 4, 1, &[(36.0, 36.0), (42.0, 42.0)]);
    let [two, four, six, eight] = LONG_TABLES;
    for (table, ends) in [
        (two, false),
        (four, false),
        (square, true),
        (six, false),
        (eight, false),
    ] {
        let (block, seats, per_side, sizes) = table;
        family(
            &mut v,
            c,
            "Dining Table",
            &format!("Dining Table – {block}"),
            &dining_table(per_side, [ends; 2]),
            &TABLE_VALUES,
            table_sizes(seats, sizes),
        );
    }
    for (seats, diameters) in [
        (2, &[24.0, 30.0][..]),
        (4, &[36.0, 42.0][..]),
        (6, &[48.0][..]),
        (8, &[60.0][..]),
    ] {
        family(
            &mut v,
            c,
            "Dining Table",
            &format!("Dining Table – Round {seats} Top"),
            &round_table(seats),
            &["Diameter", "Overhang"],
            diameters
                .iter()
                .map(|&dia| {
                    Size::new(
                        format!("{seats} Seats Round {}", inches(dia)),
                        inches(dia),
                        &[dia, 0.0],
                        (dia, dia),
                    )
                })
                .collect(),
        );
    }
    family(
        &mut v,
        c,
        "Desk",
        "Desk",
        &desk(),
        &SIZE,
        [(48.0, 24.0), (60.0, 30.0), (72.0, 30.0)]
            .map(|(w, d)| Size::new(by(w, d), by(w, d), &[w, d], (w, d)))
            .into_iter()
            .chain(
                [(1200.0, 600.0), (1400.0, 700.0), (1600.0, 800.0)]
                    .map(|(w, d)| Size::metric(metric_by(w, d), metric_by(w, d), &[w, d], (w, d))),
            )
            .collect(),
    );
    // A desk with its task chair, as a dining table with its chairs.
    family(
        &mut v,
        c,
        "Desk",
        "Desk – Task Chair",
        &desk_with_chair(),
        &["Width", "Depth", "Overhang"],
        [(48.0, 24.0), (60.0, 30.0), (72.0, 30.0)]
            .map(|(w, d)| {
                Size::new(
                    format!("With Task Chair {}", by(w, d)),
                    by(w, d),
                    &[w, d, 0.0],
                    (w, d),
                )
            })
            .into_iter()
            .chain(
                [(1200.0, 600.0), (1400.0, 700.0), (1600.0, 800.0)].map(|(w, d)| {
                    Size::metric(
                        format!("With Task Chair {}", metric_by(w, d)),
                        metric_by(w, d),
                        &[w, d, 0.0],
                        (w, d),
                    )
                }),
            )
            .collect(),
    );
    family(
        &mut v,
        c,
        "Dresser",
        "Dresser",
        &case_piece(),
        &SIZE,
        [(36.0, 18.0), (60.0, 18.0), (72.0, 20.0)]
            .map(|(w, d)| Size::new(by(w, d), by(w, d), &[w, d], (w, d)))
            .into_iter()
            .chain(
                [(800.0, 450.0), (1200.0, 450.0), (1600.0, 500.0)]
                    .map(|(w, d)| Size::metric(metric_by(w, d), metric_by(w, d), &[w, d], (w, d))),
            )
            .collect(),
    );
    family(
        &mut v,
        c,
        "Nightstand",
        "Nightstand",
        &case_piece(),
        &SIZE,
        vec![
            Size::new(
                inches(NIGHTSTAND.0),
                inches(NIGHTSTAND.0),
                &[NIGHTSTAND.0, NIGHTSTAND.1],
                NIGHTSTAND,
            ),
            Size::metric(
                metric(450.0),
                metric(450.0),
                &[450.0, 400.0],
                (450.0, 400.0),
            ),
        ],
    );
    family(
        &mut v,
        c,
        "Bookcase",
        "Bookcase",
        &case_piece(),
        &SIZE,
        [30.0, 36.0]
            .map(|w| Size::new(inches(w), inches(w), &[w, 12.0], (w, 12.0)))
            .into_iter()
            .chain(
                [800.0, 1000.0]
                    .map(|w| Size::metric(metric(w), metric(w), &[w, 300.0], (w, 300.0))),
            )
            .collect(),
    );
    for (name, w, d, mw, md) in [
        ("Coffee", 48.0, 24.0, 1200.0, 600.0),
        ("Side", 22.0, 22.0, 500.0, 500.0),
    ] {
        family(
            &mut v,
            c,
            "Table",
            &format!("Table – {name}"),
            &low_table(),
            &SIZE,
            vec![
                Size::new(format!("{name} {}", by(w, d)), by(w, d), &[w, d], (w, d)),
                Size::metric(
                    format!("{name} {}", metric_by(mw, md)),
                    metric_by(mw, md),
                    &[mw, md],
                    (mw, md),
                ),
            ],
        );
    }
    family(
        &mut v,
        c,
        "Stool",
        "Stool",
        &stool(),
        &["Diameter"],
        vec![
            Size::new(inches(16.0), inches(16.0), &[16.0], (16.0, 16.0)),
            Size::metric(metric(400.0), metric(400.0), &[400.0], (400.0, 400.0)),
        ],
    );
    v
}
