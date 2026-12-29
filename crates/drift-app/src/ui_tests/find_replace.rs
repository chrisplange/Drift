//! Find and replace, Select similar and Match properties: the window, the commands and the
//! clicks, on a sheet and in the model.

use std::collections::BTreeSet;

use drift_core::{
    Annotation, AnnotationId, AnnotationRef, ArrowStyle, Constraint, ConstraintId, DimNote,
    LeaderEnd, NoteFrame, NoteStyle, SheetAnnotation, SheetAnnotationId, SheetLeader,
    StyleOverride,
};
use egui::accesskit::Role;

use super::*;
use crate::commands::{Command, When};
use crate::sheet_notes::tests::{Plan, plan};

const V: fn(f64, f64) -> DVec2 = DVec2::new;

/// The app showing the plan's sheet, with what `add` put in the drawing.
fn on_sheet<T>(add: impl FnOnce(&mut Plan) -> T) -> Option<(Harness<'static, DriftApp>, Plan, T)> {
    let mut h = harness()?;
    let mut p = plan();
    let made = add(&mut p);
    h.state_mut().drawing.editor = drift_edit::editor::Editor::new(p.ed.doc.clone());
    h.state_mut().show_sheet(Some(p.sheet));
    h.run();
    h.run();
    Some((h, p, made))
}

fn run(h: &mut Harness<'_, DriftApp>, command: Command) {
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, command);
    h.run();
    h.run();
}

fn depth(h: &Harness<'_, DriftApp>) -> usize {
    h.state().drawing.editor.history.undo_depth()
}

fn status(h: &Harness<'_, DriftApp>) -> String {
    let status = h.state().status.as_ref();
    status.map(|s| s.text.clone()).unwrap_or_default()
}

fn click(h: &mut Harness<'_, DriftApp>, at: Pos2) {
    h.hover_at(at);
    h.run();
    for pressed in [true, false] {
        button(h, at, pressed);
        h.run();
    }
    h.run();
}

/// Click the widget called `label` in the window. (By its name, not the pointer: a press
/// inside a window keeps it repainting for as long as it is held.)
fn click_label(h: &mut Harness<'_, DriftApp>, label: &str) {
    h.get_by_label(label).click();
    h.run();
    h.run();
}

/// The window's `role` widget on the row called `row`: the nearest to the right of its name.
/// (The Inspector is further right, with rows of its own that may be as high up.)
fn on_row<'h>(h: &'h Harness<'_, DriftApp>, row: &str, role: Role) -> egui_kittest::Node<'h> {
    let label = h.get_by_label(row).rect();
    h.query_all(egui_kittest::kittest::by().role(role))
        .filter(|n| {
            let r = n.rect();
            (r.center().y - label.center().y).abs() < 8.0 && r.left() > label.left()
        })
        .min_by(|a, b| a.rect().left().total_cmp(&b.rect().left()))
        .unwrap_or_else(|| panic!("the {row} {role:?}"))
}

/// Type `text` into the window's field on the row called `row`.
fn type_in(h: &mut Harness<'_, DriftApp>, row: &str, text: &str) {
    on_row(h, row, Role::TextInput).focus();
    h.run();
    type_text(h, text);
    h.run();
}

/// Choose where the window looks.
fn look_in(h: &mut Harness<'_, DriftApp>, item: &str) {
    on_row(h, "Look in", Role::ComboBox).click();
    h.run();
    h.run();
    click_label(h, item);
}

fn sheet_note(h: &Harness<'_, DriftApp>, p: &Plan, id: SheetAnnotationId) -> SheetAnnotation {
    let doc = &h.state().drawing.editor.doc;
    doc.sheet_annotation(p.sheet, id).expect("the note").clone()
}

fn note_text(a: &SheetAnnotation) -> &str {
    match a {
        SheetAnnotation::Note { text, .. } => text,
        other => panic!("a note: {other:?}"),
    }
}

fn suffix(a: &SheetAnnotation) -> &str {
    match a {
        SheetAnnotation::Dimension { note, .. } => &note.suffix,
        other => panic!("a dimension: {other:?}"),
    }
}

/// Where a sheet annotation's text is on the screen.
fn text_at(h: &Harness<'_, DriftApp>, p: &Plan, id: SheetAnnotationId) -> Pos2 {
    let app = h.state();
    let doc = &app.drawing.editor.doc;
    let layouts = app.sheet_layouts(&h.ctx, doc.sheet(p.sheet).expect("the sheet"));
    let layout = layouts.iter().find(|l| l.id == id).expect("laid out");
    layout.text_rect().expect("its text").center()
}

struct Words {
    sheet_note: SheetAnnotationId,
    sheet_dim: SheetAnnotationId,
    other_note: SheetAnnotationId,
    model_note: AnnotationId,
    model_dim: ConstraintId,
}

/// Notes and dimensions with TYP in them: on the sheet a note and a dimension's suffix, in
/// the model a note and a dimension's suffix; and a note on the other sheet.
fn words(p: &mut Plan) -> Words {
    let doc = &mut p.ed.doc;
    let sheet_note = doc
        .add_sheet_annotation(
            p.sheet,
            SheetAnnotation::note("STUD WALL TYP", V(300.0, 60.0)),
        )
        .unwrap();
    let measure = Constraint::Distance {
        a: p.a,
        b: p.b,
        value: 1000.0,
    };
    let mut d = SheetAnnotation::dimension(p.port, measure, Some(V(0.0, -10.0)));
    if let SheetAnnotation::Dimension { note, .. } = &mut d {
        note.suffix = "TYP".into();
    }
    let sheet_dim = doc.add_sheet_annotation(p.sheet, d).unwrap();
    let other_note = doc
        .add_sheet_annotation(
            p.other,
            SheetAnnotation::note("typ. detail", V(100.0, 100.0)),
        )
        .unwrap();
    let model_note = doc
        .add_annotation(Annotation::Note {
            text: "TYP JOINT".into(),
            at: V(500.0, 200.0),
            leaders: Vec::new(),
            style: NoteStyle::default(),
        })
        .unwrap();
    let model_dim = doc.add_constraint(measure).unwrap();
    doc.set_dim_note(
        model_dim,
        Some(DimNote {
            prefix: "2×".into(),
            suffix: "TYP".into(),
            ..DimNote::default()
        }),
    );
    Words {
        sheet_note,
        sheet_dim,
        other_note,
        model_note,
        model_dim,
    }
}

#[test]
fn replace_all_changes_notes_and_dimension_suffixes_in_one_undo_step() {
    let Some((mut h, p, w)) = on_sheet(words) else {
        return;
    };
    let before = h.state().drawing.editor.doc.clone();
    run(&mut h, Command::FindReplace);
    assert!(h.state().drawing.find.is_open());
    // Opened on a sheet, it looks on that sheet.
    assert!(h.query_by_label("Type what to look for").is_some());
    type_in(&mut h, "Find", "TYP");
    assert!(h.query_by_label("Found 2 times in 2 places").is_some());
    assert!(h.query_by_label("A-101 · Note · STUD WALL TYP").is_some());
    assert!(h.query_by_label("A-101 · Dimension suffix · TYP").is_some());
    // The whole drawing: the model's and the other sheet's too.
    look_in(&mut h, "The whole drawing");
    assert!(h.query_by_label("Found 5 times in 5 places").is_some());
    assert!(h.query_by_label("Model · Note · TYP JOINT").is_some());
    save_png("drift_find_replace.png", &mut h);
    // In capitals only: the other sheet's "typ." is left out.
    click_label(&mut h, "Match case");
    assert!(h.query_by_label("Found 4 times in 4 places").is_some());
    type_in(&mut h, "Replace with", "TYPICAL");
    let was = depth(&h);
    click_label(&mut h, "Replace all");
    assert_eq!(status(&h), "Replaced 4 times in 4 places");
    assert_eq!(depth(&h), was + 1, "one undo step for all of them");
    assert_eq!(
        note_text(&sheet_note(&h, &p, w.sheet_note)),
        "STUD WALL TYPICAL"
    );
    assert_eq!(suffix(&sheet_note(&h, &p, w.sheet_dim)), "TYPICAL");
    {
        let doc = &h.state().drawing.editor.doc;
        assert!(
            matches!(doc.annotation(w.model_note), Some(Annotation::Note { text, .. }) if text == "TYPICAL JOINT")
        );
        let note = doc.dim_note(w.model_dim).expect("its texts");
        assert_eq!(
            (note.prefix.as_str(), note.suffix.as_str()),
            ("2×", "TYPICAL")
        );
        let other = doc.sheet_annotation(p.other, w.other_note).unwrap();
        assert_eq!(note_text(other), "typ. detail");
    }
    // TYP as a whole word is nowhere now: the window says so.
    click_label(&mut h, "Whole word");
    assert!(h.query_by_label("Nothing found").is_some());
    // One undo takes all of it back.
    h.state_mut().undo();
    h.run();
    assert_eq!(depth(&h), was);
    let doc = &h.state().drawing.editor.doc;
    assert_eq!(doc.sheet(p.sheet), before.sheet(p.sheet));
    assert_eq!(
        doc.annotation(w.model_note),
        before.annotation(w.model_note)
    );
    assert_eq!(doc.dim_note(w.model_dim), before.dim_note(w.model_dim));
}

#[test]
fn a_found_place_is_shown_and_picked_on_a_click() {
    let Some((mut h, p, w)) = on_sheet(words) else {
        return;
    };
    run(&mut h, Command::FindReplace);
    type_in(&mut h, "Find", "typ");
    look_in(&mut h, "The whole drawing");
    let was = depth(&h);
    // The model's note: the canvas goes to the model, with the note picked.
    click_label(&mut h, "Model · Note · TYP JOINT");
    assert!(!h.state().drawing.view.sheet_preview);
    assert_eq!(
        h.state().drawing.editor.selected_annotation,
        Some(w.model_note)
    );
    // The model's dimension.
    click_label(&mut h, "Model · Dimension suffix · TYP");
    assert_eq!(h.state().drawing.selected_constraint, Some(w.model_dim));
    assert_eq!(h.state().drawing.editor.selected_annotation, None);
    // The other sheet's note: that sheet, with the note picked.
    click_label(&mut h, "A-102 · Note · typ. detail");
    assert!(h.state().drawing.view.sheet_preview);
    assert_eq!(h.state().current_sheet(), Some(p.other));
    assert_eq!(
        h.state().picked_sheet_annotations(),
        BTreeSet::from([w.other_note])
    );
    assert_eq!(depth(&h), was, "looking changes nothing");
    // What is picked: only that note's words.
    look_in(&mut h, "What is picked");
    assert!(h.query_by_label("Found 1 time in 1 place").is_some());
    // Esc closes the window.
    h.key_press(Key::Escape);
    h.run();
    h.run();
    assert!(!h.state().drawing.find.is_open());
}

#[test]
fn what_is_picked_stays_looked_in_through_a_click_on_a_row() {
    let Some((mut h, p, w)) = on_sheet(words) else {
        return;
    };
    h.state_mut()
        .pick_sheet_annotations([w.sheet_note, w.sheet_dim].into());
    h.run();
    run(&mut h, Command::FindReplace);
    type_in(&mut h, "Find", "TYP");
    look_in(&mut h, "What is picked");
    assert!(h.query_by_label("Found 2 times in 2 places").is_some());
    // A click on one row picks that note alone; the list is still of both.
    click_label(&mut h, "A-101 · Note · STUD WALL TYP");
    assert_eq!(
        h.state().picked_sheet_annotations(),
        BTreeSet::from([w.sheet_note])
    );
    assert!(h.query_by_label("Found 2 times in 2 places").is_some());
    assert!(h.query_by_label("A-101 · Dimension suffix · TYP").is_some());
    // And Replace all changes both.
    type_in(&mut h, "Replace with", "TYPICAL");
    let was = depth(&h);
    click_label(&mut h, "Replace all");
    assert_eq!(status(&h), "Replaced 2 times in 2 places");
    assert_eq!(depth(&h), was + 1);
    assert_eq!(
        note_text(&sheet_note(&h, &p, w.sheet_note)),
        "STUD WALL TYPICAL"
    );
    assert_eq!(suffix(&sheet_note(&h, &p, w.sheet_dim)), "TYPICAL");
    // Something else picked on the canvas: that is what is looked in now.
    h.state_mut().pick_sheet_annotations([w.sheet_dim].into());
    h.run();
    h.run();
    assert!(h.query_by_label("Found 1 time in 1 place").is_some());
    assert!(
        h.query_by_label("A-101 · Note · STUD WALL TYPICAL")
            .is_none()
    );
}

#[test]
fn a_row_for_what_the_canvas_does_not_draw_picks_nothing() {
    let Some((mut h, p, w)) = on_sheet(words) else {
        return;
    };
    run(&mut h, Command::FindReplace);
    type_in(&mut h, "Find", "typ");
    look_in(&mut h, "The whole drawing");
    // Dimensions and notes switched off: the model's dimension isn't picked unseen.
    h.state_mut().show_dimensions = false;
    click_label(&mut h, "Model · Dimension suffix · TYP");
    assert_eq!(h.state().drawing.selected_constraint, None);
    assert!(h.state().drawing.view.sheet_preview, "the sheet stays");
    assert_eq!(
        status(&h),
        "Dimensions and notes are switched off on the canvas (Alt+D shows them)"
    );
    click_label(&mut h, "Model · Note · TYP JOINT");
    assert_eq!(h.state().drawing.editor.selected_annotation, None);
    // Shown again, but the note set not to show on the canvas: the same.
    h.state_mut().show_dimensions = true;
    {
        let ed = &mut h.state_mut().drawing.editor;
        let r = AnnotationRef::Annotation(w.model_note);
        let mut shown = ed.doc.shown(r);
        shown.canvas = false;
        ed.doc.begin();
        ed.doc.set_shown(r, shown);
        assert!(ed.commit("Hide"));
    }
    h.run();
    click_label(&mut h, "Model · Note · TYP JOINT");
    assert_eq!(h.state().drawing.editor.selected_annotation, None);
    assert_eq!(status(&h), "It is set not to show on the canvas");
    // The dimension is drawn: it is shown and picked.
    click_label(&mut h, "Model · Dimension suffix · TYP");
    assert_eq!(h.state().drawing.selected_constraint, Some(w.model_dim));
    // The model shown with Look in at This sheet: the model is looked in, not all of the
    // drawing.
    assert!(h.query_by_label("Found 5 times in 5 places").is_some());
    h.state_mut().drawing.find.look_in = crate::app::find_replace::LookIn::Sheet;
    h.run();
    h.run();
    assert!(h.query_by_label("Found 2 times in 2 places").is_some());
    let _ = p;
}

#[test]
fn a_sheet_notes_field_is_not_replaced_from_inside() {
    let Some((mut h, p, id)) = on_sheet(|p| {
        let note = SheetAnnotation::note("SEE {view} VIEW", V(300.0, 60.0));
        p.ed.doc.add_sheet_annotation(p.sheet, note).unwrap()
    }) else {
        return;
    };
    run(&mut h, Command::FindReplace);
    type_in(&mut h, "Find", "view");
    assert!(h.query_by_label("Found 1 time in 1 place").is_some());
    assert!(
        h.query_by_label("The sheet's own notes, dimensions and typed tables. What its views show of the model's is found in the model.")
            .is_some()
    );
    type_in(&mut h, "Replace with", "elevation");
    click_label(&mut h, "Replace all");
    assert_eq!(status(&h), "Replaced 1 time in 1 place");
    assert_eq!(note_text(&sheet_note(&h, &p, id)), "SEE {view} elevation");
}

#[test]
fn replaced_values_lists_the_dimensions_that_show_text() {
    let Some((mut h, p, eq)) = on_sheet(|p| {
        let plain = p.dimension();
        let c = Constraint::Distance {
            a: p.a,
            b: p.b,
            value: 0.0,
        };
        let mut d = SheetAnnotation::dimension(p.port, c, Some(V(0.0, -25.0)));
        if let SheetAnnotation::Dimension { note, .. } = &mut d {
            note.text = "EQ".into();
        }
        let eq = p.ed.doc.add_sheet_annotation(p.sheet, d).unwrap();
        let _ = plain;
        eq
    }) else {
        return;
    };
    run(&mut h, Command::FindReplace);
    click_label(&mut h, "Replaced values");
    assert!(
        h.query_by_label("1 dimension with a replaced value")
            .is_some()
    );
    let was = depth(&h);
    click_label(&mut h, "A-101 · Dimension replaced value · EQ");
    assert_eq!(h.state().picked_sheet_annotations(), BTreeSet::from([eq]));
    assert_eq!(h.state().current_sheet(), Some(p.sheet));
    assert_eq!(depth(&h), was);
}

fn boxed(bold: bool) -> NoteStyle {
    NoteStyle {
        frame: NoteFrame::Box,
        bold,
        ..NoteStyle::default()
    }
}

fn styled(p: &mut Plan, text: &str, at: DVec2, style: NoteStyle) -> SheetAnnotationId {
    let note = SheetAnnotation::Note {
        reads: None,
        keynote: None,
        text: text.into(),
        at,
        leaders: Vec::new(),
        style,
        look: StyleOverride::default(),
    };
    p.ed.doc.add_sheet_annotation(p.sheet, note).unwrap()
}

#[test]
fn select_similar_picks_every_sheet_note_with_the_same_frame() {
    let Some((mut h, p, ids)) = on_sheet(|p| {
        let a = styled(p, "KEYNOTE A", V(60.0, 60.0), boxed(false));
        let b = styled(p, "KEYNOTE B", V(120.0, 60.0), boxed(false));
        let c = styled(p, "KEYNOTE C", V(180.0, 60.0), boxed(false));
        let plain = styled(p, "PLAIN", V(240.0, 60.0), NoteStyle::default());
        let heavy = styled(p, "HEAVY", V(300.0, 60.0), boxed(true));
        let dim = p.dimension();
        // The same frame on the other sheet: not this sheet's.
        let note = SheetAnnotation::Note {
            reads: None,
            keynote: None,
            text: "ELSEWHERE".into(),
            at: V(60.0, 60.0),
            leaders: Vec::new(),
            style: boxed(false),
            look: StyleOverride::default(),
        };
        p.ed.doc.add_sheet_annotation(p.other, note).unwrap();
        [a, b, c, plain, heavy, dim]
    }) else {
        return;
    };
    let [a, b, c, plain, _heavy, dim] = ids;
    // Nothing picked: nothing to go by.
    assert!(!When::SimilarSource.holds(h.state_mut()));
    h.state_mut().pick_sheet_annotations([b].into());
    h.run();
    assert!(When::SimilarSource.holds(h.state_mut()));
    let was = depth(&h);
    run(&mut h, Command::SelectSimilar);
    assert_eq!(
        h.state().picked_sheet_annotations(),
        BTreeSet::from([a, b, c])
    );
    assert_eq!(status(&h), "3 picked that look alike");
    // The one it went by is still the one the Inspector shows.
    assert_eq!(h.state().picked_sheet_annotation(), Some((p.sheet, b)));
    // Several picked: which to go by isn't said.
    assert!(!When::SimilarSource.holds(h.state_mut()));
    // A note like no other, and the sheet's only dimension.
    for alone in [plain, dim] {
        h.state_mut().pick_sheet_annotations([alone].into());
        h.run();
        run(&mut h, Command::SelectSimilar);
        assert_eq!(
            h.state().picked_sheet_annotations(),
            BTreeSet::from([alone])
        );
        assert_eq!(status(&h), "Nothing else looks like it");
    }
    assert_eq!(depth(&h), was, "picking changes nothing");
}

#[test]
fn select_similar_picks_the_models_dimensions_with_the_same_arrows() {
    let Some(mut h) = harness() else { return };
    let (open_a, open_b, closed) = {
        let ed = &mut h.state_mut().drawing.editor;
        ed.doc.begin();
        let mut dim = |y: f64, open: bool| {
            let a = ed.doc.add_point(V(0.0, y));
            let b = ed.doc.add_point(V(100.0, y));
            ed.doc.add_line(a, b).unwrap();
            let value = 100.0;
            let id = ed
                .doc
                .add_constraint(Constraint::Distance { a, b, value })
                .unwrap();
            if open {
                let look = StyleOverride {
                    arrow: Some(ArrowStyle::Open),
                    ..StyleOverride::default()
                };
                ed.doc
                    .set_style_override(AnnotationRef::Dimension(id), look);
            }
            id
        };
        let ids = (dim(0.0, true), dim(50.0, true), dim(100.0, false));
        assert!(ed.commit("Dimensions"));
        ids
    };
    h.run();
    h.state_mut().drawing.selected_constraint = Some(open_a);
    h.run();
    run(&mut h, Command::SelectSimilar);
    let picked: BTreeSet<AnnotationRef> = h.state().picked_annotations().into_iter().collect();
    assert_eq!(
        picked,
        BTreeSet::from([
            AnnotationRef::Dimension(open_a),
            AnnotationRef::Dimension(open_b)
        ])
    );
    assert!(!picked.contains(&AnnotationRef::Dimension(closed)));
    assert_eq!(h.state().drawing.selected_constraint, Some(open_a));
}

#[test]
fn match_properties_copies_a_notes_style_to_another() {
    let Some((mut h, p, ids)) = on_sheet(|p| {
        // The source: boxed, bold, 5 mm high, wrapped, its leader ending in a dot.
        let mut lead = SheetLeader::on_paper(V(40.0, 40.0));
        lead.leader.end = LeaderEnd::Dot;
        lead.leader.shoulder = false;
        let source = SheetAnnotation::Note {
            reads: None,
            keynote: None,
            text: "SOURCE".into(),
            at: V(80.0, 60.0),
            leaders: vec![lead],
            style: NoteStyle {
                wrap: Some(30.0),
                ..boxed(true)
            },
            look: StyleOverride {
                text_height: Some(5.0),
                ..StyleOverride::default()
            },
        };
        let source = p.ed.doc.add_sheet_annotation(p.sheet, source).unwrap();
        let first = SheetAnnotation::Note {
            reads: None,
            keynote: None,
            text: "FIRST".into(),
            at: V(200.0, 60.0),
            leaders: vec![SheetLeader::on_paper(V(170.0, 40.0))],
            style: NoteStyle::default(),
            look: StyleOverride::default(),
        };
        let first = p.ed.doc.add_sheet_annotation(p.sheet, first).unwrap();
        let second = styled(p, "SECOND", V(320.0, 60.0), NoteStyle::default());
        [source, first, second]
    }) else {
        return;
    };
    let [source, first, second] = ids;
    // Nothing picked: nothing to take a look from.
    assert!(!When::MatchSource.holds(h.state_mut()));
    h.state_mut().pick_sheet_annotations([source].into());
    h.run();
    let was = depth(&h);
    let before = sheet_note(&h, &p, first);
    run(&mut h, Command::MatchProperties);
    assert!(h.state().matching_properties());
    assert!(h.query_by_label("Matching properties · End").is_some());
    assert_eq!(depth(&h), was, "taking the look changes nothing");
    // A click on another note gives it the look.
    let at = text_at(&h, &p, first);
    click(&mut h, at);
    assert_eq!(depth(&h), was + 1, "one undo step for a target");
    assert_eq!(status(&h), "Properties matched");
    match (sheet_note(&h, &p, first), &before) {
        (
            SheetAnnotation::Note {
                text,
                at,
                leaders,
                style,
                look,
                reads,
                keynote,
            },
            SheetAnnotation::Note {
                at: at_before,
                leaders: leaders_before,
                ..
            },
        ) => {
            assert_eq!(text, "FIRST", "never the words");
            assert_eq!((reads, keynote), (None, None));
            assert_eq!(at, *at_before);
            assert_eq!(style.frame, NoteFrame::Box);
            assert!(style.bold);
            assert_eq!(style.wrap, None, "its own width");
            assert_eq!(look.text_height, Some(5.0));
            assert_eq!(leaders.len(), 1);
            assert_eq!(leaders[0].leader.end, LeaderEnd::Dot);
            assert!(!leaders[0].leader.shoulder);
            assert_eq!(leaders[0].leader.to, leaders_before[0].leader.to);
        }
        other => panic!("notes: {other:?}"),
    }
    // And the next one clicked, a step of its own.
    let at = text_at(&h, &p, second);
    click(&mut h, at);
    assert_eq!(depth(&h), was + 2);
    match sheet_note(&h, &p, second) {
        SheetAnnotation::Note { text, style, .. } => {
            assert_eq!(text, "SECOND");
            assert!(style.bold && style.frame == NoteFrame::Box);
        }
        other => panic!("a note: {other:?}"),
    }
    // What a box (or a paste, or an undo) leaves picked is not a target: only a click is.
    h.state_mut().undo();
    h.run();
    assert_eq!(depth(&h), was + 1);
    h.state_mut().pick_sheet_annotations([first, second].into());
    h.run();
    h.run();
    assert_eq!(depth(&h), was + 1, "picking gives nothing a look");
    assert!(
        matches!(sheet_note(&h, &p, second), SheetAnnotation::Note { style, .. } if !style.bold)
    );
    // Picked as it is, a click on it does.
    let at = text_at(&h, &p, second);
    click(&mut h, at);
    assert_eq!(depth(&h), was + 2);
    assert!(
        matches!(sheet_note(&h, &p, second), SheetAnnotation::Note { style, .. } if style.bold)
    );
    // The first again: it looks that way already, so no step.
    let at = text_at(&h, &p, first);
    click(&mut h, at);
    assert_eq!(depth(&h), was + 2);
    assert_eq!(status(&h), "It looks that way already");
    // One undo takes back the last target only.
    h.state_mut().undo();
    h.run();
    assert_eq!(depth(&h), was + 1);
    assert!(
        matches!(sheet_note(&h, &p, second), SheetAnnotation::Note { style, .. } if !style.bold)
    );
    assert!(h.state().matching_properties(), "still in hand");
    // Esc ends it, and only that: what is picked stays picked.
    h.key_press(Key::Escape);
    h.run();
    h.run();
    assert!(!h.state().matching_properties());
    assert!(h.query_by_label("Matching properties · End").is_none());
    assert!(!h.state().picked_sheet_annotations().is_empty());
    // A click now only picks.
    let at = text_at(&h, &p, second);
    click(&mut h, at);
    assert_eq!(depth(&h), was + 1);
    assert_eq!(
        h.state().picked_sheet_annotations(),
        BTreeSet::from([second])
    );
    let _ = source;
}

/// Where a model dimension's text is on the canvas.
fn model_dim_at(h: &Harness<'_, DriftApp>, id: ConstraintId) -> Pos2 {
    let painter = egui::Painter::new(
        h.ctx.clone(),
        egui::LayerId::background(),
        h.state().drawing.view.canvas_rect,
    );
    let dims = h.state().layout_dimensions(&painter, &screen_map(h));
    let dim = dims.iter().find(|d| d.id == Some(id)).expect("laid out");
    dim.text_rect.center()
}

#[test]
fn match_properties_gives_a_model_dimension_anothers_arrows() {
    let Some(mut h) = harness() else { return };
    let (from, to) = {
        let ed = &mut h.state_mut().drawing.editor;
        ed.doc.begin();
        let mut dim = |y: f64| {
            let a = ed.doc.add_point(V(0.0, y));
            let b = ed.doc.add_point(V(100.0, y));
            ed.doc.add_line(a, b).unwrap();
            let value = 100.0;
            ed.doc
                .add_constraint(Constraint::Distance { a, b, value })
                .unwrap()
        };
        let ids = (dim(0.0), dim(60.0));
        let look = StyleOverride {
            arrow: Some(ArrowStyle::Open),
            ..StyleOverride::default()
        };
        ed.doc
            .set_style_override(AnnotationRef::Dimension(ids.0), look);
        assert!(ed.commit("Dimensions"));
        ids
    };
    h.state_mut().drawing.selected_constraint = Some(from);
    h.run();
    let was = depth(&h);
    run(&mut h, Command::MatchProperties);
    assert!(h.state().matching_properties());
    // Picked some other way than by a click (a box, a paste, an undo): not a target.
    h.state_mut().drawing.selected_constraint = Some(to);
    h.run();
    h.run();
    assert_eq!(depth(&h), was);
    assert!(h.state().matching_properties());
    // A click on the other dimension, picked as it is: it takes the arrows.
    let at = model_dim_at(&h, to);
    click(&mut h, at);
    let arrow = |h: &Harness<'_, DriftApp>| {
        let doc = &h.state().drawing.editor.doc;
        doc.style_override(AnnotationRef::Dimension(to)).arrow
    };
    assert_eq!(arrow(&h), Some(ArrowStyle::Open));
    assert_eq!(depth(&h), was + 1);
    assert_eq!(status(&h), "Properties matched");
    // Undone, it is still picked; a click on it again gives it the look again.
    h.state_mut().undo();
    h.run();
    assert_eq!(arrow(&h), None);
    assert_eq!(h.state().drawing.selected_constraint, Some(to));
    let at = model_dim_at(&h, to);
    click(&mut h, at);
    assert_eq!(arrow(&h), Some(ArrowStyle::Open));
    assert_eq!(depth(&h), was + 1);
    // Another tool taken up lets it go.
    h.state_mut().set_tool(ToolKind::Line);
    h.run();
    assert!(!h.state().matching_properties());
}

#[test]
fn the_window_keeps_its_height_as_the_words_are_typed() {
    let Some((mut h, _, _)) = on_sheet(words) else {
        return;
    };
    run(&mut h, Command::FindReplace);
    look_in(&mut h, "The whole drawing");
    let placed_at = |h: &Harness<'_, DriftApp>| {
        (
            h.get_by_label("Close window").rect(),
            h.get_by_label("Close").rect(),
        )
    };
    let before = placed_at(&h);
    for typed in ["t", "typ", "typ joint", "typ jointed"] {
        h.state_mut().drawing.find.find.words = typed.into();
        for frame in 0..4 {
            h.run_steps(1);
            assert_eq!(placed_at(&h), before, "{typed}, frame {frame}");
        }
    }
    assert!(h.query_by_label("Nothing found").is_some());
}
