//! Walls' heights and openings' sills: typed, by formula, renamed and undone.

use drift_core::{Amount, DVec2, Kind, OpeningId, WallId};

use crate::editor::{Editor, Pointer};
use crate::tools::{Input, Modifiers, ToolKind};

/// A 4 m wall with a door and a window in it.
fn plan() -> (Editor, WallId, OpeningId, OpeningId) {
    let mut ed = Editor::default();
    ed.prefs.auto_relations = false;
    ed.prefs.wall_thickness = 100.0;
    let mut tool = ToolKind::Wall.create();
    for x in [0.0, 4000.0] {
        let p = Pointer::new(DVec2::new(x, 0.0), 5.0);
        tool.handle(Input::Hover(p), &mut ed);
        tool.handle(Input::Click(p, Modifiers::default()), &mut ed);
    }
    tool.handle(Input::Finish, &mut ed);
    let wall = ed.doc.walls().next().unwrap().0;
    ed.set_opening_family("door.single");
    let door = ed.place_opening(wall, 0, 500.0).unwrap();
    ed.set_opening_family("window.casement");
    let window = ed.place_opening(wall, 0, 2200.0).unwrap();
    (ed, wall, door, window)
}

fn linked(value: f64, expr: &str) -> Option<Amount> {
    Some(Amount {
        value,
        expr: Some(expr.into()),
    })
}

#[test]
fn a_height_is_the_walls_own_or_the_drawings() {
    let (mut ed, w, door, window) = plan();
    let height = |ed: &Editor| ed.doc.height_of(ed.doc.wall(w).unwrap());
    assert_eq!(height(&ed), None, "nothing is said until it is set");
    let made = ed.doc.clone();
    ed.set_drawing_wall_height("2.7 m").unwrap();
    assert_eq!(height(&ed), Some(2700.0));
    ed.set_wall_height(&[w], "1100").unwrap();
    assert_eq!(height(&ed), Some(1100.0));
    // Cleared, it is the drawing's again; and nothing was drawn anew for any of it.
    ed.set_wall_height(&[w], " ").unwrap();
    assert_eq!(height(&ed), Some(2700.0));
    for (id, e) in made.iter() {
        assert_eq!(ed.doc.get(id), Some(e), "{id}");
    }
    // A door stands on the floor; a window isn't known to.
    let sills = |ed: &Editor| [door, window].map(|o| ed.doc.opening(o).unwrap().sill_height());
    assert_eq!(sills(&ed), [Some(0.0), None]);
    ed.set_opening_sill(&[door, window], "900").unwrap();
    assert_eq!(sills(&ed), [Some(900.0); 2]);
    let top = ed.doc.opening(window).unwrap();
    assert_eq!(top.head_height(), Some(900.0 + top.height));
    // One step each.
    ed.undo();
    assert_eq!(sills(&ed), [Some(0.0), None]);
    ed.undo();
    ed.undo();
    assert_eq!(height(&ed), Some(2700.0));
    ed.undo();
    assert_eq!(ed.doc, made);
    for bad in ["0", "-5", "nothing"] {
        assert!(ed.set_wall_height(&[w], bad).is_err(), "{bad}");
        assert!(ed.set_drawing_wall_height(bad).is_err(), "{bad}");
    }
    assert!(ed.set_opening_sill(&[window], "-1").is_err());
    assert_eq!(ed.doc, made);
    // Nought is a sill: the window reaches the floor.
    ed.set_opening_sill(&[window], "0").unwrap();
    assert_eq!(sills(&ed), [Some(0.0); 2]);
}

#[test]
fn a_formula_height_follows_its_variable() {
    let (mut ed, w, _, window) = plan();
    let storey = ed.add_variable("storey", "2700", Kind::Length).unwrap();
    ed.set_drawing_wall_height("storey").unwrap();
    ed.set_wall_height(&[w], "=storey / 2").unwrap();
    ed.set_opening_sill(&[window], "storey / 3").unwrap();
    ed.set_variable(storey, "3000").unwrap();
    let said = |ed: &Editor| {
        let sill = ed.doc.opening(window).unwrap().sill.clone();
        let own = ed.doc.wall(w).unwrap().height.clone();
        [ed.doc.wall_height().cloned(), own, sill]
    };
    let want = [
        linked(3000.0, "storey"),
        linked(1500.0, "storey / 2"),
        linked(1000.0, "storey / 3"),
    ];
    assert_eq!(said(&ed), want);
    // It is in use while they say it, and goes by its new name in them.
    assert_eq!(ed.doc.users_of_variable(storey).len(), 3);
    assert!(ed.remove_variable(storey).is_err());
    ed.rename_variable(storey, "H").unwrap();
    let want = [
        linked(3000.0, "H"),
        linked(1500.0, "H / 2"),
        linked(1000.0, "H / 3"),
    ];
    assert_eq!(said(&ed), want);
    ed.undo();
    ed.undo();
    assert_eq!(said(&ed)[0], linked(2700.0, "storey"));
    // One it can't be is let go by: they stay as they were.
    ed.set_variable(storey, "0").unwrap();
    assert_eq!(said(&ed)[0], linked(2700.0, "storey"));
}

#[test]
fn a_split_wall_keeps_its_height() {
    let (mut ed, w, ..) = plan();
    ed.set_wall_height(&[w], "1100").unwrap();
    // A second segment, for it to be split after the first.
    let mut tool = ToolKind::Wall.create();
    for at in [(0.0, 3000.0), (2000.0, 3000.0), (2000.0, 5000.0)] {
        let p = Pointer::new(DVec2::new(at.0, at.1), 5.0);
        tool.handle(Input::Hover(p), &mut ed);
        tool.handle(Input::Click(p, Modifiers::default()), &mut ed);
    }
    tool.handle(Input::Finish, &mut ed);
    let run = ed.doc.walls().last().unwrap().0;
    assert_eq!(
        ed.doc.wall(run).unwrap().height,
        None,
        "a new wall has none"
    );
    ed.set_wall_height(&[run], "2000").unwrap();
    assert!(ed.split_wall(run, 0));
    let own: Vec<_> = ed.doc.walls().map(|(_, w)| w.height.clone()).collect();
    let want = [1100.0, 2000.0, 2000.0].map(|h| Some(h.into()));
    assert_eq!(own, want);
}
