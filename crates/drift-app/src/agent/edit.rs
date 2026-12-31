//! Changing geometry: move, rotate, scale, mirror, arrays, offset, trim, fillet, delete;
//! and layers, fills and text.

use std::collections::BTreeSet;

use drift_core::{
    DVec2, EntityId, EntityKind, FillId, FillKind, Hatch, Layer, LayerId, LineKind, LineType,
    LineWeight, Rgb, TextId,
};
use drift_solver::Param;
use serde_json::{Value, json};

use super::args::{self, AnyId};
use super::text;
use super::{Res, Session};
use drift_edit::fills::FillStyle;
use drift_edit::modify::{Area, CuttingSet};

fn ids_json(ids: &[EntityId]) -> Value {
    json!(ids.iter().map(|i| args::id(*i)).collect::<Vec<_>>())
}

/// Curves (and lone points) to act on: points that define curves are left to follow them.
fn targets(s: &Session, a: &Value) -> Result<Vec<EntityId>, String> {
    let ids = args::entities_at(&s.editor.doc, a, "ids")?;
    if ids.is_empty() {
        return Err("`ids` is empty".into());
    }
    if let Some(id) = ids.iter().find(|id| s.editor.is_locked(**id)) {
        return Err(format!("{id} is on a locked layer"));
    }
    Ok(ids)
}

/// The curves (and lone points) and the texts among `ids`, to transform together.
fn picked(s: &Session, a: &Value) -> Result<(Vec<EntityId>, Vec<TextId>), String> {
    let doc = &s.editor.doc;
    let (mut ids, mut texts) = (Vec::new(), Vec::new());
    for v in args::array(a, "ids")? {
        if text::is_id(v) {
            let t = text::id(doc, v).map_err(|e| format!("`ids`: {e}"))?;
            if !texts.contains(&t) {
                texts.push(t);
            }
        } else {
            ids.push(args::entity(doc, v).map_err(|e| format!("`ids`: {e}"))?);
        }
    }
    if ids.is_empty() && texts.is_empty() {
        return Err("`ids` is empty".into());
    }
    if let Some(id) = ids.iter().find(|id| s.editor.is_locked(**id)) {
        return Err(format!("{id} is on a locked layer"));
    }
    text::unlocked(doc, &texts)?;
    Ok((ids, texts))
}

/// The middle of the curves and texts: what a turn or a scale is about when no point is given.
fn middle(s: &Session, ids: &[EntityId], texts: &[TextId]) -> Option<DVec2> {
    let boxes = [s.editor.bounds_of(ids), text::bounds(s, texts)];
    let mut all = drift_core::Bounds::EMPTY;
    for b in boxes.into_iter().flatten() {
        all.include(b.min);
        all.include(b.max);
    }
    (!all.is_empty()).then(|| all.center())
}

pub(super) fn move_point(s: &mut Session, a: &Value) -> Res {
    let p = args::point_at(&s.editor.doc, a, "point")?;
    let to = args::vec2_at(a, "to")?;
    if !s.editor.move_point_to(p, to) {
        return Err(format!(
            "{p} can't go there: its relations and dimensions hold it elsewhere"
        ));
    }
    Ok(json!({ "point": args::id(p), "at": args::pt(s.editor.doc.point(p).unwrap_or_default()) }))
}

/// The arrays whose source and copies are among `ids`: they move whole.
fn arrays_among(
    ed: &mut drift_edit::editor::Editor,
    ids: &[EntityId],
) -> Vec<drift_edit::arrays::MovingArray> {
    let picked = std::mem::replace(&mut ed.selection, ids.iter().copied().collect());
    let blocks = std::mem::take(&mut ed.selected_instances);
    let arrays = ed.arrays_moving(ids, &[]);
    (ed.selection, ed.selected_instances) = (picked, blocks);
    arrays
}

/// Refused when `ids` only follow something else: an array's copies, an offset's pieces.
fn movable(s: &mut Session, ids: &[EntityId]) -> Result<(), String> {
    if s.editor.guard_owned(ids, drift_edit::walls::Op::Move) {
        return Ok(());
    }
    Err(s.editor.out.notice.take().unwrap_or_default())
}

/// Move `ids` by `delta`, their constraints pulling what's attached.
fn shift(s: &mut Session, ids: &[EntityId], delta: DVec2) -> Result<(), String> {
    movable(s, ids)?;
    let ed = &mut s.editor;
    let arrays = arrays_among(ed, ids);
    ed.doc.begin();
    let dragged: Vec<Param> = ed
        .doc
        .defining_points(ids.iter().copied())
        .iter()
        .copied()
        .flat_map(Param::point)
        .collect();
    if !ed.drag_to(ids, delta, &dragged) {
        ed.doc.rollback();
        ed.sync();
        return Err(
            "its relations and dimensions hold it in place (remove or change them first)".into(),
        );
    }
    ed.place_arrays(&arrays, drift_edit::arrays::ArrayMotion::Move(delta));
    if !ed.commit("Move") {
        return Err(ed.out.notice.take().unwrap_or("the move conflicts".into()));
    }
    Ok(())
}

/// Copy `ids` in place with the relations among them; the copies, in order.
fn copy(s: &mut Session, ids: &[EntityId]) -> Vec<EntityId> {
    let picked = drift_edit::clipboard::Picked {
        curves: ids.to_vec(),
        instances: Vec::new(),
        texts: Vec::new(),
        fills: Default::default(),
        annotations: Vec::new(),
    };
    let ed = &mut s.editor;
    let source = ed.doc.clone();
    ed.doc.begin();
    let made = drift_edit::clipboard::copy_into(&source, &mut ed.doc, &picked, DVec2::ZERO, true);
    ed.commit("Copy");
    ids.iter()
        .filter_map(|id| made.entities.get(id).copied())
        .collect()
}

pub(super) fn transform(s: &mut Session, a: &Value) -> Res {
    let op = args::str_(a, "op")?;
    let (ids, texts) = picked(s, a)?;
    if !texts.is_empty() && op.ends_with("_array") {
        return Err(
            "text can't be arrayed: copy it with a move and `copy`: true, once for each place"
                .into(),
        );
    }
    let want_copy = args::opt_bool(a, "copy")?.unwrap_or(false);
    let (ids, texts) = if want_copy && matches!(op, "move" | "rotate" | "scale") {
        let ids = if ids.is_empty() { ids } else { copy(s, &ids) };
        (ids, text::copies(s, &texts))
    } else {
        (ids, texts)
    };
    let mut result = json!({ "op": op, "ids": ids_json(&ids) });
    if !texts.is_empty() {
        result["texts"] = text::ids_json(&texts);
    }
    // (Copies of an array whose source isn't among them stay: they aren't said to have gone.)
    let left: Vec<EntityId> = (ids.iter().copied())
        .filter(|id| {
            let array = s.editor.array_of(*id).and_then(|a| s.editor.doc.array(a));
            array.is_some_and(|a| !a.source.iter().all(|c| ids.contains(c)))
        })
        .collect();
    if matches!(op, "move" | "rotate" | "scale") && !left.is_empty() && left.len() < ids.len() {
        let gone: Vec<EntityId> = (ids.iter().copied())
            .filter(|i| !left.contains(i))
            .collect();
        result["ids"] = ids_json(&gone);
        result["left"] = ids_json(&left);
        result["note"] =
            json!("an array's copies follow their source: move the source, or use edit_array");
    }
    match op {
        "move" => {
            let by = args::vec2_at(a, "by")?;
            if !ids.is_empty() {
                shift(s, &ids, by)?;
            }
            text::place(s, &texts, &text::Motion::Move(by));
        }
        "rotate" => {
            movable(s, &ids)?;
            let degrees = super::arrays::degrees(&s.editor, a, "angle")?;
            let about = match args::opt_vec2(a, "about")? {
                Some(p) => p,
                None => middle(s, &ids, &texts).ok_or("nothing to rotate")?,
            };
            if !ids.is_empty() {
                let ed = &mut s.editor;
                let points: BTreeSet<EntityId> = ed.doc.defining_points(ids.iter().copied());
                let arrays = arrays_among(ed, &ids);
                ed.doc.begin();
                let (ok, removed) = ed.rotate_geometry(&ids, &points, about, degrees);
                if !ok {
                    ed.doc.rollback();
                    ed.sync();
                    return Err("its constraints don't allow it to turn".into());
                }
                let pivot = about;
                ed.place_arrays(
                    &arrays,
                    drift_edit::arrays::ArrayMotion::Turn { pivot, degrees },
                );
                if drift_edit::editor::is_quarter_turn(degrees) {
                    ed.restore_after_rotation(&removed, degrees);
                } else if !removed.is_empty() {
                    result["relations_removed"] = json!(removed.len());
                }
                if !ed.commit("Rotate") {
                    return Err(ed.out.notice.take().unwrap_or("the turn conflicts".into()));
                }
            }
            text::place(s, &texts, &text::Motion::Turn { about, degrees });
        }
        "scale" => {
            movable(s, &ids)?;
            let factor = match a.get("factor") {
                Some(Value::Array(_)) => args::vec2_at(a, "factor")?,
                _ => DVec2::splat(args::f64_(a, "factor")?),
            };
            if factor.x <= 0.0 || factor.y <= 0.0 {
                return Err("`factor` must be positive".into());
            }
            if !texts.is_empty() && factor.x != factor.y {
                return Err(
                    "text scales by one factor: its letters can't be stretched (give `factor` \
                     as a number)"
                        .into(),
                );
            }
            let about = match args::opt_vec2(a, "about")? {
                Some(p) => p,
                None => middle(s, &ids, &texts).ok_or("nothing to scale")?,
            };
            if !ids.is_empty() {
                let ed = &mut s.editor;
                let points = ed.doc.defining_points(ids.iter().copied());
                let arrays = arrays_among(ed, &ids);
                ed.doc.begin();
                if !ed.scale_geometry(&ids, &points, about, factor, true, &arrays) {
                    ed.doc.rollback();
                    ed.sync();
                    return Err("its constraints don't allow that size".into());
                }
                if !ed.commit("Scale") {
                    return Err(ed.out.notice.take().unwrap_or("the scale conflicts".into()));
                }
            }
            let factor = factor.x;
            text::place(s, &texts, &text::Motion::Scale { about, factor });
        }
        "mirror" => {
            let axis = args::entity_at(&s.editor.doc, a, "axis")?;
            // (Mirrored text still reads forwards: its middle lands in the mirror image.)
            let riders = text::riders(s, &texts);
            let (made, _, (made_texts, _)) = s
                .editor
                .mirror_with(&ids, &[], axis, &riders)
                .map_err(|e| e.to_string())?;
            if !args::opt_bool(a, "keep_original")?.unwrap_or(true) {
                let ed = &mut s.editor;
                ed.doc.begin();
                ed.doc.delete(ids.iter().copied().filter(|id| *id != axis));
                for t in &texts {
                    ed.doc.remove_text(*t);
                }
                ed.commit("Delete originals");
            }
            result["created"] = ids_json(&made);
            if !made_texts.is_empty() {
                result["created_texts"] = text::ids_json(&made_texts);
            }
        }
        "linear_array" | "circular_array" | "path_array" => {
            let made = super::arrays::make(s, a, op, &ids)?;
            for (k, v) in made.as_object().into_iter().flatten() {
                result[k] = v.clone();
            }
        }
        other => return Err(format!("unknown op `{other}`")),
    }
    Ok(result)
}

pub(super) fn offset(s: &mut Session, a: &Value) -> Res {
    let id = args::entity_at(&s.editor.doc, a, "id")?;
    let distance = args::f64_(a, "distance")?;
    let side = args::vec2_at(a, "side")?;
    let x = s
        .editor
        .offset(id, distance, side)
        .map_err(|e| e.to_string())?;
    let made = s.editor.offset_curves(x);
    Ok(json!({
        "offset": x.to_string(),
        "created": ids_json(&made),
        "note": "offset (follows its source; Detach to edit the curves)",
    }))
}

pub(super) fn trim(s: &mut Session, a: &Value) -> Res {
    let id = args::entity_at(&s.editor.doc, a, "id")?;
    if a.get("remove").is_some() {
        return trim_by(s, a, id);
    }
    let at = args::vec2_at(a, "at")?;
    // Only these curves cut (or are reached), when given.
    let mut against = match a.get("against") {
        Some(_) => Some(
            CuttingSet::of(
                &s.editor.doc,
                args::entities_at(&s.editor.doc, a, "against")?,
            )
            .ok_or("`against`: none of those is a curve")?,
        ),
        None => None,
    };
    let ed = &mut s.editor;
    match args::opt_str(a, "mode")?.unwrap_or("trim") {
        "trim" => ed
            .trim_at_against(id, at, against.as_mut())
            .map_err(|e| e.to_string())?,
        "extend" => ed
            .extend_at_against(id, at, against.as_ref())
            .map_err(|e| e.to_string())?,
        "split" => {
            // `split_at` gives the point at the cut; the new piece is the other curve there.
            let point = ed.split_at(id, at).map_err(|e| e.to_string())?;
            let rest = ed
                .doc
                .users_of(point)
                .find(|u| *u != id)
                .ok_or("the split made no second piece")?;
            return Ok(
                json!({ "pieces": [args::id(id), args::id(rest)], "point": args::id(point) }),
            );
        }
        other => return Err(format!("unknown mode `{other}` (trim, extend or split)")),
    }
    Ok(json!({ "done": true }))
}

/// Whether a side word is `inside` (else `outside`).
fn side(a: &Value, key: &str) -> Result<Option<bool>, String> {
    match args::opt_str(a, key)? {
        None => Ok(None),
        Some("inside") => Ok(Some(true)),
        Some("outside") => Ok(Some(false)),
        Some(other) => Err(format!("`{key}` is inside or outside, not `{other}`")),
    }
}

/// Trim the shape of `id` (and `ids`) where it lies inside or outside the closed shape `by`,
/// cut by that shape alone; with `and_remove`, then the shape `by` where it lies inside or
/// outside the first shape as it was. Union: inside, inside; notch (the first minus `by`):
/// inside, outside; overlap: outside, outside.
fn trim_by(s: &mut Session, a: &Value, id: EntityId) -> Res {
    let doc = &s.editor.doc;
    let mut what = vec![id];
    if a.get("ids").is_some() {
        what.extend(args::entities_at(doc, a, "ids")?);
    }
    let by = args::entities_at(doc, a, "by")?;
    let first = side(a, "remove")?.ok_or("`remove` is required")?;
    let then = side(a, "and_remove")?;
    let ed = &mut s.editor;
    let (what, by) = (ed.shape_curves(&what), ed.shape_curves(&by));
    // The inside of `by`: as given (a shape trimmed open since keeps the inside it had), or
    // as its curves close it now.
    let by_area = match a.get("inside_of") {
        Some(_) => Area {
            loops: args::array(a, "inside_of")?
                .iter()
                .map(|lp| {
                    lp.as_array()
                        .ok_or("`inside_of`: each is a list of points")?
                        .iter()
                        .map(args::vec2)
                        .collect::<Result<Vec<_>, _>>()
                })
                .collect::<Result<_, String>>()?,
        },
        None => ed.closed_area(&by).ok_or("`by` isn't a closed shape")?,
    };
    // (The first shape's inside as it is now: it may be trimmed open below.)
    let what_area = match then {
        Some(_) => Some(
            ed.closed_area(&what)
                .ok_or("`id` isn't a closed shape, so `and_remove` can't tell its inside")?,
        ),
        None => None,
    };
    let done = ed
        .trim_by(&what, &by, &by_area, first)
        .map_err(|e| e.to_string())?;
    let (mut trimmed, mut made, mut skipped) = (done.trimmed, done.made, done.skipped);
    if let (Some(inside), Some(area)) = (then, what_area) {
        let mut now: Vec<EntityId> = what
            .iter()
            .copied()
            .filter(|c| ed.doc.contains(*c))
            .collect();
        now.extend(&made);
        let done = ed
            .trim_by(&by, &now, &area, inside)
            .map_err(|e| e.to_string())?;
        trimmed += done.trimmed;
        made.extend(done.made);
        for why in done.skipped {
            if !skipped.contains(&why) {
                skipped.push(why);
            }
        }
    }
    made.retain(|c| ed.doc.contains(*c));
    Ok(json!({ "trimmed": trimmed, "made": ids_json(&made), "skipped": skipped }))
}

/// The corner point: a point id, or the point at (or nearest to) a coordinate where two
/// curves meet.
fn corner(s: &Session, v: &Value) -> Result<EntityId, String> {
    let doc = &s.editor.doc;
    if !v.is_array() && !v.is_object() {
        return args::point_at(doc, &json!({ "corner": v }), "corner");
    }
    let at = args::vec2(v)?;
    doc.iter()
        .filter_map(|(id, e)| match e.kind {
            EntityKind::Point(p) if doc.users_of(id).count() >= 2 => Some((id, p.distance(at))),
            _ => None,
        })
        .min_by(|x, y| x.1.total_cmp(&y.1))
        .map(|(id, _)| id)
        .ok_or("no corner there".into())
}

/// The corners: one (an id or a coordinate) or a list of them.
fn corners(s: &Session, a: &Value) -> Result<Vec<EntityId>, String> {
    let v = a.get("corner").ok_or("`corner` is required")?;
    let many = v
        .as_array()
        .is_some_and(|items| items.first().is_some_and(|f| !f.is_number()));
    if !many {
        return Ok(vec![corner(s, v)?]);
    }
    let mut out = Vec::new();
    for item in v.as_array().into_iter().flatten() {
        let p = corner(s, item)?;
        if out.contains(&p) {
            return Err(format!("`corner`: {} is listed twice", args::id(p)));
        }
        out.push(p);
    }
    Ok(out)
}

pub(super) fn fillet(s: &mut Session, a: &Value) -> Res {
    let ps = corners(s, a)?;
    let many = a.get("corner").is_some_and(|v| {
        v.as_array()
            .is_some_and(|items| items.first().is_some_and(|f| !f.is_number()))
    });
    let ed = &mut s.editor;
    let made = if let Some(r) = args::opt_f64(a, "radius")? {
        ed.fillet_corners(&ps, r).map_err(|e| e.to_string())?
    } else {
        let (d1, d2) = match a.get("chamfer") {
            Some(Value::Array(v)) if v.len() == 2 => (
                v[0].as_f64().ok_or("`chamfer` is a distance or two")?,
                v[1].as_f64().ok_or("`chamfer` is a distance or two")?,
            ),
            Some(Value::Number(n)) => {
                let d = n.as_f64().unwrap_or_default();
                (d, d)
            }
            _ => return Err("give a `radius` (fillet) or a `chamfer` distance".into()),
        };
        ed.chamfer_corners(&ps, d1, d2).map_err(|e| e.to_string())?
    };
    Ok(if many {
        json!({ "created": ids_json(&made), "corner": ids_json(&ps) })
    } else {
        json!({ "created": args::id(made[0]), "corner": args::id(ps[0]) })
    })
}

pub(super) fn delete(s: &mut Session, a: &Value) -> Res {
    let doc = &s.editor.doc;
    let ids: Vec<AnyId> = args::array(a, "ids")?
        .iter()
        .map(|v| args::any_id(doc, v))
        .collect::<Result<_, _>>()?;
    let ed = &mut s.editor;
    // Part of an array's copies would only come back.
    for (id, array) in ed.doc.arrays() {
        let (curves, blocks) = (array.made.curves.values(), array.made.blocks.values());
        let copies: Vec<bool> = curves
            .map(|c| ids.iter().any(|x| matches!(x, AnyId::Entity(e) if e == c)))
            .chain(blocks.map(|b| {
                ids.iter()
                    .any(|x| matches!(x, AnyId::Instance(i) if i == b))
            }))
            .collect();
        let source = (array.source.iter())
            .all(|c| ids.iter().any(|x| matches!(x, AnyId::Entity(e) if e == c)))
            && (array.blocks.iter()).all(|b| {
                ids.iter()
                    .any(|x| matches!(x, AnyId::Instance(i) if i == b))
            });
        // (With its source, an array goes whole.)
        let whole = source || copies.iter().all(|c| *c);
        let fill =
            |x: &AnyId| matches!(x, AnyId::Fill(f) if array.made.fills.values().any(|m| m == f));
        if !whole && (copies.contains(&true) || ids.iter().any(fill)) {
            return Err(format!(
                "array {id}'s copies follow their source: delete all of them, leave some out with \
                 edit_array, or edit the source"
            ));
        }
    }
    // (An opening in a wall that goes too goes with it.)
    let openings: Vec<_> = ids
        .iter()
        .filter_map(|id| match id {
            AnyId::Opening(o) => Some(*o),
            _ => None,
        })
        .collect();
    if !openings.is_empty() {
        ed.delete_openings(&openings);
    }
    ed.doc.begin();
    let mut entities = Vec::new();
    for id in &ids {
        match *id {
            AnyId::Entity(e) => entities.push(e),
            AnyId::Wall(w) => entities.extend(ed.wall_curves(w)),
            AnyId::Opening(_) => {}
            AnyId::Instance(i) => ed.doc.remove_instance(i),
            AnyId::Constraint(c) => ed.doc.remove_constraint(c),
            AnyId::Fill(f) => ed.doc.remove_fill(f),
            AnyId::Text(t) => ed.doc.remove_text(t),
        }
    }
    ed.delete_curves(entities);
    ed.selection.clear();
    ed.commit("Delete");
    Ok(json!({ "deleted": ids.len() }))
}

pub(super) fn set_construction(s: &mut Session, a: &Value) -> Res {
    let ids = targets(s, a)?;
    let on = args::opt_bool(a, "construction")?.unwrap_or(true);
    let style = match args::opt_str(a, "style")? {
        Some("solid") => LineKind::Solid,
        Some("construction") => LineKind::Construction,
        Some("centre_line" | "center_line") => LineKind::Center,
        Some(other) => {
            return Err(format!(
                "unknown style `{other}` (solid, construction or centre_line)"
            ));
        }
        None if on => LineKind::Construction,
        None => LineKind::Solid,
    };
    let ed = &mut s.editor;
    ed.doc.begin();
    for id in &ids {
        ed.doc.set_style(*id, style);
    }
    ed.commit("Construction");
    Ok(json!({ "ids": ids_json(&ids), "style": args::style_name(style) }))
}

/// Apply a layer description's properties to `layer`.
fn layer_props(l: &mut Layer, v: &Value) -> Result<(), String> {
    if let Some(name) = args::opt_str(v, "name")? {
        l.name = name.to_owned();
    }
    if let Some(c) = args::opt_str(v, "color")? {
        l.color = Some(Rgb::parse(c).ok_or(format!("colour `{c}` isn't like #rrggbb"))?);
    }
    if let Some(w) = args::opt_f64(v, "weight_mm")? {
        l.weight = LineWeight::nearest_cad(w);
    }
    if let Some(t) = args::opt_str(v, "line_type")? {
        l.line_type = LineType::from_name(t).ok_or(format!(
            "line type `{t}` isn't one of continuous, dashed, hidden, center, phantom"
        ))?;
    }
    if let Some(b) = args::opt_bool(v, "visible")? {
        l.visible = b;
    }
    if let Some(b) = args::opt_bool(v, "locked")? {
        l.locked = b;
    }
    Ok(())
}

pub(super) fn layers(s: &mut Session, a: &Value) -> Res {
    let ed = &mut s.editor;
    let as_now = |doc: &drift_core::Document| -> Vec<(LayerId, Layer, bool)> {
        let current = doc.current_layer();
        doc.layers()
            .map(|(id, l)| (id, l.clone(), id == current))
            .collect()
    };
    let before = as_now(&ed.doc);
    // The layers the call names, whether or not that changes them.
    let mut named: Vec<LayerId> = Vec::new();
    ed.doc.begin();
    let mut created = Vec::new();
    let result = (|| -> Result<(), String> {
        if let Some(Value::Array(list)) = a.get("create") {
            for v in list {
                let name = args::str_(v, "name")?;
                let mut l = Layer::new(name);
                layer_props(&mut l, v)?;
                created.push(ed.doc.add_layer(l));
            }
        }
        if let Some(Value::Array(list)) = a.get("update") {
            for v in list {
                let id = args::layer(&ed.doc, v.get("layer").ok_or("update needs `layer`")?)?;
                let mut l = ed.doc.layer(id).cloned().ok_or("no such layer")?;
                layer_props(&mut l, v)?;
                ed.doc.set_layer(id, l);
                named.push(id);
            }
        }
        if let Some(assign) = a.get("assign") {
            let id = args::layer(&ed.doc, assign.get("layer").ok_or("assign needs `layer`")?)?;
            // A curve takes its points with it, a shape whose whole outline is named its
            // fill (#266); a wall named by its id goes whole.
            let mut what = drift_edit::editor::LayerMove::default();
            for v in args::array(assign, "ids")? {
                match args::any_id(&ed.doc, v).map_err(|e| format!("`ids`: {e}"))? {
                    AnyId::Entity(e) => {
                        what.entities.insert(e);
                    }
                    AnyId::Wall(w) => what.entities.extend(ed.wall_curves(w)),
                    AnyId::Text(t) => {
                        what.texts.insert(t);
                    }
                    AnyId::Fill(f) => {
                        what.fills.insert(f);
                    }
                    AnyId::Instance(i) => {
                        what.instances.insert(i);
                    }
                    AnyId::Constraint(_) | AnyId::Opening(_) => {
                        return Err(format!(
                            "`ids`: {v} isn't on a layer of its own (curves, texts, fills, \
                             block copies and walls are)"
                        ));
                    }
                }
            }
            ed.put_on_layer(id, &what).map_err(|e| e.to_string())?;
            named.push(id);
        }
        if let Some(Value::Array(list)) = a.get("reorder") {
            for v in list {
                let id = args::layer(&ed.doc, v.get("layer").ok_or("reorder needs `layer`")?)?;
                let others: Vec<LayerId> = (ed.doc.layers().map(|(l, _)| l))
                    .filter(|l| *l != id)
                    .collect();
                let place = |key: &str| -> Result<Option<usize>, String> {
                    let Some(other) = v.get(key).filter(|o| !o.is_null()) else {
                        return Ok(None);
                    };
                    let other = args::layer(&ed.doc, other)?;
                    match others.iter().position(|l| *l == other) {
                        Some(k) => Ok(Some(k)),
                        None => Err(format!("`{key}`: a layer isn't above or below itself")),
                    }
                };
                let index = match (place("above")?, place("below")?, args::opt_str(v, "to")?) {
                    (Some(k), None, None) => k + 1,
                    (None, Some(k), None) => k,
                    (None, None, Some("top")) => others.len(),
                    (None, None, Some("bottom")) => 0,
                    _ => {
                        return Err(
                            "reorder needs one of `above` (a layer), `below` (a layer) or `to` \
                             (top or bottom)"
                                .into(),
                        );
                    }
                };
                ed.doc.reorder_layer(id, index);
            }
        }
        if let Some(Value::Array(list)) = a.get("delete") {
            for v in list {
                let id = args::layer(&ed.doc, v)?;
                ed.doc.remove_layer(id).map_err(|e| e.to_string())?;
            }
        }
        if let Some(v) = a.get("current") {
            let id = args::layer(&ed.doc, v)?;
            ed.doc.set_current_layer(id).map_err(|e| e.to_string())?;
            named.push(id);
        }
        Ok(())
    })();
    if let Err(e) = result {
        ed.doc.rollback();
        return Err(e);
    }
    ed.commit("Layers");
    // The layers the call changed or named; all of them, in draw order, when it changed that
    // order, asks for them, or changes nothing.
    let doc = &ed.doc;
    let given = |key: &str| a.get(key).is_some_and(|v| !v.is_null());
    let changes = ["create", "update", "delete", "assign", "current"]
        .iter()
        .any(|k| given(k));
    let all = !changes || given("reorder") || args::opt_bool(a, "all")?.unwrap_or(false);
    let list = as_now(doc);
    let total = list.len();
    let list: Vec<Value> = (list.into_iter())
        .filter(|l| all || named.contains(&l.0) || !before.contains(l))
        .map(|(id, l, current)| json!({ "id": id.to_string(), "name": l.name, "current": current }))
        .collect();
    let others = total - list.len();
    let mut out = json!({
        "created": created.iter().map(|l| l.to_string()).collect::<Vec<_>>(),
        "layers": list,
        "order": "bottom to top: a layer is drawn over those before it",
    });
    if others > 0 {
        out["unchanged"] = json!(others);
    }
    Ok(out)
}

/// A fill's style from `kind`, `pattern`, `scale`, `angle`, `color` and `opacity`.
pub(super) fn fill_style(s: &mut Session, a: &Value) -> Result<FillStyle, String> {
    let kind = match args::opt_str(a, "kind")?.unwrap_or("hatch") {
        "solid" => FillKind::Solid,
        "paper" => FillKind::Paper,
        "hatch" => {
            let mut h = Hatch::new(args::opt_str(a, "pattern")?.unwrap_or("ANSI31"));
            s.patterns.update(s.editor.doc.custom_patterns());
            let Some(pattern) = s.patterns.get(&h.pattern) else {
                return Err(format!("no hatch pattern `{}`", h.pattern));
            };
            // A pattern with a real size (brick, tile) is drawn at it, as the Fill tool does.
            h.model = pattern.model;
            h.scale = args::opt_f64(a, "scale")?.unwrap_or(1.0);
            h.angle = args::opt_f64(a, "angle")?.unwrap_or(0.0);
            FillKind::Hatch(h)
        }
        other => {
            return Err(format!(
                "unknown fill kind `{other}` (solid, paper or hatch)"
            ));
        }
    };
    let color = match args::opt_str(a, "color")? {
        Some(c) => Some(Rgb::parse(c).ok_or(format!("colour `{c}` isn't like #rrggbb"))?),
        None => None,
    };
    Ok(FillStyle {
        kind,
        color,
        // (Opaque, as a fill made in Drift is.)
        opacity: args::opt_f64(a, "opacity")?.unwrap_or(1.0).clamp(0.0, 1.0),
        weight: None,
    })
}

pub(super) fn add_fill(s: &mut Session, a: &Value) -> Res {
    let at = args::vec2_at(a, "at")?;
    let layer = args::opt_layer(&s.editor.doc, a, "layer")?;
    let style = fill_style(s, a)?;
    let ed = &mut s.editor;
    let style = std::mem::replace(&mut ed.prefs.fill_style, style);
    let before: Vec<FillId> = ed.doc.fills().map(|(id, _)| id).collect();
    let result = ed.add_fill_at(at);
    ed.prefs.fill_style = style;
    let id = result.map_err(|e| match ed.doc.rules().regions_by_layer {
        // (By then the area may well be closed, only not by one layer's curves.)
        true => format!(
            "{e}. This drawing finds closed areas among each layer's curves on their own, so an \
             outline split between layers closes nothing: set_rules with `areas_by_layer`: false \
             finds them among every layer's together"
        ),
        false => e,
    })?;
    // An area that is already filled isn't filled twice: its fill takes the new style.
    let restyled = before.contains(&id);
    if let Some(l) = layer
        && let Some(mut f) = ed.doc.fill(id).cloned()
    {
        f.layer = l;
        ed.update_fill(id, f);
    }
    let regions = ed.regions();
    let area = drift_geom::regions::region_at(&regions, at).map(|r| r.area);
    let mut out = json!({ "id": id.to_string(), "area_mm2": area.map(args::num) });
    // An edge on a hidden layer is an edge all the same: say so, and what stops it.
    let doc = &ed.doc;
    let mut unseen: Vec<String> = (doc.fill(id).into_iter())
        .flat_map(|f| f.boundary.iter())
        .filter_map(|e| doc.get(*e))
        .filter_map(|e| doc.layer(e.layer).filter(|l| !l.visible))
        .map(|l| l.name.clone())
        .collect();
    unseen.sort();
    unseen.dedup();
    if !unseen.is_empty() && !doc.rules().regions_by_layer {
        out["bounded_by_hidden"] = json!({
            "layers": unseen,
            "note": "curves on a hidden layer are among this area's edges: closed areas are found among the curves of every layer, seen or not, so they cut it up. set_rules with `areas_by_layer`: true finds each layer's areas on their own",
        });
    }
    if restyled {
        out["restyled"] = json!(true);
        out["note"] = json!(format!(
            "this area was already filled: {id} took the new style, no new fill was made"
        ));
    }
    Ok(out)
}

/// The drawing's scale (1 : n), for the size of dimensions and new text.
pub(super) fn set_scale(s: &mut Session, a: &Value) -> Res {
    let n = match a.get("scale") {
        Some(Value::String(t)) => drift_core::sheets::parse_scale(t).map_err(|e| e.0)?,
        Some(Value::Number(n)) => {
            drift_core::sheets::parse_scale(&n.to_string()).map_err(|e| e.0)?
        }
        _ => return Err("`scale` is required: \"1:50\", or the n of 1:n".into()),
    };
    // (1/4" = 1'-0" is 1:48, not 1:47.99999999999999.)
    let n = if (n - n.round()).abs() < 1e-9 * n {
        n.round()
    } else {
        n
    };
    use drift_core::Standard;
    let standard = match args::opt_str(a, "style")? {
        None => None,
        Some("iso") => Some(Standard::Iso),
        Some("asme") => Some(Standard::Asme),
        Some("architectural") => Some(Standard::Architectural),
        Some(other) => {
            return Err(format!(
                "unknown `style` {other} (iso, asme or architectural)"
            ));
        }
    };
    let ed = &mut s.editor;
    let was = ed.doc.draft_style();
    let imperial = !ed.doc.units().length.is_metric();
    let mut style = match standard.filter(|x| *x != was.standard) {
        Some(x) => crate::app::drafting_ui::restandard_in(was, x, imperial),
        None => was,
    };
    style.scale = n;
    if style != was {
        ed.doc.begin();
        ed.doc.set_draft_style(style);
        ed.commit("Drawing scale");
    }
    Ok(
        json!({ "scale": drift_core::sheets::scale_label(n, imperial), "text_height": args::num(style.text_world_height()) }),
    )
}

/// The drawing's rules for closed areas and fills, as the tools name them.
pub(super) fn rules_json(r: drift_core::DrawingRules) -> Value {
    json!({
        "areas_by_layer": r.regions_by_layer,
        "fills_cover": r.stacked_fills,
        "follow_divided_fills": r.follow_divided_fills,
    })
}

/// Change the drawing's rules for closed areas and fills (Drawing settings in Drift).
pub(super) fn set_rules(s: &mut Session, a: &Value) -> Res {
    let by_layer = args::opt_bool(a, "areas_by_layer")?;
    let cover = args::opt_bool(a, "fills_cover")?;
    let follow = args::opt_bool(a, "follow_divided_fills")?;
    if by_layer.is_none() && cover.is_none() && follow.is_none() {
        return Err(
            "nothing to change: give `areas_by_layer`, `fills_cover` or `follow_divided_fills`"
                .into(),
        );
    }
    let ed = &mut s.editor;
    ed.change_rules(|r| {
        r.regions_by_layer = by_layer.unwrap_or(r.regions_by_layer);
        r.stacked_fills = cover.unwrap_or(r.stacked_fills);
        r.follow_divided_fills = follow.unwrap_or(r.follow_divided_fills);
    });
    // (The fills follow the areas as they are found now.)
    ed.settle_areas();
    Ok(json!({ "rules": rules_json(ed.doc.rules()) }))
}
