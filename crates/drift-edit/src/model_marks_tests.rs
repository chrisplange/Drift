//! The model that comes back from Blender, at the marks of the plan it was made from: cut where
//! each mark is, looking its way, and drawn again in place as the model or a mark changes.

use drift_core::{
    Annotation, AnnotationId, Arm, Constraint, DVec2, DVec3, Document, MarkSet, ModelCurve,
    ModelInk, ModelSource, ModelView, Shape,
};
use drift_io::model::test_models::{boxed, obj, obj_text};
use drift_io::model::{Mesh, Model, ModelFile, is_model};
use drift_io::test_plan;

use crate::editor::Editor;
use crate::model_views::ModelReport;

const P: fn(f64, f64) -> DVec2 = DVec2::new;
const M: fn(f64, f64, f64) -> DVec3 = DVec3::new;

/// How far anything may be from where the plan has it (mm).
const NEAR: f64 = 1.0;

fn section(a: DVec2, via: &[DVec2], b: DVec2, label: &str) -> Annotation {
    Annotation::Section {
        a,
        b,
        via: via.to_vec(),
        label: label.into(),
        sheet: String::new(),
        flip: false,
        view: None,
        set: MarkSet::default(),
    }
}

fn elevation(at: DVec2, angles: &[f64]) -> Annotation {
    let arm = |k: usize| Arm {
        angle: angles[k],
        label: (k + 1).to_string(),
        sheet: String::new(),
        view: None,
        port: None,
        range: None,
    };
    Annotation::Elevation {
        at,
        angle: angles[0],
        label: "1".into(),
        sheet: String::new(),
        view: None,
        more: (1..angles.len()).map(arm).collect(),
        set: MarkSet::default(),
    }
}

/// A drawing with only these marks.
fn marked(marks: Vec<Annotation>) -> (Editor, Vec<AnnotationId>) {
    let mut doc = Document::new();
    doc.begin();
    let ids = marks.into_iter().map(|a| doc.add_annotation(a).unwrap());
    let ids = ids.collect();
    doc.commit("Mark");
    (Editor::new(doc), ids)
}

fn file(sum: &[u8]) -> ModelFile {
    ModelFile::new("Plan.drift-model.obj", sum)
}

/// Draw it at the marks: what was foretold is what is done, in one step.
#[track_caller]
fn update(ed: &mut Editor, model: &Model, sum: &[u8]) -> ModelReport {
    let before = ed.doc.clone();
    let planned = ed.plan_at_marks(model, &file(sum)).unwrap();
    assert_eq!(ed.doc, before);
    let report = ed.update_at_marks(model, &file(sum)).unwrap();
    assert_eq!(report, planned);
    let after = ed.doc.clone();
    assert!(ed.undo());
    assert_eq!(ed.doc, before);
    assert!(ed.redo());
    assert_eq!(ed.doc, after);
    assert_eq!(ed.marks_behind(file(sum).hash), None);
    let (saved, _) = drift_io::load(&drift_io::save(&ed.doc, &Default::default())).unwrap();
    assert_eq!(saved.models().count(), 1);
    report
}

fn source(ed: &Editor) -> &ModelSource {
    ed.doc.models().next().unwrap().1
}

/// The view a way of a mark points at.
fn view_of(ed: &Editor, mark: AnnotationId, arm: usize) -> &ModelView {
    let (to, _) = ed.doc.annotation(mark).unwrap().links()[arm];
    let views = &source(ed).views;
    views.iter().find(|v| v.view == to && to.is_some()).unwrap()
}

/// Its curves of an ink as the drawing has them, by across and up: `origin` is where 0 across is
/// in the drawing's own coordinates along the way the view runs.
fn boxes(ed: &Editor, v: &ModelView, ink: ModelInk, run: DVec2) -> Vec<[f64; 4]> {
    let s = source(ed);
    let middle = s.middle * s.unit_mm;
    let off = P(run.dot(middle.truncate()), middle.z) - v.at;
    let of = |c: &&ModelCurve| c.ink == ink;
    let there = v.curves.iter().filter(of).map(|c| {
        let b = ed.doc.shape(c.id.unwrap()).unwrap().bounds();
        let (lo, hi) = (b.min + off, b.max + off);
        [lo.x, lo.y, hi.x, hi.y]
    });
    there.collect()
}

/// Whether there is a line from one place to another.
fn has(boxes: &[[f64; 4]], want: [f64; 4]) -> bool {
    let near = |b: &[f64; 4]| b.iter().zip(want).all(|(a, b)| (a - b).abs() <= NEAR);
    boxes.iter().any(near)
}

/// The outlines of the pieces a section cuts, each its box, across and up.
fn cut_pieces(ed: &Editor, v: &ModelView, run: DVec2) -> Vec<[f64; 4]> {
    cut_pieces_of(ed, v, run, "")
}

/// Those of the parts whose names start so.
fn cut_pieces_of(ed: &Editor, v: &ModelView, run: DVec2, name: &str) -> Vec<[f64; 4]> {
    let names = &source(ed).parts;
    let named = |k: &u32| names[*k as usize].starts_with(name);
    let own = |h: &&drift_core::ModelHatch| {
        let mut around = h.boundary.iter().map(|k| &v.curves[*k as usize].origin);
        names.is_empty() || around.all(|o| o.parts.iter().any(named))
    };
    let cut = boxes(ed, v, ModelInk::Cut, run);
    let first = v.curves.iter().position(|c| c.ink == ModelInk::Cut);
    let place = |k: &u32| {
        let of = &v.curves[..*k as usize];
        let n = of.iter().filter(|c| c.ink == ModelInk::Cut).count();
        first.map(|_| cut[n]).unwrap()
    };
    let around = |h: &drift_core::ModelHatch| {
        assert!(h.fill.is_some_and(|f| ed.doc.fill(f).is_some()), "hatched");
        let all = h.boundary.iter().map(place);
        all.reduce(|a, b| {
            [
                a[0].min(b[0]),
                a[1].min(b[1]),
                a[2].max(b[2]),
                a[3].max(b[3]),
            ]
        })
        .unwrap()
    };
    v.hatches.iter().filter(own).map(around).collect()
}

/// The issue's own test: the plan, the model of it that came back, and the section at its mark.
#[test]
fn the_section_at_a_mark_cuts_the_wall_with_its_opening_where_the_plan_has_it() {
    assert!(is_model("Plan.drift-model.obj"));
    let model = Model::read_beside("Plan.drift-model.obj", test_plan::MODEL).unwrap();
    let mut ed = Editor::new(test_plan::plan());
    let marks: Vec<AnnotationId> = ed.doc.annotations().map(|(id, _)| id).collect();
    assert!(ed.marks_behind(file(b"1").hash).is_some());
    let plan = ed.bounds();
    let report = update(&mut ed, &model, b"1");
    // Section A, straight across the house at y = 1000 and looking up the page: through the
    // outer walls, and the wall between the rooms at its door, which goes from 500 to 1300.
    let a = view_of(&ed, marks[0], 0);
    let pieces = cut_pieces_of(&ed, a, DVec2::X, "Walls");
    let height = 2400.0;
    for (what, want) in [
        ("the left wall", [-100.0, 0.0, 100.0, height]),
        ("the right wall", [4900.0, 0.0, 5100.0, height]),
        ("the wall over the door", [2950.0, 2100.0, 3050.0, height]),
    ] {
        assert!(has(&pieces, want), "{what}: {pieces:?}");
    }
    assert_eq!(pieces.len(), 3, "{pieces:?}");
    // Behind them, the window in the far wall, and nothing of the front door at y = 0.
    let seen = boxes(&ed, a, ModelInk::Visible, DVec2::X);
    let (door, window) = (&ed.doc.openings().next().unwrap().1, 3800.0..4400.0);
    assert_eq!(door.width, 900.0);
    let edge = |x: f64| {
        let up = |b: &&[f64; 4]| (b[0] - x).abs() <= NEAR && (b[2] - x).abs() <= NEAR;
        seen.iter()
            .filter(up)
            .map(|b| (b[1], b[3]))
            .collect::<Vec<_>>()
    };
    // (From 600 along the wall from its corner at x = 5000: 4400 back to 3200, over the sill.)
    assert!(
        edge(window.end)
            .iter()
            .any(|(lo, hi)| *lo >= 900.0 - NEAR && *hi <= 2100.0 + NEAR),
        "{seen:?}"
    );
    assert!(
        edge(800.0).is_empty() && edge(1700.0).is_empty(),
        "{seen:?}"
    );
    // Its view is clear of the plan, round what it shows, and the mark reads it.
    let view = ed.doc.view(a.view.unwrap()).unwrap();
    assert_eq!(view.name, "Section A");
    assert!(view.crop().min.x > plan.max.x);
    for other in source(&ed).views.iter().filter(|v| v.view != a.view) {
        let other = ed.doc.view(other.view.unwrap()).unwrap().crop();
        let own = view.crop();
        assert!(own.max.x <= other.min.x || other.max.x <= own.min.x);
    }
    // The jogged one and one way of the elevation mark point at a view the plan has: that one is
    // not drawn over, and it says so.
    assert_eq!(source(&ed).views.len(), 2);
    let said = |mark: &str| {
        report
            .notes
            .iter()
            .any(|n| n.starts_with(mark) && n.contains("already"))
    };
    assert!(
        said("Section points at") && said("Elevation 2 points at"),
        "{:?}",
        report.notes
    );
    // The other way of that mark looks up the page from between the two buildings.
    let north = view_of(&ed, marks[2], 0);
    assert!(north.hatches.is_empty());
    let seen = boxes(&ed, north, ModelInk::Visible, DVec2::X);
    // (The house's corner, up to the eaves of the roof before it.)
    assert!(has(&seen, [-100.0, 0.0, -100.0, 2175.0]), "{seen:?}");
    // (The front door's jambs, from 800 to 1700.)
    let jamb = |x: f64| {
        seen.iter()
            .any(|b| (b[0] - x).abs() <= NEAR && (b[2] - x).abs() <= NEAR)
    };
    assert!(jamb(800.0) && jamb(1700.0));
}

/// The plan's jogged mark, pointed at nothing: through the house at x = 1500, and the studio at
/// x = 3500, looking left.
#[test]
fn a_jogged_section_is_cut_at_the_depth_of_each_stretch() {
    let model = Model::read_beside("Plan.drift-model.obj", test_plan::MODEL).unwrap();
    let mut ed = Editor::new(test_plan::plan());
    let mark = ed.doc.annotations().nth(1).unwrap().0;
    let mut a = ed.doc.annotation(mark).unwrap().clone();
    a.unlink(&|_| true);
    ed.doc.begin();
    ed.doc.set_annotation(mark, a).unwrap();
    ed.commit("Unlink");
    update(&mut ed, &model, b"1");
    let v = view_of(&ed, mark, 0);
    // (Looking left, the view runs up the page.)
    let pieces = cut_pieces_of(&ed, v, DVec2::Y, "Walls");
    for (what, want) in [
        // At x = 1500 the front wall is cut in its door, 800 to 1700.
        ("over the front door", [-100.0, 2100.0, 100.0, 2400.0]),
        ("the back wall", [3900.0, 0.0, 4100.0, 2400.0]),
        // The studio's front wall has a double door from 1000 to 2600, and at 3500 none.
        ("the studio's front", [-9125.0, 0.0, -8875.0, 2400.0]),
        ("the studio's back", [-4125.0, 0.0, -3875.0, 2400.0]),
    ] {
        assert!(has(&pieces, want), "{what}: {pieces:?}");
    }
    assert_eq!(pieces.len(), 4, "{pieces:?}");
}

/// A block 4 m long and 3 m high, with a step in its plan at x = 2 m.
fn block(depth: f64) -> Mesh {
    boxed(M(0.0, 0.0, 0.0), M(4.0, depth, 3.0))
}

#[test]
fn where_a_cut_jogs_inside_a_solid_there_is_no_line() {
    let line = |mark: Annotation, parts: &[(&str, &str, Mesh)]| {
        let (mut ed, ids) = marked(vec![mark]);
        let report = update(&mut ed, &obj(parts), b"1");
        let pieces = cut_pieces(&ed, view_of(&ed, ids[0], 0), DVec2::X);
        (ed, ids[0], pieces, report)
    };
    let jogged = || {
        let via = [P(2000.0, 500.0), P(2000.0, 1500.0)];
        section(P(-500.0, 500.0), &via, P(4500.0, 1500.0), "A")
    };
    // Cut on both sides: one piece, as if the cut were straight.
    let (ed, id, pieces, _) = line(jogged(), &[("Block", "", block(2.0))]);
    assert_eq!(pieces, [[0.0, 0.0, 4000.0, 3000.0]]);
    let v = view_of(&ed, id, 0);
    assert_eq!(v.curves.len(), 4);
    // Only as deep as 1 m, it is cut on the left of the jog alone, and ends there.
    let (ed, id, pieces, _) = line(jogged(), &[("Block", "", block(1.0))]);
    assert_eq!(pieces, [[0.0, 0.0, 2000.0, 3000.0]]);
    assert_eq!(view_of(&ed, id, 0).curves.len(), 4);
    // Two solids meet at the jog: each is a piece, with one line between.
    let parts = [
        ("Left", "", boxed(M(0.0, 0.0, 0.0), M(2.0, 1.0, 3.0))),
        ("Right", "", boxed(M(2.0, 1.0, 0.0), M(4.0, 2.0, 3.0))),
    ];
    let (ed, id, mut pieces, _) = line(jogged(), &parts);
    pieces.sort_by(|a, b| a[0].total_cmp(&b[0]));
    assert_eq!(
        pieces,
        [[0.0, 0.0, 2000.0, 3000.0], [2000.0, 0.0, 4000.0, 3000.0]]
    );
    assert_eq!(view_of(&ed, id, 0).curves.len(), 7);
    // Drawn from its other end, and so looking the other way, it is the same cut mirrored.
    let via = [P(2000.0, 1500.0), P(2000.0, 500.0)];
    let back = section(P(4500.0, 1500.0), &via, P(-500.0, 500.0), "A");
    let (mut ed, ids) = marked(vec![back]);
    update(&mut ed, &obj(&parts), b"1");
    let mut pieces = cut_pieces(&ed, view_of(&ed, ids[0], 0), DVec2::NEG_X);
    pieces.sort_by(|a, b| a[0].total_cmp(&b[0]));
    assert_eq!(
        pieces,
        [[-4000.0, 0.0, -2000.0, 3000.0], [-2000.0, 0.0, 0.0, 3000.0]]
    );
}

/// A jogged cut of many boxes is, on each side of each jog, what a straight one there is.
#[test]
fn each_side_of_a_jog_is_as_a_straight_cut_has_it() {
    let mut state = 7u64;
    let mut next = |most: u64| {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((state >> 33) % most) as f64 * 0.5
    };
    for round in 0..12 {
        let mut parts = Vec::new();
        for _ in 0..6 {
            let lo = M(next(12), next(12), next(4));
            let size = M(next(6) + 0.5, next(6) + 0.5, next(4) + 0.5);
            parts.push(boxed(lo, lo + size));
        }
        let names: Vec<String> = (0..parts.len()).map(|k| format!("Box {k}")).collect();
        let parts = names.iter().zip(parts).map(|(n, m)| (n.as_str(), "", m));
        let model = obj(&parts.collect::<Vec<_>>());
        // (Depths and a jog where no box has a side, so nothing is in two minds.)
        let (y0, y1, jog) = (2260.0, 3740.0, 3130.0);
        let straight = |y: f64| section(P(-900.0, y), &[], P(9900.0, y), "A");
        let via = [P(jog, y0), P(jog, y1)];
        let marks = vec![
            section(P(-900.0, y0), &via, P(9900.0, y1), "J"),
            straight(y0),
            straight(y1),
        ];
        let (mut ed, ids) = marked(marks);
        update(&mut ed, &model, b"1");
        // How much of each line across, by height and ink, is on each side of the jog.
        let lengths = |v: &ModelView, side: std::ops::Range<f64>| {
            let mut out: std::collections::BTreeMap<(bool, i64, i64), f64> = Default::default();
            for ink in [ModelInk::Cut, ModelInk::Visible] {
                for [x0, y0, x1, y1] in boxes(&ed, v, ink, DVec2::X) {
                    if (y1 - y0).abs() < NEAR {
                        let (a, b) = (x0.max(side.start), x1.min(side.end));
                        if b - a > NEAR {
                            *out.entry((ink == ModelInk::Cut, y0.round() as i64, 0))
                                .or_default() += b - a;
                        }
                    } else if side.contains(&x0) && (x0 - jog).abs() > NEAR {
                        let key = (ink == ModelInk::Cut, i64::MAX, x0.round() as i64);
                        *out.entry(key).or_default() += y1 - y0;
                    }
                }
            }
            out.into_iter()
                .map(|(k, l)| (k, l.round() as i64))
                .collect::<Vec<_>>()
        };
        let views: Vec<&ModelView> = ids.iter().map(|id| view_of(&ed, *id, 0)).collect();
        let (left, right) = (-1e5..jog, jog..1e5);
        assert_eq!(
            lengths(views[0], left.clone()),
            lengths(views[1], left),
            "{round}"
        );
        assert_eq!(
            lengths(views[0], right.clone()),
            lengths(views[2], right),
            "{round}"
        );
        // And everything cut is hatched.
        let area =
            |v: &ModelView| -> usize { v.hatches.iter().filter(|h| h.fill.is_some()).count() };
        assert!(area(views[0]) == views[0].hatches.len());
    }
}

/// A section shows what its line passes, and no more: cut off at its end, a wall ends there.
#[test]
fn a_section_ends_where_its_line_does() {
    let model = obj(&[
        ("Long", "Brick", boxed(M(0.0, 0.0, 0.0), M(4.0, 1.0, 3.0))),
        ("Behind", "", boxed(M(1.0, 3.0, 0.0), M(5.0, 4.0, 5.0))),
        ("Past", "", boxed(M(6.0, 0.0, 0.0), M(7.0, 1.0, 3.0))),
    ]);
    let (mut ed, ids) = marked(vec![section(P(-500.0, 500.0), &[], P(2500.0, 500.0), "A")]);
    let report = update(&mut ed, &model, b"1");
    assert!(report.notes.is_empty(), "{report:?}");
    let v = view_of(&ed, ids[0], 0);
    assert_eq!(cut_pieces(&ed, v, DVec2::X), [[0.0, 0.0, 2500.0, 3000.0]]);
    let seen = boxes(&ed, v, ModelInk::Visible, DVec2::X);
    // (What is hidden ends within a hair of what hides it.)
    let mut seen: Vec<_> = seen.iter().map(|b| b.map(f64::round)).collect();
    seen.sort_by(|a, b| a[0].total_cmp(&b[0]));
    assert_eq!(
        seen,
        [
            [1000.0, 3000.0, 1000.0, 5000.0],
            [1000.0, 5000.0, 2500.0, 5000.0]
        ]
    );
}

/// Lines that can't be cut along draw nothing, and are named.
#[test]
fn a_line_that_turns_back_or_slants_is_not_drawn() {
    let slants = section(P(-1.0, 500.0), &[P(1500.0, 500.0)], P(3000.0, 900.0), "S");
    let back = [
        P(3000.0, 500.0),
        P(3000.0, 700.0),
        P(1000.0, 700.0),
        P(1000.0, 900.0),
    ];
    let back = section(P(-1.0, 500.0), &back, P(5000.0, 900.0), "B");
    let away = section(P(-1.0, 5000.0), &[], P(5000.0, 5000.0), "C");
    let good = section(P(-1.0, 500.0), &[], P(5000.0, 500.0), "G");
    let (mut ed, ids) = marked(vec![slants, back, away, good]);
    let model = obj(&[("Block", "", block(1.0))]);
    let report = ed.update_at_marks(&model, &file(b"1")).unwrap();
    assert_eq!(source(&ed).views.len(), 1);
    assert_eq!(view_of(&ed, ids[3], 0).curves.len(), 4);
    for (name, why) in [
        ("Section S", "isn't square"),
        ("Section B", "back on itself"),
        ("Section C", "nothing of the model"),
    ] {
        let said = |n: &&String| n.starts_with(name) && n.contains(why);
        assert_eq!(
            report.notes.iter().filter(said).count(),
            1,
            "{:?}",
            report.notes
        );
        assert!(
            ed.doc
                .annotations()
                .take(3)
                .all(|(_, a)| a.view().is_none())
        );
    }
    // With only those, there is nothing to draw, and nothing is.
    let (mut ed, _) = marked(vec![section(P(0.0, 9e3), &[], P(1.0, 9e3), "C")]);
    let before = ed.doc.clone();
    assert!(ed.update_at_marks(&model, &file(b"1")).is_err());
    assert_eq!(ed.doc, before);
    let (mut ed, _) = marked(vec![]);
    assert_eq!(ed.marks_behind(1), None);
    assert!(ed.update_at_marks(&model, &file(b"1")).is_err());
}

/// A mark the file has nothing for is asked for once: again when it or the file is another, not
/// each time the drawing is opened.
#[test]
fn a_mark_that_gets_nothing_is_not_asked_for_again() {
    let slants = section(P(-1.0, 500.0), &[P(1500.0, 500.0)], P(3000.0, 900.0), "S");
    let across = |y: f64| section(P(-1.0, y), &[], P(5000.0, y), "G");
    let (mut ed, ids) = marked(vec![slants, across(500.0)]);
    let model = obj(&[("Block", "", block(1.0))]);
    let reopened = |ed: &Editor| {
        let (doc, _) = drift_io::load(&drift_io::save(&ed.doc, &Default::default())).unwrap();
        assert_eq!(doc, ed.doc);
        Editor::new(doc)
    };
    assert!(!ed.marks_undrawn());
    update(&mut ed, &model, b"1");
    let sum = file(b"1").hash;
    assert!(ed.marks_undrawn());
    assert_eq!(reopened(&ed).marks_behind(sum), None);
    assert!(ed.marks_behind(file(b"2").hash).is_some());
    // The one with a view is moved off the block: its view stays, and that is said once too.
    // (The other is set right, so there is something to draw.)
    set_mark(&mut ed, ids[1], |a| *a = with_view(across(9000.0), a));
    set_mark(&mut ed, ids[0], |a| *a = across(700.0));
    assert_eq!(ed.marks_behind(sum).unwrap().len(), 2);
    let report = update(&mut ed, &model, b"1");
    assert!(
        report.notes[0].contains("nothing of the model"),
        "{report:?}"
    );
    assert_eq!(source(&ed).undrawn.len(), 1);
    assert_eq!(reopened(&ed).marks_behind(sum), None);
    // Moved again, it is asked for.
    set_mark(&mut ed, ids[1], |a| *a = with_view(across(600.0), a));
    assert!(ed.marks_behind(sum).is_some());
    update(&mut ed, &model, b"1");
    assert!(!ed.marks_undrawn());
}

/// The views go clear of what is written and of what is on a layer that is off.
#[test]
fn a_new_view_is_clear_of_notes_texts_and_hidden_layers() {
    let model = obj(&[("Block", "", block(1.0))]);
    let left = |put: &dyn Fn(&mut Document)| {
        let (mut ed, ids) = marked(vec![section(P(-1.0, 500.0), &[], P(5000.0, 500.0), "A")]);
        ed.doc.begin();
        put(&mut ed.doc);
        ed.commit("Put");
        update(&mut ed, &model, b"1");
        let to = view_of(&ed, ids[0], 0).view.unwrap();
        ed.doc.view(to).unwrap().crop().min.x
    };
    assert!(left(&|_| ()) < 8000.0);
    let note = |at: DVec2, text: &str| Annotation::Note {
        text: text.into(),
        at,
        leaders: Vec::new(),
        style: Default::default(),
    };
    let small = left(&|doc| {
        doc.add_annotation(note(P(9000.0, 1250.0), "Brick"))
            .unwrap();
    });
    assert!(small > 9000.0, "{small}");
    // (3.5 mm capitals at 1 : 100, forty of them.)
    let wide = left(&|doc| {
        let style = drift_core::DraftStyle {
            scale: 100.0,
            ..doc.draft_style()
        };
        doc.set_draft_style(style);
        doc.add_annotation(note(P(9000.0, 0.0), &"M".repeat(40)))
            .unwrap();
    });
    assert!(wide > 9000.0 + 40.0 * 350.0 / 2.0, "{wide}");
    let hidden = |doc: &mut Document| {
        let off = doc.add_layer(drift_core::Layer {
            visible: false,
            ..drift_core::Layer::new("Survey")
        });
        let ends = [P(7000.0, 0.0), P(12000.0, 3000.0)].map(|p| doc.add_point(p));
        let line = doc.add_line(ends[0], ends[1]).unwrap();
        doc.set_entity_layer(line, off).unwrap();
    };
    assert!(left(&hidden) > 12000.0);
}

/// An elevation mark looks from where it stands: what is behind it isn't drawn, and what it
/// stands in is cut.
#[test]
fn an_elevation_looks_each_way_from_its_place() {
    let model = obj(&[
        ("North", "", boxed(M(0.0, 5.0, 0.0), M(4.0, 6.0, 3.0))),
        ("South", "", boxed(M(0.0, 0.0, 0.0), M(2.0, 1.0, 2.0))),
        ("East", "", boxed(M(7.0, 0.0, 0.0), M(8.0, 6.0, 4.0))),
    ]);
    let (mut ed, ids) = marked(vec![elevation(
        P(5000.0, 3000.0),
        &[90.0, 270.0, 0.0, 180.0],
    )]);
    update(&mut ed, &model, b"1");
    assert_eq!(source(&ed).views.len(), 4);
    let drawn =
        |arm: usize, run: DVec2| boxes(&ed, view_of(&ed, ids[0], arm), ModelInk::Visible, run);
    // North: that block whole. The one to the east is cut, being beside the mark.
    let north = view_of(&ed, ids[0], 0);
    assert_eq!(
        cut_pieces(&ed, north, DVec2::X),
        [[7000.0, 0.0, 8000.0, 4000.0]]
    );
    assert!(has(&drawn(0, DVec2::X), [0.0, 3000.0, 4000.0, 3000.0]));
    // South sees its own block, 2 m high, from the other side.
    let south = drawn(1, DVec2::NEG_X);
    assert!(has(&south, [-2000.0, 2000.0, 0.0, 2000.0]), "{south:?}");
    assert!(!south.iter().any(|b| (b[3] - 3000.0).abs() < NEAR));
    // East, that block alone and nothing cut.
    let east = view_of(&ed, ids[0], 2);
    assert!(east.hatches.is_empty() && east.curves.len() == 4);
    let names: Vec<_> = ed.doc.views().map(|(_, v)| v.name.clone()).collect();
    assert_eq!(
        names,
        ["Elevation 1", "Elevation 2", "Elevation 3", "Elevation 4"]
    );
}

/// A house of two walls and a floor, the right wall `wide` from the left one.
fn house(wide: f64) -> Model {
    obj(&[
        ("Left", "Brick", boxed(M(0.0, 0.0, 0.0), M(0.3, 4.0, 2.5))),
        (
            "Right",
            "Brick",
            boxed(M(wide, 0.0, 0.0), M(wide + 0.3, 4.0, 2.5)),
        ),
        (
            "Floor",
            "",
            boxed(M(0.0, 0.0, -0.2), M(wide + 0.3, 4.0, 0.0)),
        ),
    ])
}

/// The cut line at the left of a part, by its name.
fn left_of(ed: &Editor, v: &ModelView, part: &str) -> drift_core::EntityId {
    let k = source(ed).parts.iter().position(|p| p == part).unwrap() as u32;
    let upright = |c: &&ModelCurve| {
        c.ink == ModelInk::Cut && c.origin.parts == [k] && c.shape.bounds().size().x < 1e-6
    };
    let all = v.curves.iter().filter(upright);
    let first = all.min_by(|a, b| a.shape.bounds().min.x.total_cmp(&b.shape.bounds().min.x));
    first.unwrap().id.unwrap()
}

fn dimension(
    ed: &mut Editor,
    from: drift_core::EntityId,
    to: drift_core::EntityId,
) -> drift_core::ConstraintId {
    let point = ed.doc.get(from).unwrap().kind.points().next().unwrap();
    ed.doc.begin();
    let c = Constraint::PointLineDistance {
        point,
        line: to,
        value: 1.0,
    };
    let id = ed.doc.add_constraint(c).unwrap();
    ed.doc.set_driven(id, true).unwrap();
    assert!(ed.commit("Dimension"));
    id
}

fn set_mark(ed: &mut Editor, id: AnnotationId, change: impl FnOnce(&mut Annotation)) {
    let mut a = ed.doc.annotation(id).unwrap().clone();
    change(&mut a);
    ed.doc.begin();
    ed.doc.set_annotation(id, a).unwrap();
    ed.commit("Change mark");
}

#[test]
fn a_changed_model_and_a_moved_mark_are_drawn_in_place() {
    let across = |y: f64| section(P(-900.0, y), &[], P(9000.0, y), "A");
    let (mut ed, ids) = marked(vec![across(1000.0), elevation(P(2000.0, -3000.0), &[90.0])]);
    update(&mut ed, &house(5.0), b"1");
    let v = view_of(&ed, ids[0], 0).clone();
    let (left, right) = (left_of(&ed, &v, "Left"), left_of(&ed, &v, "Right"));
    let wide = dimension(&mut ed, left, right);
    let read = |ed: &Editor| (ed.dimension_value(wide).unwrap() * 1e3).round() / 1e3;
    assert_eq!(read(&ed), 4700.0);
    let views = ed.doc.views().count();
    // The right wall moves out: the same views, and the dimension reads it.
    let report = update(&mut ed, &house(6.0), b"2");
    assert_eq!(read(&ed), 5700.0);
    assert!(
        report.lost.is_empty() && report.dimensions_kept == 1,
        "{report:?}"
    );
    assert_eq!(
        report.reads,
        ["4700 mm \u{2192} 5700 mm in the Section A view"]
    );
    assert_eq!(ed.doc.views().count(), views);
    assert_eq!(
        (source(&ed).views.len(), source(&ed).hash),
        (2, file(b"2").hash)
    );
    // The mark moves along the house: what it cuts is alike, so all stays.
    set_mark(&mut ed, ids[0], |a| *a = with_view(across(2500.0), a));
    assert!(ed.marks_behind(file(b"2").hash).is_some());
    let report = update(&mut ed, &house(6.0), b"2");
    assert_eq!(
        (report.changed, report.added, report.gone),
        (0, 0, 0),
        "{report:?}"
    );
    assert_eq!(read(&ed), 5700.0);
    // Turned a quarter, it is another section: what was on the old one is named.
    set_mark(&mut ed, ids[0], |a| {
        let up = section(P(150.0, -500.0), &[], P(150.0, 5000.0), "A");
        *a = with_view(up, a);
    });
    let report = update(&mut ed, &house(6.0), b"2");
    assert_eq!(report.lost, ["The dimension 5700 mm in the Section A view"]);
    // (The left wall cut along its length, over the floor.)
    let pieces = cut_pieces(&ed, view_of(&ed, ids[0], 0), DVec2::Y);
    assert!(has(&pieces, [0.0, 0.0, 4000.0, 2500.0]), "{pieces:?}");
}

/// A mark in another place, pointing where the first does.
fn with_view(mut mark: Annotation, was: &Annotation) -> Annotation {
    let to = was.links()[0];
    for (view, port) in mark.links_mut() {
        (*view, *port) = to;
    }
    mark
}

#[test]
fn a_view_whose_mark_is_deleted_stays_and_that_is_said_once() {
    let mark = |y: f64, label: &str| section(P(-900.0, y), &[], P(9000.0, y), label);
    let (mut ed, ids) = marked(vec![mark(1000.0, "A"), mark(2000.0, "B")]);
    update(&mut ed, &house(5.0), b"1");
    let stays = view_of(&ed, ids[0], 0).clone();
    ed.doc.begin();
    ed.doc.remove_annotation(ids[0]);
    ed.commit("Delete mark");
    // (Deleting a mark isn't a reason to draw anything.)
    assert_eq!(ed.marks_behind(file(b"1").hash), None);
    let report = update(&mut ed, &house(6.0), b"2");
    assert_eq!(
        report.notes,
        ["The Section A view stays as it is: its mark was deleted"]
    );
    let now = source(&ed)
        .views
        .iter()
        .find(|v| v.view == stays.view)
        .unwrap();
    assert_eq!((&now.curves, now.at), (&stays.curves, stays.at));
    assert_eq!(update(&mut ed, &house(5.5), b"3").notes, [""; 0]);
    // A mark pointed at it has it for its own again.
    let view = stays.view;
    ed.doc.begin();
    let mut again = mark(3000.0, "D");
    *again.links_mut()[0].0 = view;
    let again = ed.doc.add_annotation(again).unwrap();
    ed.commit("Mark");
    let report = update(&mut ed, &house(5.5), b"3");
    assert!(report.changed > 0 && report.notes.is_empty(), "{report:?}");
    assert_eq!(view_of(&ed, again, 0).view, view);
}

#[test]
fn a_view_that_was_deleted_is_made_again_and_its_lines_kept() {
    let (mut ed, ids) = marked(vec![section(P(-900.0, 1e3), &[], P(9e3, 1e3), "A")]);
    update(&mut ed, &house(5.0), b"1");
    let was = view_of(&ed, ids[0], 0).clone();
    ed.doc.begin();
    ed.doc.remove_view(was.view.unwrap());
    ed.commit("Delete view");
    assert_eq!(ed.doc.annotation(ids[0]).unwrap().view(), None);
    // (Nothing has changed but that the mark points nowhere: that is as it was left.)
    let report = update(&mut ed, &house(5.0), b"2");
    assert!(report.is_nothing(), "{report:?}");
    let now = view_of(&ed, ids[0], 0);
    assert_eq!(now.curves, was.curves);
    // Its lines deleted as well, it is drawn afresh.
    let lines: Vec<_> = now.curves.iter().filter_map(|c| c.id).collect();
    let view = now.view.unwrap();
    ed.doc.begin();
    ed.doc.delete(lines);
    ed.doc.remove_view(view);
    ed.commit("Delete all of it");
    let report = update(&mut ed, &house(5.0), b"3");
    assert_eq!(report.added, was.curves.len());
}

/// What is drawn for the marks is no part of the plan: Blender isn't sent it.
#[test]
fn the_link_file_leaves_out_what_came_from_the_model() {
    let mut ed = Editor::new(test_plan::plan());
    let model = Model::read_beside("Plan.drift-model.obj", test_plan::MODEL).unwrap();
    let file_of = |ed: &Editor| drift_io::blender_link::link_file(&ed.doc, "Plan.drift");
    let before = file_of(&ed);
    update(&mut ed, &model, b"1");
    let after = file_of(&ed);
    let was = (&before.curves, &before.walls);
    assert_eq!((&after.curves, &after.walls), was);
    // Nor the second part of a line of it that was split, which its record knows nothing of.
    let line = |c: &&ModelCurve| c.shape.bounds().size().max_element() > 1000.0;
    let curve = source(&ed).curves().find(line).unwrap().id.unwrap();
    let middle = ed.doc.shape(curve).unwrap().bounds().center();
    let piece = ed.split_at(curve, middle).unwrap();
    assert!(source(&ed).curves().all(|c| c.id != Some(piece)));
    let after = file_of(&ed);
    assert_eq!((&after.curves, &after.walls), was);
    // What the user draws beside it is sent.
    let layer = ed.doc.get(curve).unwrap().layer;
    ed.doc.begin();
    let ends = [P(-9e4, 0.0), P(-9e4, 500.0)].map(|p| ed.doc.add_point(p));
    let own = ed.doc.add_line(ends[0], ends[1]).unwrap();
    ed.doc.set_entity_layer(own, layer).unwrap();
    ed.commit("Draw");
    assert_eq!(file_of(&ed).curves.len(), before.curves.len() + 1);
}

/// The text of a model as the add-on writes it.
#[test]
fn a_model_in_meters_is_where_the_drawing_has_it() {
    let head = "# Drift model 1\n# source: A.drift\n# unit: m\n# up: Z\n";
    let text = format!("{head}{}", obj_text(&[("Block", "", block(1.0))]));
    let model = Model::read_beside("A.drift-model.obj", text.as_bytes()).unwrap();
    let (mut ed, ids) = marked(vec![section(P(9e3, 500.0), &[], P(-9e3, 500.0), "A")]);
    update(&mut ed, &model, b"1");
    let v = view_of(&ed, ids[0], 0);
    assert_eq!(
        cut_pieces(&ed, v, DVec2::NEG_X),
        [[-4000.0, 0.0, 0.0, 3000.0]]
    );
    assert!(
        v.curves
            .iter()
            .all(|c| matches!(c.shape, Shape::Line { .. }))
    );
}

/// An elevation mark with a range sees what is in it and no more: nothing to either side of
/// it or further off, and what goes on past a side ends there. Changed, the view is behind.
#[test]
fn an_elevation_with_a_range_sees_no_more_than_that() {
    let model = obj(&[
        ("Near", "", boxed(M(0.0, 1.0, 0.0), M(4.0, 2.0, 3.0))),
        ("Far", "", boxed(M(0.0, 8.0, 0.0), M(4.0, 9.0, 5.0))),
        ("Side", "", boxed(M(6.0, 1.0, 0.0), M(7.0, 2.0, 3.0))),
    ]);
    let (mut ed, ids) = marked(vec![elevation(P(2000.0, -1000.0), &[90.0])]);
    update(&mut ed, &model, b"1");
    let seen = |ed: &Editor| {
        let all = boxes(ed, view_of(ed, ids[0], 0), ModelInk::Visible, DVec2::X);
        all.iter().map(|b| b.map(f64::round)).collect::<Vec<_>>()
    };
    // All there is on its side: the block behind over the near one, and the one beside.
    let all = seen(&ed);
    assert!(has(&all, [0.0, 5000.0, 4000.0, 5000.0]), "{all:?}");
    assert!(has(&all, [6000.0, 3000.0, 7000.0, 3000.0]), "{all:?}");
    // From 2.5 m to its left to 2.5 m to its right, 5 m far: the near block alone, whole.
    let range = |left, right, depth| Some(drift_core::MarkRange { left, right, depth });
    set_mark(&mut ed, ids[0], |a| {
        a.set_range(0, range(-2500.0, 2500.0, 5000.0))
    });
    assert!(ed.marks_behind(file(b"1").hash).is_some());
    update(&mut ed, &model, b"1");
    let near = seen(&ed);
    assert!(has(&near, [0.0, 3000.0, 4000.0, 3000.0]), "{near:?}");
    assert!(
        near.iter().all(|b| b[2] <= 4000.0 && b[3] <= 3000.0),
        "{near:?}"
    );
    // No further right than 1 m: the block ends there, as at the end of a section's line.
    set_mark(&mut ed, ids[0], |a| {
        a.set_range(0, range(-2500.0, 1000.0, 5000.0))
    });
    update(&mut ed, &model, b"1");
    let cut_off = seen(&ed);
    assert!(has(&cut_off, [0.0, 3000.0, 3000.0, 3000.0]), "{cut_off:?}");
    assert!(cut_off.iter().all(|b| b[2] <= 3000.0), "{cut_off:?}");
    // No further than a metre, short of the near block: there is nothing to draw, and that
    // is said.
    set_mark(&mut ed, ids[0], |a| {
        a.set_range(0, range(-2500.0, 2500.0, 1000.0))
    });
    let none = ed.update_at_marks(&model, &file(b"1"));
    assert!(
        none.as_ref()
            .is_err_and(|why| why.contains("nothing of the model")),
        "{none:?}"
    );
}
