//! Notes: drafting text sized on paper, with leaders to what it is about. In the model
//! (shown in the views that show notes) or on a sheet of its own.

use drift_core::{
    Anchor, Annotation, AnnotationId, DVec2, Document, Leader, LeaderEnd, NoteFrame, NoteStyle,
    Sheet, SheetAnnotation, SheetAnnotationId, SheetId, TextAlign,
};
use drift_edit::sheet_annotations::{SheetPort, SheetTarget};
use serde_json::{Value, json};

use super::args;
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

fn describe_model(doc: &Document, id: AnnotationId) -> Option<Value> {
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

fn describe_sheet(doc: &Document, sh: &Sheet, id: SheetAnnotationId) -> Option<Value> {
    let Some(SheetAnnotation::Note {
        text,
        at,
        leaders,
        style: st,
        ..
    }) = sh.annotations.get(&id)
    else {
        return None;
    };
    let mut o = serde_json::Map::new();
    o.insert("id".into(), json!(id.to_string()));
    o.insert("text".into(), json!(text));
    o.insert("at".into(), args::pt(*at));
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
        Some("delete") => "delete note",
        _ => "notes",
    }
}

pub(super) fn notes(s: &mut Session, a: &Value) -> Res {
    let op = args::str_(a, "op")?;
    if !matches!(op, "list" | "add" | "update" | "delete") {
        return Err(format!("unknown op `{op}` (list, add, update or delete)"));
    }
    match a.get("sheet").filter(|v| !v.is_null()) {
        Some(which) => {
            let sheet = super::sheets::sheet(&s.editor.doc, which)?;
            on_sheet(s, a, op, sheet)
        }
        None => in_model(s, a, op),
    }
}

fn in_model(s: &mut Session, a: &Value, op: &str) -> Res {
    let ed = &mut s.editor;
    match op {
        "list" => {
            let doc = &ed.doc;
            let list: Vec<Value> = doc
                .annotations()
                .filter_map(|(id, _)| describe_model(doc, id))
                .collect();
            Ok(json!({ "notes": list }))
        }
        "add" => {
            let text = args::str_(a, "text")?;
            let at = args::vec2_at(a, "at")?;
            if a.get("view").is_some() || a.get("index").is_some() {
                return Err("`view` is for a note on a sheet: give `sheet` too".into());
            }
            let leaders = leaders(&ed.doc, a, at)?.unwrap_or_default();
            let mut st = NoteStyle::default();
            style(&mut st, a)?;
            let note = Annotation::Note {
                text: text.to_owned(),
                at,
                leaders,
                style: st,
            };
            // (With leaders its place is kept from the first one's tip: put it at `at`.)
            let note = drift_edit::labels::with_label_at(&ed.doc, &note, at)
                .ok_or("a leader's tip can't be found")?;
            ed.doc.begin();
            let id = match ed.doc.add_annotation(note) {
                Ok(id) => id,
                Err(e) => {
                    ed.doc.rollback();
                    return Err(e.to_string());
                }
            };
            ed.commit("Note");
            Ok(json!({ "note": describe_model(&ed.doc, id) }))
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
            let place = drift_edit::labels::label_world(&ed.doc, &was);
            let to = args::opt_vec2(a, "at")?.or(place).unwrap_or(at);
            let mut st = st;
            style(&mut st, a)?;
            let note = Annotation::Note {
                text: args::opt_str(a, "text")?.map_or(text, str::to_owned),
                at,
                leaders: leaders(&ed.doc, a, to)?.unwrap_or(had),
                style: st,
            };
            let note = drift_edit::labels::with_label_at(&ed.doc, &note, to)
                .ok_or("a leader's tip can't be found")?;
            ed.doc.begin();
            if let Err(e) = ed.doc.set_annotation(id, note) {
                ed.doc.rollback();
                return Err(e.to_string());
            }
            ed.commit("Change note");
            Ok(json!({ "note": describe_model(&ed.doc, id) }))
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
    let ed = &mut s.editor;
    let sh = ed.doc.sheet(sheet).cloned().ok_or("no such sheet")?;
    let listed = |doc: &Document, ids: &[SheetAnnotationId]| -> Vec<Value> {
        let Some(sh) = doc.sheet(sheet) else {
            return Vec::new();
        };
        (ids.iter())
            .filter_map(|id| describe_sheet(doc, sh, *id))
            .collect()
    };
    match op {
        "list" => {
            let ids: Vec<SheetAnnotationId> = sh.annotations.keys().copied().collect();
            Ok(json!({
                "sheet": sheet.to_string(),
                "notes": listed(&ed.doc, &ids),
                "paper": "`at` and a leader's `tip` are paper mm from the sheet's bottom left corner, y up",
            }))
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
            if let SheetAnnotation::Note {
                text,
                at,
                style: st,
                ..
            } = &mut note
            {
                if let Some(words) = args::opt_str(a, "text")? {
                    *text = words.to_owned();
                }
                if let Some(to) = args::opt_vec2(a, "at")? {
                    *at = to;
                }
                style(st, a)?;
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
