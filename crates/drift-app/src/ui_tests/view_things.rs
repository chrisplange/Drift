//! Single things hidden in a view, restyled there, and shown again.

use drift_core::{AnnotationRef, Bounds, View, ViewId, ViewThing, Viewport};

use super::sheet_annotations::{V, click, depth, on_paper, on_sheet, secondary_click};
use super::*;
use crate::sheet_notes::tests::Plan;

/// The line of the plan, and where its middle is on the sheet.
fn line_at(h: &Harness<'_, DriftApp>, p: &Plan) -> Pos2 {
    let doc = &h.state().drawing.editor.doc;
    let v = doc.placed_views(doc.sheet(p.sheet).unwrap()).remove(0);
    // (A bit along it: a dimension or a note may stand at its middle.)
    on_paper(h, v.to_paper(V(400.0, 0.0)))
}

/// A second view of the same, placed beside the first.
fn second(h: &mut Harness<'_, DriftApp>, p: &Plan) -> ViewId {
    let ed = &mut h.state_mut().drawing.editor;
    let crop = Bounds {
        min: V(-100.0, -100.0),
        max: V(1100.0, 100.0),
    };
    let id = ed.doc.add_view(View::new("Other", crop, 10.0));
    let mut s = ed.doc.sheet(p.sheet).unwrap().clone();
    s.viewports.push(Viewport::new(id, V(200.0, 60.0)));
    ed.doc.set_sheet(p.sheet, s);
    h.run();
    h.run();
    id
}

/// How many lines of the model the page draws in each placement.
fn lines(h: &Harness<'_, DriftApp>, p: &Plan) -> Vec<usize> {
    let app = h.state();
    let doc = &app.drawing.editor.doc;
    let page = &app.drawing.preview_cache.as_ref().expect("the page").2;
    let views = doc.placed_views(doc.sheet(p.sheet).unwrap());
    let layer = doc
        .layer(doc.get(p.line).unwrap().layer)
        .unwrap()
        .name
        .clone();
    views
        .iter()
        .map(|v| {
            let b = v.frame.bounds();
            let y = v.to_paper(V(0.0, 0.0)).y;
            let is = |i: &&drift_draft::page::Item| match i.prim {
                drift_draft::page::Prim::Line(a, c) => {
                    let on = (a.y - y).abs() < 0.01 && (c.y - y).abs() < 0.01;
                    i.layer == layer && on && a.y >= b.min.y && a.y <= b.max.y
                }
                _ => false,
            };
            page.items.iter().filter(is).count()
        })
        .collect()
}

fn menu(h: &mut Harness<'_, DriftApp>, at: Pos2, item: &str) {
    secondary_click(h, at);
    let item = h.get_by_label(item).rect().center();
    click(h, item);
    h.run();
    h.run();
}

fn view(h: &Harness<'_, DriftApp>, id: ViewId) -> View {
    h.state().drawing.editor.doc.view(id).unwrap().clone()
}

#[test]
fn hide_in_this_view_from_the_sheet_removes_the_line_from_that_view_only() {
    let Some((mut h, p)) = on_sheet() else { return };
    let other = second(&mut h, &p);
    assert_eq!(lines(&h, &p), [1, 1]);
    let (at, steps) = (line_at(&h, &p), depth(&h));
    menu(&mut h, at, "Hide in this view");
    assert_eq!(lines(&h, &p), [0, 1]);
    assert_eq!(depth(&h), steps + 1);
    assert_eq!(
        view(&h, p.view).hidden_things,
        [ViewThing::Curve(p.line)].into()
    );
    assert!(view(&h, other).hidden_things.is_empty());
    // The model has it, and undo brings it back.
    assert!(h.state().drawing.editor.doc.get(p.line).is_some());
    h.state_mut().undo();
    h.run();
    h.run();
    assert_eq!(lines(&h, &p), [1, 1]);
}

#[test]
fn show_hidden_brings_it_back() {
    let Some((mut h, p)) = on_sheet() else { return };
    let at = line_at(&h, &p);
    menu(&mut h, at, "Hide in this view");
    assert_eq!(lines(&h, &p), [0]);
    let page = |h: &Harness<'_, DriftApp>| {
        let cache = h.state().drawing.preview_cache.as_ref();
        cache.expect("the page").2.items.clone()
    };
    let printed = page(&h);
    // Alt+H: painted over the page, which is as it was.
    h.key_press_modifiers(egui::Modifiers::ALT, Key::H);
    h.run();
    h.run();
    assert!(h.state().show_hidden_annotations);
    assert!(h.state().drawing.view.sheet_preview, "still on the sheet");
    assert_eq!(page(&h), printed);
    save_png("drift_ui_hidden_things.png", &mut h);
    let steps = depth(&h);
    menu(&mut h, at, "Show in this view");
    assert_eq!((lines(&h, &p), depth(&h)), (vec![1], steps + 1));
    // Again, and all at once from the Inspector.
    menu(&mut h, at, "Hide in this view");
    assert_eq!(lines(&h, &p), [0]);
    h.get_by_label("Show all").scroll_to_me();
    h.run();
    h.run();
    h.get_by_label("Show all").click();
    h.run();
    h.run();
    assert_eq!(lines(&h, &p), [1]);
    assert!(view(&h, p.view).hidden_things.is_empty());
}

#[test]
fn restyle_in_this_view_opens_its_rows_in_the_inspector() {
    let Some((mut h, p)) = on_sheet() else { return };
    let (at, steps) = (line_at(&h, &p), depth(&h));
    menu(&mut h, at, "Restyle in this view");
    assert_eq!(depth(&h), steps, "opened, nothing is set");
    h.query_all_by_label("Halftone")
        .next()
        .unwrap()
        .scroll_to_me();
    h.run();
    h.run();
    save_png("drift_ui_restyle_thing.png", &mut h);
    let halftone = h
        .query_all_by_label("Halftone")
        .next()
        .unwrap()
        .rect()
        .center();
    click(&mut h, halftone);
    h.run();
    let look = view(&h, p.view).thing_looks[&ViewThing::Curve(p.line)];
    assert!(look.halftone);
    assert_eq!(depth(&h), steps + 1);
    h.get_by_label("Reset").click();
    h.run();
    h.run();
    assert!(view(&h, p.view).thing_looks.is_empty());
}

#[test]
fn several_things_are_hidden_from_inside_a_view_in_one_step() {
    let Some((mut h, p)) = on_sheet() else { return };
    let dim = {
        let ed = &mut h.state_mut().drawing.editor;
        let c = drift_core::Constraint::Distance {
            a: p.a,
            b: p.b,
            value: 1000.0,
        };
        ed.doc.add_constraint(c).unwrap()
    };
    h.run();
    h.state_mut().enter_view(p.sheet, 0);
    h.run();
    h.state_mut().drawing.editor.selection = [p.line].into();
    h.run();
    let steps = depth(&h);
    let things = h.state().drawing.editor.picked_things();
    assert_eq!(things, [ViewThing::Curve(p.line)]);
    let both = [things[0], ViewThing::Mark(AnnotationRef::Dimension(dim))];
    h.state_mut().hide_things(p.view, &both, true, 0.0);
    h.run();
    assert_eq!(depth(&h), steps + 1);
    assert_eq!(view(&h, p.view).hidden_things, both.into());
    // The dimension's own row agrees: it isn't in every view.
    assert!(
        !h.state()
            .drawing
            .editor
            .doc
            .in_view(AnnotationRef::Dimension(dim), p.view)
    );
    // Shown inside the view all the same, and gone from the sheet.
    h.state_mut().leave_view();
    h.run();
    h.run();
    assert_eq!(lines(&h, &p), [0]);
}
