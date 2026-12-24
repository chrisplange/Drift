//! A view on two sheets, with a crop and scale of its own on one.

use drift_core::{PlacedView, SheetId};
use egui::accesskit::Role;

use super::sheet_annotations::{V, click, depth, drag, on_paper, on_sheet};
use super::*;

fn on(h: &Harness<'_, DriftApp>, sheet: SheetId) -> PlacedView {
    placed(h, sheet).remove(0)
}

fn framed(v: &PlacedView) -> (f64, DVec2, DVec2) {
    (v.scale, v.center, v.frame.size)
}

#[test]
fn a_view_on_two_sheets_crops_separately_once_it_has_its_own_crop() {
    let Some((mut h, p)) = on_sheet() else {
        return;
    };
    // The plan on the other sheet too.
    {
        let ed = &mut h.state_mut().drawing.editor;
        let mut other = ed.doc.sheet(p.other).unwrap().clone();
        let port = drift_core::Viewport::new(p.view, V(180.0, 140.0));
        other.viewports.push(port);
        ed.doc.begin();
        ed.doc.set_sheet(p.other, other);
        ed.commit("Place view");
    }
    h.run();
    let at = on_paper(&h, V(200.0, 175.0));
    click(&mut h, at);
    h.run();
    // Shared, a dragged edge crops both.
    let edge = |h: &Harness<'_, DriftApp>| {
        let v = on(h, p.sheet);
        v.frame.at + V(v.frame.size.x * 0.5, 0.0)
    };
    let pull = |h: &mut Harness<'_, DriftApp>, by: f64| {
        let from = edge(h);
        let (a, b) = (on_paper(h, from), on_paper(h, from + V(by, 0.0)));
        drag(h, a, b);
        h.run();
        h.run();
    };
    pull(&mut h, -20.0);
    let [one, two] = [p.sheet, p.other].map(|s| on(&h, s));
    assert_eq!(framed(&one), framed(&two));
    assert!(one.frame.size.x < 190.0, "{one:?}");
    // With its own, nothing moves at first, in one step; then the edge crops it alone.
    let steps = depth(&h);
    h.get_by_role_and_label(Role::CheckBox, "Own crop and scale")
        .click();
    h.run();
    h.run();
    assert_eq!(depth(&h), steps + 1);
    let own = on(&h, p.sheet);
    assert!(own.own);
    assert_eq!(framed(&own), framed(&one));
    pull(&mut h, -30.0);
    assert!(on(&h, p.sheet).frame.size.x < one.frame.size.x - 20.0);
    assert_eq!(on(&h, p.other), two);
    save_png("drift_ui_own_crop.png", &mut h);
    // Entered, what is seen through it is its own crop.
    h.state_mut().enter_view(p.sheet, 0);
    h.run();
    let window = {
        let app = h.state();
        app.entered_placed().map(|v| v.crop())
    };
    assert_eq!(window, Some(on(&h, p.sheet).crop()));
    h.key_press(egui::Key::Escape);
    h.run();
    h.run();
    // Off again it is as the view is, which never changed.
    if h.state().in_view() {
        h.state_mut().leave_view();
        h.run();
    }
    let at = on_paper(&h, on(&h, p.sheet).frame.at + V(0.0, 25.0));
    click(&mut h, at);
    h.run();
    h.get_by_role_and_label(Role::CheckBox, "Own crop and scale")
        .click();
    h.run();
    h.run();
    assert_eq!(framed(&on(&h, p.sheet)), framed(&two));
    assert_eq!(on(&h, p.other), two);
}

/// Another view put in its place is framed as that view is; and copied, it is a view framed
/// as it was.
#[test]
fn an_own_crop_goes_with_the_view_it_is_of() {
    let Some((mut h, p)) = on_sheet() else {
        return;
    };
    let app = h.state_mut();
    let mut own = {
        let doc = &app.drawing.editor.doc;
        doc.placed_views(doc.sheet(p.sheet).unwrap()).remove(0)
    };
    own.own = true;
    own.scale = 5.0;
    own.frame.size = V(60.0, 40.0);
    app.drawing.editor.doc.begin();
    app.drawing.editor.doc.set_placed_view(p.sheet, 0, &own);
    app.drawing.editor.commit("Own crop");
    let before = app.drawing.editor.doc.view(p.view).unwrap().clone();
    app.copy_view(p.view, Some(p.sheet), false);
    let doc = &app.drawing.editor.doc;
    let views = doc.placed_views(doc.sheet(p.sheet).unwrap());
    assert_eq!(views.len(), 2);
    assert!(!views[1].own && views[1].id != p.view);
    assert_eq!(framed(&views[1]), framed(&views[0]));
    assert_eq!(doc.view(p.view).unwrap(), &before);
    let copy = views[1].id;
    app.swap_placed_view(p.sheet, 0, copy);
    let doc = &app.drawing.editor.doc;
    let port = &doc.sheet(p.sheet).unwrap().viewports[0];
    assert_eq!((port.view, port.framing), (copy, None));
}

/// Duplicate with contents puts its copy clear of a placement's own crop, however wide.
#[test]
fn a_copy_of_a_view_is_out_of_every_own_crop() {
    let Some((mut h, p)) = on_sheet() else {
        return;
    };
    let ed = &mut h.state_mut().drawing.editor;
    let mut own = {
        let doc = &ed.doc;
        doc.placed_views(doc.sheet(p.sheet).unwrap()).remove(0)
    };
    own.own = true;
    own.frame.size.x = 900.0;
    ed.doc.begin();
    ed.doc.set_placed_view(p.sheet, 0, &own);
    ed.commit("Own crop");
    let made = ed.duplicate_view(p.view, None).expect("a copy");
    let shown = own.crop();
    assert!(ed.doc.view(made.view).unwrap().crop().min.x > shown.max.x);
}

/// How a placement prints is set in its Inspector, a step each, for this sheet's alone; a copy
/// of the view prints as it does.
#[test]
fn a_placements_plot_style_is_set_in_its_inspector() {
    use drift_core::SheetColours;
    let Some((mut h, p)) = on_sheet() else {
        return;
    };
    let at = on_paper(&h, V(200.0, 175.0));
    click(&mut h, at);
    h.run();
    let steps = depth(&h);
    for name in ["Halftone", "See-through"] {
        h.get_by_role_and_label(Role::CheckBox, name).scroll_to_me();
        h.run();
        h.get_by_role_and_label(Role::CheckBox, name).click();
        h.run();
        h.run();
    }
    let label = h.get_by_label("Plot style").rect();
    let menu = h
        .query_all(egui_kittest::kittest::by().role(Role::ComboBox))
        .map(|n| n.rect())
        .find(|r| (r.center().y - label.center().y).abs() < 8.0)
        .expect("the menu");
    click(&mut h, menu.center());
    h.get_by_label("Grayscale").click();
    h.run();
    h.run();
    let style = |v: &PlacedView| (v.colours, v.halftone, v.clear);
    let want = (Some(SheetColours::Greyscale), true, true);
    assert_eq!(style(&on(&h, p.sheet)), want);
    assert_eq!(depth(&h), steps + 3, "a step each");
    save_png("drift_ui_view_plot_style.png", &mut h);
    let app = h.state_mut();
    app.copy_view(p.view, Some(p.sheet), false);
    let copy = placed(&h, p.sheet).remove(1);
    assert!(copy.id != p.view);
    assert_eq!(style(&copy), want);
    h.state_mut().undo();
    h.state_mut().undo();
    h.run();
    assert_eq!(style(&on(&h, p.sheet)), (None, true, true));
}
