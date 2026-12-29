//! The kitchen the elevations drawn from a plan are tried on (`drift_edit::room_views`): made by
//! script from the library, and shown before and after the plan changes.
//! `cargo test -p drift-app room_views_demo -- --ignored` writes pictures and the drawings to
//! `target/tmp/rooms`.

use drift_core::DVec2;
use drift_edit::room_views::Missing;
use serde_json::json;

use super::Session;

/// (Read as the test runs, to be changed without building Drift again.)
const KITCHEN: &str = "src/agent/script/plans/kitchen.txt";
const INCH: f64 = 25.4;

/// The kitchen's plan, with the heights it takes said.
fn kitchen() -> Session {
    let mut s = Session::new();
    let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(KITCHEN);
    let script = std::fs::read_to_string(script).unwrap();
    let out = s.call("run_script", &json!({ "script": script }));
    assert!(!out.is_error, "{}", out.json);
    println!("{}", out.json["warnings"]);
    let at = DVec2::new(84.0, 92.0) * INCH;
    let named = s.editor.add_room_at(at, false).unwrap();
    let mut room = s.editor.doc.room(named).unwrap().clone();
    room.name = "Kitchen".into();
    s.editor.change_room(named, room, "Name");
    let missing = s.editor.room_heights_missing(at).unwrap();
    println!("missing: {missing:?}");
    let usual = |m: &Missing| match m {
        Missing::Walls => 96.0 * INCH,
        Missing::Sill(_) => 42.0 * INCH,
        Missing::Opening(_) => 80.0 * INCH,
    };
    let said: Vec<_> = missing.iter().map(|m| (*m, usual(m))).collect();
    assert!(s.editor.say_room_heights(&said));
    s
}

fn picture(s: &mut Session, name: &str) {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp/rooms");
    std::fs::create_dir_all(&dir).unwrap();
    let out = s.call(
        "render",
        &json!({"width": 3000, "dimensions": false, "dof_colors": false, "relations": false,
                "points": false, "labels": "none"}),
    );
    std::fs::write(dir.join(name).with_extension("png"), out.image.unwrap()).unwrap();
    let text = drift_io::save(&s.editor.doc, &Default::default());
    std::fs::write(dir.join(name).with_extension("drift"), text).unwrap();
}

#[test]
#[ignore = "writes pictures to look at"]
fn room_views_demo() {
    let mut s = kitchen();
    let at = DVec2::new(84.0, 92.0) * INCH;
    picture(&mut s, "0-plan");
    let start = std::time::Instant::now();
    let made = s.editor.make_room_views(at, None);
    println!("{made:?} in {:?}", start.elapsed());
    picture(&mut s, "1-made");
}
