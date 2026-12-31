//! Views, sheets and sheet dimensions through the tools.

use serde_json::{Value, json};

use super::*;

fn ok(s: &mut Session, name: &str, args: Value) -> Value {
    let out = s.call(name, &args);
    assert!(!out.is_error, "{name} failed: {}", out.json);
    out.json
}

fn err(s: &mut Session, name: &str, args: Value) -> String {
    let out = s.call(name, &args);
    assert!(out.is_error, "{name} should have failed: {}", out.json);
    out.json["error"].as_str().unwrap_or_default().to_owned()
}

fn num(v: &Value) -> f64 {
    v.as_f64().unwrap_or(f64::NAN)
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

/// A cabinet's front (0..900 wide, 0..2000 high) and, beside it, its side (1500..2100 wide,
/// standing 300 higher in the model), each with a width dimension; a sheet to put them on.
/// Returns the front's and the side's dimensions.
fn cabinet(s: &mut Session) -> (String, String) {
    ok(s, "set_scale", json!({ "scale": "1:10" }));
    let made = ok(
        s,
        "add_geometry",
        json!({ "items": [
            { "type": "rectangle", "corner": [0, 0], "width": 900, "height": 2000 },
            { "type": "rectangle", "corner": [1500, 300], "width": 600, "height": 2000 }
        ]}),
    );
    let side = |k: usize| made["created"][k]["sides"]["bottom"].clone();
    let dims = ok(
        s,
        "add_dimensions",
        json!({ "dimensions": [
            { "type": "length", "line": side(0), "value": 900 },
            { "type": "length", "line": side(1), "value": 600 }
        ]}),
    );
    let id = |k: usize| {
        dims["added"][k]["id"]
            .as_str()
            .unwrap_or_default()
            .to_owned()
    };
    ok(
        s,
        "sheets",
        json!({ "op": "create", "name": "Sheet 1", "paper": "A2" }),
    );
    (id(0), id(1))
}

/// A named view of a region goes onto a sheet at a set scale, each in one undo step.
#[test]
fn a_view_of_a_region_is_made_named_and_placed() {
    let mut s = Session::new();
    cabinet(&mut s);
    let steps = s.editor.history.recorded();
    let v = ok(
        &mut s,
        "views",
        json!({ "op": "create", "name": "Side Section", "region": [1400, 200, 2200, 2400], "scale": "1:20" }),
    );
    assert_eq!(s.editor.history.recorded(), steps + 1, "one undo step");
    let view = &v["view"];
    assert_eq!(
        (&view["name"], &view["scale"]),
        (&json!("Side Section"), &json!("1:20"))
    );
    assert_eq!(view["region"], json!([1400.0, 200.0, 2200.0, 2400.0]));
    assert_eq!(view["paper_size"], json!([40.0, 110.0]));
    // Off the drawing's scale, the model's dimensions start off.
    assert_eq!(view["shows"]["dimensions"], false, "{view}");
    let placed = ok(
        &mut s,
        "sheets",
        json!({ "op": "place", "sheet": "Sheet 1", "view": "Side Section", "at": [300, 200] }),
    );
    assert_eq!(s.editor.history.recorded(), steps + 2, "one undo step");
    let on = &placed["sheet"]["views"][0];
    assert_eq!(
        (&on["at"], &on["size"]),
        (&json!([300.0, 200.0]), &json!([40.0, 110.0]))
    );
    assert_eq!(on["frame"], json!([280.0, 145.0, 320.0, 255.0]));
    assert_eq!(on["title"], true);
    let info = ok(&mut s, "drawing_info", json!({}));
    assert_eq!(info["views"][0]["name"], "Side Section", "{info}");
    // By its id too, and the list says where it is.
    let listed = ok(&mut s, "views", json!({ "op": "list" }));
    let id = listed["views"][0]["id"].clone();
    assert_eq!(listed["views"][0]["on_sheets"][0]["index"], 0, "{listed}");
    ok(
        &mut s,
        "views",
        json!({ "op": "update", "view": id, "name": "Section A" }),
    );
    let sheets = ok(&mut s, "sheets", json!({ "op": "list" }));
    assert_eq!(
        sheets["sheets"][0]["views"][0]["name"], "Section A",
        "{sheets}"
    );
    assert_eq!(sheets["sheets"][0]["paper"], "A2");
    ok(&mut s, "undo", json!({}));
    let sheets = ok(&mut s, "sheets", json!({ "op": "list" }));
    assert_eq!(sheets["sheets"][0]["views"][0]["name"], "Side Section");
}

/// Two views are resized, moved and lined up: frames by their edges, drawings by a point of
/// the model in each.
#[test]
fn views_on_a_sheet_are_resized_moved_and_aligned() {
    let mut s = Session::new();
    cabinet(&mut s);
    for (name, region) in [
        ("Front", [-100, -100, 1000, 2100]),
        ("Side", [1400, 200, 2200, 2400]),
    ] {
        ok(
            &mut s,
            "views",
            json!({ "op": "create", "name": name, "region": region, "scale": "1:10" }),
        );
    }
    ok(
        &mut s,
        "sheets",
        json!({ "op": "place", "sheet": "Sheet 1", "view": "Front", "at": [150, 200] }),
    );
    ok(
        &mut s,
        "sheets",
        json!({ "op": "place", "sheet": "Sheet 1", "view": "Side", "at": [400, 150] }),
    );
    // A smaller crop: the frame shrinks about its middle on the paper.
    let v = ok(
        &mut s,
        "views",
        json!({ "op": "update", "view": "Side", "region": [1450, 250, 2150, 2350] }),
    );
    assert_eq!(v["view"]["paper_size"], json!([70.0, 210.0]));
    // Moved by, and to.
    let v = ok(
        &mut s,
        "sheets",
        json!({ "op": "move", "sheet": "Sheet 1", "view": "Side", "by": [10, 5] }),
    );
    assert_eq!(v["sheet"]["views"][1]["at"], json!([410.0, 155.0]), "{v}");
    let v = ok(
        &mut s,
        "sheets",
        json!({ "op": "move", "sheet": "Sheet 1", "index": 1, "at": [420, 300] }),
    );
    assert_eq!(v["sheet"]["views"][1]["at"], json!([420.0, 300.0]), "{v}");
    // Frames: bottoms in line.
    let steps = s.editor.history.recorded();
    let v = ok(
        &mut s,
        "sheets",
        json!({ "op": "align", "sheet": "Sheet 1", "view": "Side", "to_view": "Front", "how": "bottom" }),
    );
    assert_eq!(s.editor.history.recorded(), steps + 1, "one undo step");
    let views = &v["sheet"]["views"];
    assert!(
        near(num(&views[1]["frame"][1]), num(&views[0]["frame"][1])),
        "{v}"
    );
    assert_eq!(views[0]["at"], json!([150.0, 200.0]), "the other stays");
    // Drawings: the side's floor (y 300 in the model) level with the front's (y 0).
    let v = ok(
        &mut s,
        "sheets",
        json!({ "op": "align", "sheet": "Sheet 1", "view": "Side", "to_view": "Front", "how": "level",
                "model_point": [1500, 300], "to_model_point": [0, 0] }),
    );
    let (front, side) = (&v["sheet"]["views"][0], &v["sheet"]["views"][1]);
    // Where a model y is on the paper through a placed view at 1:10.
    let paper_y = |p: &Value, y: f64| {
        let mid = (num(&p["region"][1]) + num(&p["region"][3])) / 2.0;
        num(&p["at"][1]) + (y - mid) / 10.0
    };
    assert!(near(paper_y(side, 300.0), paper_y(front, 0.0)), "{v}");
    assert!(
        near(num(&side["at"][0]), 420.0),
        "level moves it up and down only"
    );
    // Without points, views of one scale line up on the same point of the model.
    ok(
        &mut s,
        "sheets",
        json!({ "op": "align", "sheet": "Sheet 1", "view": "Side", "to_view": "Front", "how": "level" }),
    );
    let v = ok(&mut s, "sheets", json!({ "op": "list" }));
    let (front, side) = (&v["sheets"][0]["views"][0], &v["sheets"][0]["views"][1]);
    assert!(near(paper_y(side, 0.0), paper_y(front, 0.0)), "{v}");
    // What can't be.
    let e = err(
        &mut s,
        "sheets",
        json!({ "op": "align", "sheet": "Sheet 1", "view": "Side", "to_view": "Side", "how": "left" }),
    );
    assert!(e.contains("itself"), "{e}");
    let e = err(
        &mut s,
        "sheets",
        json!({ "op": "move", "sheet": "Sheet 1", "view": "Side" }),
    );
    assert!(e.contains("`at` or `by`"), "{e}");
    let e = err(
        &mut s,
        "sheets",
        json!({ "op": "move", "sheet": "Sheet 9", "view": "Side", "by": [1, 1] }),
    );
    assert!(e.contains("Sheet 1"), "the sheets there are: {e}");
    // Off the sheet again: the view stays.
    let v = ok(
        &mut s,
        "sheets",
        json!({ "op": "remove", "sheet": "Sheet 1", "view": "Side" }),
    );
    assert_eq!(v["sheet"]["views"].as_array().map(Vec::len), Some(1), "{v}");
    assert_eq!(
        ok(&mut s, "views", json!({ "op": "list" }))["views"]
            .as_array()
            .map(Vec::len),
        Some(2)
    );
}

/// A view shows the model's dimensions when told to, and leaves chosen ones out by itself:
/// the model and the other view keep them.
#[test]
fn a_view_shows_dimensions_and_hides_chosen_ones_alone() {
    let mut s = Session::new();
    let (front_dim, side_dim) = cabinet(&mut s);
    let whole = [-200, -400, 2300, 2500];
    for name in ["View 1", "View 2"] {
        ok(
            &mut s,
            "views",
            json!({ "op": "create", "name": name, "region": whole, "scale": "1:20" }),
        );
    }
    let v = ok(
        &mut s,
        "views",
        json!({ "op": "update", "view": "View 1", "shows": { "dimensions": true } }),
    );
    assert_eq!(v["view"]["shows"]["dimensions"], true, "{v}");
    assert!(
        v["view"]["note"].is_string(),
        "off the drawing's scale, said: {v}"
    );
    let steps = s.editor.history.recorded();
    let v = ok(
        &mut s,
        "views",
        json!({ "op": "hide", "view": "View 1", "ids": [side_dim] }),
    );
    assert_eq!(s.editor.history.recorded(), steps + 1, "one undo step");
    assert_eq!(v["view"]["hidden"], json!([side_dim]), "{v}");
    // Only in that view.
    let views = ok(&mut s, "views", json!({ "op": "list" }));
    assert_eq!(views["views"][1]["hidden"], json!([]), "{views}");
    let c = ok(&mut s, "list_constraints", json!({ "type": "distance" }));
    assert!(
        !c.to_string().contains("\"hidden\""),
        "the model shows it still: {c}"
    );
    let v = ok(
        &mut s,
        "views",
        json!({ "op": "show", "view": "View 1", "ids": [side_dim] }),
    );
    assert_eq!(v["view"]["hidden"], json!([]), "{v}");
    // A text and a curve too; a point isn't something a view shows.
    let text = ok(&mut s, "add_text", json!({ "text": "A", "at": [0, -200] }))["id"].clone();
    let v = ok(
        &mut s,
        "views",
        json!({ "op": "hide", "view": "View 1", "ids": [text, front_dim] }),
    );
    assert_eq!(v["view"]["hidden"].as_array().map(Vec::len), Some(2), "{v}");
    let e = err(
        &mut s,
        "views",
        json!({ "op": "hide", "view": "View 1", "ids": ["e1"] }),
    );
    assert!(e.contains("isn't something a view shows"), "{e}");
    let e = err(
        &mut s,
        "views",
        json!({ "op": "hide", "view": "View 7", "ids": [text] }),
    );
    assert!(e.contains("View 1"), "the views there are: {e}");
    let e = err(
        &mut s,
        "views",
        json!({ "op": "update", "view": "View 1", "shows": { "dimension": true } }),
    );
    assert!(e.contains("dimensions"), "{e}");
}

/// A sheet dimension is added through a view, listed with where it is, and its line moved
/// with its number still on it.
#[test]
fn a_sheet_dimension_is_added_and_its_line_moved() {
    let mut s = Session::new();
    cabinet(&mut s);
    ok(
        &mut s,
        "views",
        json!({ "op": "create", "name": "Front", "region": [-100, -400, 1000, 2100], "scale": "1:20" }),
    );
    ok(
        &mut s,
        "sheets",
        json!({ "op": "place", "sheet": "Sheet 1", "view": "Front", "at": [200, 200] }),
    );
    let lines = ok(
        &mut s,
        "list_entities",
        json!({ "kind": "line", "within": [-10, -10, 910, 2010] }),
    );
    let left = (lines["entities"].as_array().into_iter().flatten())
        .find(|l| l.to_string().contains("2000"))
        .map(|l| l["id"].clone())
        .expect("an upright side");
    let steps = s.editor.history.recorded();
    let made = ok(
        &mut s,
        "sheet_dimensions",
        json!({ "op": "add", "sheet": "Sheet 1", "view": "Front",
                "dimensions": [{ "type": "length", "line": left, "label_offset": [-12, 0] }] }),
    );
    assert_eq!(s.editor.history.recorded(), steps + 1, "one undo step");
    let d = &made["dimensions"][0];
    let id = d["id"].clone();
    assert_eq!(
        (&d["type"], &d["value"]),
        (&json!("distance"), &json!(2000.0)),
        "{d}"
    );
    assert_eq!(d["label_offset"], json!([-12.0, 0.0]), "{d}");
    assert_eq!(d["view"], made["dimensions"][0]["view"]);
    // It isn't one of the model's.
    let c = ok(&mut s, "list_constraints", json!({ "type": "distance" }));
    assert_eq!(c["constraints"].as_array().map(Vec::len), Some(2), "{c}");
    // Its line 30 mm left of what it measures, by a place on the paper.
    let anchor = d["anchor"].clone();
    let to = [num(&anchor[0]) - 30.0, num(&anchor[1])];
    let moved = ok(
        &mut s,
        "sheet_dimensions",
        json!({ "op": "update", "sheet": "Sheet 1", "id": id, "label_at": to, "suffix": " CLR" }),
    );
    let d = &moved["dimensions"][0];
    assert_eq!(d["label_offset"], json!([-30.0, 0.0]), "{d}");
    assert!(d["label_spot"].is_null(), "its number is on its line: {d}");
    assert_eq!(d["suffix"], " CLR");
    let listed = ok(
        &mut s,
        "sheet_dimensions",
        json!({ "op": "list", "sheet": "Sheet 1" }),
    );
    assert_eq!(
        listed["dimensions"].as_array().map(Vec::len),
        Some(1),
        "{listed}"
    );
    let sheets = ok(&mut s, "sheets", json!({ "op": "list" }));
    assert_eq!(sheets["sheets"][0]["sheet_dimensions"], 1);
    let e = err(
        &mut s,
        "sheet_dimensions",
        json!({ "op": "update", "sheet": "Sheet 1", "id": "a99999", "label_offset": [1, 1] }),
    );
    assert!(e.contains("isn't on that sheet"), "{e}");
    ok(
        &mut s,
        "sheet_dimensions",
        json!({ "op": "delete", "sheet": "Sheet 1", "ids": [id] }),
    );
    let listed = ok(
        &mut s,
        "sheet_dimensions",
        json!({ "op": "list", "sheet": "Sheet 1" }),
    );
    assert_eq!(listed["dimensions"], json!([]));
}

/// `render` with a sheet is a picture of the sheet as it prints, the size of its paper, with
/// the view's drawing where its frame is.
#[test]
fn render_gives_a_picture_of_a_sheet() {
    let mut s = Session::new();
    cabinet(&mut s);
    ok(
        &mut s,
        "views",
        json!({ "op": "create", "name": "Front", "region": [-100, -100, 1000, 2100], "scale": "1:20" }),
    );
    ok(
        &mut s,
        "sheets",
        json!({ "op": "place", "sheet": "Sheet 1", "view": "Front", "at": [150, 250] }),
    );
    let out = s.call("render", &json!({ "sheet": "Sheet 1", "width": 1188 }));
    assert!(!out.is_error, "{}", out.json);
    // A2 landscape: 594 × 420 mm, two pixels to the millimetre.
    assert_eq!(
        (&out.json["width"], &out.json["height"]),
        (&json!(1188), &json!(840))
    );
    assert_eq!(out.json["paper_size"], json!([594.0, 420.0]));
    assert_eq!(out.json["views"][0]["name"], "Front");
    let img = tiny_skia::Pixmap::decode_png(&out.image.expect("an image")).expect("decodes");
    // The cabinet's left side: x 0 in the model is 150 - 450/20 = 127.5 mm on the paper,
    // between y 250 - 1000/20 = 200 and 300 mm.
    let dark = |x: f64, y: f64| {
        let (px, py) = ((x * 2.0) as u32, ((420.0 - y) * 2.0) as u32);
        (px.saturating_sub(2)..=px + 2).any(|i| img.pixel(i, py).is_some_and(|p| p.red() < 160))
    };
    assert!(dark(127.5, 250.0), "the view's drawing is in its frame");
    assert!(!dark(140.0, 250.0), "and the cabinet's inside is clear");
    let e = {
        let out = s.call("render", &json!({ "sheet": "Sheet 1", "labels": "all" }));
        assert!(out.is_error);
        out.json["error"].to_string()
    };
    assert!(e.contains("not of a sheet"), "{e}");
}

/// A dimension's label offset is listed, and its number goes back on its line with null.
#[test]
fn a_dimensions_label_is_listed_and_put_back_on_its_line() {
    let mut s = Session::new();
    let (front, _) = cabinet(&mut s);
    ok(
        &mut s,
        "set_dimension",
        json!({ "id": front, "label_offset": [0, -150], "label_spot": [20, 5] }),
    );
    let c = ok(&mut s, "list_constraints", json!({ "type": "distance" }));
    let d = (c["constraints"].as_array().into_iter().flatten())
        .find(|d| d["id"] == json!(front))
        .cloned()
        .expect("the dimension");
    assert_eq!(d["label_offset"], json!([0.0, -150.0]), "{d}");
    assert_eq!(d["label_spot"], json!([20.0, 5.0]), "{d}");
    let v = ok(
        &mut s,
        "set_dimension",
        json!({ "id": front, "label_spot": null }),
    );
    assert!(v["dimension"]["label_spot"].is_null(), "{v}");
    assert_eq!(v["dimension"]["label_offset"], json!([0.0, -150.0]));
}

/// A view locked on its sheet isn't moved or taken off by the tools.
#[test]
fn a_locked_view_stays_where_it_is() {
    let mut s = Session::new();
    cabinet(&mut s);
    ok(
        &mut s,
        "views",
        json!({ "op": "create", "name": "Front", "region": [-100, -100, 1000, 2100] }),
    );
    ok(
        &mut s,
        "sheets",
        json!({ "op": "place", "sheet": "Sheet 1", "view": "Front", "at": [150, 250] }),
    );
    let (id, mut sheet) = (s.editor.doc.sheets().next())
        .map(|(id, sh)| (id, sh.clone()))
        .expect("a sheet");
    let item = sheet.view_item(0).expect("its view");
    sheet.locked.insert(item);
    s.editor.doc.set_sheet(id, sheet);
    for op in ["move", "remove"] {
        let e = err(
            &mut s,
            "sheets",
            json!({ "op": op, "sheet": "Sheet 1", "view": "Front", "by": [5, 5] }),
        );
        assert!(e.contains("locked"), "{op}: {e}");
    }
}

/// An ANSI D sheet the long way round, with its number, name and title block, in one call.
#[test]
fn an_ansi_d_landscape_sheet_is_made_with_its_title_block_filled_in() {
    let mut s = Session::new();
    let steps = s.editor.history.recorded();
    let v = ok(
        &mut s,
        "sheets",
        json!({ "op": "create", "name": "Sections", "paper": "ANSI-D", "portrait": false,
                "fields": { "number": "A-103", "title": "Cabinet sections", "status": "For review", "author": "AB" } }),
    );
    assert_eq!(s.editor.history.recorded(), steps + 1, "one undo step");
    let sheet = &v["sheet"];
    assert_eq!(
        (&sheet["name"], &sheet["portrait"]),
        (&json!("Sections"), &json!(false))
    );
    let size = &sheet["size"];
    assert!(
        (num(&size[0]) - 863.6).abs() < 1.0 && (num(&size[1]) - 558.8).abs() < 1.0,
        "34 x 22 in: {size}"
    );
    let f = &sheet["fields"];
    assert_eq!(
        [&f["number"], &f["title"], &f["status"], &f["author"]],
        ["A-103", "Cabinet sections", "For review", "AB"]
            .map(|t| json!(t))
            .each_ref()
    );
    let v = ok(
        &mut s,
        "sheets",
        json!({ "op": "update", "sheet": sheet["id"], "name": "Sections and elevations", "fields": { "status": "Issued" } }),
    );
    let sheet = &v["sheet"];
    assert_eq!(sheet["name"], "Sections and elevations");
    assert_eq!(
        (&sheet["fields"]["status"], &sheet["fields"]["number"]),
        (&json!("Issued"), &json!("A-103"))
    );
}

/// A view is made and put beside another in one undo step, with their floor lines level and
/// their titles at one height, though its region starts higher over the floor.
#[test]
fn a_view_is_made_and_placed_beside_another_in_one_step() {
    let mut s = Session::new();
    cabinet(&mut s);
    ok(
        &mut s,
        "views",
        json!({ "op": "create", "name": "Front", "region": [-100, -150, 1000, 2100], "scale": "1:20",
                "place": { "sheet": "Sheet 1", "at": [150, 250] } }),
    );
    let steps = s.editor.history.recorded();
    // The side stands on y = 300, and its region starts 50 under that.
    let v = ok(
        &mut s,
        "views",
        json!({ "op": "create", "name": "Side", "region": [1400, 250, 2200, 2400], "scale": "1:20",
                "place": { "sheet": "Sheet 1", "right_of": "Front", "gap": 30,
                           "model_point": [1500, 300], "to_model_point": [0, 0] } }),
    );
    assert_eq!(s.editor.history.recorded(), steps + 1, "one undo step");
    let views = &v["placed"]["sheet"]["views"];
    let frame = |k: usize, i: usize| num(&views[k]["frame"][i]);
    assert!(near(frame(1, 0) - frame(0, 2), 30.0), "{views}");
    assert!(
        near(frame(0, 1), frame(1, 1)),
        "the titles are level: {views}"
    );
    // A floor's height on the paper: the frame's bottom and so far up it.
    let floor = |k: usize, y: f64| frame(k, 1) + (y - num(&views[k]["region"][1])) / 20.0;
    assert!(near(floor(0, 0.0), floor(1, 300.0)), "{views}");
    // Its crop was made longer for it, and its top stayed.
    assert_eq!(v["placed"]["longer"]["name"], "Side", "{v}");
    assert_eq!(
        v["view"]["region"],
        json!([1400.0, 150.0, 2200.0, 2400.0]),
        "{v}"
    );
    ok(&mut s, "undo", json!({}));
    assert_eq!(
        s.editor.doc.views().count(),
        1,
        "the view and its place went together"
    );
    // What can't be done leaves no view behind.
    let e = err(
        &mut s,
        "views",
        json!({ "op": "create", "region": [0, 0, 10, 10], "place": { "sheet": "Sheet 1", "right_of": "Nowhere" } }),
    );
    assert!(
        e.contains("place") && s.editor.doc.views().count() == 1,
        "{e}"
    );
    let e = err(
        &mut s,
        "views",
        json!({ "op": "create", "region": [0, 0, 10, 10], "place": { "sheet": "Sheet 1", "at": [1, 1], "above": "Front" } }),
    );
    assert!(e.contains("give one of"), "{e}");
}

/// Lining two drawings up with `titles` keeps their titles in line, whichever of the two views
/// reaches lower: a crop is made longer, never shorter.
#[test]
fn drawings_are_lined_up_with_their_titles() {
    for lower in [0, 1] {
        let mut s = Session::new();
        cabinet(&mut s);
        let under = |k: usize| if k == lower { 200.0 } else { 40.0 };
        for (name, region, at) in [
            ("Front", [-100.0, -under(0), 1000.0, 2100.0], [150, 250]),
            (
                "Side",
                [1400.0, 300.0 - under(1), 2200.0, 2400.0],
                [300, 220],
            ),
        ] {
            ok(
                &mut s,
                "views",
                json!({ "op": "create", "name": name, "region": region, "scale": "1:20",
                        "place": { "sheet": "Sheet 1", "at": at } }),
            );
        }
        let before = ok(&mut s, "sheets", json!({ "op": "list" }));
        let steps = s.editor.history.recorded();
        let v = ok(
            &mut s,
            "sheets",
            json!({ "op": "align", "sheet": "Sheet 1", "view": "Side", "to_view": "Front", "how": "level",
                    "model_point": [1500, 300], "to_model_point": [0, 0], "titles": true }),
        );
        assert_eq!(s.editor.history.recorded(), steps + 1, "one undo step");
        let views = &v["sheet"]["views"];
        let get = |views: &Value, k: usize, key: &str, i: usize| num(&views[k][key][i]);
        let floor = |views: &Value, k: usize, y: f64| {
            get(views, k, "frame", 1) + (y - get(views, k, "region", 1)) / 20.0
        };
        assert!(
            near(get(views, 0, "frame", 1), get(views, 1, "frame", 1)),
            "{views}"
        );
        assert!(
            near(floor(views, 0, 0.0), floor(views, 1, 300.0)),
            "{views}"
        );
        // The first drawing hasn't moved on the paper.
        let was = &before["sheets"][0]["views"];
        assert!(near(floor(views, 0, 0.0), floor(was, 0, 0.0)), "{views}");
        let longer = if lower == 0 { "Side" } else { "Front" };
        assert_eq!(v["longer"]["name"], longer, "{v}");
        for (k, y) in [(0, 0.0), (1, 300.0)] {
            assert!(near(get(views, k, "region", 1), y - 200.0), "{views}");
        }
    }
    let mut s = Session::new();
    cabinet(&mut s);
    for x in [100, 300] {
        ok(
            &mut s,
            "views",
            json!({ "op": "create", "region": [0, 0, 900, 2000], "place": { "sheet": "Sheet 1", "at": [x, 200] } }),
        );
    }
    let e = err(
        &mut s,
        "sheets",
        json!({ "op": "align", "sheet": "Sheet 1", "index": 1, "to_index": 0, "how": "top", "titles": true }),
    );
    assert!(e.contains("level"), "{e}");
}
