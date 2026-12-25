//! Views laid out, and put in a drawing.

use super::*;

#[test]
fn views_line_up_and_change_sides_with_the_projection_angle() {
    let mut o = Options::new("m.stl");
    let at = |o: &Options, side: Side| {
        let set = views(&plate(), o).unwrap();
        let v = set.views.iter().find(|v| v.side == side).unwrap();
        v.bounds.center()
    };
    assert_eq!(at(&o, Side::Front), DVec2::ZERO);
    let (top, right) = (at(&o, Side::Top), at(&o, Side::Right));
    assert!(top.x == 0.0 && top.y > 0.0 && right.y == 0.0 && right.x > 0.0);
    o.angle = Angle::First;
    let (top, right) = (at(&o, Side::Top), at(&o, Side::Right));
    assert!(top.x == 0.0 && top.y < 0.0 && right.y == 0.0 && right.x < 0.0);
    // No two views overlap, whichever are asked for.
    o.sides = Side::ALL.into();
    for angle in [Angle::First, Angle::Third] {
        o.angle = angle;
        let set = views(&plate(), &o).unwrap();
        for (i, a) in set.views.iter().enumerate() {
            for b in &set.views[..i] {
                let apart = a.bounds.min.x > b.bounds.max.x
                    || b.bounds.min.x > a.bounds.max.x
                    || a.bounds.min.y > b.bounds.max.y
                    || b.bounds.min.y > a.bounds.max.y;
                assert!(apart, "{angle:?}: {:?} over {:?}", a.side, b.side);
            }
        }
    }
}

#[test]
fn what_comes_in_is_curves_on_their_layers_hatched_with_a_view_each() {
    let mut o = Options::new("m.stl");
    o.sides.insert(Side::SectionFront);
    let set = views(&plate(), &o).unwrap();
    let mut doc = Document::new();
    doc.begin();
    let added = add_to_document(&mut doc, &set, DVec2::new(500.0, 0.0), 2.0);
    doc.commit("Import");
    assert!(added.report.notes.is_empty(), "{:?}", added.report.notes);
    assert_eq!(added.report.curves, set.curve_count());
    assert_eq!(added.views.len(), 5);
    let on = |name: &str| {
        let (id, layer) = doc.layers().find(|(_, l)| l.name == name).unwrap();
        let count = doc
            .iter()
            .filter(|(_, e)| e.layer == id && !e.kind.is_point())
            .count();
        (count, layer.line_type)
    };
    assert_eq!(on(CUT_LAYER), (8, LineType::Continuous));
    assert_eq!(on(HIDDEN_LAYER), (4, LineType::Hidden));
    assert_eq!(doc.fills().count(), 2);
    assert!(
        doc.fills()
            .all(|(_, f)| matches!(&f.kind, FillKind::Hatch(h) if h.pattern == "ANSI31"))
    );
    let front = doc.view(added.views[0]).unwrap();
    assert_eq!((front.title(), front.scale), ("Front", 2.0));
    assert_eq!(front.center, DVec2::new(500.0, 0.0));
}

#[test]
fn every_curve_of_a_view_comes_in_once_and_only_hatches_on_the_hatch_layer() {
    let mut o = Options::new("m.stl");
    o.sides = Side::ALL.into();
    for mesh in [
        plate(),
        boxed(DVec3::ZERO, DVec3::new(30.0, 20.0, 10.0)),
        shaft(&[(0.0, 10.0), (20.0, 6.0)], 40.0, 96),
        part(include_bytes!("../testdata/bracket.stl")),
        part(include_bytes!("../testdata/crossed_bores.stl")),
        part(include_bytes!("../testdata/slanted_bore.stl")),
    ] {
        placed_ok(&views(&mesh, &o).unwrap());
    }
}
