//! The catalog: the kinds of thing placed in rooms, each a handful of solids in its own frame
//! (see `solid.rs`), drawn so it reads as what it is from the front, the side and above.
//!
//! Sizes are inches. Defaults are the usual accessible (ADA) mounting heights and sizes, and
//! where the office's elevations give a number, that number.
//!
//! Where an entry's reference line is: `Bottom` things have their underside at z = 0 of their
//! frame, `Top` things their top surface (a lavatory's rim, a counter's top, a pendant's
//! canopy at the ceiling), `Center` things their centreline, and `Floor` things stand on z = 0.
//! A pendant hangs from its origin, centred on it; everything else has its back on y = 0.

use std::collections::BTreeMap;

use glam::{DVec2, DVec3};

use crate::{Axis, Entry, Group, Look, Reference, Shape, Size, Solid};

// ---------------------------------------------------------------------------------------
// Looking things up
// ---------------------------------------------------------------------------------------

/// Every kind of thing, in the order the catalog lists them.
pub fn entries() -> &'static [Entry] {
    &ENTRIES
}

/// The entry with this key.
pub fn entry(key: &str) -> Option<&'static Entry> {
    ENTRIES.iter().find(|e| e.key == key)
}

/// An entry's sizes by name: its defaults with the item's own over them, each kept within
/// the entry's limits. A size the entry doesn't have is 0; one that isn't a number is the
/// default.
pub fn sizes_of(e: &Entry, item_sizes: &BTreeMap<String, f64>) -> impl Fn(&str) -> f64 + use<> {
    let values: Vec<(&'static str, f64)> = e
        .sizes
        .iter()
        .map(|s| {
            (
                s.name,
                clamp_size(s, item_sizes.get(s.name).copied().unwrap_or(s.default)),
            )
        })
        .collect();
    move |name: &str| {
        values
            .iter()
            .find(|(n, _)| *n == name)
            .map_or(0.0, |(_, v)| *v)
    }
}

/// A placed item's solids, in its frame. Nothing if its kind isn't in the catalog.
pub fn solids_of(item: &rooms_model::Item) -> Vec<Solid> {
    match entry(&item.kind) {
        Some(e) => (e.solids)(&sizes_of(e, &item.sizes)),
        None => Vec::new(),
    }
}

fn clamp_size(s: &Size, v: f64) -> f64 {
    if v.is_finite() {
        v.clamp(s.min, s.max)
    } else {
        s.default
    }
}

/// The sizes a solids function reads: whatever it is handed, kept within the entry's limits,
/// so no caller can make a shape that isn't one.
struct Sizes<'a> {
    of: &'static [Size],
    get: &'a dyn Fn(&str) -> f64,
}

impl Sizes<'_> {
    fn v(&self, name: &str) -> f64 {
        self.of
            .iter()
            .find(|s| s.name == name)
            .map_or(0.0, |s| clamp_size(s, (self.get)(name)))
    }
    /// A size used as a switch (0 or 1).
    fn on(&self, name: &str) -> bool {
        self.v(name) >= 0.5
    }
}

const fn size(name: &'static str, label: &'static str, default: f64, min: f64, max: f64) -> Size {
    Size {
        name,
        label,
        default,
        min,
        max,
    }
}

// ---------------------------------------------------------------------------------------
// Building solids
// ---------------------------------------------------------------------------------------

/// Solids being collected. A shape with no volume is left out.
struct Build(Vec<Solid>);

impl Build {
    fn new() -> Self {
        Build(Vec::new())
    }

    fn push(&mut self, part: &'static str, look: Look, shape: Shape) {
        self.0.push(Solid { shape, look, part });
    }

    /// A box between two corners, given in any order.
    fn bx(&mut self, part: &'static str, a: [f64; 3], b: [f64; 3]) {
        self.bx_look(part, Look::Solid, a, b);
    }

    fn bx_look(&mut self, part: &'static str, look: Look, a: [f64; 3], b: [f64; 3]) {
        let (a, b) = (DVec3::from_array(a), DVec3::from_array(b));
        let (min, max) = (a.min(b), a.max(b));
        if (max - min).min_element() > 1e-6 && min.is_finite() && max.is_finite() {
            self.push(part, look, Shape::Box { min, max });
        }
    }

    /// A cylinder along `axis`, centred at `c` on the other two axes (x, y, z without `axis`).
    fn cyl(&mut self, part: &'static str, axis: Axis, c: [f64; 2], radius: f64, a: f64, b: f64) {
        let (from, to) = (a.min(b), a.max(b));
        if radius > 1e-6
            && to - from > 1e-6
            && [c[0], c[1], radius, from, to].iter().all(|v| v.is_finite())
        {
            let center = DVec2::from_array(c);
            self.push(
                part,
                Look::Solid,
                Shape::Cylinder {
                    axis,
                    center,
                    radius,
                    from,
                    to,
                },
            );
        }
    }

    /// An outline pushed along `axis`. The outline is turned counter-clockwise if it isn't.
    fn ext(&mut self, part: &'static str, axis: Axis, outline: Vec<DVec2>, a: f64, b: f64) {
        self.ext_look(part, Look::Solid, axis, outline, a, b);
    }

    fn ext_look(
        &mut self,
        part: &'static str,
        look: Look,
        axis: Axis,
        outline: Vec<DVec2>,
        a: f64,
        b: f64,
    ) {
        let (from, to) = (a.min(b), a.max(b));
        let outline = ring(outline);
        if outline.len() >= 3 && to - from > 1e-6 && from.is_finite() && to.is_finite() {
            self.push(
                part,
                look,
                Shape::Extrude {
                    axis,
                    outline,
                    from,
                    to,
                },
            );
        }
    }
}

fn p(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

fn area(o: &[DVec2]) -> f64 {
    let n = o.len();
    (0..n).map(|i| o[i].perp_dot(o[(i + 1) % n])).sum::<f64>() / 2.0
}

/// A closed outline made fit to extrude: no repeated points, counter-clockwise. Empty if it
/// has no area or a point that isn't a number.
fn ring(mut o: Vec<DVec2>) -> Vec<DVec2> {
    if o.iter().any(|q| !q.is_finite()) {
        return Vec::new();
    }
    o.dedup_by(|a, b| a.distance(*b) < 1e-6);
    while o.len() > 1 && o[0].distance(o[o.len() - 1]) < 1e-6 {
        o.pop();
    }
    let a = area(&o);
    if o.len() < 3 || a.abs() < 1e-6 {
        return Vec::new();
    }
    if a < 0.0 {
        o.reverse();
    }
    o
}

/// Points of an arc of an ellipse about `c`, from `a0` to `a1` degrees, both ends included.
fn arc(c: DVec2, rx: f64, ry: f64, a0: f64, a1: f64, steps: usize) -> Vec<DVec2> {
    let steps = steps.max(1);
    (0..=steps)
        .map(|i| {
            let a = (a0 + (a1 - a0) * i as f64 / steps as f64).to_radians();
            c + p(rx * a.cos(), ry * a.sin())
        })
        .collect()
}

/// Points of a curve from `a` to `b` pulled toward `ctrl`, both ends included.
fn curve(a: DVec2, ctrl: DVec2, b: DVec2, steps: usize) -> Vec<DVec2> {
    let steps = steps.max(1);
    (0..=steps)
        .map(|i| {
            let t = i as f64 / steps as f64;
            a * (1.0 - t) * (1.0 - t) + ctrl * 2.0 * t * (1.0 - t) + b * t * t
        })
        .collect()
}

/// A rectangle with its corners rounded to `r` (less if it is too small for that).
fn rounded(min: DVec2, max: DVec2, r: f64) -> Vec<DVec2> {
    let r = r
        .min((max.x - min.x) / 2.0 - 0.01)
        .min((max.y - min.y) / 2.0 - 0.01);
    if r <= 0.02 {
        return vec![min, p(max.x, min.y), max, p(min.x, max.y)];
    }
    let mut o = arc(p(max.x - r, min.y + r), r, r, -90.0, 0.0, 4);
    o.extend(arc(p(max.x - r, max.y - r), r, r, 0.0, 90.0, 4));
    o.extend(arc(p(min.x + r, max.y - r), r, r, 90.0, 180.0, 4));
    o.extend(arc(p(min.x + r, min.y + r), r, r, 180.0, 270.0, 4));
    o
}

/// A bar standing off a wall: a round bar `length` long over all, centred on the origin, its
/// centreline `out` from the wall, on a round post and a wall flange at each end. Along x, or
/// along z if `vertical`.
fn wall_bar(b: &mut Build, length: f64, bar_r: f64, flange_r: f64, out: f64, vertical: bool) {
    let ends = (length / 2.0 - flange_r).max(bar_r);
    let (bar_axis, c) = if vertical {
        (Axis::Z, [0.0, out])
    } else {
        (Axis::X, [out, 0.0])
    };
    b.cyl("bar", bar_axis, c, bar_r, -length / 2.0, length / 2.0);
    for (flange, post, s) in [("flange 1", "post 1", -1.0), ("flange 2", "post 2", 1.0)] {
        let c = if vertical {
            [0.0, s * ends]
        } else {
            [s * ends, 0.0]
        };
        b.cyl(flange, Axis::Y, c, flange_r, 0.0, 0.25);
        b.cyl(post, Axis::Y, c, bar_r, 0.25, out);
    }
}

const DOORS: [&str; 4] = ["door 1", "door 2", "door 3", "door 4"];
const PULLS: [&str; 4] = ["pull 1", "pull 2", "pull 3", "pull 4"];

/// How many doors a cabinet has: as asked, or by its width if 0.
fn door_count(asked: f64, width: f64) -> usize {
    if asked >= 0.5 {
        (asked.round() as usize).clamp(1, 4)
    } else if width <= 24.0 {
        1
    } else {
        ((width / 24.0).ceil() as usize).clamp(2, 4)
    }
}

/// A cabinet's box, doors and pulls: `w` wide and `d` deep from the wall, from `z0` to `z1`.
/// Each pull is a bar on its door's opening edge, from `pull_z` up 5".
fn cabinet(b: &mut Build, w: f64, d: f64, z0: f64, z1: f64, doors: usize, pull_z: f64) {
    let leaf = 0.75;
    b.bx("carcass", [-w / 2.0, 0.0, z0], [w / 2.0, d - leaf, z1]);
    let n = doors.clamp(1, 4);
    let dw = w / n as f64;
    for i in 0..n {
        let x0 = -w / 2.0 + dw * i as f64;
        b.bx(
            DOORS[i],
            [x0 + 0.0625, d - leaf, z0 + 0.125],
            [x0 + dw - 0.0625, d, z1 - 0.125],
        );
        // Pairs meet in the middle; a single door or an odd one out is hinged on the left.
        let at_right = n == 1 || i % 2 == 0;
        let inset = 2.0_f64.min(dw * 0.25);
        let x = if at_right {
            x0 + dw - inset
        } else {
            x0 + inset
        };
        let pz = pull_z.clamp(z0 + 0.5, (z1 - 5.5).max(z0 + 0.5));
        b.cyl(
            PULLS[i],
            Axis::Z,
            [x, d + 0.3],
            0.3,
            pz,
            (pz + 5.0).min(z1 - 0.25),
        );
    }
}

/// A triangular bracket under a shelf or counter: against the wall, `reach` out and `drop`
/// down from `top`, 3/4" thick about `x`.
fn bracket(b: &mut Build, part: &'static str, x: f64, top: f64, reach: f64, drop: f64) {
    b.ext(
        part,
        Axis::X,
        vec![
            p(0.0, top),
            p(0.0, top - drop),
            p(reach, top - 0.75),
            p(reach, top),
        ],
        x - 0.375,
        x + 0.375,
    );
}

// ---------------------------------------------------------------------------------------
// Plumbing
// ---------------------------------------------------------------------------------------

const TOILET: &[Size] = &[
    size("width", "Width", 14.5, 12.0, 20.0),
    size("depth", "Projection from wall", 28.0, 24.0, 32.0),
    size("seat", "Seat height", 17.5, 14.0, 19.0),
    size("tank", "Tank (0 flush valve, 1 tank)", 0.0, 0.0, 1.0),
];

/// A toilet bowl seen from above: square at the back, an ellipse at the front.
fn bowl_plan(hw: f64, back: f64, front: f64) -> Vec<DVec2> {
    let mid = back + (front - back) * 0.45;
    let mut o = vec![p(-hw * 0.94, back), p(hw * 0.94, back)];
    o.extend(arc(p(0.0, mid), hw, front - mid, 0.0, 180.0, 16));
    o
}

/// The opening in a toilet seat seen from above: an egg, fuller toward the back.
fn seat_opening(hw: f64, back: f64, front: f64) -> Vec<DVec2> {
    let mid = back + (front - back) * 0.42;
    let mut o = arc(p(0.0, mid), hw, front - mid, 0.0, 180.0, 16);
    o.extend(arc(p(0.0, mid), hw, mid - back, 180.0, 360.0, 16));
    o
}

fn toilet(get: &dyn Fn(&str) -> f64) -> Vec<Solid> {
    let s = Sizes { of: TOILET, get };
    let (w, d, seat, tank) = (s.v("width"), s.v("depth"), s.v("seat"), s.on("tank"));
    let hw = w / 2.0;
    let rim = seat - 1.0;
    let under = rim - 3.0;
    let back = if tank { 7.5 } else { 2.5 };
    let foot = back + (d - back) * 0.6;
    let mut b = Build::new();

    // Seen from the side: the foot, and the bowl's front sweeping out over it.
    let mut side = vec![p(back + 1.0, 0.0), p(foot, 0.0), p(foot, 1.5)];
    side.extend(curve(
        p(foot, 1.5),
        p(foot + 0.5, under * 0.8),
        p(d - 2.75, under),
        10,
    ));
    side.push(p(back, under));
    b.ext("bowl", Axis::X, side, -w * 0.28, w * 0.28);
    // Seen from the front: wide under the rim, drawn in to the foot.
    let mut front = vec![p(-w * 0.3, 0.0), p(w * 0.3, 0.0)];
    front.extend(curve(
        p(w * 0.3, 0.0),
        p(w * 0.47, under * 0.3),
        p(w * 0.47, under),
        8,
    ));
    front.extend(curve(
        p(-w * 0.47, under),
        p(-w * 0.47, under * 0.3),
        p(-w * 0.3, 0.0),
        8,
    ));
    b.ext("bowl", Axis::Y, front, back + 0.5, foot - 1.0);
    // Seen from above: the rim, the seat on it, and the seat's opening.
    b.ext("bowl", Axis::Z, bowl_plan(hw, back, d), under, rim);
    b.ext("seat", Axis::Z, bowl_plan(hw, back + 0.75, d), rim, seat);
    b.ext_look(
        "seat",
        Look::Wire,
        Axis::Z,
        seat_opening(hw - 2.75, back + 4.5, d - 2.5),
        seat - 0.5,
        seat + 0.05,
    );

    if tank {
        b.bx(
            "tank",
            [-hw - 2.0, 0.0, rim - 0.5],
            [hw + 2.0, 8.0, rim + 13.5],
        );
        b.bx(
            "tank",
            [-hw - 2.25, 0.0, rim + 13.5],
            [hw + 2.25, 8.5, rim + 14.75],
        );
        b.cyl("lever", Axis::Y, [-hw, rim + 11.5], 0.45, 8.0, 9.5);
    } else {
        // A flush valve on a pipe from the back of the bowl, fed from the wall, and its
        // button on the wall beside it.
        let top = (rim + 12.0).max(34.0);
        b.cyl("flush valve", Axis::Z, [0.0, 2.5], 0.7, rim, top - 7.0);
        b.cyl("flush valve", Axis::Z, [0.0, 2.5], 1.5, top - 7.0, top);
        b.cyl("flush valve", Axis::Y, [0.0, top - 3.0], 1.0, 0.0, 2.5);
        b.cyl("button", Axis::Y, [hw + 2.0, top - 3.0], 1.625, 0.0, 0.6);
    }
    b.0
}

const LAVATORY: &[Size] = &[
    size("width", "Width", 20.0, 14.0, 36.0),
    size("depth", "Projection from wall", 14.5, 10.0, 22.0),
    size("height", "Basin height", 5.0, 3.0, 10.0),
    size("faucet", "Faucet above rim (0 none)", 7.5, 0.0, 14.0),
];

fn lavatory(get: &dyn Fn(&str) -> f64) -> Vec<Solid> {
    let s = Sizes { of: LAVATORY, get };
    let (w, d, h, faucet) = (s.v("width"), s.v("depth"), s.v("height"), s.v("faucet"));
    let hw = w / 2.0;
    let r = (h * 0.6).min(d * 0.3);
    let mut b = Build::new();

    // The basin's section: square at the wall, its lower front corner rounded. The ends are
    // that; between them the same with the bowl dished out of the top.
    let mut outer = vec![p(0.0, -h)];
    outer.extend(arc(p(d - r, -h + r), r, r, -90.0, 0.0, 6));
    outer.push(p(d, 0.0));
    let mut dished = outer.clone();
    let deep = h - 1.25;
    dished.extend(curve(
        p(d - 1.0, 0.0),
        p(d - 1.2, -deep),
        p(d * 0.5, -deep),
        6,
    ));
    dished.extend(curve(p(d * 0.5, -deep), p(1.7, -deep), p(1.5, 0.0), 6));
    dished.push(p(0.0, 0.0));
    outer.push(p(0.0, 0.0));
    b.ext("basin", Axis::X, outer.clone(), -hw, -hw + 1.0);
    b.ext("basin", Axis::X, dished, -hw + 1.0, hw - 1.0);
    b.ext("basin", Axis::X, outer, hw - 1.0, hw);
    // The bowl's edge, to read from above.
    let oval = arc(
        p(0.0, d * 0.5 + 0.25),
        hw - 2.0,
        d * 0.5 - 1.75,
        0.0,
        360.0,
        32,
    );
    b.ext_look("basin", Look::Wire, Axis::Z, oval, -0.3, 0.05);

    if faucet >= 0.5 {
        // A wall faucet over the middle and its control beside it, each on a round flange.
        b.cyl("faucet", Axis::Y, [0.0, faucet], 1.2, 0.0, 0.4);
        b.cyl(
            "faucet",
            Axis::Y,
            [0.0, faucet],
            0.6,
            0.4,
            (d - 4.0).clamp(4.0, 8.0),
        );
        let cx = (hw - 3.0).min(4.5);
        b.cyl("control", Axis::Y, [cx, faucet], 0.95, 0.0, 0.4);
        b.cyl("control", Axis::Y, [cx, faucet], 0.45, 0.4, 2.5);
    }
    b.0
}

/// How far a urinal's rim (the top of its lip) is above its underside.
const URINAL_LIP: f64 = 3.0;

const URINAL: &[Size] = &[
    size("width", "Width", 18.0, 12.0, 24.0),
    size("height", "Height", 24.0, 16.0, 40.0),
    size("depth", "Projection from wall", 14.0, 10.0, 18.0),
];

fn urinal(get: &dyn Fn(&str) -> f64) -> Vec<Solid> {
    let s = Sizes { of: URINAL, get };
    let (w, h, d) = (s.v("width"), s.v("height"), s.v("depth"));
    let hw = w / 2.0;
    let lip = URINAL_LIP;
    let mut b = Build::new();

    // The lip: a shallow bowl, rounded at the front.
    let mut bowl = vec![p(-hw, 0.0), p(hw, 0.0)];
    bowl.extend(arc(p(0.0, d * 0.5), hw, d * 0.5, 0.0, 180.0, 16));
    b.ext("bowl", Axis::Z, bowl, 0.0, lip);
    // The back, a shield each side sweeping back as it rises, and the hood between them.
    b.bx("back", [-hw + 1.5, 0.0, lip], [hw - 1.5, 2.5, h]);
    let mut shield = vec![p(0.0, lip), p(d * 0.88, lip)];
    shield.extend(curve(
        p(d * 0.88, lip),
        p(d * 0.5, h * 0.4),
        p(d * 0.42, h - 1.5),
        8,
    ));
    shield.extend(arc(p(d * 0.42 - 1.5, h - 1.5), 1.5, 1.5, 0.0, 90.0, 4));
    shield.push(p(0.0, h));
    b.ext("shield 1", Axis::X, shield.clone(), -hw, -hw + 1.5);
    b.ext("shield 2", Axis::X, shield, hw - 1.5, hw);
    b.bx(
        "hood",
        [-hw + 1.5, 2.5, h - 2.5],
        [hw - 1.5, d * 0.42 - 1.5, h],
    );
    // The flush valve over it.
    b.cyl("flush valve", Axis::Z, [0.0, 2.5], 0.6, h, h + 6.0);
    b.cyl("flush valve", Axis::Z, [0.0, 2.5], 1.4, h + 6.0, h + 11.5);
    b.cyl("flush valve", Axis::Y, [0.0, h + 9.0], 0.9, 0.0, 2.5);
    b.0
}

// ---------------------------------------------------------------------------------------
// Accessories
// ---------------------------------------------------------------------------------------

const GRAB_BAR: &[Size] = &[
    size("length", "Length", 42.0, 12.0, 60.0),
    size("vertical", "Vertical (0 or 1)", 0.0, 0.0, 1.0),
    size("diameter", "Bar diameter", 1.25, 1.25, 2.0),
];

fn grab_bar(get: &dyn Fn(&str) -> f64) -> Vec<Solid> {
    let s = Sizes { of: GRAB_BAR, get };
    let r = s.v("diameter") / 2.0;
    let mut b = Build::new();
    // 1 1/2" clear of the wall, as the accessibility standard has it.
    wall_bar(&mut b, s.v("length"), r, 1.5, 1.5 + r, s.on("vertical"));
    b.0
}

const MIRROR: &[Size] = &[
    size("width", "Width", 24.0, 6.0, 120.0),
    size("height", "Height", 36.0, 6.0, 96.0),
    size("frame", "Frame width (0 none)", 1.5, 0.0, 6.0),
];

fn mirror(get: &dyn Fn(&str) -> f64) -> Vec<Solid> {
    let s = Sizes { of: MIRROR, get };
    let (w, h) = (s.v("width"), s.v("height"));
    let f = s.v("frame").min(w / 2.0 - 1.0).min(h / 2.0 - 1.0);
    let hw = w / 2.0;
    let mut b = Build::new();
    if f < 0.125 {
        b.bx_look("glass", Look::Glass, [-hw, 0.0, 0.0], [hw, 0.25, h]);
        return b.0;
    }
    // The glass sits back from the face of the frame round it.
    b.bx_look(
        "glass",
        Look::Glass,
        [-hw + f, 0.0, f],
        [hw - f, 0.75, h - f],
    );
    b.bx("frame", [-hw, 0.0, 0.0], [hw, 1.25, f]);
    b.bx("frame", [-hw, 0.0, h - f], [hw, 1.25, h]);
    b.bx("frame", [-hw, 0.0, f], [-hw + f, 1.25, h - f]);
    b.bx("frame", [hw - f, 0.0, f], [hw, 1.25, h - f]);
    b.0
}

const TOWEL_BAR: &[Size] = &[
    size("length", "Length", 24.0, 9.0, 48.0),
    size("depth", "Projection from wall", 3.0, 2.0, 4.0),
];

fn towel_bar(get: &dyn Fn(&str) -> f64) -> Vec<Solid> {
    let s = Sizes { of: TOWEL_BAR, get };
    let mut b = Build::new();
    wall_bar(
        &mut b,
        s.v("length"),
        0.375,
        1.0,
        s.v("depth") - 0.375,
        false,
    );
    b.0
}

const PAPER_HOLDER: &[Size] = &[
    size("width", "Width", 11.0, 5.0, 14.0),
    size("shelf", "Shelf (0 or 1)", 1.0, 0.0, 1.0),
];

fn paper_holder(get: &dyn Fn(&str) -> f64) -> Vec<Solid> {
    let s = Sizes {
        of: PAPER_HOLDER,
        get,
    };
    let (w, shelf) = (s.v("width"), s.on("shelf"));
    let hw = w / 2.0;
    let mut b = Build::new();
    // Rolls on a spindle between two arms off a wall plate, a shelf over them.
    b.bx("plate", [-hw, 0.0, 1.0], [hw, 0.3, 4.6]);
    b.bx("arm 1", [-hw, 0.3, 1.6], [-hw + 0.5, 3.4, 4.2]);
    b.bx("arm 2", [hw - 0.5, 0.3, 1.6], [hw, 3.4, 4.2]);
    b.cyl("roll", Axis::X, [2.6, 2.0], 2.0, -hw + 0.75, hw - 0.75);
    if shelf {
        b.bx("shelf", [-hw, 0.0, 4.2], [hw, 5.0, 4.6]);
    }
    b.0
}

const SOAP_DISPENSER: &[Size] = &[
    size("width", "Width", 3.0, 2.0, 8.0),
    size("height", "Height", 5.0, 3.0, 14.0),
    size("depth", "Projection from wall", 3.5, 2.0, 4.0),
];

fn soap_dispenser(get: &dyn Fn(&str) -> f64) -> Vec<Solid> {
    let s = Sizes {
        of: SOAP_DISPENSER,
        get,
    };
    let (w, h, d) = (s.v("width"), s.v("height"), s.v("depth"));
    let hw = w / 2.0;
    let mut b = Build::new();
    // A round-cornered body on a wall plate, the spout under its front and a push bar on it.
    b.bx("plate", [-hw * 0.8, 0.0, 0.9], [hw * 0.8, 0.3, h]);
    b.ext(
        "body",
        Axis::Y,
        rounded(p(-hw, 0.75), p(hw, h), w * 0.2),
        0.3,
        d - 0.3,
    );
    b.bx(
        "push bar",
        [-hw * 0.7, d - 0.3, 1.1],
        [hw * 0.7, d, 0.75 + (h - 0.75) * 0.4],
    );
    b.cyl("spout", Axis::Z, [0.0, d - 1.1], 0.4, 0.0, 0.75);
    b.0
}

const HAND_DRYER: &[Size] = &[
    size("width", "Width", 9.5, 6.0, 16.0),
    size("height", "Height", 15.5, 8.0, 30.0),
    size("depth", "Projection from wall", 4.0, 3.0, 9.0),
];

/// A shield: square shoulders with rounded corners, drawn in to a round foot.
fn shield(hw: f64, z0: f64, z1: f64) -> Vec<DVec2> {
    let h = z1 - z0;
    let r = hw * 0.4;
    let waist = z0 + h * 0.45;
    let mut o = arc(p(hw - r, z1 - r), r, r, 0.0, 90.0, 5);
    o.extend(arc(p(-hw + r, z1 - r), r, r, 90.0, 180.0, 5));
    o.extend(arc(p(0.0, waist), hw, waist - z0, 180.0, 360.0, 16));
    o
}

fn hand_dryer(get: &dyn Fn(&str) -> f64) -> Vec<Solid> {
    let s = Sizes {
        of: HAND_DRYER,
        get,
    };
    let (w, h, d) = (s.v("width"), s.v("height"), s.v("depth"));
    let mut b = Build::new();
    // `d` is to its foremost point, so a 4" dryer is 4" off the wall and no more.
    let face = d - 0.2;
    b.ext("body", Axis::Y, shield(w / 2.0, 0.0, h), 0.0, face - 1.0);
    b.ext(
        "cover",
        Axis::Y,
        shield(w / 2.0 - 1.0, 1.5, h - 1.0),
        face - 1.0,
        face,
    );
    // The air outlet under its chin and the sensor's eye above it.
    b.cyl(
        "outlet",
        Axis::Y,
        [0.0, h * 0.2],
        (w * 0.14).min(h * 0.12),
        face,
        d,
    );
    b.bx(
        "grille",
        [-w * 0.2, face, h * 0.62],
        [w * 0.2, face + 0.15, h * 0.66],
    );
    b.0
}

const HOOK: &[Size] = &[
    size("diameter", "Diameter", 1.3, 0.75, 4.0),
    size("depth", "Projection from wall", 2.5, 1.0, 4.0),
];

fn hook(get: &dyn Fn(&str) -> f64) -> Vec<Solid> {
    let s = Sizes { of: HOOK, get };
    let (r, d) = (s.v("diameter") / 2.0, s.v("depth"));
    let mut b = Build::new();
    // A peg: a rose on the wall, a stem, and a knob to hold the coat.
    b.cyl("rose", Axis::Y, [0.0, 0.0], r, 0.0, 0.3);
    b.cyl("stem", Axis::Y, [0.0, 0.0], r * 0.4, 0.3, d - 0.5);
    b.cyl("knob", Axis::Y, [0.0, 0.0], r * 0.8, d - 0.5, d);
    b.0
}

const CHANGING_STATION: &[Size] = &[
    size("width", "Width", 22.0, 18.0, 40.0),
    size("height", "Height", 30.0, 18.0, 36.0),
    size("depth", "Projection closed", 4.0, 3.0, 6.0),
    size("open", "Open (0 or 1)", 0.0, 0.0, 1.0),
];

fn changing_station(get: &dyn Fn(&str) -> f64) -> Vec<Solid> {
    let s = Sizes {
        of: CHANGING_STATION,
        get,
    };
    let (w, h, d, open) = (s.v("width"), s.v("height"), s.v("depth"), s.on("open"));
    let hw = w / 2.0;
    let mut b = Build::new();
    b.bx("back", [-hw, 0.0, 0.0], [hw, 1.5, h]);
    if open {
        // The bed let down on its hinge, a dished tray with a raised edge.
        let out = 1.5 + h - 3.0;
        let mut bed = vec![p(1.5, 2.0), p(out - 2.0, 2.0)];
        bed.extend(arc(p(out - 2.0, 4.0), 2.0, 2.0, -90.0, 0.0, 4));
        bed.extend([
            p(out, 5.5),
            p(out - 1.0, 5.5),
            p(out - 1.0, 4.0),
            p(1.5, 4.0),
        ]);
        b.ext("bed", Axis::X, bed.clone(), -hw + 1.0, hw - 1.0);
        b.bx("bed", [-hw + 1.0, 1.5, 2.0], [-hw + 2.0, out - 1.0, 5.5]);
        b.bx("bed", [hw - 2.0, 1.5, 2.0], [hw - 1.0, out - 1.0, 5.5]);
    } else {
        // Shut: the bed's underside as a bulged cover, with the grip to pull it down.
        b.ext(
            "bed",
            Axis::X,
            rounded(p(1.5, 0.75), p(d - 0.4, h - 0.75), 1.0),
            -hw + 1.0,
            hw - 1.0,
        );
        b.bx("grip", [-4.0, d - 0.4, h - 5.0], [4.0, d, h - 3.5]);
    }
    b.0
}

const SHELF: &[Size] = &[
    size("length", "Length", 24.0, 6.0, 120.0),
    size("depth", "Depth", 8.0, 2.0, 18.0),
    size("thickness", "Thickness", 1.25, 0.25, 4.0),
];

fn shelf(get: &dyn Fn(&str) -> f64) -> Vec<Solid> {
    let s = Sizes { of: SHELF, get };
    let (l, d, t) = (s.v("length"), s.v("depth"), s.v("thickness"));
    let mut b = Build::new();
    b.bx("shelf", [-l / 2.0, 0.0, -t], [l / 2.0, d, 0.0]);
    let reach = (d - 1.0).max(1.0);
    if l >= 12.0 {
        let x = l / 2.0 - (l * 0.15).clamp(2.0, 6.0);
        bracket(&mut b, "bracket 1", -x, -t, reach, reach * 0.8);
        bracket(&mut b, "bracket 2", x, -t, reach, reach * 0.8);
    } else {
        bracket(&mut b, "bracket 1", 0.0, -t, reach, reach * 0.8);
    }
    b.0
}

// ---------------------------------------------------------------------------------------
// Lighting
// ---------------------------------------------------------------------------------------

const VANITY_LIGHT: &[Size] = &[
    size("length", "Length", 48.0, 6.0, 72.0),
    size("height", "Bar height", 4.25, 2.0, 8.0),
    size("lamps", "Lamps (0: by length)", 0.0, 0.0, 12.0),
    size("globe", "Lamp diameter", 3.25, 1.5, 6.0),
];

const LAMPS: [&str; 12] = [
    "lamp 1", "lamp 2", "lamp 3", "lamp 4", "lamp 5", "lamp 6", "lamp 7", "lamp 8", "lamp 9",
    "lamp 10", "lamp 11", "lamp 12",
];

fn vanity_light(get: &dyn Fn(&str) -> f64) -> Vec<Solid> {
    let s = Sizes {
        of: VANITY_LIGHT,
        get,
    };
    let (l, h, globe) = (s.v("length"), s.v("height"), s.v("globe"));
    let asked = s.v("lamps");
    // One lamp to 6" of bar unless told: 8 on a 48" bar, 6 on a 36".
    let n = if asked >= 0.5 {
        asked.round()
    } else {
        (l / 6.0).round()
    };
    let n = (n as usize).clamp(1, 12);
    let pitch = l / n as f64;
    let r = (globe / 2.0).min(pitch / 2.0 - 0.1);
    let mut b = Build::new();
    b.bx("bar", [-l / 2.0, 0.0, -h / 2.0], [l / 2.0, 1.0, h / 2.0]);
    for (i, lamp) in LAMPS.iter().enumerate().take(n) {
        let x = -l / 2.0 + pitch * (i as f64 + 0.5);
        b.cyl(lamp, Axis::Y, [x, 0.0], r, 1.0, 1.0 + globe);
    }
    b.0
}

const SCONCE: &[Size] = &[
    size("width", "Width", 5.0, 2.0, 18.0),
    size("height", "Height", 9.0, 3.0, 60.0),
    size("depth", "Projection from wall", 4.0, 1.0, 12.0),
];

fn sconce(get: &dyn Fn(&str) -> f64) -> Vec<Solid> {
    let s = Sizes { of: SCONCE, get };
    let (w, h, d) = (s.v("width"), s.v("height"), s.v("depth"));
    let mut b = Build::new();
    // A tall plate on the wall and a half-round shade on its middle.
    b.bx("plate", [-w * 0.3, 0.0, -h / 2.0], [w * 0.3, 0.75, h / 2.0]);
    let mut half = vec![p(-w / 2.0, 0.75)];
    half.extend(arc(p(0.0, 0.75), w / 2.0, d - 0.75, 0.0, 180.0, 16));
    b.ext("shade", Axis::Z, half, -h * 0.3, h * 0.3);
    b.0
}

const PENDANT: &[Size] = &[
    size("diameter", "Diameter", 14.0, 3.0, 60.0),
    size("height", "Shade height", 10.0, 2.0, 36.0),
    size(
        "drop",
        "Drop from ceiling to its underside",
        42.0,
        6.0,
        120.0,
    ),
];

fn pendant(get: &dyn Fn(&str) -> f64) -> Vec<Solid> {
    let s = Sizes { of: PENDANT, get };
    let (r, drop) = (s.v("diameter") / 2.0, s.v("drop"));
    let h = s.v("height").min(drop - 2.0);
    let top = -(drop - h);
    let mut b = Build::new();
    b.cyl("canopy", Axis::Z, [0.0, 0.0], 2.5_f64.min(r), -1.0, 0.0);
    b.cyl("stem", Axis::Z, [0.0, 0.0], 0.25, top, -1.0);
    // The shade: a drum with a shoulder and a neck, so it reads as a dome from the side.
    b.cyl("shade", Axis::Z, [0.0, 0.0], r * 0.35, top - h * 0.15, top);
    b.cyl(
        "shade",
        Axis::Z,
        [0.0, 0.0],
        r * 0.75,
        top - h * 0.4,
        top - h * 0.15,
    );
    b.cyl("shade", Axis::Z, [0.0, 0.0], r, -drop, top - h * 0.4);
    b.0
}

// ---------------------------------------------------------------------------------------
// Casework
// ---------------------------------------------------------------------------------------

const BASE_CABINET: &[Size] = &[
    size("width", "Width", 36.0, 9.0, 120.0),
    size("depth", "Depth", 24.0, 12.0, 36.0),
    size("height", "Height to counter top", 34.5, 24.0, 42.0),
    size("doors", "Doors (0: by width)", 0.0, 0.0, 4.0),
    size("splash", "Backsplash height (0 none)", 4.0, 0.0, 24.0),
];

fn base_cabinet(get: &dyn Fn(&str) -> f64) -> Vec<Solid> {
    let s = Sizes {
        of: BASE_CABINET,
        get,
    };
    let (w, d, h, splash) = (s.v("width"), s.v("depth"), s.v("height"), s.v("splash"));
    let hw = w / 2.0;
    let (kick, top) = (4.0, 1.5);
    let mut b = Build::new();
    b.bx("toe kick", [-hw, 0.0, 0.0], [hw, d - 3.0, kick]);
    cabinet(
        &mut b,
        w,
        d,
        kick,
        h - top,
        door_count(s.v("doors"), w),
        h - top - 8.0,
    );
    b.bx("counter", [-hw, 0.0, h - top], [hw, d + 1.0, h]);
    b.bx("backsplash", [-hw, 0.0, h], [hw, 0.75, h + splash]);
    b.0
}

const WALL_CABINET: &[Size] = &[
    size("width", "Width", 30.0, 9.0, 120.0),
    size("height", "Height", 30.0, 12.0, 48.0),
    size("depth", "Depth", 12.0, 6.0, 24.0),
    size("doors", "Doors (0: by width)", 0.0, 0.0, 4.0),
];

fn wall_cabinet(get: &dyn Fn(&str) -> f64) -> Vec<Solid> {
    let s = Sizes {
        of: WALL_CABINET,
        get,
    };
    let (w, h, d) = (s.v("width"), s.v("height"), s.v("depth"));
    let mut b = Build::new();
    cabinet(&mut b, w, d, 0.0, h, door_count(s.v("doors"), w), 2.0);
    b.0
}

const TALL_CABINET: &[Size] = &[
    size("width", "Width", 24.0, 9.0, 48.0),
    size("depth", "Depth", 24.0, 12.0, 36.0),
    size("height", "Height", 84.0, 48.0, 120.0),
    size("doors", "Doors (0: by width)", 0.0, 0.0, 4.0),
];

fn tall_cabinet(get: &dyn Fn(&str) -> f64) -> Vec<Solid> {
    let s = Sizes {
        of: TALL_CABINET,
        get,
    };
    let (w, d, h) = (s.v("width"), s.v("depth"), s.v("height"));
    let mut b = Build::new();
    b.bx("toe kick", [-w / 2.0, 0.0, 0.0], [w / 2.0, d - 3.0, 4.0]);
    cabinet(&mut b, w, d, 4.0, h, door_count(s.v("doors"), w), 38.0);
    b.0
}

const COUNTER: &[Size] = &[
    size("length", "Length", 48.0, 12.0, 240.0),
    size("depth", "Depth", 22.0, 10.0, 48.0),
    size("thickness", "Thickness", 1.5, 0.5, 6.0),
    size("apron", "Apron height (0 none)", 4.0, 0.0, 12.0),
    size("splash", "Backsplash height (0 none)", 4.0, 0.0, 24.0),
];

fn counter(get: &dyn Fn(&str) -> f64) -> Vec<Solid> {
    let s = Sizes { of: COUNTER, get };
    let (l, d, t) = (s.v("length"), s.v("depth"), s.v("thickness"));
    let (apron, splash) = (s.v("apron"), s.v("splash"));
    let hl = l / 2.0;
    let mut b = Build::new();
    b.bx("counter", [-hl, 0.0, -t], [hl, d, 0.0]);
    b.bx("apron", [-hl, d - 1.5, -t - apron], [hl, d - 0.75, -t]);
    b.bx("backsplash", [-hl, 0.0, 0.0], [hl, 0.75, splash]);
    // It hangs off the wall on a bracket near each end.
    let reach = d - 3.0;
    let x = hl - (l * 0.1).clamp(1.0, 6.0);
    bracket(&mut b, "bracket 1", -x, -t, reach, reach * 0.7);
    bracket(&mut b, "bracket 2", x, -t, reach, reach * 0.7);
    b.0
}

// ---------------------------------------------------------------------------------------
// Furniture
// ---------------------------------------------------------------------------------------

const BANQUETTE: &[Size] = &[
    size("length", "Length", 60.0, 24.0, 360.0),
    size("depth", "Depth", 24.0, 16.0, 36.0),
    size("seat", "Seat height", 18.0, 14.0, 24.0),
    size("back", "Back height", 42.0, 28.0, 60.0),
];

fn banquette(get: &dyn Fn(&str) -> f64) -> Vec<Solid> {
    let s = Sizes { of: BANQUETTE, get };
    let (l, d, seat) = (s.v("length"), s.v("depth"), s.v("seat"));
    let back = s.v("back").max(seat + 6.0);
    let hl = l / 2.0;
    let mut b = Build::new();
    b.bx("base", [-hl, 1.0, 0.0], [hl, d - 3.5, 4.0]);
    b.bx("base", [-hl, 0.0, 4.0], [hl, d - 0.5, seat - 4.0]);
    b.bx("back", [-hl, 0.0, seat - 4.0], [hl, 1.5, back]);
    // The cushions in section: the seat's with a rolled front, the back's leaning.
    b.ext(
        "seat",
        Axis::X,
        rounded(p(1.5, seat - 4.0), p(d, seat), 1.25),
        -hl,
        hl,
    );
    let lean = vec![
        p(1.5, seat),
        p(6.0, seat),
        p(4.6, back - 1.6),
        p(4.1, back - 0.7),
        p(3.3, back - 0.3),
        p(1.5, back - 0.3),
    ];
    b.ext("back cushion", Axis::X, lean, -hl, hl);
    b.0
}

const TABLE: &[Size] = &[
    size("width", "Width (diameter if round)", 48.0, 12.0, 144.0),
    size("depth", "Depth", 30.0, 12.0, 72.0),
    size("height", "Height", 30.0, 12.0, 44.0),
    size("round", "Round (0 or 1)", 0.0, 0.0, 1.0),
];

fn table(get: &dyn Fn(&str) -> f64) -> Vec<Solid> {
    let s = Sizes { of: TABLE, get };
    let (w, d, h) = (s.v("width"), s.v("depth"), s.v("height"));
    let top = 1.25;
    let mut b = Build::new();
    if s.on("round") {
        let r = w / 2.0;
        b.cyl("top", Axis::Z, [0.0, r], r, h - top, h);
        b.cyl(
            "column",
            Axis::Z,
            [0.0, r],
            (r * 0.12).clamp(1.25, 3.0),
            1.5,
            h - top,
        );
        b.cyl("foot", Axis::Z, [0.0, r], r * 0.6, 0.0, 1.5);
        return b.0;
    }
    let hw = w / 2.0;
    b.bx("top", [-hw, 0.0, h - top], [hw, d, h]);
    // A leg in from each corner and an apron between each pair.
    let (leg, inset, rail) = (2.25, 1.5, 3.5);
    let (x0, x1) = (-hw + inset, hw - inset);
    let (y0, y1) = (inset, d - inset);
    let zt = h - top;
    for (part, x, y) in [
        ("leg 1", x0, y0),
        ("leg 2", x1 - leg, y0),
        ("leg 3", x1 - leg, y1 - leg),
        ("leg 4", x0, y1 - leg),
    ] {
        b.bx(part, [x, y, 0.0], [x + leg, y + leg, zt]);
    }
    let zr = (zt - rail).max(0.0);
    b.bx("apron", [x0 + leg, y0 + 0.5, zr], [x1 - leg, y0 + 1.25, zt]);
    b.bx("apron", [x0 + leg, y1 - 1.25, zr], [x1 - leg, y1 - 0.5, zt]);
    b.bx("apron", [x0 + 0.5, y0 + leg, zr], [x0 + 1.25, y1 - leg, zt]);
    b.bx("apron", [x1 - 1.25, y0 + leg, zr], [x1 - 0.5, y1 - leg, zt]);
    b.0
}

const CHAIR: &[Size] = &[
    size("width", "Width", 18.0, 14.0, 30.0),
    size("depth", "Depth", 20.0, 14.0, 30.0),
    size("seat", "Seat height", 18.0, 12.0, 32.0),
    size("back", "Back height", 34.0, 24.0, 48.0),
];

fn chair(get: &dyn Fn(&str) -> f64) -> Vec<Solid> {
    let s = Sizes { of: CHAIR, get };
    let (w, d, seat) = (s.v("width"), s.v("depth"), s.v("seat"));
    let back = s.v("back").max(seat + 8.0);
    let hw = w / 2.0;
    let leg = 1.5;
    let mut b = Build::new();
    // The back legs run up to carry the back; the front legs stop under the seat.
    b.bx("leg 1", [-hw, 0.0, 0.0], [-hw + leg, leg, back]);
    b.bx("leg 2", [hw - leg, 0.0, 0.0], [hw, leg, back]);
    b.bx(
        "leg 3",
        [-hw + 0.5, d - leg - 1.0, 0.0],
        [-hw + 0.5 + leg, d - 1.0, seat - 2.0],
    );
    b.bx(
        "leg 4",
        [hw - 0.5 - leg, d - leg - 1.0, 0.0],
        [hw - 0.5, d - 1.0, seat - 2.0],
    );
    b.ext(
        "seat",
        Axis::Z,
        rounded(p(-hw, 0.25), p(hw, d), 2.0),
        seat - 2.0,
        seat,
    );
    // The back rest, leaning a little, between the legs.
    let rest = vec![
        p(0.25, seat + 5.0),
        p(1.25, seat + 5.0),
        p(0.9, back),
        p(0.0, back),
    ];
    b.ext("back", Axis::X, rest, -hw + leg, hw - leg);
    b.0
}

// ---------------------------------------------------------------------------------------
// The list
// ---------------------------------------------------------------------------------------

/// What a light's mounting height is called on a dimension: it is set out to its junction box.
const J_BOX: &str = "J. BOX O.C.";

/// What makes an entry's solids from its sizes.
type SolidsFn = fn(&dyn Fn(&str) -> f64) -> Vec<Solid>;

#[allow(clippy::too_many_arguments)]
const fn make(
    key: &'static str,
    name: &'static str,
    group: Group,
    sizes: &'static [Size],
    reference: Reference,
    height: f64,
    code: &'static str,
    dim_note: &'static str,
    solids: SolidsFn,
) -> Entry {
    Entry {
        key,
        name,
        group,
        sizes,
        reference,
        height,
        code,
        dim_note,
        solids,
    }
}

static ENTRIES: [Entry; 22] = [
    make(
        "toilet",
        "Toilet",
        Group::Plumbing,
        TOILET,
        Reference::Floor,
        0.0,
        "P",
        "",
        toilet,
    ),
    make(
        "lavatory",
        "Lavatory",
        Group::Plumbing,
        LAVATORY,
        Reference::Top,
        34.0,
        "P",
        "",
        lavatory,
    ),
    make(
        "urinal",
        "Urinal",
        Group::Plumbing,
        URINAL,
        Reference::Bottom,
        // Its rim 17" above the floor, the most the accessibility standard allows.
        17.0 - URINAL_LIP,
        "P",
        "",
        urinal,
    ),
    make(
        "grab_bar",
        "Grab bar",
        Group::Accessories,
        GRAB_BAR,
        Reference::Center,
        34.5,
        "HW",
        "",
        grab_bar,
    ),
    make(
        "mirror",
        "Mirror",
        Group::Accessories,
        MIRROR,
        Reference::Bottom,
        40.0,
        "GL",
        "",
        mirror,
    ),
    make(
        "vanity_light",
        "Vanity light",
        Group::Lighting,
        VANITY_LIGHT,
        Reference::Center,
        90.0,
        "D",
        J_BOX,
        vanity_light,
    ),
    make(
        "sconce",
        "Sconce",
        Group::Lighting,
        SCONCE,
        Reference::Center,
        74.0,
        "D",
        J_BOX,
        sconce,
    ),
    make(
        "pendant",
        "Pendant",
        Group::Lighting,
        PENDANT,
        Reference::Top,
        108.0,
        "D",
        "",
        pendant,
    ),
    make(
        "towel_bar",
        "Towel bar",
        Group::Accessories,
        TOWEL_BAR,
        Reference::Center,
        48.0,
        "HW",
        "",
        towel_bar,
    ),
    make(
        "paper_holder",
        "Paper holder",
        Group::Accessories,
        PAPER_HOLDER,
        Reference::Bottom,
        18.0,
        "HW",
        "",
        paper_holder,
    ),
    make(
        "soap_dispenser",
        "Soap dispenser",
        Group::Accessories,
        SOAP_DISPENSER,
        Reference::Bottom,
        39.0,
        "HW",
        "",
        soap_dispenser,
    ),
    make(
        "hand_dryer",
        "Hand dryer",
        Group::Accessories,
        HAND_DRYER,
        Reference::Bottom,
        36.0,
        "HW",
        "",
        hand_dryer,
    ),
    make(
        "hook",
        "Coat hook",
        Group::Accessories,
        HOOK,
        Reference::Center,
        48.0,
        "HW",
        "",
        hook,
    ),
    make(
        "changing_station",
        "Changing station",
        Group::Accessories,
        CHANGING_STATION,
        Reference::Bottom,
        28.0,
        "ACC",
        "",
        changing_station,
    ),
    make(
        "shelf",
        "Shelf",
        Group::Accessories,
        SHELF,
        Reference::Top,
        48.0,
        "HW",
        "",
        shelf,
    ),
    make(
        "base_cabinet",
        "Base cabinet",
        Group::Casework,
        BASE_CABINET,
        Reference::Floor,
        0.0,
        "MW",
        "",
        base_cabinet,
    ),
    make(
        "wall_cabinet",
        "Wall cabinet",
        Group::Casework,
        WALL_CABINET,
        Reference::Bottom,
        54.0,
        "MW",
        "",
        wall_cabinet,
    ),
    make(
        "tall_cabinet",
        "Tall cabinet",
        Group::Casework,
        TALL_CABINET,
        Reference::Floor,
        0.0,
        "MW",
        "",
        tall_cabinet,
    ),
    make(
        "counter",
        "Counter",
        Group::Casework,
        COUNTER,
        Reference::Top,
        34.0,
        "MW",
        "",
        counter,
    ),
    make(
        "banquette",
        "Banquette",
        Group::Furniture,
        BANQUETTE,
        Reference::Floor,
        0.0,
        "MW",
        "",
        banquette,
    ),
    make(
        "table",
        "Table",
        Group::Furniture,
        TABLE,
        Reference::Floor,
        0.0,
        "",
        "",
        table,
    ),
    make(
        "chair",
        "Chair",
        Group::Furniture,
        CHAIR,
        Reference::Floor,
        0.0,
        "",
        "",
        chair,
    ),
];

#[cfg(test)]
#[path = "entries_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "entries_review_tests.rs"]
mod tests_review;
