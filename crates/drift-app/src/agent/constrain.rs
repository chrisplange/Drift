//! Intent: relations, dimensions and variables.

use drift_core::{Constraint, ConstraintId, DVec2, Document, EntityId, EntityKind, Kind};
use serde_json::{Value, json};

use super::args;
use super::{Res, Session};
use drift_edit::editor::{EditError, Editor};

fn line_ends(doc: &Document, line: EntityId) -> Result<(EntityId, EntityId), String> {
    match doc.get(line).map(|e| e.kind) {
        Some(EntityKind::Line { a, b }) => Ok((a, b)),
        _ => Err(format!("{line} is not a line")),
    }
}

/// A relation from its JSON description.
fn relation(doc: &Document, r: &Value) -> Result<Constraint, String> {
    let t = args::str_(r, "type")?;
    let e = |k: &str| args::entity_at(doc, r, k);
    let p = |k: &str| args::point_at(doc, r, k);
    Ok(match t {
        "coincident" => Constraint::Coincident {
            a: p("a")?,
            b: p("b")?,
        },
        "horizontal" | "vertical" => {
            let h = t == "horizontal";
            if r.get("line").is_some() {
                let line = e("line")?;
                line_ends(doc, line)?;
                if h {
                    Constraint::Horizontal { line }
                } else {
                    Constraint::Vertical { line }
                }
            } else {
                let (a, b) = (p("a")?, p("b")?);
                if h {
                    Constraint::HorizontalPoints { a, b }
                } else {
                    Constraint::VerticalPoints { a, b }
                }
            }
        }
        "parallel" => Constraint::Parallel {
            a: e("a")?,
            b: e("b")?,
        },
        "perpendicular" => Constraint::Perpendicular {
            a: e("a")?,
            b: e("b")?,
        },
        "equal" => Constraint::Equal {
            a: e("a")?,
            b: e("b")?,
        },
        "tangent" => Constraint::Tangent {
            a: e("a")?,
            b: e("b")?,
        },
        "concentric" => Constraint::Concentric {
            a: e("a")?,
            b: e("b")?,
        },
        "coradial" => Constraint::Coradial {
            a: e("a")?,
            b: e("b")?,
        },
        "collinear" => Constraint::Collinear {
            a: e("a")?,
            b: e("b")?,
        },
        "on_curve" => Constraint::PointOnCurve {
            point: p("point")?,
            curve: e("curve")?,
        },
        "symmetric" => Constraint::Symmetric {
            a: p("a")?,
            b: p("b")?,
            axis: e("axis")?,
        },
        "midpoint" => Constraint::Midpoint {
            point: p("point")?,
            line: e("line")?,
        },
        "fix" => {
            let point = p("point")?;
            let at = match args::opt_vec2(r, "at")? {
                Some(at) => at,
                None => doc.point(point).map_err(|e| e.to_string())?,
            };
            Constraint::Fix { point, at }
        }
        other => return Err(format!("unknown relation `{other}`")),
    })
}

pub(super) fn relations(s: &mut Session, a: &Value) -> Res {
    let list = args::array(a, "relations")?;
    let mut added = Vec::new();
    let mut skipped = Vec::new();
    for (i, r) in list.iter().enumerate() {
        let c = relation(&s.editor.doc, r).map_err(|e| format!("relations[{i}]: {e}"))?;
        match s.editor.add_constraints(c.type_name(), &[c]) {
            Ok(ids) => added.extend(ids.iter().map(|id| json!(id.to_string()))),
            // Already true: nothing to add, and no harm in asking.
            Err(e @ (EditError::Redundant | EditError::FullyDefined(_))) => {
                skipped.push(json!({ "index": i, "reason": e.to_string() }))
            }
            Err(e) => {
                return Err(format!(
                    "relations[{i}] ({}): {e}",
                    r.get("type").and_then(Value::as_str).unwrap_or("?")
                ));
            }
        }
    }
    let mut v = json!({ "added": added });
    if !skipped.is_empty() {
        v["skipped"] = json!(skipped);
    }
    Ok(v)
}

/// Lines within this of parallel are dimensioned by the gap between them (as the
/// Dimension tool does): lines drawn by eye as parallel are rarely exact.
const PARALLEL_DEGREES: f64 = 1.0;

/// The distance between two lines that run alongside each other, as the Dimension tool
/// makes it: from the first line's start (a wall's face itself) square to the second.
fn line_gap(ed: &Editor, l1: EntityId, l2: EntityId) -> Result<Constraint, String> {
    let doc = &ed.doc;
    let dir = |l: EntityId| match doc.shape(l) {
        Some(drift_core::Shape::Line { a, b }) => (b - a).try_normalize(),
        _ => None,
    };
    let (Some(u), Some(v)) = (dir(l1), dir(l2)) else {
        return Err("a line has no length".into());
    };
    if l1 == l2 || u.perp_dot(v).abs() > PARALLEL_DEGREES.to_radians().sin() {
        return Err("the distance between two lines needs them parallel; use type `angle` for lines at an angle".into());
    }
    let point = if ed.is_made(l1) {
        l1
    } else {
        line_ends(doc, l1)?.0
    };
    Ok(Constraint::PointLineDistance {
        point,
        line: l2,
        value: 1.0,
    })
}

/// A dimension from its JSON description, with a placeholder value.
pub(super) fn dimension(ed: &Editor, d: &Value) -> Result<Constraint, String> {
    let doc = &ed.doc;
    let t = args::str_(d, "type")?;
    let e = |k: &str| args::entity_at(doc, d, k);
    let about = d.get("at").is_some_and(|at| !at.is_null());
    if about && t != "angle" {
        return Err(format!("`at` is an angle's corner: {t} has none"));
    }
    // Ends of a distance: points, or lines (their midpoints); `line` alone measures its
    // ends.
    let ends = || -> Result<(EntityId, EntityId), String> {
        if d.get("line").is_some() && d.get("a").is_none() {
            line_ends(doc, e("line")?)
        } else {
            Ok((e("a")?, e("b")?))
        }
    };
    Ok(match t {
        "distance" | "length" => {
            let (a, b) = ends()?;
            let is_line =
                |id: EntityId| matches!(doc.get(id).map(|e| e.kind), Some(EntityKind::Line { .. }));
            // A point and a line: the distance to the line, not to its midpoint.
            if t == "distance" && d.get("line").is_none() {
                match (is_line(a), is_line(b)) {
                    (false, true) => Constraint::PointLineDistance {
                        point: a,
                        line: b,
                        value: 1.0,
                    },
                    (true, false) => Constraint::PointLineDistance {
                        point: b,
                        line: a,
                        value: 1.0,
                    },
                    // Two lines: the gap between them, as the Dimension tool measures it.
                    (true, true) => line_gap(ed, a, b)?,
                    _ => Constraint::Distance { a, b, value: 1.0 },
                }
            } else {
                Constraint::Distance { a, b, value: 1.0 }
            }
        }
        "horizontal" => {
            let (a, b) = ends()?;
            Constraint::HorizontalDistance { a, b, value: 1.0 }
        }
        "vertical" => {
            let (a, b) = ends()?;
            Constraint::VerticalDistance { a, b, value: 1.0 }
        }
        "point_line" => Constraint::PointLineDistance {
            point: e("point")?,
            line: e("line")?,
            value: 1.0,
        },
        "radius" => Constraint::Radius {
            curve: e("curve")?,
            value: 1.0,
        },
        "diameter" => Constraint::Diameter {
            curve: e("curve")?,
            value: 1.0,
        },
        "radial_gap" => {
            let (a, b) = (e("a")?, e("b")?);
            if !drift_solver::concentric_pair(doc, a, b) {
                return Err(
                    "radial_gap needs two circles or arcs of different sizes round one centre"
                        .into(),
                );
            }
            Constraint::RadialGap { a, b, value: 1.0 }
        }
        "angle" if about => {
            let p = |k: &str| args::point_at(doc, d, k);
            let c = Constraint::PointAngle {
                at: p("at")?,
                a: p("a")?,
                b: p("b")?,
                degrees: 0.0,
            };
            if let Some(why) = ed.no_point_angle(&c) {
                return Err(why);
            }
            c
        }
        "angle" => {
            let (a, b) = (e("a")?, e("b")?);
            if [a, b]
                .iter()
                .all(|p| doc.get(*p).is_some_and(|e| e.kind.is_point()))
            {
                return Err("an angle between points needs its corner: `at`".into());
            }
            Constraint::Angle { a, b, degrees: 1.0 }
        }
        other => return Err(format!("unknown dimension `{other}`")),
    })
}

/// A dimension's wanted value: a number (mm or degrees) or typed text (units, variables,
/// expressions, as typed in Drift).
enum Wanted {
    Number(f64),
    Text(String),
}

fn wanted(v: Option<&Value>) -> Result<Option<Wanted>, String> {
    match v {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => Ok(Some(Wanted::Number(n.as_f64().unwrap_or_default()))),
        Some(Value::String(s)) => Ok(Some(Wanted::Text(s.clone()))),
        Some(other) => Err(format!("`value` must be a number or text, got {other}")),
    }
}

/// Set a driving dimension to a value, unlinking it from any expression.
fn set_value(s: &mut Session, id: ConstraintId, w: &Wanted) -> Result<(), String> {
    let ed = &mut s.editor;
    match w {
        Wanted::Text(t) => ed.set_dimension_text(id, t).map_err(|e| e.to_string()),
        Wanted::Number(v) => {
            // (As typed: a number out of its range is a mistake, not a turn more.)
            let about = matches!(ed.doc.constraint(id), Some(Constraint::PointAngle { .. }));
            if about && !(0.0..=360.0).contains(v) {
                return Err(drift_edit::editor::ANGLE_RANGE.into());
            }
            if ed.doc.expression(id).is_some() {
                ed.doc.begin();
                ed.doc.set_expression(id, None);
                let tx = ed.doc.commit("Unlink");
                ed.history.push(tx);
            }
            ed.set_dimension(id, *v).map_err(|e| e.to_string())
        }
    }
}

/// Where a linear dimension's label goes when none is asked for: beside what it measures,
/// on the side away from the middle of the sketch, clear of the geometry.
fn outside(s: &Session, c: &Constraint) -> Option<DVec2> {
    let doc = &s.editor.doc;
    let anchor = drift_edit::labels::dimension_anchor(doc, c)?;
    let b = s.editor.bounds();
    if b.is_empty() {
        return None;
    }
    let away = anchor - b.center();
    let gap = (0.08 * (b.max - b.min).max_element()).max(10.0 * doc.draft_style().scale);
    let side = |x: f64| if x < 0.0 { -1.0 } else { 1.0 };
    let p = |id| doc.ref_point(id);
    let offset = match *c {
        Constraint::Distance { a, b, .. } => {
            let n = (p(b)? - p(a)?).normalize_or_zero().perp();
            n * gap * side(n.dot(away))
        }
        Constraint::HorizontalDistance { .. } => DVec2::new(0.0, gap * side(away.y)),
        Constraint::VerticalDistance { .. } => DVec2::new(gap * side(away.x), 0.0),
        _ => return None,
    };
    Some(drift_edit::labels::centred_offset(doc, c, offset))
}

pub(super) fn dimensions(s: &mut Session, a: &Value) -> Res {
    let list = args::array(a, "dimensions")?;
    let mut added = Vec::new();
    let mut held = Vec::new();
    let mut made = Vec::new();
    for (i, d) in list.iter().enumerate() {
        let at = |e: String| format!("dimensions[{i}]: {e}");
        let c = dimension(&s.editor, d).map_err(at)?;
        let value = wanted(d.get("value")).map_err(at)?;
        let driven = args::opt_bool(d, "driven").map_err(at)?.unwrap_or(false);
        let hidden = args::opt_bool(d, "hidden").map_err(at)?;
        let placement = match args::opt_vec2(d, "label_offset").map_err(at)? {
            Some(p) => Some(p),
            None => outside(s, &c),
        };
        // Added at what it measures now (nothing moves), then set to the value wanted.
        let measured = drift_solver::measure(&s.editor.doc, &c)
            .ok_or_else(|| at("those entities can't be measured that way".into()))?;
        let c = c.with_value(measured);
        let id = if driven {
            s.editor
                .add_driven_dimension(c, placement)
                .map_err(|e| at(e.to_string()))?
        } else {
            match s.editor.add_dimension(c, placement) {
                Ok(id) => id,
                Err(e @ (EditError::Redundant | EditError::Conflict)) => {
                    s.editor.out.pending_driven = None;
                    if args::opt_bool(d, "if_free").map_err(at)?.unwrap_or(false) {
                        held.push(i);
                        continue;
                    }
                    return Err(at(format!(
                        "{e}: the sketch is already defined there (add it with \"driven\": true to show it as a reference)"
                    )));
                }
                Err(e) => return Err(at(e.to_string())),
            }
        };
        if let (Some(w), false) = (&value, driven) {
            set_value(s, id, w).map_err(at)?;
        }
        if let Some(hidden) = hidden {
            show(s, id, !hidden);
        }
        draw_as(s, id, d).map_err(at)?;
        added.push(super::inspect::describe_constraint(&s.editor.doc, id));
        made.push(super::laid::New::Dimension(id));
    }
    let mut v = json!({ "added": added });
    if !held.is_empty() {
        v["already_held"] = json!(held);
    }
    super::laid::say_cut_off(s, &mut v, &made);
    Ok(v)
}

/// How a dimension is drawn, where `a` says: its ends, where its number goes, where its
/// extension lines start, and its label off its line.
fn draw_as(s: &mut Session, id: ConstraintId, a: &Value) -> Result<(), String> {
    use drift_core::{ArrowStyle, DimTextAt};
    let arrows = match args::opt_str(a, "arrows")? {
        None => None,
        Some(k) => Some(
            (ArrowStyle::ALL.into_iter())
                .find(|x| x.key() == k)
                .ok_or(format!("unknown `arrows` {k}"))?,
        ),
    };
    let text_at = match args::opt_str(a, "text_at")? {
        None => None,
        Some("above") => Some(DimTextAt::Above),
        Some("below") => Some(DimTextAt::Below),
        Some("in_line") => Some(DimTextAt::InLine),
        Some("horizontal") => Some(DimTextAt::Horizontal),
        Some(other) => return Err(format!("unknown `text_at` {other}")),
    };
    let starts: Option<Vec<Option<f64>>> = match a.get("extension_starts") {
        None | Some(Value::Null) => None,
        Some(Value::Array(v)) if v.len() == 2 && v.iter().all(|x| x.is_null() || x.is_number()) => {
            Some(v.iter().map(Value::as_f64).collect())
        }
        _ => return Err("`extension_starts` is two distances in mm, or null for either".into()),
    };
    let spot = args::opt_vec2(a, "label_spot")?;
    // (null puts the number back on its line.)
    let unspot =
        a.get("label_spot").is_some_and(Value::is_null) && s.editor.doc.label_spot(id).is_some();
    if arrows.is_none() && text_at.is_none() && starts.is_none() && spot.is_none() && !unspot {
        return Ok(());
    }
    let doc = &mut s.editor.doc;
    doc.begin();
    let r = drift_core::AnnotationRef::Dimension(id);
    let mut style = doc.style_override(r);
    style.arrow = arrows.or(style.arrow);
    style.text_at = text_at.or(style.text_at);
    doc.set_style_override(r, style);
    for (end, start) in starts.into_iter().flatten().enumerate() {
        doc.set_extension_start(id, end, start)
            .map_err(|e| e.to_string())?;
    }
    if let Some(at) = spot {
        let spot = drift_core::LabelSpot { at, leader: false };
        doc.set_label_spot(id, Some(spot))
            .map_err(|e| e.to_string())?;
    }
    if unspot {
        doc.set_label_spot(id, None).map_err(|e| e.to_string())?;
    }
    s.editor.commit("Dimension style");
    Ok(())
}

/// Show or hide a dimension, on the canvas and on sheets.
fn show(s: &mut Session, id: ConstraintId, shown: bool) {
    let r = drift_core::AnnotationRef::Dimension(id);
    let to = drift_core::Shown {
        canvas: shown,
        sheets: shown,
    };
    let ed = &mut s.editor;
    if ed.doc.shown(r) != to {
        ed.doc.begin();
        ed.doc.set_shown(r, to);
        ed.commit(if shown {
            "Show dimension"
        } else {
            "Hide dimension"
        });
    }
}

pub(super) fn set_dimension(s: &mut Session, a: &Value) -> Res {
    let id = args::constraint(&s.editor.doc, a.get("id").ok_or("`id` is required")?)?;
    if !s
        .editor
        .doc
        .constraint(id)
        .is_some_and(Constraint::is_dimension)
    {
        return Err(format!("{id} is a relation, not a dimension"));
    }
    if let Some(driven) = args::opt_bool(a, "driven")? {
        s.editor.set_driven(id, driven).map_err(|e| e.to_string())?;
    }
    if let Some(w) = wanted(a.get("value"))? {
        set_value(s, id, &w)?;
    }
    if let Some(hidden) = args::opt_bool(a, "hidden")? {
        show(s, id, !hidden);
    }
    if let Some(to) = args::opt_vec2(a, "label_offset")? {
        let doc = &mut s.editor.doc;
        let scale = doc.draft_style().scale;
        doc.begin();
        doc.set_placement(id, to / scale)
            .map_err(|e| e.to_string())?;
        s.editor.commit("Move dimension");
    }
    draw_as(s, id, a)?;
    let mut v = json!({ "dimension": super::inspect::describe_constraint(&s.editor.doc, id) });
    super::laid::say_cut_off(s, &mut v, &[super::laid::New::Dimension(id)]);
    Ok(v)
}

pub(super) fn remove(s: &mut Session, a: &Value) -> Res {
    let ids: Vec<ConstraintId> = args::array(a, "ids")?
        .iter()
        .map(|v| args::constraint(&s.editor.doc, v))
        .collect::<Result<_, _>>()?;
    let ed = &mut s.editor;
    ed.doc.begin();
    for id in &ids {
        ed.doc.remove_constraint(*id);
    }
    ed.commit("Remove constraints");
    Ok(json!({ "removed": ids.iter().map(|c| c.to_string()).collect::<Vec<_>>() }))
}

fn kind(v: Option<&str>) -> Result<Kind, String> {
    Ok(match v.unwrap_or("length") {
        "length" => Kind::Length,
        "angle" => Kind::Angle,
        "number" => Kind::Number,
        other => {
            return Err(format!(
                "unknown variable kind `{other}` (length, angle or number)"
            ));
        }
    })
}

/// Every variable, as the tools list it.
fn variables_now(s: &mut Session) -> Vec<(String, Value)> {
    let doc = &s.editor.doc;
    let eval = s.editor.evaluation();
    doc.variables()
        .map(|(id, v)| {
            let value = match eval.value(doc, id) {
                Some(Ok(x)) => args::num(x),
                Some(Err(e)) => json!(format!("error: {}", e.0)),
                None => Value::Null,
            };
            let said = json!({ "name": v.name, "expression": v.expr, "value": value });
            (v.name.clone(), said)
        })
        .collect()
}

pub(super) fn variables(s: &mut Session, a: &Value) -> Res {
    let empty = Vec::new();
    let before = variables_now(s);
    let set = match a.get("set") {
        Some(_) => args::array(a, "set")?,
        None => &empty,
    };
    for (i, v) in set.iter().enumerate() {
        let at = |e: String| format!("set[{i}]: {e}");
        let name = args::str_(v, "name").map_err(at)?;
        let existing = s.editor.doc.variable_named(name);
        let k = match (args::opt_str(v, "kind").map_err(at)?, existing) {
            (None, Some(id)) => s.editor.doc.variable(id).map_or(Kind::Length, |v| v.kind),
            (k, _) => kind(k).map_err(at)?,
        };
        let text = match v.get("value") {
            Some(Value::Number(n)) => s
                .editor
                .doc
                .units()
                .literal(k, n.as_f64().unwrap_or_default()),
            Some(Value::String(t)) => t.clone(),
            _ => return Err(at("`value` (a number or an expression) is required".into())),
        };
        match existing {
            Some(id) => {
                if s.editor.doc.variable(id).is_some_and(|v| v.kind != k) {
                    s.editor
                        .set_variable_kind(id, k)
                        .map_err(|e| at(e.to_string()))?;
                }
                s.editor
                    .set_variable(id, &text)
                    .map_err(|e| at(e.to_string()))?;
            }
            None => {
                s.editor
                    .add_variable(name, &text, k)
                    .map_err(|e| at(e.to_string()))?;
            }
        }
    }
    if let Some(Value::Array(names)) = a.get("remove") {
        for n in names {
            let name = n.as_str().ok_or("`remove` lists variable names")?;
            let id = s
                .editor
                .doc
                .variable_named(name)
                .ok_or(format!("no variable `{name}`"))?;
            s.editor
                .remove_variable(id)
                .map_err(|e| format!("{name}: {e}"))?;
        }
    }
    // What was asked for and what followed it; the rest only when it is asked for (or nothing
    // was changed, which asks to see them).
    let named: Vec<&str> = (set.iter())
        .filter_map(|v| v.get("name").and_then(Value::as_str))
        .collect();
    let changes = !set.is_empty() || a.get("remove").is_some_and(|v| !v.is_null());
    let all = !changes || args::opt_bool(a, "all")?.unwrap_or(false);
    let now = variables_now(s);
    let total = now.len();
    let vars: Vec<Value> = (now.into_iter())
        .filter(|v| all || named.contains(&v.0.as_str()) || !before.contains(v))
        .map(|(_, said)| said)
        .collect();
    let others = total - vars.len();
    let mut out = json!({ "variables": vars });
    if others > 0 {
        out["unchanged"] = json!(others);
    }
    Ok(out)
}
