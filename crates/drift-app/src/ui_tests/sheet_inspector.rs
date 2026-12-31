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
    // (Tall enough for the Inspector's last rows in any computer's font.)
    let mut h = harness_tabs_only(1280.0, crate::ui_tests::sheet_annotations::TALL)?;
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

/// The leaders of note `id`.
fn leaders(h: &Harness<'_, DriftApp>, p: &Plan, id: SheetAnnotationId) -> Vec<drift_core::Leader> {
    match annotation(h, p, id) {
        SheetAnnotation::Note { leaders, .. } => leaders.iter().map(|l| l.leader).collect(),
        other => panic!("a note: {other:?}"),
    }
}

/// `p`'s note with a second leader, to the line's far end.
fn two_leaders(p: &mut Plan) -> SheetAnnotationId {
    let id = p.note();
    let mut note = p.ed.doc.sheet_annotation(p.sheet, id).unwrap().clone();
    if let SheetAnnotation::Note { leaders, .. } = &mut note {
        leaders.push(SheetLeader::through(p.port, Anchor::Point(p.b)));
    }
    p.ed.doc.set_sheet_annotation(p.sheet, id, note).unwrap();
    id
}

#[test]
fn a_leader_takes_a_box_end_and_a_size_of_its_own() {
    use drift_core::Attach;
    let Some((mut h, p, ids)) = picked_on_sheet(|p| vec![two_leaders(p)]) else {
        return;
    };
    let id = ids[0];
    let before = depth(&h);
    // Pick the second leader, by its row.
    h.state_mut().drawing.view.sheet_leader = Some((id, 1));
    h.run();
    h.run();
    let row = h
        .query_all_by_label("Re-attach")
        .map(|n| n.rect())
        .max_by(|a, b| a.center().y.total_cmp(&b.center().y))
        .expect("the second leader's row");
    let menu = h
        .query_all(egui_kittest::kittest::by().role(Role::ComboBox))
        .map(|n| n.rect())
        .find(|m| (m.center().y - row.center().y).abs() < 8.0)
        .expect("its end menu");
    choose(&mut h, menu, "Box");
    assert_eq!(depth(&h), before + 1);
    let tick = on_row(&h, "End size", Role::CheckBox);
    assert_eq!(tick.len(), 1);
    click(&mut h, tick[0].center());
    // It begins at the note's arrow size.
    let arrow_size = p.ed.doc.draft_style().arrow_size;
    assert_eq!(leaders(&h, &p, id)[1].size, Some(arrow_size));
    assert_eq!(depth(&h), before + 2);
    let field = on_row(&h, "End size", Role::SpinButton)[0];
    type_slowly(&mut h, field, "5");
    let now = leaders(&h, &p, id);
    assert_eq!((now[1].end, now[1].size), (LeaderEnd::Box, Some(5.0)));
    assert_eq!(depth(&h), before + 3, "typing is one step");
    // The first still follows the note.
    assert_eq!((now[0].end, now[0].size), (LeaderEnd::Arrow, None));
    save_png("drift_ui_sheet_leader_box.png", &mut h);
    // With none picked, a row goes to both.
    h.state_mut().drawing.view.sheet_leader = None;
    h.run();
    h.run();
    h.get_by_label("Attach").scroll_to_me();
    h.run();
    h.run();
    let menu = on_row(&h, "Attach", Role::ComboBox)[0];
    choose(&mut h, menu, "Underline");
    let now = leaders(&h, &p, id);
    assert!(now.iter().all(|l| l.attach == Attach::Underline));
    assert_eq!((now[0].size, now[1].size), (None, Some(5.0)));
    assert_eq!(depth(&h), before + 4);
    // In a frame there is no line to run under: it lands at the top, and says so.
    let menu = on_row(&h, "Frame", Role::ComboBox)[0];
    choose(&mut h, menu, "Hexagon");
    let menu = on_row(&h, "Attach", Role::ComboBox)[0];
    assert_eq!(menu_text(&h, menu), "Top");
    click(&mut h, menu.center());
    assert!(h.query_by_label("Bottom").is_some());
    assert!(
        h.query_by_role_and_label(Role::Button, "Underline")
            .is_none()
    );
}

#[test]
fn a_size_typed_for_several_notes_leaders_is_one_undo_step() {
    let Some((mut h, p, ids)) = picked_on_sheet(|p| {
        let first = two_leaders(p);
        let mut second = SheetAnnotation::note("NOTE", V(80.0, 60.0));
        if let SheetAnnotation::Note { leaders, .. } = &mut second {
            leaders.push(SheetLeader::through(p.port, Anchor::Point(p.a)));
        }
        let second = p.ed.doc.add_sheet_annotation(p.sheet, second).unwrap();
        vec![first, second]
    }) else {
        return;
    };
    let before = depth(&h);
    let tick = on_row(&h, "End size", Role::CheckBox)[0];
    click(&mut h, tick.center());
    let field = on_row(&h, "End size", Role::SpinButton)[0];
    type_slowly(&mut h, field, "12");
    for id in &ids {
        assert!(leaders(&h, &p, *id).iter().all(|l| l.size == Some(12.0)));
    }
    assert_eq!(depth(&h), before + 2, "the tick, then the typing");
}

#[test]
fn a_sheet_dimension_takes_a_different_head_at_each_end() {
    let Some((mut h, p, ids)) = picked_on_sheet(|p| vec![p.dimension()]) else {
        return;
    };
    let id = ids[0];
    let before = depth(&h);
    assert!(h.query_by_label("Start").is_none());
    let menu = on_row(&h, "Arrows", Role::ComboBox)[0];
    choose(&mut h, menu, "Different ends");
    assert!(h.query_by_label("Arrows").is_none());
    let drawn = p.ed.doc.draft_style().arrow;
    assert_eq!(look(&annotation(&h, &p, id)).arrow_far, Some(drawn));
    let (start, end) = (
        on_row(&h, "Start", Role::ComboBox)[0],
        on_row(&h, "End", Role::ComboBox)[0],
    );
    assert_eq!(menu_text(&h, start), menu_text(&h, end));
    choose(&mut h, end, "Open dot");
    let now = look(&annotation(&h, &p, id));
    assert_eq!(
        (now.arrow, now.arrow_far),
        (None, Some(ArrowStyle::OpenDot))
    );
    assert_eq!(depth(&h), before + 2);
    save_png("drift_ui_sheet_dimension_two_heads.png", &mut h);
    // The last of the menu is in reach.
    let start = on_row(&h, "Start", Role::ComboBox)[0];
    choose(&mut h, start, "None");
    assert_eq!(look(&annotation(&h, &p, id)).arrow, Some(ArrowStyle::None));
    // Its reset arrow makes the ends match again, and it is one row.
    let end = on_row(&h, "End", Role::Button);
    let reset = *end.last().expect("its reset arrow");
    click(&mut h, reset.center());
    assert_eq!(look(&annotation(&h, &p, id)).arrow_far, None);
    assert!(h.query_by_label("End").is_none());
    assert_eq!(on_row(&h, "Arrows", Role::ComboBox).len(), 1);
}

#[test]
fn a_radius_is_not_offered_different_ends() {
    let Some((mut h, _, _)) = picked_on_sheet(|p| {
        let c = p.ed.doc.add_point(V(0.0, 0.0));
        let curve = p.ed.doc.add_circle(c, 40.0).unwrap();
        let radius = SheetAnnotation::dimension(
            p.port,
            Constraint::Radius { curve, value: 0.0 },
            Some(V(10.0, 10.0)),
        );
        vec![p.ed.doc.add_sheet_annotation(p.sheet, radius).unwrap()]
    }) else {
        return;
    };
    let menu = on_row(&h, "Arrows", Role::ComboBox)[0];
    click(&mut h, menu.center());
    assert!(h.query_by_label("Heavy tick").is_some(), "the menu is open");
    assert!(h.query_by_label("Different ends").is_none());
}

#[test]
fn an_end_size_past_the_fields_range_stays_until_it_is_typed_over() {
    let Some((mut h, p, ids)) = picked_on_sheet(|p| {
        let id = two_leaders(p);
        let mut note = p.ed.doc.sheet_annotation(p.sheet, id).unwrap().clone();
        if let SheetAnnotation::Note { leaders, .. } = &mut note {
            leaders[0].leader.size = Some(25.0);
            leaders[1].leader.size = Some(5.0);
        }
        p.ed.doc.set_sheet_annotation(p.sheet, id, note).unwrap();
        vec![id]
    }) else {
        return;
    };
    let sizes = |h: &Harness<'_, DriftApp>| -> Vec<Option<f64>> {
        leaders(h, &p, ids[0]).iter().map(|l| l.size).collect()
    };
    // Shown Mixed, and shown alone: neither is an edit.
    let before = depth(&h);
    assert_eq!(sizes(&h), [Some(25.0), Some(5.0)]);
    h.state_mut().drawing.view.sheet_leader = Some((ids[0], 0));
    h.run();
    h.run();
    assert_eq!(sizes(&h), [Some(25.0), Some(5.0)]);
    assert_eq!(depth(&h), before);
    // Each leader's typing is a step of its own.
    for (row, text) in [(0, "4"), (1, "6")] {
        let mut rows: Vec<egui::Rect> = h
            .query_all_by_label("Re-attach")
            .map(|n| n.rect())
            .collect();
        rows.sort_by(|a, b| a.center().y.total_cmp(&b.center().y));
        // (Its row's button is at the left of the line.)
        click(&mut h, egui::pos2(1000.0, rows[row].center().y));
        assert_eq!(h.state().drawing.view.sheet_leader, Some((ids[0], row)));
        let field = on_row(&h, "End size", Role::SpinButton)[0];
        type_slowly(&mut h, field, text);
    }
    assert_eq!(sizes(&h), [Some(4.0), Some(6.0)]);
    assert_eq!(depth(&h), before + 2);
}

/// The drawing's named styles (#805), by name.
fn style_names(h: &Harness<'_, DriftApp>) -> Vec<String> {
    let styles = h.state().drawing.editor.doc.named_styles();
    styles.values().map(|s| s.name.clone()).collect()
}

#[test]
fn picking_a_style_for_a_sheet_dimension_changes_its_arrows() {
    use drift_core::NamedStyle;
    let ticks = StyleOverride {
        arrow: Some(ArrowStyle::Tick),
        ..Default::default()
    };
    let Some((mut h, p, ids)) = picked_on_sheet(|p| {
        for (name, note) in [("Door sizes", None), ("Finishes", Some(Default::default()))] {
            let style = NamedStyle {
                name: name.into(),
                look: ticks,
                note,
            };
            p.ed.doc.add_named_style(style).unwrap();
        }
        vec![p.dimension()]
    }) else {
        return;
    };
    let steps = depth(&h);
    let menu = on_row(&h, "Named style", Role::ComboBox)[0];
    assert_eq!(menu_text(&h, menu), "None");
    click(&mut h, menu.center());
    assert!(
        h.query_by_label("Finishes").is_none(),
        "that one is for notes"
    );
    save_png("drift_ui_named_style_menu.png", &mut h);
    h.get_by_label("Door sizes").click();
    h.run();
    h.run();
    let now = look(&annotation(&h, &p, ids[0]));
    assert_eq!(now.arrow, Some(ArrowStyle::Tick));
    assert!(now.named.is_some());
    assert_eq!(depth(&h), steps + 1, "one undo step");
    // An arrow of its own, then the style's again.
    let arrows = on_row(&h, "Arrows", Role::ComboBox)[0];
    assert_eq!(menu_text(&h, arrows), "Tick");
    choose(&mut h, arrows, "Open arrow");
    assert_eq!(
        look(&annotation(&h, &p, ids[0])).arrow,
        Some(ArrowStyle::Open)
    );
    assert!(
        h.query_by_label("Door sizes, 1 setting changed here")
            .is_some()
    );
    save_png("drift_ui_named_style.png", &mut h);
    h.get_by_label("Reset all").scroll_to_me();
    h.run();
    h.get_by_label("Reset all").click();
    h.run();
    assert_eq!(look(&annotation(&h, &p, ids[0])), now);
    // Following none, it stays as it looks.
    let menu = on_row(&h, "Named style", Role::ComboBox)[0];
    choose(&mut h, menu, "None");
    assert_eq!(look(&annotation(&h, &p, ids[0])), ticks);
}

#[test]
fn a_style_made_from_one_dimension_is_changed_from_it_for_them_all() {
    let Some((mut h, p, ids)) = picked_on_sheet(|p| {
        let first = p.dimension();
        let mut open = p.ed.doc.sheet_annotation(p.sheet, first).unwrap().clone();
        open.set_look(StyleOverride {
            arrow: Some(ArrowStyle::Open),
            ..Default::default()
        });
        p.ed.doc.set_sheet_annotation(p.sheet, first, open).unwrap();
        let second = p.dimension();
        vec![first, second]
    }) else {
        return;
    };
    // A style that looks as the first does, for both.
    let menu = on_row(&h, "Named style", Role::ComboBox)[0];
    click(&mut h, menu.center());
    h.get_by_label("New style name").click();
    h.run();
    h.event(Event::Text("Sizes".into()));
    h.run();
    h.get_by_label("Add style").click();
    h.run();
    h.run();
    assert_eq!(style_names(&h), ["Sizes"]);
    for id in &ids {
        let look = look(&annotation(&h, &p, *id));
        assert_eq!(look.arrow, Some(ArrowStyle::Open));
        assert!(look.named.is_some());
    }
    // One of them changed, and the style from it: the other follows.
    h.state_mut().pick_sheet_annotations([ids[0]].into());
    h.run();
    h.run();
    let arrows = on_row(&h, "Arrows", Role::ComboBox)[0];
    choose(&mut h, arrows, "Tick");
    assert_eq!(
        look(&annotation(&h, &p, ids[1])).arrow,
        Some(ArrowStyle::Open)
    );
    let steps = depth(&h);
    h.get_by_label("Update style").scroll_to_me();
    h.run();
    h.get_by_label("Update style").click();
    h.run();
    h.run();
    assert_eq!(
        look(&annotation(&h, &p, ids[1])).arrow,
        Some(ArrowStyle::Tick)
    );
    assert_eq!(depth(&h), steps + 1);
    assert!(
        h.query_by_label("Update style").is_none(),
        "nothing of its own now"
    );
    h.state_mut().undo();
    h.run();
    assert_eq!(
        look(&annotation(&h, &p, ids[1])).arrow,
        Some(ArrowStyle::Open)
    );
}

#[test]
fn a_style_is_renamed_changed_and_deleted_in_drawing_settings() {
    use drift_core::NamedStyle;
    let Some((mut h, p, ids)) = picked_on_sheet(|p| {
        let style = |name: &str| NamedStyle {
            name: name.into(),
            ..Default::default()
        };
        let id = p.ed.doc.add_named_style(style("Sizes")).unwrap();
        p.ed.doc.add_named_style(style("Levels")).unwrap();
        let dim = p.dimension();
        let mut a = p.ed.doc.sheet_annotation(p.sheet, dim).unwrap().clone();
        a.set_look(StyleOverride {
            named: Some(id),
            ..Default::default()
        });
        p.ed.doc.set_sheet_annotation(p.sheet, dim, a).unwrap();
        vec![dim]
    }) else {
        return;
    };
    // (Nothing picked: the Inspector has no rows of the same names.)
    h.state_mut().pick_sheet_annotations(Default::default());
    h.state_mut().drawing.open_style = h
        .state()
        .drawing
        .editor
        .doc
        .named_style_called("Sizes", false);
    crate::ui_tests::open_drawing_settings_on(&mut h, crate::app::start_ui::DrawingPage::Styles);
    h.run();
    h.run();
    h.get_by_label("Delete style").scroll_to_me();
    h.run();
    h.run();
    save_png("drift_ui_named_styles.png", &mut h);
    // Its arrows: what follows it takes them. (The drawing's own row is the first one.)
    let arrows = h.query_all_by_label("Arrows").last().expect("the row");
    arrows.scroll_to_me();
    h.run();
    h.run();
    let tick = |h: &mut Harness<'_, DriftApp>| {
        let label = h
            .query_all_by_label("Arrows")
            .last()
            .expect("the row")
            .rect();
        let menu = h
            .query_all(egui_kittest::kittest::by().role(Role::ComboBox))
            .map(|n| n.rect())
            .find(|r| (r.center().y - label.center().y).abs() < 8.0 && r.left() > label.left())
            .expect("its menu");
        // (A menu over a dialog fades in: more frames than `run` allows.)
        for at in [Some(menu.center()), None] {
            let at = at.unwrap_or_else(|| h.get_by_label("Tick").rect().center());
            h.hover_at(at);
            h.run_steps(12);
            for pressed in [true, false] {
                button(h, at, pressed);
                h.run_steps(12);
            }
        }
    };
    tick(&mut h);
    assert_eq!(
        look(&annotation(&h, &p, ids[0])).arrow,
        Some(ArrowStyle::Tick)
    );
    // Its name: another's is refused, a free one taken.
    for (typed, names) in [
        ("Levels", ["Sizes", "Levels"]),
        ("Widths", ["Widths", "Levels"]),
    ] {
        h.get_by_label("Style name").scroll_to_me();
        h.run();
        h.get_by_label("Style name").click();
        h.run();
        h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
        h.event(Event::Text(typed.into()));
        h.run();
        h.key_press(Key::Enter);
        h.run();
        h.run();
        assert_eq!(style_names(&h), names);
    }
    let steps = depth(&h);
    h.get_by_label("Delete style").scroll_to_me();
    h.run();
    h.get_by_label("Delete style").click();
    h.run();
    assert_eq!(style_names(&h), ["Levels"]);
    let left = look(&annotation(&h, &p, ids[0]));
    assert_eq!((left.named, left.arrow), (None, Some(ArrowStyle::Tick)));
    assert_eq!(depth(&h), steps + 1);
}

#[test]
fn typing_a_style_s_size_past_a_setting_of_something_s_own_leaves_it() {
    use drift_core::NamedStyle;
    let sized = |h, named| StyleOverride {
        named,
        arrow_size: Some(h),
        ..Default::default()
    };
    let Some((mut h, p, ids)) = picked_on_sheet(|p| {
        let style = NamedStyle {
            name: "Sizes".into(),
            look: sized(4.0, None),
            note: None,
        };
        let id = p.ed.doc.add_named_style(style).unwrap();
        // One follows it, and one has a size of its own that the typing passes through.
        [4.0, 2.0]
            .map(|size| {
                let dim = p.dimension();
                let mut a = p.ed.doc.sheet_annotation(p.sheet, dim).unwrap().clone();
                a.set_look(sized(size, Some(id)));
                p.ed.doc.set_sheet_annotation(p.sheet, dim, a).unwrap();
                dim
            })
            .to_vec()
    }) else {
        return;
    };
    let id = h
        .state()
        .drawing
        .editor
        .doc
        .named_style_called("Sizes", false);
    let id = id.expect("the style");
    let steps = depth(&h);
    // As its field in Drawing settings reports 2.5 typed over 4: each key at a time.
    let ctx = h.ctx.clone();
    ctx.memory_mut(|m| m.request_focus(egui::Id::new("a field")));
    for size in [2.0, 2.5] {
        let app = h.state_mut();
        app.end_stale_typing(&ctx);
        let mut now = app.drawing.editor.doc.named_style(id).unwrap().clone();
        now.look.arrow_size = Some(size);
        app.change_named_style(id, now, false, 0.0);
    }
    let sizes = [ids[0], ids[1]].map(|id| look(&annotation(&h, &p, id)).arrow_size);
    assert_eq!(sizes, [Some(2.5), Some(2.0)]);
    assert_eq!(depth(&h), steps + 1, "one undo step");
    h.state_mut().undo();
    let sizes = [ids[0], ids[1]].map(|id| look(&annotation(&h, &p, id)).arrow_size);
    assert_eq!(sizes, [Some(4.0), Some(2.0)]);
}

#[test]
fn a_line_picked_with_a_dimension_doesnt_keep_its_settings_from_being_reset() {
    let Some((mut h, p, ids)) = picked_on_sheet(|p| {
        let line = SheetAnnotation::Line {
            shape: drift_core::PaperShape::Polyline {
                points: vec![V(20.0, 20.0), V(60.0, 20.0)],
                closed: false,
            },
            pen: Default::default(),
            ends: Default::default(),
        };
        let line = p.ed.doc.add_sheet_annotation(p.sheet, line).unwrap();
        let dim = p.dimension();
        let mut a = p.ed.doc.sheet_annotation(p.sheet, dim).unwrap().clone();
        a.set_look(StyleOverride {
            arrow: Some(ArrowStyle::Tick),
            ..Default::default()
        });
        p.ed.doc.set_sheet_annotation(p.sheet, dim, a).unwrap();
        vec![line, dim]
    }) else {
        return;
    };
    h.get_by_label("Reset all").scroll_to_me();
    h.run();
    h.get_by_label("Reset all").click();
    h.run();
    assert!(look(&annotation(&h, &p, ids[1])).is_empty());
}

#[test]
fn a_note_s_own_text_is_told_from_a_dimension_picked_with_it() {
    use drift_core::NamedStyle;
    let Some((h, ..)) = picked_on_sheet(|p| {
        let style = |name: &str, note| NamedStyle {
            name: name.into(),
            look: Default::default(),
            note,
        };
        let notes =
            p.ed.doc
                .add_named_style(style("Finishes", Some(Default::default())));
        let dim = p.dimension();
        let note = SheetAnnotation::Note {
            reads: None,
            keynote: None,
            text: "Oak".into(),
            at: V(60.0, 60.0),
            leaders: Vec::new(),
            style: NoteStyle {
                bold: true,
                ..Default::default()
            },
            look: StyleOverride {
                named: notes.ok(),
                ..Default::default()
            },
        };
        let note = p.ed.doc.add_sheet_annotation(p.sheet, note).unwrap();
        vec![dim, note]
    }) else {
        return;
    };
    let says = "Different styles, 1 setting changed here";
    assert!(h.query_by_label(says).is_some());
}

/// What the sheet's dimension `id` says, as it is laid out.
fn label(h: &Harness<'_, DriftApp>, p: &Plan, id: SheetAnnotationId) -> String {
    let doc = &h.state().drawing.editor.doc;
    let SheetAnnotation::Dimension { measure, note, .. } = annotation(h, p, id) else {
        panic!("a dimension");
    };
    let own = crate::annotations::DimOwn {
        style: look(&annotation(h, p, id)).apply(&doc.draft_style()),
        note,
        spot: None,
    };
    let c = crate::sheet_notes::measured(doc, &measure).expect("what it measures");
    crate::annotations::dimension_label_own(doc, None, &c, Some(&own), false).before
}

#[test]
fn a_sheet_dimension_takes_two_decimals_of_its_own() {
    let Some((mut h, p, ids)) = picked_on_sheet(|p| {
        // (1000 mm, drawn a third longer.)
        p.ed.doc
            .set_point(p.b, p.ed.doc.point(p.b).unwrap() + V(1000.0 / 3.0, 0.0))
            .unwrap();
        vec![p.dimension(), p.dimension()]
    }) else {
        return;
    };
    let was = label(&h, &p, ids[0]);
    assert_eq!(was, "~1333.333");
    h.state_mut().pick_sheet_annotations([ids[0]].into());
    h.run();
    h.run();
    h.get_by_label("Decimals").scroll_to_me();
    h.run();
    h.run();
    let steps = depth(&h);
    type_on_row(&mut h, "Decimals", "2");
    assert_eq!(look(&annotation(&h, &p, ids[0])).decimals, Some(2));
    assert_eq!(label(&h, &p, ids[0]), "~1333.33");
    assert_eq!(label(&h, &p, ids[1]), was, "the other is as it was");
    assert_eq!(depth(&h), steps + 1, "one undo step");
    // In metres, to the nearest 5 mm.
    let menu = on_row(&h, "Units", Role::ComboBox)[0];
    choose(&mut h, menu, "Metres");
    let menu = on_row(&h, "Round to", Role::ComboBox)[0];
    assert_eq!(menu_text(&h, menu), "Not rounded");
    choose(&mut h, menu, "Nearest 5 mm");
    type_on_row(&mut h, "Decimals", "3");
    assert_eq!(label(&h, &p, ids[0]), "~1.335");
    save_png("drift_ui_own_units.png", &mut h);
    // Back to the drawing's.
    h.get_by_label("Reset all").scroll_to_me();
    h.run();
    h.get_by_label("Reset all").click();
    h.run();
    assert_eq!(label(&h, &p, ids[0]), was);
}

/// Two dimensions of the line, one in mm to one place of its own, in a drawing in feet and
/// inches: whichever is picked first, its places are there to change; and a style for
/// lengths and angles both says that its places are the drawing's until it has some.
#[test]
fn decimals_are_offered_where_any_picked_one_has_them() {
    use drift_core::{LengthFormat, NamedStyle};
    for first in [true, false] {
        let Some((mut h, p, ids)) = picked_on_sheet(|p| {
            p.ed.doc.set_units(drift_core::Units::architectural());
            let own = StyleOverride {
                unit: Some(LengthFormat::Millimetre),
                decimals: Some(1),
                ..Default::default()
            };
            [first, !first]
                .map(|has| {
                    let dim = p.dimension();
                    let mut a = p.ed.doc.sheet_annotation(p.sheet, dim).unwrap().clone();
                    a.set_look(if has { own } else { StyleOverride::default() });
                    p.ed.doc.set_sheet_annotation(p.sheet, dim, a).unwrap();
                    dim
                })
                .to_vec()
        }) else {
            return;
        };
        type_on_row(&mut h, "Decimals", "2");
        for id in &ids {
            assert_eq!(look(&annotation(&h, &p, *id)).decimals, Some(2), "{first}");
        }
    }
    let Some((mut h, ..)) = picked_on_sheet(|p| {
        let style = NamedStyle {
            name: "Sizes".into(),
            ..Default::default()
        };
        p.ed.doc.add_named_style(style).unwrap();
        vec![p.dimension()]
    }) else {
        return;
    };
    h.state_mut().pick_sheet_annotations(Default::default());
    let id = h
        .state()
        .drawing
        .editor
        .doc
        .named_style_called("Sizes", false);
    h.state_mut().drawing.open_style = id;
    crate::ui_tests::open_drawing_settings_on(&mut h, crate::app::start_ui::DrawingPage::Styles);
    h.run();
    h.run();
    h.get_by_label("Delete style").scroll_to_me();
    h.run();
    h.run();
    save_png("drift_ui_style_units.png", &mut h);
    let says = |h: &Harness<'_, DriftApp>| {
        // (The drawing's own row of that name, for its units, comes first.)
        let row = h
            .query_all_by_label("Decimals")
            .last()
            .expect("the row")
            .rect();
        h.query_all(egui_kittest::kittest::by().role(Role::SpinButton))
            .find(|n| (n.rect().center().y - row.center().y).abs() < 8.0)
            .and_then(|n| n.accesskit_node().value())
    };
    assert_eq!(says(&h).as_deref(), Some("Drawing's"));
}

#[test]
fn a_narrow_inspector_keeps_its_right_margin() {
    let Some((mut h, _)) = super::sheet_annotations::on_sheet() else {
        return;
    };
    let at = super::sheet_annotations::on_paper(&h, V(200.0, 175.0));
    click(&mut h, at);
    h.run();
    h.run();
    // Drag the dock's edge as far right as it goes.
    let shows = h.get_by_label("Shows").rect();
    let from = egui::pos2(shows.left() - crate::theme::PANE_MARGIN + 1.0, 400.0);
    h.hover_at(from);
    h.run_steps(2);
    button(&h, from, true);
    h.run_steps(2);
    for i in 1..=30 {
        h.hover_at(from + egui::vec2(12.0 * i as f32, 0.0));
        h.run_steps(1);
    }
    button(&h, from + egui::vec2(360.0, 0.0), false);
    h.run_steps(6);
    assert!(h.get_by_label("Shows").rect().left() > shows.left() + 30.0);
    let edge = h.ctx.content_rect().right() - crate::theme::PANE_MARGIN;
    for role in [Role::CheckBox, Role::ComboBox, Role::TextInput] {
        for node in h.query_all(egui_kittest::kittest::by().role(role)) {
            let r = node.rect();
            // (The Inspector's: right of where its labels start.)
            if r.left() > shows.left() {
                assert!(r.right() <= edge + 0.5, "{role:?} {r:?} past {edge}");
            }
        }
    }
    save_png("drift_ui_narrow_inspector.png", &mut h);
}

#[test]
fn several_sheet_dimensions_take_a_line_weight_and_a_place_for_their_value() {
    use drift_core::{DimTextAt, LineWeight};
    let two = |p: &mut Plan| vec![p.dimension(), p.dimension()];
    let Some((mut h, p, ids)) = picked_on_sheet(two) else {
        return;
    };
    let row = |h: &mut Harness<'_, DriftApp>, name: &str| {
        h.get_by_label(name).scroll_to_me();
        h.run();
        h.run();
        on_row(h, name, Role::ComboBox)[0]
    };
    let steps = depth(&h);
    let menu = row(&mut h, "Line weight");
    assert_eq!(menu_text(&h, menu), "0.18 mm");
    choose(&mut h, menu, "0.50 mm");
    assert_eq!(depth(&h), steps + 1);
    let menu = row(&mut h, "Value");
    assert_eq!(menu_text(&h, menu), "Above");
    choose(&mut h, menu, "Below");
    let menu = row(&mut h, "Ext. length");
    choose(&mut h, menu, "Fixed");
    assert_eq!(depth(&h), steps + 3);
    for id in &ids {
        let look = look(&annotation(&h, &p, *id));
        assert_eq!(look.line_weight, Some(LineWeight(50)));
        assert_eq!(look.text_at, Some(DimTextAt::Below));
        assert_eq!(look.extension_length, Some(8.0));
    }
    save_png("drift_ui_dimension_graphics.png", &mut h);
    h.state_mut().undo();
    h.run();
    assert_eq!(look(&annotation(&h, &p, ids[0])).extension_length, None);
}

#[test]
fn a_drawings_dimensions_are_all_set_in_drawing_settings_and_one_goes_its_own_way() {
    use drift_core::{AnnotationRef, ExtensionLines, StyleOverride};
    let Some(mut h) = harness() else { return };
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let p = [0.0, 100.0].map(|x| ed.doc.add_point(DVec2::new(x, 0.0)));
    let c = Constraint::Distance {
        a: p[0],
        b: p[1],
        value: 100.0,
    };
    let id = ed.doc.add_constraint(c).unwrap();
    ed.commit("Dimension");
    let mut style = ed.doc.draft_style();
    (style.extension_length, style.extensions) = (8.0, ExtensionLines::End);
    ed.doc.set_draft_style(style);
    let own = StyleOverride {
        extension_length: Some(0.0),
        extensions: Some(ExtensionLines::Both),
        ..Default::default()
    };
    let of = AnnotationRef::Dimension(id);
    assert_eq!(
        crate::annotations::dimension_style(&ed.doc, Some(id)),
        style
    );
    ed.doc.set_style_override(of, own);
    let now = crate::annotations::dimension_style(&ed.doc, Some(id));
    assert_eq!(now, drift_core::DraftStyle::iso());
    h.state_mut().drawing.selected_constraint = Some(id);
    h.run();
    h.run();
    // Text over its line, typed in the Inspector.
    h.get_by_label("Over line").scroll_to_me();
    h.run();
    h.run();
    let field = on_row(&h, "Over line", Role::TextInput)[0];
    click(&mut h, field.center());
    h.event(Event::Text("CLEAR".into()));
    h.run();
    let note = h.state().drawing.editor.doc.dim_note(id).cloned();
    assert_eq!(note.map(|n| n.above).as_deref(), Some("CLEAR"));
}

/// A note's angle typed a letter at a time: -90 is 270, not what 351 with a 0 after it is. And how
/// it is set, for two notes at once, a step each.
#[test]
fn notes_are_turned_and_set_from_the_inspector() {
    let Some((mut h, p, ids)) = picked_on_sheet(|p| vec![p.note(), p.note()]) else {
        return;
    };
    let styles = |h: &Harness<'_, DriftApp>| {
        ids.iter()
            .map(|id| match annotation(h, &p, *id) {
                SheetAnnotation::Note { style, .. } => style,
                a => panic!("{a:?}"),
            })
            .collect::<Vec<_>>()
    };
    let before = depth(&h);
    type_on_row(&mut h, "Angle", "-90");
    assert!(
        styles(&h).iter().all(|s| s.angle == 270.0),
        "{:?}",
        styles(&h)
    );
    assert_eq!(depth(&h), before + 1);
    type_on_row(&mut h, "Spacing", "1.5");
    assert!(styles(&h).iter().all(|s| s.spacing == Some(1.5)));
    assert_eq!(depth(&h), before + 2);
    let menu = on_row(&h, "List", Role::ComboBox)[0];
    choose(&mut h, menu, "Numbers");
    assert!(
        styles(&h)
            .iter()
            .all(|s| s.list == drift_core::NoteList::Numbers)
    );
    assert_eq!(depth(&h), before + 3);
    let menu = on_row(&h, "Font", Role::ComboBox)[0];
    choose(&mut h, menu, "Monospace");
    assert!(
        styles(&h)
            .iter()
            .all(|s| s.font == Some(drift_core::TextFont::Mono))
    );
    assert_eq!(depth(&h), before + 4);
    h.run();
    save_png("drift_ui_sheet_notes_set.png", &mut h);
}
