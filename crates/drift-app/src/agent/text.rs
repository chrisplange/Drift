//! Sketch text: adding it, changing it, listing it, and moving it as geometry is moved.

use drift_core::{Bounds, DVec2, Document, LayerId, SketchText, TextAlign, TextFont, TextId};
use serde_json::{Value, json};

use super::args;
use super::{Res, Session};

/// A text id (`"t4"`) that exists.
pub(super) fn id(doc: &Document, v: &Value) -> Result<TextId, String> {
    let n = v
        .as_str()
        .and_then(|s| s.trim().strip_prefix('t'))
        .and_then(|n| n.parse().ok())
        .ok_or(format!("expected a text id like \"t4\", got {v}"))?;
    let id = TextId(n);
    doc.text(id)
        .map(|_| id)
        .ok_or(format!("{id} does not exist"))
}

/// Whether `v` is written as a text's id.
pub(super) fn is_id(v: &Value) -> bool {
    v.as_str().is_some_and(|s| {
        s.trim()
            .strip_prefix('t')
            .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
    })
}

fn ids_at(doc: &Document, a: &Value, key: &str) -> Result<Vec<TextId>, String> {
    let mut out = Vec::new();
    for v in args::array(a, key)? {
        let t = id(doc, v).map_err(|e| format!("`{key}`: {e}"))?;
        if !out.contains(&t) {
            out.push(t);
        }
    }
    Ok(out)
}

/// Refused when a text is on a locked layer.
pub(super) fn unlocked(doc: &Document, ids: &[TextId]) -> Result<(), String> {
    for id in ids {
        let layer = doc.text(*id).map(|t| t.layer);
        if layer.is_some_and(|l| doc.layer(l).is_some_and(|l| l.locked)) {
            return Err(format!("{id} is on a locked layer"));
        }
    }
    Ok(())
}

fn align(name: &str) -> Result<TextAlign, String> {
    match name.to_ascii_lowercase().as_str() {
        "left" => Ok(TextAlign::Left),
        "center" | "centre" => Ok(TextAlign::Center),
        "right" => Ok(TextAlign::Right),
        other => Err(format!("unknown align `{other}` (left, center or right)")),
    }
}

/// A font as a tool names it: `sans`, `mono`, or a family's name.
fn font_name(font: &TextFont) -> String {
    match font {
        TextFont::Sans => "sans".into(),
        TextFont::Mono => "mono".into(),
        TextFont::System(family) => family.clone(),
    }
}

/// The font called `name`: a built-in one, or a family that is in the drawing, comes with
/// Drift or is installed on this computer, under the name it has there. One that is none of
/// those is refused, with the families whose names are near it: text set in a font that
/// isn't there would be shown in another without saying so.
fn font(s: &Session, name: &str) -> Result<TextFont, String> {
    let wanted = name.trim();
    match wanted.to_ascii_lowercase().as_str() {
        "" => return Err("`font` is empty: `sans`, `mono`, or a family's name".into()),
        "sans" => return Ok(TextFont::Sans),
        "mono" | "monospace" => return Ok(TextFont::Mono),
        _ => {}
    }
    let own = s.editor.doc.fonts().embedded.keys().cloned();
    let bundled = drift_platform::fonts::bundled_families()
        .into_iter()
        .map(str::to_owned);
    let known: Vec<String> = own
        .chain(bundled)
        .chain(drift_platform::fonts::families())
        .collect();
    if let Some(family) = known.iter().find(|f| f.eq_ignore_ascii_case(wanted)) {
        return Ok(TextFont::System(family.clone()));
    }
    let lower = wanted.to_lowercase();
    let first = lower.split_whitespace().next().unwrap_or(&lower);
    let mut near: Vec<&String> = known
        .iter()
        .filter(|f| f.to_lowercase().contains(first))
        .collect();
    near.dedup();
    near.truncate(8);
    let near = if near.is_empty() {
        String::new()
    } else {
        let names: Vec<String> = near.iter().map(|f| format!("\"{f}\"")).collect();
        format!(" Near it: {}.", names.join(", "))
    };
    Err(format!(
        "the font \"{wanted}\" isn't in this drawing or installed on this computer, so the text \
         would be shown in another. `sans` and `mono` are built in; other fonts go by their \
         family's name.{near}"
    ))
}

/// What a call asks a text to be: only what it names.
#[derive(Default)]
struct Look {
    text: Option<String>,
    at: Option<DVec2>,
    height: Option<f64>,
    angle: Option<f64>,
    align: Option<TextAlign>,
    font: Option<TextFont>,
    bold: Option<bool>,
    italic: Option<bool>,
    spacing: Option<f64>,
    /// `Some(None)`: no wrapping.
    wrap: Option<Option<f64>>,
    layer: Option<LayerId>,
}

impl Look {
    fn read(s: &Session, a: &Value) -> Result<Self, String> {
        let positive = |key: &str| -> Result<Option<f64>, String> {
            match args::opt_f64(a, key)? {
                Some(x) if x <= 0.0 => Err(format!("`{key}` must be more than 0")),
                x => Ok(x),
            }
        };
        Ok(Self {
            text: args::opt_str(a, "text")?.map(str::to_owned),
            at: args::opt_vec2(a, "at")?,
            height: positive("height")?,
            angle: args::opt_f64(a, "angle")?,
            align: args::opt_str(a, "align")?.map(align).transpose()?,
            font: match args::opt_str(a, "font")? {
                Some(name) => Some(font(s, name)?),
                None => None,
            },
            bold: args::opt_bool(a, "bold")?,
            italic: args::opt_bool(a, "italic")?,
            spacing: positive("line_spacing")?,
            wrap: match a.get("wrap") {
                None => None,
                Some(Value::Null) => Some(None),
                Some(_) => Some(positive("wrap")?),
            },
            layer: args::opt_layer(&s.editor.doc, a, "layer")?,
        })
    }

    fn is_empty(&self) -> bool {
        self.text.is_none()
            && self.at.is_none()
            && self.height.is_none()
            && self.angle.is_none()
            && self.align.is_none()
            && self.font.is_none()
            && self.bold.is_none()
            && self.italic.is_none()
            && self.spacing.is_none()
            && self.wrap.is_none()
            && self.layer.is_none()
    }

    fn apply(&self, t: &mut SketchText) {
        if let Some(text) = &self.text {
            t.text.clone_from(text);
        }
        if let Some(at) = self.at {
            t.at = at;
        }
        if let Some(h) = self.height {
            t.height = h;
        }
        if let Some(angle) = self.angle {
            t.angle = angle;
        }
        if let Some(align) = self.align {
            t.align = align;
        }
        if let Some(font) = &self.font {
            t.font = font.clone();
        }
        if let Some(bold) = self.bold {
            t.bold = bold;
        }
        if let Some(italic) = self.italic {
            t.italic = italic;
        }
        if let Some(spacing) = self.spacing {
            t.spacing = spacing;
        }
        if let Some(wrap) = self.wrap {
            t.wrap = wrap;
        }
        if let Some(layer) = self.layer {
            t.layer = layer;
        }
    }

    /// Keep the font in the drawing where its licence and size allow, as choosing it in
    /// Drift does, so the drawing reads the same on another computer. Why it couldn't be,
    /// when it couldn't.
    fn keep_font(&self, s: &mut Session) -> Option<String> {
        let Some(TextFont::System(family)) = &self.font else {
            return None;
        };
        s.editor.embed_font(family).err()
    }
}

/// A text as the tools list it, with the box its letters take up.
fn describe(s: &Session, id: TextId) -> Option<Value> {
    let ed = &s.editor;
    let t = ed.doc.text(id)?;
    let layer = ed.doc.layer(t.layer);
    let mut v = json!({
        "id": id.to_string(),
        "text": t.text,
        "at": args::pt(t.at),
        "height": args::num(t.height),
        "angle": args::num(t.angle),
        "align": t.align.name(),
        "font": font_name(&t.font),
        "bold": t.bold,
        "italic": t.italic,
        "line_spacing": args::num(t.spacing),
        "layer": format!("{} ({})", t.layer, layer.map_or("", |l| l.name.as_str())),
    });
    if let Some(wrap) = t.wrap {
        v["wrap"] = args::num(wrap);
    }
    if let Some(b) = ed.text_outline(id).map(|o| o.bounds)
        && !b.is_empty()
    {
        v["bounds"] = bounds_json(b);
        v["size"] = args::pt(b.max - b.min);
    }
    // (Asked for after the outline, which looks the font up.)
    if let TextFont::System(family) = &t.font
        && drift_draft::outline::font_known(family) == Some(false)
    {
        v["font_missing"] = json!(true);
        v["shown_in"] = json!("sans");
    }
    Some(v)
}

fn bounds_json(b: Bounds) -> Value {
    json!([
        args::num(b.min.x),
        args::num(b.min.y),
        args::num(b.max.x),
        args::num(b.max.y)
    ])
}

fn listed(s: &Session, ids: &[TextId]) -> Vec<Value> {
    ids.iter().filter_map(|id| describe(s, *id)).collect()
}

pub(super) fn add_text(s: &mut Session, a: &Value) -> Res {
    let look = Look::read(s, a)?;
    let (Some(text), Some(at)) = (&look.text, look.at) else {
        return Err("`text` and `at` are required".into());
    };
    // Readable when printed: the drafting text height on paper, at the drawing's scale.
    let height = look
        .height
        .unwrap_or_else(|| s.editor.doc.draft_style().text_world_height());
    let mut t = SketchText::new(text.clone(), at, height);
    look.apply(&mut t);
    let layer = look.layer;
    let note = look.keep_font(s);
    let ed = &mut s.editor;
    let id = ed.add_text(t);
    if let Some(l) = layer {
        ed.update_text(id, |t| t.layer = l);
    }
    let mut out = describe(s, id).unwrap_or_else(|| json!({ "id": id.to_string() }));
    if let Some(note) = note {
        out["note"] = json!(note);
    }
    Ok(out)
}

/// Change texts: only what is named changes, on every one of them.
pub(super) fn edit_text(s: &mut Session, a: &Value) -> Res {
    let ids = ids_at(&s.editor.doc, a, "ids")?;
    if ids.is_empty() {
        return Err("`ids` is empty".into());
    }
    unlocked(&s.editor.doc, &ids)?;
    let look = Look::read(s, a)?;
    if look.is_empty() {
        return Err(
            "nothing to change: give `text`, `at`, `height`, `angle`, `align`, `font`, `bold`, \
             `italic`, `line_spacing`, `wrap` or `layer`"
                .into(),
        );
    }
    if look.at.is_some() && ids.len() > 1 {
        return Err(
            "`at` puts one text in a place: move several with transform (op move, by)".into(),
        );
    }
    let note = look.keep_font(s);
    let ed = &mut s.editor;
    if ed.set_texts(&ids, |t| look.apply(t)) {
        ed.commit("Edit text");
    }
    let mut out = json!({ "texts": listed(s, &ids) });
    if let Some(note) = note {
        out["note"] = json!(note);
    }
    Ok(out)
}

pub(super) fn list_texts(s: &mut Session, a: &Value) -> Res {
    let doc = &s.editor.doc;
    let layer = args::opt_layer(doc, a, "layer")?;
    let within = match a.get("within") {
        Some(Value::Array(v)) if v.len() == 4 => {
            let n: Vec<f64> = v.iter().filter_map(Value::as_f64).collect();
            if n.len() != 4 {
                return Err("`within` is [min_x, min_y, max_x, max_y]".into());
            }
            Some(Bounds {
                min: DVec2::new(n[0].min(n[2]), n[1].min(n[3])),
                max: DVec2::new(n[0].max(n[2]), n[1].max(n[3])),
            })
        }
        None | Some(Value::Null) => None,
        _ => return Err("`within` is [min_x, min_y, max_x, max_y]".into()),
    };
    let only = match a.get("ids") {
        Some(Value::Array(_)) => Some(ids_at(doc, a, "ids")?),
        _ => None,
    };
    let ids: Vec<TextId> = doc
        .texts()
        .filter(|(id, t)| {
            layer.is_none_or(|l| t.layer == l) && only.as_ref().is_none_or(|o| o.contains(id))
        })
        .map(|(id, _)| id)
        .collect();
    let texts: Vec<Value> = ids
        .into_iter()
        .filter(|id| {
            let Some(w) = within else { return true };
            // Its letters' box where it has one (blank text: its anchor).
            let b = s.editor.text_outline(*id).map(|o| o.bounds);
            match b.filter(|b| !b.is_empty()) {
                Some(b) => {
                    b.max.x >= w.min.x
                        && b.min.x <= w.max.x
                        && b.max.y >= w.min.y
                        && b.min.y <= w.max.y
                }
                None => false,
            }
        })
        .filter_map(|id| describe(s, id))
        .collect();
    Ok(json!({ "count": texts.len(), "texts": texts }))
}

/// The box round the letters of `ids`, for the middle a turn or a scale is about.
pub(super) fn bounds(s: &Session, ids: &[TextId]) -> Option<Bounds> {
    let mut all = Bounds::EMPTY;
    for id in ids {
        match s.editor.text_outline(*id).map(|o| o.bounds) {
            Some(b) if !b.is_empty() => {
                all.include(b.min);
                all.include(b.max);
            }
            _ => {
                if let Some(t) = s.editor.doc.text(*id) {
                    all.include(t.at);
                }
            }
        }
    }
    (!all.is_empty()).then_some(all)
}

/// Copies of `ids` where they are, each on its text's layer; the copies, in order.
pub(super) fn copies(s: &mut Session, ids: &[TextId]) -> Vec<TextId> {
    let ed = &mut s.editor;
    let texts: Vec<SketchText> = (ids.iter())
        .filter_map(|id| ed.doc.text(*id).cloned())
        .collect();
    if texts.is_empty() {
        return Vec::new();
    }
    ed.doc.begin();
    let made = texts
        .into_iter()
        .map(|t| {
            // (A new text goes on the current layer: put it back on its own.)
            let id = ed.doc.add_text(t.clone());
            ed.doc.set_text(id, t);
            id
        })
        .collect();
    ed.commit("Copy text");
    made
}

/// How texts follow a transform.
pub(super) enum Motion {
    Move(DVec2),
    Turn { about: DVec2, degrees: f64 },
    Scale { about: DVec2, factor: f64 },
}

/// Move, turn or scale texts, as one step of their own.
pub(super) fn place(s: &mut Session, ids: &[TextId], motion: &Motion) {
    let ed = &mut s.editor;
    let changed = ed.set_texts(ids, |t| match *motion {
        Motion::Move(by) => t.at += by,
        Motion::Turn { about, degrees } => {
            t.at = about + DVec2::from_angle(degrees.to_radians()).rotate(t.at - about);
            t.angle = (t.angle + degrees).rem_euclid(360.0);
        }
        Motion::Scale { about, factor } => {
            t.at = about + (t.at - about) * factor;
            t.height *= factor;
            t.wrap = t.wrap.map(|w| w * factor);
        }
    });
    if changed {
        ed.commit("Transform text");
    }
}

/// The texts as a mirror takes them along (each with the middle of its letters).
pub(super) fn riders(s: &Session, ids: &[TextId]) -> drift_edit::picks::Riders {
    let texts = ids
        .iter()
        .filter_map(|id| {
            let t = s.editor.doc.text(*id)?.clone();
            let centre = bounds(s, &[*id]).map_or(t.at, |b| b.center());
            Some((*id, t, centre))
        })
        .collect();
    drift_edit::picks::Riders {
        texts,
        notes: Vec::new(),
    }
}

pub(super) fn ids_json(ids: &[TextId]) -> Value {
    json!(ids.iter().map(ToString::to_string).collect::<Vec<_>>())
}
