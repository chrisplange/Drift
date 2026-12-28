//! Formulas on pasted walls, openings and offsets (#605): kept where the drawing's variables
//! give the size copied, else unlinked with the size kept and a message, so a paste never
//! blocks later variable changes nor lets a same-named variable resize the copy silently.

use drift_core::{Kind, OffsetId, OpeningId, WallId};

use super::*;
use crate::editor::Pointer;
use crate::tools::{Input, Modifiers, ToolKind};

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

/// A wall drawn with the wall tool through `pts`.
fn run(ed: &mut Editor, pts: &[DVec2]) -> WallId {
    let mut tool = ToolKind::Wall.create();
    for at in pts {
        let mut p = Pointer::new(*at, 5.0);
        let options = drift_geom::SnapOptions {
            tolerance: 5.0,
            grid: None,
            from: None,
        };
        p.snap = ed.index.snap(*at, options, |_| false);
        tool.handle(Input::Hover(p), ed);
        tool.handle(Input::Click(p, Modifiers::default()), ed);
    }
    tool.handle(Input::Finish, ed);
    ed.doc.walls().map(|(id, _)| id).max().expect("a wall")
}

fn editor() -> Editor {
    let mut ed = Editor::default();
    ed.prefs.auto_relations = false;
    ed.prefs.wall_thickness = 100.0;
    ed
}

/// A 4 m wall with a 900 door in it.
fn door() -> (Editor, WallId, OpeningId) {
    let mut ed = editor();
    let w = run(&mut ed, &[v(0.0, 0.0), v(4000.0, 0.0)]);
    ed.prefs.opening.family = "door.single".into();
    ed.prefs.opening.width = 900.0;
    ed.prefs.opening.leaf = 800.0;
    let o = ed.place_opening(w, 0, 1000.0).expect("a door");
    (ed, w, o)
}

/// A 40 × 30 rectangle offset 2 outward.
fn offset() -> (Editor, OffsetId) {
    let mut ed = editor();
    ed.doc.begin();
    let c = [v(0.0, 0.0), v(40.0, 0.0), v(40.0, 30.0), v(0.0, 30.0)].map(|p| ed.doc.add_point(p));
    let l: Vec<EntityId> = (0..4)
        .map(|n| ed.doc.add_line(c[n], c[(n + 1) % 4]).unwrap())
        .collect();
    ed.commit("Rectangle");
    let x = ed.offset(l[0], 2.0, v(20.0, -5.0)).unwrap();
    (ed, x)
}

fn copy_all(ed: &mut Editor) -> String {
    ed.select_all();
    ed.copy_selection().expect("something to copy")
}

/// What a formula's thing measures, and its formula, on the newest of its kind.
#[derive(Clone, Copy)]
enum What {
    Width,
    Thickness,
    Height,
    Sill,
    Distance,
}

fn newest(ed: &Editor, what: What) -> (f64, Option<String>) {
    match what {
        What::Width => {
            let (_, o) = ed.doc.openings().max_by_key(|(id, _)| *id).unwrap();
            (o.width, o.width_expr.clone())
        }
        What::Thickness => {
            let (_, w) = ed.doc.walls().max_by_key(|(id, _)| *id).unwrap();
            (w.thickness, w.thickness_expr.clone())
        }
        What::Height => {
            let (_, w) = ed.doc.walls().max_by_key(|(id, _)| *id).unwrap();
            let h = w.height.clone().unwrap();
            (h.value, h.expr)
        }
        What::Sill => {
            let (_, o) = ed.doc.openings().max_by_key(|(id, _)| *id).unwrap();
            let s = o.sill.clone().unwrap();
            (s.value, s.expr)
        }
        What::Distance => {
            let (_, o) = ed.doc.offsets().max_by_key(|(id, _)| *id).unwrap();
            (o.distance, o.distance_expr.clone())
        }
    }
}

/// A drawing with `what` set to the formula `x` (= `size`), copied whole.
fn copied(what: What, size: f64) -> (Editor, String) {
    let mut ed = match what {
        What::Width | What::Thickness | What::Height | What::Sill => {
            let (mut ed, w, o) = door();
            ed.add_variable("x", &size.to_string(), Kind::Length)
                .unwrap();
            match what {
                What::Width => ed.set_opening_width(o, "x").unwrap(),
                What::Height => ed.set_wall_height(&[w], "x").unwrap(),
                What::Sill => ed.set_opening_sill(&[o], "x").unwrap(),
                _ => ed.set_wall_thickness(&[w], "x").unwrap(),
            }
            ed
        }
        What::Distance => {
            let (mut ed, x) = offset();
            ed.add_variable("x", &size.to_string(), Kind::Length)
                .unwrap();
            ed.set_offset_distance(&[x], "x").unwrap();
            ed
        }
    };
    assert_eq!(newest(&ed, what), (size, Some("x".into())));
    let text = copy_all(&mut ed);
    (ed, text)
}

const CASES: [(What, f64, f64); 5] = [
    (What::Width, 1000.0, 600.0),
    (What::Thickness, 150.0, 200.0),
    (What::Height, 2700.0, 2400.0),
    (What::Sill, 900.0, 600.0),
    (What::Distance, 3.0, 5.0),
];

#[test]
fn a_formula_whose_variable_is_missing_keeps_its_size_unlinked() {
    for (what, size, _) in CASES {
        let (_, text) = copied(what, size);
        let mut to = editor();
        to.paste(&text, None).unwrap();
        assert_eq!(newest(&to, what), (size, None));
        let info = to.out.info.clone().unwrap_or_default();
        assert!(info.contains("`x`"), "{info}");
        // Variables can still be added and changed.
        let u = to.add_variable("unrelated", "5", Kind::Length).unwrap();
        to.set_variable(u, "6").unwrap();
        assert_eq!(newest(&to, what), (size, None));
    }
}

#[test]
fn a_formula_whose_name_is_taken_keeps_its_size_unlinked() {
    for (what, size, other) in CASES {
        let (_, text) = copied(what, size);
        let mut to = editor();
        let x = to
            .add_variable("x", &other.to_string(), Kind::Length)
            .unwrap();
        to.out.info = None;
        to.paste(&text, None).unwrap();
        assert_eq!(newest(&to, what), (size, None));
        assert!(to.out.info.as_deref().is_some_and(|i| i.contains("`x`")));
        // Neither another variable nor that one resizes the copy.
        to.add_variable("unrelated", "5", Kind::Length).unwrap();
        to.set_variable(x, &(other + 1.0).to_string()).unwrap();
        assert_eq!(newest(&to, what), (size, None));
    }
}

#[test]
fn a_formula_whose_variable_gives_the_same_size_stays_linked() {
    for (what, size, other) in CASES {
        // Within the drawing it was copied from…
        let (mut ed, text) = copied(what, size);
        ed.out.info = None;
        ed.paste(&text, Some(v(0.0, 5000.0))).unwrap();
        assert_eq!(newest(&ed, what), (size, Some("x".into())));
        assert_eq!(ed.out.info, None);
        let x = ed.doc.variables().next().map(|(id, _)| id).unwrap();
        ed.set_variable(x, &other.to_string()).unwrap();
        assert_eq!(newest(&ed, what), (other, Some("x".into())));
        // …and in another with the same value.
        let mut to = editor();
        to.add_variable("x", &size.to_string(), Kind::Length)
            .unwrap();
        to.paste(&text, None).unwrap();
        assert_eq!(newest(&to, what), (size, Some("x".into())));
    }
}

/// #606: a pasted dimension keeps its value and drops its formula, as SolidWorks does (the
/// copy is a dimension of its own); Array and Mirror keep theirs.
#[test]
fn a_pasted_dimension_keeps_its_value_and_drops_its_formula() {
    let mut ed = editor();
    ed.doc.begin();
    let (a, b) = (
        ed.doc.add_point(v(0.0, 0.0)),
        ed.doc.add_point(v(30.0, 0.0)),
    );
    ed.doc.add_line(a, b).unwrap();
    let d = ed
        .doc
        .add_constraint(Constraint::Distance { a, b, value: 30.0 })
        .unwrap();
    ed.commit("Line");
    let w = ed.add_variable("w", "30", Kind::Length).unwrap();
    ed.set_dimension_text(d, "w").unwrap();
    let text = copy_all(&mut ed);
    ed.paste(&text, Some(v(0.0, 50.0))).unwrap();
    let (copy, _) = ed.doc.constraints().max_by_key(|(id, _)| *id).unwrap();
    assert_ne!(copy, d);
    assert_eq!(ed.doc.expression(copy), None);
    ed.set_variable(w, "40").unwrap();
    assert_eq!(ed.doc.constraint(d).unwrap().value(), Some(40.0));
    assert_eq!(ed.doc.constraint(copy).unwrap().value(), Some(30.0));
}
