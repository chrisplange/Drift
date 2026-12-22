//! The Inspector for a sheet's own notes and dimensions: the drafting style rows, a note's
//! wrap width, each leader's end, a dimension's tolerance, and several edited at once.

use std::collections::BTreeSet;

use drift_core::{
    Anchor, ArrowStyle, Constraint, LeaderEnd, NoteStyle, SheetAnnotation, SheetAnnotationId,
    SheetLeader, StyleOverride, Tolerance,
};
use egui::accesskit::Role;
use egui_kittest::kittest::NodeT as _;

use super::*;
use crate::sheet_notes::tests::{Plan, plan};

const V: fn(f64, f64) -> DVec2 = DVec2::new;

/// The app showing the plan's sheet with what `add` put on it picked, and the Inspector open.
fn picked_on_sheet(
    add: impl FnOnce(&mut Plan) -> Vec<SheetAnnotationId>,
) -> Option<(Harness<'static, DriftApp>, Plan, Vec<SheetAnnotationId>)> {
    let mut h = harness()?;
    let mut p = plan();
    let ids = add(&mut p);
    h.state_mut().drawing.editor = drift_edit::editor::Editor::new(p.ed.doc.clone());
    h.state_mut().show_sheet(Some(p.sheet));
    h.state_mut().show_panel(Panel::Inspector);
    h.run();
    h.run();
    let set: BTreeSet<_> = ids.iter().copied().collect();
    h.state_mut().pick_sheet_annotations(set.clone());
    h.run();
    h.run();
    assert_eq!(h.state().picked_sheet_annotations(), set);
    Some((h, p, ids))
}

fn annotation(h: &Harness<'_, DriftApp>, p: &Plan, id: SheetAnnotationId) -> SheetAnnotation {
    let doc = &h.state().drawing.editor.doc;
    doc.sheet(p.sheet).expect("the sheet").annotations[&id].clone()
}

fn depth(h: &Harness<'_, DriftApp>) -> usize {
    h.state().drawing.editor.history.undo_depth()
}

fn click(h: &mut Harness<'_, DriftApp>, at: Pos2) {
    h.hover_at(at);
    h.run();
    for pressed in [true, false] {
        button(h, at, pressed);
        h.run();
    }
}

/// The widgets of `role` on the Inspector row whose label is `row`, left to right.
fn on_row(h: &Harness<'_, DriftApp>, row: &str, role: Role) -> Vec<egui::Rect> {
    let label = h
        .query_all_by_label(row)
        .next()
        .unwrap_or_else(|| panic!("the {row} row"))
        .rect();
    let mut found: Vec<egui::Rect> = h
        .query_all(egui_kittest::kittest::by().role(role))
        .map(|n| n.rect())
        .filter(|r| (r.center().y - label.center().y).abs() < 8.0 && r.left() > label.left())
        .collect();
    found.sort_by(|a, b| a.left().total_cmp(&b.left()));
    found
}

/// What the menu at `menu` shows as chosen.
fn menu_text(h: &Harness<'_, DriftApp>, menu: egui::Rect) -> String {
    let node = h
        .query_all(egui_kittest::kittest::by().role(Role::ComboBox))
        .find(|n| n.rect().center().distance(menu.center()) < 2.0)
        .expect("the menu");
    let node = node.accesskit_node();
    node.value().or_else(|| node.label()).unwrap_or_default()
}

/// Open the menu at `menu` and choose `item` from it.
fn choose(h: &mut Harness<'_, DriftApp>, menu: egui::Rect, item: &str) {
    click(h, menu.center());
    let at = h
        .query_all_by_label(item)
        .map(|n| n.rect())
        .filter(|r| !menu.contains(r.center()))
        .map(|r| r.center())
        .min_by(|a, b| {
            a.distance(menu.center())
                .total_cmp(&b.distance(menu.center()))
        })
        .unwrap_or_else(|| panic!("{item} in the menu"));
    click(h, at);
}

/// Type `text` into the number field on the row named `row`, and press Enter.
fn type_on_row(h: &mut Harness<'_, DriftApp>, row: &str, text: &str) {
    let field = *on_row(h, row, Role::SpinButton)
        .first()
        .unwrap_or_else(|| panic!("the {row} number"));
    click(h, field.center());
    h.event(Event::Key {
        key: Key::A,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: EguiModifiers::COMMAND,
    });
    h.event(Event::Text(text.into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    h.run();
}

/// Type `text` into the field at `field` a key at a time, a frame for each, and press Enter.
fn type_slowly(h: &mut Harness<'_, DriftApp>, field: egui::Rect, text: &str) {
    click(h, field.center());
    h.event(Event::Key {
        key: Key::A,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: EguiModifiers::COMMAND,
    });
    h.run();
    for c in text.chars() {
        h.event(Event::Text(c.into()));
        h.run();
    }
    h.key_press(Key::Enter);
    h.run();
    h.run();
}

/// The nearest widget of `role` under the row of `above`.
fn under(h: &Harness<'_, DriftApp>, above: egui::Rect, role: Role) -> egui::Rect {
    h.query_all(egui_kittest::kittest::by().role(role))
        .map(|n| n.rect())
        .filter(|r| r.center().y > above.bottom())
        .min_by(|a, b| a.center().y.total_cmp(&b.center().y))
        .expect("a widget under the row")
}

/// A sheet dimension of the plan's line, `out` from it, with `tolerance`.
fn toleranced(p: &mut Plan, out: f64, tolerance: Tolerance) -> SheetAnnotationId {
    let c = Constraint::Distance {
        a: p.a,
        b: p.b,
        value: 0.0,
    };
    let mut d = SheetAnnotation::dimension(p.port, c, Some(V(0.0, out)));
    if let SheetAnnotation::Dimension { note, .. } = &mut d {
        note.tolerance = tolerance;
    }
    p.ed.doc.add_sheet_annotation(p.sheet, d).unwrap()
}

fn tolerance_of(h: &Harness<'_, DriftApp>, p: &Plan, id: SheetAnnotationId) -> Tolerance {
    match annotation(h, p, id) {
        SheetAnnotation::Dimension { note, .. } => note.tolerance,
        other => panic!("a dimension: {other:?}"),
    }
}

fn look(a: &SheetAnnotation) -> StyleOverride {
    a.look()
}

#[test]
fn several_sheet_dimensions_take_one_arrow_style_in_one_undo_step() {
    let Some((mut h, p, ids)) = picked_on_sheet(|p| {
        let first = p.dimension();
        // A second, further out, with open arrows of its own.
        let c = Constraint::Distance {
            a: p.a,
            b: p.b,
            value: 0.0,
        };
        let mut second = SheetAnnotation::dimension(p.port, c, Some(V(0.0, -25.0)));
        second.set_look(StyleOverride {
            arrow: Some(ArrowStyle::Open),
            ..StyleOverride::default()
        });
        let second = p.ed.doc.add_sheet_annotation(p.sheet, second).unwrap();
        vec![first, second]
    }) else {
        return;
    };
    // Their own Inspector, the differing setting marked.
    assert!(h.query_by_label("2 sheet dimensions").is_some());
    let arrows = on_row(&h, "Arrows", Role::ComboBox);
    assert_eq!(arrows.len(), 1, "one Arrows menu");
    assert_eq!(
        menu_text(&h, arrows[0]),
        "Mixed",
        "the Arrows menu shows that they differ"
    );
    let before = depth(&h);
    let were: Vec<_> = ids.iter().map(|id| annotation(&h, &p, *id)).collect();
    choose(&mut h, arrows[0], "Tick");
    for id in &ids {
        assert_eq!(
            look(&annotation(&h, &p, *id)).arrow,
            Some(ArrowStyle::Tick),
            "both take the style"
        );
    }
    assert_eq!(depth(&h), before + 1, "one step for them all");
    assert_eq!(menu_text(&h, arrows[0]), "Tick", "no longer mixed");
    // A size of its own for both, typed: again one step.
    type_on_row(&mut h, "Arrow size", "4");
    for id in &ids {
        assert_eq!(look(&annotation(&h, &p, *id)).arrow_size, Some(4.0));
    }
    assert_eq!(depth(&h), before + 2);
    save_png("drift_ui_sheet_dimensions_inspector.png", &mut h);
    // Undo, twice: each as it was, the second's own open arrows among it.
    for _ in 0..2 {
        assert!(h.state_mut().drawing.editor.undo());
    }
    h.run();
    let now: Vec<_> = ids.iter().map(|id| annotation(&h, &p, *id)).collect();
    assert_eq!(now, were);
    assert_eq!(depth(&h), before);
}

#[test]
fn a_sheet_note_wraps_to_a_typed_width() {
    let Some((mut h, p, ids)) = picked_on_sheet(|p| vec![p.note()]) else {
        return;
    };
    let style = |h: &Harness<'_, DriftApp>| match annotation(h, &p, ids[0]) {
        SheetAnnotation::Note { style, .. } => style,
        other => panic!("a note: {other:?}"),
    };
    assert_eq!(style(&h).wrap, None);
    assert!(
        on_row(&h, "Wrap", Role::SpinButton).is_empty(),
        "no width until it wraps"
    );
    let before = depth(&h);
    // Ticked: it wraps, at the width a model note starts with.
    let tick = on_row(&h, "Wrap", Role::CheckBox);
    assert_eq!(tick.len(), 1, "the Wrap tick");
    click(&mut h, tick[0].center());
    assert_eq!(style(&h).wrap, Some(40.0));
    assert_eq!(depth(&h), before + 1);
    // A width typed.
    type_on_row(&mut h, "Wrap", "65");
    assert_eq!(
        style(&h),
        NoteStyle {
            wrap: Some(65.0),
            ..NoteStyle::default()
        },
        "only the wrap width changed"
    );
    assert_eq!(depth(&h), before + 2);
    // Unticked: whole lines again.
    let tick = on_row(&h, "Wrap", Role::CheckBox);
    click(&mut h, tick[0].center());
    assert_eq!(style(&h).wrap, None);
    assert_eq!(depth(&h), before + 3);
    assert!(h.state_mut().drawing.editor.undo());
    h.run();
    assert_eq!(style(&h).wrap, Some(65.0));
}

#[test]
fn a_tolerance_is_added_to_a_sheet_dimension_from_the_inspector() {
    let Some((mut h, p, ids)) = picked_on_sheet(|p| vec![p.dimension()]) else {
        return;
    };
    let tolerance = |h: &Harness<'_, DriftApp>| match annotation(h, &p, ids[0]) {
        SheetAnnotation::Dimension { note, .. } => note.tolerance,
        other => panic!("a dimension: {other:?}"),
    };
    assert_eq!(tolerance(&h), Tolerance::None);
    // The menu is there with nothing set, and no sizes under it.
    let menu = on_row(&h, "Tolerance", Role::ComboBox);
    assert_eq!(menu.len(), 1, "the Tolerance menu");
    assert!(h.query_by_label("±").is_none());
    let before = depth(&h);
    choose(&mut h, menu[0], "Symmetric");
    assert_eq!(tolerance(&h), Tolerance::Symmetric(0.1));
    assert_eq!(depth(&h), before + 1);
    // Its size, typed in the drawing's unit.
    let mm = h.state().drawing.editor.doc.units().length.mm_per_unit();
    type_on_row(&mut h, "±", "0.25");
    match tolerance(&h) {
        Tolerance::Symmetric(t) => assert!((t - 0.25 * mm).abs() < 1e-9, "{t}"),
        other => panic!("symmetric: {other:?}"),
    }
    assert_eq!(depth(&h), before + 2);
    save_png("drift_ui_sheet_dimension_tolerance.png", &mut h);
    // Back to None from the same menu.
    let menu = on_row(&h, "Tolerance", Role::ComboBox);
    choose(&mut h, menu[0], "None");
    assert_eq!(tolerance(&h), Tolerance::None);
    assert_eq!(depth(&h), before + 3);
    for _ in 0..3 {
        assert!(h.state_mut().drawing.editor.undo());
    }
    h.run();
    assert_eq!(tolerance(&h), Tolerance::None);
    assert_eq!(depth(&h), before);
}

#[test]
fn one_leader_of_a_sheet_note_gets_its_own_end() {
    let Some((mut h, p, ids)) = picked_on_sheet(|p| {
        // "DOOR" with two leaders: to the line's middle, and to its far end.
        let id = p.note();
        let mut note = p.ed.doc.sheet_annotation(p.sheet, id).unwrap().clone();
        if let SheetAnnotation::Note { leaders, .. } = &mut note {
            leaders.push(SheetLeader::through(p.port, Anchor::Point(p.b)));
        }
        p.ed.doc.set_sheet_annotation(p.sheet, id, note).unwrap();
        vec![id]
    }) else {
        return;
    };
    let ends = |h: &Harness<'_, DriftApp>| match annotation(h, &p, ids[0]) {
        SheetAnnotation::Note { leaders, .. } => {
            leaders.iter().map(|l| l.leader.end).collect::<Vec<_>>()
        }
        other => panic!("a note: {other:?}"),
    };
    assert_eq!(ends(&h), [LeaderEnd::Arrow, LeaderEnd::Arrow]);
    // The leaders' ends are set here alone: the Drafting style section has no Arrows menu
    // for a note (it would change nothing drawn), only the size and the colour.
    assert!(h.query_by_label("Arrows").is_none());
    assert!(h.query_by_label("Arrow size").is_some());
    // Each leader's row has a menu of its own, beside its Re-attach.
    let rows: Vec<egui::Rect> = h
        .query_all_by_label("Re-attach")
        .map(|n| n.rect())
        .collect();
    assert_eq!(rows.len(), 2, "a row for each leader");
    let menus: Vec<egui::Rect> = h
        .query_all(egui_kittest::kittest::by().role(Role::ComboBox))
        .map(|n| n.rect())
        .collect();
    let menu_of = |row: egui::Rect| {
        *menus
            .iter()
            .find(|m| (m.center().y - row.center().y).abs() < 8.0)
            .expect("the leader's end menu")
    };
    let before = depth(&h);
    choose(&mut h, menu_of(rows[1]), "Dot");
    assert_eq!(
        ends(&h),
        [LeaderEnd::Arrow, LeaderEnd::Dot],
        "only the second"
    );
    assert_eq!(depth(&h), before + 1);
    save_png("drift_ui_sheet_note_leader_ends.png", &mut h);
    // All leaders: the row above them sets every end, and showed that they differed.
    let all = on_row(&h, "All leaders", Role::ComboBox);
    assert_eq!(all.len(), 1, "the All leaders menu");
    assert_eq!(menu_text(&h, all[0]), "Mixed");
    choose(&mut h, all[0], "None");
    assert_eq!(ends(&h), [LeaderEnd::None, LeaderEnd::None]);
    assert_eq!(depth(&h), before + 2);
    assert!(h.state_mut().drawing.editor.undo());
    h.run();
    assert_eq!(ends(&h), [LeaderEnd::Arrow, LeaderEnd::Dot]);
}

#[test]
fn several_sheet_notes_take_one_frame_and_a_mixed_pick_shares_the_drafting_style() {
    let Some((mut h, p, ids)) = picked_on_sheet(|p| {
        let leader = p.note();
        let plain =
            p.ed.doc
                .add_sheet_annotation(p.sheet, SheetAnnotation::note("NOTE", V(80.0, 60.0)))
                .unwrap();
        vec![leader, plain, p.dimension()]
    }) else {
        return;
    };
    let (notes, dim) = (&ids[..2], ids[2]);
    // A note and a dimension among them: the drafting style rows they share.
    assert!(h.query_by_label("3 sheet annotations").is_some());
    assert!(h.query_by_label("Frame").is_none(), "not all notes");
    assert!(
        h.query_by_label("Tolerance").is_none(),
        "not all dimensions"
    );
    let before = depth(&h);
    let arrows = on_row(&h, "Arrows", Role::ComboBox);
    choose(&mut h, arrows[0], "Tick");
    for id in &ids {
        assert_eq!(annotation(&h, &p, *id).look().arrow, Some(ArrowStyle::Tick));
    }
    assert_eq!(depth(&h), before + 1);
    // The two notes alone: how their text is set, for both at once.
    h.state_mut()
        .pick_sheet_annotations(notes.iter().copied().collect());
    h.run();
    h.run();
    assert!(h.query_by_label("2 sheet notes").is_some());
    assert!(h.query_by_label("Arrows").is_none(), "nothing of a note's");
    let frame = on_row(&h, "Frame", Role::ComboBox);
    choose(&mut h, frame[0], "Rounded");
    for id in notes {
        match annotation(&h, &p, *id) {
            SheetAnnotation::Note { style, .. } => {
                assert_eq!(style.frame, drift_core::NoteFrame::Rounded);
            }
            other => panic!("a note: {other:?}"),
        }
    }
    assert_eq!(depth(&h), before + 2);
    assert!(h.state_mut().drawing.editor.undo());
    h.run();
    for id in notes {
        match annotation(&h, &p, *id) {
            SheetAnnotation::Note { style, .. } => {
                assert_eq!(style.frame, drift_core::NoteFrame::None);
            }
            other => panic!("a note: {other:?}"),
        }
    }
    assert_eq!(annotation(&h, &p, dim).look().arrow, Some(ArrowStyle::Tick));
}

#[test]
fn a_fit_typed_into_a_sheet_dimension_is_one_undo_step() {
    let Some((mut h, p, ids)) = picked_on_sheet(|p| vec![p.dimension()]) else {
        return;
    };
    let menu = on_row(&h, "Tolerance", Role::ComboBox);
    choose(&mut h, menu[0], "Fit");
    assert_eq!(tolerance_of(&h, &p, ids[0]), Tolerance::Fit("H7".into()));
    let before = depth(&h);
    // Typed a key at a time: one step for the run, as a suffix is.
    let menu = on_row(&h, "Tolerance", Role::ComboBox);
    let field = under(&h, menu[0], Role::TextInput);
    type_slowly(&mut h, field, "H7/g6");
    assert_eq!(tolerance_of(&h, &p, ids[0]), Tolerance::Fit("H7/g6".into()));
    assert_eq!(depth(&h), before + 1, "one step for the typing");
    assert!(h.state_mut().drawing.editor.undo());
    h.run();
    assert_eq!(tolerance_of(&h, &p, ids[0]), Tolerance::Fit("H7".into()));
    // A size typed a key at a time is one step too.
    let menu = on_row(&h, "Tolerance", Role::ComboBox);
    choose(&mut h, menu[0], "Symmetric");
    let before = depth(&h);
    let size = on_row(&h, "±", Role::SpinButton);
    type_slowly(&mut h, size[0], "0.25");
    let mm = h.state().drawing.editor.doc.units().length.mm_per_unit();
    assert_eq!(
        tolerance_of(&h, &p, ids[0]),
        Tolerance::Symmetric(0.25 * mm)
    );
    assert_eq!(depth(&h), before + 1);
}

#[test]
fn a_kind_chosen_for_mixed_tolerances_goes_to_them_all_even_the_firsts_own() {
    // Two that differ in size alone: the menu's Symmetric is what the first already has.
    let Some((mut h, p, ids)) = picked_on_sheet(|p| {
        vec![
            toleranced(p, -10.0, Tolerance::Symmetric(0.1)),
            toleranced(p, -25.0, Tolerance::Symmetric(0.2)),
        ]
    }) else {
        return;
    };
    assert!(h.query_by_label("2 sheet dimensions").is_some());
    let menu = on_row(&h, "Tolerance", Role::ComboBox);
    assert_eq!(menu_text(&h, menu[0]), "Mixed");
    assert!(h.query_by_label("±").is_none(), "no size while they differ");
    let before = depth(&h);
    choose(&mut h, menu[0], "Symmetric");
    for id in &ids {
        assert_eq!(tolerance_of(&h, &p, *id), Tolerance::Symmetric(0.1));
    }
    assert_eq!(depth(&h), before + 1, "one step for them both");
    let menu = on_row(&h, "Tolerance", Role::ComboBox);
    assert_eq!(menu_text(&h, menu[0]), "Symmetric", "no longer mixed");
    // Their size, typed a key at a time: both take it, in one step.
    let size = on_row(&h, "±", Role::SpinButton);
    type_slowly(&mut h, size[0], "0.25");
    let mm = h.state().drawing.editor.doc.units().length.mm_per_unit();
    for id in &ids {
        assert_eq!(tolerance_of(&h, &p, *id), Tolerance::Symmetric(0.25 * mm));
    }
    assert_eq!(depth(&h), before + 2);
    for _ in 0..2 {
        assert!(h.state_mut().drawing.editor.undo());
    }
    h.run();
    assert_eq!(tolerance_of(&h, &p, ids[0]), Tolerance::Symmetric(0.1));
    assert_eq!(tolerance_of(&h, &p, ids[1]), Tolerance::Symmetric(0.2));
    assert_eq!(depth(&h), before);
}

#[test]
fn none_chosen_for_mixed_tolerances_clears_them_all() {
    // The first has none already: None is still a choice, for the other.
    let Some((mut h, p, ids)) = picked_on_sheet(|p| {
        vec![
            toleranced(p, -10.0, Tolerance::None),
            toleranced(p, -25.0, Tolerance::Symmetric(0.1)),
        ]
    }) else {
        return;
    };
    let menu = on_row(&h, "Tolerance", Role::ComboBox);
    assert_eq!(menu_text(&h, menu[0]), "Mixed");
    let before = depth(&h);
    choose(&mut h, menu[0], "None");
    for id in &ids {
        assert_eq!(tolerance_of(&h, &p, *id), Tolerance::None);
    }
    assert_eq!(depth(&h), before + 1);
    let menu = on_row(&h, "Tolerance", Role::ComboBox);
    assert_eq!(menu_text(&h, menu[0]), "None");
    assert!(h.state_mut().drawing.editor.undo());
    h.run();
    assert_eq!(tolerance_of(&h, &p, ids[1]), Tolerance::Symmetric(0.1));
}

#[test]
fn a_tolerance_is_added_to_a_model_dimension_from_the_inspector() {
    let Some(mut h) = harness() else {
        return;
    };
    let p = plan();
    h.state_mut().drawing.editor = drift_edit::editor::Editor::new(p.ed.doc.clone());
    let c = Constraint::Distance {
        a: p.a,
        b: p.b,
        value: 1000.0,
    };
    let id = h
        .state_mut()
        .drawing
        .editor
        .add_dimension(c, Some(V(500.0, -200.0)))
        .unwrap();
    h.state_mut().drawing.selected_constraint = Some(id);
    h.state_mut().show_panel(Panel::Inspector);
    h.run();
    h.run();
    let tolerance = |h: &Harness<'_, DriftApp>| {
        let doc = &h.state().drawing.editor.doc;
        doc.dim_note(id)
            .map_or(Tolerance::None, |n| n.tolerance.clone())
    };
    assert_eq!(tolerance(&h), Tolerance::None);
    // The row is there with nothing set yet, and no sizes under it.
    let menu = on_row(&h, "Tolerance", Role::ComboBox);
    assert_eq!(menu.len(), 1, "the Tolerance menu");
    assert_eq!(menu_text(&h, menu[0]), "None");
    // (The one ± there is the chip that writes it before the value.)
    let sizes = |h: &Harness<'_, DriftApp>| h.query_all_by_label("±").count();
    assert_eq!(sizes(&h), 1);
    let before = depth(&h);
    choose(&mut h, menu[0], "Symmetric");
    assert_eq!(tolerance(&h), Tolerance::Symmetric(0.1));
    assert_eq!(depth(&h), before + 1);
    assert_eq!(sizes(&h), 2, "its size, under the menu");
    let menu = on_row(&h, "Tolerance", Role::ComboBox);
    choose(&mut h, menu[0], "None");
    assert_eq!(tolerance(&h), Tolerance::None);
    assert_eq!(depth(&h), before + 2);
    for _ in 0..2 {
        assert!(h.state_mut().drawing.editor.undo());
    }
    h.run();
    assert_eq!(tolerance(&h), Tolerance::None);
    assert_eq!(depth(&h), before);
}
