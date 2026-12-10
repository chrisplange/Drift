//! Generic lighting in plan: ceiling lights, a fan, wall sconces and lamps. Ceiling
//! fixtures and free-standing lamps are based at their centre; a sconce at the middle of
//! its back, on the wall, facing down into the room.
//!
//! Each is one parametric block ([`par`](super::par)) with its sizes as types, like the
//! furniture: a linear light or a track of any length is a value typed on a copy. What a
//! value can't change is how much is drawn, so a track has three heads and a fan four
//! blades whatever their size.

use super::furniture::{Size, family};
use super::par::{Par, pt, value};
use super::{Category, Entry, Pen, inches};

/// A recessed downlight Diameter across: the opening and its trim ring.
fn downlight() -> Par {
    let r = value(0) / 2.0;
    let mut s = Par::new();
    s.circle(pt(0.0, 0.0), r);
    s.pen(Pen::Thin);
    s.circle(pt(0.0, 0.0), r - 0.75);
    s
}

/// A surface ceiling light Diameter across: its edge and a cross through the centre.
fn ceiling_light() -> Par {
    let r = value(0) / 2.0;
    let mut s = Par::new();
    s.circle(pt(0.0, 0.0), r);
    s.pen(Pen::Thin);
    s.line(pt(-r, 0.0), pt(r, 0.0));
    s.line(pt(0.0, -r), pt(0.0, r));
    s
}

/// A pendant Diameter across: the shade and the canopy it hangs from.
fn pendant() -> Par {
    let r = value(0) / 2.0;
    let mut s = Par::new();
    s.circle(pt(0.0, 0.0), r);
    s.pen(Pen::Thin);
    s.circle(pt(0.0, 0.0), 1.0);
    s
}

/// A wall sconce Width across: a half round standing off the wall by half its width.
fn sconce() -> Par {
    let r = value(0) / 2.0;
    let mut s = Par::new();
    s.line(pt(-r, 0.0), pt(r, 0.0));
    s.arc(pt(0.0, 0.0), r, 180.0, 180.0);
    s
}

/// A linear light Length × Width, centred, with its lamp line.
fn linear() -> Par {
    let (length, width) = (value(0), value(1));
    let mut s = Par::new();
    s.rect(-length / 2.0, -width / 2.0, length / 2.0, width / 2.0);
    s.pen(Pen::Thin);
    s.line(pt(-length / 2.0, 0.0), pt(length / 2.0, 0.0));
    s
}

/// A track Length long, centred, with `heads` heads spread evenly along it.
fn track(heads: usize) -> Par {
    let length = value(0);
    let mut s = Par::new();
    s.rect(-length / 2.0, -0.75, length / 2.0, 0.75);
    for k in 0..heads {
        let x = -length / 2.0 + length * ((k as f64 + 0.5) / heads as f64);
        s.circle(pt(x, 0.0), 2.25);
    }
    s
}

/// A ceiling fan Diameter across its blades (their sweep is the hidden circle), with
/// `blades` blades round a light.
fn fan(blades: usize) -> Par {
    let r = value(0) / 2.0;
    let mut s = Par::new();
    s.circle(pt(0.0, 0.0), 5.0);
    // One blade along +X: narrow at the hub, wider at its tip.
    let mut blade = Par::new();
    blade.polyline(&[
        pt(6.0, -2.0),
        pt(r - 1.0, -3.0),
        pt(r - 1.0, 3.0),
        pt(6.0, 2.0),
        pt(6.0, -2.0),
    ]);
    for k in 0..blades {
        let phi = 45.0 + 360.0 * k as f64 / blades as f64;
        s.place(&blade, pt(0.0, 0.0), phi);
    }
    s.pen(Pen::Thin);
    s.circle(pt(0.0, 0.0), 3.5);
    s.pen(Pen::Hidden);
    s.circle(pt(0.0, 0.0), r);
    s
}

/// A floor lamp Diameter across its shade, over its base and pole.
fn floor_lamp() -> Par {
    let r = value(0) / 2.0;
    let mut s = Par::new();
    s.circle(pt(0.0, 0.0), r);
    s.pen(Pen::Thin);
    s.circle(pt(0.0, 0.0), 5.0);
    s.circle(pt(0.0, 0.0), 0.75);
    // Opaque, as it stands on the floor: the shade, the base and the pole.
    s.paper(pt(0.0, r / 2.0 + 2.5));
    s.paper(pt(0.0, 3.0));
    s.paper(pt(0.0, 0.0));
    s
}

/// A table lamp Diameter across its shade, marked with a small diagonal cross.
fn table_lamp() -> Par {
    let d = value(0);
    let a = d / 5.0;
    let mut s = Par::new();
    s.circle(pt(0.0, 0.0), d / 2.0);
    s.pen(Pen::Thin);
    s.line(pt(-a, -a), pt(a, a));
    s.line(pt(-a, a), pt(a, -a));
    // Opaque, over the table it stands on (clear of the cross).
    s.paper(pt(0.0, d * 0.35));
    s
}

pub fn entries() -> Vec<Entry> {
    let c = Category::Lighting;
    let mut v = Vec::new();
    const DIAMETER: [&str; 1] = ["Diameter"];
    // (Fixtures are sized in millimetres where they are metric.)
    let mm = |v: f64| format!("{v} mm");
    let round = |sizes: &[f64], metric: &[f64]| -> Vec<Size> {
        sizes
            .iter()
            .map(|&d| Size::new(inches(d), inches(d), &[d], (d, d)))
            .chain(
                metric
                    .iter()
                    .map(|&d| Size::metric(mm(d), mm(d), &[d], (d, d))),
            )
            .collect()
    };
    family(
        &mut v,
        c,
        "Recessed Downlight",
        "Recessed Downlight",
        &downlight(),
        &DIAMETER,
        round(&[4.0, 6.0], &[100.0, 150.0]),
    );
    family(
        &mut v,
        c,
        "Ceiling Light",
        "Ceiling Light",
        &ceiling_light(),
        &DIAMETER,
        round(&[12.0, 16.0], &[300.0, 400.0]),
    );
    family(
        &mut v,
        c,
        "Pendant",
        "Pendant",
        &pendant(),
        &DIAMETER,
        round(&[12.0, 18.0, 24.0], &[300.0, 450.0, 600.0]),
    );
    family(
        &mut v,
        c,
        "Wall Sconce",
        "Wall Sconce",
        &sconce(),
        &["Width"],
        [6.0, 12.0]
            .map(|w| Size::new(inches(w), inches(w), &[w], (w, w / 2.0)))
            .into_iter()
            .chain([150.0, 300.0].map(|w| Size::metric(mm(w), mm(w), &[w], (w, w / 2.0))))
            .collect(),
    );
    family(
        &mut v,
        c,
        "Linear Light",
        "Linear Light",
        &linear(),
        &["Length", "Width"],
        [24.0, 48.0, 96.0]
            .map(|l| Size::new(inches(l), inches(l), &[l, 4.0], (l, 4.0)))
            .into_iter()
            .chain(
                [600.0, 1200.0, 2400.0]
                    .map(|l| Size::metric(mm(l), mm(l), &[l, 100.0], (l, 100.0))),
            )
            .collect(),
    );
    family(
        &mut v,
        c,
        "Track Light",
        "Track Light – 3 Heads",
        &track(3),
        &["Length"],
        [48.0, 96.0]
            .map(|l| Size::new(format!("3 Heads {}", inches(l)), inches(l), &[l], (l, 4.5)))
            .into_iter()
            .chain(
                [1200.0, 2400.0].map(|l| {
                    Size::metric(format!("3 Heads {}", mm(l)), mm(l), &[l], (l, 4.5 * 25.4))
                }),
            )
            .collect(),
    );
    family(
        &mut v,
        c,
        "Ceiling Fan with Light",
        "Ceiling Fan with Light",
        &fan(4),
        &DIAMETER,
        round(&[42.0, 52.0, 60.0], &[1070.0, 1320.0, 1520.0]),
    );
    family(
        &mut v,
        c,
        "Floor Lamp",
        "Floor Lamp",
        &floor_lamp(),
        &DIAMETER,
        round(&[16.0, 20.0], &[400.0, 500.0]),
    );
    family(
        &mut v,
        c,
        "Table Lamp",
        "Table Lamp",
        &table_lamp(),
        &DIAMETER,
        round(&[12.0, 16.0], &[300.0, 400.0]),
    );
    v
}
