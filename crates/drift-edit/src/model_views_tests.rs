//! A changed model's views put in a drawing: what is on them follows what is still there, what is
//! lost is named, and what was done by hand is kept where the model lets it be.

use drift_core::{
    Anchor, Constraint, ConstraintId, DVec2, DVec3, DimNote, Document, EntityId, EntityKind,
    FillKind, Layer, Leader, ModelId, ModelSource, NoteStyle, Rgb, Shape, Sheet, SheetAnnotation,
    SheetId, SheetLeader, StyleOverride, Viewport,
};
use drift_io::model::test_models::{boxed, obj, plate, together};
use drift_io::model::{
    CUT_LAYER, Mesh, Model, ModelFile, Options, Redrawn, Side, VISIBLE_LAYER, add_to_document,
};

use crate::editor::Editor;
use crate::model_views::ModelReport;

const V: fn(f64, f64, f64) -> DVec3 = DVec3::new;
const P: fn(f64, f64) -> DVec2 = DVec2::new;

fn options(sides: &[Side]) -> Options {
    let mut o = Options::new("part.stl");
    o.sides = sides.iter().copied().collect();
    o
}

/// The views of a model brought in, each on a sheet.
fn imported(model: &Model, o: &Options) -> (Editor, ModelId, SheetId) {
    let set = model.views(o).unwrap();
    let mut ed = Editor::new(Document::new());
    ed.doc.begin();
    let sheet = ed.doc.add_sheet(Sheet::new("Sheet 1"));
    let added = add_to_document(&mut ed.doc, &set, DVec2::ZERO, 2.0);
    let file = ModelFile::new("C:\\Jobs\\part.stl", b"first");
    let id = model
        .remember(&mut ed.doc, &file, o, &set, (&added, DVec2::ZERO))
        .unwrap();
    let mut on = ed.doc.sheet(sheet).unwrap().clone();
    on.viewports = added
        .views
        .iter()
        .map(|v| Viewport::new(*v, ed.doc.view(*v).unwrap().center / 2.0))
        .collect();
    ed.doc.set_sheet(sheet, on);
    assert!(ed.commit_import("Import"));
    (ed, id, sheet)
}

fn redrawn(ed: &Editor, id: ModelId, model: &Model) -> Redrawn {
    let source = ed.doc.model(id).unwrap();
    let file = ModelFile::new("part.stl", b"second");
    model.redraw(source, &file, source.unit_mm).unwrap()
}

/// Update to `model`. What was foretold is what is done, and undoing and doing it again give
/// the same drawings.
#[track_caller]
fn update(ed: &mut Editor, id: ModelId, model: &Model) -> ModelReport {
    let to = redrawn(ed, id, model);
    let before = ed.doc.clone();
    let planned = ed.plan_model_update(id, &to).unwrap();
    assert_eq!(ed.doc, before, "a plan changes nothing");
    let steps = ed.history.undo_depth();
    let report = ed.update_model(id, &to).unwrap();
    assert_eq!(planned, report);
    assert_eq!(ed.history.undo_depth(), steps + 1);
    let source = ed.doc.model(id).unwrap();
    let held = |c: &drift_core::ModelCurve| c.id.is_some_and(|c| ed.doc.is_constant(c));
    assert!(!source.curves().any(held), "nothing stays fixed");
    let fresh = Editor::new(ed.doc.clone());
    assert_eq!(ed.analysis().dof, fresh.analysis().dof);
    let after = ed.doc.clone();
    assert!(ed.undo());
    assert_eq!(ed.doc, before, "undone");
    assert!(ed.redo());
    assert_eq!(ed.doc, after, "done again");
    // The file it makes opens as it is.
    let text = drift_io::save(&ed.doc, &Default::default());
    let (again, _) = drift_io::load(&text).unwrap();
    assert_eq!(drift_io::save(&again, &Default::default()), text);
    report
}

/// The curve of view `side` that is where this shape is, from the view's middle.
#[track_caller]
fn curve(ed: &Editor, id: ModelId, side: Side, there: Shape) -> EntityId {
    let source = ed.doc.model(id).unwrap();
    let v = source.views.iter().find(|v| v.side == side.key()).unwrap();
    let near = |s: &Shape| {
        let (a, b) = (s.bounds(), there.bounds());
        a.min.distance(b.min) + a.max.distance(b.max) < 1e-3
    };
    let c = v.curves.iter().find(|c| near(&c.shape));
    c.unwrap_or_else(|| panic!("no {there:?} in {:?}", v.curves))
        .id
        .unwrap()
}

fn upright(x: f64, low: f64, high: f64) -> Shape {
    Shape::Line {
        a: P(x, low),
        b: P(x, high),
    }
}

fn level(y: f64, left: f64, right: f64) -> Shape {
    Shape::Line {
        a: P(left, y),
        b: P(right, y),
    }
}

/// A distance between two parallel lines, only measured or driving.
fn across(ed: &mut Editor, a: EntityId, b: EntityId, driving: bool) -> ConstraintId {
    let Some(EntityKind::Line { a: p, .. }) = ed.doc.get(a).map(|e| e.kind) else {
        panic!("not a line");
    };
    let c = Constraint::PointLineDistance {
        point: p,
        line: b,
        value: 1.0,
    };
    let value = drift_solver::measure(&ed.doc, &c).unwrap();
    ed.doc.begin();
    let id = ed.doc.add_constraint(c.with_value(value)).unwrap();
    ed.doc.set_driven(id, !driving).unwrap();
    assert!(ed.commit("Dimension"));
    id
}

fn reads(ed: &Editor, id: ConstraintId) -> f64 {
    ed.dimension_value(id).unwrap()
}

#[track_caller]
fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-3, "{a}, not {b}");
}

/// A block with a tower on it, `long` and `high`.
fn stepped(long: f64, high: f64) -> Mesh {
    together(&[
        boxed(DVec3::ZERO, V(long, 40.0, 20.0)),
        boxed(V(10.0, 10.0, 20.0), V(40.0, 30.0, high)),
    ])
}

/// Every curve of the record is in the drawing, as recorded, and nothing else is on its layers.
#[track_caller]
fn as_recorded(ed: &Editor, id: ModelId) {
    let source: &ModelSource = ed.doc.model(id).unwrap();
    let mut count = 0;
    for v in &source.views {
        for c in v.curves.iter() {
            let shape = ed.doc.shape(c.id.unwrap()).unwrap();
            let (a, b) = (shape.bounds(), c.shape.bounds());
            let off = (a.min - v.at).distance(b.min) + (a.max - v.at).distance(b.max);
            assert!(off < 1e-2, "{}: {shape:?}, not {:?}", v.side, c.shape);
            count += 1;
        }
    }
    let curves = ed.doc.iter().filter(|(_, e)| !e.kind.is_point()).count();
    assert_eq!(curves, count);
}

#[test]
fn a_dimension_between_edges_that_are_still_there_reads_what_is_between_them_now() {
    let o = options(&[Side::Front, Side::Top, Side::Right, Side::Isometric]);
    let (mut ed, id, _) = imported(&Model::from(stepped(100.0, 50.0)), &o);
    // From the middle of the box: 100 × 50.
    let left = curve(&ed, id, Side::Front, upright(-50.0, -25.0, -5.0));
    let right = curve(&ed, id, Side::Front, upright(50.0, -25.0, -5.0));
    let tower = curve(&ed, id, Side::Front, upright(-10.0, -5.0, 25.0));
    let top = curve(&ed, id, Side::Front, level(25.0, -40.0, -10.0));
    let foot = curve(&ed, id, Side::Front, level(-25.0, -50.0, 50.0));
    let long = across(&mut ed, left, right, false);
    let high = across(&mut ed, foot, top, false);
    let to_tower = across(&mut ed, left, tower, false);
    near(reads(&ed, long), 100.0);
    let report = update(&mut ed, id, &Model::from(stepped(130.0, 50.0)));
    for line in [left, right, tower, top, foot] {
        assert!(ed.doc.contains(line));
    }
    near(reads(&ed, long), 130.0);
    near(reads(&ed, high), 50.0);
    near(reads(&ed, to_tower), 40.0);
    assert_eq!(report.reads, ["100 mm \u{2192} 130 mm in the Front view"]);
    assert_eq!((report.dimensions_kept, report.lost.len()), (3, 0));
    assert!(report.changed > 0 && report.gone == 0, "{report:?}");
    as_recorded(&ed, id);
    // Taken away, the tower takes with it what was to it, by name, and nothing else.
    let report = update(
        &mut ed,
        id,
        &Model::from(boxed(DVec3::ZERO, V(130.0, 40.0, 20.0))),
    );
    assert!(!ed.doc.contains(tower) && !ed.doc.contains(top));
    near(reads(&ed, long), 130.0);
    assert!(ed.doc.constraint(high).is_none() && ed.doc.constraint(to_tower).is_none());
    assert_eq!(
        report.lost,
        [
            "The dimension 50 mm in the Front view",
            "The dimension 40 mm in the Front view"
        ]
    );
    as_recorded(&ed, id);
}

#[test]
fn what_a_sheet_says_of_the_model_follows_it() {
    let o = options(&[Side::Front, Side::Top]);
    let (mut ed, id, sheet) = imported(&Model::from(stepped(100.0, 50.0)), &o);
    let left = curve(&ed, id, Side::Front, upright(-50.0, -25.0, -5.0));
    let right = curve(&ed, id, Side::Front, upright(50.0, -25.0, -5.0));
    let tower = curve(&ed, id, Side::Front, upright(-10.0, -5.0, 25.0));
    let points =
        |ed: &Editor, line| -> Vec<EntityId> { ed.doc.get(line).unwrap().kind.points().collect() };
    let port = ed.doc.sheet(sheet).unwrap().viewports[0].id.unwrap();
    let dimension = |a: EntityId, b: EntityId| SheetAnnotation::Dimension {
        port,
        measure: Constraint::HorizontalDistance { a, b, value: 1.0 },
        label: None,
        spot: None,
        note: DimNote::default(),
        look: StyleOverride::default(),
    };
    let note = |text: &str, line: EntityId| SheetAnnotation::Note {
        text: text.into(),
        at: P(50.0, 50.0),
        leaders: vec![SheetLeader {
            leader: Leader::to(Anchor::Curve {
                curve: line,
                t: 0.5,
            }),
            port: Some(port),
            host: None,
            spot: None,
        }],
        style: NoteStyle::default(),
        look: StyleOverride::default(),
        reads: None,
        keynote: None,
    };
    let (l, r, t) = (points(&ed, left), points(&ed, right), points(&ed, tower));
    ed.doc.begin();
    let mut add = |a| ed.doc.add_sheet_annotation(sheet, a).unwrap();
    let long = add(dimension(l[0], r[0]));
    let to_tower = add(dimension(l[0], t[0]));
    let side = add(note("Painted", right));
    let on_tower = add(note("Machined\nall round", tower));
    assert!(ed.commit("Annotate"));
    let ports = ed.doc.sheet(sheet).unwrap().viewports.clone();
    let paper = |ed: &Editor, line| {
        let sheet = ed.doc.sheet(sheet).unwrap();
        let port = &sheet.viewports[0];
        let view = ed.doc.view(port.view).unwrap();
        let p = ed.doc.shape(line).unwrap().bounds().center();
        port.at + (p - view.center) / view.scale
    };
    let before = paper(&ed, left);
    let report = update(
        &mut ed,
        id,
        &Model::from(boxed(DVec3::ZERO, V(130.0, 40.0, 20.0))),
    );
    let on = |ed: &Editor, a| ed.doc.sheet_annotation(sheet, a).cloned();
    let Some(SheetAnnotation::Dimension { measure, .. }) = on(&ed, long) else {
        panic!("the dimension went");
    };
    near(drift_solver::measure(&ed.doc, &measure).unwrap(), 130.0);
    assert!(on(&ed, to_tower).is_none());
    let Some(SheetAnnotation::Note { leaders, .. }) = on(&ed, side) else {
        panic!("the note went");
    };
    assert_eq!(leaders[0].leader.to.entity(), Some(right));
    assert_eq!(
        report.reads,
        ["100 mm \u{2192} 130 mm in the Front view, on Sheet 1"]
    );
    let lost: Vec<&str> = report.lost.iter().map(String::as_str).collect();
    assert!(
        lost.contains(&"The dimension 40 mm in the Front view, on Sheet 1"),
        "{lost:?}"
    );
    let note = lost.iter().find(|l| l.contains("Machined"));
    assert!(note.is_some_and(|n| n.contains("Sheet 1")), "{lost:?}");
    assert_ne!(on(&ed, on_tower), None, "its words are kept");
    // On the paper nothing moved: the frame shows more.
    let sheet = ed.doc.sheet(sheet).unwrap();
    assert_eq!(sheet.viewports.len(), ports.len());
    assert!(paper(&ed, left).distance(before) < 1e-6);
    let view = ed.doc.view(sheet.viewports[0].view).unwrap();
    assert!(view.crop().max.x > 80.0 && view.crop().min.x < -50.0);
}

#[test]
fn what_was_done_by_hand_is_kept_where_the_model_has_not_changed() {
    let o = options(&[Side::Front]);
    let (mut ed, id, _) = imported(&Model::from(stepped(100.0, 50.0)), &o);
    let right = curve(&ed, id, Side::Front, upright(50.0, -25.0, -5.0));
    let top = curve(&ed, id, Side::Front, level(25.0, -40.0, -10.0));
    let tower = curve(&ed, id, Side::Front, upright(-10.0, -5.0, 25.0));
    let edge = curve(&ed, id, Side::Front, upright(-40.0, -5.0, 25.0));
    ed.doc.begin();
    // One made red and put on another layer, one deleted, and a corner dragged off.
    let mine = ed.doc.add_layer(Layer::new("Mine"));
    ed.doc.set_entity_layer(right, mine).unwrap();
    let mut look = ed.doc.get(right).unwrap().appearance;
    look.color = Some(Rgb([200, 0, 0]));
    ed.doc.set_appearance(right, look).unwrap();
    ed.doc.delete([edge]);
    let corner = ed.doc.get(top).unwrap().kind.points().next().unwrap();
    let at = ed.doc.point(corner).unwrap();
    ed.doc.set_point(corner, at + P(0.0, 7.0)).unwrap();
    assert!(ed.commit("By hand"));
    let dragged = ed.doc.shape(top);
    // The block grows, and the tower is as it was.
    let report = update(&mut ed, id, &Model::from(stepped(130.0, 50.0)));
    let e = ed.doc.get(right).unwrap();
    assert_eq!(
        (e.layer, e.appearance.color),
        (mine, Some(Rgb([200, 0, 0])))
    );
    near(ed.doc.shape(right).unwrap().bounds().min.x, 80.0);
    assert_eq!(ed.doc.shape(top), dragged);
    assert!(!ed.doc.contains(edge));
    assert_eq!(
        (report.added, report.overwritten.len()),
        (0, 0),
        "{report:?}"
    );
    // Now the tower grows too: the model wins there, and the line is named.
    let report = update(&mut ed, id, &Model::from(stepped(130.0, 60.0)));
    near(ed.doc.shape(top).unwrap().bounds().min.y, 35.0);
    near(ed.doc.shape(top).unwrap().bounds().max.y, 35.0);
    let said = "A line changed by hand in the Front view is as the model has it";
    assert!(report.overwritten.iter().any(|o| o == said), "{report:?}");
    assert!(ed.doc.contains(tower));
    let source = ed.doc.model(id).unwrap();
    let count = source.views[0].curves.len();
    let there = |c: &&drift_core::ModelCurve| ed.doc.contains(c.id.unwrap());
    let there = source.curves().filter(there).count();
    assert_eq!(there, count - 1, "what was deleted stays so");
}

#[test]
fn a_view_moved_in_the_drawing_is_updated_there_and_a_turned_one_is_left() {
    let o = options(&[Side::Front, Side::Top, Side::Right]);
    let (mut ed, id, _) = imported(&Model::from(stepped(100.0, 50.0)), &o);
    let ids = |ed: &Editor, k: usize| -> Vec<EntityId> {
        let v = &ed.doc.model(id).unwrap().views[k];
        v.curves.iter().filter_map(|c| c.id).collect()
    };
    let (front, top) = (ids(&ed, 0), ids(&ed, 1));
    let long = curve(&ed, id, Side::Front, level(-25.0, -50.0, 50.0));
    ed.doc.begin();
    ed.doc.translate(front, P(1000.0, 500.0));
    // A quarter turn of the top view.
    for p in ed.doc.defining_points(top.clone()) {
        let at = ed.doc.point(p).unwrap();
        ed.doc.set_point(p, at.perp()).unwrap();
    }
    assert!(ed.commit("Moved"));
    let turned: Vec<_> = top.iter().map(|c| ed.doc.shape(*c)).collect();
    let report = update(&mut ed, id, &Model::from(stepped(130.0, 50.0)));
    let b = ed.doc.shape(long).unwrap().bounds();
    near(b.min.x, 950.0);
    near(b.max.x, 1080.0);
    near(b.min.y, 475.0);
    let still: Vec<_> = top.iter().map(|c| ed.doc.shape(*c)).collect();
    assert_eq!(still, turned);
    assert!(
        report
            .notes
            .iter()
            .any(|n| n.starts_with("The Top view stays as it is")),
        "{:?}",
        report.notes
    );
    // A view that was all deleted isn't drawn again.
    ed.doc.begin();
    let right = ids(&ed, 2);
    ed.doc.delete(right);
    assert!(ed.commit("Delete"));
    let curves = |ed: &Editor| ed.doc.iter().filter(|(_, e)| !e.kind.is_point()).count();
    let before = curves(&ed);
    update(&mut ed, id, &Model::from(stepped(150.0, 50.0)));
    assert_eq!(curves(&ed), before);
    assert_eq!(ed.doc.model(id).unwrap().views.len(), 2);
}

#[test]
fn relations_with_the_model_are_solved_round_it() {
    let o = options(&[Side::Front]);
    let (mut ed, id, _) = imported(&Model::from(stepped(100.0, 50.0)), &o);
    let left = curve(&ed, id, Side::Front, upright(-50.0, -25.0, -5.0));
    let right = curve(&ed, id, Side::Front, upright(50.0, -25.0, -5.0));
    let foot = curve(&ed, id, Side::Front, level(-25.0, -50.0, 50.0));
    let top = curve(&ed, id, Side::Front, level(25.0, -40.0, -10.0));
    // Driving, of the model alone: one it still meets, and one it won't.
    let long = across(&mut ed, left, right, true);
    let high = across(&mut ed, foot, top, true);
    // A line of the user's, 30 from the right edge and level with it, and one drawn from
    // corner to corner of the model, said to be as long as it is.
    ed.doc.begin();
    let (a, b) = (
        ed.doc.add_point(P(80.0, -40.0)),
        ed.doc.add_point(P(80.0, 10.0)),
    );
    let own = ed.doc.add_line(a, b).unwrap();
    let mut add = |c| ed.doc.add_constraint(c).unwrap();
    let off = add(Constraint::PointLineDistance {
        point: a,
        line: right,
        value: 30.0,
    });
    add(Constraint::Parallel { a: own, b: right });
    let corners =
        |ed: &Editor, line| -> Vec<EntityId> { ed.doc.get(line).unwrap().kind.points().collect() };
    let ends = corners(&ed, foot);
    let slant = ed.doc.add_line(ends[0], b).unwrap();
    assert!(ed.commit("Mine"));
    let report = update(&mut ed, id, &Model::from(stepped(130.0, 50.0)));
    // The model is what the file says.
    near(ed.doc.shape(right).unwrap().bounds().min.x, 80.0);
    near(ed.doc.shape(left).unwrap().bounds().min.x, -50.0);
    as_recorded_but(&ed, id, 2);
    assert!(ed.doc.is_driven(long) && !ed.doc.is_driven(high));
    near(reads(&ed, long), 130.0);
    assert_eq!(report.released, ["100 mm in the Front view"]);
    // And what was drawn from it follows.
    assert!(!ed.doc.is_driven(off));
    near(reads(&ed, off), 30.0);
    near(ed.doc.shape(own).unwrap().bounds().min.x, 110.0);
    near(ed.doc.shape(slant).unwrap().bounds().min.x, -50.0);
    // (However far that is: it stays on the side it was on.)
    update(&mut ed, id, &Model::from(stepped(230.0, 50.0)));
    near(ed.doc.shape(own).unwrap().bounds().min.x, 210.0);
    update(&mut ed, id, &Model::from(stepped(60.0, 50.0)));
    near(ed.doc.shape(own).unwrap().bounds().min.x, 40.0);
    assert!(ed.analysis().conflicts.is_empty());
}

/// A file's rounding, and Drift's own of where one line goes behind another, has a dimension off
/// by next to nothing: far too little to see, and more than a solve allows. That stops no update.
#[test]
fn a_dimension_off_by_the_files_rounding_is_what_it_measures_and_still_drives() {
    let tower = |to: f64, high: f64| {
        Model::from(together(&[
            boxed(DVec3::ZERO, V(100.0, 40.0, 20.0)),
            boxed(V(10.0, 0.0, 20.0), V(to, 40.0, high)),
        ]))
    };
    let o = options(&[Side::Front]);
    for (off, drives) in [
        (0.0, true),
        (1e-9, true),
        (1e-7, true),
        (1e-6, true),
        (3e-6, true),
        (1e-5, true),
        (1e-4, false),
    ] {
        let (mut ed, id, _) = imported(&tower(40.0, 50.0), &o);
        let left = curve(&ed, id, Side::Front, upright(-40.0, -5.0, 25.0));
        let right = curve(&ed, id, Side::Front, upright(-10.0, -5.0, 25.0));
        let wide = across(&mut ed, left, right, true);
        let report = update(&mut ed, id, &tower(40.0 + off, 60.0));
        assert_eq!(!ed.doc.is_driven(wide), drives, "{off}");
        assert_eq!(report.released.len(), usize::from(!drives), "{off}");
        assert!(report.lost.is_empty(), "{off}: {report:?}");
        let is = drift_solver::measure(&ed.doc, ed.doc.constraint(wide).unwrap()).unwrap();
        assert!((reads(&ed, wide) - is).abs() < 1e-9, "{off}");
        assert!((is - 30.0 - off).abs() < 2e-7, "{off}: {is}");
        assert!(ed.analysis().conflicts.is_empty(), "{off}");
        // And back, from what it was made.
        update(&mut ed, id, &tower(40.0, 50.0));
        assert_eq!(!ed.doc.is_driven(wide), drives, "{off}");
    }
}

/// What has no value to change, or one that a formula says, can't be met then: it goes, or only
/// measures, and is named.
#[test]
fn a_relation_off_by_the_files_rounding_stops_no_update() {
    let wedge = |skew: f64, high: f64| {
        let block = boxed(DVec3::ZERO, V(100.0, 40.0, 20.0));
        let tower = boxed(V(10.0, 0.0, 20.0), V(40.0, 40.0, high));
        let skewed =
            tower.mapped(|v| v + V(if v.x > 20.0 && v.z > 30.0 { skew } else { 0.0 }, 0.0, 0.0));
        Model::from(together(&[block, skewed]))
    };
    let o = options(&[Side::Front]);
    let (mut ed, id, _) = imported(&wedge(0.0, 50.0), &o);
    let left = curve(&ed, id, Side::Front, upright(-40.0, -5.0, 25.0));
    let right = curve(&ed, id, Side::Front, upright(-10.0, -5.0, 25.0));
    let wide = across(&mut ed, right, left, true);
    let ends: Vec<EntityId> = ed.doc.get(right).unwrap().kind.points().collect();
    ed.doc.begin();
    ed.doc
        .add_constraint(Constraint::Vertical { line: right })
        .unwrap();
    // (By a formula: the top's end, which goes by the skew.)
    let top = ends
        .into_iter()
        .max_by(|a, b| {
            let y = |p: &EntityId| ed.doc.point(*p).unwrap().y;
            y(a).total_cmp(&y(b))
        })
        .unwrap();
    let said = ed
        .doc
        .add_constraint(Constraint::PointLineDistance {
            point: top,
            line: left,
            value: 30.0,
        })
        .unwrap();
    ed.doc.set_expression(said, Some("15 * 2".into()));
    assert!(ed.commit("Relations"));
    let report = update(&mut ed, id, &wedge(1e-6, 60.0));
    assert_eq!(report.released, ["30 mm in the Front view"]);
    assert_eq!(
        report.lost,
        ["A relation the model no longer has: vertical"]
    );
    assert!(ed.doc.is_driven(said) && !ed.doc.is_driven(wide));
    assert!(ed.analysis().conflicts.is_empty());
}

/// [`as_recorded`], but for this many curves that aren't the model's.
#[track_caller]
fn as_recorded_but(ed: &Editor, id: ModelId, more: usize) {
    let source = ed.doc.model(id).unwrap();
    let curves = ed.doc.iter().filter(|(_, e)| !e.kind.is_point()).count();
    assert_eq!(curves, source.curves().count() + more);
    for v in &source.views {
        for c in &v.curves {
            let shape = ed.doc.shape(c.id.unwrap()).unwrap();
            let (a, b) = (shape.bounds(), c.shape.bounds());
            let off = (a.min - v.at).distance(b.min) + (a.max - v.at).distance(b.max);
            assert!(off < 1e-2, "{shape:?}, not {:?}", c.shape);
        }
    }
}

#[test]
fn a_locked_line_drawn_from_a_corner_of_the_model_stays_and_is_named() {
    let o = options(&[Side::Front]);
    let (mut ed, id, _) = imported(&Model::from(stepped(100.0, 50.0)), &o);
    let right = curve(&ed, id, Side::Front, upright(50.0, -25.0, -5.0));
    let ends: Vec<EntityId> = ed.doc.get(right).unwrap().kind.points().collect();
    ed.doc.begin();
    let far = ed.doc.add_point(P(90.0, 60.0));
    let own = ed.doc.add_line(ends[1], far).unwrap();
    let mut layer = Layer::new("Mine");
    let on = ed.doc.add_layer(layer.clone());
    ed.doc.set_entity_layer(own, on).unwrap();
    layer.locked = true;
    ed.doc.set_layer(on, layer);
    // The model's own layer is locked too, which doesn't hold it.
    let (edges, mut layer) = ed
        .doc
        .layers()
        .find(|(_, l)| l.name == VISIBLE_LAYER)
        .map(|(id, l)| (id, l.clone()))
        .unwrap();
    layer.locked = true;
    ed.doc.set_layer(edges, layer);
    assert!(ed.commit("Locked"));
    let before = ed.doc.shape(own);
    let report = update(&mut ed, id, &Model::from(stepped(130.0, 50.0)));
    assert_eq!(ed.doc.shape(own), before);
    near(ed.doc.shape(right).unwrap().bounds().min.x, 80.0);
    let said = |what: &str| report.notes.iter().any(|n| n.contains(what));
    assert!(said("1 corner of the Front view"), "{:?}", report.notes);
    assert!(
        said("The layer Model edges is locked"),
        "{:?}",
        report.notes
    );
}

#[test]
fn a_locked_line_related_to_the_model_stops_the_update_from_moving_it() {
    let o = options(&[Side::Front]);
    let (mut ed, id, _) = imported(&Model::from(stepped(100.0, 50.0)), &o);
    let right = curve(&ed, id, Side::Front, upright(50.0, -25.0, -5.0));
    ed.doc.begin();
    let (a, b) = (
        ed.doc.add_point(P(80.0, -40.0)),
        ed.doc.add_point(P(80.0, 10.0)),
    );
    let own = ed.doc.add_line(a, b).unwrap();
    let off = ed
        .doc
        .add_constraint(Constraint::PointLineDistance {
            point: a,
            line: right,
            value: 30.0,
        })
        .unwrap();
    let mut layer = Layer::new("Mine");
    layer.locked = true;
    let on = ed.doc.add_layer(layer);
    ed.doc.set_entity_layer(own, on).unwrap();
    assert!(ed.commit("Locked"));
    let before = ed.doc.shape(own);
    let report = update(&mut ed, id, &Model::from(stepped(120.0, 50.0)));
    // It can't be met: it measures from now on, and says so.
    assert_eq!(ed.doc.shape(own), before);
    near(reads(&ed, off), 10.0);
    assert_eq!(report.released.len(), 1, "{report:?}");
}

#[test]
fn hatches_go_with_what_the_section_cuts() {
    let mut o = options(&[Side::Front, Side::SectionFront]);
    o.cuts.insert(Side::SectionFront, 0.5);
    let hole = |long: f64| plate().mapped(|v| if v.x > 20.0 { v + V(long, 0.0, 0.0) } else { v });
    let (mut ed, id, _) = imported(&Model::from(hole(0.0)), &o);
    let fills = |ed: &Editor| -> Vec<_> {
        let v = &ed.doc.model(id).unwrap().views[1];
        v.hatches.iter().map(|h| h.fill).collect()
    };
    let was = fills(&ed);
    assert_eq!(was.len(), 2);
    let (left, right) = {
        let x = |f: Option<drift_core::FillId>| ed.doc.fill(f.unwrap()).unwrap().seed.x;
        if x(was[0]) < x(was[1]) {
            (was[0].unwrap(), was[1].unwrap())
        } else {
            (was[1].unwrap(), was[0].unwrap())
        }
    };
    ed.doc.begin();
    let mut fill = ed.doc.fill(right).unwrap().clone();
    let FillKind::Hatch(hatch) = &mut fill.kind else {
        panic!("not a hatch");
    };
    hatch.pattern = "ANSI37".into();
    ed.doc.set_fill(right, fill);
    assert!(ed.commit("Pattern"));
    let area = |ed: &mut Editor, f| ed.fill_shapes()[&f].region.area;
    near(area(&mut ed, right), 700.0);
    let report = update(&mut ed, id, &Model::from(hole(30.0)));
    assert!(report.lost.is_empty(), "{report:?}");
    near(area(&mut ed, right), 1300.0);
    near(area(&mut ed, left), 700.0);
    let fill = ed.doc.fill(right).unwrap();
    assert!(matches!(&fill.kind, FillKind::Hatch(h) if h.pattern == "ANSI37"));
    // One deleted stays so; a piece there was none of is hatched.
    ed.doc.begin();
    ed.doc.remove_fill(left);
    assert!(ed.commit("Delete"));
    let more = together(&[
        hole(30.0),
        boxed(V(100.0, -30.0, 0.0), V(120.0, 30.0, 20.0)),
    ]);
    update(&mut ed, id, &Model::from(more));
    let mut areas: Vec<f64> = ed.fill_shapes().values().map(|s| s.region.area).collect();
    areas.sort_by(f64::total_cmp);
    assert_eq!(areas.len(), 2);
    near(areas[0], 400.0);
    near(areas[1], 1300.0);
    // And with the hole gone, one hatch is all there is.
    let (mut ed, id, _) = imported(&Model::from(hole(0.0)), &o);
    update(
        &mut ed,
        id,
        &Model::from(boxed(V(-50.0, -30.0, 0.0), V(50.0, 30.0, 20.0))),
    );
    let areas: Vec<f64> = ed.fill_shapes().values().map(|s| s.region.area).collect();
    assert_eq!(areas.len(), 1);
    near(areas[0], 2000.0);
    let on_cut = ed
        .doc
        .layers()
        .find(|(_, l)| l.name == CUT_LAYER)
        .unwrap()
        .0;
    let cut = ed.doc.iter().filter(|(_, e)| e.layer == on_cut);
    assert_eq!(cut.filter(|(_, e)| !e.kind.is_point()).count(), 4);
}

/// Whatever changed, the views show what a fresh import would.
#[test]
fn updated_views_show_what_the_model_would_draw_afresh() {
    let bracket = Mesh::read(
        "bracket.stl",
        include_bytes!("../../drift-io/src/testdata/bracket.stl"),
    )
    .unwrap();
    let o = options(&Side::ALL);
    let (lo, hi) = bracket.bounds();
    let (mut ed, id, _) = imported(&Model::from(bracket.clone()), &o);
    for (axis, past, by) in [
        (0, 0.55, 10.0),
        (1, 0.3, 20.0),
        (2, 0.55, 2.0),
        (0, 0.9, -7.0),
    ] {
        let plane = lo + (hi - lo) * past;
        let model = Model::from(bracket.clone().mapped(|mut v| {
            if v[axis] > plane[axis] {
                v[axis] += by;
            }
            v
        }));
        update(&mut ed, id, &model);
        as_recorded(&ed, id);
        // The same curves as drawn from nothing, in the frame the record keeps.
        let to = redrawn(&ed, id, &model);
        for (v, new) in ed.doc.model(id).unwrap().views.iter().zip(&to.views) {
            let now = new.now.as_ref().unwrap();
            assert_eq!(v.curves.len(), now.view.curves.len());
            assert!(now.of.iter().all(Option::is_some));
        }
        let report = ed.plan_model_update(id, &to).unwrap();
        assert!(report.is_nothing(), "{report:?}");
    }
}

/// The entry for what follows a file with nobody to ask.
#[test]
fn a_house_is_followed_object_by_object_without_a_dialog() {
    let wall = |x: f64, name: &'static str| {
        (
            name,
            "Brick",
            boxed(V(x, 0.0, 0.0), V(x + 10.0, 200.0, 250.0)),
        )
    };
    let slab = (
        "Floor",
        "Concrete",
        boxed(V(-20.0, -20.0, -30.0), V(420.0, 220.0, 0.0)),
    );
    let house = |x: f64| {
        obj(&[
            wall(0.0, "West"),
            wall(x, "Middle"),
            wall(390.0, "East"),
            slab.clone(),
        ])
    };
    let mut o = options(&[Side::Top, Side::SectionPlan]);
    o.hatches
        .insert("Brick".into(), drift_core::Hatch::new("ANSI32"));
    let (mut ed, id, _) = imported(&house(150.0), &o);
    let middle = |ed: &Editor, side: Side| -> Vec<EntityId> {
        let source = ed.doc.model(id).unwrap();
        let part = source.parts.iter().position(|p| p == "Middle").unwrap() as u32;
        let v = source.views.iter().find(|v| v.side == side.key()).unwrap();
        let own = v.curves.iter().filter(|c| c.origin.parts == [part]);
        own.filter_map(|c| c.id).collect()
    };
    let was = middle(&ed, Side::SectionPlan);
    assert_eq!(was.len(), 4);
    let file = ModelFile::new("house.obj", b"moved");
    let report = ed.update_model_from(id, &house(180.0), &file).unwrap();
    assert_eq!((report.added, report.gone), (0, 0), "{report:?}");
    assert_eq!(middle(&ed, Side::SectionPlan), was);
    let source = ed.doc.model(id).unwrap();
    assert_eq!((&*source.file, source.hash), ("house.obj", file.hash));
    let fills = ed
        .doc
        .fills()
        .filter(|(_, f)| matches!(&f.kind, FillKind::Hatch(h) if h.pattern == "ANSI32"));
    assert_eq!(fills.count(), 3);
    // A record that isn't there is said, and nothing happens.
    let before = ed.doc.clone();
    assert!(
        ed.update_model_from(ModelId(999), &house(0.0), &file)
            .is_err()
    );
    assert_eq!(ed.doc, before);
}

/// A linked view's guides are fixed in a solve as the model is in an update. A guide on a corner
/// of the model goes where the corner goes, and what is held to the guide after it.
#[test]
fn guides_of_a_linked_view_follow_the_model() {
    use drift_core::{Link, LinkSource, LinkedView, ViewPlace, ViewRange};
    let o = options(&[Side::Front]);
    let (mut ed, id, _) = imported(&Model::from(stepped(100.0, 50.0)), &o);
    let right = curve(&ed, id, Side::Front, upright(50.0, -25.0, -5.0));
    let corner = ed.doc.get(right).unwrap().kind.points().next().unwrap();
    ed.doc.begin();
    let view = LinkedView {
        from: ViewPlace::new(DVec2::ZERO, DVec2::X).unwrap(),
        to: ViewPlace::new(P(0.0, -400.0), DVec2::X).unwrap(),
        reach: [0.0, 100.0],
        mark: None,
        range: ViewRange {
            near: -500.0,
            depth: 1000.0,
            crop: [-500.0, 500.0],
        },
        auto: false,
    };
    let view = ed.doc.add_linked_view(view).unwrap();
    let link = Link::new(view, LinkSource::Point(corner));
    let link = ed.doc.add_link(link).unwrap();
    assert!(ed.commit("Link"));
    let guide = |ed: &Editor| ed.doc.link(link).unwrap().made.unwrap().line;
    let on = guide(&ed);
    near(ed.doc.shape(on).unwrap().bounds().min.x, 50.0);
    // A line of the user's, 20 off the guide.
    ed.doc.begin();
    let (a, b) = (
        ed.doc.add_point(P(70.0, -390.0)),
        ed.doc.add_point(P(70.0, -310.0)),
    );
    let own = ed.doc.add_line(a, b).unwrap();
    let mut add = |c| ed.doc.add_constraint(c).unwrap();
    add(Constraint::PointLineDistance {
        point: a,
        line: on,
        value: 20.0,
    });
    add(Constraint::Parallel { a: own, b: on });
    assert!(ed.commit("Own"));
    let report = update(&mut ed, id, &Model::from(stepped(110.0, 50.0)));
    assert!(report.lost.is_empty(), "{report:?}");
    assert_eq!(guide(&ed), on);
    near(ed.doc.shape(on).unwrap().bounds().min.x, 60.0);
    near(ed.doc.shape(own).unwrap().bounds().min.x, 80.0);
    // With the corner gone, the guide's source is, and that is said.
    let slope = stepped(110.0, 50.0).mapped(|v| {
        let low = v.x > 100.0 && v.z < 1.0;
        if low { v - V(17.0, 0.0, -7.0) } else { v }
    });
    let report = update(&mut ed, id, &Model::from(slope));
    assert!(!ed.doc.contains(corner));
    let said = "1 guide of linked views, whose source is gone";
    assert!(report.lost.iter().any(|l| l == said), "{report:?}");
}

#[test]
fn a_line_cut_in_two_is_whole_again_where_the_model_changed_and_the_rest_is_named() {
    let o = options(&[Side::Front]);
    let (mut ed, id, _) = imported(&Model::from(stepped(100.0, 50.0)), &o);
    let foot = curve(&ed, id, Side::Front, level(-25.0, -50.0, 50.0));
    let Some(EntityKind::Line { a, b }) = ed.doc.get(foot).map(|e| e.kind) else {
        panic!("not a line");
    };
    let layer = ed.doc.get(foot).unwrap().layer;
    ed.doc.begin();
    let [p, q] = [P(-10.0, -25.0), P(10.0, -25.0)].map(|p| ed.doc.add_point(p));
    ed.doc
        .set_entity_kind(foot, EntityKind::Line { a, b: p })
        .unwrap();
    let rest = ed.doc.add_line(q, b).unwrap();
    ed.doc.set_entity_layer(rest, layer).unwrap();
    assert!(ed.commit("Cut"));
    // Nothing changed there: it stays cut.
    let report = update(&mut ed, id, &Model::from(stepped(100.0, 60.0)));
    assert!(report.overwritten.is_empty(), "{report:?}");
    near(ed.doc.shape(foot).unwrap().bounds().max.x, -10.0);
    let report = update(&mut ed, id, &Model::from(stepped(130.0, 60.0)));
    let whole = ed.doc.shape(foot).unwrap().bounds();
    near(whole.max.x - whole.min.x, 130.0);
    assert_eq!(
        report.overwritten,
        [
            "A line changed by hand in the Front view is as the model has it. 1 piece of it that \
          you cut off stays"
        ]
    );
}

#[test]
fn a_fill_of_what_is_gone_is_named() {
    let o = options(&[Side::Front]);
    let (mut ed, id, _) = imported(&Model::from(stepped(100.0, 50.0)), &o);
    let fill = |ed: &mut Editor, seed: DVec2, edge: &[Shape]| {
        let edge = edge
            .iter()
            .map(|s| curve(ed, id, Side::Front, *s))
            .collect();
        ed.doc.begin();
        let id = ed
            .doc
            .add_fill(drift_core::Fill::new(edge, seed, FillKind::Solid));
        assert!(ed.commit_import("Fill"));
        id
    };
    let tower = fill(
        &mut ed,
        P(-25.0, 10.0),
        &[
            upright(-10.0, -5.0, 25.0),
            upright(-40.0, -5.0, 25.0),
            level(25.0, -40.0, -10.0),
            level(-5.0, -50.0, 50.0),
        ],
    );
    let block = fill(
        &mut ed,
        P(0.0, -15.0),
        &[
            upright(-50.0, -25.0, -5.0),
            upright(50.0, -25.0, -5.0),
            level(-25.0, -50.0, 50.0),
            level(-5.0, -50.0, 50.0),
        ],
    );
    let report = update(
        &mut ed,
        id,
        &Model::from(boxed(DVec3::ZERO, V(130.0, 40.0, 20.0))),
    );
    assert!(ed.doc.fill(tower).is_none());
    assert_eq!(report.lost, ["A fill in the Front view"]);
    near(ed.fill_shapes()[&block].region.area, 2600.0);
}
