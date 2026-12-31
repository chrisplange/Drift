//! Notes: drafting text sized on paper, with leaders to what it is about. In the model
//! (shown in the views that show notes) or on a sheet of its own.

use drift_core::{
    Anchor, Annotation, AnnotationId, DVec2, Document, Leader, LeaderEnd, NoteFrame, NoteStyle,
    Sheet, SheetAnnotation, SheetAnnotationId, SheetId, TextAlign,
};
use drift_edit::sheet_annotations::{SheetPort, SheetTarget};
use eframe::egui::Painter;
use serde_json::{Value, json};

use super::args;
use super::laid::{self, Edge, New, Size};
use super::{Res, Session};

fn end_name(end: LeaderEnd) -> &'static str {
    match end {
        LeaderEnd::Arrow => "arrow",
        LeaderEnd::OpenArrow => "open_arrow",
        LeaderEnd::Dot => "dot",
        LeaderEnd::Tick => "tick",
        LeaderEnd::HeavyTick => "heavy_tick",
        LeaderEnd::OpenDot => "open_dot",
        LeaderEnd::Box => "box",
        LeaderEnd::Triangle => "triangle",
        LeaderEnd::Loop => "loop",
        LeaderEnd::None => "none",
    }
}

fn end(name: &str) -> Result<LeaderEnd, String> {
    (LeaderEnd::ALL.into_iter())
        .find(|e| end_name(*e) == name)
        .ok_or_else(|| {
            let all: Vec<&str> = LeaderEnd::ALL.into_iter().map(end_name).collect();
            format!("unknown leader end `{name}` ({})", all.join(", "))
        })
}

/// A model note's id (`"n12"`).
fn note_id(doc: &Document, v: &Value) -> Result<AnnotationId, String> {
    let id = v
        .as_str()
        .and_then(|s| s.trim().strip_prefix('n'))
        .and_then(|n| n.parse().ok())
        .map(AnnotationId)
        .ok_or(format!("expected a note id like \"n12\", got {v}"))?;
    match doc.annotation(id) {
        Some(Annotation::Note { .. }) => Ok(id),
        Some(other) => Err(format!(
            "{id} is a {}, not a note",
            other.type_name().to_lowercase()
        )),
        None => Err(format!("{id} does not exist")),
    }
}

/// A sheet note's id (`"a12"`) on `sh`.
fn sheet_note_id(sh: &Sheet, v: &Value) -> Result<SheetAnnotationId, String> {
    let id = v
        .as_str()
        .and_then(|s| s.trim().strip_prefix('a'))
        .and_then(|n| n.parse().ok())
        .map(SheetAnnotationId)
        .ok_or(format!("expected a sheet note's id like \"a12\", got {v}"))?;
    match sh.annotations.get(&id) {
        Some(SheetAnnotation::Note { .. }) => Ok(id),
        Some(other) => Err(format!(
            "{id} is a {}, not a note",
            other.type_name().to_lowercase()
        )),
        None => Err(format!("{id} isn't on that sheet")),
    }
}

/// Set a note's look from a call: only what it names.
fn style(st: &mut NoteStyle, a: &Value) -> Result<(), String> {
    let positive = |key: &str| -> Result<Option<f64>, String> {
        match args::opt_f64(a, key)? {
            Some(x) if x <= 0.0 => Err(format!("`{key}` must be more than 0")),
            x => Ok(x),
        }
    };
    if let Some(name) = args::opt_str(a, "align")? {
        st.align = match name {
            "left" => TextAlign::Left,
            "center" | "centre" => TextAlign::Center,
            "right" => TextAlign::Right,
            other => return Err(format!("unknown align `{other}` (left, center or right)")),
        };
    }
    if let Some(name) = args::opt_str(a, "frame")? {
        st.frame = (NoteFrame::ALL.into_iter())
            .find(|f| f.key() == name)
            .ok_or_else(|| {
                let all: Vec<&str> = NoteFrame::ALL.into_iter().map(NoteFrame::key).collect();
                format!("unknown frame `{name}` ({})", all.join(", "))
            })?;
    }
    if let Some(h) = positive("height")? {
        st.height = Some(h);
    }
    match a.get("wrap") {
        None => {}
        Some(Value::Null) => st.wrap = None,
        Some(_) => st.wrap = positive("wrap")?,
    }
    if let Some(on) = args::opt_bool(a, "bold")? {
        st.bold = on;
    }
    if let Some(on) = args::opt_bool(a, "italic")? {
        st.italic = on;
    }
    if let Some(on) = args::opt_bool(a, "underline")? {
        st.underline = on;
    }
    if let Some(on) = args::opt_bool(a, "mask")? {
        st.mask = on;
    }
    if let Some(angle) = args::opt_f64(a, "angle")? {
        st.angle = angle;
    }
    Ok(())
}

fn style_json(o: &mut serde_json::Map<String, Value>, st: &NoteStyle) {
    o.insert("align".into(), json!(st.align.name()));
    if st.frame != NoteFrame::None {
        o.insert("frame".into(), json!(st.frame.key()));
    }
    if let Some(h) = st.height {
        o.insert("height".into(), args::num(h));
    }
    if let Some(w) = st.wrap {
        o.insert("wrap".into(), args::num(w));
    }
    for (key, on) in [
        ("bold", st.bold),
        ("italic", st.italic),
        ("underline", st.underline),
        ("mask", st.mask),
    ] {
        if on {
            o.insert(key.into(), json!(true));
        }
    }
    if st.angle != 0.0 {
        o.insert("angle".into(), args::num(st.angle));
    }
}

fn anchor_json(to: &Anchor) -> Value {
    match to {
        Anchor::Free(p) => args::pt(*p),
        Anchor::Point(id) => json!(id.to_string()),
        Anchor::Curve { curve, .. } => json!(curve.to_string()),
    }
}

/// What a leader points at, and how it ends: `[x, y]`, or the id of a point or curve (the
/// spot on a curve nearest `near`), or `{to, end}`.
fn leader(doc: &Document, v: &Value, near: DVec2) -> Result<Leader, String> {
    let (to, ends) = match v {
        Value::Object(o) => (
            o.get("to").ok_or("a leader needs `to`")?,
            args::opt_str(v, "end")?,
        ),
        other => (other, None),
    };
    let anchor = match to {
        Value::String(_) => {
            let id = args::entity(doc, to).map_err(|e| format!("leader: {e}"))?;
            let is_point = doc.get(id).is_some_and(|e| e.kind.is_point());
            let (point, curve) = if is_point {
                (Some(id), None)
            } else {
                (None, Some(id))
            };
            drift_edit::labels::anchor_at(doc, point, curve, near)
        }
        _ => Anchor::Free(args::vec2(to).map_err(|e| format!("leader: {e}"))?),
    };
    let mut leader = Leader::to(anchor);
    if let Some(name) = ends {
        leader.end = end(name)?;
    }
    Ok(leader)
}

fn leaders(doc: &Document, a: &Value, near: DVec2) -> Result<Option<Vec<Leader>>, String> {
    match a.get("leaders") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Array(list)) => (list.iter())
            .map(|v| leader(doc, v, near))
            .collect::<Result<_, _>>()
            .map(Some),
        Some(_) => Err("`leaders` is a list: each [x, y], an id, or {to, end}".into()),
    }
}

/// Which edge of its text a call names (`edge`).
fn edge(a: &Value) -> Result<Option<Edge>, String> {
    args::opt_str(a, "edge")?.map(Edge::parse).transpose()
}

/// Where the middle of a note's text goes when a call changes it from `was` to `now`: where
/// `at` puts it (its middle, or `edge` if one is named), else so that the edge its lines are
/// aligned by (or `edge`) stays where it was, at the height its leader lands at.
fn place(
    a: &Value,
    middle: DVec2,
    (was, now): (Option<Size>, Option<Size>),
    align: TextAlign,
    attach: Option<drift_core::Attach>,
) -> Result<DVec2, String> {
    let named = edge(a)?;
    if let Some(at) = args::opt_vec2(a, "at")? {
        let to = named
            .zip(now)
            .map_or(DVec2::ZERO, |(e, n)| n.edge_from_middle(e));
        return Ok(at - to);
    }
    let hold = named.unwrap_or(Edge::of(align));
    Ok(match was.zip(now) {
        Some((was, now)) => {
            middle + was.hold_from_middle(hold, attach) - now.hold_from_middle(hold, attach)
        }
        None => middle,
    })
}

fn describe_model(doc: &Document, id: AnnotationId, painter: &Painter) -> Option<Value> {
    let Some(
        a @ Annotation::Note {
            text,
            leaders,
            style: st,
            ..
        },
    ) = doc.annotation(id)
    else {
        return None;
    };
    let mut o = serde_json::Map::new();
    o.insert("id".into(), json!(id.to_string()));
    o.insert("text".into(), json!(text));
    if let Some(at) = drift_edit::labels::label_world(doc, a) {
        o.insert("at".into(), args::pt(at));
        if let Some(size) = Size::of_model(painter, doc, id, a) {
            o.insert("bounds".into(), laid::box_json(size.bounds(at)));
        }
    }
    let tips: Vec<Value> = (leaders.iter())
        .map(|l| {
            let mut v = json!({ "to": anchor_json(&l.to), "end": end_name(l.end) });
            if let Some(p) = doc.anchor_pos(&l.to) {
                v["tip"] = args::pt(p);
            }
            v
        })
        .collect();
    o.insert("leaders".into(), json!(tips));
    style_json(&mut o, st);
    Some(Value::Object(o))
}

fn describe_sheet(
    doc: &Document,
    (sheet, sh): (SheetId, &Sheet),
    id: SheetAnnotationId,
    painter: &Painter,
) -> Option<Value> {
    let a = sh.annotations.get(&id)?;
    let SheetAnnotation::Note {
        text,
        at,
        leaders,
        style: st,
        ..
    } = a
    else {
        return None;
    };
    let mut o = serde_json::Map::new();
    o.insert("id".into(), json!(id.to_string()));
    o.insert("text".into(), json!(text));
    o.insert("at".into(), args::pt(*at));
    if let Some(size) = Size::of_sheet(painter, doc, (sheet, sh), a) {
        o.insert("bounds".into(), laid::box_json(size.bounds(*at)));
    }
    let tips: Vec<Value> = (leaders.iter())
        .map(|l| {
            let mut v = json!({ "to": anchor_json(&l.leader.to), "end": end_name(l.leader.end) });
            match l.port.and_then(|p| sh.port(p)) {
                Some((index, _)) => v["through_view"] = json!(index),
                None => v["on"] = json!("paper"),
            }
            if let Some(p) = doc.sheet_leader_tip(sh, l) {
                v["tip"] = args::pt(p);
            }
            v
        })
        .collect();
    o.insert("leaders".into(), json!(tips));
    style_json(&mut o, st);
    Some(Value::Object(o))
}

/// What a `notes` call is, for its undo step.
pub(super) fn label(a: &Value) -> &'static str {
    match a.get("op").and_then(Value::as_str) {
        Some("add") => "note",
        Some("update") => "change note",
        Some("align") => "line up notes",
        Some("delete") => "delete note",
        _ => "notes",
    }
}

pub(super) fn notes(s: &mut Session, a: &Value) -> Res {
    let op = args::str_(a, "op")?;
    if !matches!(op, "list" | "add" | "update" | "align" | "delete") {
        return Err(format!(
            "unknown op `{op}` (list, add, update, align or delete)"
        ));
    }
    match a.get("sheet").filter(|v| !v.is_null()) {
        Some(which) => {
            let sheet = super::sheets::sheet(&s.editor.doc, which)?;
            on_sheet(s, a, op, sheet)
        }
        None => in_model(s, a, op),
    }
}

/// How many notes each sheet has of its own, for the sheets that have any.
pub(super) fn on_sheets(doc: &Document) -> Vec<Value> {
    doc.sheets()
        .map(|(id, sh)| (id, sh, count(sh)))
        .filter(|(.., n)| *n > 0)
        .map(|(id, sh, n)| json!({ "sheet": id.to_string(), "name": sh.name, "notes": n }))
        .collect()
}

/// How many notes `sh` has of its own.
pub(super) fn count(sh: &Sheet) -> usize {
    let note = |a: &&SheetAnnotation| matches!(a, SheetAnnotation::Note { .. });
    sh.annotations.values().filter(note).count()
}

/// The model's notes that view `id` shows: with their text or what they point at in its crop.
fn seen_in(
    doc: &Document,
    id: drift_core::ViewId,
    painter: &Painter,
) -> Result<Vec<AnnotationId>, String> {
    let v = doc.view(id).ok_or("no such view")?;
    let crop = v.crop();
    let part = v.scale / doc.draft_style().scale;
    let seen = |n: AnnotationId, a: &Annotation| -> bool {
        let Annotation::Note { leaders, .. } = a else {
            return false;
        };
        let r = drift_core::AnnotationRef::Annotation(n);
        if !doc.shown(r).sheets || !doc.mark_in_view(r, id, v.scale) {
            return false;
        }
        // (Its text is as big on paper in every view.)
        let text = drift_edit::labels::label_world(doc, a).and_then(|at| {
            let b = Size::of_model(painter, doc, n, a)?.bounds(at);
            Some(drift_core::Bounds {
                min: at + (b.min - at) * part,
                max: at + (b.max - at) * part,
            })
        });
        let inside = |p: DVec2| p.cmpge(crop.min).all() && p.cmple(crop.max).all();
        text.is_some_and(|b| b.min.cmple(crop.max).all() && crop.min.cmple(b.max).all())
            || (leaders.iter()).any(|l| doc.anchor_pos(&l.to).is_some_and(inside))
    };
    Ok(doc
        .annotations()
        .filter(|(n, a)| seen(*n, a))
        .map(|(n, _)| n)
        .collect())
}

/// How `align` moves notes whose texts take up `boxes`: their edges in one line at `x` (else
/// the first one's), and, with `spacing`, one under the other from the topmost down.
fn column(a: &Value, boxes: &[drift_core::Bounds], paper_mm: f64) -> Result<Vec<DVec2>, String> {
    let edge = edge(a)?.unwrap_or(Edge::Left);
    let side = |b: &drift_core::Bounds| match edge {
        Edge::Left => b.min.x,
        Edge::Center => b.center().x,
        Edge::Right => b.max.x,
    };
    let first = boxes.first().ok_or("`ids` is empty")?;
    let x = args::opt_f64(a, "x")?.unwrap_or(side(first));
    let mut by: Vec<DVec2> = boxes.iter().map(|b| DVec2::new(x - side(b), 0.0)).collect();
    let mut down: Vec<usize> = (0..boxes.len()).collect();
    down.sort_by(|&i, &j| boxes[j].center().y.total_cmp(&boxes[i].center().y));
    let gap = match a.get("spacing") {
        None | Some(Value::Null) => return Ok(by),
        Some(Value::String(how)) if how == "even" => {
            let (top, foot) = (boxes[down[0]].max.y, boxes[down[down.len() - 1]].min.y);
            let texts: f64 = boxes.iter().map(|b| b.size().y).sum();
            let gap = (top - foot - texts) / (boxes.len().max(2) - 1) as f64;
            if gap < 0.0 {
                return Err(
                    "the notes don't fit between the topmost and the lowest of them: give \
                     `spacing` in paper mm instead of \"even\""
                        .into(),
                );
            }
            gap
        }
        Some(Value::Number(n)) => {
            let mm = n.as_f64().unwrap_or(-1.0);
            if mm < 0.0 {
                return Err("`spacing` can't be less than 0".into());
            }
            mm * paper_mm
        }
        Some(_) => return Err("`spacing` is paper mm between the texts, or \"even\"".into()),
    };
    let mut top = boxes[down[0]].max.y;
    for k in down {
        by[k].y = top - boxes[k].max.y;
        top -= boxes[k].size().y + gap;
    }
    Ok(by)
}

/// The notes `ids` names, each once.
fn each_once<T: PartialEq>(
    a: &Value,
    one: impl Fn(&Value) -> Result<T, String>,
) -> Result<Vec<T>, String> {
    let mut ids = Vec::new();
    for v in args::array(a, "ids")? {
        let id = one(v)?;
        if ids.contains(&id) {
            return Err(format!("`ids` has {v} twice"));
        }
        ids.push(id);
    }
    if ids.is_empty() {
        return Err("`ids` is empty".into());
    }
    Ok(ids)
}

fn in_model(s: &mut Session, a: &Value, op: &str) -> Res {
    if op != "list" && (a.get("view").is_some() || a.get("index").is_some()) {
        return Err("`view` is for a note on a sheet: give `sheet` too".into());
    }
    let painter = s.painter();
    crate::output::fonts_known(&s.editor);
    let painter = &painter;
    let ed = &mut s.editor;
    match op {
        "list" => {
            let doc = &ed.doc;
            let view = match a.get("view").filter(|v| !v.is_null()) {
                Some(v) => Some(super::sheets::view(doc, v)?),
                None => None,
            };
            let ids = match view {
                Some(v) => seen_in(doc, v, painter)?,
                None => doc.annotations().map(|(id, _)| id).collect(),
            };
            let list: Vec<Value> = (ids.into_iter())
                .filter_map(|id| describe_model(doc, id, painter))
                .collect();
            let mut out = json!({ "notes": list, "on_sheets": on_sheets(doc) });
            if view.and_then(|v| doc.view(v)).is_some_and(|v| !v.notes) {
                out["note"] = json!(
                    "this view has its notes switched off, so none of these show in it (views \
                     update, `shows`: {\"notes\": true})"
                );
            }
            Ok(out)
        }
        "align" => {
            let ids = each_once(a, |v| note_id(&ed.doc, v))?;
            let doc = &ed.doc;
            let laid: Vec<(DVec2, drift_core::Bounds)> = (ids.iter())
                .map(|id| {
                    let note = doc.annotation(*id)?;
                    let at = drift_edit::labels::label_world(doc, note)?;
                    Some((at, Size::of_model(painter, doc, *id, note)?.bounds(at)))
                })
                .collect::<Option<_>>()
                .ok_or("one of the notes can't be laid out")?;
            let boxes: Vec<_> = laid.iter().map(|(_, b)| *b).collect();
            let by = column(a, &boxes, doc.draft_style().scale)?;
            ed.doc.begin();
            for ((id, (at, _)), by) in ids.iter().zip(&laid).zip(by) {
                let moved = (ed.doc.annotation(*id))
                    .and_then(|n| drift_edit::labels::with_label_at(&ed.doc, n, *at + by))
                    .ok_or("a leader's tip can't be found")?;
                ed.doc
                    .set_annotation(*id, moved)
                    .map_err(|e| e.to_string())?;
            }
            ed.commit("Line up notes");
            let doc = &ed.doc;
            let list: Vec<Value> = (ids.iter())
                .filter_map(|id| describe_model(doc, *id, painter))
                .collect();
            let mut out = json!({ "notes": list });
            let new: Vec<New> = ids.into_iter().map(New::Note).collect();
            laid::say_cut_off(s, &mut out, &new);
            Ok(out)
        }
        "add" => {
            let text = args::str_(a, "text")?;
            let at = args::vec2_at(a, "at")?;
            let leaders = leaders(&ed.doc, a, at)?.unwrap_or_default();
            let mut st = NoteStyle::default();
            style(&mut st, a)?;
            let note = Annotation::Note {
                text: text.to_owned(),
                at,
                leaders,
                style: st,
            };
            ed.doc.begin();
            let id = match ed.doc.add_annotation(note.clone()) {
                Ok(id) => id,
                Err(e) => {
                    ed.doc.rollback();
                    return Err(e.to_string());
                }
            };
            let size = Size::of_model(painter, &ed.doc, id, &note);
            let to = place(a, at, (None, size), TextAlign::Left, None)?;
            // (With leaders its place is kept from the first one's tip: put it there.)
            let note = drift_edit::labels::with_label_at(&ed.doc, &note, to)
                .ok_or("a leader's tip can't be found")?;
            ed.doc.set_annotation(id, note).map_err(|e| e.to_string())?;
            ed.commit("Note");
            let mut out = json!({ "note": describe_model(&ed.doc, id, painter) });
            laid::say_cut_off(s, &mut out, &[New::Note(id)]);
            Ok(out)
        }
        "update" => {
            let id = note_id(&ed.doc, a.get("id").ok_or("update needs `id`")?)?;
            let Some(Annotation::Note {
                text,
                at,
                leaders: had,
                style: st,
            }) = ed.doc.annotation(id).cloned()
            else {
                return Err(format!("{id} isn't a note"));
            };
            let was = Annotation::Note {
                text: text.clone(),
                at,
                leaders: had.clone(),
                style: st.clone(),
            };
            let middle = drift_edit::labels::label_world(&ed.doc, &was).unwrap_or(at);
            let near = args::opt_vec2(a, "at")?.unwrap_or(middle);
            let mut st = st;
            style(&mut st, a)?;
            let (align, attach) = (st.align, had.first().map(|l| l.attach));
            let note = Annotation::Note {
                text: args::opt_str(a, "text")?.map_or(text, str::to_owned),
                at,
                leaders: leaders(&ed.doc, a, near)?.unwrap_or(had),
                style: st,
            };
            let sizes = [&was, &note].map(|n| Size::of_model(painter, &ed.doc, id, n));
            let to = place(a, middle, (sizes[0], sizes[1]), align, attach)?;
            let note = drift_edit::labels::with_label_at(&ed.doc, &note, to)
                .ok_or("a leader's tip can't be found")?;
            ed.doc.begin();
            if let Err(e) = ed.doc.set_annotation(id, note) {
                ed.doc.rollback();
                return Err(e.to_string());
            }
            ed.commit("Change note");
            let mut out = json!({ "note": describe_model(&ed.doc, id, painter) });
            laid::say_cut_off(s, &mut out, &[New::Note(id)]);
            Ok(out)
        }
        _ => {
            let ids: Vec<AnnotationId> = args::array(a, "ids")?
                .iter()
                .map(|v| note_id(&ed.doc, v))
                .collect::<Result<_, _>>()?;
            if ids.is_empty() {
                return Err("`ids` is empty".into());
            }
            ed.doc.begin();
            for id in &ids {
                ed.doc.remove_annotation(*id);
            }
            ed.commit("Delete note");
            Ok(json!({ "deleted": ids.len() }))
        }
    }
}

fn on_sheet(s: &mut Session, a: &Value, op: &str, sheet: SheetId) -> Res {
    let painter = s.painter();
    crate::output::fonts_known(&s.editor);
    let painter = &painter;
    let ed = &mut s.editor;
    let sh = ed.doc.sheet(sheet).cloned().ok_or("no such sheet")?;
    let listed = |doc: &Document, ids: &[SheetAnnotationId]| -> Vec<Value> {
        let Some(sh) = doc.sheet(sheet) else {
            return Vec::new();
        };
        (ids.iter())
            .filter_map(|id| describe_sheet(doc, (sheet, sh), *id, painter))
            .collect()
    };
    match op {
        "list" => {
            // With a view, those that point through it.
            let through = |a: &SheetAnnotation, index: usize| match a {
                SheetAnnotation::Note { leaders, .. } => (leaders.iter()).any(|l| {
                    l.port
                        .and_then(|p| sh.port(p))
                        .is_some_and(|(k, _)| k == index)
                }),
                _ => false,
            };
            let given = |key: &str| a.get(key).is_some_and(|v| !v.is_null());
            let index = match given("view") || given("index") {
                true => Some(super::sheets::port_of(&ed.doc, &sh, a, "view", "index")?),
                false => None,
            };
            let ids: Vec<SheetAnnotationId> = (sh.annotations.iter())
                .filter(|(_, n)| index.is_none_or(|k| through(n, k)))
                .map(|(id, _)| *id)
                .collect();
            Ok(json!({
                "sheet": sheet.to_string(),
                "notes": listed(&ed.doc, &ids),
                "paper": "`at`, `bounds` and a leader's `tip` are paper mm from the sheet's bottom left corner, y up",
            }))
        }
        "align" => {
            let ids = each_once(a, |v| sheet_note_id(&sh, v))?;
            let laid: Vec<drift_core::Bounds> = (ids.iter())
                .map(|id| {
                    let note = sh.annotations.get(id)?;
                    let SheetAnnotation::Note { at, .. } = note else {
                        return None;
                    };
                    Some(Size::of_sheet(painter, &ed.doc, (sheet, &sh), note)?.bounds(*at))
                })
                .collect::<Option<_>>()
                .ok_or("one of the notes can't be laid out")?;
            let by = column(a, &laid, 1.0)?;
            for (id, by) in ids.iter().zip(by) {
                if by == DVec2::ZERO {
                    continue;
                }
                let item = drift_core::SheetItem::Annotation(*id);
                if sh.group_of(item).is_some() || ed.doc.stays_on_sheet(&sh, item) {
                    return Err(format!(
                        "{id} is locked or grouped on its sheet and would have to move: leave it \
                         out, give it first in `ids` to line the others up with it, or unlock it \
                         in Drift"
                    ));
                }
                let Some(mut note) = sh.annotations.get(id).cloned() else {
                    continue;
                };
                if let SheetAnnotation::Note { at, .. } = &mut note {
                    *at += by;
                }
                ed.set_sheet_annotation(sheet, *id, note, "Line up notes")
                    .map_err(|e| e.to_string())?;
            }
            Ok(json!({ "sheet": sheet.to_string(), "notes": listed(&ed.doc, &ids) }))
        }
        "add" => {
            let text = args::str_(a, "text")?;
            let at = args::vec2_at(a, "at")?;
            // Leaders through a view point at the model there; without one, at the paper.
            let through = a.get("view").is_some_and(|v| !v.is_null())
                || a.get("index").is_some_and(|v| !v.is_null());
            let port = match through {
                true => {
                    let index = super::sheets::port_of(&ed.doc, &sh, a, "view", "index")?;
                    Some((index, SheetPort::of(&sh, index).ok_or("no such view")?))
                }
                false => None,
            };
            // (A curve's spot is the one nearest the text, seen through the view.)
            let near = match port {
                Some((index, _)) => {
                    (ed.doc.placed_views(&sh).get(index)).map_or(at, |v| v.to_world(at))
                }
                None => at,
            };
            let wanted = leaders(&ed.doc, a, near)?.unwrap_or_default();
            if port.is_none()
                && let Some(l) = wanted.iter().find(|l| l.to.entity().is_some())
            {
                return Err(format!(
                    "a leader to {} points into the model: say which view of the sheet it is \
                     seen through with `view` (or `index`)",
                    anchor_json(&l.to)
                ));
            }
            let targets: Vec<SheetTarget> = (wanted.iter())
                .map(|l| SheetTarget {
                    sheet,
                    viewport: port.map(|(_, p)| p),
                    to: l.to,
                    host: None,
                })
                .collect();
            let id = ed
                .add_sheet_note(sheet, &targets, at)
                .map_err(|e| e.to_string())?;
            // (Drift would open it for typing: its words are given here.)
            ed.out.pending_sheet_note_edit = None;
            let Some(mut note) = ed.doc.sheet_annotation(sheet, id).cloned() else {
                return Err("the note wasn't made".into());
            };
            if let SheetAnnotation::Note {
                text: words,
                leaders: made,
                style: st,
                ..
            } = &mut note
            {
                *words = text.to_owned();
                for (l, want) in made.iter_mut().zip(&wanted) {
                    l.leader.end = want.end;
                }
                style(st, a)?;
            }
            let size = Size::of_sheet(painter, &ed.doc, (sheet, &sh), &note);
            if let SheetAnnotation::Note { at: middle, .. } = &mut note {
                *middle = place(a, at, (None, size), TextAlign::Left, None)?;
            }
            ed.set_sheet_annotation(sheet, id, note, "Sheet note")
                .map_err(|e| e.to_string())?;
            Ok(json!({ "sheet": sheet.to_string(), "notes": listed(&ed.doc, &[id]) }))
        }
        "update" => {
            let id = sheet_note_id(&sh, a.get("id").ok_or("update needs `id`")?)?;
            let Some(mut note) = sh.annotations.get(&id).cloned() else {
                return Err(format!("{id} isn't on that sheet"));
            };
            if a.get("leaders").is_some_and(|v| !v.is_null()) {
                return Err(
                    "a sheet note's leaders are set when it is added: delete it and add it \
                     again to point it elsewhere"
                        .into(),
                );
            }
            let was = Size::of_sheet(painter, &ed.doc, (sheet, &sh), &note);
            if let SheetAnnotation::Note {
                text, style: st, ..
            } = &mut note
            {
                if let Some(words) = args::opt_str(a, "text")? {
                    *text = words.to_owned();
                }
                style(st, a)?;
            }
            let now = Size::of_sheet(painter, &ed.doc, (sheet, &sh), &note);
            if let SheetAnnotation::Note {
                at,
                style: st,
                leaders,
                ..
            } = &mut note
            {
                let attach = leaders.first().map(|l| l.leader.attach);
                *at = place(a, *at, (was, now), st.align, attach)?;
            }
            ed.set_sheet_annotation(sheet, id, note, "Sheet note")
                .map_err(|e| e.to_string())?;
            Ok(json!({ "sheet": sheet.to_string(), "notes": listed(&ed.doc, &[id]) }))
        }
        _ => {
            let ids: Vec<SheetAnnotationId> = args::array(a, "ids")?
                .iter()
                .map(|v| sheet_note_id(&sh, v))
                .collect::<Result<_, _>>()?;
            if ids.is_empty() {
                return Err("`ids` is empty".into());
            }
            for id in &ids {
                ed.delete_sheet_annotation(sheet, *id);
            }
            Ok(json!({ "deleted": ids.len() }))
        }
    }
}
