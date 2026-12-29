//! Elevations drawn from a plan, without a window: opens a drawing, draws the elevations of the
//! room round a point, draws on them as someone who ties nothing down would, then changes the
//! plan, and writes a picture of each state. Measures how long following takes.
//! `cargo run -p drift-edit --example room_views -- plan.drift out-folder x y` (x and y in mm).

use std::collections::BTreeSet;
use std::path::Path;
use std::time::Instant;

use drift_core::{DVec2, Document, EntityId, Shape, SketchText};
use drift_edit::editor::Editor;
use drift_edit::room_views::{Missing, RoomReport};

const INCH: f64 = 25.4;

/// The drawing in lines: `drawn` by hand in blue, `look` in red.
fn picture(ed: &Editor, path: &Path, drawn: &BTreeSet<EntityId>, look: &BTreeSet<EntityId>) {
    let doc = &ed.doc;
    let b = {
        let b = ed.bounds();
        drift_core::Bounds {
            min: b.min - 300.0,
            max: b.max + 300.0,
        }
    };
    let wide = 3600.0;
    let k = wide / b.size().x;
    let high = b.size().y * k;
    let mut map = tiny_skia::Pixmap::new(wide as u32, high as u32).unwrap();
    map.fill(tiny_skia::Color::WHITE);
    let mut line = |shape: &Shape, color: [u8; 3], width: f32| {
        let points = shape.flatten(1.0);
        let mut path = tiny_skia::PathBuilder::new();
        for (i, p) in points.iter().enumerate() {
            let p = (*p - b.min) * k;
            let (x, y) = (p.x as f32, (high - p.y) as f32);
            if i == 0 {
                path.move_to(x, y)
            } else {
                path.line_to(x, y)
            }
        }
        let Some(path) = path.finish() else { return };
        let mut paint = tiny_skia::Paint::default();
        paint.set_color_rgba8(color[0], color[1], color[2], 255);
        paint.anti_alias = true;
        let stroke = tiny_skia::Stroke {
            width,
            ..Default::default()
        };
        map.stroke_path(&path, &paint, &stroke, Default::default(), None);
    };
    for (id, _) in doc.instances() {
        for item in doc.instance_shown(id) {
            line(&item.shape, [110, 110, 110], 1.2);
        }
    }
    for (id, e) in doc.iter() {
        if e.kind.is_point() || e.style != drift_core::LineKind::Solid {
            continue;
        }
        let Some(shape) = doc.shape(id) else { continue };
        let heavy = doc
            .layer(e.layer)
            .is_some_and(|l| l.name == "Model cut" || l.name == "Walls");
        let (color, width) = if look.contains(&id) {
            ([215, 30, 30], 3.0)
        } else if drawn.contains(&id) {
            ([25, 95, 215], 2.2)
        } else {
            ([20, 20, 20], if heavy { 3.6 } else { 1.8 })
        };
        line(&shape, color, width);
    }
    std::fs::write(path, map.encode_png().unwrap()).unwrap();
}

/// Lines from point to point.
fn poly(doc: &mut Document, points: &[DVec2]) -> Vec<EntityId> {
    let ids: Vec<EntityId> = points.iter().map(|p| doc.add_point(*p)).collect();
    ids.windows(2)
        .filter_map(|w| doc.add_line(w[0], w[1]).ok())
        .collect()
}

fn rect(doc: &mut Document, lo: DVec2, hi: DVec2) -> Vec<EntityId> {
    let (a, b, c, d) = (lo, DVec2::new(hi.x, lo.y), hi, DVec2::new(lo.x, hi.y));
    poly(doc, &[a, b, c, d, a])
}

fn say(what: &str, r: &Option<RoomReport>, took: std::time::Duration) {
    println!("{what}: {took:?}");
    match r {
        None => println!("  nothing to follow"),
        Some(r) => println!(
            "  lines {}, carried {}, to look at {}, put back {}, lost {:?}, notes {:?}",
            r.lines, r.carried, r.to_look_at, r.put_back, r.lost, r.notes
        ),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let [_, plan, out, x, y] = &args[..] else {
        panic!("plan.drift out-folder x y");
    };
    let out = Path::new(out);
    std::fs::create_dir_all(out).unwrap();
    let (doc, _) = drift_io::load(&std::fs::read_to_string(plan).unwrap()).unwrap();
    let mut ed = Editor::new(doc);
    let at = DVec2::new(x.parse().unwrap(), y.parse().unwrap());
    let missing = ed.room_heights_missing(at).unwrap();
    println!("missing {missing:?}");
    let said: Vec<_> = missing
        .iter()
        .map(|m| {
            let inches = match m {
                Missing::Walls => 96.0,
                Missing::Sill(_) => 42.0,
                Missing::Opening(_) => 80.0,
            };
            (*m, inches * INCH)
        })
        .collect();
    if !said.is_empty() {
        assert!(ed.say_room_heights(&said));
    }
    let none = BTreeSet::new();
    let t = Instant::now();
    let made = ed.make_room_views(at, None);
    println!("made {made:?} in {:?}", t.elapsed());
    picture(&ed, &out.join("1-made.png"), &none, &none);

    // The first elevation, and its window.
    let (_, model) = ed.doc.models().next().unwrap();
    let view = &model.views[0];
    let origin = view.at;
    let window = ed
        .doc
        .openings()
        .find(|(_, o)| o.sill.is_some())
        .map(|(id, _)| id)
        .unwrap();
    let name = window.to_string();
    let own = view.curves.iter().filter(|c| {
        c.origin
            .parts
            .iter()
            .any(|p| model.parts[*p as usize].starts_with(&name))
    });
    let mut w = drift_core::Bounds::EMPTY;
    for c in own {
        let b = c.shape.bounds();
        w.include(b.min + origin);
        w.include(b.max + origin);
    }
    println!("window at {:?} to {:?}", w.min / INCH, w.max / INCH);
    let wall = drift_core::Bounds {
        min: view.bounds.min + origin,
        max: view.bounds.max + origin,
    };
    ed.doc.begin();
    let doc = &mut ed.doc;
    let v = |x: f64, y: f64| DVec2::new(x, y) * INCH;
    let mut drawn = Vec::new();
    // A casing round the window, a roman shade in it, a pendant away from it, and tile.
    drawn.extend(rect(doc, w.min - v(3.5, 3.5), w.max + v(3.5, 3.5)));
    for k in 1..4 {
        let y = w.max.y - 5.0 * INCH * f64::from(k);
        drawn.extend(poly(
            doc,
            &[DVec2::new(w.min.x + 50.0, y), DVec2::new(w.max.x - 50.0, y)],
        ));
    }
    let lamp = DVec2::new(wall.min.x + 20.0 * INCH, wall.max.y);
    drawn.extend(poly(doc, &[lamp, lamp - v(0.0, 8.0)]));
    for k in 0..2 {
        // (Tile courses under the window, right along the wall.)
        let y = wall.min.y + (37.5 + 1.5 * f64::from(k)) * INCH;
        drawn.extend(poly(
            doc,
            &[
                DVec2::new(wall.min.x + 20.0, y),
                DVec2::new(wall.max.x - 20.0, y),
            ],
        ));
    }
    let _ = doc.add_text(SketchText::new(
        "SHADE",
        w.center() - v(10.0, 2.0),
        3.0 * INCH,
    ));
    assert!(ed.commit("Draw"));
    let drawn: BTreeSet<EntityId> = drawn.into_iter().collect();
    let t = Instant::now();
    let r = ed.follow_room_views();
    say("after drawing on it", &r, t.elapsed());
    picture(&ed, &out.join("2-drawn.png"), &drawn, &none);

    let steps = ed.history.undo_depth();
    let host = ed.opening_span(window).unwrap();
    ed.doc.begin();
    assert!(ed.slide_opening(window, host.0 + 10.0 * INCH));
    assert!(ed.commit("Move window"));
    let t = Instant::now();
    let r = ed.follow_room_views();
    say("window moved 10 in", &r, t.elapsed());
    println!("  undo steps {} (was {steps})", ed.history.undo_depth());
    // (They stay so until someone has looked.)
    let mut look = r.map(|r| r.look_at).unwrap_or_default();
    picture(&ed, &out.join("3-moved.png"), &drawn, &look);
    // More of what sends a drafter back to an elevation, one after another.
    let cabinet = |ed: &Editor, name: &str, n: usize| {
        let all = ed.doc.instances();
        let mut own = all.filter(|(_, i)| ed.doc.block(i.block).unwrap().name.starts_with(name));
        own.nth(n).unwrap().0
    };
    type Edit = (&'static str, Box<dyn Fn(&mut Editor)>);
    let edits: Vec<Edit> = vec![
        (
            "window back, and 12 in narrower",
            Box::new(move |ed| {
                ed.undo();
                ed.set_opening_width(window, "36 in").unwrap();
            }),
        ),
        (
            "window sill up 4 in",
            Box::new(move |ed| ed.set_opening_sill(&[window], "46 in").unwrap()),
        ),
        (
            "ceiling to 9 ft",
            Box::new(|ed| ed.set_drawing_wall_height("9 ft").unwrap()),
        ),
        (
            "right wall cabinet 6 in along",
            Box::new(move |ed| {
                let id = cabinet(ed, "Wall Cabinet", 1);
                let mut i = *ed.doc.instance(id).unwrap();
                i.at.x += 6.0 * INCH;
                ed.doc.begin();
                ed.doc.set_instance(id, i).unwrap();
                assert!(ed.commit("Move"));
            }),
        ),
        (
            "left wall cabinet gone",
            Box::new(move |ed| {
                ed.selected_instances = [cabinet(ed, "Wall Cabinet", 0)].into();
                ed.delete_selection();
            }),
        ),
        (
            "room 12 in wider",
            Box::new(|ed| {
                let wide = 14.0 * 12.0 * INCH;
                let all = ed.doc.constraints();
                let mut own = all.filter(|(id, c)| {
                    !ed.doc.is_driven(*id) && c.value().is_some_and(|v| (v - wide).abs() < 0.1)
                });
                let id = own.next().expect("the room's width").0;
                drop(own);
                ed.set_dimension(id, wide + 12.0 * INCH).unwrap();
            }),
        ),
    ];
    for (k, (what, edit)) in edits.into_iter().enumerate() {
        edit(&mut ed);
        let t = Instant::now();
        let r = ed.follow_room_views();
        say(what, &r, t.elapsed());
        if k == 0 {
            look.clear();
        }
        look.extend(r.map(|r| r.look_at).unwrap_or_default());
        picture(&ed, &out.join(format!("4-{k}.png")), &drawn, &look);
    }
    let t = Instant::now();
    let r = ed.follow_room_views();
    say("again", &r, t.elapsed());
    std::fs::write(
        out.join("after.drift"),
        drift_io::save(&ed.doc, &Default::default()),
    )
    .unwrap();
}
