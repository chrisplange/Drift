//! `trace_image` (#983): an assistant's part in tracing a placed picture.
//!
//! Drift's own trace is exact but can't tell a sofa's edge from a dimension line; an
//! assistant can, but what it draws itself is approximate. So the assistant is first the
//! editor of a trace Drift made (`review`, then `apply`: which curves go, join or mirror,
//! by their numbers, never where a curve is to be), and only for a photo its maker (`get`
//! the picture; `put` a line image, which Drift traces, or paths, which are a redraw and
//! said to be). Whatever comes is the Trace preview over the picture, for the user to keep
//! or not: an assistant working live never keeps a trace itself.
//!
//! The picture leaves the computer, so live a drawing's pictures are only given once the
//! user has allowed it for that drawing (Ask the assistant, in the Trace panel).

use std::sync::Arc;

use drift_core::{DVec2, Rgb, Shape, TextFont, UnderlayId, UnderlayImage};
use drift_draft::page::Align;
use drift_edit::trace::{PicturePlace, TraceEdit, TraceOptions, TraceOrigin, tracer};
use serde_json::{Value, json};

use super::raster::Canvas;
use super::{Res, Session, args};

/// The longest side of a picture given to an assistant, unless it asks otherwise.
const LONGEST: u32 = 1024;
/// How much of itself the picture shows under its trace.
const FADED: f64 = 0.35;
/// The longest side of a line image an assistant hands back (it is traced where the call
/// is answered), and the most text it may come as.
const LINES_SIDE: u32 = 2048;
const LINES_BYTES: usize = 24 << 20;
/// The most curves a redraw may be.
const PATHS_MOST: usize = 2000;
/// The colours a review's curves take in turn, so that neighbours can be told apart.
const INKS: [Rgb; 5] = [
    Rgb([200, 30, 45]),
    Rgb([20, 100, 210]),
    Rgb([0, 135, 70]),
    Rgb([190, 95, 0]),
    Rgb([130, 50, 170]),
];

/// The step's name in the undo history.
pub(super) fn label(a: &Value) -> &'static str {
    match a.get("action").and_then(Value::as_str) {
        Some("keep") => "keep trace",
        _ => "trace picture",
    }
}

pub(super) fn trace_image(s: &mut Session, a: &Value, image: &mut Option<Vec<u8>>) -> Res {
    match args::str_(a, "action")? {
        "get" => get(s, a, image),
        "put" => put(s, a),
        "review" => review(s, a, image),
        "apply" => apply(s, a),
        "keep" => keep(s, a),
        other => Err(format!(
            "unknown action `{other}` (get, put, review, apply or keep)"
        )),
    }
}

/// The placed pictures there are, by id.
fn pictures(s: &Session) -> Vec<UnderlayId> {
    let all = s.editor.doc.underlays().map(|(id, _)| id);
    all.filter(|id| s.editor.is_placed_picture(*id)).collect()
}

/// The picture a call is about: the one it names, else the one the user asked about, the
/// one whose trace is being looked at, or the only one there is.
fn picture(s: &Session, a: &Value) -> Result<UnderlayId, String> {
    let all = pictures(s);
    if let Some(v) = a.get("picture").filter(|v| !v.is_null()) {
        let text = v.as_str().map(str::trim).unwrap_or_default();
        let number = text.strip_prefix('u').and_then(|n| n.parse::<u32>().ok());
        let id = number.map(UnderlayId);
        return id.filter(|id| all.contains(id)).ok_or_else(|| {
            let have: Vec<String> = all.iter().map(ToString::to_string).collect();
            format!(
                "{v} is not a placed picture (there {})",
                match have.len() {
                    0 => "are none".to_owned(),
                    1 => format!("is {}", have[0]),
                    _ => format!("are {}", have.join(", ")),
                }
            )
        });
    }
    let tracing = &s.editor.tracing;
    let wanted = tracing
        .asked
        .or(tracing.preview.as_ref().map(|p| p.picture));
    if let Some(id) = wanted.filter(|id| all.contains(id)) {
        return Ok(id);
    }
    match all.as_slice() {
        [] => Err("there is no placed picture in this drawing".into()),
        [only] => Ok(*only),
        many => Err(format!(
            "say which `picture`: {}",
            many.iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        )),
    }
}

/// Live, a drawing's pictures are only given to an assistant once the user has allowed it.
fn allowed(s: &Session, id: UnderlayId) -> Result<(), String> {
    if s.live.is_some() && !s.editor.tracing.shared {
        return Err(format!(
            "the user hasn't allowed this drawing's pictures to be sent to an assistant, so \
             nothing of {id} or its trace was given and nothing was changed. Ask them to pick the picture in \
             Drift, press Trace… in its Inspector and then Ask the assistant; then call again"
        ));
    }
    Ok(())
}

/// A picture as it is given to an assistant: no more than `longest` pixels along its longer
/// side, what its crop hides blank.
struct Given {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

impl Given {
    fn of(s: &Session, id: UnderlayId, a: &Value) -> Result<(Self, PicturePlace), String> {
        let place = s.editor.picture_place(id)?;
        let u = s.editor.doc.underlay(id).ok_or("that picture is gone")?;
        let image = u.images.first().ok_or("there is no picture")?;
        let longest = match a.get("longest").filter(|v| !v.is_null()) {
            Some(v) => (v.as_u64()).ok_or("`longest` must be a whole number of pixels")? as u32,
            None => LONGEST,
        }
        .clamp(64, 2048);
        let (w, h) = (image.width, image.height);
        let k = (f64::from(longest) / f64::from(w.max(h))).min(1.0);
        let width = ((f64::from(w) * k).round() as u32).max(1);
        let height = ((f64::from(h) * k).round() as u32).max(1);
        let mut rgba = Vec::with_capacity((width * height * 4) as usize);
        // Each pixel given is the mean of the picture's pixels under it.
        let span = |i: u32, n: u32, of: u32| -> std::ops::Range<u32> {
            let from = (u64::from(i) * u64::from(of) / u64::from(n)) as u32;
            let to = (u64::from(i + 1) * u64::from(of) / u64::from(n)) as u32;
            from..to.max(from + 1).min(of)
        };
        for y in 0..height {
            let rows = span(y, height, h);
            for x in 0..width {
                let columns = span(x, width, w);
                let middle = DVec2::new(
                    f64::from(columns.start + columns.end) / 2.0,
                    f64::from(h) - f64::from(rows.start + rows.end) / 2.0,
                );
                if !place.shows(middle) {
                    rgba.extend([255; 4]);
                    continue;
                }
                let (mut sum, mut n) = ([0u32; 4], 0u32);
                for sy in rows.clone() {
                    for sx in columns.clone() {
                        let i = ((sy * w + sx) * 4) as usize;
                        for (total, byte) in sum.iter_mut().zip(&image.rgba[i..i + 4]) {
                            *total += u32::from(*byte);
                        }
                        n += 1;
                    }
                }
                // (Over white, as the tracer sees it: a clear background isn't black.)
                let [r, g, b, alpha] = sum.map(|t| t / n.max(1));
                rgba.extend([r, g, b].map(|c| ((c * alpha + 255 * (255 - alpha)) / 255) as u8));
                rgba.push(255);
            }
        }
        let given = Self {
            width,
            height,
            rgba,
        };
        Ok((given, place))
    }

    /// How its pixels are to the picture's own.
    fn k(&self, place: &PicturePlace) -> f64 {
        f64::from(self.width) / f64::from(place.pixels[0])
    }

    fn png(&self) -> Vec<u8> {
        drift_io::picture::png_file(self.width, self.height, &self.rgba, None)
    }
}

fn get(s: &mut Session, a: &Value, image: &mut Option<Vec<u8>>) -> Res {
    let id = picture(s, a)?;
    allowed(s, id)?;
    let (given, place) = Given::of(s, id, a)?;
    *image = Some(given.png());
    Ok(json!({
        "picture": id.to_string(),
        "size": [given.width, given.height],
        "pixels": place.pixels,
        "notes": [
            "answer with trace_image put: `lines_png` (a clean black-on-white line image of \
             it, any size of the same proportions: Drift traces it) or `paths` with this \
             `size` (a redraw: said to the user to be approximate). For a line drawing or a \
             scan, review Drift's own trace instead"
        ],
    }))
}

/// A point of an image `size` pixels big (x right, y down) in the picture's own pixels (y
/// up).
fn from_image(p: DVec2, size: DVec2, place: &PicturePlace) -> DVec2 {
    let k = f64::from(place.pixels[0]) / size.x;
    DVec2::new(p.x * k, (size.y - p.y) * k)
}

/// Whether an image of `size` is of the proportions of one `w` × `h`: to 3%, or to the
/// pixel its sides were rounded to.
fn same_proportions(size: DVec2, w: f64, h: f64) -> bool {
    (size.y - size.x * h / w).abs() <= (0.03 * size.y).max(1.0)
        || (size.x - size.y * w / h).abs() <= (0.03 * size.x).max(1.0)
}

/// The `size` a call's coordinates are in, which must be of the picture's proportions.
fn size_of(a: &Value, place: &PicturePlace) -> Result<DVec2, String> {
    let size = args::vec2_at(a, "size")?;
    let [w, h] = place.pixels.map(f64::from);
    if !size.is_finite() || size.x < 1.0 || size.y < 1.0 || !same_proportions(size, w, h) {
        return Err(format!(
            "`size` {} × {} is not of the picture's proportions ({w} × {h}): give the size \
             get or review returned",
            size.x, size.y
        ));
    }
    Ok(size)
}

fn put(s: &mut Session, a: &Value) -> Res {
    let id = picture(s, a)?;
    // (Nothing of the picture is given here, but the trace the user is looking at would be
    // replaced: that too waits for their leave.)
    allowed(s, id)?;
    let place = s.editor.picture_place(id)?;
    let lines = args::opt_str(a, "lines_png")?;
    let paths = a.get("paths").filter(|v| !v.is_null());
    let (shapes, origin) = match (lines, paths) {
        (Some(text), None) => {
            if text.len() > LINES_BYTES {
                return Err(format!(
                    "`lines_png` is too big: send a line image no longer than {LINES_SIDE} \
                     pixels a side"
                ));
            }
            let bytes = decode(text).ok_or("`lines_png` is not base64")?;
            let lines = drift_io::picture::read_picture(&bytes)
                .map_err(|e| format!("`lines_png` can't be read as a picture: {e}"))?;
            if lines.width.max(lines.height) > LINES_SIDE || lines.width.min(lines.height) == 0 {
                return Err(format!(
                    "the line image is {} × {}: send one no longer than {LINES_SIDE} pixels a \
                     side",
                    lines.width, lines.height
                ));
            }
            let [w, h] = place.pixels.map(f64::from);
            let (lw, lh) = (f64::from(lines.width), f64::from(lines.height));
            if !same_proportions(DVec2::new(lw, lh), w, h) {
                return Err(format!(
                    "the line image is {lw} × {lh}, not of the picture's proportions ({w} × {h})"
                ));
            }
            let luma = tracer::luma_of_rgba(&lines.rgba);
            // (A line image is all lines: none of it is taken for lettering.)
            let options = TraceOptions {
                ignore_text: false,
                ..TraceOptions::default()
            };
            let traced = tracer::trace(
                tracer::Image {
                    width: lines.width,
                    height: lines.height,
                    luma: &luma,
                },
                &options,
            );
            let k = w / lw;
            let own: Vec<Shape> = traced
                .iter()
                .map(|shape| drift_edit::trace::mapped(shape, |p| p * k, k))
                .collect();
            (place.place(&own), TraceOrigin::Lines)
        }
        (None, Some(paths)) => {
            let size = size_of(a, &place)?;
            let list = paths
                .as_array()
                .ok_or("`paths` must be a list of SVG path data")?;
            let mut drawn = Vec::new();
            for (i, d) in list.iter().enumerate() {
                let d = d
                    .as_str()
                    .ok_or("each of `paths` is SVG path data, as text")?;
                let path = path_data(d).map_err(|e| format!("paths[{i}]: {e}"))?;
                // (Drawn on the picture, or near it: not a number gone wrong.)
                let on =
                    |p: &DVec2| p.is_finite() && p.cmpge(-size).all() && p.cmple(size * 2.0).all();
                let points = |shape: &Shape| match *shape {
                    Shape::Line { a, b } => vec![a, b],
                    Shape::Bezier { p } => p.to_vec(),
                    _ => Vec::new(),
                };
                if !path.iter().all(|shape| points(shape).iter().all(on)) {
                    return Err(format!(
                        "paths[{i}] goes far outside the picture ({} × {}): its coordinates \
                         are pixels of `size`",
                        size.x, size.y
                    ));
                }
                if drawn.len() + path.len() > PATHS_MOST {
                    return Err(format!(
                        "`paths` is more than {PATHS_MOST} curves: draw it more simply"
                    ));
                }
                drawn.extend((path.iter()).map(|shape| {
                    drift_edit::trace::mapped(shape, |p| from_image(p, size, &place), 1.0)
                }));
            }
            if drawn.is_empty() {
                return Err("`paths` draws nothing".into());
            }
            let tidy = tracer::regularize(&drawn, &TraceOptions::default());
            (place.place(&tidy), TraceOrigin::Redraw)
        }
        _ => return Err("give `lines_png` or `paths` (one of them)".into()),
    };
    if shapes.is_empty() {
        return Err("nothing was found in it to trace; the preview is as it was".into());
    }
    let curves = shapes.len();
    s.editor.show_trace(id, shapes, origin);
    s.editor.tracing.answered(id);
    let mut out = json!({
        "picture": id.to_string(),
        "curves": curves,
        "revision": revision(s),
        "preview": preview_note(s),
    });
    if origin == TraceOrigin::Redraw {
        out["notes"] =
            json!(["shown to the user as a redraw, not a trace: its proportions are approximate"]);
    }
    Ok(out)
}

/// The revision of the trace being looked at (see [`drift_edit::trace::TracePreview`]).
fn revision(s: &Session) -> u64 {
    s.editor.tracing.preview.as_ref().map_or(0, |p| p.revision)
}

fn preview_note(s: &Session) -> &'static str {
    if s.live.is_some() {
        "shown over the picture in Drift for the user to keep or not (Keep or Make block in \
         the picture's Inspector): nothing is in the drawing yet"
    } else {
        "the trace being looked at; nothing is in the drawing yet (trace_image keep adds it)"
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn decode(text: &str) -> Option<Vec<u8>> {
    let text: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    let text = text
        .rsplit_once("base64,")
        .map_or(text.as_str(), |(_, t)| t);
    super::link::base64_decode(text)
}

#[cfg(target_arch = "wasm32")]
fn decode(_: &str) -> Option<Vec<u8>> {
    None
}

/// The trace of `id` being looked at, in the picture's own pixels; traced now if there is
/// none.
fn preview(s: &mut Session, id: UnderlayId) -> Result<(), String> {
    // (One Drift is still tracing has no curves to show yet: traced here and now. Drift's
    // own, when it comes, is the same picture traced, by a revision of its own.)
    if (s.editor.tracing.preview.as_ref()).is_none_or(|p| p.picture != id || p.tracing) {
        let shapes = s.editor.trace_picture(id, &TraceOptions::default())?;
        s.editor.show_trace(id, shapes, TraceOrigin::Traced);
    }
    Ok(())
}

/// The trace's curves as an assistant is told them: numbered from 1, in the pixels of the
/// picture as it was given (x right, y down).
fn curves(s: &Session, place: &PicturePlace, k: f64) -> Vec<Value> {
    let Some(preview) = &s.editor.tracing.preview else {
        return Vec::new();
    };
    let h = f64::from(place.pixels[1]);
    let at = |p: DVec2| json!([args::num(p.x * k), args::num((h - p.y) * k)]);
    let own = place.in_pixels(&preview.shapes);
    let mut out = Vec::with_capacity(own.len());
    for (i, shape) in own.iter().enumerate() {
        let pts = shape.flatten(0.25);
        let length: f64 = pts.windows(2).map(|w| w[0].distance(w[1])).sum();
        let mut v = json!({ "id": i + 1, "length": args::num(length * k) });
        match *shape {
            Shape::Circle { center, radius } => {
                v["kind"] = json!("circle");
                v["center"] = at(center);
                v["radius"] = args::num(radius * k);
            }
            _ => {
                v["kind"] = json!(match shape {
                    Shape::Line { .. } => "line",
                    Shape::Arc { .. } => "arc",
                    _ => "curve",
                });
                if let (Some(from), Some(to)) = (pts.first(), pts.last()) {
                    v["from"] = at(*from);
                    v["to"] = at(*to);
                }
            }
        }
        out.push(v);
    }
    out
}

fn review(s: &mut Session, a: &Value, image: &mut Option<Vec<u8>>) -> Res {
    let id = picture(s, a)?;
    allowed(s, id)?;
    let (given, place) = Given::of(s, id, a)?;
    preview(s, id)?;
    let k = given.k(&place);
    let (w, h) = (f64::from(given.width), f64::from(given.height));
    // The picture, and beside it its trace over the picture faded, each curve numbered.
    let gap = 16.0;
    let across = (2.0 * w + gap).ceil();
    let mut canvas = Canvas::new(across as u32, given.height, DVec2::new(across, h))
        .ok_or("the picture is too big to draw")?;
    let pixels = UnderlayImage {
        width: given.width,
        height: given.height,
        rgba: Arc::new(given.rgba),
        at: DVec2::new(0.0, h),
        across: DVec2::new(w, 0.0),
        down: DVec2::new(0.0, -h),
        jpeg: None,
    };
    canvas.image(&pixels, pixels.at, pixels.across, pixels.down, 1.0);
    let right = DVec2::new(w + gap, 0.0);
    canvas.image(
        &pixels,
        pixels.at + right,
        pixels.across,
        pixels.down,
        FADED,
    );
    let shapes = match &s.editor.tracing.preview {
        Some(preview) => place.in_pixels(&preview.shapes),
        None => Vec::new(),
    };
    let lines: Vec<Vec<DVec2>> = shapes
        .iter()
        .map(|shape| (shape.flatten(0.25).iter().map(|p| *p * k + right)).collect())
        .collect();
    for (i, pts) in lines.iter().enumerate() {
        canvas.stroke(pts, false, INKS[i % INKS.len()], 2.0, None);
    }
    for (i, pts) in lines.iter().enumerate() {
        if let Some(middle) = pts.get(pts.len() / 2) {
            let ink = INKS[i % INKS.len()];
            let text = (i + 1).to_string();
            let spot = *middle + DVec2::new(0.0, 3.0);
            canvas.text(
                &text,
                &TextFont::Sans,
                spot,
                9.0,
                0.0,
                Align::Center,
                ink,
                2.5,
            );
        }
    }
    *image = Some(canvas.png()?);
    let origin = s.editor.tracing.preview.as_ref().map(|p| p.origin);
    Ok(json!({
        "picture": id.to_string(),
        "size": [given.width, given.height],
        "revision": revision(s),
        "image": "left: the picture. Right: the trace over the picture faded, each curve \
                  with its id",
        "trace": match origin {
            Some(TraceOrigin::Lines) => "Drift's trace of your line image",
            Some(TraceOrigin::Redraw) => "your redraw",
            Some(TraceOrigin::Reviewed) => "the trace as edited so far",
            _ => "Drift's own trace",
        },
        "curves": curves(s, &place, k),
        "notes": [
            "answer with trace_image apply: the ids to `delete` (lettering, dimension and \
             leader lines, a watermark, a shadow's edge, a frame), or `keep_only` the ids \
             that are the object; sets to `join` (one edge the trace broke); pairs that are \
             `symmetric`. Give apply this `revision`: ids are renumbered by each apply (use the `curves` and `revision` it returns), and if the user traces it again meanwhile apply is refused. \
             With nothing to change, call apply with nothing so the user knows it was looked at"
        ],
    }))
}

/// Curve numbers as an assistant gives them (from 1), as places in the preview (from 0).
fn numbers(v: &Value, what: &str) -> Result<Vec<usize>, String> {
    let list = v
        .as_array()
        .ok_or(format!("`{what}` must be a list of curve ids"))?;
    list.iter()
        .map(|n| {
            (n.as_u64().filter(|n| *n >= 1))
                .map(|n| n as usize - 1)
                .ok_or(format!(
                    "`{what}`: {n} is not a curve id (they are numbers from 1)"
                ))
        })
        .collect()
}

fn apply(s: &mut Session, a: &Value) -> Res {
    let id = picture(s, a)?;
    // (The answer lists the trace's curves, which are the picture's lines.)
    allowed(s, id)?;
    if (s.editor.tracing.preview.as_ref()).is_none_or(|p| p.picture != id) {
        return Err(format!(
            "there is no trace of {id} being looked at: call trace_image review first"
        ));
    }
    let place = s.editor.picture_place(id)?;
    let given = |key: &str| a.get(key).filter(|v| !v.is_null());
    let now = revision(s);
    let theirs = given("revision").and_then(Value::as_u64);
    if theirs != Some(now) {
        return Err(match theirs {
            None => "give the `revision` review returned: it says which trace your ids are of"
                .to_owned(),
            Some(_) if s.editor.tracing.preview.as_ref().is_some_and(|p| p.tracing) => {
                "Drift is tracing the picture again: your ids are of the trace before. \
                 Nothing was changed; review again"
                    .to_owned()
            }
            Some(theirs) => format!(
                "the trace has changed since revision {theirs} (it is {now} now: the user \
                 traced it again, or an apply renumbered it), so your ids may be other \
                 curves'. Nothing was changed; review again"
            ),
        });
    }
    let mut edit = TraceEdit::default();
    if let Some(v) = given("delete") {
        edit.delete = numbers(v, "delete")?;
    }
    if let Some(v) = given("keep_only") {
        edit.keep_only = Some(numbers(v, "keep_only")?);
    }
    if let Some(v) = given("join") {
        let sets = v
            .as_array()
            .ok_or("`join` must be a list of sets of curve ids")?;
        edit.join = (sets.iter().map(|set| numbers(set, "join"))).collect::<Result<_, _>>()?;
    }
    if let Some(v) = given("symmetric") {
        let size = size_of(a, &place)?;
        for entry in v.as_array().ok_or("`symmetric` must be a list")? {
            let line = args::array(entry, "line")?;
            let [p, q] = line.as_slice() else {
                return Err("`line` is two points".into());
            };
            let at = |v: &Value| -> Result<DVec2, String> {
                Ok(place.to_world(from_image(args::vec2(v)?, size, &place)))
            };
            let mut pairs = Vec::new();
            for pair in args::array(entry, "pairs")? {
                let [a, b] = numbers(pair, "pairs")?[..] else {
                    return Err("each of `pairs` is two curve ids".into());
                };
                pairs.push((a, b));
            }
            edit.symmetric.push(([at(p)?, at(q)?], pairs));
        }
    }
    let done = s.editor.edit_trace(&edit)?;
    s.editor.tracing.answered(id);
    let size = match given("size") {
        Some(_) => size_of(a, &place)?,
        None => DVec2::new(f64::from(place.pixels[0]), f64::from(place.pixels[1])),
    };
    let list = curves(s, &place, size.x / f64::from(place.pixels[0]));
    Ok(json!({
        "picture": id.to_string(),
        "deleted": done.deleted,
        "joined": done.joined,
        "mirrored": done.mirrored,
        "revision": revision(s),
        "size": [size.x, size.y],
        "curves": list,
        "preview": preview_note(s),
    }))
}

fn keep(s: &mut Session, a: &Value) -> Res {
    if s.live.is_some() {
        return Err(
            "the trace is the user's to keep: it is shown over the picture in Drift, where \
             they press Keep or Make block. Nothing was changed"
                .into(),
        );
    }
    let preview = (s.editor.tracing.preview.clone()).ok_or("there is no trace to keep")?;
    let name = match args::opt_str(a, "name")? {
        Some(name) => name.to_owned(),
        None => (s.editor.doc.underlay(preview.picture))
            .map_or_else(|| "Trace".to_owned(), |u| u.name.clone()),
    };
    let out = match args::opt_str(a, "as")?.unwrap_or("group") {
        "group" => {
            let curves = s.editor.keep_trace(&name, &preview.shapes)?;
            json!({ "kept": "group", "curves": curves.iter().map(|c| args::id(*c)).collect::<Vec<_>>() })
        }
        "block" => {
            let copy = s.editor.keep_trace_as_block(&name, &preview.shapes)?;
            json!({ "kept": "block", "name": name.trim(), "copy": copy.to_string() })
        }
        other => return Err(format!("unknown `as` `{other}` (group or block)")),
    };
    s.editor.tracing.preview = None;
    Ok(out)
}

/// SVG path data as lines and pen curves, in its own coordinates. Move, line, horizontal,
/// vertical, cubic and quadratic commands and close, absolute or relative; an elliptical
/// arc is refused (draw it as a curve).
fn path_data(d: &str) -> Result<Vec<Shape>, String> {
    let mut out = Vec::new();
    let mut numbers: Vec<f64> = Vec::new();
    let mut command = None;
    let (mut at, mut start) = (DVec2::ZERO, DVec2::ZERO);
    // The last handle, for a smooth command to mirror.
    let mut handle: Option<(char, DVec2)> = None;
    let bytes = d.as_bytes();
    let mut i = 0;
    let mut run = |c: char, n: &mut Vec<f64>, out: &mut Vec<Shape>| -> Result<(), String> {
        let relative = c.is_ascii_lowercase();
        let take = match c.to_ascii_uppercase() {
            'M' | 'L' | 'T' => 2,
            'H' | 'V' => 1,
            'C' => 6,
            'S' | 'Q' => 4,
            'Z' => 0,
            'A' => return Err("an arc (A) isn't read: draw it as a curve (C)".into()),
            _ => return Err(format!("unknown path command `{c}`")),
        };
        if take == 0 {
            if !n.is_empty() {
                return Err("`Z` takes no numbers".into());
            }
            if at.distance(start) > 1e-9 {
                out.push(Shape::Line { a: at, b: start });
            }
            at = start;
            handle = None;
            return Ok(());
        }
        if n.is_empty() || !n.len().is_multiple_of(take) {
            return Err(format!("`{c}` takes its numbers {take} at a time"));
        }
        let mut c = c;
        for group in n.chunks(take) {
            let point = |k: usize| {
                let p = DVec2::new(group[k], group[k + 1]);
                if relative { at + p } else { p }
            };
            let line = |to: DVec2, out: &mut Vec<Shape>| {
                if at.distance(to) > 1e-9 {
                    out.push(Shape::Line { a: at, b: to });
                }
            };
            let upper = c.to_ascii_uppercase();
            let mirrored = |kind: char| match handle {
                Some((k, h)) if k == kind => at * 2.0 - h,
                _ => at,
            };
            let mut last = None;
            let to = match upper {
                'M' => {
                    let to = point(0);
                    start = to;
                    // (More pairs after a move are lines.)
                    c = if relative { 'l' } else { 'L' };
                    to
                }
                'L' => {
                    let to = point(0);
                    line(to, out);
                    to
                }
                'H' => {
                    let to = DVec2::new(if relative { at.x + group[0] } else { group[0] }, at.y);
                    line(to, out);
                    to
                }
                'V' => {
                    let to = DVec2::new(at.x, if relative { at.y + group[0] } else { group[0] });
                    line(to, out);
                    to
                }
                'C' | 'S' => {
                    let (c1, c2, to) = if upper == 'C' {
                        (point(0), point(2), point(4))
                    } else {
                        (mirrored('C'), point(0), point(2))
                    };
                    out.push(Shape::Bezier {
                        p: [at, c1, c2, to],
                    });
                    last = Some(('C', c2));
                    to
                }
                _ => {
                    let (q, to) = if upper == 'Q' {
                        (point(0), point(2))
                    } else {
                        (mirrored('Q'), point(0))
                    };
                    let p = [
                        at,
                        at + (q - at) * (2.0 / 3.0),
                        to + (q - to) * (2.0 / 3.0),
                        to,
                    ];
                    out.push(Shape::Bezier { p });
                    last = Some(('Q', q));
                    to
                }
            };
            handle = last;
            at = to;
        }
        n.clear();
        Ok(())
    };
    while i < bytes.len() {
        let b = bytes[i] as char;
        if b.is_ascii_alphabetic() && b != 'e' && b != 'E' {
            if let Some(c) = command.take() {
                run(c, &mut numbers, &mut out)?;
            } else if !numbers.is_empty() {
                return Err("path data starts with a command (M)".into());
            }
            command = Some(b);
            i += 1;
        } else if b.is_ascii_whitespace() || b == ',' {
            i += 1;
        } else {
            // A number: sign, digits, one point, an exponent.
            let from = i;
            if b == '-' || b == '+' {
                i += 1;
            }
            let mut point = false;
            while i < bytes.len() {
                let c = bytes[i] as char;
                if c.is_ascii_digit() {
                    i += 1;
                } else if c == '.' && !point {
                    point = true;
                    i += 1;
                } else if (c == 'e' || c == 'E') && i > from {
                    i += 1;
                    if i < bytes.len() && (bytes[i] == b'-' || bytes[i] == b'+') {
                        i += 1;
                    }
                } else {
                    break;
                }
            }
            // (Read byte by byte so far, which only went past ASCII: `from` and `i` are on
            // characters' edges.)
            let n = d[from..i].parse::<f64>().ok().filter(|n| n.is_finite());
            let Some(n) = n else {
                let rest: String = d[from..].chars().take((i - from).max(1)).collect();
                return Err(format!("`{rest}` is not a number"));
            };
            numbers.push(n);
        }
    }
    match command {
        Some(c) => run(c, &mut numbers, &mut out)?,
        None if !numbers.is_empty() => return Err("path data starts with a command (M)".into()),
        None => {}
    }
    Ok(out)
}
