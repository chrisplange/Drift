//! The record a drawing keeps of where its views of a 3D model came from (`models`, 54.25):
//! what it holds, what became of it in an older build, and what a bad file may say in it.

use drift_core::{DVec2, Document, EntityId, ModelId, Variant};
use drift_io::model::{Model, ModelFile, Options, Side, add_to_document};
use drift_io::{LoadError, load, save};
use serde_json::{Value, json};

const BRACKET: &[u8] = include_bytes!("../src/testdata/bracket.stl");

/// The bracket's ten views, with their record if `remembered`.
fn drawn(remembered: bool) -> (Document, Option<ModelId>) {
    let model = Model::read("bracket.stl", BRACKET).unwrap();
    let mut o = Options::new("bracket.stl");
    o.sides = Side::ALL.into();
    let set = model.views(&o).unwrap();
    let mut doc = Document::new();
    doc.begin();
    let at = DVec2::new(10.0, 20.0);
    let added = add_to_document(&mut doc, &set, at, 2.0);
    let id = remembered.then(|| {
        let file = ModelFile::new("/home/someone/jobs/bracket.stl", BRACKET);
        model.remember(&mut doc, &file, &o, &set, (&added, at))
    });
    doc.commit("Import");
    (doc, id.flatten())
}

fn text(doc: &Document) -> String {
    save(doc, &Default::default())
}

#[test]
fn a_record_comes_back_as_it_was_and_names_no_folder() {
    let (doc, id) = drawn(true);
    let saved = text(&doc);
    let (again, _) = load(&saved).unwrap();
    assert_eq!(again, doc);
    assert_eq!(text(&again), saved);
    assert!(saved.contains(r#""file":"bracket.stl""#));
    assert!(
        !saved.contains("someone"),
        "a folder is nobody else's business"
    );
    let source = doc.model(id.unwrap()).unwrap();
    assert_eq!(source.hash, drift_core::BlockLink::sum_of(BRACKET));
    let hatches =
        |v: &drift_core::ModelView| !v.side.starts_with("section") || !v.hatches.is_empty();
    assert!(source.views.len() == 10 && source.views.iter().all(hatches));
    // Said briefly: what it adds is a part of what the curves themselves are.
    let without = text(&drawn(false).0).len();
    let more = saved.len() - without;
    assert!(more * 2 < without, "{more} more than {without}");
}

#[test]
fn a_drawing_without_a_model_says_nothing_of_one() {
    let (doc, _) = drawn(false);
    let plain = text(&doc);
    assert!(!plain.contains("\"models\""));
    // Nor does one whose views are all deleted, or whose import was undone.
    let (mut doc, _) = drawn(true);
    let curves: Vec<EntityId> = doc.iter().map(|(id, _)| id).collect();
    doc.begin();
    doc.delete(curves);
    doc.commit("Delete");
    assert!(!text(&doc).contains("\"models\""));
}

#[test]
fn undo_and_an_option_keep_a_record_of_their_own() {
    let (mut doc, id) = drawn(true);
    let id = id.unwrap();
    let with = Variant::sketch("With", &doc);
    let source = doc.model(id).unwrap().clone();
    let mut history = drift_core::document::History::default();
    doc.begin();
    let mut other = source.clone();
    other.file = "other.stl".into();
    doc.set_model(id, other).unwrap();
    history.push(doc.commit("Rename"));
    assert_eq!(doc.model(id).unwrap().file, "other.stl");
    assert!(history.undo(&mut doc));
    assert_eq!(doc.model(id), Some(&source));
    assert!(history.redo(&mut doc));
    let sketch = with.sketch.as_ref().unwrap().clone();
    doc.begin();
    doc.restore_sketch(&sketch);
    history.push(doc.commit("Option"));
    assert_eq!(doc.model(id), Some(&source));
    doc.begin();
    doc.remove_model(id);
    history.push(doc.commit("Forget"));
    assert!(doc.model(id).is_none() && !doc.holds_id(&id.to_string()));
    assert!(history.undo(&mut doc));
    assert!(doc.holds_id(&id.to_string()));
}

#[test]
fn a_curve_deleted_since_is_nobodys_even_once_its_id_is_given_again() {
    let (mut doc, id) = drawn(true);
    let id = id.unwrap();
    // The last curve there is: once the file is opened, its id is the next to be given.
    let last = doc.iter().map(|(id, _)| id).max().unwrap();
    doc.begin();
    doc.delete([last]);
    doc.commit("Delete");
    let (mut again, _) = load(&text(&doc)).unwrap();
    let none = |doc: &Document| {
        let m = doc.model(id).unwrap();
        m.curves().filter(|c| c.id.is_none()).count()
    };
    assert_eq!(none(&again), 1);
    again.begin();
    let points = [DVec2::ZERO, DVec2::X].map(|p| again.add_point(p));
    let mut line = again.add_line(points[0], points[1]).unwrap();
    while line < last {
        let p = again.add_point(DVec2::new(3.0, f64::from(line.0)));
        line = again.add_line(points[0], p).unwrap();
    }
    again.commit("Draw");
    let (third, _) = load(&text(&again)).unwrap();
    assert_eq!(none(&third), 1);
    assert!(
        third
            .model(id)
            .unwrap()
            .curves()
            .all(|c| c.id != Some(line))
    );
}

/// The file with its record changed.
fn with(change: impl FnOnce(&mut Value)) -> Result<(Document, drift_io::Metadata), LoadError> {
    let (doc, _) = drawn(true);
    let mut file: Value = serde_json::from_str(&text(&doc)).unwrap();
    change(&mut file);
    load(&file.to_string())
}

/// What an older build left behind (it deletes curves and keeps the table) is mended.
#[test]
fn a_record_of_what_is_gone_is_mended() {
    let ids = |file: &Value| -> Vec<Value> {
        let curves = file["models"][0]["views"][0]["curves"].as_array().unwrap();
        curves.iter().map(|c| c[0].clone()).collect()
    };
    let mut counts = (0, Value::Null);
    let (doc, _) = with(|file| {
        let all = ids(file);
        counts = (all.len(), all[1].clone());
        let point = file["entities"][0]["id"].clone();
        let views = &mut file["models"][0]["views"];
        // One that isn't there, one that is a point, and one that is another's.
        views[0]["curves"][0][0] = json!("e999999");
        views[0]["curves"][2][0] = point;
        views[1]["curves"][0][0] = all[1].clone();
        views[0]["view"] = json!("w9999");
        views[7]["hatches"][0][0] = json!("f9999");
        views[7]["hatches"][0][1] = json!([0, 1, 60000]);
        // And things that say nothing: a side of a line there is none of, a part there isn't.
        views[0]["curves"][3][3] = json!(9);
        views[0]["curves"][3][4] = json!([4]);
        file["models"][0]["hash"] = json!("not a sum");
    })
    .unwrap();
    let (_, m) = doc.models().next().unwrap();
    let front = &m.views[0];
    assert_eq!(front.curves.len(), counts.0);
    let gone = |k: usize| front.curves[k].id.is_none();
    assert!(gone(0) && !gone(1) && gone(2));
    assert_eq!(json!(front.curves[1].id.unwrap().to_string()), counts.1);
    assert_eq!((m.views[1].curves[0].id, front.view), (None, None));
    assert_eq!(m.views[7].hatches[0].fill, None);
    assert_eq!(m.views[7].hatches[0].boundary, [0, 1]);
    assert_eq!(front.curves[3].origin, Default::default());
    assert_eq!(m.hash, 0);
    // Mended, it saves and opens as it is.
    assert_eq!(load(&text(&doc)).unwrap().0, doc);
}

#[test]
fn a_record_no_build_would_write_is_refused() {
    let refused: [(&str, Value); 14] = [
        ("/id", json!("e1")),
        ("/unit", json!(0.0)),
        ("/unit", json!(-1.0)),
        (
            "/turn",
            json!([[1.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]]),
        ),
        (
            "/turn",
            json!([[2.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]),
        ),
        ("/turn", json!([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]])),
        ("/size", json!([-1.0, 1.0, 1.0])),
        ("/views/0/side", json!("inside")),
        ("/views/0/scale", json!(0.0)),
        ("/views/0/curves/0/0", json!("c1")),
        ("/views/0/curves/0/1", json!("x")),
        ("/views/0/curves/0/2", json!([1.0, 2.0])),
        ("/views/0/curves/0/2", json!([1.0, 2.0, -3.0])),
        ("/views/7/hatches/0/1/0", json!(-1)),
    ];
    for (at, value) in refused {
        let said = format!("{at} {value}");
        let read = with(|file| {
            let place = format!("/models/0{at}");
            *file
                .pointer_mut(&place)
                .unwrap_or_else(|| panic!("no {place}")) = value;
        });
        assert!(read.is_err(), "{said}");
    }
    let twice = with(|file| {
        let m = file["models"][0].clone();
        file["models"].as_array_mut().unwrap().push(m);
    });
    assert!(matches!(twice, Err(LoadError::DuplicateId(_))));
    // Numbers past any drawing open, and a redraw of them is refused or done, not a crash.
    let far = with(|file| {
        file["models"][0]["middle"] = json!([1e300, -1e300, 0.0]);
        file["models"][0]["views"][0]["curves"][0][2] = json!([1e300, 0.0, -1e300, 5.0]);
    });
    let (doc, _) = far.unwrap();
    let (_, m) = doc.models().next().unwrap();
    let model = Model::read("bracket.stl", BRACKET).unwrap();
    let file = ModelFile::new("bracket.stl", BRACKET);
    if let Ok(new) = model.redraw(m, &file, 1.0) {
        assert_eq!(new.views.len(), 10);
    }
}
