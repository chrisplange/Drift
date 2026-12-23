//! Revision clouds on a sheet: drawing one, the row it gives its sheet, its tag, and the ones
//! of a revision that has been issued.

use drift_core::{CloudShow, Issue, IssueId, RevisionCloud, SheetAnnotation, SheetAnnotationId};
use drift_draft::page::{Drawing, Prim};
use drift_draft::sheet::{SheetField, field_spots};

use super::sheet_annotations::double_click;
use super::sheets_panel::right_click;
use super::*;
use crate::app::sheet_draw::{ON_THE_SHEET, PaperTool};
use crate::commands::Command;
use crate::sheet_notes::tests::{Plan, plan};

const V: fn(f64, f64) -> DVec2 = DVec2::new;

/// The app showing the plan's sheet: a 1:10 view whose frame is from (100, 100) to
/// (300, 200) on the paper, with an open revision B after an issued A, and what `add` put in it.
fn on_sheet(
    add: impl FnOnce(&mut Plan, [IssueId; 2]),
) -> Option<(Harness<'static, DriftApp>, Plan, [IssueId; 2])> {
    let mut h = harness()?;
    let mut p = plan();
    let issues = [("A", true), ("B", false)].map(|(rev, issued)| {
        p.ed.doc.add_issue(Issue {
            rev: rev.into(),
            description: format!("Issue {rev}"),
            issued,
            ..Issue::default()
        })
    });
    let mut s = p.ed.doc.sheet(p.sheet).unwrap().clone();
    s.title_block = drift_core::TitleBlock::Modern;
    p.ed.doc.set_sheet(p.sheet, s);
    add(&mut p, issues);
    h.state_mut().drawing.editor = drift_edit::editor::Editor::new(p.ed.doc.clone());
    h.state_mut().show_sheet(Some(p.sheet));
    h.state_mut().show_panel(Panel::Inspector);
    h.run();
    h.run();
    Some((h, p, issues))
}

/// A cloud on the paper round the box from (40, 220) to (90, 250).
fn paper_cloud(issue: Option<IssueId>) -> SheetAnnotation {
    SheetAnnotation::Cloud(RevisionCloud {
        ring: vec![
            V(40.0, 220.0),
            V(90.0, 220.0),
            V(90.0, 250.0),
            V(40.0, 250.0),
        ],
        port: None,
        issue,
        tag: Some(V(60.0, 36.0)),
        arc: 8.0,
    })
}

fn put(p: &mut Plan, a: SheetAnnotation) -> SheetAnnotationId {
    p.ed.doc.add_sheet_annotation(p.sheet, a).unwrap()
}

fn on_paper(h: &Harness<'_, DriftApp>, p: DVec2) -> Pos2 {
    let app = h.state();
    let rect = app.drawing.view.canvas_rect;
    let d = (p - app.drawing.view.preview.center) * f64::from(app.drawing.view.preview.zoom);
    rect.center() + egui::vec2(d.x as f32, -d.y as f32)
}

fn click_paper(h: &mut Harness<'_, DriftApp>, p: DVec2) {
    let at = on_paper(h, p);
    h.hover_at(at);
    // (Clear of any click before, so it isn't taken for a double-click.)
    for _ in 0..4 {
        h.step();
    }
    for pressed in [true, false] {
        button(h, at, pressed);
        h.run();
    }
}

/// Press at `from` and drag to `to`, without letting go.
fn hold(h: &mut Harness<'_, DriftApp>, from: DVec2, to: DVec2) -> Pos2 {
    let (from, to) = (on_paper(h, from), on_paper(h, to));
    h.hover_at(from);
    h.run();
    button(h, from, true);
    h.run();
    for k in 1..=6 {
        h.hover_at(from + (to - from) * (k as f32 / 6.0));
        h.run();
    }
    to
}

fn drag_paper(h: &mut Harness<'_, DriftApp>, from: DVec2, to: DVec2) {
    let to = hold(h, from, to);
    button(h, to, false);
    h.run();
}

fn depth(h: &Harness<'_, DriftApp>) -> usize {
    h.state().drawing.editor.history.undo_depth()
}

fn undo(h: &mut Harness<'_, DriftApp>) {
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::Z);
    h.run();
}

fn clouds(h: &Harness<'_, DriftApp>, p: &Plan) -> Vec<(SheetAnnotationId, RevisionCloud)> {
    let sheet = h.state().drawing.editor.doc.sheet(p.sheet).unwrap();
    let all = sheet.annotations.iter();
    all.filter_map(|(id, a)| match a {
        SheetAnnotation::Cloud(c) => Some((*id, c.clone())),
        _ => None,
    })
    .collect()
}

fn page(h: &mut Harness<'_, DriftApp>) -> Drawing {
    h.run();
    let (_, _, d) = h.state().drawing.preview_cache.as_ref().expect("a page");
    d.clone()
}

/// How many scallops the page has (nothing else on it is an arc).
fn scallops(h: &mut Harness<'_, DriftApp>) -> usize {
    let d = page(h);
    let arcs = d.items.iter();
    arcs.filter(|i| matches!(i.prim, Prim::Arc { .. })).count()
}

fn all_words(h: &mut Harness<'_, DriftApp>) -> Vec<String> {
    let d = page(h);
    let words = d.items.iter().filter_map(|i| match &i.prim {
        Prim::Text { text, .. } => Some(text.clone()),
        _ => None,
    });
    words.collect()
}

fn has(h: &mut Harness<'_, DriftApp>, word: &str) -> bool {
    all_words(h).iter().any(|w| w == word)
}

fn start(h: &mut Harness<'_, DriftApp>) {
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, Command::SheetCloud);
    h.run();
}

fn status(h: &Harness<'_, DriftApp>) -> Option<String> {
    h.state().status.as_ref().map(|s| s.text.clone())
}

fn change(h: &mut Harness<'_, DriftApp>, id: IssueId, f: impl FnOnce(&mut Issue)) {
    let ed = &mut h.state_mut().drawing.editor;
    let mut issue = ed.doc.issue(id).unwrap().clone();
    f(&mut issue);
    ed.doc.begin();
    ed.doc.set_issue(id, issue);
    ed.commit("Revision");
    h.run();
}

#[test]
fn a_cloud_drawn_on_a_sheet_adds_its_revision_to_the_table() {
    let Some((mut h, p, [_, open])) = on_sheet(|p, _| {
        put(p, SheetAnnotation::note("REV {rev}", V(350.0, 220.0)));
    }) else {
        return;
    };
    assert!(has(&mut h, "REV -") && !has(&mut h, "Issue B"));
    start(&mut h);
    let before = depth(&h);
    // A box inside the view.
    drag_paper(&mut h, V(150.0, 140.0), V(220.0, 170.0));
    let all = clouds(&h, &p);
    let [(id, c)] = &all[..] else {
        panic!("{all:?}");
    };
    assert_eq!(
        (c.port, c.issue, c.ring.len()),
        (Some(p.port), Some(open), 4)
    );
    assert_eq!(depth(&h), before + 1);
    assert_eq!(h.state().picked_sheet_annotations(), [*id].into());
    assert_eq!(
        h.state().paper_tool(),
        Some(PaperTool::Cloud),
        "kept in hand"
    );
    let label = h.state().drawing.editor.history.undo_label();
    assert_eq!(label, Some("Draw revision cloud"));
    assert!(has(&mut h, "Issue B") && has(&mut h, "REV B"));
    assert!(scallops(&mut h) > 10);
    save_png("drift_ui_sheet_cloud.png", &mut h);
    let sheet = h.state().drawing.editor.doc.sheet(p.sheet).unwrap();
    assert!(sheet.revisions.is_empty(), "the row isn't kept");
    h.key_press(Key::Escape);
    h.run();
    undo(&mut h);
    assert!(clouds(&h, &p).is_empty());
    assert!(has(&mut h, "REV -") && !has(&mut h, "Issue B"));
}

#[test]
fn a_clouds_row_typed_on_the_sheet_changes_the_revision() {
    let Some((mut h, p, [_, open])) = on_sheet(|p, [_, open]| {
        put(p, paper_cloud(Some(open)));
    }) else {
        return;
    };
    let click_field = |h: &mut Harness<'_, DriftApp>, f: SheetField| {
        let app = h.state();
        let doc = &app.drawing.editor.doc;
        let s = doc.with_shown_revisions(doc.sheet(p.sheet).unwrap());
        let spots = field_spots(
            &s,
            doc.project(),
            &doc.placed_views(&s),
            app.imperial(),
            None,
        );
        let spot = spots.iter().find(|s| s.field == f).expect("the field");
        let at = spot.area.center();
        click_paper(h, at);
        for _ in 0..3 {
            h.run();
        }
        let typing = h.state().drawing.view.field_edit.as_ref().map(|e| e.field);
        assert_eq!(typing, Some(f));
    };
    for (field, text) in [
        (SheetField::Revision(0, 1), "For permit"),
        (SheetField::Rev, "P1"),
    ] {
        click_field(&mut h, field);
        type_text(&mut h, text);
        h.run();
        h.key_press(Key::Enter);
        h.run();
    }
    let issue = h.state().drawing.editor.doc.issue(open).unwrap();
    assert_eq!(
        (issue.rev.as_str(), issue.description.as_str()),
        ("P1", "For permit")
    );
    let sheet = h.state().drawing.editor.doc.sheet(p.sheet).unwrap();
    assert!(sheet.revisions.is_empty());
}

#[test]
fn a_cloud_is_clicked_as_a_polygon_and_closed() {
    let Some((mut h, p, _)) = on_sheet(|_, _| {}) else {
        return;
    };
    start(&mut h);
    // Outside the view: on the paper.
    let corners = [V(30.0, 220.0), V(80.0, 220.0), V(60.0, 255.0)];
    for (k, how) in ["start", "enter", "right"].into_iter().enumerate() {
        for c in corners {
            click_paper(&mut h, c + V(90.0 * k as f64, 0.0));
        }
        match how {
            "start" => click_paper(&mut h, corners[0]),
            "enter" => {
                h.key_press(Key::Enter);
                h.run();
            }
            _ => {
                let at = on_paper(&h, V(320.0, 240.0));
                right_click(&mut h, at);
            }
        }
        let all = clouds(&h, &p);
        assert_eq!(all.len(), k + 1, "by {how}");
        assert_eq!((all[k].1.ring.len(), all[k].1.port), (3, None));
    }
    // Two corners make nothing.
    click_paper(&mut h, V(330.0, 60.0));
    click_paper(&mut h, V(360.0, 60.0));
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(clouds(&h, &p).len(), 3);
    let at = on_paper(&h, V(350.0, 90.0));
    right_click(&mut h, at);
    assert_eq!(clouds(&h, &p).len(), 3);
    assert_eq!(h.state().paper_tool(), Some(PaperTool::Cloud));
}

#[test]
fn the_cloud_tool_stays_on_the_sheet_and_gives_its_steps() {
    let Some((mut h, p, _)) = on_sheet(|_, _| {}) else {
        return;
    };
    h.get_by_label("Revision cloud").click();
    h.run();
    assert_eq!(h.state().paper_tool(), Some(PaperTool::Cloud));
    let said: Option<String> = h.ctx.data(|d| d.get_temp(crate::overlay::toast_text_id()));
    assert_eq!(said.as_deref(), Some(ON_THE_SHEET));
    let hint = |h: &Harness<'_, DriftApp>| h.state().sheet_step_hint().unwrap_or_default();
    assert_eq!(
        hint(&h),
        "Revision cloud: drag a box, or click its corners · Esc for Select"
    );
    click_paper(&mut h, V(30.0, 220.0));
    assert_eq!(hint(&h), "Click the next corner · Esc cancels");
    click_paper(&mut h, V(80.0, 220.0));
    click_paper(&mut h, V(60.0, 255.0));
    assert_eq!(
        hint(&h),
        "Click the next corner, or the start to close · Enter or right-click finishes"
    );
    h.key_press(Key::Escape);
    h.run();
    let at = on_paper(&h, V(200.0, 175.0));
    double_click(&mut h, at);
    assert!(!h.state().in_view() && h.state().drawing.view.sheet_preview);
    assert!(clouds(&h, &p).is_empty());
}

#[test]
fn renaming_a_revision_changes_every_tag() {
    let Some((mut h, _, [_, open])) = on_sheet(|p, [_, open]| {
        let a = paper_cloud(Some(open));
        put(p, a.clone());
        p.ed.doc.add_sheet_annotation(p.other, a).unwrap();
    }) else {
        return;
    };
    let tags = |h: &mut Harness<'_, DriftApp>, word: &str| {
        let d = page(h);
        let on = d.items.iter().filter(|i| i.layer == "ANNOTATIONS");
        on.filter(|i| matches!(&i.prim, Prim::Text { text, .. } if text == word))
            .count()
    };
    assert_eq!((tags(&mut h, "B"), tags(&mut h, "P2")), (1, 0));
    change(&mut h, open, |i| i.rev = "P2".into());
    assert_eq!((tags(&mut h, "B"), tags(&mut h, "P2")), (0, 1));
    let other = h.state().drawing.editor.doc.sheets().nth(1).unwrap().0;
    h.state_mut().show_sheet(Some(other));
    h.run();
    assert_eq!((tags(&mut h, "B"), tags(&mut h, "P2")), (0, 1));
}

#[test]
fn hiding_a_revision_takes_its_clouds_off_every_sheet() {
    let mut id = None;
    let Some((mut h, p, [_, open])) = on_sheet(|p, [_, open]| {
        let a = paper_cloud(Some(open));
        id = Some(put(p, a.clone()));
        p.ed.doc.add_sheet_annotation(p.other, a).unwrap();
    }) else {
        return;
    };
    let id = id.unwrap();
    let edge = V(60.0, 219.0);
    click_paper(&mut h, edge);
    assert_eq!(h.state().picked_sheet_annotations(), [id].into());
    change(&mut h, open, |i| i.clouds = CloudShow::TagOnly);
    assert_eq!(scallops(&mut h), 0);
    assert!(has(&mut h, "B"));
    change(&mut h, open, |i| i.clouds = CloudShow::Hidden);
    assert_eq!(scallops(&mut h), 0);
    let d = page(&mut h);
    assert!(!d.items.iter().any(|i| i.layer == "ANNOTATIONS"));
    assert!(has(&mut h, "Issue B"), "its row is still there");
    // Picked before, it isn't any more: Delete leaves it.
    assert!(h.state().picked_sheet_annotations().is_empty());
    h.key_press(Key::Delete);
    h.run();
    assert_eq!(clouds(&h, &p).len(), 1);
    click_paper(&mut h, edge);
    assert!(h.state().picked_sheet_annotations().is_empty());
    drag_paper(&mut h, V(20.0, 205.0), V(130.0, 275.0));
    assert!(h.state().picked_sheet_annotations().is_empty());
    h.state_mut().pick_all_views();
    h.run();
    assert!(h.state().picked_sheet_annotations().is_empty());
    h.state_mut().show_sheet(Some(p.other));
    h.run();
    assert_eq!(scallops(&mut h), 0);
}

#[test]
fn an_issued_revisions_clouds_refuse_edits() {
    let (mut ids, mut line) = (Vec::new(), None);
    let Some((mut h, p, [issued, _])) = on_sheet(|p, [issued, _]| {
        ids.push(put(p, paper_cloud(Some(issued))));
        // And one through the view.
        ids.push(put(
            p,
            SheetAnnotation::Cloud(RevisionCloud {
                ring: vec![V(0.0, -200.0), V(500.0, -200.0), V(500.0, 100.0)],
                port: Some(p.port),
                issue: Some(issued),
                tag: None,
                arc: 8.0,
            }),
        ));
        let shape = drift_core::PaperShape::line(V(150.0, 230.0), V(190.0, 230.0));
        line = Some(put(p, SheetAnnotation::line(shape, Default::default())));
    }) else {
        return;
    };
    let was = clouds(&h, &p);
    let before = depth(&h);
    let edge = V(60.0, 219.0);
    let said = |h: &Harness<'_, DriftApp>| {
        assert_eq!(status(h).as_deref(), Some("Revision A is issued"));
    };
    // Dragged, by a corner, deleted, cut, nudged.
    drag_paper(&mut h, edge, edge + V(20.0, -15.0));
    said(&h);
    drag_paper(&mut h, V(40.0, 220.0), V(35.0, 210.0));
    assert_eq!(clouds(&h, &p), was);
    click_paper(&mut h, edge);
    h.state_mut().status = None;
    h.key_press(Key::Delete);
    h.run();
    said(&h);
    h.state_mut().status = None;
    h.event(Event::Cut);
    h.run();
    h.key_press(Key::ArrowRight);
    h.run();
    said(&h);
    assert_eq!(clouds(&h, &p), was);
    assert_eq!(depth(&h), before);
    assert!(!h.state().drawing.editor.doc.in_transaction());
    let ctx = h.ctx.clone();
    click_paper(&mut h, edge);
    h.state_mut()
        .arrange(&ctx, drift_edit::stack::Arrange::ToBack);
    h.run();
    said(&h);
    assert_eq!(depth(&h), before);
    // Among others, which still change.
    let line = line.unwrap();
    h.state_mut().pick_sheet_annotations([ids[0], line].into());
    h.run();
    h.key_press(Key::ArrowRight);
    h.run();
    assert_eq!(clouds(&h, &p), was);
    assert_eq!(depth(&h), before + 1);
    h.key_press(Key::Delete);
    h.run();
    assert_eq!(clouds(&h, &p), was);
    let doc = &h.state().drawing.editor.doc;
    assert!(doc.sheet_annotation(p.sheet, line).is_none());
    // The view still takes its cloud along.
    let doc = &mut h.state_mut().drawing.editor.doc;
    let ring = |doc: &drift_core::Document| {
        let s = doc.sheet(p.sheet).unwrap();
        doc.cloud_ring(s, &was[1].1).unwrap()[0]
    };
    let from = ring(doc);
    drag_paper(&mut h, V(200.0, 185.0), V(200.0, 175.0));
    let to = ring(&h.state().drawing.editor.doc);
    assert!((to - from).distance(V(0.0, -10.0)) < 1.0, "{from} to {to}");
    // Unmarked, it can be changed again.
    change(&mut h, issued, |i| i.issued = false);
    click_paper(&mut h, edge);
    h.key_press(Key::Delete);
    h.run();
    assert_eq!(clouds(&h, &p).len(), 1);
}

#[test]
fn a_clouds_corners_and_tag_are_dragged() {
    let Some((mut h, p, _)) = on_sheet(|p, [_, open]| {
        put(p, paper_cloud(Some(open)));
    }) else {
        return;
    };
    let cloud = |h: &Harness<'_, DriftApp>| clouds(h, &p)[0].1.clone();
    let was = cloud(&h);
    let before = depth(&h);
    // Its tag alone.
    let tag = was.ring[0] + was.tag.unwrap();
    drag_paper(&mut h, tag, tag + V(20.0, 0.0));
    let now = cloud(&h);
    assert_eq!(now.ring, was.ring);
    assert!((now.tag.unwrap().x - 80.0).abs() < 1.0, "{:?}", now.tag);
    // Its first corner: the tag stays where it is.
    drag_paper(&mut h, V(40.0, 220.0), V(32.0, 212.0));
    let last = cloud(&h);
    assert!(
        last.ring[0].distance(V(32.0, 212.0)) < 1.0,
        "{}",
        last.ring[0]
    );
    assert_eq!(last.ring[1..], was.ring[1..]);
    let tag = |c: &RevisionCloud| c.ring[0] + c.tag.unwrap();
    assert!(tag(&last).distance(tag(&now)) < 1e-6);
    assert_eq!(depth(&h), before + 2);
    // By its scallops, all of it.
    let edge = V(75.0, 251.0);
    drag_paper(&mut h, edge, edge + V(0.0, 10.0));
    let moved = cloud(&h);
    assert!((moved.ring[2].y - last.ring[2].y - 10.0).abs() < 1.0);
    assert_eq!(depth(&h), before + 3);
}

#[test]
fn a_new_revision_is_made_for_a_picked_cloud() {
    let Some((mut h, p, _)) = on_sheet(|p, [_, open]| {
        put(p, paper_cloud(Some(open)));
    }) else {
        return;
    };
    click_paper(&mut h, V(60.0, 219.0));
    let before = depth(&h);
    h.get_by_value("B · Issue B").click();
    h.run();
    save_png("drift_ui_sheet_cloud_inspector.png", &mut h);
    h.get_by_label("New revision").click();
    h.run();
    h.run();
    assert_eq!(depth(&h), before + 1);
    let doc = &h.state().drawing.editor.doc;
    let (id, issue) = doc.issues().last().unwrap();
    assert_eq!(issue.rev, "C");
    assert_eq!(clouds(&h, &p)[0].1.issue, Some(*id));
}

#[test]
fn a_duplicated_sheet_has_no_clouds() {
    let Some((mut h, p, _)) = on_sheet(|p, [_, open]| {
        put(p, paper_cloud(Some(open)));
        put(p, SheetAnnotation::note("KEPT", V(350.0, 220.0)));
    }) else {
        return;
    };
    h.state_mut().duplicate_sheet(p.sheet, true);
    h.run();
    let doc = &h.state().drawing.editor.doc;
    let copy = doc
        .sheets()
        .map(|(_, s)| s)
        .find(|s| s.name.ends_with("copy"));
    let kinds: Vec<_> = copy
        .unwrap()
        .annotations
        .values()
        .map(|a| a.type_name())
        .collect();
    assert_eq!(kinds, ["Sheet note"]);
}

#[test]
fn the_title_block_editor_shows_a_clouds_revision() {
    let Some((mut h, p, _)) = on_sheet(|p, [_, b]| {
        put(p, paper_cloud(Some(b)));
    }) else {
        return;
    };
    h.state_mut().edit_title_block(p.sheet);
    h.run();
    let shown = |h: &Harness<'_, DriftApp>| {
        let app = h.state();
        let e = app.drawing.title_block_editor.as_ref().unwrap();
        let sheet = app.drawing.editor.doc.sheet(p.sheet).unwrap();
        let shown = app.previewed_sheet(e, sheet);
        (shown.revisions.len(), shown.revision().map(str::to_owned))
    };
    // As the sheet prints, the whole of it too: not the sample a sheet with none is given.
    assert_eq!(shown(&h), (1, Some("B".into())));
    h.get_by_label("Sheet").click();
    h.run();
    assert_eq!(shown(&h), (1, Some("B".into())));
}
