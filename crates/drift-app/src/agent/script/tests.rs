use serde_json::{Value, json};

use super::parse::{Along, ArrayKind, DimKind, Part, Place, Pos, Side, Spacing, Stmt, WallSide};
use super::*;
use drift_core::{Hand, Justify, OpeningAt, SegEnd, Symbol, WallId};

fn stmt(line: &str) -> Stmt {
    match parse::parse(line) {
        Ok(mut v) => v.remove(0).stmt,
        Err(e) => panic!("{line}: {}", e.text()),
    }
}

fn parse_err(script: &str) -> errors::ScriptError {
    match parse::parse(script) {
        Ok(v) => panic!("{script} should not parse: {v:?}"),
        Err(e) => e,
    }
}

/// The text of each value in a statement written as `let x = <value>`.
fn value(v: &str) -> String {
    match stmt(&format!("let x = {v}")) {
        Stmt::Let { value, .. } => value.text,
        other => panic!("{other:?}"),
    }
}

fn run(s: &mut Session, script: &str) -> Value {
    let out = s.call("run_script", &json!({ "script": script }));
    assert!(
        !out.is_error,
        "the script failed:\n{}",
        out.json["error"].as_str().unwrap_or(&out.json.to_string())
    );
    out.json
}

fn run_err(s: &mut Session, script: &str) -> Value {
    let out = s.call("run_script", &json!({ "script": script }));
    assert!(out.is_error, "the script should have failed: {}", out.json);
    out.json
}

fn ok(s: &mut Session, name: &str, args: Value) -> Value {
    let out = s.call(name, &args);
    assert!(!out.is_error, "{name} failed: {}", out.json);
    out.json
}

fn id(v: &Value, name: &str) -> String {
    v["names"][name]
        .as_str()
        .unwrap_or_else(|| panic!("no name {name} in {}", v["names"]))
        .to_owned()
}

/// Where point `p` is.
fn at(s: &Session, p: &str) -> drift_core::DVec2 {
    let id = drift_core::EntityId(p[1..].parse().unwrap());
    s.editor.doc.point(id).unwrap()
}

fn line_len(s: &Session, l: &str) -> f64 {
    let id = drift_core::EntityId(l[1..].parse().unwrap());
    match s.editor.doc.get(id).map(|e| e.kind) {
        Some(drift_core::EntityKind::Line { a, b }) => s
            .editor
            .doc
            .point(a)
            .unwrap()
            .distance(s.editor.doc.point(b).unwrap()),
        other => panic!("{l} is {other:?}"),
    }
}

/// The wall a name stands for.
fn wall(s: &Session, v: &Value, name: &str) -> WallId {
    let w = WallId(id(v, name)[1..].parse().unwrap());
    assert!(s.editor.doc.wall(w).is_some(), "{name}: {w}");
    w
}

/// The opening a name stands for.
fn opening(s: &Session, v: &Value, name: &str) -> drift_core::Opening {
    let o = drift_core::OpeningId(id(v, name)[1..].parse().unwrap());
    s.editor.doc.opening(o).unwrap().clone()
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6 * b.abs().max(1.0)
}

// Parsing.

#[test]
fn values_keep_their_text_with_units_and_feet_and_inches() {
    for v in [
        "3600",
        "3.6 m",
        "3.6m",
        "360 cm",
        "12'6\"",
        "12' 6\"",
        "12'-6\"",
        "6 1/2\"",
        "150\"",
        "1'-6 1/2\"",
        "30°",
        "W/2 + 100",
        "1.25 * W",
        "(W - 2*T) / 3",
        "sqrt(W^2 + D^2)",
        "-W",
        "12 ft",
        "6 in",
    ] {
        assert_eq!(value(v), v, "{v}");
    }
}

#[test]
fn inches_and_text_are_told_apart() {
    match stmt("label bed \"Bed 12\" height 250") {
        Stmt::Label { text, height, .. } => {
            assert_eq!(text, "Bed 12");
            assert_eq!(height.unwrap().text, "250");
        }
        other => panic!("{other:?}"),
    }
    match stmt("rect r 12'6\" x 10' at 0,0") {
        Stmt::Rect { w, h, .. } => {
            assert_eq!(w.text, "12'6\"");
            assert_eq!(h.text, "10'");
        }
        other => panic!("{other:?}"),
    }
    // `in` is inches only where it can't start `in <name>`.
    match stmt("door d1 36 in in w1") {
        Stmt::Opening { width, host, .. } => {
            assert_eq!(width.text, "36 in");
            assert_eq!(host.root, "w1");
        }
        other => panic!("{other:?}"),
    }
    match stmt("door d1 900 in bed.south") {
        Stmt::Opening {
            width, host, along, ..
        } => {
            assert_eq!(width.text, "900");
            assert_eq!(host.to_string(), "bed.south");
            assert_eq!(along, Along::Centred);
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn statements_parse() {
    match stmt("room bed W x 1.25*W at 0,0 walls 200 inside fixed") {
        Stmt::Room {
            name,
            w,
            h,
            place,
            walls,
            fixed,
        } => {
            assert_eq!(
                (name.as_str(), w.text.as_str(), h.text.as_str()),
                ("bed", "W", "1.25*W")
            );
            assert!(matches!(place, Place::At(Pos::At(..))));
            assert_eq!(
                walls.map(|(t, s)| (t.text, s)),
                Some(("200".into(), WallSide::Inside))
            );
            assert!(fixed);
        }
        other => panic!("{other:?}"),
    }
    match stmt("room bath 2400 x D right of bed walls 200") {
        Stmt::Room {
            place: Place::Beside(Side::Right, other),
            ..
        } => assert_eq!(other.root, "bed"),
        other => panic!("{other:?}"),
    }
    match stmt("window w1 1200 in bed.north offset 600 from bed.nw") {
        Stmt::Opening {
            along: Along::Offset(by, from),
            ..
        } => {
            assert_eq!(by.text, "600");
            assert_eq!(from.to_string(), "bed.nw");
        }
        other => panic!("{other:?}"),
    }
    match stmt("grid cols A..E every 6 m length 30 m at 0,0") {
        Stmt::Grid {
            name,
            labels,
            spacing,
            ..
        } => {
            assert_eq!(name, "grid");
            assert_eq!(labels, ["A", "B", "C", "D", "E"]);
            assert!(matches!(spacing, Spacing::Every(e) if e.text == "6 m"));
        }
        other => panic!("{other:?}"),
    }
    match stmt("grid s rows 1..3 spacing 6 m, 7.5 m length 20 m") {
        Stmt::Grid {
            name,
            labels,
            spacing: Spacing::List(l),
            ..
        } => {
            assert_eq!(name, "s");
            assert_eq!(labels, ["1", "2", "3"]);
            assert_eq!(l.len(), 2);
        }
        other => panic!("{other:?}"),
    }
    match stmt("array bay of col 5 x 6 m, 4 x 7.2 m") {
        Stmt::Array {
            kind:
                ArrayKind::Grid {
                    first,
                    second: Some(second),
                    up: false,
                },
            ..
        } => {
            assert_eq!((first.0.text.as_str(), first.1.text.as_str()), ("5", "6 m"));
            assert_eq!(
                (second.0.text.as_str(), second.1.text.as_str()),
                ("4", "7.2 m")
            );
        }
        other => panic!("{other:?}"),
    }
    match stmt("dim bed.sw to hall.se = 8 m horizontal") {
        Stmt::Dim {
            kind: DimKind::Auto,
            a,
            b: Some(b),
            at: None,
            dir: Some(_),
            value: Some(v),
            reference: false,
        } => {
            assert_eq!(
                (a.to_string(), b.to_string(), v.text),
                ("bed.sw".into(), "hall.se".into(), "8 m".into())
            );
        }
        other => panic!("{other:?}"),
    }
    assert!(matches!(
        stmt("dim r col = 225"),
        Stmt::Dim {
            kind: DimKind::Radius,
            ..
        }
    ));
    match stmt("dim angle p to q at o = 60°") {
        Stmt::Dim {
            kind: DimKind::Angle,
            a,
            b: Some(b),
            at: Some(at),
            value: Some(_),
            ..
        } => assert_eq!([a, b, at].map(|p| p.to_string()), ["p", "q", "o"]),
        other => panic!("{other:?}"),
    }
    assert!(matches!(
        stmt("dim angle w1 w2 = 30°"),
        Stmt::Dim {
            kind: DimKind::Angle,
            b: Some(_),
            ..
        }
    ));
    assert!(matches!(
        stmt("dim bed.north ref"),
        Stmt::Dim {
            reference: true,
            value: None,
            ..
        }
    ));
    match stmt("line l from p to cols[3].center") {
        Stmt::Line {
            from: Pos::Ref(p),
            to: Pos::Ref(q),
            ..
        } => {
            assert_eq!(p.root, "p");
            assert_eq!(q.parts, vec![Part::Index(3), Part::Field("center".into())]);
        }
        other => panic!("{other:?}"),
    }
    match stmt("polyline site (0,0) (30 m,0) (30 m, 22 m) closed") {
        Stmt::Polyline { points, closed, .. } => assert_eq!((points.len(), closed), (3, true)),
        other => panic!("{other:?}"),
    }
    match stmt("layer Walls color #333333 weight 0.5 line center") {
        Stmt::Layer { color, line, .. } => assert_eq!(
            (color.unwrap(), line.unwrap()),
            ("#333333".into(), "center".into())
        ),
        other => panic!("{other:?}"),
    }
    assert!(matches!(
        stmt("construction line axis from 0,0 to 0,10 m"),
        Stmt::Line {
            construction: true,
            ..
        }
    ));
    assert!(matches!(
        stmt("point p at W, 0"),
        Stmt::Point {
            at: Pos::At(..),
            ..
        }
    ));
    assert!(matches!(
        stmt("point p at (W/2, D)"),
        Stmt::Point {
            at: Pos::At(..),
            ..
        }
    ));
}

#[test]
fn comments_continuations_and_layer_suffixes() {
    let st = parse::parse(
        "# a flat\n\nlet W = 3.6 m   # width\nroom bed W x 4 m \\\n  at 0,0 walls 200 on Walls\nfill bed #eeeeee",
    )
    .unwrap();
    assert_eq!(st.len(), 3);
    assert_eq!(
        st[1].line, 4,
        "a continued statement has its first line's number"
    );
    assert_eq!(st[1].layer.as_deref(), Some("Walls"));
    assert!(matches!(&st[2].stmt, Stmt::Fill { color: Some(c), .. } if c == "#eeeeee"));
}

#[test]
fn parse_errors_say_where_and_how_to_write_it() {
    let e = parse_err("let W = 3.6 m\ndoor d1 in bed.south 900 centred");
    assert_eq!(e.line, 2);
    assert_eq!(e.column(), Some(9));
    let text = e.text();
    assert!(text.contains("expected the door's width"), "{text}");
    assert!(
        text.contains("2 | door d1 in bed.south 900 centred"),
        "{text}"
    );
    assert!(
        text.contains("        ^^"),
        "the marker is under `in`:\n{text}"
    );
    assert!(text.ends_with("Nothing was changed."), "{text}");

    let e = parse_err("rom bed 3 m x 4 m at 0,0");
    assert!(e.text().contains("unknown statement `rom`"), "{}", e.text());
    assert!(e.text().contains("did you mean `room`?"), "{}", e.text());

    let e = parse_err("room bed 3 m x 4 m walls 200");
    assert!(e.text().contains("a room needs a place"), "{}", e.text());

    let e = parse_err("dim bed.south");
    assert!(e.text().contains("`= <value>`, or `ref`"), "{}", e.text());

    let e = parse_err("text \"N at 0,0");
    assert!(e.text().contains("no closing"), "{}", e.text());

    let e = parse_err("rect r 3 m x 2 m at 0,0 fixd");
    assert!(e.text().contains("unexpected `fixd`"), "{}", e.text());

    let e = parse_err("let W = 3 +");
    assert!(e.text().contains("expected a value"), "{}", e.text());

    let e = parse_err("grid rows 1..3 spacing 6 m length 20 m");
    assert!(
        e.text().contains("3 axes need 2 spacings, not 1"),
        "{}",
        e.text()
    );
}

// Names, checked before anything runs.

#[test]
fn unknown_names_parts_and_variables_change_nothing() {
    let mut s = Session::new();
    let e = run_err(
        &mut s,
        "room bed 3 m x 4 m at 0,0 walls 200\nwindow w1 1200 in bed.sout offset 600 from bed.nw",
    );
    let text = e["error"].as_str().unwrap();
    assert_eq!(e["line"], 2, "{text}");
    assert!(
        text.contains("room bed has no part `sout` (did you mean `south`?)"),
        "{text}"
    );
    assert!(text.contains("Its parts: south, east"), "{text}");
    assert!(s.editor.doc.is_empty(), "nothing ran");

    let e = run_err(&mut s, "room bed W x 4 m at 0,0");
    assert!(
        e["error"]
            .as_str()
            .unwrap()
            .contains("unknown variable `W`"),
        "{e}"
    );

    let e = run_err(
        &mut s,
        "room bed 3 m x 4 m at 0,0\nroom bed 3 m x 4 m at 5 m,0",
    );
    assert!(
        e["error"]
            .as_str()
            .unwrap()
            .contains("`bed` is already the room on line 1"),
        "{e}"
    );

    let e = run_err(&mut s, "rect r 3 m x 4 m at 0,0\nhatch r.walls");
    assert!(
        e["error"]
            .as_str()
            .unwrap()
            .contains("rect r has no part `walls`"),
        "{e}"
    );

    let e = run_err(&mut s, "door d 900 in bedroom.south");
    assert!(
        e["error"]
            .as_str()
            .unwrap()
            .contains("`bedroom` isn't defined"),
        "{e}"
    );

    let e = run_err(&mut s, "use e999 as x");
    assert!(
        e["error"].as_str().unwrap().contains("e999 doesn't exist"),
        "{e}"
    );
    assert_eq!(s.editor.history.undo_depth(), 0);
}

// Running.

const FLAT: &str = "\
let W = 3.6 m
let D = 1.25 * W
let T = 200
room bed W x D at 0,0 walls T fixed
door d1 900 in bed.south centred
window w1 1200 in bed.north offset 600 from bed.nw
";

#[test]
fn a_room_with_walls_a_door_and_a_window_is_fully_defined() {
    let mut s = Session::new();
    let v = run(&mut s, FLAT);
    assert_eq!(v["sketch"]["fully_defined"], true, "{}", v["sketch"]);
    assert_eq!(v["sketch"]["undo_steps"], 1);
    assert!(
        close(v["rooms"][0]["area_m2"].as_f64().unwrap(), 3.6 * 4.5),
        "{}",
        v["rooms"]
    );
    // The door is 900 in a cut 70 wider, for its frame, and centred: equal pieces of wall
    // either side.
    let door = opening(&s, &v, "d1");
    assert_eq!((door.leaf, door.width), (900.0, 970.0));
    let wall = s.editor.doc.wall(door.wall).unwrap();
    assert_eq!((wall.thickness, wall.justify), (200.0, Justify::Left));
    assert_eq!(s.editor.doc.walls().count(), 1);
    assert_eq!(s.editor.doc.openings().count(), 2);
    let (l, r) = (id(&v, "bed.south[1]"), id(&v, "bed.south[2]"));
    assert!(
        close(line_len(&s, &l), (3600.0 - 970.0) / 2.0),
        "{}",
        line_len(&s, &l)
    );
    assert!(close(line_len(&s, &r), (3600.0 - 970.0) / 2.0));
    // The jambs run through the wall.
    let j = id(&v, "d1.start");
    assert!(close(line_len(&s, &j), 200.0));
    // The window starts 600 from the north-west corner (its jamb nearer that corner).
    let nw = at(&s, &id(&v, "bed.nw"));
    let near = ["w1.start", "w1.end"]
        .iter()
        .flat_map(|j| {
            let j = id(&v, j);
            match s
                .editor
                .doc
                .get(drift_core::EntityId(j[1..].parse().unwrap()))
                .map(|e| e.kind)
            {
                Some(drift_core::EntityKind::Line { a, b }) => [a, b],
                other => panic!("{other:?}"),
            }
        })
        .map(|p| s.editor.doc.point(p).unwrap().distance(nw))
        .fold(f64::MAX, f64::min);
    assert!(close(near, 600.0), "{near}");

    // A second script changes the width; the door stays centred.
    run(&mut s, "let W = 4 m");
    assert!(
        close(line_len(&s, &l), (4000.0 - 970.0) / 2.0),
        "{}",
        line_len(&s, &l)
    );
    assert!(close(line_len(&s, &r), (4000.0 - 970.0) / 2.0));
    let a = ok(&mut s, "analyze", json!({}));
    assert_eq!(a["fully_defined"], true, "{a}");
}

#[test]
fn a_script_is_one_undo_step() {
    let mut s = Session::new();
    run(&mut s, FLAT);
    assert!(!s.editor.doc.is_empty());
    let u = ok(&mut s, "undo", json!({}));
    assert_eq!(u["undone"], json!(["Assistant: script"]));
    assert!(s.editor.doc.is_empty(), "one undo removes the whole script");
}

#[test]
fn a_failure_part_way_changes_nothing_and_names_the_lines() {
    let mut s = Session::new();
    run(&mut s, "rect keep 1 m x 1 m at -5 m,0 fixed");
    let before = s.editor.doc.clone();
    let e = run_err(
        &mut s,
        "let W = 3.6 m\nroom bed W x 4 m at 0,0 walls 200 fixed\ndim bed.south = 4 m",
    );
    let text = e["error"].as_str().unwrap();
    assert_eq!(e["line"], 3, "{text}");
    assert_eq!(e["related_lines"], json!([2]), "{text}");
    assert!(
        text.contains("2 | room bed W x 4 m at 0,0 walls 200 fixed"),
        "{text}"
    );
    assert!(
        text.contains("meant: make the length of bed.south 4 m"),
        "{text}"
    );
    assert!(text.contains("add `ref`"), "{text}");
    assert!(text.ends_with("Nothing was changed."), "{text}");
    assert_eq!(s.editor.doc, before, "the drawing is as it was");
    assert_eq!(s.editor.history.undo_depth(), 1);
}

#[test]
fn check_keeps_nothing_and_explain_replays_as_a_batch() {
    let mut s = Session::new();
    let out = s.call("run_script", &json!({ "script": FLAT, "check": true }));
    assert!(!out.is_error, "{}", out.json);
    assert_eq!(
        out.json["sketch"]["fully_defined"], true,
        "check reports the result"
    );
    assert!(s.editor.doc.is_empty(), "and keeps nothing");
    assert_eq!(s.editor.history.undo_depth(), 0);

    let mut s = Session::new();
    let out = s.call("run_script", &json!({ "script": FLAT, "explain": true }));
    let calls = out.json["calls"].clone();
    assert!(calls.as_array().unwrap().len() > 6, "{calls}");
    let mut replay = Session::new();
    let b = replay.call("batch", &json!({ "calls": calls }));
    assert!(!b.is_error, "{}", b.json);
    assert_eq!(
        replay.editor.doc, s.editor.doc,
        "the same drawing, call for call"
    );
}

#[test]
fn rooms_side_by_side_share_a_wall() {
    let mut s = Session::new();
    let v = run(
        &mut s,
        "room bed 3600 x 4500 at 0,0 walls 200 fixed\nroom bath 2400 x 3000 right of bed walls 200\nlabel bath \"Bath\"\nhatch bed.walls ANSI31\nhatch bath.walls ANSI31",
    );
    assert_eq!(v["sketch"]["fully_defined"], true, "{}", v["sketch"]);
    // bath's inside west face is bed's outside east face: one wall between them, which
    // bath's end on.
    assert_eq!(id(&v, "bath.west[1]"), id(&v, "bed.outer.east[1]"));
    assert_eq!(s.editor.doc.walls().count(), 2);
    let bath = wall(&s, &v, "bath.walls");
    assert_eq!(s.editor.wall_curves(bath).len(), 3);
    let ends = &s.editor.doc.wall(bath).unwrap().ends;
    assert!(ends[0].tee.is_none(), "at bed's corner they share a point");
    assert_eq!(ends[1].tee, Some((wall(&s, &v, "bed.walls"), 1)));
    let style = |s: &Session, w| s.editor.doc.wall(w).unwrap().poche.clone().unwrap().kind;
    assert!(matches!(style(&s, bath), drift_core::FillKind::Hatch(h) if h.pattern == "ANSI31"));
    let sw = at(&s, &id(&v, "bath.sw"));
    assert!(close(sw.x, 3800.0) && close(sw.y, 0.0), "{sw}");
    let rooms = &v["rooms"];
    assert!(
        close(rooms[1]["area_m2"].as_f64().unwrap(), 2.4 * 3.0),
        "{rooms}"
    );
}

#[test]
fn walls_grids_and_arrays() {
    let mut s = Session::new();
    let v = run(
        &mut s,
        "\
let S = 6 m
grid cols A..C every S length 14 m at 0,-1 m fixed
grid rows 1..3 every 6 m length 14 m at -1 m,0 fixed
circle col r 200 at 0,0 fixed
array cols of col 3 x S, 3 x 6 m
wall w1 from 0,0 to 12 m,0 thick 300 centre fixed length 12 m
door d1 1000 in w1.left offset 1 m from grid.B
",
    );
    assert_eq!(v["sketch"]["fully_defined"], true, "{}", v["sketch"]);
    // The last column copy sits on C/3.
    let c9 = &v["names"]["cols[9]"];
    assert!(c9.is_string(), "{}", v["names"]);
    let center = match s
        .editor
        .doc
        .get(drift_core::EntityId(
            c9.as_str().unwrap()[1..].parse().unwrap(),
        ))
        .map(|e| e.kind)
    {
        Some(drift_core::EntityKind::Circle { center, .. }) => s.editor.doc.point(center).unwrap(),
        other => panic!("{other:?}"),
    };
    assert!(
        close(center.x, 12000.0) && close(center.y, 12000.0),
        "{center}"
    );
    // Grid lines are centre lines: they print but don't cut areas.
    let a = id(&v, "grid.A");
    let e = s
        .editor
        .doc
        .get(drift_core::EntityId(a[1..].parse().unwrap()))
        .unwrap();
    assert_eq!(e.style, drift_core::LineKind::Center);
    // A spacing change moves the grid and the columns with it.
    run(&mut s, "let S = 7 m");
    let c9 = c9.as_str().unwrap();
    let center = match s
        .editor
        .doc
        .get(drift_core::EntityId(c9[1..].parse().unwrap()))
        .map(|e| e.kind)
    {
        Some(drift_core::EntityKind::Circle { center, .. }) => s.editor.doc.point(center).unwrap(),
        other => panic!("{other:?}"),
    };
    assert!(close(center.x, 14000.0), "the columns follow S: {center}");
    let a = ok(&mut s, "analyze", json!({}));
    assert_eq!(a["fully_defined"], true, "{a}");
}

#[test]
fn plain_geometry_relations_and_dimensions() {
    let mut s = Session::new();
    let v = run(
        &mut s,
        "\
point o at 0,0 fixed
line a from o to 3000,100
line b from 0,1000 to 2900,1200
horizontal a
parallel a b
dim a = 3 m
dim b = 3 m
dim a to b = 1200
vertical a.start b.start
",
    );
    assert_eq!(v["sketch"]["fully_defined"], true, "{}", v["sketch"]);
    let b0 = at(&s, &id(&v, "b.start"));
    assert!(close(b0.x, 0.0) && close(b0.y, 1200.0), "{b0}");
    assert!(close(line_len(&s, &id(&v, "b")), 3000.0));
}

/// A script and other calls make one undo step together, and a script that fails takes the
/// calls before it with it, saying where in the script it went wrong.
#[test]
fn a_script_is_one_of_a_batchs_calls() {
    let mut s = Session::new();
    let steps = s.editor.history.recorded();
    let out = s.call(
        "batch",
        &json!({ "calls": [
            { "tool": "set_variables", "args": { "set": [{ "name": "W", "value": "900 mm" }] } },
            { "tool": "run_script", "args": { "script": "rect r W x 400 at 0,0 fixed" } },
            { "tool": "add_text", "args": { "text": "SHELF", "at": [0, 500] } }
        ] }),
    );
    assert!(!out.is_error, "{}", out.json);
    assert_eq!(s.editor.history.recorded(), steps + 1, "one undo step");
    let made = &out.json["results"][1]["result"];
    assert!(
        made["names"]["r"].is_object() || !made["names"].is_null(),
        "{made}"
    );
    assert_eq!(s.editor.doc.texts().count(), 1);
    let curves = s.editor.doc.iter().count();
    let out = s.call(
        "batch",
        &json!({ "calls": [
            { "tool": "add_text", "args": { "text": "GONE", "at": [0, 700] } },
            { "tool": "run_script", "args": { "script": "point p at 0,0\nhorizontal nothing" } }
        ] }),
    );
    assert!(out.is_error, "{}", out.json);
    let e = out.json["error"].as_str().unwrap_or_default();
    assert!(
        e.contains("calls[1] (run_script)") && e.contains("\"line\":2"),
        "{e}"
    );
    assert_eq!(
        (s.editor.doc.texts().count(), s.editor.doc.iter().count()),
        (1, curves)
    );
    let out = s.call("undo", &json!({}));
    assert!(!out.is_error && s.editor.doc.is_empty(), "{}", out.json);
    // (Nor can a batch be one of its own calls.)
    let out = s.call(
        "batch",
        &json!({ "calls": [{ "tool": "batch", "args": { "calls": [] } }] }),
    );
    assert!(out.is_error, "{}", out.json);
}

/// A block a script in a batch saves to a file is written only once the whole batch has
/// succeeded.
#[test]
fn a_batched_scripts_files_wait_for_the_batch() {
    let dir = std::env::temp_dir().join(format!("drift-batch-files-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a folder");
    let mut s = Session::new().with_root(dir.clone());
    let path = dir.join("post.drift");
    let script = format!(
        "rect p 100 x 100 at 0,0\nblock post of p\nsave post to \"{}\"",
        path.display().to_string().replace('\\', "/")
    );
    let run = json!({ "tool": "run_script", "args": { "script": script } });
    let bad = json!({ "tool": "delete", "args": { "ids": ["e9999"] } });
    let out = s.call("batch", &json!({ "calls": [run, bad] }));
    assert!(out.is_error && !path.exists(), "{}", out.json);
    let out = s.call("batch", &json!({ "calls": [run] }));
    assert!(!out.is_error && path.exists(), "{}", out.json);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_tool_is_listed_and_preferred() {
    let t = crate::agent::tools();
    assert!(t.iter().any(|t| t.name == "run_script" && !t.read_only));
    assert!(crate::agent::INSTRUCTIONS.contains("run_script"));
}

#[test]
fn every_statement_runs() {
    let mut s = Session::new();
    run(&mut s, "rect old 1 m x 1 m at -5 m,0");
    let v = run(
        &mut s,
        r#"
let N = 4 number
let A = 30°
layer Walls color #333333 weight 0.5
layer Grid color #c03030 line center
on Walls
polyline site (0,0) (30 m,0) (30 m,20 m) (0,20 m) closed on Grid
construction line axis from 15 m,0 to 15 m,20 m
point p at 10 m,5 m
point q at 20 m,5 m
symmetric p q about axis
horizontal p q
line chord from p to q
point m at 15 m,6 m
midpoint m of chord
circle hole d 450 at 5 m,15 m
on m hole
arc bend centre 25 m,15 m from 26 m,15 m to 25 m,16 m
rect slab about 2 m x 1 m centred at 15 m,10 m
equal slab.south slab.north slab.width
collinear site[1] slab.south
dim angle site[1] chord ref
dim angle p to q at m ref
array posts of hole N by 1 m,0
array ring of hole 6 around 5 m,12 m angle 180
text "N" at 0,22 m height 250 align centre
fill slab #eeeeee opacity 0.5
hatch site.inside ANSI31 scale 2
label slab "Slab"
use e5 as old_bottom
dim old_bottom ref
"#,
    );
    assert!(v["names"]["posts[4]"].is_string(), "{}", v["names"]);
    assert!(
        v["skipped"].is_array(),
        "the implied equal or collinear is reported: {v}"
    );
    let layers = ok(&mut s, "drawing_info", json!({}));
    assert!(layers.to_string().contains("Walls"), "{layers}");
}

#[test]
fn feet_and_inches_dimensions_keep_their_text() {
    let mut s = Session::new();
    let v = run(&mut s, "rect r 12'6\" x 10' at 0,0 fixed");
    assert_eq!(v["sketch"]["fully_defined"], true);
    let b = id(&v, "r.south");
    assert!(close(line_len(&s, &b), 3810.0), "{}", line_len(&s, &b));
    assert!(close(line_len(&s, &id(&v, "r.west")), 3048.0));
}

/// The examples in docs/guide/ai/script.md run as written.
#[test]
fn the_documented_examples_run() {
    let mut s = Session::new();
    let v = run(
        &mut s,
        r#"
let W = 3.6 m
let D = 1.25 * W
room bed W x D at 0,0 walls 200 fixed
door d1 900 in bed.south centred
window w1 1200 in bed.north offset 600 from bed.nw
label bed "Bedroom"
hatch bed.walls ANSI31
"#,
    );
    assert_eq!(v["sketch"]["fully_defined"], true, "{}", v["sketch"]);
    run(&mut s, "let W = 4 m");

    let mut s = Session::new();
    run(
        &mut s,
        "\
grid cols A..E every 6 m length 30 m at 0,0 fixed
grid rows 1..4 spacing 6 m, 7.5 m, 6 m length 24 m at 0,0
circle col r 200 at 0,0 fixed
array cols of col 5 x 6 m, 4 x 6 m
array posts of col 4 by 1 m,0
array ring of col 8 around 0,0 angle 180
wall w1 from 0,0 to 8 m,0 thick 200
wall w2 from 0,0 to 0,6 m thick 200 left
opening o1 2 m in w1.left offset 1 m from grid.B
dim angle w1.left w2.left ref
point p at 1 m,3 m
dim p to grid.A = 1200
",
    );

    let mut s = Session::new();
    let v = run(
        &mut s,
        "\
line seat from 0,0 to 500,0
line back from 0,0 to 0,800
block chair of seat, back base seat.start   # Make block
place c1 chair at 2 m,0 angle 90            # a copy, turned 90°
place c2 chair at 4 m,0 mirror scale 0.5    # mirrored left to right, half size
explode c1                                  # c1 is curves again: c1[1], c1[2]
dim c1[1] ref                               # later lines can use them
",
    );
    let block = id(&v, "chair");
    for script in [
        "place c3 chair at 0,0".to_owned(),
        format!("place c3 {block} at 0,0"),
        format!("explode {} to group", id(&v, "chair.copy")),
    ] {
        run(&mut s, &script);
    }
}

/// The rest of docs/guide/ai/script.md's statements, each on geometry it fits (the page's
/// cheat sheets reuse names, so each runs in a drawing of its own).
#[test]
fn the_documented_statements_run() {
    for script in [
        "let T = 200\nroom bed 3.6 m x 3 m at 0,0 walls T centre fixed",
        "circle col r 200 at 0,0 fixed\narray studs of col 4 x 1 m up",
        "wall w3 from 8 m,0 to 8 m,6 m thick 200 length 6 m fixed",
        // (w2 drawn off square, so the angle has something to drive.)
        "wall w1 from 0,0 to 8 m,0 thick 200\nwall w2 from 0,0 to 600,6 m thick 200 left\n\
         dim angle w1.left w2.left = 90°",
        "line fixed_leaf from 0,0 to 1000,0
         line leaf from fixed_leaf.start to 700,700
         dim angle fixed_leaf.end to leaf.end at fixed_leaf.start = 60°",
        // (An arc drawn by its ends has no size of its own to clash with.)
        "arc col centre 0,0 from 200,0 to 0,200\ndim r col = 225",
        "arc col centre 0,0 from 200,0 to 0,200\ndim d col = 450",
    ] {
        run(&mut Session::new(), script);
    }
    let lines = "line a from 0,0 to 4 m,400\nline b from 0,1 m to 4 m,1.45 m\n\
                 line c from 0,2 m to 3 m,2.3 m\n";
    for relation in [
        "parallel a b",
        "perpendicular a b",
        "equal a b c",
        "collinear a b",
    ] {
        run(&mut Session::new(), &format!("{lines}{relation}"));
    }
    let shapes = "line a from 0,0 to 4 m,0\ncircle c r 500 at 2 m,520\n\
                  circle c1 r 500 at 6 m,0\ncircle c2 r 300 at 6.02 m,10\n\
                  line l from 0,3 m to 4 m,3.4 m\nline axis from 2 m,2 m to 2 m,6 m\n\
                  point p at 1 m,4 m\npoint q at 3.05 m,4.02 m\n";
    for relation in [
        "tangent a c",
        "concentric c1 c2",
        "horizontal l",
        "vertical axis",
        "horizontal p q          # two points level",
        "symmetric p q about axis",
        "fix p at 0,0",
    ] {
        run(&mut Session::new(), &format!("{shapes}{relation}"));
    }
    for (setup, relation) in [
        ("point p at 0,0\npoint q at 5,5\n", "coincident p q"),
        (
            "line l from 0,0 to 4 m,0\npoint p at 2 m,50\n",
            "midpoint p of l",
        ),
        ("circle c r 500 at 0,0\npoint p at 510,0\n", "on p c"),
    ] {
        run(&mut Session::new(), &format!("{setup}{relation}"));
    }
}

#[test]
fn plain_numbers_added_to_lengths_are_millimetres() {
    assert_eq!(
        lex::with_unit("W/2 + 100", "mm").as_deref(),
        Some("W/2 + 100 mm")
    );
    assert_eq!(
        lex::with_unit("2400 + T", "mm").as_deref(),
        Some("2400 mm + T")
    );
    assert_eq!(
        lex::with_unit("(W - 200) / 2", "mm").as_deref(),
        Some("(W - 200 mm) / 2")
    );
    assert_eq!(lex::with_unit("(W - 2*T) / 3", "mm"), None);
    assert_eq!(lex::with_unit("2 * W", "mm"), None);
    let mut s = Session::new();
    let v = run(
        &mut s,
        "let T = 200
let W = 3 m
let D = 2400 + T
rect r W/2 + 100 x D at 0,0 fixed",
    );
    assert!(close(line_len(&s, &id(&v, "r.south")), 1600.0));
    assert!(close(line_len(&s, &id(&v, "r.west")), 2600.0));
    // Still tied to the variables.
    run(&mut s, "let W = 4 m");
    assert!(close(line_len(&s, &id(&v, "r.south")), 2100.0));
}

#[test]
fn bare_numbers_are_in_the_drawings_units() {
    // Feet and inches: a plain number is inches, as when typed into Drift.
    let mut s = Session::new();
    ok(&mut s, "new_drawing", json!({ "units": "ft-in" }));
    let v = run(
        &mut s,
        "let T = 6\nroom bed 12' x 10' at 0,0 walls T fixed\ndoor d1 36 in bed.south centred\n\
         rect r 10 x 20 at 30', 0 fixed\nlet H = 4'\nline l from 50',0 to 60',0 length H/2 + 6",
    );
    assert_eq!(
        v["sketch"]["fully_defined"], false,
        "the line can still move"
    );
    assert!(v.get("warnings").is_none(), "{v}");
    assert_eq!(v["plain_numbers_in"], "in");
    let inch = 25.4;
    assert!(
        close(line_len(&s, &id(&v, "d1.start")), 6.0 * inch),
        "6\" walls"
    );
    assert!(
        close(line_len(&s, &id(&v, "bed.south[1]")), 53.0 * inch),
        "a 36\" door in a 38\" cut, centred"
    );
    assert!(close(line_len(&s, &id(&v, "r.south")), 10.0 * inch));
    assert!(
        close(line_len(&s, &id(&v, "l")), 30.0 * inch),
        "H/2 + 6 is 30\""
    );
    // Changing a variable keeps reading plain numbers in inches.
    run(&mut s, "let T = 8");
    assert!(close(line_len(&s, &id(&v, "d1.start")), 8.0 * inch));

    // Millimetres: a 36 mm door runs, with a warning.
    let mut s = Session::new();
    let v = run(
        &mut s,
        "room bed 3 m x 3 m at 0,0 walls 200 fixed\ndoor d1 36 in bed.south",
    );
    let w = v["warnings"][0]["warning"].as_str().unwrap_or_default();
    assert_eq!(v["warnings"][0]["line"], 2, "{v}");
    assert_eq!(v["plain_numbers_in"], "mm");
    assert!(w.contains("d1 is only 36"), "{w}");
    assert!(w.contains("write 36\""), "{w}");
}

#[test]
fn trim_parses_what_where_and_by_what() {
    match stmt("trim slab inside bay") {
        Stmt::Trim { what, inside, by } => {
            assert_eq!(
                (what.root.as_str(), inside, by.root.as_str()),
                ("slab", true, "bay")
            );
        }
        other => panic!("{other:?}"),
    }
    assert!(matches!(
        stmt("trim bay outside slab"),
        Stmt::Trim { inside: false, .. }
    ));
    assert!(parse_err("trim slab bay").text().contains("inside"));
}

/// The areas of the drawing's closed regions, largest first.
fn region_areas(s: &mut Session) -> Vec<f64> {
    let mut a: Vec<f64> = s.editor.regions().iter().map(|r| r.area).collect();
    a.sort_by(|x, y| y.total_cmp(x));
    a
}

#[test]
fn two_trims_make_a_union_a_notch_or_the_overlap() {
    // A 6 × 4 m slab and a bay of radius 1.2 m centred on its east side.
    let shapes = "rect slab about 6 m x 4 m at 0,0\ncircle bay r 1.2 m at 6 m,2 m\n";
    let half = std::f64::consts::PI * 1200.0 * 1200.0 / 2.0;
    let slab = 6000.0 * 4000.0;
    for (lines, area) in [
        ("trim slab inside bay\ntrim bay inside slab", slab + half),
        ("trim slab inside bay\ntrim bay outside slab", slab - half),
        ("trim slab outside bay\ntrim bay outside slab", half),
    ] {
        let mut s = Session::new();
        let depth = s.editor.history.undo_depth();
        let v = run(&mut s, &format!("{shapes}{lines}"));
        let found = region_areas(&mut s);
        assert_eq!(found.len(), 1, "{lines}: {found:?} {v}");
        assert!(
            (found[0] - area).abs() < 1.0,
            "{lines}: {found:?} vs {area}"
        );
        assert!(v.get("warnings").is_none(), "{v}");
        assert_eq!(s.editor.history.undo_depth(), depth + 1, "one step");
    }
}

#[test]
fn trim_needs_a_closed_shape_and_warns_when_nothing_goes() {
    let mut s = Session::new();
    let e = run_err(
        &mut s,
        "rect slab about 6 m x 4 m at 0,0\nline l from 0,0 to 8 m,6 m\ntrim slab inside l",
    );
    assert!(
        e["error"]
            .as_str()
            .unwrap_or_default()
            .contains("isn't closed"),
        "{e}"
    );
    let v = run(
        &mut s,
        "rect slab about 6 m x 4 m at 0,0\ncircle round r 10 m at 3 m,2 m\ntrim slab outside round",
    );
    let w = v["warnings"][0]["warning"].as_str().unwrap_or_default();
    assert!(w.contains("nothing outside round"), "{v}");
}

// Blocks (#456).

/// A seat and a back, as two named lines.
const CHAIR: &str = "line seat from 0,0 to 500,0\nline back from 0,0 to 0,800\n";

fn instance(s: &Session, id: &str) -> drift_core::Instance {
    let id = drift_core::InstanceId(id[1..].parse().unwrap());
    *s.editor.doc.instance(id).unwrap()
}

fn curve_count(s: &Session) -> usize {
    s.editor
        .doc
        .iter()
        .filter(|(_, e)| !e.kind.is_point())
        .count()
}

#[test]
fn block_place_and_explode_parse() {
    match stmt("block chair of seat, back base seat.start") {
        Stmt::Block { name, of, base } => {
            assert_eq!(name, "chair");
            assert_eq!(
                of.iter().map(ToString::to_string).collect::<Vec<_>>(),
                ["seat", "back"]
            );
            assert!(matches!(base, Some(Pos::Ref(p)) if p.to_string() == "seat.start"));
        }
        other => panic!("{other:?}"),
    }
    assert!(matches!(
        stmt("block chair of seat back"),
        Stmt::Block { of, base: None, .. } if of.len() == 2
    ));
    match stmt("place c1 chair at 2 m,0 angle 90 mirror scale 0.5") {
        Stmt::Place {
            name,
            what: parse::What::Block(block),
            spot: parse::Spot::At(at),
            angle,
            mirror,
            scale,
            values,
            ..
        } => {
            assert!(values.is_empty());
            assert_eq!((name.as_str(), block.root.as_str()), ("c1", "chair"));
            assert!(matches!(at, Pos::At(x, y) if x.text == "2 m" && y.text == "0"));
            assert_eq!(angle.unwrap().text, "90");
            assert!(mirror);
            assert_eq!(scale.unwrap().text, "0.5");
        }
        other => panic!("{other:?}"),
    }
    assert!(matches!(
        stmt("place c2 chair at p"),
        Stmt::Place {
            mirror: false,
            angle: None,
            scale: None,
            spot: parse::Spot::At(Pos::Ref(_)),
            ..
        }
    ));
    assert!(matches!(
        stmt("explode c1"),
        Stmt::Explode {
            to_group: false,
            ..
        }
    ));
    assert!(matches!(
        stmt("explode c1 to group"),
        Stmt::Explode { to_group: true, .. }
    ));
    let e = parse_err("explode c1 to grup");
    assert!(e.text().contains("`group`"), "{}", e.text());
    let e = parse_err("place c1 chair 2 m,0");
    assert!(e.text().contains("`at`"), "{}", e.text());
}

#[test]
fn a_script_makes_a_block_from_named_geometry() {
    let mut s = Session::new();
    let v = run(
        &mut s,
        &format!("{CHAIR}block chair of seat, back base seat.start"),
    );
    assert!(id(&v, "chair").starts_with('b'), "{}", v["names"]);
    let (_, block) = s.editor.doc.blocks().next().expect("a block");
    assert_eq!(block.name, "chair");
    assert_eq!(block.items.len(), 2, "the seat and the back");
    // A copy takes the shapes' place, by the base point.
    let i = instance(&s, &id(&v, "chair.copy"));
    assert!(i.at.length() < 1e-9, "{:?}", i.at);
    assert!(
        v["names"].get("seat").is_none(),
        "seat is gone: {}",
        v["names"]
    );
    assert_eq!(curve_count(&s), 0, "the curves became the block");
}

#[test]
fn a_script_places_copies_turned_mirrored_and_scaled() {
    let mut s = Session::new();
    let v = run(
        &mut s,
        &format!(
            "{CHAIR}block chair of seat, back base seat.start\n\
             let A = 30°\n\
             place c1 chair at 2 m,1 m angle A mirror scale 0.5\n\
             point p at 4 m,0\n\
             place c2 chair at p"
        ),
    );
    let c1 = instance(&s, &id(&v, "c1"));
    assert!((c1.at - drift_core::DVec2::new(2000.0, 1000.0)).length() < 1e-9);
    assert!(close(c1.angle, 30.0), "{}", c1.angle);
    assert!(c1.mirror);
    assert!(close(c1.scale, 0.5), "{}", c1.scale);
    let c2 = instance(&s, &id(&v, "c2"));
    assert!((c2.at - drift_core::DVec2::new(4000.0, 0.0)).length() < 1e-9);
    assert!(close(c2.angle, 0.0) && !c2.mirror && close(c2.scale, 1.0));
    assert_eq!(s.editor.doc.instances().count(), 3, "chair.copy, c1 and c2");
}

#[test]
fn a_script_explodes_a_copy_into_named_curves() {
    let mut s = Session::new();
    let v = run(
        &mut s,
        &format!(
            "{CHAIR}block chair of seat, back base seat.start\n\
             place c1 chair at 2 m,0\n\
             explode c1\n\
             dim c1[1] ref\n\
             explode chair.copy"
        ),
    );
    assert!(id(&v, "c1[1]").starts_with('e'), "{}", v["names"]);
    assert!(id(&v, "c1[2]").starts_with('e'), "{}", v["names"]);
    assert!(v["names"].get("chair.copy").is_none(), "{}", v["names"]);
    assert_eq!(s.editor.doc.instances().count(), 0, "both copies exploded");
    assert_eq!(s.editor.doc.blocks().count(), 1, "the block stays");
    assert_eq!(curve_count(&s), 4);

    let mut s = Session::new();
    run(
        &mut s,
        &format!("{CHAIR}block chair of seat, back\nplace c1 chair at 2 m,0\nexplode c1 to group"),
    );
    let groups: Vec<_> = s.editor.doc.groups().collect();
    assert_eq!(groups.len(), 1, "one group");
    assert_eq!(groups[0].1.members.len(), 2);
}

#[test]
fn blocks_are_one_undo_step_and_all_or_nothing() {
    let mut s = Session::new();
    run(
        &mut s,
        &format!("{CHAIR}block chair of seat, back\nplace c1 chair at 2 m,0 angle 45\nexplode c1"),
    );
    let u = ok(&mut s, "undo", json!({}));
    assert_eq!(u["undone"], json!(["Assistant: script"]));
    assert!(s.editor.doc.is_empty(), "one undo removes it all");
    assert_eq!(s.editor.doc.blocks().count(), 0, "the block too");

    // A failure after the block is made keeps nothing, the block included.
    let before = s.editor.doc.clone();
    let e = run_err(
        &mut s,
        &format!("{CHAIR}block chair of seat, back\nplace c1 chair at 2 m,0\ndim c1 ref"),
    );
    let text = e["error"].as_str().unwrap();
    assert_eq!(e["line"], 5, "{text}");
    assert!(text.contains("explode it"), "{text}");
    assert_eq!(s.editor.doc, before);
    assert_eq!(s.editor.doc.blocks().count(), 0);
}

#[test]
fn block_names_are_checked_before_anything_runs() {
    let mut s = Session::new();
    for (script, says) in [
        (
            format!("{CHAIR}block chair of seat, back\ndim seat ref"),
            "became part of block chair on line 3",
        ),
        (
            format!("{CHAIR}place c1 seat at 0,0"),
            "is the line on line 1, not a block",
        ),
        ("place c1 sofa at 0,0".to_owned(), "isn't a block"),
        (
            format!("{CHAIR}block chair of seat, back\nexplode chair"),
            "explode a copy of it",
        ),
        (
            format!(
                "{CHAIR}block chair of seat, back\nplace c1 chair at 0,0\nexplode c1\nexplode c1"
            ),
            "already exploded on line 5",
        ),
        (
            format!("{CHAIR}block chair of seat, back\nplace c1 chair at 0,0\nblock two of c1"),
            "not of blocks",
        ),
        ("explode i9".to_owned(), "isn't a block copy"),
    ] {
        let e = run_err(&mut s, &script);
        let text = e["error"].as_str().unwrap();
        assert!(text.contains(says), "{script}\n{text}");
    }
    assert!(s.editor.doc.is_empty());
}

#[test]
fn a_later_script_places_and_explodes_by_the_drawings_names_and_ids() {
    let mut s = Session::new();
    let v = run(&mut s, &format!("{CHAIR}block chair of seat, back"));
    let copy = id(&v, "chair.copy");
    let v = run(&mut s, "place c1 chair at 3 m,0 scale 2");
    assert!(close(instance(&s, &id(&v, "c1")).scale, 2.0));
    run(&mut s, &format!("explode {copy}"));
    assert_eq!(s.editor.doc.instances().count(), 1, "c1 is left");
}

#[test]
fn block_review_cases() {
    // A shape named `base` at the end of the list is a shape.
    assert!(matches!(
        stmt("block lamp of shade, base"),
        Stmt::Block { of, base: None, .. } if of.len() == 2
    ));

    let mut s = Session::new();
    for (script, says) in [
        (
            "rect r 1 m x 1 m at 0,0\nblock b of r.south\nhorizontal r.south".to_owned(),
            "`r.south` became part of block b on line 2",
        ),
        (
            format!("{CHAIR}block chair of seat, back\nplace c1 seat at 0,0"),
            "`seat` became part of block chair on line 3",
        ),
        (format!("{CHAIR}block b2 of seat"), "looks like an id"),
        (
            format!("{CHAIR}block chair of seat\nplace i5 chair at 0,0"),
            "looks like an id",
        ),
        (
            format!("{CHAIR}block chair of seat, back\nhorizontal chair.copy"),
            "`chair.copy` is a block copy",
        ),
    ] {
        let e = run_err(&mut s, &script);
        let text = e["error"].as_str().unwrap();
        assert!(text.contains(says), "{script}\n{text}");
    }

    // A part taken into a block leaves no stale ids in the names.
    let v = run(&mut s, "rect r 1 m x 1 m at 0,0\nblock b of r.south");
    assert!(v["names"].get("r.south").is_none(), "{}", v["names"]);
    assert!(v["names"]["r.north"].is_string(), "{}", v["names"]);

    // A name that went into a block can be used again for something new.
    let mut s = Session::new();
    run(
        &mut s,
        &format!("{CHAIR}block chair of seat, back\npoint seat at 3 m,0"),
    );

    // One curve exploded by name is still listed as c1[1].
    let mut s = Session::new();
    let v = run(
        &mut s,
        "line seat from 0,0 to 500,0\nblock chair of seat\nplace c1 chair at 1 m,0\nexplode c1",
    );
    assert!(v["names"]["c1[1]"].is_string(), "{}", v["names"]);
    assert!(v["names"].get("c1").is_none(), "{}", v["names"]);
}

/// A table 600 by 400 whose width is the variable W, made a block (#607).
const TABLE: &str = "let W = 600 mm
line ta from 0,0 to 600,0
line tb from 600,0 to 600,400
line tc from 600,400 to 0,400
line td from 0,400 to 0,0
horizontal ta
vertical tb
horizontal tc
vertical td
dim ta = W
dim tb = 400
block table of ta, tb, tc, td base ta.start
";

/// A copy's width and depth on the drawing.
fn copy_size(s: &Session, id: &str) -> (f64, f64) {
    let b = s
        .editor
        .instance_bounds(drift_core::InstanceId(id[1..].parse().unwrap()));
    let d = b.max - b.min;
    ((d.x * 1e6).round() / 1e6, (d.y * 1e6).round() / 1e6)
}

#[test]
fn values_parse() {
    match stmt("place t2 table at 2 m,0 with W = 900 mm, D = W / 2 angle 90") {
        Stmt::Place { values, angle, .. } => {
            let read: Vec<(&str, &str)> = values
                .iter()
                .map(|(n, e)| (n.as_str(), e.text.as_str()))
                .collect();
            assert_eq!(read, [("W", "900 mm"), ("D", "W / 2")]);
            assert_eq!(angle.unwrap().text, "90");
        }
        other => panic!("{other:?}"),
    }
    assert!(matches!(
        stmt("values t2 W = 750"),
        Stmt::Values { values, .. } if values.len() == 1 && values[0].1.text == "750"
    ));
    assert!(matches!(
        stmt("values table.copy reset"),
        Stmt::Values { copy, values } if values.is_empty() && copy.to_string() == "table.copy"
    ));
    // A variable may be called reset.
    assert!(matches!(
        stmt("values t2 reset = 5"),
        Stmt::Values { values, .. } if values.len() == 1 && values[0].0 == "reset"
    ));
    assert!(parse_err("values t2").text().contains("variable"));
    assert!(parse_err("values t2 W 900").text().contains('='));
}

/// #607: a script makes a parametric block and gives its copies values of their own.
#[test]
fn a_script_saves_places_and_switches_types() {
    assert!(matches!(
        stmt("type c1 \"King\""),
        Stmt::Type { ty: super::parse::TypeWord::Is(n), .. } if n == "King"
    ));
    assert!(matches!(
        stmt("type c1 none"),
        Stmt::Type {
            ty: super::parse::TypeWord::None,
            ..
        }
    ));
    let mut s = Session::new();
    let v = run(
        &mut s,
        &format!(
            "{TABLE}place t2 table at 2000,0 with W = 900 mm\ntype t2 save \"Wide\"\n\
             place t3 table at 4000,0 type \"Wide\"\nplace t4 table at 6000,0 type \"Wide\"\n\
             type t4 none"
        ),
    );
    let (t2, t3, t4) = (id(&v, "t2"), id(&v, "t3"), id(&v, "t4"));
    assert_eq!(copy_size(&s, &t2), (900.0, 400.0));
    assert_eq!(copy_size(&s, &t3), (900.0, 400.0));
    assert_eq!(copy_size(&s, &t4), (600.0, 400.0));
    let (_, block) = s.editor.doc.blocks().next().unwrap();
    assert!(block.type_named("Wide").is_some());
    // A type the block doesn't have fails the script, and says which it has.
    let e = run_err(&mut s, "place t5 table at 8000,0 type \"Narrow\"");
    assert!(e.to_string().contains("Wide"), "{e}");
}

#[test]
fn a_script_gives_a_parametric_blocks_copies_their_own_values() {
    let mut s = Session::new();
    let v = run(
        &mut s,
        &format!(
            "{TABLE}place t2 table at 2000,0 with W = 900 mm\nplace t3 table at 4000,0\n\
             values t3 W = 750\nvalues table.copy W = 1.2 m"
        ),
    );
    let (first, t2, t3) = (id(&v, "table.copy"), id(&v, "t2"), id(&v, "t3"));
    assert_eq!(copy_size(&s, &first), (1200.0, 400.0));
    assert_eq!(copy_size(&s, &t2), (900.0, 400.0));
    assert_eq!(
        copy_size(&s, &t3),
        (750.0, 400.0),
        "a plain number is mm here"
    );
    // The block took its variable with it, and is as it was drawn.
    assert!(s.editor.doc.variable_named("W").is_none());
    let (_, block) = s.editor.doc.blocks().next().unwrap();
    assert!(block.is_parametric());
    assert_eq!(block.sets.len(), 3);
    // One undo step for all of it.
    let u = ok(&mut s, "undo", json!({}));
    assert_eq!(u["undone"], json!(["Assistant: script"]));
    assert!(s.editor.doc.is_empty());
    assert_eq!(s.editor.doc.blocks().count(), 0);
}

/// #607: values on copies already in the drawing, by id; reset; and what is refused.
#[test]
fn values_change_reset_and_refuse() {
    let mut s = Session::new();
    let v = run(&mut s, &format!("{TABLE}place t2 table at 2000,0"));
    let (first, t2) = (id(&v, "table.copy"), id(&v, "t2"));
    run(&mut s, &format!("values {t2} W = 900"));
    assert_eq!(copy_size(&s, &t2), (900.0, 400.0));
    assert_eq!(copy_size(&s, &first), (600.0, 400.0));
    run(&mut s, &format!("values {t2} reset"));
    assert_eq!(copy_size(&s, &t2), (600.0, 400.0));

    // A value the block can't be drawn with, and a variable it doesn't have: the script
    // fails on that line and changes nothing.
    let before = s.editor.doc.clone();
    let e = run_err(
        &mut s,
        &format!("values {first} W = 800\nvalues {t2} W = 0"),
    );
    assert_eq!(e["line"], 2, "{e}");
    assert!(e["error"].as_str().unwrap().contains("W = 0"), "{e}");
    assert_eq!(s.editor.doc, before);
    let e = run_err(&mut s, &format!("values {t2} Height = 5"));
    let text = e["error"].as_str().unwrap();
    assert!(
        text.contains("no variable `Height`") && text.contains("W"),
        "{text}"
    );
    assert_eq!(s.editor.doc, before);

    // A block with no variables takes none.
    let v = run(&mut s, &format!("{CHAIR}block chair of seat, back"));
    let chair = id(&v, "chair.copy");
    let e = run_err(&mut s, &format!("values {chair} W = 5"));
    assert!(e["error"].as_str().unwrap().contains("no variables"), "{e}");
    // And a block isn't a copy.
    let e = run_err(&mut s, &format!("{TABLE}values table W = 5"));
    assert!(e["error"].as_str().unwrap().contains("table.copy"), "{e}");
}

/// #820: a yes/no value of a block is set on a copy in a script (`Knob = no`) and over the
/// `blocks` tool (true or false), and a copy lists it so.
#[test]
fn a_yes_no_value_is_set_in_a_script_and_by_the_blocks_tool() {
    use drift_core::{DVec2, Shape};
    let mut s = Session::new();
    let ed = &mut s.editor;
    ed.doc.begin();
    let p = [(0.0, 0.0), (600.0, 0.0), (600.0, 400.0), (0.0, 400.0)]
        .map(|(x, y)| ed.doc.add_point(DVec2::new(x, y)));
    let mut door: Vec<drift_core::EntityId> = (0..4)
        .map(|i| ed.doc.add_line(p[i], p[(i + 1) % 4]).unwrap())
        .collect();
    let c = ed.doc.add_point(DVec2::new(500.0, 200.0));
    let knob = ed.doc.add_circle(c, 30.0).unwrap();
    ed.commit("Door");
    ed.selection = [knob].into();
    ed.show_picked_by_new("Knob", true).unwrap();
    door.push(knob);
    ed.selection = door.into_iter().collect();
    let copy = ed.make_block("Door").unwrap();
    let knobs = |s: &Session| {
        s.editor
            .doc
            .instance_shown(copy)
            .iter()
            .filter(|i| matches!(i.shape, Shape::Circle { .. }))
            .count()
    };
    assert_eq!(knobs(&s), 1);
    run(&mut s, &format!("values {copy} Knob = no"));
    assert_eq!(knobs(&s), 0);
    let set = ok(
        &mut s,
        "blocks",
        json!({ "op": "set_values", "copies": [copy.to_string()], "values": { "Knob": true } }),
    );
    assert_eq!(knobs(&s), 1, "{set}");
    let set = ok(
        &mut s,
        "blocks",
        json!({ "op": "set_values", "copies": [copy.to_string()], "values": { "Knob": false } }),
    );
    assert_eq!(knobs(&s), 0);
    let listed = set.to_string();
    assert!(
        listed.contains(r#""Knob":{"own":true,"value":false}"#),
        "{listed}"
    );
}

/// #607: the `blocks` tool itself: what make and a copy report, and set_values on several
/// copies at once, with numbers and text.
#[test]
fn the_blocks_tool_reports_and_sets_values() {
    let mut s = Session::new();
    let v = run(&mut s, &format!("{TABLE}place t2 table at 2000,0"));
    let (block, first, t2) = (id(&v, "table"), id(&v, "table.copy"), id(&v, "t2"));
    let placed = ok(
        &mut s,
        "blocks",
        json!({ "op": "place", "block": block, "at": [4000, 0], "values": { "W": 1000 } }),
    );
    let t3 = placed["copy"]["id"].as_str().unwrap().to_owned();
    assert_eq!(placed["copy"]["values"]["W"]["own"], true, "{placed}");
    assert_eq!(
        placed["copy"]["values"]["W"]["value"], "1000 mm",
        "{placed}"
    );
    assert_eq!(copy_size(&s, &t3), (1000.0, 400.0));

    let set = ok(
        &mut s,
        "blocks",
        json!({ "op": "set_values", "copies": [first, t2], "values": { "W": "0.9 m" } }),
    );
    assert_eq!(set["copies"].as_array().unwrap().len(), 2, "{set}");
    assert_eq!(set["copies"][0]["values"]["W"]["own"], true, "{set}");
    assert_eq!(copy_size(&s, &first), (900.0, 400.0));
    assert_eq!(copy_size(&s, &t2), (900.0, 400.0));
    assert_eq!(copy_size(&s, &t3), (1000.0, 400.0));

    let reset = ok(
        &mut s,
        "blocks",
        json!({ "op": "reset_values", "copies": [first] }),
    );
    assert_eq!(reset["copies"][0]["values"]["W"]["own"], false, "{reset}");
    assert_eq!(
        reset["copies"][0]["values"]["W"]["value"], "600 mm",
        "{reset}"
    );
    assert_eq!(copy_size(&s, &first), (600.0, 400.0));

    // A refused value changes nothing, whichever copy it was for.
    let before = s.editor.doc.clone();
    let out = s.call(
        "blocks",
        &json!({ "op": "set_values", "copies": [first, t2], "values": { "W": -5 } }),
    );
    assert!(out.is_error, "{}", out.json);
    assert_eq!(s.editor.doc, before);

    // Make says what the block kept.
    let mut s = Session::new();
    run(
        &mut s,
        "let W = 600 mm\nline a from 0,0 to 600,0\nline b from 600,0 to 600,400\n\
         horizontal a\nvertical b\ndim a = W",
    );
    let ids: Vec<String> = s
        .editor
        .doc
        .iter()
        .filter(|(_, e)| !e.kind.is_point())
        .map(|(id, _)| id.to_string())
        .collect();
    let made = ok(
        &mut s,
        "blocks",
        json!({ "op": "make", "ids": ids, "name": "L" }),
    );
    assert_eq!(made["parametric"], true, "{made}");
    assert_eq!(made["variables"]["W"], "600 mm", "{made}");
    assert_eq!(made["relations"], 3, "{made}");
}

/// #607: types over the AI link: saved from a copy, given to others, kept under a copy's
/// own values.
#[test]
fn the_blocks_tool_saves_and_sets_types() {
    let mut s = Session::new();
    let v = run(
        &mut s,
        &format!("{TABLE}place t2 table at 2000,0 with W = 900"),
    );
    let (block, first, t2) = (id(&v, "table"), id(&v, "table.copy"), id(&v, "t2"));
    let saved = ok(
        &mut s,
        "blocks",
        json!({ "op": "save_type", "copies": [t2], "name": "Wide" }),
    );
    assert_eq!(saved["copies"][0]["type"], "Wide", "{saved}");
    assert_eq!(saved["copies"][0]["values"]["W"]["own"], false, "{saved}");
    assert_eq!(saved["types"][0]["values"]["W"], "900 mm", "{saved}");

    let set = ok(
        &mut s,
        "blocks",
        json!({ "op": "set_type", "copies": [first], "type": "Wide" }),
    );
    assert_eq!(set["copies"][0]["type"], "Wide", "{set}");
    assert_eq!(copy_size(&s, &first), (900.0, 400.0));
    // Its own value on top: still Wide.
    let own = ok(
        &mut s,
        "blocks",
        json!({ "op": "set_values", "copies": [first], "values": { "W": 700 } }),
    );
    assert_eq!(own["copies"][0]["type"], "Wide", "{own}");
    assert_eq!(own["copies"][0]["values"]["W"]["own"], true, "{own}");
    assert_eq!(copy_size(&s, &first), (700.0, 400.0));

    let placed = ok(
        &mut s,
        "blocks",
        json!({ "op": "place", "block": block, "at": [4000, 0], "type": "Wide" }),
    );
    let t3 = placed["copy"]["id"].as_str().unwrap().to_owned();
    assert_eq!(placed["copy"]["type"], "Wide", "{placed}");
    assert_eq!(copy_size(&s, &t3), (900.0, 400.0));
    let none = ok(
        &mut s,
        "blocks",
        json!({ "op": "set_type", "copies": [t3], "type": null }),
    );
    assert!(none["copies"][0].get("type").is_none(), "{none}");
    assert_eq!(copy_size(&s, &t3), (600.0, 400.0));

    let out = s.call(
        "blocks",
        &json!({ "op": "set_type", "copies": [t3], "type": "Huge" }),
    );
    assert!(out.is_error, "{}", out.json);
    let text = out.json["error"].as_str().unwrap_or_default().to_owned();
    assert!(text.contains("Huge") && text.contains("Wide"), "{text}");
}

/// `save` and `insert`: blocks to files and back (#775).
#[test]
fn blocks_are_saved_to_files_and_inserted() {
    let dir = std::env::temp_dir().join(format!("drift-script-775-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut s = Session::new().with_root(dir.clone());
    // A dry run and a script that fails write nothing.
    let save = format!("{TABLE}save table to \"table.drift\"\n");
    let out = s.call("run_script", &json!({ "script": save, "check": true }));
    assert!(!out.is_error, "{}", out.json);
    assert!(!dir.join("table.drift").exists());
    run_err(&mut s, &format!("{save}values table.copy Nope = 3"));
    assert!(!dir.join("table.drift").exists());
    // A folder that isn't there: the script fails, and its changes are undone.
    run_err(
        &mut s,
        &format!("{TABLE}save table to \"nowhere/table.drift\""),
    );
    assert_eq!(s.editor.doc.blocks().count(), 0);
    run(&mut s, &save);
    assert!(dir.join("table.drift").exists());

    let mut other = Session::new().with_root(dir.clone());
    let v = run(
        &mut other,
        "insert t from \"table.drift\"\nplace t1 t at 0,0 with W = 900 mm\nplace t2 t at 2 m,0",
    );
    assert_eq!(copy_size(&other, &id(&v, "t1")), (900.0, 400.0));
    assert_eq!(copy_size(&other, &id(&v, "t2")), (600.0, 400.0));
    let e = run_err(&mut other, "insert t from \"table.drift\"\nexplode t.copy");
    assert!(e.to_string().contains("came from a file"), "{e}");
    let e = run_err(&mut other, "insert t from \"table.drift\" block \"Chair\"");
    assert!(e.to_string().contains("no block `Chair`"), "{e}");
    // `linked`: the block follows its file.
    let mut third = Session::new().with_root(dir.clone());
    run(&mut third, "insert t from \"table.drift\" linked");
    let link = {
        let mut blocks = third.editor.doc.blocks();
        blocks.find_map(|(_, b)| b.link.clone()).unwrap()
    };
    assert!(link.path.ends_with("table.drift"), "{link:?}");
    for line in ["insert t from table.drift", "save table \"x.drift\""] {
        assert!(parse_err(line).text().contains("quotes"), "{line}");
    }
    // Windows' paths, as they are written.
    match stmt(r#"save b1 to "C:\Blocks\new.dwg" type "Wide""#) {
        Stmt::Save { path, ty, .. } => {
            assert_eq!(path, r"C:\Blocks\new.dwg");
            assert_eq!(ty.as_deref(), Some("Wide"));
        }
        other => panic!("{other:?}"),
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// No wall lies along another: no two parallel centrelines closer than the walls are thick,
/// one beside the other.
fn assert_no_doubled_walls(s: &Session) {
    let ed = &s.editor;
    let mut lines = Vec::new();
    for (w, wall) in ed.doc.walls() {
        for c in ed.wall_curves(w) {
            if let Some(drift_core::Shape::Line { a, b }) = ed.doc.shape(c) {
                lines.push((c, a, b, wall.thickness));
            }
        }
    }
    for (i, (c, a, b, t)) in lines.iter().enumerate() {
        let u = (*b - *a).normalize();
        for (e, p, q, _) in &lines[i + 1..] {
            let along = |x: drift_core::DVec2| (x - *a).dot(u);
            let (lo, hi) = (along(*p).min(along(*q)), along(*p).max(along(*q)));
            let beside = hi.min(a.distance(*b)) - lo.max(0.0) > t + 1e-6;
            let off = (*p - *a).perp_dot(u).abs().max((*q - *a).perp_dot(u).abs());
            assert!(
                !(beside && off < t - 1e-6),
                "{c} and {e} are one wall drawn twice"
            );
        }
    }
}

/// A room shares every wall it lies against, not only the one it is placed against.
#[test]
fn a_room_shares_every_wall_it_lies_against() {
    for script in [
        include_str!("plans/cottage.txt"),
        include_str!("plans/apartment.txt"),
        // Walls inside the outlines, and centred on them.
        "room a 4 m x 4 m at 0,0 walls 200 inside fixed\nroom b 3 m x 4 m right of a walls 200 inside\n\
         room c 4 m x 3 m above a walls 200 inside",
        "room a 4 m x 4 m at 0,0 walls 200 centre fixed\nroom b 3 m x 4 m left of a walls 200 centre\n\
         room c 4 m x 3 m below a walls 200 centre",
        // Round a corner, back to the first room.
        "room a 3 m x 3 m at 0,0 walls 100 fixed\nroom b 3 m x 6.1 m right of a walls 100\n\
         room c 3 m x 3 m above a walls 100",
    ] {
        let mut s = Session::new();
        if script.contains('\'') {
            ok(&mut s, "new_drawing", json!({ "units": "ft-in" }));
        }
        let v = run(&mut s, script);
        assert_eq!(
            v["sketch"]["fully_defined"], true,
            "{script}\n{}",
            v["sketch"]
        );
        assert_eq!(v["sketch"]["conflicts"], json!([]));
        assert_no_doubled_walls(&s);
    }
}

/// The rooms of a plan keep the inside sizes asked for.
#[test]
fn rooms_that_share_walls_keep_their_sizes() {
    let mut s = Session::new();
    let v = run(&mut s, include_str!("plans/cottage.txt"));
    let want = [5.4 * 4.8, 3.6 * 4.8, 3.6 * 3.6, 1.65 * 3.6, 3.6 * 3.6];
    for (room, want) in v["rooms"].as_array().unwrap().iter().zip(want) {
        assert!(close(room["area_m2"].as_f64().unwrap(), want), "{room}");
    }
    // Thicker walls: still one plan, held, with the door and window counts it had.
    let v = run(&mut s, "let T = 200 mm");
    assert_eq!(v["sketch"]["fully_defined"], true, "{}", v["sketch"]);
    assert_no_doubled_walls(&s);
    assert!(s.editor.doc.walls().all(|(_, w)| w.thickness == 200.0));
    assert_eq!(s.editor.doc.openings().count(), 12);
}

/// A room deeper than the one beside it carries the wall between them on.
#[test]
fn a_shared_wall_is_carried_on_past_a_shorter_room() {
    let mut s = Session::new();
    let v = run(
        &mut s,
        "room a 3 m x 3 m at 0,0 walls 200 fixed\nroom b 4 m x 5 m right of a walls 200",
    );
    assert_eq!(v["sketch"]["fully_defined"], true, "{}", v["sketch"]);
    assert!(
        close(v["rooms"][1]["area_m2"].as_f64().unwrap(), 20.0),
        "{v}"
    );
    assert_eq!(
        s.editor.doc.walls().count(),
        3,
        "a, b, and the wall carried on"
    );
    assert_no_doubled_walls(&s);
    // One that only meets the other's corner shares nothing.
    let e = run_err(
        &mut Session::new(),
        "room a 3 m x 3 m at 0,0 walls 200 fixed\nroom b 4 m x 5 m\\\n right of c walls 200",
    );
    assert!(e["error"].as_str().unwrap().contains("`c`"), "{e}");
}

/// Doors swing into the room named and hinge on the side nearer a corner, unless told.
#[test]
fn doors_hinge_and_swing_as_asked() {
    // Where the leaf stands open: its hinge and its tip, from the symbol's quarter turn.
    let door = |clause: &str| {
        let mut s = Session::new();
        let v = run(
            &mut s,
            &format!("room bed 4 m x 3 m at 0,0 walls 200 fixed\ndoor d 900 in {clause}"),
        );
        let o = opening(&s, &v, "d");
        let arc = o
            .made
            .curves
            .values()
            .find_map(|c| match s.editor.doc.shape(*c)? {
                drift_core::Shape::Arc { center, .. } => Some(center),
                _ => None,
            });
        (arc.expect("a swing"), o)
    };
    let (hinge, _) = door("bed.south offset 100 from bed.sw");
    assert!(
        hinge.x < 300.0 && hinge.y >= -1e-6,
        "by the corner, inside: {hinge}"
    );
    let (hinge, _) = door("bed.south offset 100 from bed.se");
    assert!(hinge.x > 3700.0 && hinge.y >= -1e-6, "{hinge}");
    // Looking at the south wall from the room, its left is the east.
    let (hinge, _) = door("bed.south centred hinge left");
    assert!(hinge.x > 2000.0, "{hinge}");
    let (hinge, _) = door("bed.south centred hinge right");
    assert!(hinge.x < 2000.0, "{hinge}");
    let (hinge, o) = door("bed.south centred hinge right swing out");
    assert!(
        hinge.x < 2000.0 && hinge.y <= -200.0 + 1e-6,
        "the same jamb, outside: {hinge}"
    );
    assert_eq!(o.hand, Hand::Left, "as seen from outside");
    let (hinge, _) = door("bed.north centred hinge left");
    assert!(hinge.x < 2000.0 && hinge.y <= 3000.0 + 1e-6, "{hinge}");
    // From outside, in is out.
    let (hinge, _) = door("bed.outer.south centred");
    assert!(hinge.y <= -200.0 + 1e-6, "{hinge}");
    let e = parse_err("window w 900 in bed.south centred hinge left");
    assert!(e.message.contains("hinge"), "{}", e.message);
}

/// What an opening is measured from holds it when it is a corner of its own wall, whatever
/// side of the outline the walls are; a grid line only places it, and that is said.
#[test]
fn openings_follow_their_walls_corners_and_say_when_they_cannot() {
    for (side, inset) in [("outside", 0.0), ("inside", 1.0), ("centre", 0.5)] {
        let mut s = Session::new();
        let v = run(
            &mut s,
            &format!(
                "let T = 200 mm\nlet X = 600 mm\nroom bed 4 m x 3 m at 0,0 walls T {side} fixed\n\
                 door d 900 in bed.south offset X from bed.sw\n\
                 window w 900 in bed.outer.north offset 500 mm from bed.outer.nw"
            ),
        );
        assert!(v.get("notes").is_none(), "{side}: {v}");
        let gap = |s: &Session| {
            let o = opening(s, &v, "d");
            let (u0, _) = s
                .editor
                .opening_span(drift_core::OpeningId(id(&v, "d")[1..].parse().unwrap()))
                .unwrap();
            (u0, o.leaf)
        };
        assert!(
            close(gap(&s).0, 600.0 + inset * 200.0),
            "{side}: {:?}",
            gap(&s)
        );
        run(&mut s, "let T = 300 mm\nlet X = 700 mm");
        assert!(
            close(gap(&s).0, 700.0 + inset * 300.0),
            "{side}: {:?}",
            gap(&s)
        );
        assert_eq!(gap(&s).1, 900.0, "the door itself keeps its size");
    }
    let mut s = Session::new();
    let v = run(
        &mut s,
        "grid cols A..B every 2 m length 9 m at 1 m,-1 m fixed\n\
         room bed 6 m x 3 m at 0,0 walls 200 fixed\ndoor d 900 in bed.south offset 1 m from grid.B",
    );
    let note = v["notes"][0].to_string();
    assert!(
        note.contains("won't follow it") && note.contains("grid.B"),
        "{v}"
    );
    assert_eq!(v["notes"][0]["line"], 3);
    let o = opening(&s, &v, "d");
    assert!(
        matches!(o.at, OpeningAt::From { end: SegEnd::Start, offset, expr: None } if close(offset, 4000.0)),
        "its near jamb is 1 m past B: {:?}",
        o.at
    );
    assert_eq!(v["sketch"]["fully_defined"], true, "{v}");
}

/// Walls join walls drawn to the same place, and a relation to the sketch is refused with
/// the reason.
#[test]
fn walls_join_and_keep_to_walls() {
    let mut s = Session::new();
    let v = run(
        &mut s,
        "let T = 150 mm\nwall a from 0,0 to 6 m,0 thick T fixed length 6 m\n\
         wall b from a.end to 6 m,4 m thick T length 4 m\nwall c from 3 m,0 to 3 m,3 m thick 100",
    );
    let (a, b, c) = (wall(&s, &v, "a"), wall(&s, &v, "b"), wall(&s, &v, "c"));
    assert_eq!(id(&v, "a.end"), id(&v, "b.start"));
    assert_eq!(s.editor.doc.wall(c).unwrap().ends[0].tee, Some((a, 0)));
    assert!(s.editor.wall_fill(a).is_some() && s.editor.doc.wall(b).is_some());
    run(&mut s, "let T = 200 mm");
    assert_eq!(s.editor.doc.wall(a).unwrap().thickness, 200.0);

    let e = run_err(
        &mut Session::new(),
        "line l from 0,1 m to 5 m,1 m\nwall a from 0,0 to 5 m,0 thick 200\nparallel a.left l",
    );
    let text = e["error"].as_str().unwrap();
    assert!(text.contains("relate only to other walls"), "{text}");
    assert_eq!(e["line"], 3);
}

/// Wide doors are double, `opening` is a plain cut, and one that doesn't fit is refused.
#[test]
fn openings_get_the_symbol_they_should() {
    let mut s = Session::new();
    let v = run(
        &mut s,
        "room den 8 m x 4 m at 0,0 walls 200 fixed\ndoor a 1.6 m in den.south centred\n\
         opening b 2 m in den.north centred\nwindow c 1.2 m in den.east centred",
    );
    let family = |name: &str| match opening(&s, &v, name).symbol {
        Symbol::Library { family, .. } => family,
        Symbol::Void => "none".into(),
    };
    assert_eq!(family("a"), "door.double");
    assert_eq!(family("b"), "none");
    assert_eq!(opening(&s, &v, "b").width, 2000.0, "no frame to allow for");
    assert!(family("c").starts_with("window."));
    let before = s.editor.doc.clone();
    for bad in ["door d 900 in e1 centred", "door d 9 m in den.south"] {
        run_err(&mut s, bad);
        assert_eq!(s.editor.doc, before);
    }
    let e = run_err(
        &mut s,
        "let W = 8 m\nroom q 3 m x 3 m at 20 m,0 walls 200\ndoor d 3 m in q.south",
    );
    assert!(e["error"].as_str().unwrap().contains("doesn't fit"), "{e}");
    // A later script puts one in by the face's id.
    let west = id(&v, "den.west");
    run(&mut s, &format!("door late 800 in {west} centred"));
    assert_eq!(s.editor.doc.openings().count(), 4);
}

/// The dimensions a script writes on a room's sides hold the room.
#[test]
fn a_rooms_side_can_be_dimensioned() {
    for side in ["outside", "inside", "centre"] {
        let mut s = Session::new();
        let v = run(
            &mut s,
            &format!(
                "room bed 4 m x 3 m at 0,0 walls 200 {side} fixed\ndim bed.north ref\ndim bed.sw to bed.ne ref"
            ),
        );
        assert_eq!(v["sketch"]["fully_defined"], true, "{side}: {v}");
        let e = run_err(
            &mut Session::new(),
            &format!("room bed 4 m x 3 m at 0,0 walls 200 {side} fixed\ndim bed.south = 5 m"),
        );
        assert!(
            e["error"].as_str().unwrap().contains("add `ref`"),
            "{side}: {e}"
        );
    }
}

/// Rooms and walls against ones without walls are placed, and it is said they aren't held.
#[test]
fn rooms_with_and_without_walls_side_by_side_say_so() {
    for script in [
        "room a 3 m x 3 m at 0,0 fixed\nroom b 3 m x 3 m right of a walls 200",
        "room a 3 m x 3 m at 0,0 walls 200 fixed\nroom b 3 m x 3 m right of a",
        "point p at 1 m,1 m fixed\nroom a 3 m x 3 m at p walls 200",
        "point p at 1 m,1 m fixed\nwall a from p to 5 m,1 m thick 200",
    ] {
        let v = run(&mut Session::new(), script);
        assert!(
            v["notes"].to_string().contains("won't follow it"),
            "{script}: {v}"
        );
    }
    // Neither with walls: they share the line between them, as ever.
    let mut s = Session::new();
    let v = run(
        &mut s,
        "room a 3 m x 3 m at 0,0 fixed\nroom b 3 m x 3 m right of a",
    );
    assert!(v.get("notes").is_none(), "{v}");
    assert_eq!(v["sketch"]["fully_defined"], true, "{v}");
}

/// The guide's clauses for doors, and a door put in a wall a later script names.
#[test]
fn the_documented_openings_run() {
    let mut s = Session::new();
    run(
        &mut s,
        "let W = 3 m\nroom bed 4 m x 4 m at 0,0 walls 200 fixed\n\
         grid cols A..B every 6 m length 30 m at 0,0 fixed\nwall w1 from 0,10 m to 12 m,10 m thick 200\n\
         door d1 900 in bed.south centred\nwindow win 1200 in bed.north offset 600 from bed.nw\n\
         opening o1 W/3 in w1.left offset 1 m from grid.B\n\
         door d2 800 in bed.west centred hinge left swing out\n\
         room bath 2400 x 4 m right of bed walls 200\nhatch bed.walls ANSI31 scale 2 angle 45\n\
         dim bed.north ref\ndim w1.start to grid.B ref",
    );
}

/// A wall that ends at another's face, or inside it, joins it, and the walls stay filled.
#[test]
fn a_wall_ending_at_a_face_or_inside_a_wall_joins_it() {
    // (The wall across is 200 thick on y = 0; the last is short of it.)
    for (y, joins) in [
        (0, true),
        (60, true),
        (100, true),
        (-100, true),
        (140, false),
    ] {
        let mut s = Session::new();
        let v = run(
            &mut s,
            &format!(
                "wall a from 0,0 to 6 m,0 thick 200 fixed\nwall b from 3 m,{y} to 3 m,3 m thick 100"
            ),
        );
        let b = s.editor.doc.wall(wall(&s, &v, "b")).unwrap();
        assert_eq!(b.ends[0].tee.is_some(), joins, "from y = {y}");
        let start = at(&s, &id(&v, "b.start"));
        let want = if joins { 0.0 } else { f64::from(y) };
        assert!(close(start.y, want), "from y = {y}: {start}");
    }
    let mut s = Session::new();
    run(&mut s, include_str!("plans/office.txt"));
    assert_no_doubled_walls(&s);
    // Every stretch of wall between the openings is filled.
    let shapes = s.editor.fill_shapes();
    assert_eq!(shapes.len(), 5);
    assert!(shapes.values().all(|f| !f.lost && f.region.area > 1e5));
}

/// The copy a name stands for.
fn copy(s: &Session, v: &Value, name: &str) -> drift_core::Instance {
    instance(s, &id(v, name))
}

/// A copy's extent as placed.
fn extent(s: &Session, v: &Value, name: &str) -> drift_core::Bounds {
    let i = drift_core::InstanceId(id(v, name)[1..].parse().unwrap());
    s.editor.instance_bounds(i)
}

fn warnings(v: &Value) -> Vec<String> {
    let list = v["warnings"].as_array().cloned().unwrap_or_default();
    list.iter()
        .map(|w| w["warning"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn library_names_find_what_they_say() {
    use crate::agent::library::{find, plain_name};
    for (asked, metric, want) in [
        ("Bed Queen", false, "Bed – Queen"),
        ("queen bed", true, "Bed – Queen"),
        ("Bed 160 x 200 cm", true, "Bed – 160 × 200 cm"),
        ("Bed – Queen", false, "Bed – Queen"),
        ("Sink base double door", false, "Sink Base – Double Door"),
        ("sink base", false, "Sink Base – Single Door"),
        ("range", false, "Range – 4 Burners"),
        ("Range 6 burners", true, "Range – 6 Burners"),
        ("refrigerator", true, "Refrigerator – Single Door"),
        (
            "French door refrigerator",
            false,
            "Refrigerator – French Door",
        ),
        ("dishwasher", false, "Dishwasher – Built-In"),
        ("Base cabinets", false, "Base Cabinet – Single Door"),
        (
            "double door wall cabinet",
            true,
            "Wall Cabinet – Double Door",
        ),
        ("Toilet", false, "Toilet – Elongated"),
        ("Coffee table", false, "Table – Coffee 48 × 24"),
        ("Coffee table", true, "Table – Coffee 120 × 60 cm"),
        ("washer", false, "Washer – 27"),
        ("Tub 60 x 30", true, "Tub – 60 × 30"),
        ("Chair dining", true, "Chair – Dining"),
        // The family it names, not another piece with the word in its name.
        ("Desk", true, "Desk – 120 × 60 cm"),
        ("desks", false, "Desk – 48 × 24"),
        (
            "desk with chair",
            true,
            "Desk – With Task Chair 120 × 60 cm",
        ),
        ("desk chair", true, "Chair – Desk"),
        ("Dining table", true, "Dining Table – 2 Seats 24 × 30"),
        ("Side table", true, "Table – Side 50 × 50 cm"),
        ("Table lamp", true, "Table Lamp – 300 mm"),
        ("Tub", false, "Tub – 60 × 30"),
        ("Washer", false, "Washer – 27"),
        // A family's first, however long its name.
        ("Water heater", false, "Water Heater – 40 gal"),
        ("Furnace", false, "Furnace – 17-1/2"),
        ("Bed 200 x 200", true, "Bed – 200 × 200 cm"),
    ] {
        let e = find(asked, metric).unwrap_or_else(|e| panic!("{asked}: {e}"));
        assert_eq!(plain_name(e), want, "{asked}");
    }
    let e = find("sink", false).unwrap_err();
    assert!(e.contains("Sink Base") && e.contains("Utility Sink"), "{e}");
    for (asked, some) in [
        ("Table", ["Dining Table", "Table – Coffee"]),
        ("tables", ["Dining Table", "Table – Coffee"]),
        ("dining", ["Dining Table", "Chair – Dining"]),
        (
            "cabinet",
            ["Base Cabinet – Single Door", "Wall Cabinet – Single Door"],
        ),
    ] {
        let e = find(asked, true).unwrap_err();
        assert!(
            e.contains("could be several things") && some.iter().all(|s| e.contains(s)),
            "{asked}: {e}"
        );
        assert!(!e.contains("Lamp"), "{asked}: {e}");
    }
    let e = find("Sink base 99", false).unwrap_err();
    assert!(
        e.contains("no `Sink base 99`") && e.contains("Sink Base – Single Door"),
        "{e}"
    );
    let e = find("spaceship", false).unwrap_err();
    assert!(e.contains("`library` tool"), "{e}");
    let e = find("pocket door", false).unwrap_err();
    assert!(e.contains("`door`"), "{e}");
    // Every piece can be asked for by the name it is listed under.
    for e in drift_edit::library::all() {
        if !matches!(
            e.category,
            drift_edit::library::Category::Doors | drift_edit::library::Category::Windows
        ) {
            for name in [plain_name(e), e.name.clone()] {
                assert_eq!(find(&name, true).unwrap().name, e.name);
            }
        }
    }
}

/// A piece goes with its back to the wall and its front to the room, whichever wall it is,
/// inside the room and out, and whatever side of the outline the walls are.
#[test]
fn a_piece_against_a_wall_faces_the_room() {
    for walls in ["", " walls 200", " walls 200 inside", " walls 200 centre"] {
        let inset = match walls {
            " walls 200 inside" => 200.0,
            " walls 200 centre" => 100.0,
            _ => 0.0,
        };
        let mut s = Session::new();
        let v = run(
            &mut s,
            &format!(
                "room r 5 m x 4 m at 0,0{walls} fixed\nplace n \"Sofa 210\" against r.north centred\n\
                 place e \"Vanity 24\" against r.east offset 300 from r.se\n\
                 place w \"Range\" against r.west offset 400 from r.nw\n\
                 place o \"Refrigerator\" against r.south offset 500 from r.sw with Open = no"
            ),
        );
        assert_eq!(warnings(&v), Vec::<String>::new(), "{walls}");
        let b = extent(&s, &v, "n");
        assert!(
            close(b.max.y, 4000.0 - inset) && close(b.min.y, 3100.0 - inset),
            "{b:?}"
        );
        assert!(close(b.center().x, 2500.0), "{b:?}");
        assert!(close(copy(&s, &v, "n").angle, 0.0));
        let b = extent(&s, &v, "e");
        assert!(
            close(b.max.x, 5000.0 - inset) && close(b.min.y, 300.0 + inset),
            "{b:?}"
        );
        let b = extent(&s, &v, "w");
        assert!(
            close(b.min.x, inset) && close(b.max.y, 3600.0 - inset),
            "{b:?}"
        );
        let b = extent(&s, &v, "o");
        assert!(
            close(b.min.y, inset) && close(b.min.x, 500.0 + inset),
            "{b:?}"
        );
        assert!(close(copy(&s, &v, "o").angle.abs(), 180.0));
    }
    // Outside a room, and against a wall by itself.
    let mut s = Session::new();
    let v = run(
        &mut s,
        "room r 5 m x 4 m at 0,0 walls 200 fixed\nplace b \"Bookcase\" against r.outer.north\n\
         wall w from 0,8 m to 4 m,8 m thick 200\nplace c \"Bookcase\" against w.right",
    );
    assert_eq!(warnings(&v), Vec::<String>::new());
    assert!(close(extent(&s, &v, "b").min.y, 4200.0));
    assert!(close(extent(&s, &v, "c").max.y, 7900.0));
}

/// Cabinets in a run touch, backs in line, whichever way the wall faces.
#[test]
fn pieces_go_beside_one_another() {
    for (wall, across) in [
        ("south", true),
        ("east", false),
        ("north", true),
        ("west", false),
    ] {
        let mut s = Session::new();
        let v = run(
            &mut s,
            &format!(
                "room k 5 m x 5 m at 0,0 walls 200 fixed\nplace sink \"Sink base double door\" against k.{wall} with Open = no\n\
                 place dw \"Dishwasher\" right of sink\nplace b \"Base cabinet\" left of sink mirror with Width = 24 in, Open = no\n\
                 place f \"Refrigerator\" right of dw gap 50 with Open = no"
            ),
        );
        assert_eq!(warnings(&v), Vec::<String>::new(), "{wall}");
        let along = |name: &str| {
            let b = extent(&s, &v, name);
            if across {
                (b.min.x, b.max.x)
            } else {
                (b.min.y, b.max.y)
            }
        };
        let (sink, dw, b, f) = (along("sink"), along("dw"), along("b"), along("f"));
        // Facing the wall, right is +x on the north, and turns with the wall.
        let up = matches!(wall, "north" | "west");
        let (first, second, last) = if up { (sink, dw, f) } else { (dw, sink, b) };
        assert!(close(first.1, second.0), "{wall}: {first:?} {second:?}");
        let gap = if up { last.0 - dw.1 } else { last.0 - sink.1 };
        assert!(close(gap, if up { 50.0 } else { 0.0 }), "{wall}: {gap}");
        let back = |name: &str| {
            let b = extent(&s, &v, name);
            match wall {
                "south" => b.min.y,
                "north" => b.max.y,
                "east" => b.max.x,
                _ => b.min.x,
            }
        };
        for name in ["dw", "b", "f"] {
            assert!(close(back(name), back("sink")), "{wall}: {name}");
        }
    }
}

/// Cabinets with their doors open go side by side by their own widths: a door or its knob
/// past the side leaves no gap, and an open door overlaps nothing.
#[test]
fn cabinets_touch_with_their_doors_open() {
    for kind in ["Base cabinet", "Wall cabinet", "Tall cabinet", "Sink base"] {
        let mut s = Session::new();
        let v = run(
            &mut s,
            &format!(
                "room k 5 m x 5 m at 0,0 walls 200 fixed\n\
                 place a \"{kind} double door\" against k.north centred\n\
                 place b \"{kind} single door\" right of a with Width = 30 in, Swing = 120\n\
                 place c \"{kind} single door\" left of a mirror\n\
                 place d \"Island 48 x 36\" at 2.5 m,3.4 m"
            ),
        );
        assert_eq!(warnings(&v), Vec::<String>::new(), "{kind}");
        let at = |name: &str| copy(&s, &v, name).at;
        assert!(close(at("a").x, 2500.0 - 18.0 * 25.4), "{kind}");
        assert!(close(at("b").x - at("a").x, 36.0 * 25.4), "{kind}");
        // (Mirrored: its base point is at its right, on the other's left side.)
        assert!(close(at("c").x, at("a").x), "{kind}");
        for name in ["b", "c"] {
            assert!(close(at(name).y, at("a").y), "{kind}: {name}");
        }
    }
}

/// What stands where it shouldn't is said, by name and line; what belongs together isn't.
#[test]
fn pieces_in_the_wrong_place_are_warned_about() {
    let room = "room den 4 m x 4 m at 0,0 walls 200 fixed\ndoor d 900 in den.south offset 200 from den.sw\n";
    for (place, want) in [
        (
            "place a \"Sofa 210\" against den.north\nplace b \"Toilet\" against den.north",
            "b overlaps a",
        ),
        (
            "place a \"Dresser 80\" against den.south offset 300 from den.sw",
            "a is in the swing of d",
        ),
        (
            "place a \"Nightstand\" against den.outer.south offset 500 from den.outer.sw",
            "a stands in the way of d",
        ),
        (
            "place a \"Sofa 210\" at 100,2 m angle 270",
            "a goes into a wall",
        ),
        (
            "place a \"Sofa 240\" against den.east offset 3 m from den.se",
            "a goes into a wall",
        ),
    ] {
        let mut s = Session::new();
        let v = run(&mut s, &format!("{room}{place}"));
        assert!(
            warnings(&v).iter().any(|w| w == want),
            "{place}: {:?}",
            warnings(&v)
        );
        assert_eq!(
            v["warnings"][0]["line"].as_u64().unwrap(),
            2 + place.lines().count() as u64
        );
    }
    // Placed before the door it blocks.
    let v = run(
        &mut Session::new(),
        "room den 4 m x 4 m at 0,0 walls 200 fixed\nplace a \"Toilet\" against den.south\ndoor d 900 in den.south",
    );
    assert_eq!(warnings(&v), ["a is in the swing of d"]);
    // A chair under a desk, a lamp on a nightstand, a light over a bed, cabinets above a sink.
    let v = run(
        &mut Session::new(),
        &format!(
            "{room}place desk \"Desk 140\" against den.north\nplace c \"Task chair\" at 2 m,3.6 m\n\
             place bed \"Bed 140 x 200\" against den.east\nplace n \"Nightstand\" right of bed\n\
             place l \"Ceiling light 300\" in den\nplace p \"Pendant 300\" at 3 m,2 m"
        ),
    );
    assert_eq!(warnings(&v), Vec::<String>::new());
}

#[test]
fn placing_says_what_it_cannot_do_and_changes_nothing() {
    let room = "room den 4 m x 4 m at 0,0 walls 200 fixed\n";
    for (line, why) in [
        (
            "place a \"Sofa\" against den",
            "isn't a wall to stand against",
        ),
        (
            "place a \"Sofa\" against den.north angle 90",
            "turned to suit",
        ),
        ("place a \"Sofa\" right of den", "den"),
        ("place a \"Sofa\" near den", "`against` a wall"),
        ("place a \"sink\" in den", "could be several things"),
    ] {
        let mut s = Session::new();
        let e = run_err(&mut s, &format!("{room}{line}"));
        let text = e["error"].as_str().unwrap();
        assert!(text.contains(why), "{line}: {text}");
        assert_eq!(e["line"], 2, "{line}");
        assert!(s.editor.doc.is_empty());
    }
    // A block of the script's own goes against a wall and beside another too.
    let mut s = Session::new();
    let v = run(
        &mut s,
        &format!(
            "{room}rect box 500 x 300 at 9 m,0\nblock crate of box base box.nw\n\
             place a crate against den.north\nplace b crate right of a\nplace c crate in den angle 90"
        ),
    );
    let (a, b, c) = (
        extent(&s, &v, "a"),
        extent(&s, &v, "b"),
        extent(&s, &v, "c"),
    );
    assert!(
        close(a.max.y, 4000.0) && close(a.max.x, b.min.x),
        "{a:?} {b:?}"
    );
    assert!(
        close(c.center().x, 2000.0) && close(c.center().y, 2000.0),
        "{c:?}"
    );
}

/// A block of the drawing's own that has a library piece's name isn't placed for it, and a
/// library block whose base point or size was changed isn't taken for the library's.
#[test]
fn a_block_of_the_drawings_own_is_not_the_librarys() {
    let mut s = Session::new();
    run(
        &mut s,
        "room den 6 m x 5 m at 0,0 walls 200 fixed\nrect box 600 x 300 at 9 m,0\n\
         block desk of box",
    );
    let before = s.editor.doc.instances().count();
    let own = s.editor.doc.block_named("desk").unwrap();
    for tool in [false, true] {
        let e = if tool {
            let args = json!({ "op": "place", "library": "Desk 140", "at": [0, 0] });
            s.call("blocks", &args).json["error"]
                .as_str()
                .unwrap()
                .to_owned()
        } else {
            let e = run_err(
                &mut s,
                "room r 3 m x 3 m at 20 m,0 walls 200\nplace a \"Desk 140\" against r.north",
            );
            e["error"].as_str().unwrap().to_owned()
        };
        assert!(
            e.contains("block of its own called desk") && e.contains(&own.to_string()),
            "{e}"
        );
        assert_eq!(s.editor.doc.instances().count(), before);
    }
    // As it says, that one is placed by its id.
    run(&mut s, &format!("place a {own} at 3 m,3 m"));

    // The library's own block is used again, until it is changed.
    let mut s = Session::new();
    run(
        &mut s,
        "place a \"Toilet\" at 0,0\nplace b \"Toilet\" at 2 m,0",
    );
    assert_eq!(s.editor.doc.blocks().count(), 1);
    let (id, mut block) = s
        .editor
        .doc
        .blocks()
        .next()
        .map(|(id, b)| (id, b.clone()))
        .unwrap();
    for item in &mut block.items {
        item.shape = drift_core::Placement {
            at: drift_core::DVec2::new(0.0, 381.0),
            ..drift_core::Placement::IDENTITY
        }
        .shape(&item.shape);
    }
    s.editor.doc.begin();
    s.editor.doc.set_block(id, block);
    s.editor.doc.commit("Move the base point");
    let e = run_err(&mut s, "place c \"Toilet\" at 4 m,0");
    assert!(
        e["error"].as_str().unwrap().contains("block of its own"),
        "{e}"
    );
}

/// A piece with values of its own stands by the size they give it.
#[test]
fn a_piece_with_values_stands_by_its_real_size() {
    let room = "room den 6 m x 5 m at 0,0 walls 200 fixed\n";
    for base in ["", " base t.nw"] {
        let mut s = Session::new();
        let v = run(
            &mut s,
            &format!(
                "let W = 600 mm\nlet D = 400 mm\n{room}rect t W x D at 9 m,0\nblock tb of t{base}\n\
                 place a tb against den.north with D = 1200\n\
                 place b tb right of a gap 50 with W = 900\n\
                 place c tb against den.west offset 300 from den.sw with W = 1 m, D = 700\n\
                 place d tb in den with W = 1400"
            ),
        );
        let [a, b, c, d] = ["a", "b", "c", "d"].map(|n| extent(&s, &v, n));
        assert!(
            close(a.max.y, 5000.0) && close(a.min.y, 3800.0) && close(a.center().x, 3000.0),
            "{base}: {a:?}"
        );
        assert!(
            close(b.min.x, a.max.x + 50.0) && close(b.size().x, 900.0) && close(b.max.y, 5000.0),
            "{base}: {b:?}"
        );
        assert!(
            close(c.min.x, 0.0)
                && close(c.max.x, 700.0)
                && close(c.min.y, 300.0)
                && close(c.max.y, 1300.0),
            "{base}: {c:?}"
        );
        assert!(
            close(d.center().x, 3000.0) && close(d.center().y, 2500.0) && close(d.size().x, 1400.0),
            "{base}: {d:?}"
        );
    }
    let mut s = Session::new();
    let v = run(
        &mut s,
        &format!("{room}place b \"Coffee table\" against den.west with Depth = 1200"),
    );
    assert_eq!(warnings(&v), Vec::<String>::new());
    assert!(close(extent(&s, &v, "b").min.x, 0.0));
}

/// A piece of a side is that piece, and a distance from a wall or a jamb goes the way it
/// looks, wherever along the wall that is.
#[test]
fn a_piece_stands_by_the_part_of_the_wall_named() {
    let mut s = Session::new();
    let v = run(
        &mut s,
        "room den 6 m x 5 m at 0,0 walls 200 fixed\ndoor d 900 in den.south offset 2 m from den.sw\n\
         place a \"Nightstand\" against den.south[1]\nplace b \"Stool\" against den.south[2]\n\
         place c \"Stool\" against den.south offset 100 from d.start\n\
         place e \"Stool\" against den.south offset 100 from d.end",
    );
    let o = opening(&s, &v, "d");
    let [a, b, c, e] = ["a", "b", "c", "e"].map(|n| extent(&s, &v, n));
    let (w0, w1) = (2.0 * a.center().x, 2.0 * b.center().x - 6000.0);
    assert!(w1 - w0 >= 900.0 && w1 - w0 <= 1000.0, "{w0} {w1} {o:?}");
    let gap = |x: drift_core::Bounds| (w0 - x.max.x, x.min.x - w1);
    assert!(
        (close(gap(c).0, 100.0) && close(gap(e).1, 100.0))
            || (close(gap(c).1, 100.0) && close(gap(e).0, 100.0)),
        "{c:?} {e:?}"
    );

    // A wall that meets this one part way along, on either side of its middle.
    for x in [2500, 3000, 3500] {
        let mut s = Session::new();
        let v = run(
            &mut s,
            &format!(
                "wall w from 0,0 to 6 m,0 thick 200\nwall v from {x},0 to {x},3 m thick 100\n\
                 place a \"Toilet\" against w.left offset 100 from v.left\n\
                 place b \"Toilet\" against w.left offset 100 from v.right"
            ),
        );
        assert_eq!(warnings(&v), Vec::<String>::new(), "{x}");
        let (a, b, x) = (extent(&s, &v, "a"), extent(&s, &v, "b"), f64::from(x));
        assert!(
            close(a.max.x, x - 150.0) && close(b.min.x, x + 150.0),
            "{x}: {a:?} {b:?}"
        );
    }
    // Never past the wall's end, where nothing would say it is outside the room.
    for (spot, why) in [
        (
            "den.south offset 2 m from d.start",
            "past the end of den.south",
        ),
        (
            "den.north offset 7 m from den.nw",
            "past the end of den.north",
        ),
        ("den.north[2]", "den.north[2]"),
    ] {
        let mut s = Session::new();
        let e = run_err(
            &mut s,
            &format!(
                "room den 6 m x 5 m at 0,0 walls 200 fixed\n\
                 door d 800 in den.south offset 1 m from den.sw\nplace c \"Stool\" against {spot}"
            ),
        );
        let text = e["error"].as_str().unwrap();
        assert!(
            text.contains(why) && !text.contains("isn't a wall to stand"),
            "{spot}: {text}"
        );
        assert!(s.editor.doc.is_empty());
    }
    // At the end of a wall there is only one way to go, whichever way its face looks.
    let mut s = Session::new();
    let v = run(
        &mut s,
        "room den 6 m x 5 m at 0,0 walls 200 fixed\n\
         place a \"Stool\" against den.outer.north offset 100 from den.outer.west",
    );
    assert!(close(extent(&s, &v, "a").min.x, -100.0), "{v}");
}

/// What `explain` gives for copies with values runs as a batch too.
#[test]
fn copies_with_values_replay() {
    let script = "let W = 60 cm\nrect t W x 400 at 0,0\nblock tb of t\nplace a tb at 2 m,0 with W = 900\n\
                  values a W = 700";
    let mut s = Session::new();
    let v = ok(
        &mut s,
        "run_script",
        json!({ "script": script, "explain": true }),
    );
    let mut twin = Session::new();
    ok(&mut twin, "batch", json!({ "calls": v["calls"] }));
    let mut plain = Session::new();
    run(&mut plain, script);
    let sizes = |s: &Session| -> Vec<drift_core::DVec2> {
        let doc = &s.editor.doc;
        doc.instances()
            .map(|(_, i)| doc.block(i.block).unwrap().bounds_of(i.set).size())
            .collect()
    };
    assert_eq!(sizes(&twin), sizes(&plain));
    assert!(sizes(&twin).iter().any(|s| close(s.x, 700.0)));
    let args = json!({ "op": "place", "block": "tb", "library": "Desk", "at": [0, 0] });
    let e = plain.call("blocks", &args).json["error"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(e.contains("not both"), "{e}");
}

/// The furnished sample plans have nothing in the wrong place, replay call for call, and
/// are one undo step.
#[test]
fn the_furnished_plans_are_clean() {
    for (units, script) in [
        ("mm", include_str!("plans/cottage.txt")),
        ("mm", include_str!("plans/office.txt")),
        ("ft-in", include_str!("plans/apartment.txt")),
    ] {
        let mut s = Session::new();
        ok(&mut s, "new_drawing", json!({ "units": units }));
        let out = s.call("run_script", &json!({ "script": script, "explain": true }));
        assert!(!out.is_error, "{}", out.json);
        assert_eq!(warnings(&out.json), Vec::<String>::new(), "{units}");
        assert_eq!(s.editor.history.undo_depth(), 1);
        let mut again = Session::new();
        ok(&mut again, "new_drawing", json!({ "units": units }));
        let b = again.call("batch", &json!({ "calls": out.json["calls"] }));
        assert!(!b.is_error, "{}", b.json);
        // (The same geometry, walls and copies under the same ids. A size that already
        // follows from shared walls is tried and dropped, so relations' ids can differ.)
        let (x, y) = (&s.editor.doc, &again.editor.doc);
        assert!(x.iter().eq(y.iter()));
        assert!(x.walls().eq(y.walls()));
        assert!(x.openings().eq(y.openings()));
        assert!(x.instances().eq(y.instances()));
        let relations = |d: &drift_core::Document| -> Vec<drift_core::Constraint> {
            d.constraints().map(|(_, c)| *c).collect()
        };
        assert_eq!(relations(x), relations(y));
        assert_eq!(x.constraint_count(), y.constraint_count());
    }
}

/// The guide's lines for furniture.
#[test]
fn the_documented_furniture_runs() {
    let v = run(
        &mut Session::new(),
        "room bed 4 m x 4 m at 0,0 walls 200 fixed\nroom bath 2 m x 3 m at 10 m,0 walls 200 fixed\n\
         room kitchen 4 m x 4 m at 20 m,0 walls 200 fixed\nroom dining 4 m x 4 m at 30 m,0 walls 200 fixed\n\
         place queen \"Bed Queen\" against bed.north\nplace n1 \"Nightstand\" right of queen\n\
         place wc \"Toilet\" against bath.east offset 450 from bath.se\n\
         place sink \"Sink base double door\" against kitchen.south centred\nplace dw \"Dishwasher\" right of sink\n\
         place base \"Base cabinet single door\" right of dw with Width = 18 in, Swing = 45\n\
         place t1 \"Dining table 6 seats\" in dining\nplace sofa \"Sofa\" at 2 m,-3 m angle 90",
    );
    assert_eq!(warnings(&v), Vec::<String>::new());
    assert_eq!(v["from_library"]["queen"], "Bed – Queen");
}

/// `scale` is written as on a drawing, and comes before the text it sizes.
#[test]
fn a_script_sets_the_drawings_scale() {
    for (line, n) in [
        ("scale 1:50", 50.0),
        ("scale 1/4\" = 1'-0\"", 48.0),
        ("scale 1\" = 20'", 240.0),
        ("scale 100", 100.0),
    ] {
        let mut s = Session::new();
        let v = run(
            &mut s,
            &format!("{line}\nroom r 4 m x 3 m at 0,0 walls 200\nlabel r \"R\""),
        );
        let doc = &s.editor.doc;
        assert_eq!(doc.draft_style().scale, n, "{line}");
        assert!(
            close(doc.texts().next().unwrap().1.height, 3.5 * n),
            "{line}"
        );
        assert!(v.get("notes").is_none(), "{v}");
        s.editor.undo();
        assert_eq!(s.editor.doc.draft_style().scale, 1.0, "one undo step");
    }
    for (script, why) in [
        ("scale", "expected a scale"),
        ("scale big", "Not a scale"),
        ("scale 0", "more than zero"),
        (
            "rect r 4 m x 3 m at 0,0\nlabel r \"R\"\nscale 1:50",
            "goes first",
        ),
        (
            "line l from 0,0 to 600,0\ndim l = 600\nscale 1:50",
            "line 1 draws already",
        ),
        ("scale 1:50 on Walls", "not a layer's"),
    ] {
        let mut s = Session::new();
        let e = run_err(&mut s, script);
        assert!(e["error"].as_str().unwrap().contains(why), "{script}: {e}");
    }
    let mut s = Session::new();
    let v = run(&mut s, "line l from 0,0 to 4 m,0");
    let line = id(&v, "l");
    run(
        &mut s,
        &format!("use {line} as base\nscale 1:20\nhorizontal base"),
    );
    assert_eq!(s.editor.doc.draft_style().scale, 20.0);
    // What draws nothing may come before it.
    let mut s = Session::new();
    run(
        &mut s,
        "let W = 4 m\nlayer Walls\non Walls\nscale 1:50\nrect r W x 3 m at 0,0",
    );
    assert_eq!(s.editor.doc.draft_style().scale, 50.0);
}

/// A new drawing gets the scale that suits what a script draws, if it sets none and has
/// text or dimensions; a drawing with something in it keeps its own.
#[test]
fn a_new_drawing_gets_a_scale_that_suits() {
    let plan = "room r 9 m x 8 m at 0,0 walls 200 fixed\nlabel r \"R\"";
    let mut s = Session::new();
    let v = ok(
        &mut s,
        "run_script",
        json!({ "script": plan, "explain": true }),
    );
    assert_eq!(v["scale"], "1:50", "{v}");
    assert!(
        v["notes"][0].to_string().contains("no `scale` was given"),
        "{v}"
    );
    assert!(close(s.editor.doc.texts().next().unwrap().1.height, 175.0));
    assert_eq!(s.editor.history.undo_depth(), 1);
    let mut replay = Session::new();
    ok(&mut replay, "batch", json!({ "calls": v["calls"] }));
    assert_eq!(replay.editor.doc.draft_style().scale, 50.0);
    assert_eq!(
        replay.editor.doc.texts().next().unwrap().1,
        s.editor.doc.texts().next().unwrap().1
    );

    // As it is without text, when it is small, and when it is told.
    for (script, n) in [
        ("rect r about 9 m x 8 m at 0,0", 1.0),
        ("line l from 0,0 to 9 m,0", 1.0),
        // Its sizes are dimensions; and a page may be either way up.
        ("room r 9 m x 8 m at 0,0 walls 200 fixed", 50.0),
        ("rect r 8 m x 12 m at 0,0", 50.0),
        ("rect r 12 m x 8 m at 0,0", 50.0),
        ("circle c r 4 m at 0,0", 50.0),
        ("text \"A\" at 0,0\ntext \"B\" at 12 m,8 m", 50.0),
        ("rect r 100 x 60 at 0,0\ndim r.south ref", 1.0),
    ] {
        let mut s = Session::new();
        run(&mut s, script);
        assert_eq!(s.editor.doc.draft_style().scale, n, "{script}");
    }
    let mut s = Session::new();
    ok(&mut s, "new_drawing", json!({ "scale": 100 }));
    run(&mut s, plan);
    assert_eq!(s.editor.doc.draft_style().scale, 100.0);
    let mut s = Session::new();
    ok(&mut s, "new_drawing", json!({ "units": "ft-in" }));
    let v = run(&mut s, "room r 28' x 20' at 0,0 walls 6\"\nlabel r \"R\"");
    assert_eq!(v["scale"], "1/4\" = 1'-0\"");

    // Anything in the drawing counts, not only curves.
    let text = ("add_text", json!({ "text": "T", "at": [0, 0] }));
    let bed = (
        "blocks",
        json!({ "op": "place", "library": "Bed Queen", "at": [0, 0] }),
    );
    for (tool, args) in [text, bed] {
        let mut s = Session::new();
        ok(&mut s, tool, args);
        let v = run(&mut s, plan);
        assert_eq!(s.editor.doc.draft_style().scale, 1.0, "{tool}");
        assert!(v.get("notes").is_none(), "{v}");
        assert!(warnings(&v)[0].contains("is at 1:1, so text"), "{v}");
    }
    let mut s = Session::new();
    let traced = drift_core::Underlay::new("p", "p.pdf", Vec::new());
    s.editor.doc.begin();
    s.editor.doc.add_underlay(traced);
    s.editor.commit("Underlay");
    run(&mut s, plan);
    assert_eq!(s.editor.doc.draft_style().scale, 1.0);

    let mut s = Session::new();
    s.editor.doc.begin();
    s.editor.doc.add_sheet(drift_core::Sheet::new("Sheet 1"));
    s.editor.commit("Sheet");
    run(&mut s, plan);
    assert_eq!(s.editor.doc.draft_style().scale, 1.0);

    // A plan that outgrows the scale its first room was given says so.
    let mut s = Session::new();
    let v = run(&mut s, "room bed 3 m x 3 m at 0,0 walls 200 fixed");
    assert_eq!(v["scale"], "1:20");
    let v = run(
        &mut s,
        "room hall 9 m x 7 m at 5 m,0 walls 200\nlabel hall \"HALL\"",
    );
    assert_eq!(v["scale"], "1:20");
    assert!(warnings(&v)[0].contains("is at 1:20, so text"), "{v}");

    // A drawing with something in it is only told.
    let mut s = Session::new();
    run(&mut s, "scale 1:1\nroom r 9 m x 8 m at 0,0 walls 200 fixed");
    let v = run(&mut s, "text \"A\" at 1 m,1 m");
    assert_eq!(s.editor.doc.draft_style().scale, 1.0);
    assert!(warnings(&v)[0].contains("`scale 1:50` first"), "{v}");
    let v = run(&mut s, "scale 1:50\ntext \"B\" at 1 m,2 m");
    assert!(
        v["notes"][0].to_string().contains("the whole drawing"),
        "{v}"
    );

    // A dry run keeps nothing, and a script that fails changes nothing.
    let mut s = Session::new();
    ok(
        &mut s,
        "run_script",
        json!({ "script": plan, "check": true }),
    );
    assert!(s.editor.doc.is_empty() && s.editor.doc.draft_style().scale == 1.0);
    run_err(&mut s, &format!("{plan}\nequal r.south r.west"));
    assert!(s.editor.doc.is_empty() && s.editor.doc.draft_style().scale == 1.0);
}

/// `on` puts openings on a layer as it does all else; without it they are on their wall's.
#[test]
fn openings_go_on_the_layer_said() {
    let mut s = Session::new();
    let v = run(
        &mut s,
        "layer Walls\nlayer Doors\nlayer Glass\non Walls\nroom den 5 m x 4 m at 0,0 walls 200 fixed\n\
         door a 900 in den.south centred\ndoor b 900 in den.east centred on Doors\n\
         window c 900 in den.west centred\non Glass\nwindow d 900 in den.north centred",
    );
    let doc = &s.editor.doc;
    let named = |n: &str| doc.layers().find(|(_, l)| l.name == n).unwrap().0;
    let on = |n: &str| opening(&s, &v, n).layer;
    assert_eq!((on("a"), on("c")), (None, None));
    assert_eq!(
        (on("b"), on("d")),
        (Some(named("Doors")), Some(named("Glass")))
    );
    // Its symbol is there; the cut's jambs are the wall's.
    let made = &opening(&s, &v, "b").made;
    assert!(!made.curves.is_empty());
    assert!(
        made.curves
            .values()
            .all(|e| doc.layer_of(*e).name == "Doors")
    );
    assert!(doc.walls().all(|(_, w)| w.layer == named("Walls")));
    let mut s = Session::new();
    let v = run(
        &mut s,
        "room den 5 m x 4 m at 0,0 walls 200 fixed\ndoor a 900 in den.south centred",
    );
    assert_eq!(opening(&s, &v, "a").layer, None);
}

/// The extent of the text that says `text`.
fn text_extent(s: &Session, text: &str) -> drift_core::Bounds {
    let (id, _) = s.editor.doc.texts().find(|(_, t)| t.text == text).unwrap();
    crate::agent::clear_spot::text_bounds(&s.editor, id).unwrap()
}

fn apart(a: &drift_core::Bounds, b: &drift_core::Bounds) -> bool {
    a.max.x < b.min.x || b.max.x < a.min.x || a.max.y < b.min.y || b.max.y < a.min.y
}

/// The sample plans' labels are each on nothing.
#[test]
fn the_sample_plans_labels_cover_nothing() {
    for (units, script) in [
        ("mm", include_str!("plans/cottage.txt")),
        ("mm", include_str!("plans/office.txt")),
        ("ft-in", include_str!("plans/apartment.txt")),
    ] {
        let mut s = Session::new();
        ok(&mut s, "new_drawing", json!({ "units": units }));
        let v = run(&mut s, script);
        assert_eq!(warnings(&v), Vec::<String>::new());
        let doc = &s.editor.doc;
        let labels: Vec<_> = doc
            .texts()
            .map(|(_, t)| (&t.text, text_extent(&s, &t.text)))
            .collect();
        assert!(labels.len() >= 4);
        for (i, (name, at)) in labels.iter().enumerate() {
            for (id, _) in doc.instances() {
                assert!(apart(at, &s.editor.instance_bounds(id)), "{name} on {id}");
            }
            for (_, o) in doc.openings() {
                for c in o.made.curves.values() {
                    let b = doc.shape(*c).unwrap().bounds();
                    assert!(apart(at, &b), "{name} in a door");
                }
            }
            for (other, b) in &labels[i + 1..] {
                assert!(apart(at, b), "{name} on {other}");
            }
        }
    }
}

/// A label keeps clear of what is drawn after it, and is in the middle where it can be.
#[test]
fn a_room_label_finds_a_clear_spot() {
    let v2 = drift_core::DVec2::new;
    let room = "scale 1:50\nroom den 5 m x 4 m at 0,0 walls 200 fixed\n";
    let bed = "place b \"Bed 160 x 200 cm\" at 2.5 m,3 m\n";
    let label = "label den \"DEN\"\n";
    let at = |script: String| {
        let mut s = Session::new();
        let v = run(&mut s, &script);
        assert_eq!(warnings(&v), Vec::<String>::new());
        text_extent(&s, "DEN")
    };
    let alone = at(format!("{room}{label}"));
    assert!(
        alone.center().distance(v2(2500.0, 2000.0)) < 1e-6,
        "{alone:?}"
    );
    let first = at(format!("{room}{label}{bed}"));
    assert_eq!(
        first,
        at(format!("{room}{bed}{label}")),
        "wherever its line is"
    );
    let on_bed = drift_core::Bounds {
        min: v2(1700.0, 950.0),
        max: v2(3300.0, 3000.0),
    };
    assert!(apart(&first, &on_bed), "{first:?}");
    assert!(first.min.x > 0.0 && first.max.x < 5000.0);
    let told = at(format!("{room}{bed}label den \"DEN\" centred"));
    assert_eq!(told, alone);
    // Of a line, another text, and a shape that is no room.
    let line = at(format!("{room}{label}line l from 0,2 m to 5 m,2 m"));
    assert!(line.min.y > 2000.0 || line.max.y < 2000.0, "{line:?}");
    let mut s = Session::new();
    run(
        &mut s,
        &format!(
            "{room}{label}label den \"SNUG\"\nrect r 2 m x 1 m at 9 m,0\n\
             circle c r 200 at 10 m,500\nlabel r \"R\""
        ),
    );
    assert!(apart(&text_extent(&s, "DEN"), &text_extent(&s, "SNUG")));
    let r = text_extent(&s, "R").center();
    assert!(r.distance(v2(10000.0, 500.0)) < 1e-6, "{r}");
}

/// In a room walls divide, its label is in the larger part, though the room's middle isn't.
#[test]
fn a_room_label_is_in_the_largest_part() {
    let mut s = Session::new();
    run(
        &mut s,
        "scale 1:50\nroom den 8 m x 3 m at 0,0 walls 200 fixed\nlabel den \"DEN\"\n\
         wall p from 4.3 m,-100 to 4.3 m,3.1 m thick 100\ndoor d 900 in p.left centred",
    );
    let at = text_extent(&s, "DEN");
    assert!(at.max.x < 4250.0 && at.center().x > 1500.0, "{at:?}");
}

/// Where nowhere is clear, a label is where it covers least, and the result says so.
#[test]
fn a_room_label_with_no_clear_spot_is_warned_of() {
    let mut s = Session::new();
    let v = run(
        &mut s,
        "scale 1:50\nroom wc 1.6 m x 2.1 m at 0,0 walls 200 fixed\nlabel wc \"WC\"\n\
         place b \"Bed 140 x 200 cm\" at 800,2050",
    );
    let list = v["warnings"].as_array().unwrap();
    let w = list
        .iter()
        .find(|w| w["warning"].to_string().contains("no clear spot in wc"))
        .unwrap_or_else(|| panic!("{v}"));
    assert_eq!(w["line"], 3);
    let at = text_extent(&s, "WC").center();
    assert!(
        at.x > 0.0 && at.x < 1600.0 && at.y > 0.0 && at.y < 2100.0,
        "{at}"
    );
}

/// Labels go on the layer their own line says, are one undo step with the rest, and replay.
#[test]
fn room_labels_keep_their_layer_and_replay() {
    let script = "scale 1:50\nlayer Names\nlayer Things\nroom a 4 m x 4 m at 0,0 walls 200 fixed\n\
                  on Names\nlabel a \"A\"\non Things\nroom b 3 m x 4 m right of a walls 200\n\
                  label b \"B\" on Names\nplace t \"Table lamp\" in a";
    let mut s = Session::new();
    let v = ok(
        &mut s,
        "run_script",
        json!({ "script": script, "explain": true }),
    );
    let doc = &s.editor.doc;
    let names = doc.layers().find(|(_, l)| l.name == "Names").unwrap().0;
    assert_eq!(doc.texts().filter(|(_, t)| t.layer == names).count(), 2);
    assert_eq!(doc.layer(doc.current_layer()).unwrap().name, "Things");
    let mut twin = Session::new();
    ok(&mut twin, "batch", json!({ "calls": v["calls"] }));
    let texts = |s: &Session| -> Vec<_> { s.editor.doc.texts().map(|(_, t)| t.clone()).collect() };
    assert_eq!(texts(&s), texts(&twin));
    s.editor.undo();
    assert!(s.editor.doc.is_empty() && s.editor.doc.texts().next().is_none());
}

/// A room full of lines still gets its label.
#[test]
fn a_room_full_of_lines_has_a_label() {
    let mut script =
        String::from("scale 1:50\nroom den 8 m x 6 m at 0,0 walls 200 fixed\nlabel den \"DEN\"\n");
    for i in 1..150 {
        let x = i * 53;
        script += &format!("line line{i} from {x},10 to {x},5990\n");
    }
    let mut s = Session::new();
    let v = run(&mut s, &script);
    assert!(warnings(&v)[0].contains("no clear spot"), "{v}");
}

/// Where the label `DEN` goes in a script, and its warnings.
fn den(script: &str) -> (Session, drift_core::Bounds, Vec<String>) {
    let mut s = Session::new();
    let v = run(&mut s, &format!("scale 1:50\n{script}"));
    let at = text_extent(&s, "DEN");
    (s, at, warnings(&v))
}

/// A trimmed room's label is in what is left of it.
#[test]
fn a_trimmed_rooms_label_is_in_what_is_left() {
    let room = "room k 5 m x 4 m at 20 m,10 m\nrect r 3 m x 3 m at 23 m,12 m\n";
    for (lines, min, max) in [
        // Left: the corner both share.
        (
            "label k \"DEN\"\ntrim k outside r",
            [23e3, 12e3],
            [25e3, 14e3],
        ),
        (
            "trim k outside r\nlabel k \"DEN\"",
            [23e3, 12e3],
            [25e3, 14e3],
        ),
        // Left: all but it.
        (
            "label k \"DEN\"\ntrim k inside r",
            [20e3, 10e3],
            [23e3, 14e3],
        ),
    ] {
        let (_, at, said) = den(&format!("{room}{lines}"));
        assert!(
            at.min.x > min[0] && at.min.y > min[1] && at.max.x < max[0] && at.max.y < max[1],
            "{lines}: {at:?}"
        );
        assert!(said.is_empty(), "{said:?}");
    }
}

/// A room made into a block still has its label in its middle, and no warning.
#[test]
fn a_room_made_a_block_keeps_its_label_in_its_middle() {
    let (_, at, said) = den("room k 5 m x 4 m at 0,0\nlabel k \"DEN\"\nblock b of k");
    let middle = drift_core::DVec2::new(2500.0, 2000.0);
    assert!(at.center().distance(middle) < 1e-6, "{at:?}");
    assert!(said.is_empty(), "{said:?}");
}

/// What is drawn by hand and closed is as solid as furniture; a line round the room isn't.
#[test]
fn a_room_label_is_not_in_a_shape_drawn_by_hand() {
    for shape in [
        "rect island 2 m x 1 m at 1.5 m,1.5 m",
        "circle island r 800 at 2.5 m,2 m",
        "polyline island (1.5 m,1.2 m) (3.5 m,1.2 m) (2.5 m,3 m) closed",
    ] {
        let (s, at, said) = den(&format!(
            "room k 5 m x 4 m at 0,0 walls 200 fixed\nlabel k \"DEN\"\n{shape}"
        ));
        let made = s.editor.doc.generated_entities();
        let island: drift_core::Bounds = (s.editor.doc.iter())
            .filter(|(id, e)| !e.kind.is_point() && !made.contains(id))
            .filter(|(_, e)| e.style == drift_core::LineKind::Solid)
            .filter_map(|(id, _)| Some(s.editor.doc.shape(id)?.bounds()))
            .reduce(drift_core::Bounds::union)
            .unwrap();
        assert!(!at.center().cmpeq(island.center()).all());
        // (A triangle leaves room beside it inside its box.)
        if !shape.starts_with("polyline") {
            assert!(apart(&at, &island), "{shape}: {at:?}");
        }
        assert!(said.is_empty(), "{shape}: {said:?}");
    }
    let (_, at, _) =
        den("room k 5 m x 4 m at 0,0\nlabel k \"DEN\"\nrect round 7 m x 6 m at -1 m,-1 m");
    assert!((at.center().x - 2500.0).abs() < 1e-6, "{at:?}");
}

/// Walls divide a room wherever they are, but for those that aren't shown.
#[test]
fn a_partition_divides_a_room_wherever_it_is() {
    for (wide, x) in [(3200, 1250), (3200, 1260), (8000, 4125), (8000, 4300)] {
        let (_, at, _) = den(&format!(
            "room k {wide} x 3 m at 0,0 walls 200 fixed\nlabel k \"DEN\"\n\
             wall p from {x},-100 to {x},3.1 m thick 100"
        ));
        let (wide, x) = (f64::from(wide), f64::from(x));
        let middle = if x > wide / 2.0 {
            (x - 50.0) / 2.0
        } else {
            (x + 50.0 + wide) / 2.0
        };
        assert!(
            (at.center().x - middle).abs() < wide / 32.0,
            "{x} of {wide}: {at:?}"
        );
    }
    let (_, at, _) = den(
        "layer Old hidden\nroom k 5 m x 3 m at 0,0 walls 200 fixed\nlabel k \"DEN\"\n\
         wall p from 2.5 m,1 m to 2.5 m,2 m thick 100 on Old",
    );
    assert!((at.center().x - 2500.0).abs() < 1e-6, "{at:?}");
}

/// A name too long for its room is set on more lines, and where that won't do either it is
/// in the middle, with a warning.
#[test]
fn a_long_name_is_set_on_more_lines() {
    let script = |name: &str| {
        let mut s = Session::new();
        let v = run(
            &mut s,
            &format!("scale 1:50\nroom k 1.2 m x 1.6 m at 0,0 walls 100 fixed\nlabel k \"{name}\""),
        );
        let (id, t) = s.editor.doc.texts().next().unwrap();
        let at = crate::agent::clear_spot::text_bounds(&s.editor, id).unwrap();
        (t.text.clone(), at, warnings(&v))
    };
    let (text, at, said) = script("POWDER ROOM");
    assert_eq!(text, "POWDER\nROOM");
    assert!(
        at.min.x > 0.0 && at.max.x < 1200.0 && said.is_empty(),
        "{at:?} {said:?}"
    );
    let (text, at, said) = script("CONSERVATORY");
    assert_eq!(text, "CONSERVATORY");
    assert!((at.center().x - 600.0).abs() < 1.0, "{at:?}");
    assert!(said[0].contains("a shorter name"), "{said:?}");
}

/// A clear band narrower than the first places tried are apart is still found.
#[test]
fn a_label_finds_a_narrow_band_in_a_large_room() {
    let mut script =
        String::from("scale 1:100\nroom k 40 m x 20 m at 0,0 walls 200 fixed\nlabel k \"HALL\"\n");
    for y in 1..20 {
        script += &format!("line line{y} from 100,{y} m to 39.9 m,{y} m\n");
    }
    let mut s = Session::new();
    let v = run(&mut s, &script);
    assert_eq!(warnings(&v), Vec::<String>::new());
    let at = text_extent(&s, "HALL");
    assert_eq!((at.min.y / 1000.0).floor(), (at.max.y / 1000.0).floor());
}

fn layer_name(s: &Session, l: drift_core::LayerId) -> String {
    s.editor.doc.layer(l).unwrap().name.clone()
}

/// `layers plan` makes a plan's layers and puts each thing on its own.
#[test]
fn a_plans_things_go_on_its_layers() {
    let plan = "room den 6 m x 5 m at 0,0 walls 200 fixed";
    let script = |aia: &str| {
        format!(
            "scale 1:50\nlayers plan{aia}\n{plan}\ndoor d 900 in den.south centred\n\
             window w 1200 in den.north centred\nopening o 1 m in den.east centred\n\
             label den \"DEN\"\ntext \"NOTE\" at 0,-2 m\nline l from 9 m,0 to 9 m,5 m\n\
             place wc \"Toilet\" against den.west offset 300 from den.sw\n\
             place base \"Base cabinet single door\" at 9 m,9 m\nplace oven \"Range 4 burners\" at 11 m,9 m\n\
             place bed \"Bed 160 x 200 cm\" at 13 m,9 m\nplace lamp \"Pendant\" at 15 m,9 m\n\
             place dry \"Dryer\" at 17 m,9 m\nplace basin \"Utility sink\" at 19 m,9 m"
        )
    };
    for (aia, names) in [
        (
            "",
            [
                "Walls",
                "Doors",
                "Windows",
                "Text",
                "Text",
                "Fixtures",
                "Fixtures",
                "Fixtures",
                "Furniture",
                "Lighting",
                "Fixtures",
                "Fixtures",
            ],
        ),
        (
            " aia",
            [
                "A-WALL",
                "A-DOOR",
                "A-GLAZ",
                "A-FLOR-IDEN",
                "A-ANNO-NOTE",
                "P-FIXT",
                "A-FLOR-CASE",
                "A-FLOR-APPL",
                "A-FURN",
                "E-LITE",
                "A-FLOR-APPL",
                "P-FIXT",
            ],
        ),
    ] {
        let mut s = Session::new();
        let first = layer_name(&s, s.editor.doc.current_layer());
        let v = run(&mut s, &script(aia));
        let doc = &s.editor.doc;
        let text = |t: &str| doc.texts().find(|(_, x)| x.text == t).unwrap().1.layer;
        let got = [
            doc.wall(wall(&s, &v, "den.walls")).unwrap().layer,
            opening(&s, &v, "d").layer.unwrap(),
            opening(&s, &v, "w").layer.unwrap(),
            text("DEN"),
            text("NOTE"),
            copy(&s, &v, "wc").layer,
            copy(&s, &v, "base").layer,
            copy(&s, &v, "oven").layer,
            copy(&s, &v, "bed").layer,
            copy(&s, &v, "lamp").layer,
            copy(&s, &v, "dry").layer,
            copy(&s, &v, "basin").layer,
        ];
        assert_eq!(got.map(|l| layer_name(&s, l)), names);
        // Other things, and what is current, are where they were.
        assert_eq!(opening(&s, &v, "o").layer, None);
        assert_eq!(layer_name(&s, doc.current_layer()), first);
        let line = drift_core::EntityId(id(&v, "l")[1..].parse().unwrap());
        assert_eq!(doc.layer_of(line).name, first);
        // Walls are heaviest.
        let weight = |l| doc.layer(l).unwrap().weight;
        assert_eq!(weight(got[0]), drift_core::LineWeight(50));
        assert!(got[1..].iter().all(|l| weight(*l) < weight(got[0])));
        assert_eq!(s.editor.history.undo_depth(), 1);
        // Said again, it makes nothing.
        let layers = doc.layers().count();
        run(&mut s, &format!("layers plan{aia}"));
        assert_eq!(s.editor.doc.layers().count(), layers);
    }
}

/// `on` still says where things go, for a line or from there on, until `layers plan` again.
#[test]
fn on_wins_over_a_plans_layers() {
    let mut s = Session::new();
    let v = run(
        &mut s,
        "layer Mine\nlayers plan\nroom den 6 m x 5 m at 0,0 walls 200 fixed\n\
         door a 900 in den.south centred on Mine\ndoor b 900 in den.north centred\non Mine\n\
         window c 900 in den.west centred\nplace t \"Stool\" at 1 m,1 m\nlayers plan\n\
         place u \"Stool\" at 3 m,3 m",
    );
    let on = |l: drift_core::LayerId| layer_name(&s, l);
    assert_eq!(on(opening(&s, &v, "a").layer.unwrap()), "Mine");
    assert_eq!(on(opening(&s, &v, "b").layer.unwrap()), "Doors");
    assert_eq!(on(opening(&s, &v, "c").layer.unwrap()), "Mine");
    assert_eq!(on(copy(&s, &v, "t").layer), "Mine");
    assert_eq!(on(copy(&s, &v, "u").layer), "Furniture");
}

/// Layers the drawing has are left as they are, and used.
#[test]
fn a_plans_layers_leave_the_drawings_own_alone() {
    let mut s = Session::new();
    run(
        &mut s,
        "layer walls color #aa0000 weight 0.13\nlayer Furniture hidden\nlayer Doors locked",
    );
    let had: Vec<_> = (s.editor.doc.layers())
        .map(|(id, l)| (id, l.clone()))
        .collect();
    let v = run(
        &mut s,
        "layers plan\nroom den 6 m x 5 m at 0,0 walls 200 fixed\nplace t \"Stool\" at 1 m,1 m",
    );
    for (id, l) in &had {
        assert_eq!(s.editor.doc.layer(*id), Some(l));
    }
    assert_eq!(s.editor.doc.layers().count(), had.len() + 4);
    let w = s.editor.doc.wall(wall(&s, &v, "den.walls")).unwrap();
    assert_eq!(layer_name(&s, w.layer), "walls");
    let notes = v["notes"].to_string();
    assert!(
        notes.contains("Furniture is hidden") && notes.contains("Doors is locked"),
        "{notes}"
    );
}

/// A plan's wall that joins one on another layer goes on that one's, so the two are one
/// outline; one that doesn't is on the plan's.
#[test]
fn a_plans_wall_goes_with_the_one_it_joins() {
    let mut s = Session::new();
    let old = run(
        &mut s,
        "scale 1:50\nroom old 4 m x 4 m at 0,0 walls 200 fixed",
    );
    let base = s
        .editor
        .doc
        .wall(wall(&s, &old, "old.walls"))
        .unwrap()
        .layer;
    let fills = s.editor.doc.fills().count();
    let v = run(
        &mut s,
        "layers plan\nwall p from 2 m,0 to 2 m,4 m thick 100\nwall q from 2 m,2 m to 4 m,2 m thick 100\n\
         room far 3 m x 3 m at 9 m,0 walls 200 fixed",
    );
    let doc = &s.editor.doc;
    let on = |name: &str| doc.wall(wall(&s, &v, name)).unwrap().layer;
    assert_eq!((on("p"), on("q")), (base, base));
    assert_eq!(layer_name(&s, on("far.walls")), "Walls");
    // (One area of wall with the old ones, and one for the room apart.)
    assert_eq!(doc.fills().count(), fills + 1);
    assert_eq!(v["notes"].as_array().unwrap().len(), 2, "{v}");
    assert!(
        v["notes"][0]["note"]
            .to_string()
            .contains("no line parts the two")
    );
}

/// How `layers plan` is written, and that it replays.
#[test]
fn layers_plan_says_how_it_is_written() {
    for (script, why) in [
        ("layers", "expected `plan`"),
        ("layers Walls", "expected `plan`"),
        ("layers plan metric", "unexpected"),
        ("layer plan", "`layers plan`"),
        ("layers plan on Walls", "goes on none"),
    ] {
        let mut s = Session::new();
        let e = run_err(&mut s, script);
        assert!(e["error"].to_string().contains(why), "{script}: {e}");
    }
    let mut s = Session::new();
    run(&mut s, "layer \"plan\"");
    assert!(s.editor.doc.layers().any(|(_, l)| l.name == "plan"));
    let script = include_str!("plans/cottage.txt");
    assert!(script.contains("layers plan"));
    let mut s = Session::new();
    let v = ok(
        &mut s,
        "run_script",
        json!({ "script": script, "explain": true }),
    );
    let mut twin = Session::new();
    ok(&mut twin, "batch", json!({ "calls": v["calls"] }));
    let on = |s: &Session| -> Vec<_> {
        let doc = &s.editor.doc;
        doc.layers()
            .map(|(id, l)| {
                (
                    id,
                    l.clone(),
                    (
                        doc.instances().filter(|(_, i)| i.layer == id).count(),
                        doc.walls().filter(|(_, w)| w.layer == id).count(),
                    ),
                )
            })
            .collect()
    };
    assert_eq!(on(&s), on(&twin));
}

/// Layers called what ids look like aren't taken for the layers with those ids.
#[test]
fn a_plans_layers_are_told_from_ones_named_like_ids() {
    let mut s = Session::new();
    run(&mut s, "layer L0\nlayer L2\nlayer L4\nlayer L6");
    let first = s.editor.doc.current_layer();
    let v = run(
        &mut s,
        "layers plan\nroom a 4 m x 4 m at 0,0 walls 200 fixed\ndoor d 900 in a.south centred\n\
         label a \"A\"\nline l from 9 m,0 to 9 m,5 m",
    );
    let doc = &s.editor.doc;
    let on = |l: drift_core::LayerId| layer_name(&s, l);
    assert_eq!(
        on(doc.wall(wall(&s, &v, "a.walls")).unwrap().layer),
        "Walls"
    );
    assert_eq!(on(opening(&s, &v, "d").layer.unwrap()), "Doors");
    assert_eq!(on(doc.texts().next().unwrap().1.layer), "Text");
    assert_eq!(doc.current_layer(), first);
    let line = drift_core::EntityId(id(&v, "l")[1..].parse().unwrap());
    assert_eq!(doc.get(line).unwrap().layer, first);
}

/// Walls that cross, meet part way or pass over an old wall's end are one with it.
#[test]
fn a_plans_wall_goes_with_one_it_crosses() {
    for new in [
        "wall p from -2 m,2 m to 6 m,2 m thick 100",
        "room p 4 m x 4 m at 2 m,2 m walls 200",
        "wall p from 4 m,1 m to 8 m,1 m thick 100",
    ] {
        let mut s = Session::new();
        let old = run(
            &mut s,
            "scale 1:50\nroom old 4 m x 4 m at 0,0 walls 200 fixed",
        );
        let base = s
            .editor
            .doc
            .wall(wall(&s, &old, "old.walls"))
            .unwrap()
            .layer;
        let v = run(&mut s, &format!("layers plan\n{new}"));
        let doc = &s.editor.doc;
        assert!(doc.walls().all(|(_, w)| w.layer == base), "{new}: {v}");
        assert_eq!(doc.fills().count(), 1, "{new}");
        assert!(v["notes"].to_string().contains("no line"), "{new}: {v}");
    }
    // Over an old wall's free end.
    let mut s = Session::new();
    run(&mut s, "scale 1:50\nwall old from 0,0 to 0,3 m thick 100");
    let v = run(
        &mut s,
        "layers plan\nwall p from -2 m,3 m to 2 m,3 m thick 100",
    );
    let layers: std::collections::BTreeSet<_> =
        s.editor.doc.walls().map(|(_, w)| w.layer).collect();
    assert_eq!(layers.len(), 1, "{v}");
    // One that touches nothing is on the plan's, with nothing said.
    let v = run(
        &mut s,
        "layers plan\nwall p from 9 m,0 to 9 m,3 m thick 100",
    );
    let on = s.editor.doc.wall(wall(&s, &v, "p")).unwrap().layer;
    assert_eq!(layer_name(&s, on), "Walls");
    assert!(v.get("notes").is_none(), "{v}");
}

/// Nothing new goes on a locked layer, and the result says what that parts or stops.
#[test]
fn a_plans_walls_and_locked_layers() {
    let mut s = Session::new();
    run(
        &mut s,
        "scale 1:50\nlayer Ex\non Ex\nroom old 4 m x 4 m at 0,0 walls 200 fixed\nlayer Ex locked",
    );
    let v = run(
        &mut s,
        "layers plan\nwall q from 4 m,1 m to 8 m,1 m thick 100 length 5 m",
    );
    let on = s.editor.doc.wall(wall(&s, &v, "q")).unwrap().layer;
    assert_eq!(layer_name(&s, on), "Walls");
    let notes = v["notes"].to_string();
    assert!(
        notes.contains("a line parts it from w1, on the layer Ex (locked)"),
        "{notes}"
    );

    let mut s = Session::new();
    run(&mut s, "layer Walls locked");
    let e = run_err(
        &mut s,
        "layers plan\nroom a 4 m x 4 m at 0,0 walls 200 fixed",
    );
    let text = e["error"].as_str().unwrap();
    assert!(text.contains("the layer Walls is locked"), "{text}");
    assert_eq!(e["line"], 2);

    let mut s = Session::new();
    run(
        &mut s,
        "scale 1:50\nlayer Ex\non Ex\nroom old 4 m x 4 m at 0,0 walls 200 fixed\nlayer Ex hidden",
    );
    let v = run(
        &mut s,
        "layers plan\nwall q from 4 m,1 m to 8 m,1 m thick 100",
    );
    assert!(v["notes"].to_string().contains("Ex (hidden)"), "{v}");
}

/// A wall joining two on different layers goes with one, and the result says which it is
/// parted from; a wall carried on for a room stays on its own layer.
#[test]
fn a_plans_walls_between_layers_say_what_is_parted() {
    let mut s = Session::new();
    run(
        &mut s,
        "scale 1:50\nlayer A\nlayer B\nwall a from 0,0 to 0,4 m thick 100 on A\n\
         wall b from 5 m,0 to 5 m,4 m thick 100 on B",
    );
    let v = run(
        &mut s,
        "layers plan\nwall c from 0,2 m to 5 m,2 m thick 100",
    );
    let on = s.editor.doc.wall(wall(&s, &v, "c")).unwrap().layer;
    assert_eq!(layer_name(&s, on), "A");
    let notes = v["notes"].to_string();
    assert!(
        notes.contains("a line parts it from w2, on the layer B"),
        "{notes}"
    );

    let mut s = Session::new();
    run(
        &mut s,
        "scale 1:50\nlayer Mine\nlayers plan\nroom a 4 m x 3 m at 0,0 walls 200 fixed on Mine\n\
         room b 3 m x 6 m right of a walls 200",
    );
    let doc = &s.editor.doc;
    // a's own ring, and its east wall carried on past it, which runs up x = 4 m to 4.2 m.
    let carried = doc.walls().find(|(_, w)| {
        let (path, up) = (doc.path(w.centre).unwrap(), drift_core::DVec2::Y);
        path.curves.len() == 1 && {
            let [p, q] = doc.get(path.curves[0]).unwrap().kind.ends().unwrap();
            let d = doc.point(q).unwrap() - doc.point(p).unwrap();
            d.normalize().dot(up).abs() > 0.99
        }
    });
    let (_, carried) = carried.expect("a wall carried on");
    assert_eq!(layer_name(&s, carried.layer), "Mine");
    let on: Vec<String> = doc.walls().map(|(_, w)| layer_name(&s, w.layer)).collect();
    assert!(on.iter().any(|l| l == "Walls"), "{on:?}");
}

/// `layers plan` again goes back to the layer that was current at the first.
#[test]
fn layers_plan_again_goes_back_to_the_layer_before() {
    let mut s = Session::new();
    let first = s.editor.doc.current_layer();
    let v = run(
        &mut s,
        "layer Mine\nlayers plan\non Mine\nline a from 0,0 to 1 m,0\nlayers plan\nline b from 0,1 m to 1 m,1 m",
    );
    let on = |n: &str| {
        let e = drift_core::EntityId(id(&v, n)[1..].parse().unwrap());
        s.editor.doc.get(e).unwrap().layer
    };
    assert_eq!(layer_name(&s, on("a")), "Mine");
    assert_eq!((on("b"), s.editor.doc.current_layer()), (first, first));
}

/// A plan's grids have a layer of their own, made with the first.
#[test]
fn a_plans_grid_has_its_own_layer() {
    for (aia, name) in [("", "Grid"), (" aia", "S-GRID")] {
        let mut s = Session::new();
        run(&mut s, &format!("layers plan{aia}"));
        assert!(!s.editor.doc.layers().any(|(_, l)| l.name == name));
        let v = run(
            &mut s,
            &format!(
                "scale 1:100\nlayer Mine\nlayers plan{aia}\ngrid cols A..C every 6 m length 12 m at 0,0 fixed\n\
                 grid rows 1..3 every 6 m length 12 m at 0,0\ngrid cols X..Y every 1 m length 2 m at 30 m,0 on Mine"
            ),
        );
        let doc = &s.editor.doc;
        let on = |n: &str| {
            let e = drift_core::EntityId(id(&v, n)[1..].parse().unwrap());
            doc.layer_of(e).name.clone()
        };
        assert_eq!((on("grid.A"), on("grid.2")), (name.into(), name.into()));
        let labels = doc
            .texts()
            .filter(|(_, t)| layer_name(&s, t.layer) == name)
            .count();
        assert_eq!(labels, 6);
        assert_eq!(doc.layers().filter(|(_, l)| l.name == name).count(), 1);
        assert_ne!(on("grid.X"), name);
    }
}

/// A fill that ends up under a piece on a layer above is warned of, with what puts it right.
#[test]
fn a_fill_hidden_under_a_piece_is_warned_of() {
    let plan = "scale 1:50\nlayers plan\nroom a 6 m x 5 m at 0,0 walls 200 fixed\n\
                place t \"Desk 160\" at 3 m,3 m\nrect mat 400 x 300 centred at 3 m,2.6 m\n";
    let said = |script: &str| {
        let mut s = Session::new();
        let v = run(&mut s, script);
        v["warnings"].as_array().cloned().unwrap_or_default()
    };
    let w = said(&format!("{plan}fill mat #ff0000"));
    assert_eq!(w.len(), 1, "{w:?}");
    let text = w[0]["warning"].as_str().unwrap();
    assert!(
        text.contains("fill of mat is hidden under t") && text.contains("`on Furniture`"),
        "{text}"
    );
    assert_eq!(w[0]["line"], 6);
    // As it says; a floor's, which is meant to be beneath; and one beside the piece.
    assert!(said(&format!("{plan}fill mat #ff0000 on Furniture")).is_empty());
    let floor = plan.replace(
        "rect mat 400 x 300 centred at 3 m,2.6 m\n",
        "fill a #eeeeee",
    );
    assert!(said(&floor).is_empty());
    assert!(
        said(&format!(
            "{plan}rect rug 400 x 300 at 500,500\nfill rug #ff0000"
        ))
        .is_empty()
    );
}

/// The cottage drawn by hand, to look at (`cargo test -- --ignored sketched_plan`): each
/// preset, on clear, and how long each took.
#[test]
#[ignore = "pictures to look at"]
fn sketched_plan_pictures() {
    use crate::agent::raster::{
        Ground, PngSize, fitting, model_png, png_plan, preview, preview_part,
    };
    use crate::agent::sketch::SketchStyle;
    let mut s = Session::new();
    run(&mut s, include_str!("plans/cottage.txt"));
    let painter = s.painter();
    s.patterns.update(s.editor.doc.custom_patterns());
    let d = crate::output::model_page(&mut s.editor, &s.patterns, &painter, None, true);
    let n = s.editor.doc.draft_style().scale;
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp");
    std::fs::create_dir_all(&dir).unwrap();
    for (name, style) in [
        ("clean", None),
        ("prairie", Some(SketchStyle::PRAIRIE)),
        ("nordic", Some(SketchStyle::NORDIC)),
        ("concept", Some(SketchStyle::CONCEPT)),
        ("watercolour", Some(SketchStyle::WATERCOLOUR)),
    ] {
        let t = std::time::Instant::now();
        let png = model_png(&d, n, PngSize::Width(3000), Ground::Clear, style).unwrap();
        let export = t.elapsed();
        let t = std::time::Instant::now();
        let k = fitting(&d, n, drift_core::DVec2::new(880.0, 560.0), style);
        let all = preview(&d, n, k, false, style).unwrap();
        let shown = t.elapsed();
        // Zoomed in to the picture's own pixels, a little more than the preview shows.
        let k = png_plan(&d, n, PngSize::Auto).unwrap().pen_k;
        let (middle, half) = (
            all.at + all.size() / 2.0,
            drift_core::DVec2::splat(650.0 / k),
        );
        let t = std::time::Instant::now();
        preview_part(&d, n, k, [middle - half, middle + half], false, style).unwrap();
        let part = t.elapsed();
        eprintln!("{name}: export {export:?}, preview {shown:?}, zoomed in {part:?}");
        std::fs::write(dir.join(format!("sketch_{name}.png")), png).unwrap();
        let png = model_png(&d, n, PngSize::Width(3000), Ground::WhiteInk, style).unwrap();
        std::fs::write(dir.join(format!("sketch_{name}_white.png")), png).unwrap();
    }
    // Its line weights, as Export PNG's sliders set them.
    use crate::agent::raster::{LineWeights, Lines};
    for (name, weight, contrast, sketch) in [
        ("as_drawn", 1.0, 1.0, None),
        ("heavy", 2.0, 1.0, None),
        ("light", 0.5, 1.0, None),
        ("alike", 1.0, 0.0, None),
        ("contrast", 1.0, 2.0, None),
        ("prairie_heavy", 2.0, 1.5, Some(SketchStyle::PRAIRIE)),
    ] {
        let weights = LineWeights { weight, contrast };
        let lines = Lines { sketch, weights };
        let png = model_png(&d, n, PngSize::Width(1500), Ground::White, lines).unwrap();
        std::fs::write(dir.join(format!("weights_{name}.png")), png).unwrap();
    }
}

#[test]
fn an_angle_by_three_points_in_a_script() {
    let mut s = Session::new();
    let v = run(
        &mut s,
        "point o at 0,0 fixed\npoint p at 1000,0\npoint q at 0,800\n\
         dim angle p to q at o = 210°",
    );
    let at = |k: &str| {
        let id = id(&v, k)[1..].parse().map(drift_core::EntityId).unwrap();
        s.editor.doc.point(id).unwrap()
    };
    let (p, q) = (at("p"), at("q"));
    let turn = p.perp_dot(q).atan2(p.dot(q)).to_degrees().rem_euclid(360.0);
    assert!((turn - 210.0).abs() < 1e-6, "{turn}");
    assert!((q.length() - 800.0).abs() < 1e-6);
    // What it can't be of is said, on its line, and nothing is left of it.
    for (line, why) in [
        (
            "dim angle p to q = 60°",
            "needs its corner: dim angle p to q at p = 60°",
        ),
        ("dim angle p to q at nowhere = 60°", "nowhere"),
        ("dim angle p to q at p = 60°", "at the corner"),
        ("dim angle p to q at o = 400", "0° to 360°"),
    ] {
        let script = format!("point o at 0,0\npoint p at 1000,0\npoint q at 0,800\n{line}");
        let e = run_err(&mut Session::new(), &script);
        assert_eq!(e["line"], 4, "{e}");
        assert!(e["error"].as_str().unwrap().contains(why), "{line}: {e}");
    }
}

/// #874: a script's arrays follow their originals and the variables their counts and spacings
/// use, unless a later line works on a copy.
#[test]
fn a_scripts_arrays_stay_arrays() {
    let mut s = Session::new();
    let v = run(
        &mut s,
        "\
let N = 4 number
let S = 6 m
let Turn = 180 angle
circle col r 200 at 0,0 fixed
array cols of col N x S, 3 x 5 m
array posts of col N by 1 m,1 m
array ring of col N around 0,-10 m angle Turn
line road from 0,-20 m to 12 m,-20 m
circle lamp r 100 at 0,-19 m
array lamps of lamp N along road
array signs of lamp 50 x 2.5 m along road level
dim cols[1].center to road.start ref
",
    );
    let arrays = v["arrays"].as_object().unwrap();
    assert_eq!(arrays.len(), 5, "{v}");
    assert!(v["names"]["cols[12]"].is_string() && v["names"]["signs[5]"].is_string());
    assert!(!v["notes"].to_string().contains("plain copies"), "{v}");
    // Its spacings are dimensioned, as columns' were.
    assert_eq!(s.editor.doc.property_dims().count(), 2);
    let places = |s: &Session, name: &str| {
        let id = arrays[name].as_str().unwrap()[1..].parse().unwrap();
        let ed = &s.editor;
        let a = ed.doc.array(drift_core::ArrayId(id)).unwrap();
        ed.array_steps(a).unwrap()
    };
    assert_eq!(places(&s, "cols").total(), 12);
    assert_eq!(places(&s, "signs").count, 5);
    let last = places(&s, "lamps").point(3, drift_core::DVec2::new(0.0, -19000.0));
    assert!(close(last.x, 12000.0) && close(last.y, -19000.0), "{last}");
    run(&mut s, "let N = 6 number\nlet S = 7 m\nlet Turn = 90 angle");
    assert_eq!(places(&s, "cols").total(), 18);
    let far = places(&s, "cols").point(5, drift_core::DVec2::ZERO);
    assert!(close(far.x, 35000.0), "{far}");
    let drift_core::Step::Turn { degrees, .. } = places(&s, "ring").step else {
        panic!("a ring")
    };
    assert!(close(degrees, 18.0), "{degrees}");
}

/// Where a line works on a copy, or uses up the original, the copies are plain as they were,
/// and it is noted.
#[test]
fn an_array_whose_copies_are_used_is_plain() {
    for (script, line) in [
        (
            "circle c r 200 at 0,0 fixed\narray a of c 3 x 6 m\ndim d a[2] ref",
            "line 3",
        ),
        (
            "circle c r 200 at 0,0\narray a of c 3 by 1 m,0\nline l from a[3].center to 5 m,5 m",
            "line 3",
        ),
        (
            "line x from 0,0 to 500,0\nline z from 0,0 to 0,500\narray a of x 3 by 0,1 m\n\
             block b of x, z",
            "line 4",
        ),
        ("point p at 0,0\narray a of p 3 x 1 m", "of points"),
        ("circle c r 200 at 0,0\narray a of c 3 x 6 m plain", ""),
        (
            "circle c r 200 at 0,0\nline l from 0,0 to 9 m,0\narray a of c 4 along l level plain",
            "",
        ),
    ] {
        let mut s = Session::new();
        let v = run(&mut s, script);
        assert!(!s.editor.doc.has_arrays(), "{script}");
        let notes = v["notes"].to_string();
        assert!(
            (notes.contains("plain copies") || line.is_empty()) && notes.contains(line),
            "{script}: {notes}"
        );
    }
    // The original by its place in the array is the original still; one that is all there is
    // makes no array.
    let mut s = Session::new();
    run(
        &mut s,
        "circle c r 200 at 0,0\narray a of c 3 x 6 m\ndim d a[1] ref",
    );
    assert!(s.editor.doc.has_arrays());
    let mut s = Session::new();
    run(&mut s, "circle c r 200 at 0,0\narray a of c 1 x 6 m");
    assert!(!s.editor.doc.has_arrays());
}

/// Scripts whose arrays are over what an array may have, or whose original is used up by
/// another name, run as they did; the guide's own example runs as it is written (#977).
#[test]
fn what_cant_stay_an_array_is_plain() {
    for (script, says) in [
        (
            "line x from 0,0 to 500,0\narray a of x 60 x 1 m, 40 x 1 m",
            "2400 are more",
        ),
        (
            "line x from 0,0 to 500,0\narray a of x 2500 x 1 m",
            "2500 are more",
        ),
        (
            "line x from 0,0 to 500,0\narray a of x 2500 by 0,1 m",
            "2500 are more",
        ),
        (
            "line x from 0,0 to 500,0\narray a of x 3 by 0,1 m\narray b of a 2 by 5 m,0\nblock k of x",
            "line 4 uses up a",
        ),
        (
            "line x from 0,0 to 500,0\narray a of x 3 by 0,1 m\narray b of a[1] 2 by 5 m,0\nblock k of b[1]",
            "line 4 uses up x",
        ),
        (
            "line x from 0,0 to 500,0\narray a of x 3 by 0,1 m\nblock k of a[1]",
            "line 3 uses up x",
        ),
    ] {
        let mut s = Session::new();
        let v = run(&mut s, script);
        let notes = v["notes"].to_string();
        assert!(notes.contains(says), "{script}: {notes}");
        assert!(!s.editor.doc.has_arrays(), "{script}");
        assert_eq!(v["arrays"], json!({}));
    }
    // An array whose path a block takes is detached, and isn't said to be there.
    let mut s = Session::new();
    let v = run(
        &mut s,
        "line r from 0,0 to 9 m,0\ncircle c r 50 at 0,0\narray a of c 9 x 1 m along r\nblock b of r",
    );
    assert_eq!(
        v["arrays"].as_object().unwrap().len(),
        s.editor.doc.arrays().count()
    );
    let guide = include_str!("../../../../../docs/guide/ai/script.md");
    let example = guide.split("### Grids and arrays").nth(1).unwrap();
    let example = example.split("```").nth(1).unwrap();
    let mut s = Session::new();
    run(&mut s, example);
    assert_eq!(s.editor.doc.arrays().count(), 6);
}

/// The dimensions shown on a side of what is drawn: how far out each one's line is, and what
/// it measures, by line and then along it.
fn shown_rows(s: &Session, side: &str) -> Vec<Vec<f64>> {
    use drift_core::Constraint::{HorizontalDistance, VerticalDistance};
    let doc = &s.editor.doc;
    let b = doc
        .walls()
        .flat_map(|(_, w)| w.made.points.values())
        .filter_map(|p| doc.point(*p).ok())
        .fold(drift_core::Bounds::EMPTY, |mut b, p| {
            b.include(p);
            b
        });
    let mut found: Vec<(i64, f64, f64)> = Vec::new();
    for (id, c) in doc.constraints() {
        let (p, q) = match *c {
            HorizontalDistance { a, b, .. } | VerticalDistance { a, b, .. } => {
                (doc.point(a).unwrap(), doc.point(b).unwrap())
            }
            _ => continue,
        };
        let shown = doc.shown(drift_core::AnnotationRef::Dimension(id));
        if !shown.canvas {
            continue;
        }
        let at = (p + q) / 2.0 + doc.model_placement(id).unwrap();
        let level = matches!(c, HorizontalDistance { .. });
        let (out, along) = match side {
            "south" if level => (b.min.y - at.y, [p.x, q.x]),
            "north" if level => (at.y - b.max.y, [p.x, q.x]),
            "west" if !level => (b.min.x - at.x, [p.y, q.y]),
            "east" if !level => (at.x - b.max.x, [p.y, q.y]),
            _ => continue,
        };
        if out > 0.0 {
            found.push((
                out.round() as i64,
                along[0].min(along[1]),
                (along[0] - along[1]).abs(),
            ));
        }
    }
    found.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let mut rows: Vec<Vec<f64>> = Vec::new();
    let mut last = None;
    for (line, _, value) in found {
        if last.is_none_or(|l| line - l > 1) {
            rows.push(Vec::new());
        }
        last = Some(line);
        rows.last_mut().unwrap().push((value * 10.0).round() / 10.0);
    }
    rows
}

/// `dim plan` puts rows on each side: openings, walls and the whole, from the building's own
/// outline, and leaves out one that would repeat another.
#[test]
fn a_plan_is_dimensioned_in_rows() {
    let mut s = Session::new();
    let v = run(&mut s, include_str!("plans/cottage.txt"));
    assert_eq!(warnings(&v), Vec::<String>::new());
    assert_eq!(
        shown_rows(&s, "south"),
        [
            vec![750.0, 1070.0, 1930.0, 1200.0, 1725.0, 1500.0, 1275.0],
            // (To the faces of the wall between the rooms, not where two walls go on.)
            vec![5550.0, 3750.0],
            vec![9450.0],
        ]
    );
    assert_eq!(
        shown_rows(&s, "north")[1..],
        [vec![3750.0, 1650.0, 3750.0], vec![9450.0]]
    );
    assert_eq!(
        shown_rows(&s, "west")[1..],
        [vec![4950.0, 3750.0], vec![8850.0]]
    );
    for side in ["south", "north"] {
        assert_eq!(shown_rows(&s, side)[0].iter().sum::<f64>(), 9450.0);
    }
    // A side with nothing in it has the whole only, and one asked for alone is alone.
    let mut s = Session::new();
    run(
        &mut s,
        "scale 1:50\nroom a 4 m x 3 m at 0,0 walls 200 fixed\ndoor d 900 in a.south centred\n\
         dim plan south east",
    );
    assert_eq!(shown_rows(&s, "south").len(), 2);
    assert_eq!(shown_rows(&s, "east"), [vec![3400.0]]);
    assert!(shown_rows(&s, "north").is_empty() && shown_rows(&s, "west").is_empty());
}

/// Steps, courts and buildings apart: each side is what is seen from it.
#[test]
fn a_plan_that_steps_is_dimensioned_as_seen() {
    let mut s = Session::new();
    run(
        &mut s,
        "scale 1:100\nroom a 6 m x 4 m at 0,0 walls 200 fixed\nroom b 3 m x 7 m right of a walls 200\n\
         room far 3 m x 3 m at 30 m,0 walls 200 fixed\ndim plan north",
    );
    // a's face as far as b's, which stands further north; and the other building's own.
    let rows = shown_rows(&s, "north");
    let all: Vec<f64> = rows.concat();
    for want in [6200.0, 3400.0, 9600.0] {
        assert!(all.contains(&want), "{want}: {rows:?}");
    }
    // (The other building's own row is lower than this one's top, so isn't among those.)
    let own = (s.editor.doc.constraints())
        .filter(|(id, c)| {
            s.editor.doc.is_driven(*id)
                && matches!(c, drift_core::Constraint::HorizontalDistance { value, .. }
                    if (value - 3400.0).abs() < 1e-6)
        })
        .count();
    assert_eq!(own, 2);
}

/// The rows follow the walls and stay in line; what they say in place of is hidden and still
/// drives.
#[test]
fn a_plans_rows_follow_it() {
    let script = "scale 1:50\nlet W = 4 m\nlet T = 200 mm\nroom a W x 3 m at 0,0 walls T fixed\n\
                  room b 3 m x 3 m right of a walls T\nwindow w 1200 in a.south centred\ndim plan";
    let mut s = Session::new();
    run(&mut s, script);
    let hidden = |s: &Session| {
        let doc = &s.editor.doc;
        let ids = doc.constraints().map(|(id, _)| id);
        ids.filter(|id| !doc.shown(drift_core::AnnotationRef::Dimension(*id)).canvas)
            .count()
    };
    assert!(hidden(&s) >= 3, "the rooms' own sizes");
    assert_eq!(shown_rows(&s, "south")[2], [7600.0]);
    run(&mut s, "let W = 5 m\nlet T = 300 mm");
    let rows = shown_rows(&s, "south");
    assert_eq!(rows.len(), 3, "still three lines: {rows:?}");
    assert_eq!(rows[2], [8900.0]);
    assert_eq!(rows[0].iter().sum::<f64>(), 8900.0);
}

/// Asked for again, it adds nothing; after the plan has changed, it leaves what is there and
/// says which.
#[test]
fn a_plan_dimensioned_twice_has_its_rows_once() {
    let mut s = Session::new();
    run(
        &mut s,
        "scale 1:50\nroom a 6 m x 4 m at 0,0 walls 200 fixed\ndoor d 900 in a.south centred\ndim plan",
    );
    let count = |s: &Session| s.editor.doc.constraints().count();
    let before = count(&s);
    let v = run(&mut s, "dim plan");
    assert_eq!(count(&s), before);
    assert!(v.get("notes").is_none(), "{v}");
    let wall = s.editor.doc.walls().next().unwrap().0;
    ok(
        &mut s,
        "add_openings",
        json!({ "openings": [{ "kind": "window", "wall": wall.to_string(), "segment": 0, "width": 800, "at": { "from": "start", "offset": 600 } }] }),
    );
    let before = count(&s);
    let v = run(&mut s, "dim plan");
    assert_eq!(count(&s), before, "{v}");
    let notes = v["notes"].to_string();
    assert!(
        notes.contains("south side has rows from before the plan changed"),
        "{notes}"
    );
}

/// `dim den` puts a room's clear sizes inside it, off its furniture and its walls.
#[test]
fn a_rooms_sizes_are_inside_it() {
    let mut s = Session::new();
    let v = run(
        &mut s,
        "scale 1:50\nroom den 5 m x 4 m at 0,0 walls 200 fixed\nlabel den \"DEN\"\ndim den\n\
         place b \"Bed 160 x 200 cm\" against den.west",
    );
    let doc = &s.editor.doc;
    let bed = s.editor.instance_bounds(doc.instances().next().unwrap().0);
    let mut seen = Vec::new();
    for (id, c) in doc.constraints() {
        if !c.is_dimension() || !doc.shown(drift_core::AnnotationRef::Dimension(id)).canvas {
            continue;
        }
        // (The room's own: they can be typed into.)
        assert!(!doc.is_driven(id));
        let at = drift_edit::labels::dimension_anchor(doc, c).unwrap()
            + doc.model_placement(id).unwrap();
        assert!(
            at.x > 0.0 && at.x < 5000.0 && at.y > 0.0 && at.y < 4000.0,
            "{at}"
        );
        let value = c.value().unwrap();
        if value == 5000.0 {
            assert!(at.y < bed.min.y || at.y > bed.max.y, "{at} {bed:?}");
        } else {
            assert!(at.x > bed.max.x, "{at} {bed:?}");
        }
        seen.push(value);
    }
    seen.sort_by(f64::total_cmp);
    assert_eq!(seen, [4000.0, 5000.0]);
    assert_eq!(warnings(&v), Vec::<String>::new());
}

/// What `dim plan` and `dim den` say when they can't, and how they are written.
#[test]
fn plan_dimensions_say_what_is_wrong() {
    for (script, why) in [
        ("dim plan", "no walls to dimension"),
        (
            "wall w from 0,0 to 4 m,0 thick 200\ndim plan up",
            "south west",
        ),
        ("rect plan 4 m x 3 m at 0,0\ndim plan", "called plan"),
        (
            "rect r 4 m x 3 m at 0,0\ndim r",
            "a dimension needs `= <value>`",
        ),
        (
            "room a 4 m x 3 m at 0,0\ndim a.south",
            "a dimension needs `= <value>`",
        ),
    ] {
        let mut s = Session::new();
        let e = run_err(&mut s, script);
        let text = e["error"].as_str().unwrap();
        assert!(text.contains(why), "{script}: {text}");
        assert!(s.editor.doc.is_empty());
    }
    // A shape called plan still has its sides dimensioned.
    let mut s = Session::new();
    run(
        &mut s,
        "rect plan about 4 m x 3 m at 0,0\ndim plan.south = 5 m",
    );
}

/// The rows replay as a batch, drawn the same.
#[test]
fn plan_dimensions_replay() {
    for script in [
        include_str!("plans/cottage.txt"),
        include_str!("plans/office.txt"),
    ] {
        let mut s = Session::new();
        let v = ok(
            &mut s,
            "run_script",
            json!({ "script": script, "explain": true }),
        );
        assert_eq!(s.editor.history.undo_depth(), 1);
        let mut twin = Session::new();
        ok(&mut twin, "batch", json!({ "calls": v["calls"] }));
        let drawn = |s: &Session| -> Vec<_> {
            let doc = &s.editor.doc;
            doc.constraints()
                .filter(|(_, c)| c.is_dimension())
                .map(|(id, c)| {
                    let r = drift_core::AnnotationRef::Dimension(id);
                    (
                        (id, *c, doc.is_driven(id), doc.placement(id)),
                        (doc.shown(r), doc.style_override(r)),
                        (doc.label_spot(id), doc.extension_starts(id)),
                    )
                })
                .collect()
        };
        assert_eq!(drawn(&s), drawn(&twin));
    }
}

/// How a dimension's number reads in a drawing.
fn reads(s: &Session, driven: bool) -> Vec<String> {
    let doc = &s.editor.doc;
    doc.constraints()
        .filter(|(id, c)| c.is_dimension() && doc.is_driven(*id) == driven)
        .map(|(id, c)| {
            let t = crate::annotations::dimension_label(doc, Some(id), c);
            format!("{}{}", t.before, t.after)
        })
        .collect()
}

/// A new drawing that is dimensioned as a plan is drawn by architectural practice, without
/// brackets; one with something in it keeps its own style, and the result says so.
#[test]
fn a_new_plan_is_drawn_as_architects_draw() {
    use drift_core::Standard;
    let plan = "room a 6 m x 4 m at 0,0 walls 200 fixed\ndoor d 900 in a.south centred\ndim plan";
    for script in [plan.to_owned(), format!("scale 1:50\n{plan}")] {
        let mut s = Session::new();
        let v = run(&mut s, &script);
        let style = s.editor.doc.draft_style();
        assert_eq!(
            (style.standard, style.scale),
            (Standard::Architectural, 50.0)
        );
        assert!(!style.brackets);
        let all = reads(&s, true);
        assert!(
            all.len() > 6 && all.iter().all(|t| !t.contains('(')),
            "{all:?}"
        );
        assert!(!v["notes"].to_string().contains("brackets"), "{v}");
        assert_eq!(s.editor.history.undo_depth(), 1);
    }
    // Other scripts leave a new drawing's style alone.
    let mut s = Session::new();
    run(&mut s, "room a 6 m x 4 m at 0,0 walls 200 fixed");
    assert_eq!(s.editor.doc.draft_style().standard, Standard::Iso);
    let v = run(&mut s, "scale 1:50\ndim plan");
    assert_eq!(s.editor.doc.draft_style().standard, Standard::Iso);
    assert!(reads(&s, true).iter().all(|t| t.starts_with('(')));
    assert!(v["notes"].to_string().contains("in brackets"), "{v}");
    // The setting is the drawing's, whatever its style, and driving ones never have them.
    let mut style = s.editor.doc.draft_style();
    style.brackets = false;
    s.editor.doc.set_draft_style(style);
    assert!(reads(&s, true).iter().all(|t| !t.contains('(')));
    assert!(reads(&s, false).iter().all(|t| !t.contains('(')));
}

/// The driving dimensions that show, and those that don't.
fn driving(s: &Session) -> [Vec<f64>; 2] {
    let doc = &s.editor.doc;
    let mut all = [Vec::new(), Vec::new()];
    for (id, c) in doc.constraints() {
        if c.is_dimension() && !doc.is_driven(id) {
            let shown = doc.shown(drift_core::AnnotationRef::Dimension(id)).canvas;
            all[usize::from(!shown)].push(c.value().unwrap());
        }
    }
    all.iter_mut().for_each(|v| v.sort_by(f64::total_cmp));
    all
}

/// Walls of different layers and thicknesses are measured to where they are drawn: opposite
/// sides agree.
#[test]
fn a_plan_of_two_kinds_of_wall_is_measured_as_drawn() {
    let mut s = Session::new();
    let v = run(
        &mut s,
        "scale 1:100\nlayer Brick\nroom a 4 m x 4 m at 0,0 walls 300 fixed\nlayer Timber\n\
         room b 3 m x 4 m right of a walls 150\ndim plan",
    );
    let rows = |side| shown_rows(&s, side);
    for (side, other, whole) in [("south", "north", true), ("west", "east", false)] {
        let (one, two) = (rows(side), rows(other));
        assert!(!one.is_empty() && !two.is_empty(), "{side}: {v}");
        if whole {
            assert_eq!(one.last(), two.last(), "{one:?} {two:?}");
        }
    }
    // The extents of what is drawn, not of walls that were never there.
    let doc = &s.editor.doc;
    let points = (doc.walls()).flat_map(|(_, w)| w.made.points.values());
    let mut b = drift_core::Bounds::EMPTY;
    points.for_each(|p| b.include(doc.point(*p).unwrap()));
    let whole = |side| rows(side).last().unwrap().iter().sum::<f64>();
    assert!(
        (whole("south") - b.size().x).abs() < 0.1,
        "{:?}",
        rows("south")
    );
    assert!(
        (whole("west") - b.size().y).abs() < 0.1,
        "{:?}",
        rows("west")
    );
}

/// Another building near, or a dimension of the user's own, is no row of this one's.
#[test]
fn a_plans_rows_are_its_own() {
    for (at, side, want) in [
        ("8 m,0", "north", 2),
        ("0,5.5 m", "north", 2),
        ("8 m,0", "east", 2),
    ] {
        let mut s = Session::new();
        let v = run(
            &mut s,
            &format!(
                "scale 1:100\nroom a 6 m x 4 m at 0,0 walls 200 fixed\n\
                 room far 3 m x 3 m at {at} walls 200 fixed\ndim plan {side}"
            ),
        );
        assert!(!v["notes"].to_string().contains("before the plan"), "{v}");
        let doc = &s.editor.doc;
        let rows = doc
            .constraints()
            .filter(|(id, _)| doc.is_driven(*id))
            .count();
        assert_eq!(rows, want, "{at} {side}");
        // Nor is it when it is asked again.
        let before = s.editor.doc.constraints().count();
        let v = run(&mut s, &format!("dim plan {side}"));
        assert_eq!(s.editor.doc.constraints().count(), before, "{v}");
    }
    // One the user drew their own way beyond the wall.
    let mut s = Session::new();
    run(
        &mut s,
        "scale 1:100\nroom a 6 m x 4 m at 0,0 walls 200 fixed\nroom b 3 m x 4 m right of a walls 200",
    );
    let doc = &s.editor.doc;
    let at = |x: f64, y: f64| {
        let all = (doc.walls()).flat_map(|(_, w)| w.made.points.values().copied());
        let near = |e: &drift_core::EntityId| {
            doc.point(*e)
                .unwrap()
                .distance(drift_core::DVec2::new(x, y))
        };
        all.min_by(|a, b| near(a).total_cmp(&near(b)))
            .unwrap()
            .to_string()
    };
    let (a, b) = (at(-200.0, -200.0), at(6000.0, 0.0));
    ok(
        &mut s,
        "add_dimensions",
        json!({ "dimensions": [{ "type": "horizontal", "a": a, "b": b, "driven": true, "label_offset": [0, -1500] }] }),
    );
    let v = run(&mut s, "dim plan south");
    assert!(!v["notes"].to_string().contains("before the plan"), "{v}");
    assert!(shown_rows(&s, "south").concat().contains(&9600.0), "{v}");
}

/// Each row is further out than the one it adds up, on a side without openings too.
#[test]
fn the_whole_is_the_outside_row() {
    let mut s = Session::new();
    run(
        &mut s,
        "scale 1:100\nroom a 4 m x 4 m at 0,0 walls 200 fixed\nroom b 3 m x 4 m right of a walls 200\n\
         dim plan south",
    );
    assert_eq!(
        shown_rows(&s, "south"),
        [vec![4200.0, 3200.0], vec![7600.0]]
    );
}

/// A corner cut off is measured to where the building ends.
#[test]
fn a_cut_corner_does_not_shorten_the_whole() {
    let mut s = Session::new();
    let v = run(
        &mut s,
        "scale 1:100\nwall a from 0,0 to 6 m,0 thick 200\nwall b from a.end to 6 m,3 m thick 200\nwall c from b.end to 5 m,4 m thick 200\nwall d from c.end to 0,4 m thick 200\nwall e from d.end to a.start thick 200\ndim plan",
    );
    for (side, want) in [
        ("south", 6200.0),
        ("north", 6200.0),
        ("west", 4200.0),
        ("east", 4200.0),
    ] {
        let rows = shown_rows(&s, side);
        assert_eq!(rows.last().unwrap(), &[want], "{side} {rows:?} {v}");
    }
    assert!(v["notes"].to_string().contains("at an angle"), "{v}");
}

/// A wall standing free in a room is no building.
#[test]
fn a_wall_inside_a_room_has_no_rows() {
    let count = |more: &str| {
        let mut s = Session::new();
        run(
            &mut s,
            &format!("scale 1:100\nroom a 6 m x 5 m at 0,0 walls 200 fixed\n{more}dim plan"),
        );
        let doc = &s.editor.doc;
        doc.constraints()
            .filter(|(id, _)| doc.is_driven(*id))
            .count()
    };
    assert_eq!(count(""), 4);
    assert_eq!(count("wall w from 2 m,2 m to 4 m,2 m thick 100\n"), 4);
}

/// Only the sizes the rows say are hidden, and one from an earlier script is named.
#[test]
fn a_size_no_row_says_still_shows() {
    let mut s = Session::new();
    run(
        &mut s,
        "scale 1:50\nroom a 6 m x 4 m at 0,0 walls 200 fixed\ndim plan south",
    );
    let [shown, hidden] = driving(&s);
    assert!(
        shown.contains(&4000.0) && !shown.contains(&6000.0),
        "{shown:?}"
    );
    assert!(hidden.contains(&6000.0), "{hidden:?}");
    let mut s = Session::new();
    run(
        &mut s,
        "scale 1:50\nroom a 6 m x 4 m at 0,0 walls 200 fixed",
    );
    let v = run(&mut s, "dim plan");
    assert_eq!(driving(&s)[0], [4000.0, 6000.0]);
    assert!(
        v["notes"]
            .to_string()
            .contains("sizes from before that still show"),
        "{v}"
    );
}

/// A small room's sizes keep off each other, or are left out, which it says; and a room beside
/// another has each size once.
#[test]
fn a_small_rooms_sizes_do_not_collide() {
    for (size, all) in [("3 m x 2.5 m", true), ("700 x 600", false)] {
        let mut s = Session::new();
        let v = run(
            &mut s,
            &format!("scale 1:50\nroom wc {size} at 0,0 walls 100 fixed\ndim wc"),
        );
        let said = v["notes"].to_string().contains("too small to show");
        assert_eq!(said, !all, "{size}: {v}");
    }
    let mut s = Session::new();
    run(
        &mut s,
        "scale 1:50\nroom a 4 m x 3 m at 0,0 walls 200 fixed\nroom b 3.5 m x 3 m right of a walls 200\ndim b",
    );
    let doc = &s.editor.doc;
    let widths = (doc.constraints())
        .filter(|(_, c)| c.is_dimension() && c.value() == Some(3500.0))
        .count();
    assert_eq!(widths, 1);
}

/// A shape called plan is dimensioned as any is, and a style the user gave is kept.
#[test]
fn plan_dimensions_leave_what_is_the_users() {
    for line in [
        "dim plan.south ref",
        "dim plan.sw to plan.se = 5 m horizontal",
    ] {
        let mut s = Session::new();
        run(&mut s, &format!("rect plan about 4 m x 3 m at 0,0\n{line}"));
    }
    let mut s = Session::new();
    run(&mut s, "circle plan r 500 at 0,0\ndim plan ref");
    let mut s = Session::new();
    let mut style = s.editor.doc.draft_style();
    style.text_height = 5.0;
    s.editor.doc.set_draft_style(style);
    run(
        &mut s,
        "scale 1:50\nroom a 6 m x 4 m at 0,0 walls 200 fixed\ndim plan",
    );
    let now = s.editor.doc.draft_style();
    assert_eq!((now.text_height, now.standard), (5.0, style.standard));
}

/// Rows from before the plan changed are left as they are, and all of them named, whatever
/// changed; and they are known again where the building has grown past them.
#[test]
fn old_rows_are_all_named_and_none_are_added() {
    let shell = "scale 1:50\nroom a 6 m x 4 m at 0,0 walls 200 fixed\ndim plan";
    let wing = "wall x from 6.1 m,500 to 10 m,500 thick 200\nwall y from x.end to 10 m,3.5 m thick 200\n\
                wall z from y.end to 6.1 m,3.5 m thick 200";
    for (change, sides) in [
        (
            "wall p from 3 m,0 to 3 m,4 m thick 100",
            vec!["south", "north"],
        ),
        (wing, vec!["south", "north", "east"]),
    ] {
        let mut s = Session::new();
        run(&mut s, shell);
        run(&mut s, change);
        let old: Vec<_> = (s.editor.doc.constraints())
            .filter(|(id, c)| c.is_dimension() && s.editor.doc.is_driven(*id))
            .map(|(id, _)| id)
            .collect();
        assert_eq!(old.len(), 4);
        let v = run(&mut s, "dim plan");
        let notes = v["notes"].to_string();
        for side in sides {
            let said = format!("{side} side has rows from before the plan changed");
            assert!(notes.contains(&said), "{side}: {notes}");
        }
        // All of them gone, it has new ones, without a word of the old.
        let ids: Vec<String> = old.iter().map(ToString::to_string).collect();
        ok(&mut s, "remove_constraints", json!({ "ids": ids }));
        let v = run(&mut s, "dim plan");
        assert!(!v["notes"].to_string().contains("before the plan"), "{v}");
        let rows = shown_rows(&s, "south");
        assert!(rows.len() >= 2 || change == wing, "{rows:?}");
    }
}

/// Another scale is no change of the plan.
#[test]
fn rows_are_known_at_another_scale() {
    for (one, other) in [("1:20", "1:200"), ("1:200", "1:20")] {
        let mut s = Session::new();
        run(
            &mut s,
            &format!(
                "scale {one}\nroom a 4 m x 4 m at 0,0 walls 300 fixed\n\
                 room b 3 m x 4 m right of a walls 300\ndim plan south"
            ),
        );
        let before = s.editor.doc.constraints().count();
        let v = run(&mut s, &format!("scale {other}\ndim plan south"));
        assert_eq!(s.editor.doc.constraints().count(), before, "{v}");
        assert!(!v["notes"].to_string().contains("before the plan"), "{v}");
    }
}

/// A thick wall elsewhere doesn't hide those near a corner.
#[test]
fn a_thick_wall_elsewhere_changes_no_row() {
    for thick in [
        "",
        "wall x from 0,2 m to 6 m,2 m thick 600\n",
        "wall x from 0,2 m to 6 m,2 m thick 800\n",
    ] {
        let mut s = Session::new();
        run(
            &mut s,
            &format!(
                "scale 1:50\nroom a 6 m x 4 m at 0,0 walls 100 fixed\n\
                 room b 500 x 4 m right of a walls 100\n{thick}dim plan south"
            ),
        );
        assert_eq!(shown_rows(&s, "south")[0], [6100.0, 600.0], "{thick}");
    }
}

/// A room's sizes that were asked for aren't said to be in the way, and are there once.
#[test]
fn a_rooms_sizes_are_there_once_and_as_asked() {
    let mut s = Session::new();
    run(
        &mut s,
        "scale 1:50\nroom a 6 m x 4 m at 0,0 walls 200 fixed\ndim plan\ndim a",
    );
    let v = run(&mut s, "dim plan");
    assert!(!v["notes"].to_string().contains("from before"), "{v}");
    let count = |dims: &str| {
        let mut s = Session::new();
        run(
            &mut s,
            &format!(
                "scale 1:50\nroom a 6 m x 4 m at 0,0 walls 200 fixed\n\
                 room b 3 m x 4 m right of a walls 200\n{dims}"
            ),
        );
        s.editor.doc.constraints().count()
    };
    assert_eq!(count("dim b"), count("dim b\ndim b"));
    let e = run_err(
        &mut Session::new(),
        "room a 4 m x 3 m at 0,0 walls 200\ndim plan south, west",
    );
    assert!(
        e["error"].as_str().unwrap().contains("dim plan south west"),
        "{e}"
    );
}

// ----- Loops, conditions and what is picked (#683) -----------------------------------------

/// The lines a script comes to with its loops and conditions worked out.
fn written_out(s: &Session, script: &str, picks: Result<&flow::Picks, &str>) -> Vec<String> {
    let lines = lex::lines(script).expect("its lines");
    match flow::expand(lines, &s.editor.doc, picks, soon()) {
        Ok(lines) => lines.iter().map(|l| l.text.trim().to_owned()).collect(),
        Err(e) => panic!("{}", e.text()),
    }
}

/// A deadline no test comes to.
fn soon() -> Instant {
    Instant::now() + Duration::from_secs(600)
}

fn no_picks() -> Result<&'static flow::Picks, &'static str> {
    Err("nobody is there to pick")
}

#[test]
fn loops_and_conditions_are_written_out() {
    let s = Session::new();
    let out = |script: &str| written_out(&s, script, no_picks());
    assert_eq!(
        out("for i in 1..3\n  point p{i} at i*280,(i-1)\nend"),
        [
            "point p1 at 1*280,(1-1)",
            "point p2 at 2*280,(2-1)",
            "point p3 at 3*280,(3-1)"
        ]
    );
    // `{…}` and `[…]` are worked out; a part's name, and quotes without the variable, aren't.
    assert_eq!(
        out(
            "for i in 2..2\n  dim a.i to cols[i+1].center = {i*2} # i\n  label r{i} \"R {i} of {n}\"\nend"
        ),
        ["dim a.i to cols[3].center = 4", "label r2 \"R 2 of {n}\""]
    );
    // Below 0 it stays one value; `by` goes by fractions, and back.
    assert_eq!(
        out("for i in -1..0\n  point p at i^2,0\nend"),
        ["point p at (-1)^2,0", "point p at 0^2,0"]
    );
    assert_eq!(out("for y in 0..0.6 by 0.2\n  on {y}\nend").len(), 4);
    assert_eq!(
        out("for i in 3..1 by -1\n  on a{i}\nend"),
        ["on a3", "on a2", "on a1"]
    );
    // Nothing in a range that is over before it starts.
    assert!(out("for i in 2..1\n  on a\nend").is_empty());
    // By the lets before, each as it is then; in the drawing's unit or its own.
    let chosen = "let N = 2\nlet W = 3 m\nif N = 1\n  on one\nelse if N >= 2 and W < 2 m + 1100 or no\n  on two\nelse\n  on three\nend";
    assert_eq!(out(chosen).last().unwrap(), "on two");
    assert_eq!(
        out("let N = 1\nif N != 1\n  on a\nend\nlet N = 5\nif N > 4\n  on b\nend")
            .last()
            .unwrap(),
        "on b"
    );
    // One in another.
    assert_eq!(
        out("for i in 1..2\n for j in i..2\n  if i = j\n   on d{i}{j}\n  end\n end\nend"),
        ["on d11", "on d22"]
    );
}

/// The guide's example.
#[test]
fn a_row_of_posts_by_a_loop_is_one_step_that_solves() {
    let mut s = Session::new();
    let script = |n: usize| {
        format!(
            "let N = {n} number\nlet S = 1.2 m\n\
             for i in 1..N\n  rect post{{i}} 90 mm x 90 mm at (i-1)*S,0\n  \
             if i = 1\n    fix post1.sw\n  else\n    \
             dim post{{i-1}}.sw to post{{i}}.sw = S horizontal\n    \
             horizontal post{{i-1}}.sw post{{i}}.sw\n  end\nend"
        )
    };
    let v = run(&mut s, &script(5));
    assert_eq!(s.editor.history.undo_depth(), 1);
    assert_eq!(v["sketch"]["fully_defined"], true, "{}", v["sketch"]);
    // A loop's line is told once.
    let rect: Vec<_> = (v["lines"].as_array().unwrap().iter())
        .filter(|l| l["line"] == 4)
        .collect();
    assert_eq!((rect.len(), &rect[0]["times"]), (1, &json!(5)));
    // The dimensions follow their variable, though the loop is done.
    run(&mut s, "let S = 1.5 m");
    let last = at(&s, &id(&v, "post5.sw"));
    assert!((last.x - 6000.0).abs() < 1e-6, "{last}");
    // With one post the other branch is never read.
    run(&mut Session::new(), &script(1));
}

/// An array in a loop is plain where a later turn takes one of its copies.
#[test]
fn an_array_in_a_loop_knows_what_later_turns_use() {
    let mut s = Session::new();
    let v = run(
        &mut s,
        "for i in 1..2\n  if i = 2\n    fix a1[2].center\n  end\n  \
         circle c{i} r 50 at 0,i*1000\n  array a{i} of c{i} 3 x 400\nend",
    );
    let live: Vec<_> = v["arrays"].as_object().unwrap().keys().collect();
    assert_eq!(live, ["a2"]);
}

#[test]
fn a_slip_in_a_loop_is_told_with_its_turn_and_changes_nothing() {
    let mut s = Session::new();
    let said = |s: &mut Session, script: &str, line: usize, words: &str| {
        let e = run_err(s, script);
        let text = e["error"].as_str().unwrap_or_default().to_owned();
        assert!(text.contains(words), "{words:?} isn't in:\n{text}");
        assert_eq!(e["line"], line, "{text}");
        assert!(s.editor.doc.is_empty());
        e
    };
    // Where: the line, and which turn of its loop.
    let e = said(
        &mut s,
        "for i in 1..3\n  point p{i} at i,0\n  fix q{i}\nend",
        3,
        "q1",
    );
    assert_eq!(e["with"], "i = 1");
    said(
        &mut s,
        "for i in 1..3\n  point p at i,0\nend",
        2,
        "as in `p{i}`",
    );
    for (script, line, words) in [
        ("for i in 1..3\n  point p{i} at 0,0", 1, "has no `end`"),
        ("point p at 0,0\nend", 2, "belongs to no"),
        ("for i in 1..3\nelse\nend", 2, "not an `if`"),
        ("if 1\nelse\nelse\nend", 3, "nothing comes after `else`"),
        ("for m in 1..3\nend", 1, "means something else"),
        ("let i = 2\nfor i in 1..3\nend", 2, "already a variable"),
        ("for i in 1..2.5\nend", 1, "whole numbers"),
        ("for i in 1..3 by 0\nend", 1, "nowhere"),
        ("for i in 1..9999999\nend", 1, "turns"),
        ("for i in 1..3000\n  on a\nend", 2, "over 2000 lines"),
        ("for i in 1..N\nend", 1, "N"),
        ("for i in 1\nend", 1, "range"),
        ("if 3 m > 30°\nend", 1, "can't be compared"),
        ("if 1 < 2 < 3\nend", 1, "one comparison at a time"),
        ("if\nend", 1, "needs a condition"),
        ("if 1 and\nend", 1, "missing"),
        ("point p at {1,0", 1, "has no `}`"),
        (
            "for i in 1..2\n  point p{i-2} at 0,0\nend",
            2,
            "part of a name",
        ),
        ("point p at selection", 1, "server's own drawing"),
    ] {
        said(&mut s, script, line, words);
    }
    let deep = format!("{}{}", "if 1\n".repeat(40), "end\n".repeat(40));
    said(&mut s, &deep, 17, "deep");
}

#[test]
fn a_script_takes_what_is_picked() {
    let mut s = Session::new();
    let v = run(
        &mut s,
        "line a from 0,0 to 1000,0\nline b from 0,500 to 800,510\npoint p at 5 m,5 m",
    );
    let eid = |name: &str| drift_core::EntityId(id(&v, name)[1..].parse().unwrap());
    let (a, b, p) = (eid("a"), eid("b"), eid("p"));
    let picks = flow::Picks {
        curves: vec![a, b],
        points: vec![p],
        copies: Vec::new(),
    };
    let out = |script: &str| written_out(&s, script, Ok(&picks));
    assert_eq!(out("equal selection"), [format!("equal {a} {b}")]);
    assert_eq!(out("fix selection[2].start"), [format!("fix {b}.start")]);
    assert_eq!(out("fix selection.points"), [format!("fix {p}")]);
    assert_eq!(
        out("for c in selection\n  horizontal c\n  use {c} as u_{c}\nend"),
        [
            format!("horizontal {a}"),
            format!("use {a} as u_{a}"),
            format!("horizontal {b}"),
            format!("use {b} as u_{b}")
        ]
    );
    assert_eq!(out("if selection.count = 2\n  on two\nend"), ["on two"]);
    // Where one name is taken, they are given one, once.
    assert_eq!(
        out("array k of selection 3 by 0,2 m\nfill selection"),
        [
            format!("use {a} {b} as selection"),
            "array k of selection 3 by 0,2 m".into(),
            "fill selection".into()
        ]
    );
    // A script's own `selection` stays its own.
    let own = "line selection from 0,0 to 1,0\nfix selection.start";
    assert_eq!(out(own).len(), 2);
    assert_eq!(out(own)[1], "fix selection.start");
    let err = |script: &str| {
        let lines = lex::lines(script).unwrap();
        let none = flow::Picks::default();
        flow::expand(lines, &s.editor.doc, Ok(&none), soon())
            .unwrap_err()
            .text()
    };
    assert!(err("equal selection").contains("picked in Drift"));
    assert!(err("for c in selection.copies\nend").contains("no block copy"));
}

// (What a review of #1067 found.)

/// Parts of a curve known by its id, or named with `use`, as scripts run.
#[test]
fn curves_known_by_id_have_ends_and_centres() {
    let mut s = Session::new();
    let v = run(
        &mut s,
        "line a from 0,0 to 1000,0\ncircle c r 50 at 0,500\narc k centre 0,0 from 100,0 to 0,100",
    );
    let (a, c, k) = (id(&v, "a"), id(&v, "c"), id(&v, "k"));
    let v = run(
        &mut s,
        &format!(
            "fix {a}.start\nuse {a} {c} as both\nuse {c} as one\n\
             line j from {a}.end to {c}.center\nline m from both[1].start to one.center\n\
             line n from {k}.start to 900,900"
        ),
    );
    let ends = |l: &str| {
        let e = drift_core::EntityId(id(&v, l)[1..].parse().unwrap());
        let drift_core::EntityKind::Line { a, b } = s.editor.doc.get(e).unwrap().kind else {
            panic!("{l} is a line")
        };
        [a, b].map(|p| s.editor.doc.point(p).unwrap())
    };
    assert_eq!(ends("j"), [(1000.0, 0.0).into(), (0.0, 500.0).into()]);
    assert_eq!(ends("m"), [(0.0, 0.0).into(), (0.0, 500.0).into()]);
    assert_eq!(ends("n")[0], (100.0, 0.0).into());
    let e = run_err(&mut s, &format!("fix {c}.start"));
    assert!(
        e["error"].as_str().unwrap().contains("no part `start`"),
        "{e}"
    );
}

/// Only what a script with loops asks for is given up by the clock, and nothing is kept.
#[test]
fn a_loop_that_takes_too_long_is_given_up() {
    let mut s = Session::new();
    let by =
        |s: &mut Session, script: &str| call_by(s, &json!({ "script": script }), Instant::now());
    let out = by(
        &mut s,
        "point o at 0,0\nfor i in 1..3\n  point p{i} at i,0\nend",
    );
    assert!(
        out.is_error && out.json.to_string().contains("split it"),
        "{}",
        out.json
    );
    assert!(s.editor.doc.is_empty());
    // Nothing written out, but still looked at.
    let out = by(&mut s, "for i in 1..3\n  if i > 5\n    on a\n  end\nend");
    assert!(out.is_error, "{}", out.json);
    let out = by(&mut s, "point a at 0,0\npoint b at 1,0");
    assert!(!out.is_error, "{}", out.json);
}

#[test]
fn conditions_go_by_units_and_stop_when_known() {
    let s = Session::new();
    let mut inch = Session::new();
    ok(&mut inch, "new_drawing", json!({ "units": "in" }));
    let out = |s: &Session, script: &str| written_out(s, script, no_picks()).pop().unwrap();
    // An area and a plain number: the drawing's unit, squared.
    let area = "let W = 30\nlet D = 2\nif W*D = 60\n  on yes_it_is\nend";
    assert_eq!(out(&inch, area), "on yes_it_is");
    assert_eq!(out(&s, area), "on yes_it_is");
    // What is left to see doesn't matter once it is known.
    let guard =
        "for i in 1..2\n  let v{i} = i number\n  if i > 1 and v{i-1} = 1\n    on a{i}\n  end\nend";
    assert_eq!(out(&s, guard), "on a2");
    assert_eq!(out(&s, "if 1 or nowhere > 2\n  on a\nend"), "on a");
    // (Brackets and braces together; the other values in quotes with a loop's.)
    let names = "let N = 3\nfor i in 2..2\n  label q[{i}] \"{i} of {N}, {huh}\"\nend";
    assert_eq!(out(&s, names), "label q[2] \"2 of 3, {huh}\"");
}

#[test]
fn errors_say_the_line_and_turn_at_fault() {
    let mut s = Session::new();
    // A `let` that can't be worked out, not the line that goes by it.
    let e = run_err(&mut s, "let W = Q*2\nif W > 3\n  on a\nend");
    assert_eq!(e["line"], 1, "{e}");
    assert!(e["error"].as_str().unwrap().contains('Q'));
    // The turn that made what is at fault.
    let e = run_err(
        &mut s,
        "for i in 1..3\n  line t{i} from 0,i*500 to i*100,i*500 length i*100 mm\nend\ndim t1.start to t1.end = 70",
    );
    let text = e["error"].as_str().unwrap();
    assert!(
        text.contains("line t1 from") && !text.contains("line t3"),
        "{text}"
    );
}

#[test]
fn errors_show_the_whole_condition_and_the_first_let_at_fault() {
    let mut s = Session::new();
    let e = run_err(&mut s, "let W = Q*2\nlet V = W+1\nif V > 3\n  on a\nend");
    assert_eq!(e["line"], 1, "{e}");
    let e = run_err(
        &mut s,
        "for i in 1..2\n  if i = 1 and q{i} > 2 or i = 5\n  end\nend",
    );
    let text = e["error"].as_str().unwrap();
    let lines: Vec<&str> = text.lines().collect();
    let at = lines
        .iter()
        .position(|l| l.contains("if i = 1 and q1 > 2 or i = 5"))
        .expect(text);
    assert_eq!(lines[at].find("q1"), lines[at + 1].find('^'), "{text}");
    // A curve an earlier line used up.
    let v = run(&mut s, "circle c r 5 at 0,0");
    let c = id(&v, "c");
    let e = run_err(&mut s, &format!("block B of {c}\nfix {c}.center"));
    assert!(e["error"].as_str().unwrap().contains("any more"), "{e}");
}

/// The run that finds a new drawing's scale says itself that it took too long, and a batch's
/// scripts share one limit.
#[test]
fn a_trial_and_a_batch_keep_to_the_limit() {
    let mut s = Session::new();
    let script = "for i in 1..3\n  rect r{i} 90 x 90 at i*200,0\nend";
    let out = call_by(&mut s, &json!({ "script": script }), Instant::now());
    assert!(out.is_error && s.editor.doc.is_empty(), "{}", out.json);
    s.scripts_by = Some(Instant::now());
    let out = call(&mut s, &json!({ "script": script }));
    assert!(out.is_error, "{}", out.json);
    s.scripts_by = None;
    let run = json!({ "tool": "run_script", "args": { "script": script } });
    let out = s.call("batch", &json!({ "calls": [run] }));
    assert!(!out.is_error && s.scripts_by.is_none(), "{}", out.json);
}

/// A drawing with a layer or block called `selection` from before is as it was.
#[test]
fn a_drawings_own_selection_stays_its_own() {
    let mut s = Session::new();
    run(&mut s, "layer selection\npoint p at 0,0 on selection");
    run(&mut s, "point q at 10,0 on selection");
    // (What is picked is still that, beside such a layer.)
    let picks = flow::Picks {
        points: vec![drift_core::EntityId(1)],
        ..Default::default()
    };
    assert_eq!(
        written_out(&s, "fix selection on selection", Ok(&picks)),
        ["fix e1 on selection"]
    );
    let mut s = Session::new();
    run(&mut s, "circle c r 5 at 0,0\nblock selection of c");
    run(&mut s, "place q selection at 100,0");
}
