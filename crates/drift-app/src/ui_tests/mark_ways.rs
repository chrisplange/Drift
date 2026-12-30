//! A section's cutting line jogged and dragged by its corners, and an elevation that looks
//! several ways, from the Inspector.

use drift_core::{Annotation, AnnotationId};

use super::*;

const V: fn(f64, f64) -> DVec2 = DVec2::new;

fn depth(h: &Harness<'_, DriftApp>) -> usize {
    h.state().drawing.editor.history.undo_depth()
}

fn mark(h: &Harness<'_, DriftApp>, id: AnnotationId) -> Annotation {
    let doc = &h.state().drawing.editor.doc;
    doc.annotation(id).expect("the mark").clone()
}

/// A window with `a` in the model, picked.
fn picked(a: Annotation) -> Option<(Harness<'static, DriftApp>, AnnotationId)> {
    let mut h = harness()?;
    h.state_mut().grid_snap = false;
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let id = ed.doc.add_annotation(a).unwrap();
    ed.commit("Mark");
    ed.selected_annotation = Some(id);
    h.run();
    Some((h, id))
}

fn drag(h: &mut Harness<'_, DriftApp>, from: DVec2, to: DVec2) {
    let (from, to) = (screen(h, from), screen(h, to));
    h.hover_at(from);
    h.run();
    button(h, from, true);
    h.run();
    for k in 1..=4 {
        h.hover_at(from + (to - from) * (k as f32 / 4.0));
        h.run();
    }
    button(h, to, false);
    h.run();
}

fn near(a: &[DVec2], b: &[DVec2]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.distance(*b) < 0.6)
}

#[test]
fn a_section_is_jogged_and_its_corners_dragged() {
    let straight = Annotation::Section {
        set: Default::default(),
        a: V(-50.0, 0.0),
        b: V(50.0, 0.0),
        via: Vec::new(),
        label: "A".into(),
        sheet: String::new(),
        flip: false,
        view: None,
    };
    let Some((mut h, id)) = picked(straight) else {
        return;
    };
    let steps = depth(&h);
    h.get_by_label("Add jog").click();
    h.run();
    let line = mark(&h, id).cutting_line();
    let jogged = [V(-50.0, 0.0), V(0.0, 0.0), V(0.0, 10.0), V(50.0, 10.0)];
    assert!(near(&line, &jogged), "{line:?}");
    assert_eq!(depth(&h), steps + 1);
    // A corner dragged along stays level with the one before it, and the next follows only
    // when it is dragged too.
    drag(&mut h, V(0.0, 0.0), V(-20.0, 1.0));
    let line = mark(&h, id).cutting_line();
    assert!(
        near(&line[1..2], &[V(-20.0, 0.0)]) && line[1].y == 0.0,
        "{line:?}"
    );
    assert_eq!(depth(&h), steps + 2, "one undo step");
    // Dropped on the corner beside it, it goes.
    let (from, to) = (line[1], line[2]);
    drag(&mut h, from, to);
    assert_eq!(mark(&h, id).cutting_line().len(), 3);
    h.get_by_label("Straighten").click();
    h.run();
    assert_eq!(mark(&h, id).cutting_line().len(), 2);
    // Dragged by the middle it moves whole, corners and all.
    let before = mark(&h, id).cutting_line();
    let at = (before[0] + before[1]) * 0.5;
    drag(&mut h, at, at + V(0.0, 15.0));
    let after = mark(&h, id).cutting_line();
    let moved: Vec<DVec2> = before.iter().map(|p| *p + V(0.0, 15.0)).collect();
    assert!(near(&after, &moved), "{after:?}");
}

#[test]
fn an_elevation_looks_more_ways_and_makes_a_view_of_each() {
    let one = Annotation::Elevation {
        set: Default::default(),
        at: V(0.0, 0.0),
        angle: 90.0,
        label: "1".into(),
        sheet: String::new(),
        view: None,
        more: Vec::new(),
    };
    let Some((mut h, id)) = picked(one) else {
        return;
    };
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let corners = [(-40.0, -30.0), (40.0, -30.0), (40.0, 30.0), (-40.0, 30.0)]
        .map(|p| ed.doc.add_point(p.into()));
    for k in 0..4 {
        ed.doc.add_line(corners[k], corners[(k + 1) % 4]).unwrap();
    }
    ed.commit("Room");
    h.run();
    for way in ["Behind", "Left", "Right"] {
        h.get_by_role_and_label(egui::accesskit::Role::CheckBox, way)
            .click();
        h.run();
    }
    let arms = |h: &Harness<'_, DriftApp>| -> Vec<(f64, String, bool)> {
        let ways = mark(h, id).arms().into_iter();
        ways.map(|a| (a.angle, a.label, a.view.is_some())).collect()
    };
    let way = |angle: f64, label: &str, linked: bool| (angle, label.to_owned(), linked);
    assert_eq!(
        arms(&h),
        [
            way(90.0, "1", false),
            way(180.0, "3", false),
            way(270.0, "2", false),
            way(0.0, "4", false)
        ]
    );
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Behind")
        .click();
    h.run();
    // Turned, it turns whole.
    h.get_by_label("→").click();
    h.run();
    assert_eq!(
        arms(&h),
        [
            way(0.0, "1", false),
            way(90.0, "3", false),
            way(270.0, "4", false)
        ]
    );
    // A view of each, in one step, each of the wall it looks at.
    let steps = depth(&h);
    h.state_mut().make_view_from_mark(id);
    h.run();
    assert_eq!(depth(&h), steps + 1);
    assert!(arms(&h).iter().all(|a| a.2));
    let names: Vec<String> = {
        let doc = &h.state().drawing.editor.doc;
        doc.views().map(|(_, v)| v.name.clone()).collect()
    };
    assert_eq!(names, ["Elevation 1", "Elevation 3", "Elevation 4"]);
    // With a view each, there are none to make.
    h.state_mut().make_view_from_mark(id);
    h.run();
    assert_eq!(depth(&h), steps + 1);
}

#[test]
fn backspace_takes_back_the_start_and_nothing_else() {
    let Some(mut h) = harness() else { return };
    h.state_mut().switch_tool(ToolKind::Section);
    h.run();
    click_world(&mut h, V(-50.0, 0.0));
    click_world(&mut h, V(50.0, 0.0));
    assert!(h.state().drawing.editor.selected_annotation.is_some());
    click_world(&mut h, V(-50.0, 30.0));
    h.key_press(Key::Backspace);
    h.run();
    assert!(!h.state().tool.is_busy());
    let marks = h.state().drawing.editor.doc.annotations().count();
    assert_eq!(marks, 1, "the mark drawn before stays");
}

/// Pictures of a jogged section, picked, and four-way elevations in each style, for review:
/// `target/tmp/drift_mark_ways_{style}.png`.
#[test]
#[ignore = "writes pictures to look at"]
fn mark_ways_for_review() {
    for style in drift_core::MarkStyle::ALL {
        let Some(mut h) = harness() else { return };
        h.ctx.set_theme(egui::Theme::Light);
        let ed = &mut h.state_mut().drawing.editor;
        ed.doc.begin();
        ed.doc.set_draft_style(drift_core::DraftStyle {
            mark: style,
            ..ed.doc.draft_style()
        });
        let section = ed
            .doc
            .add_annotation(Annotation::Section {
                set: Default::default(),
                a: V(-70.0, -20.0),
                b: V(70.0, 0.0),
                via: vec![V(0.0, -20.0), V(0.0, 0.0)],
                label: "A".into(),
                sheet: "A-301".into(),
                flip: false,
                view: None,
            })
            .unwrap();
        for (x, sheets) in [
            (-35.0, ["A-201"; 4]),
            (35.0, ["A-201", "A-201", "A-202", ""]),
        ] {
            let arm = |k: usize| drift_core::Arm {
                port: None,
                range: None,
                angle: 90.0 * (k + 1) as f64,
                label: (k + 1).to_string(),
                sheet: sheets[k].into(),
                view: None,
            };
            ed.doc
                .add_annotation(Annotation::Elevation {
                    set: Default::default(),
                    at: V(x, 45.0),
                    angle: 90.0,
                    label: "1".into(),
                    sheet: sheets[0].into(),
                    view: None,
                    more: (1..4).map(arm).collect(),
                })
                .unwrap();
        }
        ed.commit("Marks");
        ed.selected_annotation = Some(section);
        h.state_mut().drawing.view.fit_target = Some(drift_core::Bounds {
            min: V(-95.0, -40.0),
            max: V(95.0, 75.0),
        });
        h.run();
        h.run();
        save_png(&format!("drift_mark_ways_{}.png", style.key()), &mut h);
    }
}

#[test]
fn a_picked_elevation_mark_shows_where_it_is_taken_and_how_far_it_sees() {
    let mark = Annotation::Elevation {
        set: Default::default(),
        at: V(0.0, 0.0),
        angle: 90.0,
        label: "1".into(),
        sheet: String::new(),
        view: None,
        more: Vec::new(),
    };
    let Some((mut h, id)) = picked(mark) else {
        return;
    };
    // One way, so one indicator line through the mark and one view range line in front.
    let sights = h.state().picked_sights();
    assert_eq!(sights.len(), 1);
    let sight = sights[0];
    assert!(sight.at[0].y.abs() < 1e-9 && sight.at[1].y.abs() < 1e-9);
    assert!(sight.at[0].x < 0.0 && sight.at[1].x > 0.0);
    assert!(sight.far[0].y > 0.0 && (sight.far[0].y - sight.far[1].y).abs() < 1e-9);
    // Looking a second way, it shows both.
    let ed = &mut h.state_mut().drawing.editor;
    let mut two = ed.doc.annotation(id).expect("the mark").clone();
    if let Annotation::Elevation { more, .. } = &mut two {
        more.push(drift_core::Arm {
            angle: 0.0,
            label: "2".into(),
            sheet: String::new(),
            view: None,
            port: None,
            range: None,
        });
    }
    ed.doc.begin();
    ed.doc.set_annotation(id, two).unwrap();
    ed.commit("Ways");
    h.run();
    assert_eq!(h.state().picked_sights().len(), 2);
    // Not picked, nothing shows.
    h.state_mut().drawing.editor.selected_annotation = None;
    h.run();
    assert!(h.state().picked_sights().is_empty());
}

#[test]
fn the_lines_of_a_picked_elevation_mark_are_dragged_to_set_what_it_sees() {
    let looks_up = Annotation::Elevation {
        set: Default::default(),
        at: V(0.0, 0.0),
        angle: 90.0,
        label: "1".into(),
        sheet: String::new(),
        view: None,
        more: Vec::new(),
    };
    let Some((mut h, id)) = picked(looks_up) else {
        return;
    };
    let range = |h: &Harness<'_, DriftApp>| mark_range(h, id);
    assert_eq!(range(&h), None);
    // With a range near at hand, so its grips are in the window.
    let near_by = drift_core::MarkRange {
        left: -40.0,
        right: 40.0,
        depth: 60.0,
    };
    let ed = &mut h.state_mut().drawing.editor;
    let mut ranged = ed.doc.annotation(id).expect("the mark").clone();
    ranged.set_range(0, Some(near_by));
    ed.doc.begin();
    ed.doc.set_annotation(id, ranged).unwrap();
    ed.commit("Range");
    h.run();
    let close = |a: f64, b: f64| (a - b).abs() < 0.6;
    // The view range line, by its middle: nearer, it sees less far. One undo step.
    let steps = depth(&h);
    drag(&mut h, V(0.0, 60.0), V(0.0, 30.0));
    let now = range(&h).expect("a range");
    assert!(close(now.depth, 30.0), "{now:?}");
    assert_eq!((now.left, now.right), (-40.0, 40.0));
    assert_eq!(depth(&h), steps + 1);
    // The right end of the indicator line: only along the line, whatever the pointer does.
    drag(&mut h, V(40.0, 0.0), V(20.0, 10.0));
    let now = range(&h).expect("a range");
    assert!(close(now.right, 20.0) && close(now.depth, 30.0), "{now:?}");
    // The left end can't pass the right one.
    drag(&mut h, V(-40.0, 0.0), V(50.0, 0.0));
    let now = range(&h).expect("a range");
    assert!(now.left < now.right && now.left > 0.0, "{now:?}");
    // The lines are where the range is.
    let sight = h.state().picked_sights()[0];
    assert_eq!(sight.range, now);
    // Undone, each drag goes back by itself.
    h.state_mut().drawing.editor.undo();
    h.run();
    assert!(close(range(&h).expect("a range").left, -40.0));
}

#[test]
fn a_drag_on_a_line_of_a_mark_that_sees_all_gives_it_a_range() {
    let looks_up = Annotation::Elevation {
        set: Default::default(),
        at: V(0.0, 0.0),
        angle: 90.0,
        label: "1".into(),
        sheet: String::new(),
        view: None,
        more: Vec::new(),
    };
    let Some((mut h, id)) = picked(looks_up) else {
        return;
    };
    // Something to see: a line across in front of it.
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let (p, q) = (
        ed.doc.add_point(V(-30.0, 50.0)),
        ed.doc.add_point(V(30.0, 50.0)),
    );
    ed.doc.add_line(p, q).unwrap();
    ed.commit("Line");
    ed.selected_annotation = Some(id);
    h.run();
    let sight = h.state().picked_sights()[0];
    assert!((sight.range.depth - 50.0).abs() < 1e-6, "{sight:?}");
    drag(&mut h, V(0.0, 50.0), V(0.0, 35.0));
    let now = mark_range(&h, id).expect("a range");
    assert!((now.depth - 35.0).abs() < 0.6, "{now:?}");
    // (As wide as it was shown.)
    assert!((now.left + 30.0).abs() < 1e-6 && (now.right - 30.0).abs() < 1e-6);
}

fn mark_range(h: &Harness<'_, DriftApp>, id: AnnotationId) -> Option<drift_core::MarkRange> {
    mark(h, id).arms()[0].range
}

#[test]
#[ignore = "writes a picture to look at"]
fn view_range_for_review() {
    let Some(mut h) = harness() else { return };
    h.ctx.set_theme(egui::Theme::Light);
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    // A room, and a mark in it that looks up with a range and right with none.
    let corners = [
        V(-80.0, -40.0),
        V(80.0, -40.0),
        V(80.0, 70.0),
        V(-80.0, 70.0),
    ];
    let points = corners.map(|p| ed.doc.add_point(p));
    for k in 0..4 {
        ed.doc.add_line(points[k], points[(k + 1) % 4]).unwrap();
    }
    let range = Some(drift_core::MarkRange {
        left: -45.0,
        right: 30.0,
        depth: 50.0,
    });
    let mark = Annotation::Elevation {
        set: drift_core::MarkSet {
            range,
            ..Default::default()
        },
        at: V(-10.0, -10.0),
        angle: 90.0,
        label: "1".into(),
        sheet: "A-201".into(),
        view: None,
        more: vec![drift_core::Arm {
            angle: 0.0,
            label: "2".into(),
            sheet: "A-201".into(),
            view: None,
            port: None,
            range: None,
        }],
    };
    let id = ed.doc.add_annotation(mark).unwrap();
    ed.commit("Mark");
    ed.selected_annotation = Some(id);
    h.state_mut().drawing.view.fit_target = Some(drift_core::Bounds {
        min: V(-95.0, -50.0),
        max: V(95.0, 80.0),
    });
    h.run();
    h.run();
    save_png("drift_view_range.png", &mut h);
}
