//! View templates: given to views in the Inspector and their menus, and set up in Drawing
//! settings.

use drift_core::{LayerId, View, ViewId, ViewTemplate, ViewTemplateId};
use egui::accesskit::Role;
use egui_kittest::kittest::NodeT as _;

use super::layer_looks::choose;
use super::sheet_annotations::{V, click, depth, on_paper, on_sheet};
use super::sheets_panel::{menu_item, right_click};
use super::*;
use crate::sheet_notes::tests::Plan;

/// A template that sets the fills and which layers show, in the drawing.
fn ground_plan(h: &mut Harness<'_, DriftApp>) -> ViewTemplateId {
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let id = ed.doc.add_view_template(ViewTemplate {
        name: "Ground plan".into(),
        fills: Some(false),
        hidden_layers: Some(Default::default()),
        ..Default::default()
    });
    ed.commit("New view template");
    h.run();
    id.unwrap()
}

fn pick_view(h: &mut Harness<'_, DriftApp>) {
    let at = on_paper(h, V(200.0, 175.0));
    click(h, at);
    h.run();
    h.run();
}

fn view(h: &Harness<'_, DriftApp>, p: &Plan) -> View {
    h.state().drawing.editor.doc.view(p.view).unwrap().clone()
}

fn greyed(h: &Harness<'_, DriftApp>, tick: &str) -> bool {
    let tick = h.get_by_role_and_label(Role::CheckBox, tick);
    tick.accesskit_node().is_disabled()
}

#[test]
fn a_view_given_a_template_greys_out_the_rows_it_sets() {
    let Some((mut h, p)) = on_sheet() else {
        return;
    };
    let id = ground_plan(&mut h);
    pick_view(&mut h);
    let ticks = ["Fills", "Text", "Notes", "Construction"];
    assert!(ticks.iter().all(|t| !greyed(&h, t)));
    let steps = depth(&h);
    choose(&mut h, "Template", "Ground plan");
    h.run();
    assert_eq!(depth(&h), steps + 1);
    assert_eq!(view(&h, &p).template, Some(id));
    assert!(!view(&h, &p).fills);
    assert_eq!(ticks.map(|t| greyed(&h, t)), [true, false, false, false]);
    // Its layers too: the menu doesn't open.
    let label = h.query_all_by_label("Layers").last().unwrap().rect();
    let menu = h
        .query_all(egui_kittest::kittest::by().role(Role::ComboBox))
        .find(|n| (n.rect().center().y - label.center().y).abs() < 8.0)
        .expect("the layers");
    assert!(menu.accesskit_node().is_disabled());
    save_png("drift_ui_view_template.png", &mut h);
    // What it doesn't set is the view's own.
    h.get_by_role_and_label(Role::CheckBox, "Text").click();
    h.run();
    h.run();
    assert!(!view(&h, &p).texts && !view(&h, &p).fills);
    assert_eq!(depth(&h), steps + 2);
    // Taken off, the view looks as it did, and its rows are its own.
    choose(&mut h, "Template", "None");
    h.run();
    assert!(!greyed(&h, "Fills"));
    assert_eq!(
        view(&h, &p),
        View {
            template: None,
            fills: false,
            texts: false,
            ..view(&h, &p)
        }
    );
    assert_eq!(depth(&h), steps + 3);
}

#[test]
fn a_template_is_made_from_a_view_which_follows_it() {
    let Some((mut h, p)) = on_sheet() else {
        return;
    };
    let ed = &mut h.state_mut().drawing.editor;
    let mut v = ed.doc.view(p.view).unwrap().clone();
    v.construction = true;
    ed.doc.set_view(p.view, v);
    let steps = depth(&h);
    h.state_mut()
        .template_from(p.view, "Setting out".into(), 0.0);
    h.run();
    let v = view(&h, &p);
    let doc = &h.state().drawing.editor.doc;
    let t = doc.template_of(p.view).expect("a template");
    assert_eq!(
        (t.name.as_str(), t.construction),
        ("Setting out", Some(true))
    );
    assert!(t.fits(&v));
    assert_eq!(depth(&h), steps + 1);
    // Another of that name is refused, and nothing is made.
    h.state_mut()
        .template_from(p.view, " Setting out".into(), 0.0);
    h.run();
    assert_eq!(h.state().drawing.editor.doc.view_templates().len(), 1);
    assert_eq!(depth(&h), steps + 1);
}

#[test]
fn a_template_is_made_changed_and_deleted_in_drawing_settings() {
    let Some((mut h, p)) = on_sheet() else {
        return;
    };
    let id = ground_plan(&mut h);
    h.state_mut().follow_view_template(&[p.view], Some(id));
    h.state_mut().drawing.open_template = Some(id);
    crate::ui_tests::open_drawing_settings_on(&mut h, crate::app::start_ui::DrawingPage::Styles);
    h.run();
    h.run();
    let scroll = |h: &mut Harness<'_, DriftApp>, label: &str| {
        h.get_by_label(label).scroll_to_me();
        h.run();
        h.run();
    };
    scroll(&mut h, "Delete template");
    save_png("drift_ui_view_templates.png", &mut h);
    assert!(h.query_by_label("used by 1 view").is_some());
    let steps = depth(&h);
    // The view's fills back: each row is By view, Shown or Hidden.
    let now = {
        let doc = &h.state().drawing.editor.doc;
        doc.view_template(id).unwrap().clone()
    };
    let now = ViewTemplate {
        fills: Some(true),
        texts: Some(false),
        ..now
    };
    h.state_mut().change_view_template(id, now, false, 0.0);
    h.run();
    assert!(view(&h, &p).fills && !view(&h, &p).texts);
    assert_eq!(depth(&h), steps + 1);
    // The layers no longer set, the row for them goes and the view keeps its own.
    scroll(&mut h, "Set which layers show");
    h.get_by_label("Set which layers show").click();
    h.run();
    h.run();
    let hidden = |h: &Harness<'_, DriftApp>| {
        let doc = &h.state().drawing.editor.doc;
        doc.view_template(id).unwrap().hidden_layers.clone()
    };
    assert_eq!(hidden(&h), None);
    // Two more: one that sets all but Dimensions and Notes, one that sets the layers alone.
    for (button, name) in [
        ("New view template", "View template"),
        ("New layer combination", "Layer combination"),
    ] {
        scroll(&mut h, button);
        h.get_by_label(button).click();
        h.run();
        h.run();
        let doc = &h.state().drawing.editor.doc;
        let (_, t) = doc.view_templates().iter().next_back().unwrap();
        assert_eq!(t.name, name);
        assert_eq!((t.dimensions, t.notes), (None, None));
        assert_eq!(t.hidden_layers, Some(Default::default()));
        assert_eq!(t.fills.is_some(), name == "View template");
    }
    h.state_mut().drawing.open_template = Some(id);
    h.run();
    h.run();
    scroll(&mut h, "Delete template");
    let steps = depth(&h);
    h.get_by_label("Delete template").click();
    h.run();
    h.run();
    assert_eq!(depth(&h), steps + 1);
    let now = view(&h, &p);
    assert!(now.template.is_none() && now.fills && !now.texts);
}

#[test]
fn several_views_in_the_list_take_a_template_in_one_step() {
    let Some((mut h, p)) = on_sheet() else {
        return;
    };
    let id = ground_plan(&mut h);
    let ed = &mut h.state_mut().drawing.editor;
    let mut other = ed.doc.view(p.view).unwrap().clone();
    other.name = "Upper".into();
    other.hidden_layers = [LayerId::DEFAULT].into();
    ed.doc.begin();
    let other: ViewId = ed.doc.add_view(other);
    ed.commit("View");
    h.state_mut().show_panel(Panel::Sheets);
    h.state_mut().drawing.views_list.picked = [p.view, other].into();
    h.state_mut().drawing.picked_view = Some(other);
    h.run();
    h.run();
    let steps = depth(&h);
    let row = h.query_all_by_label("Upper").last().expect("its row");
    let at = row.rect().center();
    right_click(&mut h, at);
    let menu = menu_item(&h, "View template", at).expect("the submenu");
    click(&mut h, menu);
    h.run();
    save_png("drift_ui_view_template_menu.png", &mut h);
    h.get_by_label("Ground plan").click();
    h.run();
    h.run();
    let doc = &h.state().drawing.editor.doc;
    for v in [p.view, other] {
        let v = doc.view(v).unwrap();
        assert!(v.template == Some(id) && !v.fills && v.hidden_layers.is_empty());
    }
    assert_eq!(depth(&h), steps + 1);
}
