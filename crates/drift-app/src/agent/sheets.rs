//! Views of the model and the sheets they are placed on: what Drift's View tool, Views list
//! and sheet editor do, by name and number instead of by dragging.

use drift_core::{
    AnnotationRef, Bounds, DVec2, Document, PaperSize, PaperSymbol, PlacedView, Sheet,
    SheetAnnotation, SheetId, View, ViewId, ViewThing, Viewport,
};
use drift_edit::editor::Editor;
use serde_json::{Value, json};

use super::args::{self, AnyId};
use super::{Res, Session};
use crate::app::sheets_ui::{ViewGrip, dragged_view};

fn view_name(id: ViewId) -> String {
    format!("v{}", id.0)
}

/// A view by id (`"v3"`) or by name.
pub(super) fn view(doc: &Document, v: &Value) -> Result<ViewId, String> {
    let named = v.as_str().and_then(|name| {
        let mut found = doc.views().filter(|(_, x)| x.name == name);
        let first = found.next();
        // (Two of one name: say which by id.)
        first.filter(|_| found.next().is_none()).map(|(id, _)| id)
    });
    if let Some(id) = named {
        return Ok(id);
    }
    let id = v
        .as_str()
        .and_then(|s| s.trim().strip_prefix('v'))
        .and_then(|n| n.parse().ok())
        .map(ViewId)
        .filter(|id| doc.view(*id).is_some());
    id.ok_or_else(|| {
        let have: Vec<String> = doc
            .views()
            .map(|(id, x)| format!("{} \"{}\"", view_name(id), x.name))
            .collect();
        if have.is_empty() {
            format!("no view {v}: the drawing has no views (views create makes one)")
        } else {
            format!(
                "no view {v} (by id or by a name only one has): there are {}",
                have.join(", ")
            )
        }
    })
}

/// A sheet by id (`"s2"`) or by name.
pub(super) fn sheet(doc: &Document, v: &Value) -> Result<SheetId, String> {
    let named = v.as_str().and_then(|name| {
        let mut found = doc.sheets().filter(|(_, s)| s.name == name);
        let first = found.next();
        first.filter(|_| found.next().is_none()).map(|(id, _)| id)
    });
    if let Some(id) = named {
        return Ok(id);
    }
    let id = v
        .as_str()
        .and_then(|s| s.trim().strip_prefix('s'))
        .and_then(|n| n.parse().ok())
        .map(SheetId)
        .filter(|id| doc.sheet(*id).is_some());
    id.ok_or_else(|| {
        let have: Vec<String> = doc
            .sheets()
            .map(|(id, s)| format!("{id} \"{}\"", s.name))
            .collect();
        if have.is_empty() {
            format!("no sheet {v}: the drawing has no sheets (sheets create makes one)")
        } else {
            format!(
                "no sheet {v} (by id or by a name only one has): there are {}",
                have.join(", ")
            )
        }
    })
}

fn need<'a>(a: &'a Value, key: &str, op: &str) -> Result<&'a Value, String> {
    a.get(key)
        .filter(|v| !v.is_null())
        .ok_or(format!("{op} needs `{key}`"))
}

fn region(a: &Value, key: &str) -> Result<Option<Bounds>, String> {
    let bad = || format!("`{key}` is [min_x, min_y, max_x, max_y] in mm, with a size");
    match a.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Array(v)) if v.len() == 4 => {
            let n: Vec<f64> = v
                .iter()
                .filter_map(Value::as_f64)
                .filter(|x| x.is_finite())
                .collect();
            if n.len() != 4 || n[0] == n[2] || n[1] == n[3] {
                return Err(bad());
            }
            Ok(Some(Bounds {
                min: DVec2::new(n[0].min(n[2]), n[1].min(n[3])),
                max: DVec2::new(n[0].max(n[2]), n[1].max(n[3])),
            }))
        }
        Some(_) => Err(bad()),
    }
}

/// A scale as `"1:50"`, `"1/4\" = 1'-0\""` or the n of 1:n.
fn scale(a: &Value, key: &str) -> Result<Option<f64>, String> {
    let n = match a.get(key) {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::String(t)) => drift_core::sheets::parse_scale(t).map_err(|e| e.0)?,
        Some(Value::Number(n)) => {
            drift_core::sheets::parse_scale(&n.to_string()).map_err(|e| e.0)?
        }
        Some(_) => return Err(format!("`{key}` is like \"1:50\", or the n of 1:n")),
    };
    // (1/4" = 1'-0" is 1:48, not 1:47.99999999999999.)
    let n = if (n - n.round()).abs() < 1e-9 * n {
        n.round()
    } else {
        n
    };
    Ok(Some(n))
}

fn imperial(doc: &Document) -> bool {
    !doc.units().length.is_metric()
}

pub(super) use super::laid::box_json as bounds_json;

/// What a view shows, as `shows` names it.
const SHOWS: [&str; 6] = [
    "dimensions",
    "notes",
    "construction",
    "fills",
    "text",
    "opening_marks",
];

/// Set a view's switches from `shows`. Whether Dimensions or Notes was among them.
fn set_shows(view: &mut View, a: &Value) -> Result<bool, String> {
    let Some(shows) = a.get("shows").filter(|v| !v.is_null()) else {
        return Ok(false);
    };
    let Some(o) = shows.as_object() else {
        return Err("`shows` is an object, like {\"dimensions\": true}".into());
    };
    let mut annotated = false;
    for (k, v) in o {
        let on = v
            .as_bool()
            .ok_or(format!("`shows.{k}` must be true or false"))?;
        match k.as_str() {
            "dimensions" => (view.dimensions, annotated) = (on, true),
            "notes" => (view.notes, annotated) = (on, true),
            "construction" => view.construction = on,
            "fills" => view.fills = on,
            "text" => view.texts = on,
            "opening_marks" => view.opening_marks = on,
            other => {
                return Err(format!(
                    "`shows` has no `{other}` (it has {})",
                    SHOWS.join(", ")
                ));
            }
        }
    }
    Ok(annotated)
}

fn describe_view(doc: &Document, id: ViewId, v: &View) -> Value {
    let layers: Vec<String> = (v.hidden_layers.iter())
        .filter_map(|l| doc.layer(*l).map(|x| x.name.clone()))
        .collect();
    let on: Vec<Value> = doc
        .placements(id)
        .map(|(s, index)| json!({ "sheet": s.to_string(), "index": index }))
        .collect();
    let mut out = json!({
        "id": view_name(id),
        "name": v.name,
        "scale": drift_core::sheets::scale_label(v.scale, imperial(doc)),
        "scale_n": args::num(v.scale),
        "region": bounds_json(v.crop()),
        "paper_size": args::pt(v.paper_size()),
        "shows": {
            "dimensions": v.dimensions, "notes": v.notes, "construction": v.construction,
            "fills": v.fills, "text": v.texts, "opening_marks": v.opening_marks,
        },
        "hidden_layers": layers,
        "hidden": v.hidden_things.iter().map(ToString::to_string).collect::<Vec<_>>(),
        "on_sheets": on,
    });
    if v.annotated_off_scale(doc.draft_style().scale) {
        out["note"] = json!(format!(
            "it shows the model's dimensions or notes at {}, but they are laid out for the \
             drawing's scale, {}: they may crowd or spread",
            drift_core::sheets::scale_label(v.scale, imperial(doc)),
            drift_core::sheets::scale_label(doc.draft_style().scale, imperial(doc)),
        ));
    }
    out
}

/// What `ids` are to a view: each thing it can leave out.
fn things(doc: &Document, a: &Value) -> Result<Vec<ViewThing>, String> {
    let mut out = Vec::new();
    for v in args::array(a, "ids")? {
        let thing = match args::any_id(doc, v).map_err(|e| format!("`ids`: {e}"))? {
            AnyId::Entity(e) => ViewThing::Curve(e),
            AnyId::Text(t) => ViewThing::Text(t),
            AnyId::Instance(i) => ViewThing::Copy(i),
            AnyId::Fill(f) => ViewThing::Fill(f),
            AnyId::Wall(w) => ViewThing::Wall(w),
            AnyId::Opening(o) => ViewThing::Opening(o),
            AnyId::Constraint(c) => ViewThing::Mark(AnnotationRef::Dimension(c)),
        };
        if !doc.thing_exists(thing) {
            return Err(format!(
                "`ids`: {v} isn't something a view shows or leaves out (curves, texts, fills, \
                 block copies, walls, openings and dimensions are)"
            ));
        }
        out.push(thing);
    }
    if out.is_empty() {
        return Err("`ids` is empty".into());
    }
    Ok(out)
}

/// What a `views` call is, for its undo step.
pub(super) fn views_label(a: &Value) -> &'static str {
    match a.get("op").and_then(Value::as_str) {
        Some("create") => "view",
        Some("update") => "change view",
        Some("hide") => "hide in view",
        Some("show") => "show in view",
        Some("delete") => "delete view",
        _ => "views",
    }
}

pub(super) fn views(s: &mut Session, a: &Value) -> Res {
    let op = args::str_(a, "op")?;
    let ed = &mut s.editor;
    match op {
        "list" => {
            let doc = &ed.doc;
            let list: Vec<Value> = doc
                .views()
                .map(|(id, v)| describe_view(doc, id, v))
                .collect();
            Ok(json!({ "views": list }))
        }
        "create" => {
            let crop = region(a, "region")?.ok_or("create needs `region`")?;
            let drawing = ed.doc.draft_style().scale;
            // (As the View tool: the last view's scale, or the drawing's.)
            let n = match scale(a, "scale")? {
                Some(n) => n,
                None => ed.doc.views().last().map_or(drawing, |(_, v)| v.scale),
            };
            let name = match args::opt_str(a, "name")? {
                Some(name) => name.to_owned(),
                None => drift_edit::tools::view::next_view_name(&ed.doc),
            };
            let mut view = View::new(name, crop, n).annotated_for(drawing);
            set_shows(&mut view, a)?;
            ed.doc.begin();
            let id = ed.doc.add_view(view);
            ed.commit("View");
            let doc = &ed.doc;
            if doc.view(id).is_none() {
                return Err("the view wasn't made".into());
            }
            let mut out = json!({});
            // On a sheet too, in the same step.
            if let Some(place) = a.get("place").filter(|v| !v.is_null()) {
                if !place.is_object() {
                    return Err(
                        "`place` is an object, like {\"sheet\": \"s1\", \"right_of\": \"v2\"}"
                            .into(),
                    );
                }
                let on = sheet(&ed.doc, need(place, "sheet", "place")?)
                    .map_err(|e| format!("`place`: {e}"))?;
                let placed = place_view(ed, on, id, place).map_err(|e| format!("`place`: {e}"))?;
                out["placed"] = placed;
                let sh = ed.doc.sheet(on).ok_or("no such sheet")?;
                out["placed"]["sheet"] = describe_sheet(&ed.doc, on, sh);
            }
            let doc = &ed.doc;
            let v = doc.view(id).ok_or("the view wasn't made")?;
            out["view"] = describe_view(doc, id, v);
            Ok(out)
        }
        "update" => {
            let id = view(&ed.doc, need(a, "view", op)?)?;
            let mut v = ed.doc.view(id).cloned().ok_or("no such view")?;
            let drawing = ed.doc.draft_style().scale;
            // Dimensions and notes that nobody has switched by hand go by the scale (#426).
            let follows = v.has_default_switches(drawing);
            if let Some(name) = args::opt_str(a, "name")? {
                v.name = name.to_owned();
            }
            if let Some(crop) = region(a, "region")? {
                (v.center, v.size) = (crop.center(), crop.size());
            }
            let rescaled = match scale(a, "scale")? {
                Some(n) => {
                    v.scale = n;
                    true
                }
                None => false,
            };
            if rescaled && follows {
                v = v.annotated_for(drawing);
            }
            set_shows(&mut v, a)?;
            if let Some(Value::Array(list)) = a.get("hidden_layers") {
                v.hidden_layers = list
                    .iter()
                    .map(|l| args::layer(&ed.doc, l))
                    .collect::<Result<_, _>>()?;
            }
            ed.doc.begin();
            ed.doc.set_view(id, v);
            ed.commit("Change view");
            let doc = &ed.doc;
            let v = doc.view(id).ok_or("no such view")?;
            Ok(json!({ "view": describe_view(doc, id, v) }))
        }
        "hide" | "show" => {
            let id = view(&ed.doc, need(a, "view", op)?)?;
            let what = things(&ed.doc, a)?;
            let changed = ed.hide_in_view(id, &what, op == "hide");
            let doc = &ed.doc;
            let v = doc.view(id).ok_or("no such view")?;
            let mut out = json!({ "view": describe_view(doc, id, v), "changed": changed });
            if op == "show"
                && !v.dimensions
                && (what.iter()).any(|t| matches!(t, ViewThing::Mark(_)))
            {
                out["note"] = json!(
                    "the view doesn't show the model's dimensions at all: turn them on with \
                     update and `shows`: {\"dimensions\": true}"
                );
            }
            Ok(out)
        }
        "delete" => {
            let id = view(&ed.doc, need(a, "view", op)?)?;
            let sheets = ed.doc.sheets_showing(id).len();
            ed.doc.begin();
            ed.doc.remove_view(id);
            ed.commit("Delete view");
            Ok(json!({ "deleted": view_name(id), "taken_off_sheets": sheets }))
        }
        other => Err(format!(
            "unknown op `{other}` (list, create, update, hide, show or delete)"
        )),
    }
}

fn describe_placed(doc: &Document, index: usize, p: &PlacedView) -> Value {
    let frame = p.frame.bounds();
    json!({
        "index": index,
        "view": view_name(p.id),
        "name": p.name,
        "number": p.number,
        "at": args::pt(p.frame.at),
        "size": args::pt(p.frame.size),
        "frame": bounds_json(frame),
        "scale": drift_core::sheets::scale_label(p.scale, imperial(doc)),
        "region": bounds_json(p.crop()),
        "title": p.title,
        "border": p.border,
        "shows": { "dimensions": p.dimensions, "notes": p.notes },
    })
}

fn describe_sheet(doc: &Document, id: SheetId, sh: &Sheet) -> Value {
    let placed = doc.placed_views(sh);
    let f = sh.fields_with(doc.project());
    let dims = (sh.annotations.values())
        .filter(|x| matches!(x, SheetAnnotation::Dimension { .. }))
        .count();
    json!({
        "id": id.to_string(),
        "name": sh.name,
        "paper": sh.paper.key(),
        "portrait": sh.portrait,
        "size": args::pt(sh.size()),
        "view_area": bounds_json(drift_draft::sheet::view_area(sh)),
        "title_block": sh.title_block.key(),
        "fields": {
            "title": f.title, "number": f.number, "author": f.author, "checked": f.checked,
            "date": f.date, "company": f.company, "material": f.material, "status": f.status,
        },
        "views": placed.iter().enumerate().map(|(i, p)| describe_placed(doc, i, p)).collect::<Vec<_>>(),
        "sheet_dimensions": dims,
        "notes": super::notes::count(sh),
        "annotations": sh.annotations.len(),
    })
}

/// Set a sheet's own settings from a call.
fn sheet_props(sh: &mut Sheet, a: &Value) -> Result<(), String> {
    if let Some(name) = args::opt_str(a, "name")? {
        sh.name = name.to_owned();
    }
    match a.get("paper") {
        None | Some(Value::Null) => {}
        Some(Value::String(key)) => {
            sh.paper = PaperSize::parse(&key.trim().to_ascii_uppercase()).ok_or(format!(
                "no paper size `{key}` (A4, A3, A2, A1, A0, ANSI-A to ANSI-E, or [width, \
                 height] in mm)"
            ))?;
        }
        Some(v) => {
            let size = args::vec2(v).map_err(|_| {
                "`paper` is a size's name (\"A3\", \"ANSI-D\") or [width, height] in mm".to_owned()
            })?;
            if size.min_element() <= 0.0 {
                return Err("`paper`: a sheet has a width and a height".into());
            }
            // (Its long side first: `portrait` says which way up it is.)
            sh.paper = PaperSize::Custom(size.max_element(), size.min_element());
            sh.portrait = size.y > size.x;
        }
    }
    if let Some(portrait) = args::opt_bool(a, "portrait")? {
        sh.portrait = portrait;
    }
    if let Some(fields) = a.get("fields").filter(|v| !v.is_null()) {
        let Some(o) = fields.as_object() else {
            return Err("`fields` is an object, like {\"title\": \"Millwork\"}".into());
        };
        for (k, v) in o {
            let text = v
                .as_str()
                .ok_or(format!("`fields.{k}` must be text"))?
                .to_owned();
            let f = &mut sh.fields;
            match k.as_str() {
                "title" => f.title = text,
                "number" => f.number = text,
                "author" => f.author = text,
                "checked" => f.checked = text,
                "date" => f.date = text,
                "company" => f.company = text,
                "material" => f.material = text,
                "status" => f.status = text,
                other => {
                    return Err(format!(
                        "`fields` has no `{other}` (it has title, number, author, checked, \
                         date, company, material, status)"
                    ));
                }
            }
        }
    }
    Ok(())
}

/// Which of a sheet's viewports a call means: by `index`, or the one showing `view` (the
/// only one: a view placed twice on one sheet is named by index).
pub(super) fn port_of(
    doc: &Document,
    sh: &Sheet,
    a: &Value,
    view_key: &str,
    index_key: &str,
) -> Result<usize, String> {
    if let Some(i) = args::opt_f64(a, index_key)? {
        let i = i as usize;
        return if i < sh.viewports.len() {
            Ok(i)
        } else {
            Err(format!(
                "`{index_key}`: the sheet has {} view(s), counted from 0",
                sh.viewports.len()
            ))
        };
    }
    let id = view(
        doc,
        a.get(view_key)
            .filter(|v| !v.is_null())
            .ok_or(format!("give `{view_key}` (a view) or `{index_key}`"))?,
    )?;
    let mut found = (sh.viewports.iter().enumerate()).filter(|(_, p)| p.view == id);
    match (found.next(), found.next()) {
        (Some((i, _)), None) => Ok(i),
        (None, _) => Err(format!(
            "{} isn't on that sheet (sheets place puts it there)",
            view_name(id)
        )),
        (Some(_), Some(_)) => Err(format!(
            "{} is on that sheet more than once: say which with `{index_key}`",
            view_name(id)
        )),
    }
}

/// Refused when viewport `index` is locked on its sheet: it stays where it is, and on it.
fn unlocked(sh: &Sheet, index: usize) -> Result<(), String> {
    if sh.view_item(index).is_some_and(|item| sh.is_locked(item)) {
        return Err("that view is locked on its sheet: unlock it in Drift first".into());
    }
    Ok(())
}

/// Move viewport `index` by `by` on the paper, with the notes and scale bars that are its
/// own (as dragging it does: a dimension through it follows the model, so it follows too).
fn shift_port(sh: &mut Sheet, index: usize, by: DVec2) {
    let own = drift_edit::sheet_copies::annotations_of_views(sh, &[index]);
    if let Some(p) = sh.viewports.get_mut(index) {
        p.at += by;
    }
    for id in own {
        let grouped = sh.group_of(drift_core::SheetItem::Annotation(id)).is_some();
        match sh.annotations.get_mut(&id) {
            Some(SheetAnnotation::Note { at, .. }) if !grouped => *at += by,
            Some(SheetAnnotation::Symbol {
                what: PaperSymbol::ScaleBar { .. },
                at,
                ..
            }) => *at += by,
            _ => {}
        }
    }
}

/// Where the top of a placed view's title is, or would be: so far under its frame.
fn title_height(v: &PlacedView) -> f64 {
    v.frame.bounds().min.y + v.caption.offset.y
}

/// Put the titles of viewports `index` and `other` of sheet `id` at one height without moving
/// either drawing: the crop of the one whose title is higher is taken further down. (Never the
/// other's cut shorter: that could cut off what it shows.) Inside an open transaction. What
/// was changed, if anything was.
fn level_titles(
    doc: &mut Document,
    id: SheetId,
    index: usize,
    other: usize,
) -> Result<Option<Value>, String> {
    let sh = doc.sheet(id).ok_or("no such sheet")?;
    let placed = doc.placed_views(sh);
    let (Some(mine), Some(theirs)) = (placed.get(index), placed.get(other)) else {
        return Err("the sheet's views can't be read".into());
    };
    let by = title_height(theirs) - title_height(mine);
    if by.abs() < 1e-9 {
        return Ok(None);
    }
    let (which, view) = if by < 0.0 {
        (index, mine)
    } else {
        (other, theirs)
    };
    if view.is_round() {
        return Err(format!(
            "\"{}\" is a round detail, whose crop can't be made longer at the bottom alone: \
             leave `titles` out",
            view.name
        ));
    }
    unlocked(sh, which)?;
    let longer = dragged_view(view, ViewGrip::Resize(0, -1), DVec2::new(0.0, -by.abs()));
    let said = json!({
        "view": view_name(view.id),
        "name": view.name,
        "region": bounds_json(longer.crop()),
        "note": "its crop was made longer at the bottom, so that the two titles are at one height with the drawings level: check that nothing unwanted came into it",
    });
    doc.set_placed_view(id, which, &longer);
    Ok(Some(said))
}

/// What to say of placed view `index` of a sheet when it reaches past the drawing area.
fn past_area(sh: &Sheet, placed: &[PlacedView], index: usize) -> Option<String> {
    let frame = placed.get(index)?.frame.bounds();
    let area = drift_draft::sheet::view_area(sh);
    let out = frame.min.x < area.min.x
        || frame.min.y < area.min.y
        || frame.max.x > area.max.x
        || frame.max.y > area.max.y;
    out.then(|| {
        format!(
            "its frame ({:.0} × {:.0} mm on paper) reaches past the sheet's drawing area: a \
             smaller scale (views update), a smaller region or a larger paper would fit it",
            frame.size().x,
            frame.size().y
        )
    })
}

/// The room left between a view and the one it is put beside (paper mm).
const BESIDE: f64 = 20.0;

/// Put view `v` on sheet `id` as a call asks: at `at`, beside a view that is there, or in a
/// free spot. One change. Its index, and what there is to say about it.
fn place_view(ed: &mut Editor, id: SheetId, v: ViewId, a: &Value) -> Result<Value, String> {
    let mut sh = ed.doc.sheet(id).cloned().ok_or("no such sheet")?;
    let size = (ed.doc.view(v)).map_or(DVec2::ZERO, View::paper_size);
    let placed = ed.doc.placed_views(&sh);
    // Beside which, on which side.
    let mut beside = None;
    for (key, way) in [
        ("right_of", DVec2::X),
        ("left_of", DVec2::NEG_X),
        ("above", DVec2::Y),
        ("below", DVec2::NEG_Y),
    ] {
        if a.get(key).is_none_or(Value::is_null) {
            continue;
        }
        if beside.is_some() || a.get("at").is_some_and(|v| !v.is_null()) {
            return Err("give one of `at`, `right_of`, `left_of`, `above` and `below`".into());
        }
        // (By its index too, where the same view is there twice.)
        let by = match a.get(key) {
            Some(n @ Value::Number(_)) => json!({ "index": n }),
            which => json!({ "view": which }),
        };
        beside = Some((port_of(&ed.doc, &sh, &by, "view", "index")?, way));
    }
    let points = ["model_point", "to_model_point"]
        .iter()
        .any(|k| a.get(k).is_some_and(|v| !v.is_null()));
    let line_up = args::opt_bool(a, "line_up")?.unwrap_or(points);
    let gap = args::opt_f64(a, "gap")?;
    if beside.is_none() && (line_up || gap.is_some()) {
        return Err(
            "`line_up`, `model_point`, `to_model_point` and `gap` go with `right_of`, \
             `left_of`, `above` or `below`"
                .into(),
        );
    }
    let at = match (beside, args::opt_vec2(a, "at")?) {
        (Some((other, way)), _) => {
            let theirs = placed
                .get(other)
                .ok_or("the sheet's views can't be read")?
                .frame
                .bounds();
            // Past its edge, with the bottoms (so the titles) or the left edges in line.
            let away = (theirs.size() + size) * 0.5 + gap.unwrap_or(BESIDE).max(0.0);
            let mut at = theirs.min + size * 0.5;
            if way.x != 0.0 {
                at.x = theirs.center().x + way.x * away.x;
            } else {
                at.y = theirs.center().y + way.y * away.y;
            }
            at
        }
        (None, Some(at)) => at,
        // (As dropping it from the Views list: a free spot, else beside the others.)
        (None, None) => {
            crate::app::sheet_editor::free_spot_on_sheet(&sh, &placed, ed.bounds(), size, None)
                .unwrap_or_else(|| crate::output::place_frame(&sh, &placed, size))
        }
    };
    let mut port = Viewport::new(v, at);
    port.title = args::opt_bool(a, "title")?.unwrap_or(true);
    port.border = args::opt_bool(a, "border")?.unwrap_or(false);
    sh.viewports.push(port);
    let index = sh.viewports.len() - 1;
    let mut out = json!({ "index": index });
    let mut longer = None;
    ed.doc.begin();
    ed.doc.set_sheet(id, sh);
    if let Some((other, way)) = beside.filter(|_| line_up) {
        let mut sh = ed.doc.sheet(id).cloned().ok_or("no such sheet")?;
        let placed = ed.doc.placed_views(&sh);
        let (Some(mine), Some(theirs)) = (placed.get(index), placed.get(other)) else {
            return Err("the sheet's views can't be read".into());
        };
        let how = if way.x != 0.0 { "level" } else { "plumb" };
        let by = align_shift(a, how, mine, theirs)?;
        shift_port(&mut sh, index, by);
        ed.doc.set_sheet(id, sh);
        if way.x != 0.0 {
            longer = level_titles(&mut ed.doc, id, index, other)?;
        }
    }
    ed.commit("Sheet");
    if let Some(longer) = longer {
        out["longer"] = longer;
    }
    if let Some(sh) = ed.doc.sheet(id)
        && let Some(note) = past_area(sh, &ed.doc.placed_views(sh), index)
    {
        out["note"] = json!(note);
    }
    Ok(out)
}

/// How one view lines up with another.
fn align_shift(
    a: &Value,
    how: &str,
    mine: &PlacedView,
    theirs: &PlacedView,
) -> Result<DVec2, String> {
    let (m, t) = (mine.frame.bounds(), theirs.frame.bounds());
    // The model points to bring level or in line: given, or the same point of the model.
    let points = || -> Result<(DVec2, DVec2), String> {
        let p = args::opt_vec2(a, "model_point")?;
        let q = args::opt_vec2(a, "to_model_point")?;
        match (p, q) {
            (Some(p), Some(q)) => Ok((mine.to_paper(p), theirs.to_paper(q))),
            (Some(p), None) | (None, Some(p)) => Ok((mine.to_paper(p), theirs.to_paper(p))),
            (None, None) => {
                let same = (mine.scale - theirs.scale).abs() <= 1e-9 * mine.scale.max(1.0)
                    && mine.turn == theirs.turn;
                if !same {
                    return Err(
                        "the two views are at different scales (or turned differently), so \
                         their drawings line up only at a point: give `model_point` (in this \
                         view) and `to_model_point` (in the other)"
                            .into(),
                    );
                }
                Ok((mine.to_paper(DVec2::ZERO), theirs.to_paper(DVec2::ZERO)))
            }
        }
    };
    Ok(match how {
        "left" => DVec2::new(t.min.x - m.min.x, 0.0),
        "center" | "centre" => DVec2::new(t.center().x - m.center().x, 0.0),
        "right" => DVec2::new(t.max.x - m.max.x, 0.0),
        "top" => DVec2::new(0.0, t.max.y - m.max.y),
        "middle" => DVec2::new(0.0, t.center().y - m.center().y),
        "bottom" => DVec2::new(0.0, t.min.y - m.min.y),
        "level" => {
            let (p, q) = points()?;
            DVec2::new(0.0, q.y - p.y)
        }
        "plumb" => {
            let (p, q) = points()?;
            DVec2::new(q.x - p.x, 0.0)
        }
        other => {
            return Err(format!(
                "unknown `how` {other} (left, center, right, top, middle, bottom: the frames; \
                 level, plumb: the drawings)"
            ));
        }
    })
}

/// What a `sheets` call is, for its undo step.
pub(super) fn sheets_label(a: &Value) -> &'static str {
    match a.get("op").and_then(Value::as_str) {
        Some("create") => "sheet",
        Some("update") => "change sheet",
        Some("delete") => "delete sheet",
        Some("place") => "place view",
        Some("move") => "move view",
        Some("align") => "align views",
        Some("remove") => "take view off sheet",
        _ => "sheets",
    }
}

pub(super) fn sheets(s: &mut Session, a: &Value) -> Res {
    let op = args::str_(a, "op")?;
    let title = s.title();
    let ed = &mut s.editor;
    if op == "list" {
        let doc = &ed.doc;
        let list: Vec<Value> = doc
            .sheets()
            .map(|(id, sh)| describe_sheet(doc, id, sh))
            .collect();
        return Ok(json!({
            "sheets": list,
            "paper": "millimetres from the sheet's bottom left corner, y up; a view's `at` is the middle of its frame",
        }));
    }
    if op == "create" {
        let doc = &ed.doc;
        let n = doc.sheets().count() + 1;
        let mut sh = Sheet::new(format!("Sheet {n}"));
        // As a new sheet in Drift: numbered after the last one, in its group, with its
        // title block and paper, and dated today.
        let last = doc.sheets().last().map(|(_, s)| s.clone());
        sh.fields.number = crate::app::sheet_editor::free_sheet_number(
            doc,
            last.as_ref().map(|s| s.fields.number.as_str()),
        );
        sh.fields.date = crate::app::sheets_ui::today();
        if let Some(last) = &last {
            sh.set_group.clone_from(&last.set_group);
            if let Some(master) = last.master.and_then(|id| doc.sheet_master(id)) {
                master.give(&mut sh);
                sh.master = last.master;
            }
            (sh.paper, sh.portrait) = (last.paper, last.portrait);
        }
        sheet_props(&mut sh, a)?;
        ed.doc.begin();
        // The first sheet names the project after the file: every sheet's title.
        if ed.doc.project().name.trim().is_empty() && title != "Drawing" {
            let mut project = ed.doc.project().clone();
            project.name = title;
            ed.doc.set_project(project);
        }
        let id = ed.doc.add_sheet(sh);
        ed.commit("New sheet");
        let doc = &ed.doc;
        let sh = doc.sheet(id).ok_or("the sheet wasn't made")?;
        return Ok(json!({ "sheet": describe_sheet(doc, id, sh) }));
    }
    let id = sheet(&ed.doc, need(a, "sheet", op)?)?;
    let mut sh = ed.doc.sheet(id).cloned().ok_or("no such sheet")?;
    let mut extra = json!({});
    match op {
        "update" => sheet_props(&mut sh, a)?,
        "delete" => {
            ed.doc.begin();
            ed.doc.remove_sheet(id);
            ed.commit("Delete sheet");
            return Ok(json!({ "deleted": id.to_string() }));
        }
        "place" => {
            let v = view(&ed.doc, need(a, "view", op)?)?;
            let out = place_view(ed, id, v, a)?;
            let sh = ed.doc.sheet(id).ok_or("no such sheet")?;
            let mut said = out;
            said["sheet"] = describe_sheet(&ed.doc, id, sh);
            return Ok(said);
        }
        "move" => {
            let index = port_of(&ed.doc, &sh, a, "view", "index")?;
            unlocked(&sh, index)?;
            let was = sh.viewports[index].at;
            let by = match (args::opt_vec2(a, "at")?, args::opt_vec2(a, "by")?) {
                (Some(at), None) => at - was,
                (None, Some(by)) => by,
                (None, None)
                    if a.get("title").is_some_and(|v| !v.is_null())
                        || a.get("border").is_some_and(|v| !v.is_null()) =>
                {
                    DVec2::ZERO
                }
                _ => return Err("move needs `at` or `by` (one of them)".into()),
            };
            shift_port(&mut sh, index, by);
            if let Some(on) = args::opt_bool(a, "title")? {
                sh.viewports[index].title = on;
            }
            if let Some(on) = args::opt_bool(a, "border")? {
                sh.viewports[index].border = on;
            }
            extra["index"] = json!(index);
        }
        "align" => {
            let index = port_of(&ed.doc, &sh, a, "view", "index")?;
            unlocked(&sh, index)?;
            let other = port_of(&ed.doc, &sh, a, "to_view", "to_index")?;
            if index == other {
                return Err("a view isn't aligned with itself".into());
            }
            let placed = ed.doc.placed_views(&sh);
            let (Some(mine), Some(theirs)) = (placed.get(index), placed.get(other)) else {
                return Err("the sheet's views can't be read".into());
            };
            let how = args::str_(a, "how")?;
            let by = align_shift(a, how, mine, theirs)?;
            shift_port(&mut sh, index, by);
            extra["index"] = json!(index);
            extra["moved_by"] = args::pt(by);
            if args::opt_bool(a, "titles")?.unwrap_or(false) {
                if how != "level" {
                    return Err(
                        "`titles` goes with `how`: level, which brings the drawings to one height: \
                         it brings the titles to one height too"
                            .into(),
                    );
                }
                ed.doc.begin();
                ed.doc.set_sheet(id, sh);
                let longer = level_titles(&mut ed.doc, id, index, other)?;
                ed.commit("Sheet");
                let doc = &ed.doc;
                let sh = doc.sheet(id).ok_or("no such sheet")?;
                extra["sheet"] = describe_sheet(doc, id, sh);
                if let Some(longer) = longer {
                    extra["longer"] = longer;
                }
                if let Some(note) = past_area(sh, &doc.placed_views(sh), index) {
                    extra["note"] = json!(note);
                }
                return Ok(extra);
            }
        }
        "remove" => {
            let index = port_of(&ed.doc, &sh, a, "view", "index")?;
            unlocked(&sh, index)?;
            let gone = sh.viewports.remove(index);
            extra["removed"] = json!(view_name(gone.view));
        }
        other => {
            return Err(format!(
                "unknown op `{other}` (list, create, update, delete, place, move, align or \
                 remove)"
            ));
        }
    }
    ed.doc.begin();
    ed.doc.set_sheet(id, sh);
    ed.commit("Sheet");
    let doc = &ed.doc;
    let sh = doc.sheet(id).ok_or("no such sheet")?;
    let mut out = json!({ "sheet": describe_sheet(doc, id, sh) });
    for (k, v) in extra.as_object().into_iter().flatten() {
        out[k] = v.clone();
    }
    Ok(out)
}

/// A sheet annotation's id (`"a12"`) on `sh`, which must be a dimension.
fn sheet_dim(sh: &Sheet, v: &Value) -> Result<drift_core::SheetAnnotationId, String> {
    let id = v
        .as_str()
        .and_then(|s| s.trim().strip_prefix('a'))
        .and_then(|n| n.parse().ok())
        .map(drift_core::SheetAnnotationId)
        .ok_or(format!(
            "expected a sheet dimension's id like \"a12\", got {v}"
        ))?;
    match sh.annotations.get(&id) {
        Some(SheetAnnotation::Dimension { .. }) => Ok(id),
        Some(other) => Err(format!(
            "{id} is a {}, not a sheet dimension",
            other.type_name().to_lowercase()
        )),
        None => Err(format!("{id} isn't on that sheet")),
    }
}

/// A sheet dimension as the tools list it: what it measures, through which view, and where
/// its line is on the paper.
fn describe_dim(
    doc: &Document,
    sh: &Sheet,
    placed: &[PlacedView],
    id: drift_core::SheetAnnotationId,
) -> Option<Value> {
    let Some(SheetAnnotation::Dimension {
        port,
        measure,
        label,
        spot,
        note,
        ..
    }) = sh.annotations.get(&id)
    else {
        return None;
    };
    let mut o = serde_json::Map::new();
    o.insert("id".into(), json!(id.to_string()));
    super::inspect::measured_things(doc, measure, &mut o);
    let through = sh.port(*port).map(|(i, _)| i);
    let view = through.and_then(|i| placed.get(i));
    if let (Some(i), Some(v)) = (through, view) {
        o.insert("index".into(), json!(i));
        o.insert("view".into(), json!(view_name(v.id)));
    }
    if let Some(value) = drift_solver::measure(doc, measure) {
        o.insert("value".into(), args::num(value));
        let shown = match drift_core::dimension_kind(measure) {
            drift_core::Kind::Length => doc.units().format_length(value),
            kind => doc.units().format(kind, value),
        };
        o.insert("shown".into(), json!(shown));
    }
    // Where it is on the paper: what it measures from, and its line from there.
    let anchor = drift_edit::labels::dimension_anchor(doc, measure);
    if let (Some(anchor), Some(v)) = (anchor, view) {
        let anchor = v.to_paper(anchor);
        o.insert("anchor".into(), args::pt(anchor));
        if let Some(label) = label {
            o.insert("label_offset".into(), args::pt(*label));
            o.insert("label_at".into(), args::pt(anchor + v.paper_way(*label)));
        }
    }
    if let Some(spot) = spot {
        o.insert("label_spot".into(), args::pt(spot.at));
    }
    for (key, text) in [
        ("prefix", &note.prefix),
        ("suffix", &note.suffix),
        ("text", &note.text),
        ("above", &note.above),
        ("below", &note.below),
    ] {
        if !text.is_empty() {
            o.insert(key.into(), json!(text));
        }
    }
    Some(Value::Object(o))
}

/// What a `sheet_dimensions` call is, for its undo step.
pub(super) fn dims_label(a: &Value) -> &'static str {
    match a.get("op").and_then(Value::as_str) {
        Some("add") => "sheet dimension",
        Some("update") => "change sheet dimension",
        Some("delete") => "delete sheet dimension",
        _ => "sheet dimensions",
    }
}

pub(super) fn sheet_dimensions(s: &mut Session, a: &Value) -> Res {
    let op = args::str_(a, "op")?;
    let ed = &mut s.editor;
    let id = sheet(&ed.doc, need(a, "sheet", op)?)?;
    let sh = ed.doc.sheet(id).cloned().ok_or("no such sheet")?;
    let mut changed = Vec::new();
    match op {
        "list" => {}
        "add" => {
            let index = port_of(&ed.doc, &sh, a, "view", "index")?;
            let port = drift_edit::sheet_annotations::SheetPort::of(&sh, index)
                .ok_or("the view isn't on the sheet")?;
            let n = (ed.doc.framed(&sh.viewports[index])).map_or(1.0, |v| v.scale);
            let mut dims = Vec::new();
            for (i, d) in args::array(a, "dimensions")?.iter().enumerate() {
                let at = |e: String| format!("dimensions[{i}]: {e}");
                let c = super::constrain::dimension(ed, d).map_err(at)?;
                // (The editor takes the label in the model's millimetres.)
                let label = args::opt_vec2(d, "label_offset").map_err(at)?;
                dims.push((c, label.map(|l| l * n)));
            }
            if dims.is_empty() {
                return Err("`dimensions` is empty".into());
            }
            changed = ed
                .add_sheet_dimensions(id, port, &dims)
                .map_err(|e| e.to_string())?;
        }
        "update" => {
            let dim = sheet_dim(&sh, need(a, "id", op)?)?;
            let Some(mut x) = sh.annotations.get(&dim).cloned() else {
                return Err(format!("{dim} isn't on that sheet"));
            };
            let placed = ed.doc.placed_views(&sh);
            let SheetAnnotation::Dimension {
                port,
                measure,
                label,
                spot,
                note,
                ..
            } = &mut x
            else {
                return Err(format!("{dim} isn't a sheet dimension"));
            };
            let offset = args::opt_vec2(a, "label_offset")?;
            let at = args::opt_vec2(a, "label_at")?;
            match (offset, at) {
                (Some(_), Some(_)) => {
                    return Err("give `label_offset` or `label_at`, not both".into());
                }
                (Some(offset), None) => *label = Some(offset),
                (None, Some(at)) => {
                    let view = (sh.port(*port)).and_then(|(i, _)| placed.get(i));
                    let anchor = drift_edit::labels::dimension_anchor(&ed.doc, measure);
                    let (Some(v), Some(anchor)) = (view, anchor) else {
                        return Err("what it measures can't be found on the paper".into());
                    };
                    *label = Some(v.model_way(at - v.to_paper(anchor)));
                }
                (None, None) => {}
            }
            match a.get("label_spot") {
                None => {}
                Some(Value::Null) => *spot = None,
                Some(v) => {
                    let at = args::vec2(v).map_err(|e| format!("`label_spot`: {e}"))?;
                    *spot = Some(drift_core::LabelSpot { at, leader: false });
                }
            }
            for (key, text) in [
                ("prefix", &mut note.prefix),
                ("suffix", &mut note.suffix),
                ("text", &mut note.text),
                ("above", &mut note.above),
                ("below", &mut note.below),
            ] {
                if let Some(t) = args::opt_str(a, key)? {
                    *text = t.to_owned();
                }
            }
            ed.set_sheet_annotation(id, dim, x, "Sheet dimension")
                .map_err(|e| e.to_string())?;
            changed.push(dim);
        }
        "delete" => {
            let ids: Vec<_> = args::array(a, "ids")?
                .iter()
                .map(|v| sheet_dim(&sh, v))
                .collect::<Result<_, _>>()?;
            if ids.is_empty() {
                return Err("`ids` is empty".into());
            }
            for dim in &ids {
                ed.delete_sheet_annotation(id, *dim);
            }
            return Ok(json!({ "deleted": ids.len() }));
        }
        other => {
            return Err(format!(
                "unknown op `{other}` (list, add, update or delete)"
            ));
        }
    }
    let doc = &ed.doc;
    let sh = doc.sheet(id).ok_or("no such sheet")?;
    let placed = doc.placed_views(sh);
    let listed = |ids: &mut dyn Iterator<Item = drift_core::SheetAnnotationId>| -> Vec<Value> {
        ids.filter_map(|d| describe_dim(doc, sh, &placed, d))
            .collect()
    };
    Ok(if op == "list" {
        json!({
            "sheet": id.to_string(),
            "dimensions": listed(&mut sh.annotations.keys().copied()),
            "paper": "`anchor` and `label_at` are paper mm from the sheet's bottom left corner, y up; `label_offset` is paper mm from `anchor` to the dimension line, along the model's axes",
        })
    } else {
        json!({ "sheet": id.to_string(), "dimensions": listed(&mut changed.into_iter()) })
    })
}
