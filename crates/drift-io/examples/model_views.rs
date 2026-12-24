//! Draw a 3D model's views without a window: `cargo run --release -p drift-io --example
//! model_views -- part.stl out.svg` (or `out.drift`), with every side. Prints what each took.

use drift_io::model::{Faces, Ink, Lens, Mesh, Options, Seen, Shot, Side, Solid, views};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let (Some(from), Some(to)) = (args.next(), args.next()) else {
        return Err("usage: model_views <in.stl|in.obj> <out.svg|out.drift>".into());
    };
    let started = std::time::Instant::now();
    let mesh = Mesh::read(&from, &std::fs::read(&from)?)?;
    eprintln!(
        "read {} triangles, {:?}",
        mesh.triangles.len(),
        started.elapsed()
    );
    let mut options = Options::new(&from);
    for side in Side::ALL {
        let started = std::time::Instant::now();
        options.sides = [side].into();
        let set = views(&mesh, &options)?;
        eprintln!(
            "{side:?}: {} curves, {:?}",
            set.curve_count(),
            started.elapsed()
        );
    }
    options.sides = Side::ALL.into();
    let set = views(&mesh, &options)?;
    // What the dialog does as the pointer first goes over its preview, and at each change after.
    let started = std::time::Instant::now();
    let faces = Faces::new(&mesh);
    let found = started.elapsed();
    let seen = Seen::new(&mesh, &faces, &set, set.bounds().size().x / 1200.0);
    let looked = started.elapsed() - found;
    let count = seen.targets().count();
    eprintln!("faces: {found:?}, seen in the views: {looked:?} ({count} to click)");
    // And the model in 3D, at each frame it is turned.
    let started = std::time::Instant::now();
    let solid = Solid::new(&mesh, &faces);
    let ready = started.elapsed();
    let lens = Lens {
        camera: Side::Isometric.camera(),
        px: 320.0 / solid.radius(),
        middle: drift_core::DVec2::splat(320.0),
        size: [640, 640],
    };
    let shot = Shot::new(&mesh, &faces, &solid, &lens);
    let shaded = started.elapsed() - ready;
    let lines = shot.lines(&mesh, &solid, &lens).len();
    let all = started.elapsed() - ready;
    eprintln!("in 3D: {ready:?}, then {shaded:?} a frame, {all:?} with {lines} lines");
    for note in &set.notes {
        eprintln!("{note}");
    }
    let out = if to.ends_with(".drift") {
        let mut doc = drift_core::Document::new();
        doc.begin();
        drift_io::model::add_to_document(&mut doc, &set, drift_core::DVec2::ZERO, 2.0);
        doc.commit("Import");
        drift_io::save(&doc, &Default::default())
    } else {
        svg(&set)
    };
    std::fs::write(to, out)?;
    Ok(())
}

fn svg(set: &drift_io::model::ViewSet) -> String {
    use drift_core::Shape;
    let b = set.bounds();
    let (w, h) = (b.size().x + 20.0, b.size().y + 20.0);
    let mut out = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' viewBox='{} {} {w} {h}' width='{}'>\
         <rect x='{0}' y='{1}' width='100%' height='100%' fill='white'/>\
         <g transform='scale(1 -1)' fill='none' stroke='black'>",
        b.min.x - 10.0,
        -b.max.y - 10.0,
        w * 2.0
    );
    for v in &set.views {
        for (s, ink) in &v.shapes {
            let look = match ink {
                Ink::Cut => "stroke-width='0.9' stroke='#b00'",
                Ink::Visible => "stroke-width='0.5'",
                Ink::Hidden => "stroke-width='0.3' stroke-dasharray='2 1'",
            };
            let (c, u, v, from, sweep) = match *s {
                Shape::Line { a, b } => {
                    out += &format!("<path {look} d='M{} {}L{} {}'/>", a.x, a.y, b.x, b.y);
                    continue;
                }
                Shape::Circle { center, radius } => {
                    let u = drift_core::DVec2::new(radius, 0.0);
                    (center, u, u.perp(), 0.0, std::f64::consts::TAU)
                }
                Shape::Arc {
                    center,
                    radius,
                    start,
                    sweep,
                } => {
                    let u = drift_core::DVec2::new(radius, 0.0);
                    (center, u, u.perp(), start, sweep)
                }
                Shape::Ellipse {
                    center,
                    major,
                    minor,
                    start,
                    sweep,
                } => (
                    center,
                    major,
                    major.perp().normalize() * minor,
                    start,
                    sweep,
                ),
                _ => continue,
            };
            let points: Vec<String> = (0..=48)
                .map(|i| {
                    let (sin, cos) = (from + sweep * f64::from(i) / 48.0).sin_cos();
                    let p = c + u * cos + v * sin;
                    format!("{} {}", p.x, p.y)
                })
                .collect();
            out += &format!("<path {look} d='M{}'/>", points.join("L"));
        }
    }
    out + "</g></svg>"
}
