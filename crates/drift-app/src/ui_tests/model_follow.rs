//! The model that comes back from Blender beside a drawing: offered when it comes and when it
//! changes, drawn at the drawing's marks in one step, and by itself only when asked to.

use super::block_files::folder;
use super::{harness as plain_harness, *};
use crate::commands::Command;
use drift_core::{Annotation, AnnotationId, Constraint, MarkSet, ModelInk, ModelView};
use drift_io::model::test_models::{boxed, obj_text};
use drift_io::test_plan;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// An empty drawing with a section mark across it, saved in a folder of its own, and the experiment
/// on. The file the model comes back in is given too.
fn harness(test: &str) -> Option<(Harness<'static, DriftApp>, PathBuf, AnnotationId)> {
    let mut h = plain_harness()?;
    let dir = folder(test);
    let app = h.state_mut();
    app.model_views = true;
    app.drawing.file.path = Some(dir.join("House.drift"));
    let ed = &mut app.drawing.editor;
    ed.doc.begin();
    let mark = ed.doc.add_annotation(section(1000.0)).unwrap();
    ed.commit("Mark");
    Some((h, dir.join("House.drift-model.obj"), mark))
}

fn section(y: f64) -> Annotation {
    Annotation::Section {
        a: DVec2::new(-900.0, y),
        b: DVec2::new(9000.0, y),
        via: Vec::new(),
        label: "A".into(),
        sheet: String::new(),
        flip: false,
        view: None,
        set: MarkSet::default(),
    }
}

/// Two walls, the right one `wide` meters from the left, or only the left one; as the add-on
/// writes them.
fn walls(wide: Option<f64>) -> String {
    let v = drift_core::DVec3::new;
    let wall = |x: f64| boxed(v(x, 0.0, 0.0), v(x + 0.25, 4.0, 2.5));
    let mut parts = vec![("Left", "Brick", wall(0.0))];
    parts.extend(wide.map(|x| ("Right", "Brick", wall(x))));
    let head = "# Drift model 1\n# source: House.drift\n# unit: m\n# up: Z\n";
    format!("{head}{}", obj_text(&parts))
}

/// Write the model as if `later` seconds from now, and have it looked at.
fn comes(h: &mut Harness<'_, DriftApp>, path: &Path, text: &str, later: u64) {
    std::fs::write(path, text).unwrap();
    let f = std::fs::File::options().write(true).open(path).unwrap();
    f.set_modified(SystemTime::now() + Duration::from_secs(later))
        .unwrap();
    h.state_mut().look_at_model_now();
    h.run_steps(4);
}

fn offered(h: &Harness<'_, DriftApp>) -> bool {
    h.query_by_label("Update views").is_some()
}

fn views(h: &Harness<'_, DriftApp>) -> Vec<ModelView> {
    let doc = &h.state().drawing.editor.doc;
    doc.models().flat_map(|(_, m)| m.views.clone()).collect()
}

fn said(h: &Harness<'_, DriftApp>) -> (String, bool) {
    let s = h.state().status.as_ref().unwrap();
    (s.text.clone(), s.error)
}

/// A dimension between the outer sides of the two walls in the section.
fn dimensioned(h: &mut Harness<'_, DriftApp>) -> drift_core::ConstraintId {
    let v = views(h).remove(0);
    let upright =
        |c: &&drift_core::ModelCurve| c.ink == ModelInk::Cut && c.shape.bounds().size().x < 1e-6;
    let mut upright: Vec<_> = v.curves.iter().filter(upright).collect();
    upright.sort_by(|a, b| {
        let x = |c: &drift_core::ModelCurve| c.shape.bounds().min.x;
        x(a).total_cmp(&x(b))
    });
    let (first, last) = (upright[0].id.unwrap(), upright.last().unwrap().id.unwrap());
    let ed = &mut h.state_mut().drawing.editor;
    let point = ed.doc.get(first).unwrap().kind.points().next().unwrap();
    ed.doc.begin();
    let c = Constraint::PointLineDistance {
        point,
        line: last,
        value: 1.0,
    };
    let id = ed.doc.add_constraint(c).unwrap();
    ed.doc.set_driven(id, true).unwrap();
    assert!(ed.commit("Dimension"));
    id
}

fn read(h: &Harness<'_, DriftApp>, id: drift_core::ConstraintId) -> i64 {
    h.state()
        .drawing
        .editor
        .dimension_value(id)
        .unwrap()
        .round() as i64
}

#[test]
fn a_model_that_comes_back_is_offered_and_drawn_at_the_marks_in_one_step() {
    let Some((mut h, path, mark)) = harness("follow-flow") else {
        return;
    };
    h.state_mut().look_at_model_now();
    h.run();
    assert!(!offered(&h), "there is no model");
    let before = h.state().drawing.editor.doc.clone();
    comes(&mut h, &path, &walls(Some(5.0)), 1);
    assert!(offered(&h));
    save_png("drift_ui_model_follow_offer.png", &mut h);
    assert_eq!(h.state().drawing.editor.doc, before, "only offered");
    // A tool in the middle of something is ended first.
    h.state_mut().set_tool(ToolKind::Line);
    h.get_by_label("Update views").click();
    h.run_steps(8);
    assert!(!offered(&h));
    let (text, error) = said(&h);
    assert!(
        text.starts_with("Drew a view of House.drift-model.obj") && !error,
        "{text}"
    );
    let v = views(&h);
    assert_eq!(v.len(), 1);
    let ed = &h.state().drawing.editor;
    assert_eq!(ed.doc.annotation(mark).unwrap().view(), v[0].view);
    save_png("drift_ui_model_follow_drawn.png", &mut h);
    // Changed there, the same view changes here, and what is on it.
    let wide = dimensioned(&mut h);
    assert_eq!(read(&h, wide), 5250);
    comes(&mut h, &path, &walls(Some(6.0)), 2);
    assert!(offered(&h));
    assert_eq!(read(&h, wide), 5250);
    let before = h.state().drawing.editor.doc.clone();
    h.get_by_label("Update views").click();
    h.run_steps(4);
    assert_eq!(read(&h, wide), 6250);
    assert_eq!(views(&h).len(), 1);
    // One undo has it back, and that is taken for an answer.
    assert!(h.state_mut().drawing.editor.undo());
    assert_eq!(h.state().drawing.editor.doc, before);
    h.state_mut().look_at_model_now();
    h.run();
    assert!(!offered(&h));
    // The command does it all the same.
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, Command::UpdateModelViews);
    h.run();
    assert_eq!(read(&h, wide), 6250);
    h.state_mut().run_command(&ctx, Command::UpdateModelViews);
    h.run();
    assert!(said(&h).0.contains("are as House.drift-model.obj has them"));
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn not_now_is_an_answer_until_something_changes() {
    let Some((mut h, path, mark)) = harness("follow-later") else {
        return;
    };
    comes(&mut h, &path, &walls(Some(5.0)), 1);
    h.get_by_label("Not now").click();
    h.run_steps(4);
    assert!(!offered(&h) && views(&h).is_empty());
    h.state_mut().look_at_model_now();
    h.run();
    assert!(!offered(&h));
    comes(&mut h, &path, &walls(Some(6.0)), 2);
    assert!(offered(&h));
    h.get_by_label("Update views").click();
    h.run_steps(4);
    // A mark that moves asks for its view again.
    let ed = &mut h.state_mut().drawing.editor;
    let to = ed.doc.annotation(mark).unwrap().view();
    let mut moved = section(9000.0);
    *moved.links_mut()[0].0 = to;
    ed.doc.begin();
    ed.doc.set_annotation(mark, moved).unwrap();
    ed.commit("Move mark");
    h.run_steps(4);
    assert!(offered(&h));
    // It is past the house now, with nothing before it: the view stays, and it is told why.
    let was = views(&h);
    h.get_by_label("Update views").click();
    h.run_steps(4);
    assert_eq!(views(&h), was);
    let (text, error) = said(&h);
    assert!(error && text.contains("nothing of the model"), "{text}");
    assert!(!offered(&h));
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn it_updates_by_itself_only_when_asked_to_and_only_what_loses_nothing() {
    let Some((mut h, path, _)) = harness("follow-itself") else {
        return;
    };
    assert!(!h.state().model_by_itself, "off unless asked for");
    h.state_mut().model_by_itself = true;
    comes(&mut h, &path, &walls(Some(5.0)), 1);
    assert!(!offered(&h));
    assert_eq!(views(&h).len(), 1);
    let wide = dimensioned(&mut h);
    comes(&mut h, &path, &walls(Some(6.0)), 2);
    assert_eq!(read(&h, wide), 6250);
    // Undone, it isn't done again.
    h.state_mut().drawing.editor.undo();
    h.state_mut().look_at_model_now();
    h.run_steps(4);
    assert_eq!(read(&h, wide), 5250);
    h.state_mut().drawing.editor.redo();
    // The right wall is gone, and the dimension would go with it: that is asked.
    comes(&mut h, &path, &walls(None), 3);
    assert_eq!(read(&h, wide), 6250);
    assert!(offered(&h));
    let lost = "\u{2022} The dimension 6250 mm in the Section A view";
    assert!(h.query_by_label(lost).is_some());
    save_png("drift_ui_model_follow_loses.png", &mut h);
    h.get_by_label("Update views").click();
    h.run_steps(4);
    assert_eq!(h.state().drawing.editor.dimension_value(wide), None);
    // What couldn't be kept is listed until it is closed.
    let lost = "The dimension 6250 mm in the Section A view";
    assert!(h.query_by_label(lost).is_some());
    save_png("drift_ui_model_follow_report.png", &mut h);
    h.get_by_label("Close").click();
    h.run_steps(4);
    assert!(h.query_by_label(lost).is_none());
    // Not in the middle of something of the user's: after it.
    h.state_mut().drawing.editor.doc.begin();
    let before = h.state().drawing.editor.doc.clone();
    comes(&mut h, &path, &walls(Some(7.0)), 4);
    assert_eq!(h.state().drawing.editor.doc, before);
    h.state_mut().drawing.editor.doc.rollback();
    h.state_mut().look_at_model_now();
    h.run_steps(4);
    assert_eq!(views(&h)[0].hatches.len(), 2);
    // The choice is kept for the next start.
    let kept = h.state().view_prefs();
    let Some(mut next) = plain_harness() else {
        return;
    };
    next.state_mut().apply_view_prefs(&kept);
    assert!(next.state().model_by_itself);
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

fn move_mark(h: &mut Harness<'_, DriftApp>, mark: AnnotationId, y: f64) {
    let ed = &mut h.state_mut().drawing.editor;
    let mut moved = section(y);
    *moved.links_mut()[0].0 = ed.doc.annotation(mark).unwrap().view();
    ed.doc.begin();
    ed.doc.set_annotation(mark, moved).unwrap();
    ed.commit("Move mark");
}

/// Undone and redone past any number of updates it did by itself, the drawing is what it was.
#[test]
fn what_it_did_by_itself_can_be_undone_and_redone_throughout() {
    let Some((mut h, path, mark)) = harness("follow-undo") else {
        return;
    };
    h.state_mut().model_by_itself = true;
    let mut states = vec![h.state().drawing.editor.doc.clone()];
    let look = |h: &mut Harness<'_, DriftApp>| {
        h.state_mut().look_at_model_now();
        h.run_steps(4);
    };
    comes(&mut h, &path, &walls(Some(5.0)), 1);
    states.push(h.state().drawing.editor.doc.clone());
    for (k, y) in [2000.0, 3000.0].into_iter().enumerate() {
        move_mark(&mut h, mark, y);
        states.push(h.state().drawing.editor.doc.clone());
        // (Another file too, so what was drawn first was never of this one.)
        comes(&mut h, &path, &walls(Some(6.0 + k as f64)), 2 + k as u64);
        states.push(h.state().drawing.editor.doc.clone());
    }
    assert_eq!(views(&h)[0].mark.as_ref().unwrap().line[0].y, 3000.0);
    let last = states.len() - 1;
    for k in (0..last).rev() {
        assert!(h.state_mut().drawing.editor.undo());
        look(&mut h);
        assert_eq!(h.state().drawing.editor.doc, states[k], "undone to {k}");
    }
    for (k, state) in states.iter().enumerate().skip(1) {
        assert!(h.state_mut().drawing.editor.redo(), "{k}");
        look(&mut h);
        assert_eq!(&h.state().drawing.editor.doc, state, "redone to {k}");
    }
    // Drawing on from where it was undone to doesn't do it again either: it is offered.
    for _ in 0..3 {
        h.state_mut().drawing.editor.undo();
        look(&mut h);
    }
    let was = views(&h);
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    ed.doc.add_point(DVec2::new(-5.0, -5.0));
    ed.commit("Point");
    look(&mut h);
    assert_eq!(views(&h), was);
    assert!(offered(&h));
    assert!(
        h.query_by_label("Not done by itself after an undo.")
            .is_some()
    );
    // A mark moved after that is followed.
    move_mark(&mut h, mark, 2500.0);
    look(&mut h);
    assert_eq!(views(&h)[0].mark.as_ref().unwrap().line[0].y, 2500.0);
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

/// A mark that can't be drawn is said to be once, not offered from then on.
#[test]
fn a_mark_with_nothing_to_draw_is_not_offered_again() {
    let Some((mut h, path, mark)) = harness("follow-slant") else {
        return;
    };
    let mut slants = section(1000.0);
    if let Annotation::Section { b, via, label, .. } = &mut slants {
        (*via, *b) = (vec![DVec2::new(1500.0, 1000.0)], DVec2::new(3000.0, 1900.0));
        *label = "S".into();
    }
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    ed.doc.set_annotation(mark, slants).unwrap();
    ed.doc.add_annotation(section(1000.0)).unwrap();
    ed.commit("Marks");
    comes(&mut h, &path, &walls(Some(5.0)), 1);
    h.get_by_label("Update views").click();
    h.run_steps(8);
    let why = "Section S: no view of it was drawn: its line has a corner that isn't square";
    assert!(!offered(&h) && h.query_by_label(why).is_some());
    h.get_by_label("Close").click();
    h.run_steps(4);
    // Nor by itself, nor once the drawing is opened again; asked, it says why again.
    let app = h.state_mut();
    app.model_by_itself = true;
    app.drawing.model_follow = Default::default();
    app.look_at_model_now();
    h.run_steps(4);
    assert!(!offered(&h) && h.query_by_label(why).is_none());
    let before = h.state().drawing.editor.doc.clone();
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, Command::UpdateModelViews);
    h.run_steps(4);
    assert!(h.query_by_label(why).is_some());
    assert!(h.query_by_label("The views are up to date").is_some());
    assert_eq!(h.state().drawing.editor.doc, before);
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

/// With an imported model's views in the drawing too, the command does those at the marks and
/// goes on to the other's file.
#[test]
fn the_command_does_the_marks_views_beside_an_imported_models() {
    let Some((mut h, path, _)) = harness("follow-both") else {
        return;
    };
    comes(&mut h, &path, &walls(Some(5.0)), 1);
    h.get_by_label("Update views").click();
    h.run_steps(8);
    let wide = dimensioned(&mut h);
    // (Another of the drawing's curves, said to be an imported model's.)
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let ends = [DVec2::ZERO, DVec2::new(50.0, 0.0)].map(|p| ed.doc.add_point(p));
    let line = ed.doc.add_line(ends[0], ends[1]).unwrap();
    let mut other = ed.doc.models().next().unwrap().1.clone();
    other.file = "bracket.stl".into();
    other.views.truncate(1);
    let v = &mut other.views[0];
    (v.side, v.mark, v.view) = ("front".into(), None, None);
    v.curves.truncate(1);
    v.curves[0].id = Some(line);
    v.hatches.clear();
    ed.doc.add_model(other).unwrap();
    ed.commit("Import");
    comes(&mut h, &path, &walls(Some(6.0)), 2);
    h.get_by_label("Not now").click();
    h.run_steps(4);
    assert_eq!(read(&h, wide), 5250);
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, Command::UpdateModelViews);
    assert_eq!(read(&h, wide), 6250);
    assert!(
        h.state().picking.is_some(),
        "and the other's file is asked for"
    );
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

/// Marks that all point at views of the user's: nothing is drawn, and that is said.
#[test]
fn with_no_mark_to_draw_at_it_says_why() {
    let Some((mut h, path, mark)) = harness("follow-linked") else {
        return;
    };
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let frame = drift_core::Bounds::from_center_half_size(DVec2::ZERO, DVec2::splat(500.0));
    let own = ed.doc.add_view(drift_core::View::new("Mine", frame, 1.0));
    let mut linked = section(1000.0);
    *linked.links_mut()[0].0 = Some(own);
    ed.doc.set_annotation(mark, linked).unwrap();
    ed.commit("Make view");
    let why = "Section A points at the view \u{201c}Mine\u{201d} already";
    comes(&mut h, &path, &walls(Some(5.0)), 1);
    assert!(!offered(&h));
    assert!(said(&h).0.contains(why), "{:?}", said(&h));
    // Once; and again when asked.
    h.state_mut().status = None;
    comes(&mut h, &path, &walls(Some(6.0)), 2);
    assert!(h.state().status.is_none());
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, Command::UpdateModelViews);
    h.run();
    assert!(said(&h).0.contains(why) && said(&h).0.contains("in the Inspector"));
    // Without a mark at all, that is what it says.
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    ed.doc.remove_annotation(mark);
    ed.commit("Delete mark");
    h.state_mut().run_command(&ctx, Command::UpdateModelViews);
    h.run();
    assert!(said(&h).0.contains("no section or elevation mark"));
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn a_broken_file_changes_nothing_and_is_said_once() {
    let Some((mut h, path, _)) = harness("follow-broken") else {
        return;
    };
    let whole = walls(Some(5.0));
    let before = h.state().drawing.editor.doc.clone();
    // (Cut off in the middle of a vertex.)
    let half = &whole[..whole.rfind("v ").unwrap() + 5];
    for (k, text) in [half, "", "o Wall\nf 1 2 3\n", "# Drift model 9\n"]
        .iter()
        .enumerate()
    {
        comes(&mut h, &path, text, k as u64 + 1);
        assert!(!offered(&h));
        let (text, error) = said(&h);
        assert!(error && text.contains("can\u{2019}t be used"), "{text}");
        h.state_mut().status = None;
        h.state_mut().look_at_model_now();
        h.run();
        assert!(h.state().status.is_none(), "said once");
    }
    assert_eq!(h.state().drawing.editor.doc, before);
    comes(&mut h, &path, &whole, 9);
    assert!(offered(&h));
    // Gone, there is nothing to offer.
    std::fs::remove_file(&path).unwrap();
    h.state_mut().look_at_model_now();
    h.run_steps(4);
    assert!(!offered(&h));
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn with_the_experiment_off_it_is_said_once_where_to_turn_it_on() {
    let Some((mut h, path, _)) = harness("follow-off") else {
        return;
    };
    h.state_mut().model_views = false;
    comes(&mut h, &path, &walls(Some(5.0)), 1);
    assert!(!offered(&h));
    assert!(said(&h).0.contains("Preferences \u{2192} Experimental"));
    h.state_mut().status = None;
    comes(&mut h, &path, &walls(Some(6.0)), 2);
    assert!(h.state().status.is_none());
    h.state_mut().model_views = true;
    h.state_mut().look_at_model_now();
    h.run_steps(4);
    assert!(offered(&h));
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

/// Imported by hand, the add-on's file is asked neither its unit nor which way is up.
#[test]
fn the_add_ons_file_says_its_unit_and_way_up_to_an_import_too() {
    let Some((mut h, ..)) = harness("follow-import") else {
        return;
    };
    let now = h.ctx.input(|i| i.time);
    let app = h.state_mut();
    app.begin_model("Plan.drift-model.obj", test_plan::MODEL, None, now);
    let options = &app.pending_model.as_ref().unwrap().options;
    assert_eq!(options.unit_mm, 1000.0);
    assert_eq!(options.turn, drift_io::model::Turn::NONE);
    h.run_steps(8);
    assert!(h.query_by_label("Meters, as the file says").is_some());
}

/// The walls as the add-on now sends them, saying that they are the drawing's own, with a table
/// built in Blender and a camera that looks at it all from the south.
fn furnished(table_at: f64) -> String {
    let v = drift_core::DVec3::new;
    let wall = |x: f64| boxed(v(x, 0.0, 0.0), v(x + 0.25, 4.0, 2.5));
    let table = boxed(v(table_at, 1.0, 0.0), v(table_at + 1.5, 1.8, 0.75));
    let parts = [
        ("Left", "Brick", wall(0.0)),
        ("Right", "Brick", wall(5.0)),
        ("Table", "Oak", table),
    ];
    let head = "# Drift model 1\n# source: House.drift\n# unit: m\n# up: Z\n";
    let camera = r#"# camera: {"at": [2.5, -9, 1.2], "far": 100, "height": 6, "name": "South", "near": 0.1, "right": [1, 0, 0], "toward": [0, -1, 0], "up": [0, 0, 1], "width": 12}"#;
    let own = r#"# own: ["Left", "Right"]"#;
    format!("{head}{camera}\n{own}\n{}", obj_text(&parts))
}

/// What was built in Blender shows in the plan, and a camera sent from there is a view: with the
/// views at the marks, in the one step, and with no mark at all.
#[test]
fn what_was_added_in_blender_and_what_its_cameras_see_are_drawn_with_the_rest() {
    let Some((mut h, path, _)) = harness("follow-sights") else {
        return;
    };
    let before = h.state().drawing.editor.doc.clone();
    comes(&mut h, &path, &furnished(1.0), 1);
    assert!(offered(&h));
    h.get_by_label("Update views").click();
    h.run_steps(8);
    assert!(!offered(&h));
    let (text, error) = said(&h);
    assert!(text.contains("2 views of cameras") && !error, "{text}");
    let records = |h: &Harness<'_, DriftApp>| {
        let doc = &h.state().drawing.editor.doc;
        let mut all: Vec<_> = doc
            .models()
            .map(|(_, m)| (m.at_marks(), m.camera.clone(), m.in_place))
            .collect();
        all.sort();
        all
    };
    let all = [
        (false, String::new(), true),
        (false, "South".to_owned(), false),
        (true, String::new(), false),
    ];
    assert_eq!(records(&h), all);
    // The table is where the model has it, in the plan; the walls, which the plan has, aren't.
    let over_plan = |h: &Harness<'_, DriftApp>| {
        let doc = &h.state().drawing.editor.doc;
        let (_, m) = doc.models().find(|(_, m)| m.in_place).unwrap();
        let v = &m.views[0];
        let mut drawn = drift_core::Bounds::EMPTY;
        for b in v.curves.iter().map(|c| c.shape.bounds()) {
            drawn.include(b.min + v.at);
            drawn.include(b.max + v.at);
        }
        (drawn.min, drawn.max)
    };
    let (lo, hi) = over_plan(&h);
    assert!(lo.distance(DVec2::new(1000.0, 1000.0)) < 1.0, "{lo:?}");
    assert!(hi.distance(DVec2::new(2500.0, 1800.0)) < 1.0, "{hi:?}");
    // One step to take back, and to do again.
    assert!(h.state_mut().drawing.editor.undo());
    assert_eq!(h.state().drawing.editor.doc, before);
    assert!(h.state_mut().drawing.editor.redo());
    assert_eq!(records(&h), all);
    // Moved in Blender, it is offered, and moves here.
    comes(&mut h, &path, &furnished(3.0), 2);
    assert!(offered(&h));
    h.get_by_label("Update views").click();
    h.run_steps(8);
    assert_eq!(records(&h), all);
    let (lo, _) = over_plan(&h);
    assert!(lo.distance(DVec2::new(3000.0, 1000.0)) < 1.0, "{lo:?}");
    let _ = std::fs::remove_dir_all(path.parent().unwrap());

    // With no mark in the drawing there is still that to draw.
    let Some((mut h, path, mark)) = harness("follow-sights-alone") else {
        return;
    };
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    ed.doc.remove_annotation(mark);
    ed.commit("No mark");
    comes(&mut h, &path, &furnished(1.0), 1);
    assert!(offered(&h));
    h.get_by_label("Update views").click();
    h.run_steps(8);
    let (text, error) = said(&h);
    assert!(
        text.starts_with("Drew from House.drift-model.obj") && !error,
        "{text}"
    );
    assert_eq!(records(&h), all[..2]);
    assert!(!offered(&h));
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

/// The record of views at a mark outlasts the mark and the views: what the cameras see is drawn
/// all the same, asked for or by itself.
#[test]
fn cameras_are_drawn_after_the_marks_and_their_views_are_gone() {
    for (name, by_itself) in [
        ("follow-gone-asked", false),
        ("follow-gone-by-itself", true),
    ] {
        let Some((mut h, path, mark)) = harness(name) else {
            return;
        };
        comes(&mut h, &path, &walls(Some(5.0)), 1);
        h.get_by_label("Update views").click();
        h.run_steps(8);
        let ed = &mut h.state_mut().drawing.editor;
        let (record, m) = ed.doc.models().next().unwrap();
        assert!(m.at_marks());
        let lines: Vec<_> = m.views.iter().flat_map(|v| &v.curves).collect();
        let lines: Vec<_> = lines.iter().filter_map(|c| c.id).collect();
        let view = m.views[0].view.unwrap();
        ed.doc.begin();
        ed.doc.delete(lines);
        ed.doc.remove_view(view);
        ed.doc.remove_annotation(mark);
        ed.commit("Delete view");
        assert!(ed.doc.models().any(|(id, _)| id == record));
        assert!(!ed.draws_at_marks());
        h.state_mut().model_by_itself = by_itself;
        comes(&mut h, &path, &furnished(1.0), 2);
        assert_eq!(offered(&h), !by_itself);
        if !by_itself {
            h.get_by_label("Update views").click();
            h.run_steps(8);
        }
        let (text, error) = said(&h);
        assert!(!error, "{text}");
        let doc = &h.state().drawing.editor.doc;
        assert!(doc.models().any(|(_, m)| m.camera == "South"), "{text}");
        assert!(doc.views().any(|(_, v)| v.name == "South"));
        assert!(!offered(&h));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }
}

/// With no mark ever drawn at, cameras are drawn by themselves too; and not where a dimension on
/// one would be lost: that is asked.
#[test]
fn cameras_are_drawn_by_themselves_with_no_mark() {
    let Some((mut h, path, mark)) = harness("follow-cameras-alone") else {
        return;
    };
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    ed.doc.remove_annotation(mark);
    ed.commit("No mark");
    h.state_mut().model_by_itself = true;
    comes(&mut h, &path, &furnished(1.0), 1);
    let (text, error) = said(&h);
    assert!(text.starts_with("Drew from") && !error, "{text}");
    // A dimension of the table in the plan, and then the table is gone but for something else.
    let ed = &mut h.state_mut().drawing.editor;
    let (_, m) = ed.doc.models().find(|(_, m)| m.in_place).unwrap();
    let line = m.views[0].curves.iter().find_map(|c| c.id).unwrap();
    let ends: Vec<_> = ed.doc.get(line).unwrap().kind.points().collect();
    ed.doc.begin();
    let c = Constraint::Distance {
        a: ends[0],
        b: ends[1],
        value: 1.0,
    };
    let id = ed.doc.add_constraint(c).unwrap();
    ed.doc.set_driven(id, true).unwrap();
    assert!(ed.commit("Dimension"));
    let other = furnished(1.0).replace("o Table", "o Stool");
    let other = other.lines().map(|l| match l.strip_prefix("v 2.5 ") {
        Some(rest) => format!("v 1.3 {rest}\n"),
        None => format!("{l}\n"),
    });
    comes(&mut h, &path, &other.collect::<String>(), 2);
    let kept = h.state().drawing.editor.doc.constraint(id).is_some();
    assert!(kept, "nothing is lost unasked");
}

/// Where the add-on says the cameras are while they are moved: `x` for South, `later` seconds from
/// now, and have it looked at.
fn moves(h: &mut Harness<'_, DriftApp>, model: &Path, x: f64, later: u64) {
    let camera = furnished(1.0);
    let camera = camera.lines().find(|l| l.starts_with("# camera")).unwrap();
    let camera = camera.replace("[2.5, -9, 1.2]", &format!("[{x}, -9, 1.2]"));
    let camera = camera.replace("\"width\": 12", "\"width\": 6");
    let path = model.with_file_name("House.drift-cameras");
    std::fs::write(&path, format!("# Drift cameras 1\n{camera}\n")).unwrap();
    let f = std::fs::File::options().write(true).open(&path).unwrap();
    f.set_modified(SystemTime::now() + Duration::from_secs(later))
        .unwrap();
    h.state_mut().look_at_model_now();
    h.run_steps(4);
}

/// A camera moved in Blender moves its view here, and nothing else; the whole move is one step.
#[test]
fn a_view_moves_with_its_camera_as_one_step() {
    let Some((mut h, path, _)) = harness("follow-moving") else {
        return;
    };
    let wide = |h: &Harness<'_, DriftApp>| {
        let doc = &h.state().drawing.editor.doc;
        let (_, m) = doc.models().find(|(_, m)| m.camera == "South").unwrap();
        let mut drawn = drift_core::Bounds::EMPTY;
        for b in m.views[0].curves.iter().map(|c| c.shape.bounds()) {
            drawn.include(b.min);
            drawn.include(b.max);
        }
        drawn.size().x.round()
    };
    let others = |h: &Harness<'_, DriftApp>| {
        let doc = &h.state().drawing.editor.doc;
        let all = doc.models().filter(|(_, m)| m.camera.is_empty());
        all.map(|(_, m)| m.clone()).collect::<Vec<_>>()
    };
    // What came from Blender isn't sent back as the plan's own lines: it would be loaded there each
    // time a camera moves.
    let link = |h: &Harness<'_, DriftApp>| {
        let file = drift_io::blender_link::link_file(&h.state().drawing.editor.doc, "House.drift");
        file.curves
    };
    let plan = link(&h);
    // Not by itself: it is as it was sent, and nothing more is offered.
    comes(&mut h, &path, &furnished(1.0), 1);
    h.get_by_label("Update views").click();
    h.run_steps(8);
    moves(&mut h, &path, 2.1, 2);
    assert!(!offered(&h));
    assert_eq!(wide(&h), 5250.0);
    // By itself. Its frame, 3 m to each side of it, ends within the right wall (5 to 5.25 m).
    let (sent, rest) = (h.state().drawing.editor.doc.clone(), others(&h));
    let depth = h.state().drawing.editor.history.undo_depth();
    h.state_mut().model_by_itself = true;
    for (k, x) in [2.1, 2.2, 2.05].into_iter().enumerate() {
        moves(&mut h, &path, x, 3 + k as u64);
        assert_eq!(wide(&h), ((3.0 + x) * 1000.0).round(), "at {x}");
        assert_eq!(others(&h), rest);
        assert_eq!(link(&h), plan, "at {x}");
        assert_eq!(h.state().drawing.editor.history.undo_depth(), depth + 1);
    }
    assert!(h.state_mut().drawing.editor.undo());
    assert_eq!(h.state().drawing.editor.doc, sent);
    assert!(h.state_mut().drawing.editor.redo());
    assert_eq!(wide(&h), 5050.0);
    // Something drawn in between is a step of its own.
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    ed.doc.add_point(DVec2::new(-50.0, -50.0));
    ed.commit("Point");
    moves(&mut h, &path, 2.1, 7);
    assert_eq!(wide(&h), 5100.0);
    assert_eq!(h.state().drawing.editor.history.undo_depth(), depth + 3);
    // The model sent after that has the cameras itself.
    comes(&mut h, &path, &furnished(1.0), 9);
    assert_eq!(wide(&h), 5250.0);
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

/// Where cameras stand while they are moved, each a name, where it is and how wide its frame is.
fn stand(h: &mut Harness<'_, DriftApp>, model: &Path, cameras: &[(&str, f64, f64)], later: u64) {
    let sent = furnished(1.0);
    let line = sent.lines().find(|l| l.starts_with("# camera")).unwrap();
    let mut text = "# Drift cameras 1\n".to_owned();
    for (name, x, wide) in cameras {
        let line = line.replace("[2.5, -9, 1.2]", &format!("[{x}, -9, 1.2]"));
        let line = line.replace("\"width\": 12", &format!("\"width\": {wide}"));
        text.push_str(&line.replace("\"South\"", &format!("{name:?}")));
        text.push('\n');
    }
    let path = model.with_file_name("House.drift-cameras");
    std::fs::write(&path, text).unwrap();
    let f = std::fs::File::options().write(true).open(&path).unwrap();
    f.set_modified(SystemTime::now() + Duration::from_secs(later))
        .unwrap();
    h.state_mut().status = None;
    look_again(h);
}

fn look_again(h: &mut Harness<'_, DriftApp>) {
    h.state_mut().look_at_model_now();
    h.run_steps(4);
}

/// How wide what a camera sees is, if it is drawn.
fn seen_by(h: &Harness<'_, DriftApp>, camera: &str) -> Option<f64> {
    let doc = &h.state().drawing.editor.doc;
    let (_, m) = doc
        .models()
        .find(|(id, m)| m.camera == camera && doc.model_is_drawn(*id))?;
    let mut drawn = drift_core::Bounds::EMPTY;
    for b in m.views[0].curves.iter().map(|c| c.shape.bounds()) {
        drawn.include(b.min);
        drawn.include(b.max);
    }
    Some(drawn.size().x.round())
}

/// Where the table is over the plan.
fn table(h: &Harness<'_, DriftApp>) -> Option<f64> {
    let doc = &h.state().drawing.editor.doc;
    let (_, m) = doc.models().find(|(_, m)| m.in_place)?;
    let v = &m.views[0];
    let left = v
        .curves
        .iter()
        .map(|c| c.shape.bounds().min.x)
        .fold(f64::INFINITY, f64::min);
    Some((left + v.at.x).round())
}

/// The same with no mark in the drawing, and views updated by themselves.
fn by_itself(test: &str) -> Option<(Harness<'static, DriftApp>, PathBuf)> {
    let (mut h, path, mark) = harness(test)?;
    h.state_mut().model_by_itself = true;
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    ed.doc.remove_annotation(mark);
    ed.commit("No mark");
    Some((h, path))
}

fn point(h: &mut Harness<'_, DriftApp>) {
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    ed.doc.add_point(DVec2::new(-50.0, -50.0));
    ed.commit("Point");
}

/// A mark with nothing of the model at it is no reason for a camera to have no view.
#[test]
fn a_mark_that_sees_nothing_holds_up_no_camera() {
    let Some((mut h, path, mark)) = harness("follow-misses") else {
        return;
    };
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    ed.doc.set_annotation(mark, section(9000.0)).unwrap();
    ed.commit("Mark away");
    h.state_mut().model_by_itself = true;
    comes(&mut h, &path, &furnished(1.0), 1);
    assert_eq!(seen_by(&h, "South"), Some(5250.0));
    for (k, x) in [2.1, 2.2].into_iter().enumerate() {
        stand(&mut h, &path, &[("South", x, 6.0)], 2 + k as u64);
        assert_eq!(seen_by(&h, "South"), Some(((3.0 + x) * 1000.0).round()));
        assert!(h.state().status.as_ref().is_none_or(|s| !s.error));
        assert!(!offered(&h));
    }
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

/// What is dimensioned on a camera's view never comes to say something else unasked, and what was
/// changed there by hand stays; the other cameras' views move all the same.
#[test]
fn a_view_with_something_on_it_that_would_change_waits_to_be_asked_for() {
    for by_hand in [false, true] {
        let name = format!("follow-holds-{by_hand}");
        let Some((mut h, path)) = by_itself(&name) else {
            return;
        };
        comes(&mut h, &path, &furnished(1.0), 1);
        stand(
            &mut h,
            &path,
            &[("East", 2.5, 12.0), ("South", 2.5, 12.0)],
            2,
        );
        assert_eq!(seen_by(&h, "East"), Some(5250.0), "sent as a view since");
        // The table's top, 1.5 m wide from 1 m.
        let ed = &mut h.state_mut().drawing.editor;
        let (_, m) = ed.doc.models().find(|(_, m)| m.camera == "South").unwrap();
        let top = m.views[0].curves.iter().find(|c| {
            let size = c.shape.bounds().size();
            size.y < 1e-6 && (size.x - 1500.0).abs() < 1.0
        });
        let line = top.unwrap().id.unwrap();
        let ends: Vec<_> = ed.doc.get(line).unwrap().kind.points().collect();
        ed.doc.begin();
        let mut dimension = None;
        if by_hand {
            let at = ed.doc.point(ends[0]).unwrap();
            ed.doc
                .set_point(ends[0], at + DVec2::new(0.0, 300.0))
                .unwrap();
        } else {
            let c = Constraint::Distance {
                a: ends[0],
                b: ends[1],
                value: 1.0,
            };
            let id = ed.doc.add_constraint(c).unwrap();
            ed.doc.set_driven(id, true).unwrap();
            dimension = Some(id);
        }
        ed.commit("On it");
        let was = seen_by(&h, "South");
        let kept = h.state().drawing.editor.doc.point(ends[0]);
        // Its frame cuts the table off now.
        for (k, x) in [4.9, 5.1].into_iter().enumerate() {
            let both = [("East", 2.1 + 0.1 * k as f64, 6.0), ("South", x, 6.0)];
            stand(&mut h, &path, &both, 3 + k as u64);
            assert_eq!(seen_by(&h, "South"), was);
            assert_eq!(h.state().drawing.editor.doc.point(ends[0]), kept);
            assert_eq!(
                seen_by(&h, "East"),
                Some(((3.0 + both[0].1) * 1000.0).round())
            );
            if let Some(id) = dimension {
                assert_eq!(read(&h, id), 1500);
            }
            // Said once, and there to be asked for.
            assert_eq!(h.state().status.is_some(), k == 0);
            assert!(h.state_mut().model_waits());
        }
        let ctx = h.ctx.clone();
        h.state_mut().run_command(&ctx, Command::UpdateModelViews);
        h.run_steps(4);
        assert_ne!(seen_by(&h, "South"), was);
        assert!(!h.state_mut().model_waits());
        if let Some(id) = dimension {
            assert_eq!(read(&h, id), 400);
        }
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }
}

/// A camera that moves is no answer to what was asked of the model, nor asks it again.
#[test]
fn a_moved_camera_leaves_what_was_answered_of_the_model() {
    let Some((mut h, path)) = by_itself("follow-undone-model") else {
        return;
    };
    comes(&mut h, &path, &furnished(1.0), 1);
    comes(&mut h, &path, &furnished(3.0), 2);
    assert_eq!(table(&h), Some(3000.0));
    assert!(h.state_mut().drawing.editor.undo());
    look_again(&mut h);
    assert_eq!(table(&h), Some(1000.0));
    point(&mut h);
    look_again(&mut h);
    stand(&mut h, &path, &[("South", 2.1, 6.0)], 3);
    stand(&mut h, &path, &[("South", 2.2, 6.0)], 4);
    assert_eq!(table(&h), Some(1000.0), "undone, it stays so");
    assert_eq!(seen_by(&h, "South"), Some(5200.0));
    let _ = std::fs::remove_dir_all(path.parent().unwrap());

    // Not now, for a model that would lose a dimension.
    let Some((mut h, path, _)) = harness("follow-not-now-then-move") else {
        return;
    };
    h.state_mut().model_by_itself = true;
    comes(&mut h, &path, &furnished(1.0), 1);
    dimensioned(&mut h);
    // (The right wall is gone.)
    let sent = furnished(1.0);
    let head: String = (sent.lines().take_while(|l| l.starts_with('#')))
        .map(|l| format!("{l}\n"))
        .collect();
    let v = drift_core::DVec3::new;
    let left = boxed(v(0.0, 0.0, 0.0), v(0.25, 4.0, 2.5));
    let table = boxed(v(1.0, 1.0, 0.0), v(2.5, 1.8, 0.75));
    let parts = [("Left", "Brick", left), ("Table", "Oak", table)];
    comes(&mut h, &path, &format!("{head}{}", obj_text(&parts)), 2);
    assert!(offered(&h));
    h.get_by_label("Not now").click();
    h.run_steps(4);
    for (k, x) in [-1.0, -0.9].into_iter().enumerate() {
        stand(&mut h, &path, &[("South", x, 6.0)], 3 + k as u64);
        assert!(!offered(&h), "asked again as a camera moved");
        assert_eq!(seen_by(&h, "South"), Some(((3.0 + x) * 1000.0).round()));
    }
    // Done after all, what it did is there to be read, however a camera moves.
    h.state_mut().update_at_marks_now();
    h.run_steps(4);
    assert!(h.query_by_label("Close").is_some());
    stand(&mut h, &path, &[("South", -0.95, 6.0)], 6);
    assert!(h.query_by_label("Close").is_some());
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

/// Only moves of cameras are one step with each other: not the first views, nor another model.
#[test]
fn taking_back_a_move_takes_back_nothing_else() {
    let Some((mut h, path)) = by_itself("follow-one-step") else {
        return;
    };
    comes(&mut h, &path, &furnished(1.0), 1);
    stand(&mut h, &path, &[("South", 2.1, 6.0)], 2);
    comes(&mut h, &path, &furnished(3.0), 3);
    let sent = seen_by(&h, "South");
    stand(&mut h, &path, &[("South", 2.2, 6.0)], 4);
    stand(&mut h, &path, &[("South", 2.05, 6.0)], 5);
    assert!(h.state_mut().drawing.editor.undo());
    assert_eq!((seen_by(&h, "South"), table(&h)), (sent, Some(3000.0)));
    // It isn't done again there, also once there is nothing to redo; it is where the camera goes next.
    look_again(&mut h);
    point(&mut h);
    look_again(&mut h);
    assert_eq!(seen_by(&h, "South"), sent);
    stand(&mut h, &path, &[("South", 2.15, 6.0)], 6);
    assert_eq!(seen_by(&h, "South"), Some(5150.0));
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

/// Not by itself any more, or the drawing opened again so: a view that followed its camera is right.
#[test]
fn a_view_that_followed_its_camera_is_not_taken_for_an_old_one() {
    let Some((mut h, path)) = by_itself("follow-then-not") else {
        return;
    };
    comes(&mut h, &path, &furnished(1.0), 1);
    stand(&mut h, &path, &[("South", 2.1, 6.0)], 2);
    h.state_mut().model_by_itself = false;
    look_again(&mut h);
    assert!(!offered(&h) && !h.state_mut().model_waits());
    h.state_mut().drawing.model_follow = Default::default();
    look_again(&mut h);
    assert!(!offered(&h) && !h.state_mut().model_waits());
    // Moved on, it isn't asked about, but it can be asked for.
    stand(&mut h, &path, &[("South", 2.2, 6.0)], 3);
    assert!(!offered(&h) && h.state_mut().model_waits());
    assert_eq!(seen_by(&h, "South"), Some(5100.0));
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, Command::UpdateModelViews);
    h.run_steps(4);
    assert_eq!(seen_by(&h, "South"), Some(5200.0));
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

/// A camera that sees nothing is said once, however the others move.
#[test]
fn a_camera_with_nothing_in_sight_is_said_once() {
    let Some((mut h, path)) = by_itself("follow-away") else {
        return;
    };
    comes(&mut h, &path, &furnished(1.0), 1);
    for (k, x) in [2.1, 2.2, 2.05].into_iter().enumerate() {
        let both = [("Away", 90.0, 6.0), ("South", x, 6.0)];
        stand(&mut h, &path, &both, 2 + k as u64);
        assert_eq!(seen_by(&h, "South"), Some(((3.0 + x) * 1000.0).round()));
        let said = h.state().status.as_ref().map(|s| s.text.clone());
        assert_eq!(said.is_some_and(|s| s.contains("Away")), k == 0, "at {x}");
        assert!(!h.state_mut().model_waits());
    }
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

/// Drawn on a thread of its own, a view gets to where its camera is, and the drawing can be worked on
/// meanwhile.
#[test]
fn views_are_drawn_beside_the_work() {
    let Some((mut h, path)) = by_itself("follow-thread") else {
        return;
    };
    comes(&mut h, &path, &furnished(1.0), 1);
    h.state_mut().drawing.model_follow.on_a_thread = true;
    let settles = |h: &mut Harness<'_, DriftApp>, wide: f64| {
        for _ in 0..400 {
            look_again(h);
            if seen_by(h, "South") == Some(wide) {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("never {wide}: {:?}", seen_by(h, "South"));
    };
    stand(&mut h, &path, &[("South", 2.1, 6.0)], 2);
    settles(&mut h, 5100.0);
    // Drawn on in between: what was being drawn still fits. Its view changed: it is drawn again.
    stand(&mut h, &path, &[("South", 2.2, 6.0)], 3);
    point(&mut h);
    settles(&mut h, 5200.0);
    stand(&mut h, &path, &[("South", 2.05, 6.0)], 4);
    stand(&mut h, &path, &[("South", 2.15, 6.0)], 5);
    settles(&mut h, 5150.0);
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}
