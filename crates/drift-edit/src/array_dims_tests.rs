//! The dimensions of arrays' rows (#874): what they measure in each way of sizing, set by
//! typing, moved, and kept or gone with their array.

use drift_core::arrays::place_at;
use drift_core::{Across, ArrayId, ArrayLayout, Kind, PropertyDim, Sizing};

use crate::array_dims::row_dimension;
use crate::arrays_tests::{array, near, one_step, row, set_layout, spacing, square, turn_by, v};
use crate::editor::Editor;
use crate::offsets::Gap;

fn by(count: f64, spacing: f64) -> Sizing {
    Sizing::Spacing {
        count: count.into(),
        spacing: spacing.into(),
    }
}

/// `sizing` along, and across it up.
fn grid(sizing: Sizing, clear: bool, across: Sizing) -> ArrayLayout {
    ArrayLayout::Linear {
        direction: 0.0.into(),
        sizing,
        clear,
        across: Some(Across {
            angle: 90.0.into(),
            sizing: across,
            clear: false,
        }),
    }
}

fn dimension(ed: &Editor, id: ArrayId, across: bool) -> Option<(PropertyDim, Gap)> {
    let q = ed.array_dimension(id, across)?;
    let d = *ed.doc.property_dim(q)?;
    Some((d, row_dimension(&ed.doc, &d)?))
}

#[test]
fn it_measures_what_the_row_is_sized_by() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    let id = array(&mut ed, &ids, grid(by(4.0, 30.0), false, by(3.0, 20.0)));
    for across in [false, true] {
        one_step(&mut ed, |ed| {
            assert!(ed.show_array_dimension(id, across, true))
        });
        assert!(!ed.show_array_dimension(id, across, true));
    }
    // Each on the side the other direction doesn't go, from the source's edge.
    let at = |g: Gap| (g.from, g.to, g.value);
    let (d, along) = dimension(&ed, id, false).unwrap();
    assert_eq!(at(along), (v(5.0, 0.0), v(35.0, 0.0), 30.0));
    assert!(along.label.y < 0.0 && d.out < 0.0);
    let (_, up) = dimension(&ed, id, true).unwrap();
    assert_eq!(at(up), (v(0.0, 5.0), v(0.0, 25.0), 20.0));
    assert!(up.label.x < 0.0);
    // A clear gap, from edge to edge.
    set_layout(&mut ed, id, grid(by(4.0, 12.0), true, by(3.0, 20.0)));
    let (_, gap) = dimension(&ed, id, false).unwrap();
    assert_eq!(at(gap), (v(10.0, 0.0), v(22.0, 0.0), 12.0));
    // A length, from the first to the last, and one filled.
    for sizing in [
        Sizing::Length {
            count: 4.0.into(),
            length: 90.0.into(),
        },
        Sizing::Fill {
            most: 35.0.into(),
            length: 90.0.into(),
        },
    ] {
        set_layout(&mut ed, id, grid(sizing, false, by(3.0, 20.0)));
        assert!(ed.array_row_is_length(id, false));
        let (_, whole) = dimension(&ed, id, false).unwrap();
        assert_eq!(at(whole), (v(5.0, 0.0), v(95.0, 0.0), 90.0));
    }
    // Backwards it reads as long as it is.
    set_layout(&mut ed, id, grid(by(4.0, -30.0), false, by(3.0, 20.0)));
    let (_, back) = dimension(&ed, id, false).unwrap();
    assert_eq!((back.to.x, back.value), (-25.0, 30.0));
}

#[test]
fn typing_into_it_sets_the_row() {
    let mut ed = Editor::default();
    let w = ed.add_variable("W", "25", Kind::Length).unwrap();
    let ids = square(&mut ed);
    let id = array(&mut ed, &ids, grid(by(4.0, 30.0), false, by(3.0, 20.0)));
    ed.show_array_dimension(id, false, true);
    ed.show_array_dimension(id, true, true);
    one_step(&mut ed, |ed| ed.set_array_row(id, false, "4 cm").unwrap());
    assert_eq!(spacing(&ed, id), 40.0);
    one_step(&mut ed, |ed| ed.set_array_row(id, true, "W * 2").unwrap());
    let amount = ed.array_row_amount(id, true).unwrap();
    assert_eq!(
        (amount.value, amount.expr.as_deref()),
        (50.0, Some("W * 2"))
    );
    one_step(&mut ed, |ed| ed.set_variable(w, "30").unwrap());
    assert_eq!(dimension(&ed, id, true).unwrap().1.value, 60.0);
    let before = ed.doc.clone();
    for bad in ["0", "nonsense", "45°"] {
        assert!(ed.set_array_row(id, false, bad).is_err(), "{bad}");
    }
    assert!(ed.doc == before);
}

/// Dragged, the label lands under the pointer and stays there as the row changes; it turns
/// with the array, and goes with the row or the array it is of.
#[test]
fn it_is_moved_and_goes_with_its_row() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    let id = array(&mut ed, &ids, grid(by(4.0, 30.0), false, by(3.0, 20.0)));
    ed.show_array_dimension(id, false, true);
    ed.show_array_dimension(id, true, true);
    let q = ed.array_dimension(id, false).unwrap();
    for to in [v(14.0, -25.0), v(80.0, 60.0), v(25.0, 3.0)] {
        one_step(&mut ed, |ed| {
            ed.doc.begin();
            ed.place_array_dimension(q, to);
            ed.commit("Move dimension");
        });
        let label = dimension(&ed, id, false).unwrap().1.label;
        assert!(near(&[label], &[to]), "{label} {to}");
    }
    ed.doc.begin();
    ed.place_array_dimension(q, v(20.0, -20.0));
    ed.commit("Move dimension");
    ed.selection = ed.array_pick_set(id);
    ed.selection.extend(&ids);
    turn_by(&mut ed, v(0.0, 0.0), 90.0);
    let turned = dimension(&ed, id, false).unwrap().1;
    assert!(near(&[turned.label], &[v(20.0, 20.0)]), "{}", turned.label);
    // Saved and opened, they are as they were.
    let text = drift_io::save(&ed.doc, &Default::default());
    let (doc, _) = drift_io::load(&text).unwrap();
    assert!(doc == ed.doc);
    // Its second direction gone, that one's dimension is; a ring has neither.
    one_step(&mut ed, |ed| set_layout(ed, id, row(4.0, 30.0)));
    assert!(ed.array_dimension(id, true).is_none() && ed.array_dimension(id, false).is_some());
    one_step(&mut ed, |ed| assert!(ed.detach_arrays(&[id])));
    assert_eq!(ed.doc.property_dims().count(), 0);
    ed.undo();
    assert_eq!(ed.doc.property_dims().count(), 1);
    one_step(&mut ed, |ed| {
        assert!(ed.show_array_dimension(id, false, false))
    });
    assert_eq!(ed.doc.property_dims().count(), 0);
}

/// With places left out it measures the row all the same, and hidden with its source.
#[test]
fn it_is_there_without_the_copies() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    let id = array(&mut ed, &ids, row(3.0, 30.0));
    ed.show_array_dimension(id, false, true);
    ed.leave_out(id, &[place_at(1, 0), place_at(2, 0)].into())
        .unwrap();
    assert_eq!(dimension(&ed, id, false).unwrap().1.to, v(35.0, 0.0));
    let layer = ed.add_layer("Hidden");
    ed.doc.begin();
    for c in &ids {
        ed.doc.set_entity_layer(*c, layer).unwrap();
    }
    ed.commit("Layer");
    let mut l = ed.doc.layer(layer).unwrap().clone();
    l.visible = false;
    ed.update_layer(layer, l);
    assert!(dimension(&ed, id, false).is_none());
}

/// A row that goes backwards reads as long as its spacing is, and typed into stays backwards;
/// an overlap says it is one.
#[test]
fn a_backwards_row_stays_backwards() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    let id = array(&mut ed, &ids, row(4.0, -30.0));
    ed.show_array_dimension(id, false, true);
    assert_eq!(dimension(&ed, id, false).unwrap().1.value, 30.0);
    assert_eq!(ed.array_row_amount(id, false).unwrap().value, 30.0);
    one_step(&mut ed, |ed| ed.set_array_row(id, false, "40").unwrap());
    assert_eq!(spacing(&ed, id), -40.0);
    ed.add_variable("W", "25", Kind::Length).unwrap();
    ed.set_array_row(id, false, "W * 2").unwrap();
    assert_eq!(spacing(&ed, id), -50.0);
    assert_eq!(dimension(&ed, id, false).unwrap().1.value, 50.0);

    set_layout(&mut ed, id, grid(by(4.0, -4.0), true, by(2.0, 20.0)));
    assert_eq!(dimension(&ed, id, false).unwrap().1.value, -4.0);
    ed.set_array_row(id, false, "3").unwrap();
    assert_eq!(spacing(&ed, id), 3.0);
}

fn around(count: f64, angle: f64) -> ArrayLayout {
    ArrayLayout::Circular {
        center: [(-20.0).into(), 5.0.into()],
        count: count.into(),
        angle: angle.into(),
    }
}

fn sweep(ed: &Editor, id: ArrayId) -> crate::array_dims::Sweep {
    let q = ed.array_dimension(id, false).expect("a dimension");
    crate::array_dims::ring_dimension(&ed.doc, ed.doc.property_dim(q).unwrap()).unwrap()
}

/// How many places a ring has, and the degrees it is over.
fn turn(ed: &Editor, id: ArrayId) -> (f64, f64) {
    match &ed.doc.array(id).unwrap().layout {
        ArrayLayout::Circular { count, angle, .. } => (count.value, angle.value),
        ArrayLayout::Linear { .. } => panic!("a row"),
    }
}

/// Part of the way round, a ring's dimension is its whole angle.
#[test]
fn a_rings_angle_is_dimensioned() {
    let mut ed = Editor::default();
    let w = ed.add_variable("A", "60", Kind::Angle).unwrap();
    let ids = square(&mut ed);
    let id = array(&mut ed, &ids, around(4.0, 90.0));
    assert!(ed.array_has_dimension(id, false) && !ed.array_has_dimension(id, true));
    one_step(&mut ed, |ed| {
        assert!(ed.show_array_dimension(id, false, true))
    });
    let s = sweep(&ed, id);
    // From the base point (5, 5), due right of the center, and off the source.
    assert_eq!(
        (s.center, s.from, s.sweep, s.value),
        (v(-20.0, 5.0), 0.0, 90.0, 90.0)
    );
    assert_eq!(s.start, Some(30.0));
    assert!(s.label.distance(s.center) > 30.0);
    one_step(&mut ed, |ed| ed.set_array_row(id, false, "120°").unwrap());
    assert_eq!(turn(&ed, id), (4.0, 120.0));
    one_step(&mut ed, |ed| ed.set_array_row(id, false, "A * 2").unwrap());
    assert_eq!(
        ed.array_row_amount(id, false).unwrap().expr.as_deref(),
        Some("A * 2")
    );
    one_step(&mut ed, |ed| ed.set_variable(w, "30").unwrap());
    assert_eq!(sweep(&ed, id).value, 60.0);
    // Clockwise it reads as wide as it is, and stays clockwise.
    set_layout(&mut ed, id, around(4.0, -90.0));
    assert_eq!((sweep(&ed, id).value, sweep(&ed, id).sweep), (90.0, -90.0));
    assert_eq!(ed.array_row_amount(id, false).unwrap().value, 90.0);
    ed.set_array_row(id, false, "45").unwrap();
    assert_eq!(turn(&ed, id), (4.0, -45.0));
    let before = ed.doc.clone();
    for bad in ["0", "nonsense", "4 mm"] {
        assert!(ed.set_array_row(id, false, bad).is_err(), "{bad}");
    }
    assert!(ed.doc == before);
}

/// Round the full circle it is the angle from each copy to the next, which sets the count.
#[test]
fn a_full_ring_is_dimensioned_from_copy_to_copy() {
    let mut ed = Editor::default();
    ed.add_variable("A", "60", Kind::Angle).unwrap();
    let ids = square(&mut ed);
    let id = array(&mut ed, &ids, around(6.0, 360.0));
    ed.show_array_dimension(id, false, true);
    assert_eq!(sweep(&ed, id).value, 60.0);
    one_step(&mut ed, |ed| ed.set_array_row(id, false, "45").unwrap());
    assert_eq!((turn(&ed, id), sweep(&ed, id).value), ((8.0, 360.0), 45.0));
    let before = ed.doc.clone();
    for bad in ["50", "0", "360", "A"] {
        assert!(ed.set_array_row(id, false, bad).is_err(), "{bad}");
    }
    ed.set_array_row(id, false, "45").unwrap();
    assert!(ed.doc == before);
    // Just as good in thirds of a degree.
    ed.set_array_row(id, false, "360/7").unwrap();
    assert_eq!(turn(&ed, id).0, 7.0);
}

/// A ring's dimension moves round and in and out, keeps to its array, and is saved; a row has
/// none, nor a ring of one.
#[test]
fn a_rings_dimension_is_moved_and_kept() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    let id = array(&mut ed, &ids, around(4.0, 120.0));
    ed.show_array_dimension(id, false, true);
    let q = ed.array_dimension(id, false).unwrap();
    let c = v(-20.0, 5.0);
    for (degrees, out, start) in [
        (30.0, 50.0, Some(30.0)),
        (100.0, 26.0, None),
        (60.0, 10.0, Some(20.0)),
    ] {
        let to = c + drift_core::DVec2::from_angle(f64::to_radians(degrees)) * out;
        one_step(&mut ed, |ed| {
            ed.doc.begin();
            ed.place_array_dimension(q, to);
            ed.commit("Move dimension");
        });
        let s = sweep(&ed, id);
        assert!(near(&[s.label], &[to]), "{} {to}", s.label);
        match (s.start, start) {
            (Some(a), Some(b)) => assert!((a - b).abs() < 1e-6, "{a} {b}"),
            (a, b) => assert_eq!(a, b),
        }
    }
    // Past an end, it is at that end.
    for (degrees, along) in [(130.0, 1.0), (-10.0, 0.0)] {
        ed.doc.begin();
        let way = drift_core::DVec2::from_angle(f64::to_radians(degrees));
        ed.place_array_dimension(q, c + way * 40.0);
        ed.commit("Move dimension");
        assert_eq!(ed.doc.property_dim(q).unwrap().along, along);
    }
    let text = drift_io::save(&ed.doc, &Default::default());
    let (doc, _) = drift_io::load(&text).unwrap();
    assert!(doc == ed.doc);
    one_step(&mut ed, |ed| set_layout(ed, id, row(4.0, 30.0)));
    assert_eq!(ed.doc.property_dims().count(), 0);
    ed.undo();
    set_layout(&mut ed, id, around(1.0, 120.0));
    assert!(!ed.array_has_dimension(id, false));
}

/// A full ring takes the angle it shows, whatever its count, and does nothing; so with a count
/// that comes to a hair under a whole number.
#[test]
fn a_full_ring_takes_the_angle_it_shows() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    let id = array(&mut ed, &ids, around(6.0, 360.0));
    ed.show_array_dimension(id, false, true);
    for n in 2..=60 {
        set_layout(&mut ed, id, around(f64::from(n), 360.0));
        let before = ed.doc.clone();
        let shown = ed.array_row_amount(id, false).unwrap().value;
        let text = ed.doc.units().format_angle(shown);
        ed.set_array_row(id, false, &text)
            .unwrap_or_else(|e| panic!("{n}: {text}: {e}"));
        assert!(ed.doc == before, "{n}: {text}");
    }
    ed.add_variable("W", "0.7", Kind::Number).unwrap();
    ed.add_variable("P", "0.1", Kind::Number).unwrap();
    let mut layout = around(6.0, 360.0);
    if let ArrayLayout::Circular { count, .. } = &mut layout {
        *count = ed.array_amount("W / P", Kind::Number).unwrap();
        assert!(count.value < 7.0);
    }
    set_layout(&mut ed, id, layout);
    let before = ed.doc.clone();
    ed.set_array_row(id, false, "360/7").unwrap();
    assert!(ed.doc == before, "the count keeps its expression");
    ed.set_array_row(id, false, "60").unwrap();
    assert_eq!(turn(&ed, id).0, 6.0);
}
