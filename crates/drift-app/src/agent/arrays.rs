//! Arrays by the tools: `transform`'s linear, circular and path arrays, made as arrays that
//! follow their source (#874), and `edit_array`, which changes one.

use std::collections::BTreeSet;

use drift_core::arrays::{MOST_PLACES, place_at, place_of};
use drift_core::{
    Across, Amount, Array, ArrayId, ArrayLayout, DVec2, Document, EntityId, Kind, PathSizing,
    Sizing,
};
use drift_edit::editor::Editor;
use serde_json::{Value, json};

use super::args::{self, num, pt};
use super::{Res, Session};

/// Why `ids` can't be an array that follows them, if they can't.
pub(super) fn why_plain(ed: &Editor, ids: &[EntityId]) -> Option<&'static str> {
    let point = |id: &EntityId| ed.doc.get(*id).is_some_and(|e| e.kind.is_point());
    if ids.iter().any(point) {
        return Some("of points");
    }
    ed.no_live_array(ids, &[], &Default::default())
}

/// The most curves a call copies: more would fill the memory.
const MOST_CURVES: f64 = 200_000.0;

/// Refuse what `a` gives of `keys`, which `what` has no use for: better than to pass it over.
fn refuse(a: &Value, keys: &[&str], what: &str) -> Result<(), String> {
    let given = |k: &&&str| !matches!(a.get(**k), None | Some(Value::Null | Value::Bool(false)));
    match keys.iter().find(given) {
        Some(k) => Err(format!("{what} has no `{k}`")),
        None => Ok(()),
    }
}

/// Refuse what a grid's `rows` don't have.
fn check_rows(a: &Value) -> Result<(), String> {
    const KEYS: [&str; 5] = ["count", "spacing", "length", "angle", "clear"];
    let given = a.get("rows").and_then(Value::as_object);
    match given.and_then(|r| r.keys().find(|k| !KEYS.contains(&k.as_str()))) {
        Some(k) => Err(format!(
            "`rows` has no `{k}` (it takes {})",
            KEYS.join(", ")
        )),
        None => Ok(()),
    }
}

/// Whether the spacing is the gap left: not one a length works out, center to center.
fn clear(a: &Value, now: bool, sizing: &Sizing) -> Result<bool, String> {
    let asked = args::opt_bool(a, "clear")?;
    let by_length = matches!(sizing, Sizing::Length { .. });
    if by_length && asked == Some(true) {
        return Err("`clear` goes with a spacing, not with a count over a length".into());
    }
    Ok(asked.unwrap_or(now) && !by_length)
}

/// An angle in degrees: a number, or text with a unit or variables.
pub(super) fn degrees(ed: &Editor, a: &Value, key: &str) -> Result<f64, String> {
    Ok(needed(amount(ed, a, key, Kind::Angle)?, key)?.value)
}

/// A number an array is set by: a number (mm, degrees), or text as typed, which is kept where
/// it uses variables.
fn amount(ed: &Editor, a: &Value, key: &str, kind: Kind) -> Result<Option<Amount>, String> {
    match a.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => Ok(n.as_f64().map(Amount::from)),
        Some(Value::String(t)) => (ed.array_amount(t, kind))
            .map(Some)
            .map_err(|e| format!("`{key}`: {e}")),
        Some(v) => Err(format!("`{key}` must be a number or text, not {v}")),
    }
}

fn needed(v: Option<Amount>, key: &str) -> Result<Amount, String> {
    v.ok_or(format!("`{key}` is required"))
}

/// What a row is sized by, from what of `count`, `spacing` and `length` is given.
fn sizing(ed: &Editor, a: &Value) -> Result<Sizing, String> {
    let count = amount(ed, a, "count", Kind::Number)?;
    let spacing = amount(ed, a, "spacing", Kind::Length)?;
    let length = amount(ed, a, "length", Kind::Length)?;
    match (count, spacing, length) {
        (Some(_), Some(_), Some(_)) => Err("give two of `count`, `spacing` and `length`".into()),
        (Some(count), Some(spacing), None) => Ok(Sizing::Spacing { count, spacing }),
        (Some(count), None, Some(length)) => Ok(Sizing::Length { count, length }),
        (None, Some(most), Some(length)) => Ok(Sizing::Fill { most, length }),
        _ => Err("a row needs two of `count`, `spacing` and `length`".into()),
    }
}

fn path_sizing(ed: &Editor, a: &Value) -> Result<PathSizing, String> {
    let count = amount(ed, a, "count", Kind::Number)?;
    let spacing = amount(ed, a, "spacing", Kind::Length)?;
    match (count, spacing) {
        (Some(count), Some(spacing)) => Ok(PathSizing::Spacing { count, spacing }),
        (Some(count), None) => Ok(PathSizing::Even { count }),
        (None, Some(most)) => Ok(PathSizing::Fill { most }),
        (None, None) => Err("an array along a path needs `count`, `spacing`, or both".into()),
    }
}

/// A grid's second direction.
fn rows(ed: &Editor, a: &Value) -> Result<Option<Across>, String> {
    let Some(r) = a.get("rows").filter(|r| !r.is_null()) else {
        return Ok(None);
    };
    if !r.is_object() {
        return Err("`rows` is { count, spacing, angle? }".into());
    }
    check_rows(a)?;
    let sizing = sizing(ed, r).map_err(|e| format!("`rows`: {e}"))?;
    Ok(Some(Across {
        angle: amount(ed, r, "angle", Kind::Angle)?.unwrap_or(90.0.into()),
        clear: clear(r, false, &sizing).map_err(|e| format!("`rows`: {e}"))?,
        sizing,
    }))
}

/// A layout to be set.
fn unset() -> ArrayLayout {
    ArrayLayout::Path {
        path: Vec::new(),
        reverse: false,
        sizing: PathSizing::Even { count: 2.0.into() },
        align: true,
    }
}

/// `transform`'s linear_array, circular_array and path_array.
pub(super) fn make(s: &mut Session, a: &Value, op: &str, ids: &[EntityId]) -> Res {
    // (Each once, whatever the ids given.)
    let mut seen = BTreeSet::new();
    let ids: Vec<EntityId> = (ids.iter().copied()).filter(|i| seen.insert(*i)).collect();
    let ids = ids.as_slice();
    let (keys, what): (&[&str], _) = match op {
        "linear_array" if a.get("by").is_some_and(|b| !b.is_null()) => (
            &[
                "spacing",
                "length",
                "direction",
                "about",
                "angle",
                "along",
                "align",
                "reverse",
            ],
            "a linear array with `by`",
        ),
        "linear_array" => (
            &["about", "angle", "along", "align", "reverse"],
            "a linear array (its way is `direction`)",
        ),
        "circular_array" => (
            &[
                "by",
                "spacing",
                "length",
                "direction",
                "clear",
                "rows",
                "along",
                "align",
                "reverse",
            ],
            "a circular array",
        ),
        _ => (
            &[
                "by",
                "length",
                "direction",
                "clear",
                "rows",
                "about",
                "angle",
                "dimension",
            ],
            "an array along a path",
        ),
    };
    refuse(a, keys, what)?;
    let ed = &s.editor;
    let mut draft = ed.array_draft(ids, &[], unset(), Default::default());
    if ids.iter().all(|i| ed.doc.point(*i).is_ok()) {
        // (Points alone have no middle to go by, and are only ever copied plain.)
        draft.source = ids.to_vec();
        draft.base = drift_core::ArrayBase::Point(ids[0]);
    }
    let by = args::opt_vec2(a, "by")?;
    let mut along = None;
    draft.layout = match op {
        "linear_array" => {
            let (direction, sizing) = match by {
                Some(by) => {
                    let count = needed(amount(ed, a, "count", Kind::Number)?, "count")?;
                    if by == DVec2::ZERO {
                        return Err("the spacing can't be zero".into());
                    }
                    let degrees = (by.to_angle().to_degrees() * 1e9).round() / 1e9;
                    let spacing = by.length().into();
                    (degrees.into(), Sizing::Spacing { count, spacing })
                }
                None => (
                    amount(ed, a, "direction", Kind::Angle)?.unwrap_or_default(),
                    sizing(ed, a)?,
                ),
            };
            ArrayLayout::Linear {
                direction,
                clear: clear(a, false, &sizing)?,
                sizing,
                across: rows(ed, a)?,
            }
        }
        "circular_array" => {
            let about = args::vec2_at(a, "about")?;
            ArrayLayout::Circular {
                center: [about.x.into(), about.y.into()],
                count: needed(amount(ed, a, "count", Kind::Number)?, "count")?,
                angle: amount(ed, a, "angle", Kind::Angle)?.unwrap_or(360.0.into()),
            }
        }
        _ => {
            let on = args::entity_at(&ed.doc, a, "along")?;
            along = Some((on, args::opt_bool(a, "reverse")?.unwrap_or(false)));
            ArrayLayout::Path {
                path: Vec::new(),
                reverse: false,
                sizing: path_sizing(ed, a)?,
                align: args::opt_bool(a, "align")?.unwrap_or(true),
            }
        }
    };
    if let Some((on, reverse)) = along {
        draft.layout = ed
            .array_along(&draft, on, reverse)
            .map_err(|e| e.to_string())?;
    }
    let asked = args::opt_bool(a, "plain")?.unwrap_or(false);
    // (More than an array may have are made as plain copies, as ever.)
    let count = match &draft.layout {
        ArrayLayout::Linear {
            sizing: Sizing::Spacing { count, .. },
            across: None,
            ..
        }
        | ArrayLayout::Circular { count, .. } => count.value.floor(),
        _ => 0.0,
    };
    let many = count > f64::from(MOST_PLACES);
    if count * ids.len() as f64 > MOST_CURVES {
        return Err(format!(
            "that is more than {MOST_CURVES} curves: use a smaller count"
        ));
    }
    let why = if many {
        Some("of more than 2000")
    } else {
        why_plain(ed, ids)
    };
    let mut result = json!({});
    if asked || why.is_some() {
        let made = if many {
            let count = count as usize;
            match (&draft.layout, by) {
                (ArrayLayout::Circular { center, angle, .. }, _) => {
                    let about = DVec2::new(center[0].value, center[1].value);
                    s.editor.circular_array(ids, count, about, angle.value)
                }
                (_, Some(by)) => s.editor.linear_array(ids, count, by),
                _ => return Err(format!("the count can't be more than {MOST_PLACES}")),
            }
            .map_err(|e| e.to_string())?
        } else {
            let steps = s.editor.array_steps(&draft)?;
            if steps.total() < 2 {
                return Err(too_few(&draft));
            }
            let made = (s.editor).array_plain(ids, &[], &Default::default(), &steps);
            made.map_err(|e| e.to_string())?.0
        };
        result["created"] = json!(made.iter().map(|i| args::id(*i)).collect::<Vec<_>>());
        if let Some(why) = why.filter(|_| !asked) {
            result["note"] = json!(format!(
                "plain copies: an array {why} doesn't follow its source"
            ));
        }
        return Ok(result);
    }
    let steps = s.editor.array_steps(&draft)?;
    if steps.total() < 2 {
        return Err(too_few(&draft));
    }
    let id = s
        .editor
        .keeping_picks(|ed| ed.make_array(draft).map_err(|e| e.to_string()))?;
    if args::opt_bool(a, "dimension")?.unwrap_or(false) {
        s.editor.show_array_dimension(id, false, true);
        s.editor.show_array_dimension(id, true, true);
    }
    result["array"] = json!(id.to_string());
    result["created"] = json!(copies(&s.editor.doc, id));
    result["note"] = json!(
        "the copies follow the original and can't be changed one by one: use edit_array, or \
         `plain` for copies of their own"
    );
    Ok(result)
}

fn too_few(a: &Array) -> String {
    let one = match &a.layout {
        ArrayLayout::Path {
            sizing: PathSizing::Spacing { count, .. } | PathSizing::Even { count },
            ..
        } => count.value < 2.0,
        _ => true,
    };
    if one {
        "the count must be at least 2".into()
    } else {
        "there is no room on the path for a copy".into()
    }
}

/// The curves array `id` made: place by place, each in the source's order.
fn copies(doc: &Document, id: ArrayId) -> Vec<Value> {
    let Some(a) = doc.array(id) else {
        return Vec::new();
    };
    let places: BTreeSet<u32> = a.made.curves.keys().map(|(k, _)| *k).collect();
    (places.iter())
        .flat_map(|k| a.source.iter().filter_map(|c| a.made.curves.get(&(*k, *c))))
        .map(|c| args::id(*c))
        .collect()
}

/// An array as the tools say it.
pub(super) fn describe(ed: &Editor, id: ArrayId) -> Value {
    let Some(a) = ed.doc.array(id) else {
        return Value::Null;
    };
    // (By its expression, where it has one: as it is set.)
    let said = |v: &Amount| match &v.expr {
        Some(e) => json!({ "value": num(v.value), "expression": e }),
        None => num(v.value),
    };
    let row = |o: &mut Value, s: &Sizing| {
        let (one, two) = match s {
            Sizing::Spacing { count, spacing } => (("count", count), ("spacing", spacing)),
            Sizing::Length { count, length } => (("count", count), ("length", length)),
            Sizing::Fill { most, length } => (("at_most", most), ("length", length)),
        };
        for (k, v) in [one, two] {
            o[k] = said(v);
        }
    };
    let mut o = json!({
        "id": id.to_string(),
        "of": a.source.iter().map(|c| args::id(*c)).collect::<Vec<_>>(),
        "copies": copies(&ed.doc, id),
    });
    if !a.blocks.is_empty() {
        o["of_blocks"] = json!(a.blocks.iter().map(|i| i.to_string()).collect::<Vec<_>>());
        o["block_copies"] = json!(
            a.made
                .blocks
                .values()
                .map(|i| i.to_string())
                .collect::<Vec<_>>()
        );
    }
    match &a.layout {
        ArrayLayout::Linear {
            direction,
            sizing,
            clear,
            across,
        } => {
            o["kind"] = json!("linear");
            o["direction"] = said(direction);
            row(&mut o, sizing);
            if *clear {
                o["clear"] = json!(true);
            }
            if let Some(x) = across {
                let mut r = json!({ "angle": said(&x.angle) });
                row(&mut r, &x.sizing);
                if x.clear {
                    r["clear"] = json!(true);
                }
                o["rows"] = r;
            }
        }
        ArrayLayout::Circular {
            center,
            count,
            angle,
        } => {
            o["kind"] = json!("circular");
            o["about"] = pt(DVec2::new(center[0].value, center[1].value));
            (o["count"], o["angle"]) = (said(count), said(angle));
        }
        ArrayLayout::Path {
            path,
            sizing,
            align,
            ..
        } => {
            o["kind"] = json!("path");
            o["along"] = json!(path.iter().map(|c| args::id(*c)).collect::<Vec<_>>());
            match sizing {
                PathSizing::Spacing { count, spacing } => {
                    (o["count"], o["spacing"]) = (said(count), said(spacing));
                }
                PathSizing::Even { count } => o["count"] = said(count),
                PathSizing::Fill { most } => o["at_most"] = said(most),
            }
            o["align"] = json!(align);
        }
    }
    if let Ok(steps) = ed.array_steps(a) {
        o["places"] = json!(steps.total());
        if let drift_core::Step::Path(p) = &steps.step
            && let Some((next, _)) = p.at.first()
        {
            // (Which way it goes.)
            (o["from"], o["next"]) = (pt(p.from), pt(*next));
        }
        let out: Vec<Value> = (a.skip.iter().filter(|k| steps.has(**k)))
            .map(|k| place_said(*k, steps.rows > 1))
            .collect();
        if !out.is_empty() {
            o["left_out"] = json!(out);
        }
    }
    o
}

/// A place as it is counted here: the original is 1; in a grid, `[place, row]`.
fn place_said(k: u32, grid: bool) -> Value {
    let (along, row) = place_of(k);
    if grid {
        json!([along + 1, row + 1])
    } else {
        json!(along + 1)
    }
}

fn places(a: &Value, key: &str) -> Result<BTreeSet<u32>, String> {
    let bad = || format!("`{key}` is a list of places: 3, or in a grid [3, 2] (the original is 1)");
    let list = match a.get(key) {
        None | Some(Value::Null) => return Ok(BTreeSet::new()),
        Some(Value::Array(v)) => v,
        Some(_) => return Err(bad()),
    };
    let one = |v: &Value| {
        let n = v.as_u64().and_then(|n| u32::try_from(n).ok());
        n.filter(|n| (1..=MOST_PLACES).contains(n)).map(|n| n - 1)
    };
    list.iter()
        .map(|v| match v.as_array().map(Vec::as_slice) {
            None => one(v),
            Some([k, r]) => one(k).zip(one(r)).map(|(k, r)| place_at(k, r)),
            Some(_) => None,
        })
        .map(|k| k.filter(|k| *k != 0).ok_or_else(bad))
        .collect()
}

pub(super) fn array_id(doc: &Document, v: &Value) -> Result<ArrayId, String> {
    let n = v.as_str().and_then(|s| s.strip_prefix('A')?.parse().ok());
    let id = ArrayId(n.ok_or(format!("expected an array's id (\"A1\"), got {v}"))?);
    doc.array(id)
        .map(|_| id)
        .ok_or(format!("{id} is not an array"))
}

/// Set what of a row's two numbers is given; one that isn't among the two it is sized by
/// takes the place of the other than `count`.
fn resize(ed: &Editor, a: &Value, sizing: &mut Sizing) -> Result<(), String> {
    let count = amount(ed, a, "count", Kind::Number)?;
    let spacing = amount(ed, a, "spacing", Kind::Length)?;
    let length = amount(ed, a, "length", Kind::Length)?;
    let given = [&count, &spacing, &length]
        .iter()
        .filter(|v| v.is_some())
        .count();
    if given >= 2 {
        *sizing = self::sizing(ed, a)?;
        return Ok(());
    }
    match (sizing, count, spacing, length) {
        (Sizing::Spacing { count, .. } | Sizing::Length { count, .. }, Some(n), ..) => *count = n,
        (Sizing::Spacing { spacing, .. }, _, Some(v), _) => *spacing = v,
        (Sizing::Fill { most, .. }, _, Some(v), _) => *most = v,
        (Sizing::Length { length, .. } | Sizing::Fill { length, .. }, _, _, Some(v)) => {
            *length = v;
        }
        (s, n, v, l) => {
            // Sized another way, by what is given and what stays.
            *s = match (s.clone(), n, v, l) {
                (Sizing::Fill { length, .. }, Some(count), ..) => Sizing::Length { count, length },
                (Sizing::Length { count, .. }, _, Some(spacing), _) => {
                    Sizing::Spacing { count, spacing }
                }
                (Sizing::Spacing { count, .. }, _, _, Some(length)) => {
                    Sizing::Length { count, length }
                }
                (s, ..) => s,
            };
        }
    }
    Ok(())
}

/// `edit_array`: change an array, leave copies out or put them back, or detach it.
pub(super) fn edit(s: &mut Session, a: &Value) -> Res {
    let id = array_id(&s.editor.doc, a.get("id").unwrap_or(&Value::Null))?;
    let sources = (s.editor.doc.array(id)).map_or(Vec::new(), |a| a.source.clone());
    if let Some(c) = sources.iter().find(|c| s.editor.is_locked(**c)) {
        return Err(format!("{c}, which {id} is of, is on a locked layer"));
    }
    if args::opt_bool(a, "detach")?.unwrap_or(false) {
        let others = |k: &&String| !matches!(k.as_str(), "id" | "detach");
        if let Some(k) = a.as_object().and_then(|a| a.keys().find(others)) {
            return Err(format!("`detach` goes by itself, not with `{k}`"));
        }
        let made = copies(&s.editor.doc, id);
        let blocks: Vec<String> = (s.editor.doc.array(id).iter())
            .flat_map(|a| a.made.blocks.values().map(ToString::to_string))
            .collect();
        s.editor.keeping_picks(|ed| ed.detach_arrays(&[id]));
        let mut v = json!({ "detached": id.to_string(), "copies": made });
        if !blocks.is_empty() {
            v["block_copies"] = json!(blocks);
        }
        return Ok(v);
    }
    let ed = &s.editor;
    let mut to = ed.doc.array(id).cloned().ok_or("no such array")?;
    let given = |k: &str| a.get(k).is_some_and(|v| !v.is_null());
    let only = |keys: &[&str], kind: &str| refuse(a, keys, &format!("a {kind} array"));
    check_rows(a)?;
    match &mut to.layout {
        ArrayLayout::Linear {
            direction,
            sizing,
            clear,
            across,
        } => {
            only(&["about", "angle", "along", "align", "reverse"], "linear")?;
            if let Some(d) = amount(ed, a, "direction", Kind::Angle)? {
                *direction = d;
            }
            resize(ed, a, sizing)?;
            *clear = self::clear(a, *clear, sizing)?;
            match (a.get("rows"), &mut *across) {
                (Some(Value::Bool(false)), _) => *across = None,
                (Some(r @ Value::Object(_)), Some(x)) => {
                    if let Some(t) = amount(ed, r, "angle", Kind::Angle)? {
                        x.angle = t;
                    }
                    let of = |e| format!("`rows`: {e}");
                    resize(ed, r, &mut x.sizing).map_err(of)?;
                    x.clear = self::clear(r, x.clear, &x.sizing).map_err(of)?;
                }
                (Some(Value::Object(_)), None) => *across = rows(ed, a)?,
                (None | Some(Value::Null), _) => {}
                _ => return Err("`rows` is { count, spacing, angle? }, or false for none".into()),
            }
        }
        ArrayLayout::Circular {
            center,
            count,
            angle,
        } => {
            only(
                &[
                    "direction",
                    "spacing",
                    "length",
                    "clear",
                    "rows",
                    "along",
                    "align",
                    "reverse",
                ],
                "circular",
            )?;
            if let Some(p) = args::opt_vec2(a, "about")? {
                *center = [p.x.into(), p.y.into()];
            }
            if let Some(n) = amount(ed, a, "count", Kind::Number)? {
                *count = n;
            }
            if let Some(d) = amount(ed, a, "angle", Kind::Angle)? {
                *angle = d;
            }
        }
        ArrayLayout::Path {
            reverse,
            sizing,
            align,
            ..
        } => {
            only(
                &[
                    "about",
                    "angle",
                    "direction",
                    "length",
                    "clear",
                    "rows",
                    "dimension",
                ],
                "path",
            )?;
            let count = amount(ed, a, "count", Kind::Number)?;
            let spacing = amount(ed, a, "spacing", Kind::Length)?;
            let new = match (sizing.clone(), count, spacing) {
                (_, Some(count), Some(spacing)) => PathSizing::Spacing { count, spacing },
                (PathSizing::Spacing { spacing, .. }, Some(count), None) => {
                    PathSizing::Spacing { count, spacing }
                }
                (_, Some(count), None) => PathSizing::Even { count },
                (PathSizing::Fill { .. }, None, Some(most)) => PathSizing::Fill { most },
                (
                    PathSizing::Spacing { count, .. } | PathSizing::Even { count },
                    None,
                    Some(spacing),
                ) => PathSizing::Spacing { count, spacing },
                (as_is, None, None) => as_is,
            };
            *sizing = new;
            if let Some(v) = args::opt_bool(a, "align")? {
                *align = v;
            }
            // (The other way than it goes.)
            *reverse ^= args::opt_bool(a, "reverse")?.unwrap_or(false);
        }
    }
    if given("along") {
        let on = args::entity_at(&ed.doc, a, "along")?;
        let other = args::opt_bool(a, "reverse")?.unwrap_or(false);
        to.layout = ed.array_along(&to, on, other).map_err(|e| e.to_string())?;
    }
    let (out, back) = (places(a, "leave_out")?, places(a, "put_back")?);
    let steps = ed.array_steps(&to)?;
    if let Some(k) = out.iter().chain(&back).find(|k| !steps.has(**k)) {
        return Err(format!(
            "array {id} has no place {}",
            place_said(*k, steps.rows > 1)
        ));
    }
    let layout = to.layout;
    s.editor
        .keeping_picks(|ed| {
            ed.edit_array(id, "Array", |a| {
                a.layout = layout;
                a.skip.extend(out);
                a.skip.retain(|k| !back.contains(k));
            })
        })
        .map_err(|e| e.to_string())?;
    if let Some(on) = args::opt_bool(a, "dimension")? {
        s.editor.show_array_dimension(id, false, on);
        s.editor.show_array_dimension(id, true, on);
    }
    Ok(json!({ "array": describe(&s.editor, id) }))
}
