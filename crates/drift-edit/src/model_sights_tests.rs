//! What a model's file asks for besides views at marks: each camera sent from Blender as a view
//! beside the drawing, and what was built in Blender drawn over the plan, where the model has it.

use drift_core::{DVec2, DVec3, Document};
use drift_io::model::{Extras, Model, ModelFile, Turn};
use drift_io::test_plan;

use crate::editor::Editor;
use crate::model_sights::sights;

const NAME: &str = "Plan.drift-model.obj";

/// A camera south of the plan that looks north, and the same gone round to the east.
const SOUTH: &str = r#"# camera: {"at": [2.5, -9, 1.5], "far": 100, "height": 6, "name": "South", "near": 0.1, "right": [1, 0, 0], "toward": [0, -1, 0], "up": [0, 0, 1], "width": 12}"#;
const EAST: &str = r#"# camera: {"at": [9, 2, 1.5], "far": 100, "height": 6, "name": "South", "near": 0.1, "right": [0, 1, 0], "toward": [1, 0, 0], "up": [0, 0, 1], "width": 12}"#;

/// The plan's model as the add-on sends it (with a roof built in Blender), and a line more
/// after its first ones.
fn plan_with(line: &str) -> Vec<u8> {
    let text = String::from_utf8(test_plan::MODEL.to_vec()).unwrap();
    let (head, rest) = text.split_once("# up: Z\n").unwrap();
    format!("{head}# up: Z\n{line}\n{rest}").into_bytes()
}

/// The same with the roof a meter further east.
fn roof_moved(bytes: &[u8]) -> Vec<u8> {
    let text = String::from_utf8(bytes.to_vec()).unwrap();
    let mut roof = false;
    let moved = text.lines().map(|line| {
        if let Some(name) = line.strip_prefix("o ") {
            roof = name == "Roof";
        }
        match line.strip_prefix("v ").filter(|_| roof) {
            Some(v) => {
                let (x, rest) = v.split_once(' ').unwrap();
                format!("v {} {rest}\n", x.parse::<f64>().unwrap() + 1.0)
            }
            None => format!("{line}\n"),
        }
    });
    moved.collect::<String>().into_bytes()
}

fn read(bytes: &[u8]) -> (Model, ModelFile, Extras) {
    let model = Model::read_beside(NAME, bytes).unwrap();
    (model, ModelFile::new(NAME, bytes), Extras::said(bytes))
}

#[track_caller]
fn near(a: DVec2, b: (f64, f64)) {
    assert!(a.distance(DVec2::new(b.0, b.1)) < 1.0, "{a:?} isn't {b:?}");
}

#[test]
fn what_was_built_in_blender_is_drawn_over_the_plan_where_it_is() {
    let (model, file, extras) = read(test_plan::MODEL);
    assert!(extras.plan && extras.cameras.is_empty());
    assert!(extras.own.contains(&"Walls".to_owned()) && !extras.own.contains(&"Roof".to_owned()));
    let all = sights(&model, &extras);
    assert!(all.len() == 1 && all[0].in_place);
    let mut ed = Editor::new(Document::new());
    assert!(ed.sights_behind(&model, &file, &extras));
    let done = ed.update_sights(&model, &file, &extras);
    assert_eq!((done.new, done.again, &done.notes[..]), (1, 0, &[][..]));
    assert!(!ed.sights_behind(&model, &file, &extras));
    assert!(ed.update_sights(&model, &file, &extras).is_nothing());
    // One record, of nothing the plan has lines for, with no view round it: it is in the plan.
    let (_, m) = ed.doc.models().next().unwrap();
    assert!(m.in_place && m.camera.is_empty() && m.views.len() == 1);
    assert_eq!((m.views[0].side.as_str(), m.views[0].view), ("top", None));
    assert_eq!(m.left_out, extras.own.iter().cloned().collect());
    assert_eq!(ed.doc.views().count(), 0);
    // The roof's outline, where the model has the roof: 6 m by 4.8 m, half a meter past the walls.
    let b = ed.bounds();
    near(b.min, (-500.0, -400.0));
    near(b.max, (5500.0, 4400.0));
    // It is the drawing's as anything is: saved, and one step to take back.
    let (saved, _) = drift_io::load(&drift_io::save(&ed.doc, &Default::default())).unwrap();
    assert!(saved.models().next().is_some_and(|(_, m)| m.in_place));
    // Moved in Blender, it moves here, though the whole model would fit better where it was.
    let further = roof_moved(test_plan::MODEL);
    let (model, file, extras) = read(&further);
    assert!(ed.sights_behind(&model, &file, &extras));
    let done = ed.update_sights(&model, &file, &extras);
    assert_eq!((done.new, done.again, &done.notes[..]), (0, 1, &[][..]));
    let b = ed.bounds();
    near(b.min, (500.0, -400.0));
    near(b.max, (6500.0, 4400.0));
    assert!(ed.undo());
    near(ed.bounds().min, (-500.0, -400.0));
    assert!(ed.undo());
    assert!(ed.doc.models().next().is_none() && ed.bounds().is_empty());
}

#[test]
fn a_plan_with_nothing_built_on_it_and_a_scene_draw_nothing_over_the_plan() {
    let text = String::from_utf8(test_plan::MODEL.to_vec()).unwrap();
    // Only Drift's own: the roof is named with the rest.
    let own = text.replace("\"Store\"", "\"Roof\", \"Store\"");
    let (model, _, extras) = read(own.as_bytes());
    assert!(extras.own.contains(&"Roof".to_owned()) && sights(&model, &extras).is_empty());
    // A scene is in no drawing's coordinates.
    let scene = text.replace("# source: Plan.drift", "# source: House.blend");
    let (model, file, extras) = read(scene.as_bytes());
    assert!(!extras.plan && sights(&model, &extras).is_empty());
    let mut ed = Editor::new(Document::new());
    assert!(!ed.sights_behind(&model, &file, &extras));
    assert!(ed.update_sights(&model, &file, &extras).is_nothing());
    // Nor is a file that isn't the add-on's, whatever its comments say.
    let other = format!("{SOUTH}\n# own: []\no Box\nv 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n");
    assert!(Extras::said(other.as_bytes()).is_empty());
}

#[test]
fn a_camera_of_the_file_is_a_view_beside_the_drawing_and_follows_the_camera() {
    let bytes = plan_with(SOUTH);
    let (model, file, extras) = read(&bytes);
    assert_eq!(extras.cameras.len(), 1);
    assert_eq!(extras.cameras[0].turn(), Turn::NONE);
    let mut ed = Editor::new(Document::new());
    let done = ed.update_sights(&model, &file, &extras);
    assert_eq!((done.new, done.again, &done.notes[..]), (2, 0, &[][..]));
    let south = |ed: &Editor| {
        let mut of = ed.doc.models().filter(|(_, m)| m.camera == "South");
        let (_, m) = of.next().unwrap();
        assert!(of.next().is_none());
        m.clone()
    };
    let m = south(&ed);
    assert!(!m.in_place && m.views.len() == 1 && m.left_out.is_empty());
    assert_eq!(
        (m.views[0].side.as_str(), m.turn),
        ("front", Turn::NONE.axes())
    );
    // A view round it, called as the camera is, clear of what is over the plan.
    let view = ed.doc.view(m.views[0].view.unwrap()).unwrap();
    assert_eq!(view.name, "South");
    assert!(m.views[0].at.x > 6500.0, "{:?}", m.views[0].at);
    // All of the model from the south: wider than the roof, and as high as its ridge.
    let size = m.views[0].bounds.size();
    assert!(size.x > 6000.0 && (size.y - 4175.0).abs() < 1.0, "{size:?}");
    assert!(!ed.sights_behind(&model, &file, &extras));
    // The camera goes round to the east: the same view is of that side now.
    let (model, file, extras) = read(&plan_with(EAST));
    assert!(ed.sights_behind(&model, &file, &extras));
    let done = ed.update_sights(&model, &file, &extras);
    assert_eq!((done.new, done.again, &done.notes[..]), (0, 2, &[][..]));
    let m = south(&ed);
    assert_eq!(m.turn, [DVec3::Y, DVec3::NEG_X, DVec3::Z]);
    let from_east = m.views[0].bounds.size();
    assert!((from_east.x - size.x).abs() > 100.0 && (from_east.y - 4175.0).abs() < 1.0);
    assert_eq!(ed.doc.views().count(), 1);
    // A camera the file has no more leaves its view as it was; two of one name are one, and a
    // line that can't be read is none.
    let (model, file, extras) = read(test_plan::MODEL);
    let done = ed.update_sights(&model, &file, &extras);
    assert_eq!((done.new, done.again), (0, 1));
    assert_eq!(south(&ed).turn, [DVec3::Y, DVec3::NEG_X, DVec3::Z]);
    let twice = Extras::said(&plan_with(&format!("{SOUTH}\n{EAST}")));
    assert_eq!(twice.cameras.len(), 1);
    for bad in [
        SOUTH.replace("\"width\": 12", "\"width\": 0"),
        SOUTH.replace("[1, 0, 0]", "[2, 0, 0]"),
        SOUTH.replace("[0, -1, 0]", "[0, 1, 0]"),
        SOUTH.replace("\"South\"", "\"\""),
        SOUTH.replace("\"far\": 100, ", ""),
        "# camera: not json".to_owned(),
    ] {
        assert!(Extras::said(&plan_with(&bad)).cameras.is_empty(), "{bad}");
    }
}
