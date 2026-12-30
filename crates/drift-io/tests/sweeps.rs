//! Sweeps in a file (54.31, #1013): what is written, and what is read after an older build has
//! edited the drawing round them, passing them over.

use drift_core::blocks::{AS_DRAWN, ValueSet};
use drift_core::{Block, BlockItem, DVec2, Document, LineKind, Shape, Side, Sweep, SweepId};
use drift_io::{Metadata, load_with_notes, save};

/// A casing round two jambs and a head, of the block's one type.
fn drawing() -> (Document, SweepId) {
    let v = DVec2::new;
    let mut doc = Document::new();
    let face = |w: f64| {
        vec![BlockItem {
            shape: Shape::Line {
                a: v(0.0, 10.0),
                b: v(w, 10.0),
            },
            style: LineKind::Solid,
            appearance: Default::default(),
            under: false,
            hidden: false,
        }]
    };
    let mut block = Block {
        name: "Casing".into(),
        items: face(60.0),
        profile: true,
        ..Block::default()
    };
    let wide = ValueSet {
        name: "Wide".into(),
        items: face(90.0),
        ..ValueSet::default()
    };
    block.sets.insert(1, wide);
    // (Only a block that is a sketch has types.)
    let mut sketch = Document::new();
    let ends = [v(0.0, 10.0), v(60.0, 10.0)].map(|p| sketch.add_point(p));
    sketch.add_line(ends[0], ends[1]).unwrap();
    block.sketch = Some(sketch.into());
    let block = doc.add_block(block);
    let p = [(0., 0.), (0., 2000.), (800., 2000.), (800., 0.)].map(|p| doc.add_point(p.into()));
    let path = (0..3)
        .map(|k| doc.add_line(p[k], p[k + 1]).unwrap())
        .collect();
    let mut sweep = Sweep::new(path, Side::Left, block);
    sweep.set = 1;
    let id = doc.add_sweep(sweep).unwrap();
    drift_geom::sweeps::regenerate(&mut doc);
    (doc, id)
}

fn text(doc: &Document) -> String {
    save(doc, &Metadata::default())
}

/// The file with `edit` done to its records, as an older build would leave it.
fn edited(doc: &Document, edit: impl FnOnce(&mut serde_json::Value)) -> String {
    let mut file: serde_json::Value = serde_json::from_str(&text(doc)).unwrap();
    edit(&mut file);
    file.to_string()
}

fn without(file: &mut serde_json::Value, table: &str, ids: &[String]) {
    let records = file[table].as_array_mut().unwrap();
    let had = records.len();
    records.retain(|r| !ids.iter().any(|id| r["id"] == *id));
    assert_eq!(records.len() + ids.len(), had);
}

#[test]
fn a_sweep_is_read_as_written() {
    let (doc, id) = drawing();
    let first = text(&doc);
    let (back, _, notes) = load_with_notes(&first).unwrap();
    assert!(notes.is_empty() && back == doc);
    assert_eq!(text(&back), first);
    assert_eq!(back.sweep(id).unwrap().made.curves.len(), 2 * 3 + 2 + 2);
    // What is as usual isn't written, nor is anything where there are none.
    for word in [
        "\"flip\"",
        "\"caps\"",
        "\"mitres\"",
        "\"reveal\"",
        "\"own_path\"",
    ] {
        assert!(!first.contains(word), "{word}");
    }
    assert!(!text(&Document::new()).contains("sweeps"));
}

#[test]
fn a_block_an_older_build_deleted_leaves_the_lines_plain() {
    let (doc, id) = drawing();
    let s = doc.sweep(id).unwrap();
    let profile = s.profile.to_string();
    let file = edited(&doc, |f| without(f, "blocks", &[profile]));
    let (back, meta, notes) = load_with_notes(&file).unwrap();
    assert_eq!(notes, [format!("sweep {id} (its profile is gone)")]);
    assert!(!back.has_sweeps() && s.made.entities().all(|e| back.contains(e)));
    // Said once: saved as the app does, with what the file had, it doesn't come back.
    let (again, _, notes) = load_with_notes(&save(&back, &meta)).unwrap();
    assert!(notes.is_empty() && again == back, "{notes:?}");
}

#[test]
fn a_type_or_a_tick_an_older_build_took_off_keeps_the_sweep() {
    let (doc, id) = drawing();
    let file = edited(&doc, |f| {
        let block = f["blocks"][0].as_object_mut().unwrap();
        block.remove("sets");
        block.remove("profile");
    });
    let (mut back, meta, notes) = load_with_notes(&file).unwrap();
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(notes[0].contains("Wide"), "{notes:?}");
    assert_eq!(back.sweep(id).unwrap().set, AS_DRAWN);
    // The next type made has that one's number: the sweep isn't of it, saved or not.
    let (block, mut b) = back.blocks().next().map(|(i, b)| (i, b.clone())).unwrap();
    assert_eq!(b.free_set_id(), 1);
    let other = ValueSet {
        name: "Slim".into(),
        ..ValueSet::default()
    };
    b.sets.insert(1, other);
    back.set_block(block, b);
    let (again, _, notes) = load_with_notes(&save(&back, &meta)).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!(again.sweep(id).unwrap().set, AS_DRAWN);
}

#[test]
fn a_type_is_told_by_its_name() {
    let (doc, id) = drawing();
    let set_and_notes = |edit: &dyn Fn(&mut serde_json::Value)| {
        let file = edited(&doc, |f| edit(&mut f["blocks"][0]["sets"]));
        let (back, _, notes) = load_with_notes(&file).unwrap();
        (back.sweep(id).unwrap().set, notes)
    };
    // Its number given to another, and it under a new one.
    let (set, notes) = set_and_notes(&|sets| {
        let mut other = sets[0].clone();
        other["id"] = 2.into();
        sets[0]["name"] = "Slim".into();
        sets.as_array_mut().unwrap().push(other);
    });
    assert_eq!((set, notes.len()), (2, 0), "{notes:?}");
    // Renamed there, or another in its place: there is no telling, so it is said.
    let (set, notes) = set_and_notes(&|sets| sets[0]["name"] = "Slim".into());
    assert_eq!((set, notes.len()), (1, 1), "{notes:?}");
    assert!(notes[0].contains("Wide") && notes[0].contains("Slim"));
}

#[test]
fn a_path_an_older_build_deleted_is_done_without() {
    let (doc, id) = drawing();
    let s = doc.sweep(id).unwrap();
    let path: Vec<String> = s.source.iter().map(|c| c.to_string()).collect();
    // Part of it: the rest is its path. (It is made again on opening in the editor.)
    let file = edited(&doc, |f| without(f, "entities", &path[2..]));
    let (mut back, _, notes) = load_with_notes(&file).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!(back.sweep(id).unwrap().source, s.source[..2]);
    drift_geom::sweeps::regenerate(&mut back);
    assert_eq!(back.sweep(id).unwrap().made.curves.len(), 2 * 2 + 1 + 2);
    // All of it.
    let file = edited(&doc, |f| without(f, "entities", &path));
    let (back, _, notes) = load_with_notes(&file).unwrap();
    assert_eq!(notes, [format!("sweep {id} (its path is gone)")]);
    assert!(!back.has_sweeps() && s.made.entities().all(|e| back.contains(e)));
}

#[test]
fn a_line_an_older_build_deleted_or_moved_is_made_again() {
    let (doc, id) = drawing();
    let s = doc.sweep(id).unwrap();
    let line = s.made.curves.values().next().unwrap().to_string();
    let file = edited(&doc, |f| without(f, "entities", &[line]));
    let (mut back, _, notes) = load_with_notes(&file).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    let some_point = *s.made.points.values().next().unwrap();
    back.set_point(some_point, DVec2::new(-500.0, 3.0)).unwrap();
    let r = drift_geom::sweeps::regenerate(&mut back);
    assert_eq!((r.created, r.rebuilt, r.deleted), (1, 1, 0));
    let at = |doc: &Document| doc.point(some_point).unwrap();
    assert_eq!(at(&back), at(&doc));
}

#[test]
fn what_only_a_hand_edit_could_say_is_refused_or_left_out() {
    let (doc, id) = drawing();
    let s = doc.sweep(id).unwrap();
    let made = s.made.curves.values().next().unwrap().to_string();
    let refused = |edit: &dyn Fn(&mut serde_json::Value)| {
        load_with_notes(&edited(&doc, |f| edit(&mut f["sweeps"]))).is_err()
    };
    assert!(refused(&|s| s[0]["side"] = "up".into()));
    assert!(refused(&|s| s[0]["id"] = "x3".into()));
    assert!(refused(&|s| s[0]["curves"]["9:e1"] = made.clone().into()));
    assert!(refused(&|s| s[0]["curves"]["9:e1.0"] = made.clone().into()));
    assert!(refused(&|s| {
        let first = s[0].clone();
        s.as_array_mut().unwrap().push(first);
    }));
    // Along its own line: it would chase itself.
    let file = edited(&doc, |f| {
        f["sweeps"][0]["source"] = vec![made.clone()].into()
    });
    let (back, _, notes) = load_with_notes(&file).unwrap();
    assert!(!back.has_sweeps() && notes.len() == 1, "{notes:?}");
}

#[test]
fn a_view_hides_a_sweep_apart_from_what_older_builds_know() {
    use drift_core::{Bounds, LayerLook, View, ViewThing};
    let (mut doc, id) = drawing();
    let curve = doc.sweep(id).unwrap().source[0];
    let mut view = View::new(
        "Elevation",
        Bounds {
            min: DVec2::ZERO,
            max: DVec2::splat(500.0),
        },
        10.0,
    );
    let look = LayerLook {
        halftone: true,
        ..LayerLook::default()
    };
    view.hidden_things = [ViewThing::Curve(curve), ViewThing::Sweep(id)].into();
    view.thing_looks = [(ViewThing::Sweep(id), look)].into();
    let v = doc.add_view(view.clone());
    let written = text(&doc);
    assert!(written.contains(&format!(r#""hidden_things":["{curve}"]"#)));
    assert!(written.contains(&format!(r#""hidden_sweeps":["{id}"]"#)));
    let (back, _, notes) = load_with_notes(&written).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    let read = back.view(v).unwrap();
    assert_eq!(read.hidden_things, view.hidden_things);
    assert_eq!(read.thing_looks, view.thing_looks);
}
