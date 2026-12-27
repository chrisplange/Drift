//! The angle by three points (#805) in the app: the Dimension tool's Angle (3 points) mode in the
//! model and on a sheet, and Dimension the other angle in the right-click menu.

use drift_core::{Constraint, ConstraintId, DVec2, EntityId, SheetAnnotation};

use super::sheet_annotations::{V, click, on_paper, on_sheet};
use super::*;
use crate::commands::Command;

fn view(h: &mut Harness<'_, DriftApp>, min: DVec2, max: DVec2) {
    h.state_mut().grid_snap = false;
    h.state_mut().drawing.view.fit_target = Some(drift_core::Bounds { min, max });
    h.run();
    h.state_mut().drawing.view.fit_target = None;
    h.run();
}

fn points(h: &mut Harness<'_, DriftApp>, at: [DVec2; 3]) -> [EntityId; 3] {
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let ids = at.map(|p| ed.doc.add_point(p));
    ed.commit("Setup");
    ids
}

fn angle(h: &Harness<'_, DriftApp>) -> (ConstraintId, Constraint) {
    let mut all = h.state().drawing.editor.doc.constraints();
    let (id, c) = all.next().map(|(id, c)| (id, *c)).expect("an angle");
    assert!(all.next().is_none());
    (id, c)
}

fn secondary(h: &mut Harness<'_, DriftApp>, pos: egui::Pos2) {
    h.hover_at(pos);
    h.run();
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos,
            button: PointerButton::Secondary,
            pressed,
            modifiers: EguiModifiers::NONE,
        });
        h.run();
    }
}

/// Where the angle's label is.
fn label(h: &Harness<'_, DriftApp>) -> egui::Pos2 {
    let app = h.state();
    let painter = egui::Painter::new(
        h.ctx.clone(),
        egui::LayerId::background(),
        app.drawing.view.canvas_rect,
    );
    let all = app.layout_dimensions(&painter, &screen_map(h));
    all[0].text_rect.center()
}

/// The issue's: three points picked, a place, a value typed, and the drawing follows; then the
/// other angle from the menu, which moves nothing.
#[test]
fn three_points_picked_give_an_angle_dimension() {
    let Some(mut h) = harness() else { return };
    view(&mut h, DVec2::new(-60.0, -40.0), DVec2::new(60.0, 50.0));
    let at = [(0.0, 0.0), (40.0, 0.0), (0.0, 30.0)].map(|(x, y)| DVec2::new(x, y));
    let [corner, a, b] = points(&mut h, at);
    h.key_press(Key::D);
    h.run();
    h.get_by_label("Angle (3 points)").click();
    h.run();
    for (p, step) in at.into_iter().zip([
        "Click the angle's corner point",
        "Click a point on the first side",
        "Click a point on the second side",
    ]) {
        let to = screen(&h, p);
        h.hover_at(to);
        h.run();
        assert!(h.query_by_label_contains(step).is_some(), "{step}");
        click_world(&mut h, p);
    }
    let to = screen(&h, DVec2::new(20.0, 18.0));
    h.hover_at(to);
    h.run();
    assert!(
        h.query_by_label_contains("Click inside or outside the angle")
            .is_some()
    );
    save_png("drift_point_angle_placing.png", &mut h);
    click_world(&mut h, DVec2::new(20.0, 18.0));
    assert!(
        h.state().drawing.dimension_edit.is_some(),
        "its value to type"
    );
    type_text(&mut h, "210");
    h.key_press(Key::Enter);
    h.run();
    let (id, c) = angle(&h);
    let want = Constraint::PointAngle {
        at: corner,
        a,
        b,
        degrees: 210.0,
    };
    assert_eq!(c, want);
    let place = |h: &Harness<'_, DriftApp>, p| h.state().drawing.editor.doc.point(p).unwrap();
    let now = place(&h, b);
    let to = DVec2::from_angle(210f64.to_radians()) * 30.0;
    assert!(now.distance(to) < 1e-6, "{now}");
    assert_eq!((place(&h, corner), place(&h, a)), (at[0], at[1]));
    save_png("drift_point_angle.png", &mut h);
    // Its right-click menu has the other angle.
    for _ in 0..2 {
        h.key_press(Key::Escape);
        h.run();
    }
    let on = label(&h);
    secondary(&mut h, on);
    h.get_by_label("Dimension the other angle").click();
    h.run();
    let other = Constraint::PointAngle {
        at: corner,
        a: b,
        b: a,
        degrees: 150.0,
    };
    assert_eq!(angle(&h), (id, other));
    assert_eq!(place(&h, b), now, "nothing moves");
    // Not for one a formula sets.
    let ed = &mut h.state_mut().drawing.editor;
    ed.add_variable("swing", "150", drift_core::Kind::Angle)
        .unwrap();
    ed.set_dimension_text(id, "swing").unwrap();
    assert!(!h.state().other_angle_picked());
}

/// On a sheet it is the sheet's own: it measures, and has no value to type.
#[test]
fn a_point_angle_on_a_sheet_measures_and_has_no_value_to_type() {
    let Some((mut h, p)) = on_sheet() else { return };
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    // (The line is from (150, 150) to (250, 150) on the paper, at 1:10.)
    ed.doc
        .add_point(p.ed.doc.point(p.a).unwrap() + V(0.0, 300.0));
    ed.commit("Point");
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, Command::AngleByPoints);
    h.run();
    assert!(
        h.state().drawing.view.sheet_preview,
        "it stays on the sheet"
    );
    assert_eq!(h.state().tool.kind(), ToolKind::Dimension);
    let hint = |h: &Harness<'_, DriftApp>| h.state().sheet_step_hint().unwrap_or_default();
    let mut said = Vec::new();
    for to in [
        V(150.0, 150.0),
        V(250.0, 150.0),
        V(150.0, 180.0),
        V(140.0, 140.0),
    ] {
        let at = on_paper(&h, to);
        h.hover_at(at);
        h.run();
        said.push(hint(&h));
        click(&mut h, at);
    }
    for (said, want) in said
        .iter()
        .zip(["corner", "first side", "second side", "inside"])
    {
        assert!(said.starts_with("Click ") && said.contains(want), "{said}");
    }
    let doc = &h.state().drawing.editor.doc;
    let own = &doc.sheet(p.sheet).unwrap().annotations;
    let [(id, SheetAnnotation::Dimension { measure, .. })] = own.iter().collect::<Vec<_>>()[..]
    else {
        panic!("{own:?}")
    };
    // (Outside the corner: the long way round.)
    let reads = drift_solver::measure(doc, measure).unwrap();
    assert!((reads - 270.0).abs() < 1e-6, "{reads}");
    assert_eq!(doc.constraints().count(), 0);
    let id = *id;
    assert!(h.state().drawing.dimension_edit.is_none());
    save_png("drift_point_angle_sheet.png", &mut h);
    // The other angle there too.
    assert!(h.state().other_angle_picked());
    h.state_mut().run_command(&ctx, Command::OtherAngle);
    h.run();
    let doc = &h.state().drawing.editor.doc;
    let Some(SheetAnnotation::Dimension { measure, .. }) = doc.sheet_annotation(p.sheet, id) else {
        panic!("still there")
    };
    let reads = drift_solver::measure(doc, measure).unwrap();
    assert!((reads - 90.0).abs() < 1e-6, "{reads}");
    // Not one locked in place: its label would go to the other side.
    let was = doc.sheet_annotation(p.sheet, id).cloned();
    h.state_mut().lock_on_sheet(true);
    h.state_mut().run_command(&ctx, Command::OtherAngle);
    h.run();
    let doc = &h.state().drawing.editor.doc;
    assert_eq!(doc.sheet_annotation(p.sheet, id).cloned(), was);
}
