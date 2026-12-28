//! Tag all, and a tag in the Inspector.

use drift_core::{Anchor, OpeningId, SheetAnnotation, SheetAnnotationId, SheetLeader, TagHost};
use drift_edit::tags::TagKind;

use super::sheet_annotations::{click, drag};
use super::sheet_tables::{add_wall, depth, on_page, on_paper, on_sheet, place_door, said, undo};
use super::sheets_panel::right_click;
use super::*;
use crate::commands::Command;
use crate::sheet_notes::{SheetShape, tests::Plan};

const V: fn(f64, f64) -> DVec2 = DVec2::new;

/// The sheet's notes that point at something, with what.
fn tags(h: &Harness<'_, DriftApp>, p: &Plan) -> Vec<(SheetAnnotationId, String, TagHost)> {
    let doc = &h.state().drawing.editor.doc;
    let notes = doc.sheet(p.sheet).unwrap().annotations.iter();
    notes
        .filter_map(|(id, a)| match a {
            SheetAnnotation::Note { text, leaders, .. } => {
                Some((*id, text.clone(), leaders.first()?.host?))
            }
            _ => None,
        })
        .collect()
}

pub(super) fn note(
    h: &mut Harness<'_, DriftApp>,
    p: &Plan,
    text: &str,
    door: OpeningId,
    at: DVec2,
) {
    let ed = &mut h.state_mut().drawing.editor;
    let to = Anchor::Free(ed.doc.opening_middle(door).unwrap());
    let mut a = SheetAnnotation::note(text, at);
    if let SheetAnnotation::Note { leaders, .. } = &mut a {
        leaders.push(SheetLeader {
            host: Some(TagHost::Opening(door)),
            ..SheetLeader::through(p.port, to)
        });
    }
    ed.doc.begin();
    ed.doc.add_sheet_annotation(p.sheet, a).unwrap();
    ed.commit("Note");
    h.run();
}

/// The boxes of the page's tags' text, and their frames: none over another.
fn apart(h: &Harness<'_, DriftApp>) -> bool {
    let app = h.state();
    let sheet = app.current_sheet().unwrap();
    let sheet = app.drawing.editor.doc.sheet(sheet).unwrap();
    let boxes: Vec<_> = app
        .sheet_layouts(&h.ctx, sheet)
        .iter()
        .filter_map(|l| l.text_rect())
        .collect();
    let clear = |(i, a): (usize, &egui::Rect)| boxes[i + 1..].iter().all(|b| !a.intersects(*b));
    boxes.iter().enumerate().all(clear)
}

#[test]
fn tag_all_adds_one_tag_per_untagged_door_in_the_view_in_one_undo_step() {
    let Some((mut h, p)) = on_sheet(add_wall) else {
        return;
    };
    let doors = [100.0, 700.0, 1300.0].map(|at| place_door(&mut h, at));
    // One has a tag, one a plain note.
    note(&mut h, &p, "No. {mark}", doors[0], V(120.0, 230.0));
    note(&mut h, &p, "Keep shut", doors[1], V(220.0, 230.0));
    let steps = depth(&h);
    // From the view's menu.
    let at = on_paper(&h, V(110.0, 110.0));
    right_click(&mut h, at);
    h.run();
    h.get_by_label_contains("Tag all").click();
    h.run();
    h.run();
    save_png("drift_ui_tag_all_menu.png", &mut h);
    h.get_by_label("Doors (2)").click();
    h.run();
    h.run();
    assert_eq!(said(&h), "Tagged 2 doors");
    assert_eq!(depth(&h), steps + 1);
    let made = tags(&h, &p);
    let made: Vec<_> = made.iter().filter(|t| t.1 == "{mark}").collect();
    let on: Vec<TagHost> = made.iter().map(|t| t.2).collect();
    assert_eq!(on, [doors[1], doors[2]].map(TagHost::Opening));
    // They are picked, and read their doors' marks.
    let picked = h.state().picked_sheet_annotations().clone();
    assert!(made.iter().all(|t| picked.contains(&t.0)) && picked.len() == 2);
    for mark in ["No. D01", "D02", "D03"] {
        let there = on_page(&h).iter().filter(|w| *w == mark).count();
        assert_eq!(there, 1, "{mark}: {:?}", on_page(&h));
    }
    assert!(apart(&h));
    save_png("drift_ui_tag_all.png", &mut h);
    // Again there is nothing to tag, and no step.
    let ctx = h.ctx.clone();
    h.state_mut().tag_all(&ctx, TagKind::Doors, 0.0);
    assert_eq!(depth(&h), steps + 1);
    undo(&mut h);
    assert_eq!(tags(&h, &p).len(), 2);
}

/// Each kind says what it is, from the palette; and a tag goes with its door.
#[test]
fn walls_blocks_and_fills_are_tagged_and_a_deleted_doors_tag_goes() {
    let Some((mut h, p)) = on_sheet(|p| {
        add_wall(p);
        let doc = &mut p.ed.doc;
        let at = [
            V(0.0, -450.0),
            V(600.0, -450.0),
            V(600.0, -100.0),
            V(0.0, -100.0),
        ];
        let c = at.map(|q| doc.add_point(q));
        let sides: Vec<_> = (0..4)
            .map(|i| doc.add_line(c[i], c[(i + 1) % 4]).unwrap())
            .collect();
        doc.add_fill(drift_core::Fill::new(
            sides,
            V(300.0, -200.0),
            drift_core::FillKind::Solid,
        ));
        let item = drift_core::BlockItem {
            shape: drift_core::Shape::Circle {
                center: V(0.0, 0.0),
                radius: 60.0,
            },
            style: drift_core::LineKind::Solid,
            appearance: Default::default(),
            under: false,
            hidden: false,
        };
        let block = doc.add_block(drift_core::Block {
            name: "Stool".into(),
            items: vec![item],
            ..Default::default()
        });
        for x in [900.0, 1100.0] {
            let copy = drift_core::Instance::new(block, V(x, -300.0));
            doc.add_instance(copy).unwrap();
        }
    }) else {
        return;
    };
    let door = place_door(&mut h, 700.0);
    let ctx = h.ctx.clone();
    for (kind, said_now) in [
        (TagKind::Doors, "Tagged 1 door"),
        (TagKind::Walls, "Tagged 1 wall"),
        (TagKind::Blocks, "Tagged 2 blocks"),
        (TagKind::Fills, "Tagged 1 fill"),
        (TagKind::Windows, "No windows here without a tag"),
    ] {
        let at = on_paper(&h, V(110.0, 110.0));
        h.hover_at(at);
        for _ in 0..4 {
            h.step();
        }
        for pressed in [true, false] {
            button(&h, at, pressed);
            h.run();
        }
        h.state_mut().run_command(&ctx, Command::TagAll(kind));
        h.run();
        h.run();
        assert_eq!(said(&h), said_now);
    }
    let page = on_page(&h);
    for (words, n) in [("D01", 1), ("50", 1), ("Stool", 2), ("0.21 m²", 1)] {
        let there = page.iter().filter(|w| *w == words).count();
        assert_eq!(there, n, "{words}: {page:?}");
    }
    assert!(apart(&h));
    save_png("drift_ui_tags.png", &mut h);
    // The Inspector says what the tag is on, and offers what that has.
    let tag = tags(&h, &p)[0].clone();
    let rect = {
        let sheet = h.state().drawing.editor.doc.sheet(p.sheet).unwrap();
        let layouts = h.state().sheet_layouts(&h.ctx, sheet);
        let l = layouts.iter().find(|l| l.id == tag.0).unwrap();
        // (Its line comes to its frame from below.)
        let SheetShape::Note(n) = &l.shape else {
            panic!("a note");
        };
        let ends = &n.leaders[0].points;
        let text = l.text_rect().unwrap();
        assert!(ends.len() == 2 && ends[1].y > text.center().y && ends[0].y > ends[1].y);
        text
    };
    click(&mut h, rect.center());
    h.run();
    h.run();
    assert!(h.query_by_label_contains("Door D01 in Plan").is_some());
    // An area on its fill is dragged by its middle as any note is, and stays the fill's.
    let find = |h: &Harness<'_, DriftApp>| {
        let on = |t: &(_, String, TagHost)| t.1 == "{area}";
        tags(h, &p).into_iter().find(on).unwrap()
    };
    let area = find(&h);
    let at = |h: &Harness<'_, DriftApp>| {
        let doc = &h.state().drawing.editor.doc;
        match doc.sheet_annotation(p.sheet, area.0) {
            Some(SheetAnnotation::Note { at, .. }) => *at,
            _ => panic!("a note"),
        }
    };
    let was = at(&h);
    let from = on_paper(&h, was);
    click(&mut h, from);
    h.run();
    drag(&mut h, from, from + egui::vec2(60.0, 40.0));
    h.run();
    assert!(at(&h).distance(was) > 20.0);
    assert_eq!(find(&h).2, area.2);
    undo(&mut h);
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    ed.doc.remove_opening(door);
    ed.commit("Delete door");
    h.run();
    h.run();
    assert_eq!(tags(&h, &p).len(), 4);
    assert!(!on_page(&h).iter().any(|w| w == "D01"));
    undo(&mut h);
    assert_eq!(tags(&h, &p).len(), 5);
}
