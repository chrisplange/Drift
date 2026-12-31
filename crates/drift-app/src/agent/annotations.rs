//! Annotations other than notes: centre marks and centre lines, hole and chamfer callouts,
//! ordinate dimensions, section and elevation marks, grid lines, and level, coordinate and
//! slope markers. Each is what Drift's own tool for it makes.

use drift_core::{
    Anchor, Annotation, AnnotationId, DVec2, Document, EntityId, OrdinateAxis, Shape, SlopeFormat,
    SpotKind, SpotValue,
};
use serde_json::{Map, Value, json};

use super::args;
use super::{Res, Session};

const TYPES: &str = "centre_mark, centreline, hole_callout, chamfer_callout, ordinate, section, \
                     elevation, grid, level, coordinates, slope";

fn type_name(a: &Annotation) -> &'static str {
    match a {
        Annotation::Note { .. } => "note",
        Annotation::CentreMark { .. } => "centre_mark",
        Annotation::Centreline { .. } => "centreline",
        Annotation::HoleCallout { .. } => "hole_callout",
        Annotation::ChamferCallout { .. } => "chamfer_callout",
        Annotation::Ordinate { .. } => "ordinate",
        Annotation::Section { .. } => "section",
        Annotation::Elevation { .. } => "elevation",
        Annotation::Grid { .. } => "grid",
        Annotation::Spot { what, .. } => match what {
            SpotKind::Level { .. } => "level",
            SpotKind::Coordinates { .. } => "coordinates",
            SpotKind::Slope { .. } => "slope",
        },
    }
}

/// An annotation's id (`"n12"`) that isn't a note's (those are the notes tool's).
fn id_of(doc: &Document, v: &Value) -> Result<AnnotationId, String> {
    let id = v
        .as_str()
        .and_then(|s| s.trim().strip_prefix('n'))
        .and_then(|n| n.parse().ok())
        .map(AnnotationId)
        .ok_or(format!("expected an annotation id like \"n12\", got {v}"))?;
    match doc.annotation(id) {
        Some(Annotation::Note { .. }) => Err(format!("{id} is a note: use the notes tool")),
        Some(_) => Ok(id),
        None => Err(format!("{id} does not exist")),
    }
}

fn ent(doc: &Document, d: &Value, key: &str) -> Result<EntityId, String> {
    args::entity_at(doc, d, key)
}

fn opt_ent(doc: &Document, d: &Value, key: &str) -> Result<Option<EntityId>, String> {
    match d.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(_) => ent(doc, d, key).map(Some),
    }
}

fn text(d: &Value, key: &str) -> Result<String, String> {
    Ok(args::opt_str(d, key)?.unwrap_or_default().to_owned())
}

/// A circle's or arc's radius.
fn radius(doc: &Document, curve: EntityId) -> Result<f64, String> {
    match doc.shape(curve) {
        Some(Shape::Circle { radius, .. } | Shape::Arc { radius, .. }) => Ok(radius),
        _ => Err(format!("{curve} isn't a circle or an arc")),
    }
}

/// What a marker stands on: `[x, y]`, a point, or a curve (the spot on it nearest `near`).
fn anchor(doc: &Document, v: &Value, near: Option<DVec2>) -> Result<Anchor, String> {
    match v {
        Value::String(_) => {
            let id = args::entity(doc, v)?;
            if doc.get(id).is_some_and(|e| e.kind.is_point()) {
                return Ok(Anchor::Point(id));
            }
            let near = match (near, doc.shape(id)) {
                (Some(p), _) => p,
                // (Its middle.)
                (None, Some(Shape::Line { a, b })) => (a + b) * 0.5,
                (None, Some(shape)) => shape.point_at(0.0),
                (None, None) => DVec2::ZERO,
            };
            Ok(drift_edit::labels::anchor_at(doc, None, Some(id), near))
        }
        _ => args::vec2(v).map(Anchor::Free),
    }
}

/// The annotation one item of `add` asks for.
fn make(s: &Session, d: &Value) -> Result<Annotation, String> {
    let doc = &s.editor.doc;
    let scale = doc.draft_style().scale;
    let kind = args::str_(d, "type")?;
    let view = |d: &Value| match d.get("view").filter(|v| !v.is_null()) {
        Some(v) => super::sheets::view(doc, v).map(Some),
        None => Ok(None),
    };
    let label = |section: bool| -> Result<String, String> {
        Ok(match args::opt_str(d, "label")? {
            Some(l) => l.to_owned(),
            None => drift_edit::labels::next_mark_label(doc, section),
        })
    };
    let spot = |what: SpotKind, at: Anchor| -> Result<Annotation, String> {
        // Where its text stands from its point (paper mm): a level's at its own height.
        let label = match args::opt_vec2(d, "label_offset")? {
            Some(l) => l,
            None => DVec2::new(8.0, 4.0),
        };
        let label = match what {
            SpotKind::Level { .. } => DVec2::new(label.x, 0.0),
            _ => label,
        };
        Ok(Annotation::Spot {
            at,
            what,
            label,
            prefix: text(d, "prefix")?,
            suffix: text(d, "suffix")?,
            text: text(d, "text")?,
        })
    };
    let at_anchor = || -> Result<Anchor, String> {
        let v = d.get("at").ok_or("`at` is required")?;
        anchor(doc, v, args::opt_vec2(d, "near")?).map_err(|e| format!("`at`: {e}"))
    };
    let made = match kind {
        "centre_mark" | "center_mark" => {
            let curve = ent(doc, d, "curve")?;
            radius(doc, curve)?;
            Annotation::CentreMark { curve }
        }
        "centreline" | "centerline" => Annotation::Centreline {
            a: ent(doc, d, "a")?,
            b: ent(doc, d, "b")?,
        },
        "hole_callout" => {
            let curve = ent(doc, d, "curve")?;
            // (Up and to the right of the hole, clear of its edge.)
            let out = radius(doc, curve)? + 8.0 * scale;
            Annotation::HoleCallout {
                curve,
                at: DVec2::from_angle(std::f64::consts::FRAC_PI_4) * out,
                suffix: args::opt_str(d, "suffix")?.unwrap_or("THRU").to_owned(),
            }
        }
        "chamfer_callout" => {
            let line = ent(doc, d, "line")?;
            if !matches!(doc.shape(line), Some(Shape::Line { .. })) {
                return Err(format!("{line} isn't a line"));
            }
            Annotation::ChamferCallout {
                line,
                at: DVec2::splat(6.0 * scale),
            }
        }
        "ordinate" => {
            let axis = match args::str_(d, "axis")? {
                "x" | "X" => OrdinateAxis::X,
                "y" | "Y" => OrdinateAxis::Y,
                other => return Err(format!("`axis` is x or y, not `{other}`")),
            };
            let origin = ent(doc, d, "origin")?;
            // In line with the others from this origin, else clear of it.
            let others = doc.annotations().filter_map(|(_, a)| match a {
                Annotation::Ordinate {
                    origin: o,
                    axis: x,
                    at,
                    ..
                } if *o == origin && *x == axis => Some(*at),
                _ => None,
            });
            Annotation::Ordinate {
                origin,
                point: ent(doc, d, "point")?,
                axis,
                at: others.last().unwrap_or(-12.0 * scale),
            }
        }
        "section" => Annotation::Section {
            a: args::vec2_at(d, "from")?,
            b: args::vec2_at(d, "to")?,
            via: match d.get("via") {
                None | Some(Value::Null) => Vec::new(),
                Some(Value::Array(list)) => list
                    .iter()
                    .map(args::vec2)
                    .collect::<Result<_, _>>()
                    .map_err(|e| format!("`via`: {e}"))?,
                Some(_) => return Err("`via` is a list of [x, y] corners".into()),
            },
            label: label(true)?,
            sheet: text(d, "sheet")?,
            flip: args::opt_bool(d, "flip")?.unwrap_or(false),
            view: view(d)?,
            set: Default::default(),
        },
        "elevation" => Annotation::Elevation {
            at: args::vec2_at(d, "at")?,
            angle: args::f64_(d, "angle")?,
            label: label(false)?,
            sheet: text(d, "sheet")?,
            view: view(d)?,
            more: Vec::new(),
            set: Default::default(),
        },
        "grid" => {
            let line = ent(doc, d, "line")?;
            let Some(Shape::Line { a, b }) = doc.shape(line) else {
                return Err(format!("{line} isn't a line"));
            };
            let (next, heads) = drift_edit::grids::next_grid(doc, b - a);
            let heads = match d.get("bubbles") {
                None | Some(Value::Null) => heads,
                Some(Value::String(which)) => match which.as_str() {
                    "both" => [true, true],
                    "start" => [true, false],
                    "end" => [false, true],
                    "none" => [false, false],
                    other => {
                        return Err(format!(
                            "`bubbles` is both, start, end or none, not `{other}`"
                        ));
                    }
                },
                Some(_) => return Err("`bubbles` is both, start, end or none".into()),
            };
            Annotation::Grid {
                line,
                name: args::opt_str(d, "name")?.map_or(next, str::to_owned),
                heads,
                shift: [0.0; 2],
            }
        }
        "level" => spot(
            SpotKind::Level {
                datum: opt_ent(doc, d, "datum")?,
            },
            at_anchor()?,
        )?,
        "coordinates" => spot(
            SpotKind::Coordinates {
                base: opt_ent(doc, d, "base")?,
            },
            at_anchor()?,
        )?,
        "slope" => {
            let show = match args::opt_str(d, "show")? {
                None => SlopeFormat::default(),
                Some(name) => SlopeFormat::parse(name)
                    .ok_or(format!("`show` is ratio, percent or degrees, not `{name}`"))?,
            };
            let line = ent(doc, d, "line")?;
            let at = anchor(doc, &json!(line.to_string()), args::opt_vec2(d, "near")?)?;
            spot(SpotKind::Slope { show }, at)?
        }
        "note" => return Err("a note is the notes tool's".into()),
        other => return Err(format!("unknown type `{other}` ({TYPES})")),
    };
    // Where its text goes, when said.
    match args::opt_vec2(d, "label_at")? {
        None => Ok(made),
        Some(to) => labelled(doc, &made, to),
    }
}

/// `a` with its text at `to` (a place in the model).
fn labelled(doc: &Document, a: &Annotation, to: DVec2) -> Result<Annotation, String> {
    match a {
        Annotation::HoleCallout { .. }
        | Annotation::ChamferCallout { .. }
        | Annotation::Ordinate { .. } => drift_edit::labels::with_label_at(doc, a, to)
            .ok_or_else(|| "what it is on can't be found".to_owned()),
        Annotation::Spot { .. } => {
            Err("a marker's text is placed from its point in paper mm: give `label_offset`".into())
        }
        _ => Err(format!(
            "a {} has no text to place: `label_at` is for a hole or chamfer callout or an \
             ordinate",
            type_name(a)
        )),
    }
}

/// What a mark's flag says: `2 / MW-103` (the view's number and its sheet's, when it is linked
/// to one that is on a sheet), or its own label.
fn reads(doc: &Document, a: &Annotation) -> String {
    let (label, sheet) = crate::notes::mark_reference(doc, a).unwrap_or_default();
    match sheet.trim() {
        "" => label,
        sheet => format!("{label} / {sheet}"),
    }
}

/// What to say of `ids` that are linked to a view on no sheet: their flags have nothing to read.
fn unplaced(doc: &Document, ids: &[AnnotationId]) -> Option<String> {
    let views: std::collections::BTreeSet<drift_core::ViewId> = (ids.iter())
        .filter_map(|id| match doc.annotation(*id)? {
            Annotation::Section { view, .. } | Annotation::Elevation { view, .. } => *view,
            _ => None,
        })
        .filter(|v| doc.placements(*v).next().is_none())
        .collect();
    let names: Vec<String> = views.iter().map(|v| format!("v{}", v.0)).collect();
    (!names.is_empty()).then(|| {
        format!(
            "{} is on no sheet yet, so the mark's flag reads a dash: place it (sheets place)",
            names.join(", ")
        )
    })
}

fn describe(doc: &Document, id: AnnotationId) -> Option<Value> {
    let a = doc.annotation(id)?;
    if matches!(a, Annotation::Note { .. }) {
        return None;
    }
    let a_mark = a;
    let e = |id: &EntityId| json!(id.to_string());
    let mut o = Map::new();
    o.insert("id".into(), json!(id.to_string()));
    o.insert("type".into(), json!(type_name(a)));
    let mut put = |k: &str, v: Value| {
        o.insert(k.into(), v);
    };
    match a {
        Annotation::Note { .. } => {}
        Annotation::CentreMark { curve } => put("curve", e(curve)),
        Annotation::Centreline { a, b } => {
            put("a", e(a));
            put("b", e(b));
        }
        Annotation::HoleCallout { curve, suffix, .. } => {
            put("curve", e(curve));
            put("suffix", json!(suffix));
        }
        Annotation::ChamferCallout { line, .. } => put("line", e(line)),
        Annotation::Ordinate {
            origin,
            point,
            axis,
            ..
        } => {
            put("origin", e(origin));
            put("point", e(point));
            put(
                "axis",
                json!(if *axis == OrdinateAxis::X { "x" } else { "y" }),
            );
            if let (Some(from), Some(p)) = (doc.ref_point(*origin), doc.ref_point(*point)) {
                let d = p - from;
                put(
                    "value",
                    args::num(if *axis == OrdinateAxis::X { d.x } else { d.y }),
                );
            }
        }
        Annotation::Section {
            a,
            b,
            via,
            label,
            sheet,
            flip,
            view,
            ..
        } => {
            put("from", args::pt(*a));
            put("to", args::pt(*b));
            if !via.is_empty() {
                put(
                    "via",
                    json!(via.iter().map(|p| args::pt(*p)).collect::<Vec<_>>()),
                );
            }
            put("label", json!(label));
            put("sheet", json!(sheet));
            put("flip", json!(flip));
            if let Some(v) = view {
                put("view", json!(format!("v{}", v.0)));
            }
            put("reads", json!(reads(doc, a_mark)));
        }
        Annotation::Elevation {
            at,
            angle,
            label,
            sheet,
            view,
            ..
        } => {
            put("at", args::pt(*at));
            put("angle", args::num(*angle));
            put("label", json!(label));
            put("sheet", json!(sheet));
            if let Some(v) = view {
                put("view", json!(format!("v{}", v.0)));
            }
            put("reads", json!(reads(doc, a_mark)));
        }
        Annotation::Grid {
            line, name, heads, ..
        } => {
            put("line", e(line));
            put("name", json!(name));
            let bubbles = match heads {
                [true, true] => "both",
                [true, false] => "start",
                [false, true] => "end",
                [false, false] => "none",
            };
            put("bubbles", json!(bubbles));
        }
        Annotation::Spot {
            at,
            what,
            label,
            prefix,
            suffix,
            text,
        } => {
            match at {
                Anchor::Free(p) => put("at", args::pt(*p)),
                Anchor::Point(id) | Anchor::Curve { curve: id, .. } => put("on", e(id)),
            }
            if let Some(p) = doc.anchor_pos(at) {
                put("point", args::pt(p));
            }
            if let Some(from) = what.from() {
                put("from", e(&from));
            }
            match doc.spot_value(at, *what) {
                Some(SpotValue::Level(v)) => put("value", args::num(v)),
                Some(SpotValue::Coordinates(v)) => put("value", args::pt(v)),
                Some(SpotValue::Slope(v, show)) => {
                    // (Up over along, as a number whatever it is written as.)
                    let rise = if v.x.abs() > 0.0 {
                        (v.y / v.x).abs()
                    } else {
                        f64::INFINITY
                    };
                    if rise.is_finite() {
                        put("rise_over_run", args::num(rise));
                    }
                    put("show", json!(show.key()));
                }
                None => {}
            }
            put("label_offset", args::pt(*label));
            for (k, v) in [("prefix", prefix), ("suffix", suffix), ("text", text)] {
                if !v.is_empty() {
                    put(k, json!(v));
                }
            }
        }
    }
    if let Some(at) = drift_edit::labels::label_world(doc, a)
        && matches!(
            a,
            Annotation::HoleCallout { .. }
                | Annotation::ChamferCallout { .. }
                | Annotation::Ordinate { .. }
        )
    {
        o.insert("label_at".into(), args::pt(at));
    }
    Some(Value::Object(o))
}

/// Change what `update` names on `a`.
fn changed(s: &Session, a: &Annotation, d: &Value) -> Result<Annotation, String> {
    let doc = &s.editor.doc;
    let mut a = a.clone();
    let set = |to: &mut String, key: &str| -> Result<(), String> {
        if let Some(v) = args::opt_str(d, key)? {
            *to = v.to_owned();
        }
        Ok(())
    };
    let given = |key: &str| d.get(key).is_some_and(|v| !v.is_null());
    let mut used: Vec<&str> = vec!["op", "id", "label_at"];
    match &mut a {
        Annotation::HoleCallout { suffix, .. } => {
            set(suffix, "suffix")?;
            used.push("suffix");
        }
        Annotation::Section {
            a: from,
            b: to,
            label,
            sheet,
            flip,
            view,
            ..
        } => {
            if let Some(p) = args::opt_vec2(d, "from")? {
                *from = p;
            }
            if let Some(p) = args::opt_vec2(d, "to")? {
                *to = p;
            }
            set(label, "label")?;
            set(sheet, "sheet")?;
            if let Some(f) = args::opt_bool(d, "flip")? {
                *flip = f;
            }
            if let Some(v) = d.get("view") {
                *view = match v {
                    Value::Null => None,
                    v => Some(super::sheets::view(doc, v)?),
                };
            }
            used.extend(["from", "to", "label", "sheet", "flip", "view"]);
        }
        Annotation::Elevation {
            at,
            angle,
            label,
            sheet,
            view,
            ..
        } => {
            if let Some(p) = args::opt_vec2(d, "at")? {
                *at = p;
            }
            if let Some(x) = args::opt_f64(d, "angle")? {
                *angle = x;
            }
            set(label, "label")?;
            set(sheet, "sheet")?;
            if let Some(v) = d.get("view") {
                *view = match v {
                    Value::Null => None,
                    v => Some(super::sheets::view(doc, v)?),
                };
            }
            used.extend(["at", "angle", "label", "sheet", "view"]);
        }
        Annotation::Grid { name, heads, .. } => {
            set(name, "name")?;
            if let Some(which) = args::opt_str(d, "bubbles")? {
                *heads = match which {
                    "both" => [true, true],
                    "start" => [true, false],
                    "end" => [false, true],
                    "none" => [false, false],
                    other => {
                        return Err(format!(
                            "`bubbles` is both, start, end or none, not `{other}`"
                        ));
                    }
                };
            }
            used.extend(["name", "bubbles"]);
        }
        Annotation::Spot {
            what,
            label,
            prefix,
            suffix,
            text,
            ..
        } => {
            if let Some(l) = args::opt_vec2(d, "label_offset")? {
                *label = match what {
                    SpotKind::Level { .. } => DVec2::new(l.x, 0.0),
                    _ => l,
                };
            }
            set(prefix, "prefix")?;
            set(suffix, "suffix")?;
            set(text, "text")?;
            if let SpotKind::Slope { show } = what
                && let Some(name) = args::opt_str(d, "show")?
            {
                *show = SlopeFormat::parse(name)
                    .ok_or(format!("`show` is ratio, percent or degrees, not `{name}`"))?;
            }
            used.extend(["label_offset", "prefix", "suffix", "text", "show"]);
        }
        _ => {}
    }
    // What this kind has no use for is said, not passed over.
    if let Some(o) = d.as_object()
        && let Some(extra) = o.keys().find(|k| given(k) && !used.contains(&k.as_str()))
    {
        return Err(format!(
            "a {} has no `{extra}` to change",
            type_name(&a).replace('_', " ")
        ));
    }
    match args::opt_vec2(d, "label_at")? {
        None => Ok(a),
        Some(to) => labelled(doc, &a, to),
    }
}

/// What an `annotations` call is, for its undo step.
pub(super) fn label(a: &Value) -> &'static str {
    match a.get("op").and_then(Value::as_str) {
        Some("add") => "annotations",
        Some("update") => "change annotation",
        Some("delete") => "delete annotations",
        _ => "annotations",
    }
}

pub(super) fn annotations(s: &mut Session, a: &Value) -> Res {
    let op = args::str_(a, "op")?;
    match op {
        "list" => {
            let doc = &s.editor.doc;
            let list: Vec<Value> = doc
                .annotations()
                .filter_map(|(id, _)| describe(doc, id))
                .collect();
            Ok(json!({ "annotations": list }))
        }
        "add" => {
            let items = args::array(a, "items")?;
            if items.is_empty() {
                return Err("`items` is empty".into());
            }
            let mut ids = Vec::new();
            s.editor.doc.begin();
            for (i, d) in items.iter().enumerate() {
                // (Each sees those before it: the next section letter, the next grid name.)
                let made = make(s, d).and_then(|x| {
                    let doc = &mut s.editor.doc;
                    doc.add_annotation(x).map_err(|e| e.to_string())
                });
                match made {
                    Ok(id) => ids.push(id),
                    Err(e) => {
                        s.editor.doc.rollback();
                        return Err(format!("items[{i}]: {e}"));
                    }
                }
            }
            // A grid line is a centre line, as Drift's own are.
            for id in &ids {
                if let Some(Annotation::Grid { line, .. }) = s.editor.doc.annotation(*id) {
                    let line = *line;
                    s.editor.doc.set_style(line, drift_core::LineKind::Center);
                }
            }
            s.editor.commit("Annotations");
            let doc = &s.editor.doc;
            let made: Vec<Value> = ids.iter().filter_map(|id| describe(doc, *id)).collect();
            let mut out = json!({ "annotations": made });
            if let Some(said) = unplaced(doc, &ids) {
                out["note"] = json!(said);
            }
            Ok(out)
        }
        "update" => {
            let id = id_of(&s.editor.doc, a.get("id").ok_or("update needs `id`")?)?;
            let was = s
                .editor
                .doc
                .annotation(id)
                .cloned()
                .ok_or("no such annotation")?;
            let now = changed(s, &was, a)?;
            let ed = &mut s.editor;
            ed.doc.begin();
            if let Err(e) = ed.doc.set_annotation(id, now) {
                ed.doc.rollback();
                return Err(e.to_string());
            }
            ed.commit("Change annotation");
            let mut out = json!({ "annotations": [describe(&ed.doc, id)] });
            if let Some(said) = unplaced(&ed.doc, &[id]) {
                out["note"] = json!(said);
            }
            Ok(out)
        }
        "delete" => {
            let ids: Vec<AnnotationId> = args::array(a, "ids")?
                .iter()
                .map(|v| id_of(&s.editor.doc, v))
                .collect::<Result<_, _>>()?;
            if ids.is_empty() {
                return Err("`ids` is empty".into());
            }
            let ed = &mut s.editor;
            ed.doc.begin();
            for id in &ids {
                ed.doc.remove_annotation(*id);
            }
            ed.commit("Delete annotations");
            Ok(json!({ "deleted": ids.len() }))
        }
        other => Err(format!(
            "unknown op `{other}` (list, add, update or delete)"
        )),
    }
}
