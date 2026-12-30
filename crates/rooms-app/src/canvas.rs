//! The 2D canvas: a [`Drawing`] drawn with egui's painter through a [`View2d`], and what of it
//! is under the pointer.
//!
//! The screen is the sheet, zoomed: `scale` is the sheet scale the drawing's notes are sized
//! for (24 for 1/2" = 1'-0"), so one point on paper is `px_per_inch * scale / 72` pixels here,
//! and pens, text, tag boxes and arrowheads keep the proportions they print with. Every note
//! is first laid out as lines, boxes and text ([`layout_note`]); the painter draws that and
//! the hit test reads the same boxes.

use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Vec2};
use glam::DVec2;
use rooms_draw::ir::{Anchor, Drawing, Fill, Frame, Note, Pen, Shape};
use rooms_draw::style::{DimEnd, Style};
use rooms_model::Ref;

/// The paper the canvas draws on: what a [`Fill::Paper`] area hides things with.
pub const PAPER: Color32 = Color32::from_rgb(250, 248, 243);
/// What is hovered or selected draws in this.
pub const ACCENT: Color32 = Color32::from_rgb(0, 122, 255);
/// A pick finds a line within this many pixels.
pub const LINE_REACH: f32 = 4.0;

/// Where the model is on screen: the model point at the middle of the canvas, and the zoom.
/// Model y is up; screen y is down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View2d {
    pub center: DVec2,
    pub px_per_inch: f64,
}

impl Default for View2d {
    fn default() -> Self {
        Self {
            center: DVec2::ZERO,
            px_per_inch: 4.0,
        }
    }
}

impl View2d {
    /// The zoom never goes outside this, so a transform is always invertible.
    pub const MIN_ZOOM: f64 = 1e-3;
    pub const MAX_ZOOM: f64 = 4e3;

    fn zoom(&self) -> f64 {
        if self.px_per_inch.is_finite() {
            self.px_per_inch.clamp(Self::MIN_ZOOM, Self::MAX_ZOOM)
        } else {
            1.0
        }
    }

    /// Where a model point is on screen, in a canvas at `rect`.
    pub fn to_screen(&self, rect: Rect, p: DVec2) -> Pos2 {
        let v = self.screen_f64(rect, p);
        Pos2::new(v.x as f32, v.y as f32)
    }

    fn screen_f64(&self, rect: Rect, p: DVec2) -> DVec2 {
        let c = rect.center();
        let z = self.zoom();
        DVec2::new(
            f64::from(c.x) + (p.x - self.center.x) * z,
            f64::from(c.y) - (p.y - self.center.y) * z,
        )
    }

    /// The model point under a screen position.
    pub fn to_model(&self, rect: Rect, pos: Pos2) -> DVec2 {
        let c = rect.center();
        let z = self.zoom();
        DVec2::new(
            self.center.x + f64::from(pos.x - c.x) / z,
            self.center.y - f64::from(pos.y - c.y) / z,
        )
    }

    /// Zoom by `factor`, keeping the model point under `about` where it is.
    pub fn zoom_about(&mut self, rect: Rect, about: Pos2, factor: f64) {
        if !factor.is_finite() || factor <= 0.0 {
            return;
        }
        let held = self.to_model(rect, about);
        self.px_per_inch = (self.zoom() * factor).clamp(Self::MIN_ZOOM, Self::MAX_ZOOM);
        let now = self.to_model(rect, about);
        self.center += held - now;
    }

    /// Slide the view by a drag of `delta` pixels: the model follows the pointer.
    pub fn pan(&mut self, delta: Vec2) {
        let z = self.zoom();
        self.center.x -= f64::from(delta.x) / z;
        self.center.y += f64::from(delta.y) / z;
    }

    /// The view that shows `min..max` whole in `rect`, centred, with `margin` pixels clear on
    /// every side. Bounds with no size (or not finite) give the default zoom about `min`.
    pub fn fit(rect: Rect, min: DVec2, max: DVec2, margin: f32) -> View2d {
        let size = max - min;
        if !(min.is_finite() && max.is_finite()) {
            return View2d::default();
        }
        let w = f64::from((rect.width() - 2.0 * margin).max(1.0));
        let h = f64::from((rect.height() - 2.0 * margin).max(1.0));
        let zx = if size.x > 1e-9 {
            w / size.x
        } else {
            f64::INFINITY
        };
        let zy = if size.y > 1e-9 {
            h / size.y
        } else {
            f64::INFINITY
        };
        let z = zx.min(zy);
        let px_per_inch = if z.is_finite() {
            z.clamp(Self::MIN_ZOOM, Self::MAX_ZOOM)
        } else {
            View2d::default().px_per_inch
        };
        View2d {
            center: (min + max) * 0.5,
            px_per_inch,
        }
    }

    /// [`View2d::fit`] to a drawing's shapes alone (`min..max`): notes that reach outside them
    /// (a title, dimensions) may be cut off; [`View2d::fit_notes`] fits those too.
    pub fn fit_drawing(rect: Rect, drawing: &Drawing, margin: f32) -> View2d {
        Self::fit(rect, drawing.min, drawing.max, margin)
    }

    /// [`View2d::fit`] to a drawing with its notes (titles below, dimensions and tags beside),
    /// as they are drawn at the sheet scale `scale`: what the app shows a view with.
    pub fn fit_notes(
        rect: Rect,
        drawing: &Drawing,
        style: &Style,
        scale: f64,
        margin: f32,
    ) -> View2d {
        match bounds_with_notes(drawing, style, scale) {
            Some((min, max)) => Self::fit(rect, min, max, margin),
            None => Self::fit(rect, drawing.min, drawing.max, margin),
        }
    }

    /// Pixels to one point on a sheet at `scale`.
    pub fn px_per_pt(&self, scale: f64) -> f32 {
        let scale = if scale.is_finite() && scale > 0.0 {
            scale
        } else {
            1.0
        };
        (self.zoom() * scale / 72.0) as f32
    }
}

/// Something to mark: a thing of the model, or a note by its key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Of(Ref),
    Note(String),
}

/// What is hovered and what is selected: drawn in the accent colour.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Marks {
    pub hovered: Option<Target>,
    pub selected: Vec<Target>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mark {
    None,
    Hovered,
    Selected,
}

impl Marks {
    fn find(&self, is: impl Fn(&Target) -> bool) -> Mark {
        if self.selected.iter().any(&is) {
            Mark::Selected
        } else if self.hovered.as_ref().is_some_and(&is) {
            Mark::Hovered
        } else {
            Mark::None
        }
    }

    fn of_ref(&self, of: Option<&Ref>) -> Mark {
        match of {
            Some(r) => self.find(|t| matches!(t, Target::Of(x) if x == r)),
            None => Mark::None,
        }
    }

    /// A note is marked by its key, or with the thing it is about.
    fn of_note(&self, key: &str, of: Option<&Ref>) -> Mark {
        let by_key = self.find(|t| matches!(t, Target::Note(k) if k == key));
        if by_key == Mark::None {
            self.of_ref(of)
        } else {
            by_key
        }
    }
}

/// What part of a drawing a [`Hit`] is on.
#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    /// Inside an area.
    Area,
    /// On a line of a shape.
    Line,
    /// A tag's box.
    Tag,
    /// A tag's leader.
    Leader,
    /// A dimension's text box, with what it says: what typing replaces.
    DimText(String),
    /// A dimension's line or a witness line.
    DimLine,
    /// A text note.
    Text,
    /// A view's title.
    Title,
    /// An elevation key: its diamond (`None`) or the number of the view looking `Some(dir)`.
    Key(Option<i32>),
}

/// Something under the pointer.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    /// What of the model it is drawn from.
    pub of: Option<Ref>,
    /// The note's key, if it is a note.
    pub note: Option<String>,
    pub part: Part,
    /// How far the pointer is from it, in pixels (0 inside a box or an area).
    pub distance: f32,
    /// A note's box on screen (where a text field over a dimension goes).
    pub rect: Option<Rect>,
}

// ---------------------------------------------------------------------------------------------
// Model to screen

/// A view in a rect, with the paper scale: everything a layout needs.
#[derive(Clone, Copy)]
struct Map {
    rect: Rect,
    view: View2d,
    /// Pixels to a paper point.
    pt: f32,
}

impl Map {
    fn new(rect: Rect, view: &View2d, scale: f64) -> Self {
        Self {
            rect,
            view: *view,
            pt: view.px_per_pt(scale),
        }
    }

    fn at(&self, p: DVec2) -> Pos2 {
        self.view.to_screen(self.rect, p)
    }
}

// ---------------------------------------------------------------------------------------------
// Notes laid out

/// One piece of a note, in screen pixels.
#[derive(Clone, Debug)]
enum Prim {
    Line {
        pts: Vec<Pos2>,
        closed: bool,
        width: f32,
        color: Color32,
    },
    /// A convex area: a box, an arrowhead.
    Poly {
        pts: Vec<Pos2>,
        fill: Option<Color32>,
        width: f32,
        color: Color32,
    },
    Circle {
        c: Pos2,
        r: f32,
        fill: Option<Color32>,
        width: f32,
        color: Color32,
    },
    /// A line of text, the middle of its capitals' height at `at`.
    Text {
        at: Pos2,
        text: String,
        size: f32,
        /// 0 starts at `at`, 0.5 is centred on it, 1 ends at it.
        h: f32,
        /// Turned 90° counter-clockwise about `at`.
        upright: bool,
        /// A fraction in it is set small, as lengths are written.
        stacked: bool,
        color: Color32,
    },
}

/// A box of a note a pick can land in.
#[derive(Clone, Debug)]
struct Zone {
    rect: Rect,
    part: Part,
}

/// A note as what to draw and where it can be picked.
#[derive(Clone, Debug, Default)]
struct Laid {
    prims: Vec<Prim>,
    zones: Vec<Zone>,
    /// Lines a pick can land on.
    lines: Vec<([Pos2; 2], Part)>,
}

/// How wide `text` is at `size` pixels (its fraction set small, if `stacked`).
type Measure<'a> = &'a dyn Fn(&str, f32, bool) -> f32;

/// A text's width without a font to ask: near enough to pick a box by.
fn estimate_width(text: &str, size: f32, stacked: bool, fraction: f32) -> f32 {
    let runs = if stacked {
        pieces(text)
    } else {
        vec![(text, false)]
    };
    runs.iter()
        .map(|(s, small)| {
            let em: f32 = s
                .chars()
                .map(|c| match c {
                    ' ' => 0.25,
                    '.' | ',' | ':' | ';' | '\'' | '!' | '|' | 'i' | 'l' | 'I' | 'j' => 0.25,
                    '"' | '-' | '(' | ')' | '/' | 't' | 'f' | 'r' => 0.36,
                    '0'..='9' => 0.56,
                    'M' | 'W' | 'm' | 'w' | '@' => 0.85,
                    c if c.is_uppercase() => 0.64,
                    _ => 0.53,
                })
                .sum();
            em * size * if *small { fraction } else { 1.0 }
        })
        .sum()
}

/// A text as runs, the digits of a fraction (`1/2` after a space or at the start, as lengths
/// are written) marked small: `34 1/2"` is `34 `, small `1`, `/`, small `2`, `"`.
fn pieces(text: &str) -> Vec<(&str, bool)> {
    let bytes = text.as_bytes();
    let digits = |from: usize| {
        let mut i = from;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        i
    };
    let mut out = Vec::new();
    let mut plain = 0;
    let mut i = 0;
    while i < bytes.len() {
        let starts = i == 0 || bytes[i - 1] == b' ' || bytes[i - 1] == b'-';
        if starts && bytes[i].is_ascii_digit() {
            let n_end = digits(i);
            if n_end < bytes.len() && bytes[n_end] == b'/' {
                let d_end = digits(n_end + 1);
                let closed = d_end == bytes.len() || !bytes[d_end].is_ascii_alphanumeric();
                if d_end > n_end + 1 && closed {
                    if plain < i {
                        out.push((&text[plain..i], false));
                    }
                    out.push((&text[i..n_end], true));
                    out.push((&text[n_end..=n_end], false));
                    out.push((&text[n_end + 1..d_end], true));
                    plain = d_end;
                    i = d_end;
                    continue;
                }
            }
            i = n_end.max(i + 1);
            continue;
        }
        // Step a whole character.
        i += 1;
        while i < bytes.len() && !text.is_char_boundary(i) {
            i += 1;
        }
    }
    if plain < bytes.len() {
        out.push((&text[plain..], false));
    }
    out
}

fn rect_pts(r: Rect) -> Vec<Pos2> {
    vec![
        r.left_top(),
        r.right_top(),
        r.right_bottom(),
        r.left_bottom(),
    ]
}

/// Where the line from a box's middle to `to` leaves the box (`None` if `to` is inside it).
fn box_exit(r: Rect, to: Pos2) -> Option<Pos2> {
    if r.contains(to) {
        return None;
    }
    let c = r.center();
    let d = to - c;
    let tx = if d.x.abs() > 1e-6 {
        (r.width() * 0.5) / d.x.abs()
    } else {
        f32::INFINITY
    };
    let ty = if d.y.abs() > 1e-6 {
        (r.height() * 0.5) / d.y.abs()
    } else {
        f32::INFINITY
    };
    let t = tx.min(ty);
    t.is_finite().then(|| c + d * t)
}

/// A point turned 90° counter-clockwise (as seen) about `pivot`.
fn turn(pivot: Pos2, p: Pos2) -> Pos2 {
    let d = p - pivot;
    pivot + Vec2::new(d.y, -d.x)
}

fn turn_rect(pivot: Pos2, r: Rect) -> Rect {
    Rect::from_two_pos(turn(pivot, r.min), turn(pivot, r.max))
}

/// A note as lines, boxes and text on screen. Placed as `rooms_draw::sheet` places them on
/// paper: a text's and a tag's `at` is the middle of its height; a dimension's box sits on
/// its line, or beside it where the line is too short to hold it; a title hangs below `at`,
/// the left end of the view's floor line.
fn layout_note(note: &Note, map: &Map, s: &Style, measure: Measure<'_>) -> Laid {
    let pt = map.pt;
    let px = |v: f64| v as f32 * pt;
    let note_pen = (px(s.note.width), tone(s.note.color));
    let ink = tone(s.ink);
    let mut laid = Laid::default();
    let text_prim = |at: Pos2, text: &str, size: f32, h: f32, stacked: bool| Prim::Text {
        at,
        text: text.to_owned(),
        size,
        h,
        upright: false,
        stacked,
        color: ink,
    };
    let paper_box = |rect: Rect| Prim::Poly {
        pts: rect_pts(rect),
        fill: Some(PAPER),
        width: note_pen.0,
        color: note_pen.1,
    };
    let arrow = |tip: Pos2, dir: Vec2| {
        let back = tip - dir * px(s.arrow_length);
        let side = Vec2::new(-dir.y, dir.x) * (px(s.arrow_width) * 0.5);
        Prim::Poly {
            pts: vec![tip, back + side, back - side],
            fill: Some(ink),
            width: 0.0,
            color: ink,
        }
    };
    let leading = |size: f32| size * s.line_spacing as f32;
    match note {
        Note::Text {
            at,
            text,
            look,
            anchor,
            frame,
            upright,
        } => {
            if !at.is_finite() || text.trim().is_empty() {
                return laid;
            }
            let at = map.at(*at);
            let size = px(s.text(*look).size);
            let lines: Vec<&str> = text.lines().collect();
            let w = lines
                .iter()
                .map(|l| measure(l, size, false))
                .fold(0.0_f32, f32::max);
            let h = match anchor {
                Anchor::Start => 0.0,
                Anchor::Middle => 0.5,
                Anchor::End => 1.0,
            };
            let more = lines.len() as f32 - 1.0;
            let middle = Pos2::new(at.x - h * w + w * 0.5, at.y);
            let half_h = (size + more * leading(size)) * 0.5;
            let mut zone = Rect::from_center_size(middle, Vec2::new(w, 2.0 * half_h));
            match frame {
                Frame::None => {}
                Frame::Box => {
                    zone = zone.expand2(Vec2::new(px(s.tag_pad_x), px(s.tag_pad_y)));
                    laid.prims.push(paper_box(zone));
                }
                Frame::Circle => {
                    let r = (px(s.bubble) * 0.5).max(w * 0.5 + px(s.tag_pad_x));
                    zone = Rect::from_center_size(middle, Vec2::splat(2.0 * r));
                    laid.prims.push(Prim::Circle {
                        c: middle,
                        r,
                        fill: Some(PAPER),
                        width: px(s.title_pen.width),
                        color: tone(s.title_pen.color),
                    });
                }
            }
            for (i, line) in lines.iter().enumerate() {
                let y = at.y + (i as f32 - more * 0.5) * leading(size);
                laid.prims
                    .push(text_prim(Pos2::new(at.x, y), line, size, h, false));
            }
            if *upright {
                for p in &mut laid.prims {
                    match p {
                        Prim::Line { pts, .. } | Prim::Poly { pts, .. } => {
                            pts.iter_mut().for_each(|q| *q = turn(at, *q));
                        }
                        Prim::Circle { c, .. } => *c = turn(at, *c),
                        Prim::Text { at: t, upright, .. } => {
                            *t = turn(at, *t);
                            *upright = true;
                        }
                    }
                }
                zone = turn_rect(at, zone);
            }
            laid.zones.push(Zone {
                rect: zone,
                part: Part::Text,
            });
        }
        Note::Tag { at, to, text } => {
            if !at.is_finite() {
                return laid;
            }
            let c = map.at(*at);
            let size = px(s.note_text.size);
            let lines: Vec<&str> = text.lines().collect();
            let lines = if lines.is_empty() { vec![""] } else { lines };
            let w = lines
                .iter()
                .map(|l| measure(l, size, false))
                .fold(0.0_f32, f32::max);
            let more = lines.len() as f32 - 1.0;
            let rect = Rect::from_center_size(
                c,
                Vec2::new(
                    w + 2.0 * px(s.tag_pad_x),
                    size + more * leading(size) + 2.0 * px(s.tag_pad_y),
                ),
            );
            if let Some(to) = to.filter(|t| t.is_finite()) {
                let to = map.at(to);
                if let Some(from) = box_exit(rect, to) {
                    let d = to - from;
                    let len = d.length();
                    if len > 1e-3 {
                        let dir = d / len;
                        // The line stops inside the head, so the tip stays sharp.
                        let stop = to - dir * (px(s.arrow_length) * 0.5).min(len);
                        laid.prims.push(Prim::Line {
                            pts: vec![from, stop],
                            closed: false,
                            width: note_pen.0,
                            color: note_pen.1,
                        });
                        laid.prims.push(arrow(to, dir));
                        laid.lines.push(([from, to], Part::Leader));
                    }
                }
            }
            laid.prims.push(paper_box(rect));
            for (i, line) in lines.iter().enumerate() {
                let y = c.y + (i as f32 - more * 0.5) * leading(size);
                laid.prims
                    .push(text_prim(Pos2::new(c.x, y), line, size, 0.5, false));
            }
            laid.zones.push(Zone {
                rect,
                part: Part::Tag,
            });
        }
        Note::Dim {
            a,
            b,
            offset,
            text,
            note,
            ..
        } => {
            let along = *b - *a;
            let len = along.length();
            if !(a.is_finite() && b.is_finite() && offset.is_finite()) || len < 1e-9 {
                return laid;
            }
            let left = DVec2::new(-along.y, along.x) / len;
            let (a_s, b_s) = (map.at(*a), map.at(*b));
            let (da, db) = (map.at(*a + left * *offset), map.at(*b + left * *offset));
            let d = db - da;
            let l = d.length();
            if l < 1e-3 {
                return laid;
            }
            let dir = d / l;
            // Away from what is measured: the side the line was set off to.
            let left_s = Vec2::new(dir.y, -dir.x);
            let away = if *offset < 0.0 { -left_s } else { left_s };
            let line = |laid: &mut Laid, from: Pos2, to: Pos2| {
                laid.prims.push(Prim::Line {
                    pts: vec![from, to],
                    closed: false,
                    width: note_pen.0,
                    color: note_pen.1,
                });
                laid.lines.push(([from, to], Part::DimLine));
            };
            // Witness lines, from the thing to a little past the dimension line.
            if (da - a_s).length() > 0.25 {
                let past = away * px(s.witness_past);
                line(&mut laid, a_s, da + past);
                line(&mut laid, b_s, db + past);
            }
            let size = px(s.note_text.size);
            // The value (its fraction stacked), then the second line.
            let lines: Vec<(&str, bool)> = [(text.trim(), true), (note.trim(), false)]
                .into_iter()
                .filter(|(t, _)| !t.is_empty())
                .collect();
            let w = lines
                .iter()
                .map(|(t, st)| measure(t, size, *st))
                .fold(0.0_f32, f32::max);
            let more = lines.len().saturating_sub(1) as f32;
            let half = Vec2::new(
                w * 0.5 + px(s.dim_pad_x),
                size * 0.5 + px(s.dim_pad_y) + more * leading(size) * 0.5,
            );
            let head = px(s.arrow_length);
            // Arrowheads point out to the witness lines; on a line too short for two they
            // sit outside and point in.
            if s.dim_end == DimEnd::Tick {
                // Ticks: the line runs past each, and a slash crosses it there.
                let past = dir * px(s.witness_past);
                line(&mut laid, da - past, db + past);
                let slash = (dir + left_s).normalized() * (px(s.tick) * 0.5);
                for end in [da, db] {
                    laid.prims.push(Prim::Line {
                        pts: vec![end - slash, end + slash],
                        closed: false,
                        width: note_pen.0,
                        color: note_pen.1,
                    });
                }
            } else if l >= 2.2 * head {
                line(&mut laid, da + dir * (head * 0.5), db - dir * (head * 0.5));
                laid.prims.push(arrow(da, -dir));
                laid.prims.push(arrow(db, dir));
            } else {
                line(&mut laid, da - dir * (2.0 * head), db + dir * (2.0 * head));
                laid.prims.push(arrow(da, dir));
                laid.prims.push(arrow(db, -dir));
            }
            if lines.is_empty() {
                return laid;
            }
            // The box along the line and across it: beside the line where it doesn't fit.
            let along_box = dir.x.abs() * half.x + dir.y.abs() * half.y;
            let across_box = left_s.x.abs() * half.x + left_s.y.abs() * half.y;
            let mut c = da + d * 0.5;
            if 2.0 * along_box + 2.0 * head > l + 1e-4 {
                c += away * (across_box + px(s.witness_past));
            }
            let rect = Rect::from_center_size(c, 2.0 * half);
            laid.prims.push(paper_box(rect));
            for (i, (t, stacked)) in lines.iter().enumerate() {
                let y = c.y + (i as f32 - more * 0.5) * leading(size);
                laid.prims
                    .push(text_prim(Pos2::new(c.x, y), t, size, 0.5, *stacked));
            }
            laid.zones.push(Zone {
                rect,
                part: Part::DimText(text.clone()),
            });
        }
        Note::Title {
            at,
            number,
            title,
            scale,
            width,
        } => {
            if !at.is_finite() {
                return laid;
            }
            let at_s = map.at(*at);
            let r = px(s.bubble) * 0.5;
            let rule_y = at_s.y + px(s.title_drop);
            let c = Pos2::new(at_s.x + r, rule_y);
            let size = px(s.title.size);
            let text_x = at_s.x + 2.0 * r + px(s.title_indent);
            let text_end = text_x + measure(title, size, false);
            // The rule: as wide as the view, or its usual length; and under all the title.
            let rule_end = if width.is_finite() && *width > 0.0 {
                map.at(*at + DVec2::new(*width, 0.0)).x
            } else {
                at_s.x + 2.0 * r + px(s.rule)
            }
            .max(text_end + px(s.title_indent) * 0.5);
            let (pen, grey) = (px(s.title_pen.width), tone(s.title_pen.color));
            laid.prims.push(Prim::Line {
                pts: vec![Pos2::new(c.x + r, rule_y), Pos2::new(rule_end, rule_y)],
                closed: false,
                width: pen,
                color: grey,
            });
            laid.prims.push(Prim::Circle {
                c,
                r,
                fill: Some(PAPER),
                width: pen,
                color: grey,
            });
            laid.prims.push(text_prim(c, number, size, 0.5, false));
            // Text is placed by the middle of its capitals: half a capital above the baseline.
            let cap = s.cap_height as f32;
            let title_mid = rule_y - px(s.title_lift) - size * cap * 0.5;
            laid.prims.push(text_prim(
                Pos2::new(text_x, title_mid),
                title,
                size,
                0.0,
                false,
            ));
            let mut bottom = c.y + r;
            if !scale.trim().is_empty() {
                let small = px(s.scale_text.size);
                let base = rule_y + px(s.scale_drop);
                let mid = Pos2::new(text_x, base - small * cap * 0.5);
                laid.prims.push(text_prim(mid, scale, small, 0.0, false));
                bottom = bottom.max(base + small * 0.25);
            }
            let top = (c.y - r).min(rule_y - px(s.title_lift) - size);
            laid.zones.push(Zone {
                rect: Rect::from_min_max(Pos2::new(at_s.x, top), Pos2::new(text_end, bottom)),
                part: Part::Title,
            });
        }
        Note::Key { at, looks, sheet } => {
            if !at.is_finite() {
                return laid;
            }
            let c = map.at(*at);
            let half = px(s.key_diamond) * 0.5;
            let (pen, grey) = (px(s.key_pen.width), tone(s.key_pen.color));
            let diamond = vec![
                c + Vec2::new(0.0, -half),
                c + Vec2::new(half, 0.0),
                c + Vec2::new(0.0, half),
                c + Vec2::new(-half, 0.0),
            ];
            // Only the circle knocks out the plan behind: the diamond is an outline.
            laid.prims.push(Prim::Poly {
                pts: diamond,
                fill: None,
                width: pen,
                color: grey,
            });
            laid.prims.push(Prim::Circle {
                c,
                r: px(s.key_circle) * 0.5,
                fill: Some(PAPER),
                width: pen,
                color: grey,
            });
            if !sheet.is_empty() {
                laid.prims
                    .push(text_prim(c, sheet, px(s.key_sheet_text.size), 0.5, false));
            }
            // Each number's own box before the diamond's, so it is found first.
            let size = px(s.key_number_text.size);
            for (dir, number) in looks {
                let a = f64::from(*dir).to_radians();
                let p = c + Vec2::new(a.cos() as f32, -a.sin() as f32) * px(s.key_number_out);
                laid.prims.push(text_prim(p, number, size, 0.5, false));
                let w = measure(number, size, false).max(size * 0.6);
                laid.zones.push(Zone {
                    rect: Rect::from_center_size(p, Vec2::new(w + 4.0, leading(size))),
                    part: Part::Key(Some(*dir)),
                });
            }
            laid.zones.push(Zone {
                rect: Rect::from_center_size(c, Vec2::splat(2.0 * half)),
                part: Part::Key(None),
            });
        }
    }
    laid
}

/// What a drawing covers with its notes drawn at the sheet scale `scale`, in the drawing's
/// own inches: notes are sized on paper, so on a sheet zoomed they cover the same of the
/// model at any zoom. `None` when nothing in it has a place.
pub fn bounds_with_notes(drawing: &Drawing, style: &Style, scale: f64) -> Option<(DVec2, DVec2)> {
    // A pixel to the inch about the origin: screen positions are model positions, y turned over.
    let view = View2d {
        center: DVec2::ZERO,
        px_per_inch: 1.0,
    };
    let map = Map::new(Rect::from_center_size(Pos2::ZERO, Vec2::ZERO), &view, scale);
    let fraction = style.fraction as f32;
    let estimate =
        |text: &str, size: f32, stacked: bool| estimate_width(text, size, stacked, fraction);
    let mut min = DVec2::splat(f64::INFINITY);
    let mut max = DVec2::splat(f64::NEG_INFINITY);
    let mut add = |p: DVec2| {
        if p.is_finite() {
            min = min.min(p);
            max = max.max(p);
        }
    };
    if drawing.min.is_finite() && drawing.max.is_finite() && drawing.min.cmple(drawing.max).all() {
        add(drawing.min);
        add(drawing.max);
    } else {
        for p in drawing.shapes.iter().flat_map(|s| s.rings.iter().flatten()) {
            add(*p);
        }
    }
    for noted in &drawing.notes {
        let laid = layout_note(&noted.note, &map, style, &estimate);
        let mut screen = Rect::NOTHING;
        for prim in &laid.prims {
            match prim {
                Prim::Line { pts, .. } | Prim::Poly { pts, .. } => {
                    pts.iter().for_each(|p| screen.extend_with(*p));
                }
                Prim::Circle { c, r, .. } => {
                    screen = screen.union(Rect::from_center_size(*c, Vec2::splat(2.0 * r)));
                }
                Prim::Text {
                    at,
                    text,
                    size,
                    h,
                    upright,
                    stacked,
                    ..
                } => {
                    let w = estimate(text, *size, *stacked);
                    let flat = Rect::from_min_max(
                        Pos2::new(at.x - h * w, at.y - size * 0.5),
                        Pos2::new(at.x + (1.0 - h) * w, at.y + size * 0.5),
                    );
                    screen = screen.union(if *upright { turn_rect(*at, flat) } else { flat });
                }
            }
        }
        for zone in &laid.zones {
            screen = screen.union(zone.rect);
        }
        if screen.is_finite() && screen.min.x <= screen.max.x {
            add(DVec2::new(
                f64::from(screen.min.x),
                -f64::from(screen.max.y),
            ));
            add(DVec2::new(
                f64::from(screen.max.x),
                -f64::from(screen.min.y),
            ));
        }
    }
    (min.x <= max.x && min.y <= max.y).then_some((min, max))
}

// ---------------------------------------------------------------------------------------------
// Painting

/// Fill the canvas with paper.
pub fn paint_paper(painter: &egui::Painter, rect: Rect) {
    painter.rect_filled(rect, 0.0, PAPER);
}

/// The grid's lines: a little darker than the paper.
pub const GRID: Color32 = Color32::from_rgb(236, 232, 223);

/// A faint grid of one-foot squares over the paper (lines through the model's origin), drawn
/// before the drawing. Zoomed out until the squares are too small to read it fades away.
pub fn paint_grid(painter: &egui::Painter, rect: Rect, view: &View2d) {
    const FOOT: f64 = 12.0;
    let spacing = (view.zoom() * FOOT) as f32;
    if !(view.center.is_finite() && rect.is_finite() && rect.is_positive()) || spacing < 6.0 {
        return;
    }
    let painter = painter.with_clip_rect(rect.intersect(painter.clip_rect()));
    let ppp = painter.pixels_per_point().max(0.1);
    // Fading in between 6 and 14 pixels a foot.
    let color = mix(PAPER, GRID, ((spacing - 6.0) / 8.0).clamp(0.0, 1.0));
    let stroke = Stroke::new(1.0 / ppp, color);
    let (lo, hi) = (
        view.to_model(rect, rect.left_bottom()),
        view.to_model(rect, rect.right_top()),
    );
    let mut out = Vec::new();
    let mut k = (lo.x / FOOT).ceil();
    while k * FOOT <= hi.x {
        let x = snap(
            view.to_screen(rect, DVec2::new(k * FOOT, 0.0)),
            stroke.width,
            ppp,
        )
        .x;
        out.push(egui::Shape::line_segment(
            [Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())],
            stroke,
        ));
        k += 1.0;
    }
    let mut k = (lo.y / FOOT).ceil();
    while k * FOOT <= hi.y {
        let y = snap(
            view.to_screen(rect, DVec2::new(0.0, k * FOOT)),
            stroke.width,
            ppp,
        )
        .y;
        out.push(egui::Shape::line_segment(
            [Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)],
            stroke,
        ));
        k += 1.0;
    }
    painter.extend(out);
}

/// How a pen of `width` pixels draws: never thinner than a pixel; a pen that would be is drawn
/// a pixel wide and lighter, so fine lines still read as finer than heavy ones.
fn screen_pen(width: f32, color: Color32, ppp: f32) -> Stroke {
    let px = width * ppp;
    let whole = px.round().max(1.0);
    let ink = if px < 1.0 { px.max(0.6) } else { 1.0 };
    Stroke::new(whole / ppp, mix(PAPER, color, ink))
}

fn mix(from: Color32, to: Color32, t: f32) -> Color32 {
    let m = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * t).round() as u8;
    Color32::from_rgb(
        m(from.r(), to.r()),
        m(from.g(), to.g()),
        m(from.b(), to.b()),
    )
}

/// A point moved (by under a pixel) to where a line of `stroke` through it covers whole
/// pixels: square lines draw crisp.
fn snap(p: Pos2, stroke_width: f32, ppp: f32) -> Pos2 {
    let odd = ((stroke_width * ppp).round() as i64) % 2 != 0;
    let f = |v: f32| {
        let px = v * ppp;
        let s = if odd {
            (px - 0.5).round() + 0.5
        } else {
            px.round()
        };
        s / ppp
    };
    Pos2::new(f(p.x), f(p.y))
}

fn tone(hex: &str) -> Color32 {
    let h = hex.trim_start_matches('#');
    let byte = |i: usize| h.get(i..i + 2).and_then(|s| u8::from_str_radix(s, 16).ok());
    match (h.len(), byte(0), byte(2), byte(4)) {
        (6, Some(r), Some(g), Some(b)) => Color32::from_rgb(r, g, b),
        _ => Color32::from_gray(200),
    }
}

fn is_convex(pts: &[Pos2]) -> bool {
    let n = pts.len();
    if n < 3 {
        return false;
    }
    let mut sign = 0.0_f32;
    for i in 0..n {
        let (a, b, c) = (pts[i], pts[(i + 1) % n], pts[(i + 2) % n]);
        let cross = (b.x - a.x) * (c.y - b.y) - (b.y - a.y) * (c.x - b.x);
        if cross.abs() > 1e-6 {
            if sign != 0.0 && cross.signum() != sign {
                return false;
            }
            sign = cross.signum();
        }
    }
    sign != 0.0
}

/// An area (its outline, then its holes) as triangles. Concave outlines and holes go through
/// lyon; a lone convex ring is a fan.
fn fill_mesh(rings: &[Vec<Pos2>], color: Color32) -> Option<egui::Mesh> {
    let mut mesh = egui::Mesh::default();
    let rings: Vec<&Vec<Pos2>> = rings.iter().filter(|r| r.len() >= 3).collect();
    if rings.is_empty() {
        return None;
    }
    if rings.len() == 1 && is_convex(rings[0]) {
        for p in rings[0] {
            mesh.colored_vertex(*p, color);
        }
        for i in 1..rings[0].len() as u32 - 1 {
            mesh.add_triangle(0, i, i + 1);
        }
        return Some(mesh);
    }
    use lyon_tessellation::math::{Point, point};
    use lyon_tessellation::path::Path;
    use lyon_tessellation::{
        BuffersBuilder, FillOptions, FillRule, FillTessellator, FillVertex, VertexBuffers,
    };
    let mut builder = Path::builder();
    for ring in rings {
        if ring.iter().any(|p| !(p.x.is_finite() && p.y.is_finite())) {
            return None;
        }
        builder.begin(point(ring[0].x, ring[0].y));
        for p in &ring[1..] {
            builder.line_to(point(p.x, p.y));
        }
        builder.close();
    }
    let path = builder.build();
    let mut buffers: VertexBuffers<Point, u32> = VertexBuffers::new();
    FillTessellator::new()
        .tessellate_path(
            &path,
            &FillOptions::default()
                .with_fill_rule(FillRule::EvenOdd)
                .with_tolerance(0.05),
            &mut BuffersBuilder::new(&mut buffers, |v: FillVertex<'_>| v.position()),
        )
        .ok()?;
    for v in &buffers.vertices {
        mesh.colored_vertex(Pos2::new(v.x, v.y), color);
    }
    mesh.indices = buffers.indices;
    Some(mesh)
}

/// Draw `drawing` in `rect` (clipped to it). `scale` is the sheet scale its notes are sized
/// for; what `marks` names draws in the accent colour. The paper itself is [`paint_paper`].
pub fn paint(
    painter: &egui::Painter,
    rect: Rect,
    view: &View2d,
    drawing: &Drawing,
    style: &Style,
    scale: f64,
    marks: &Marks,
) {
    let painter = painter.with_clip_rect(rect.intersect(painter.clip_rect()));
    let clip = painter.clip_rect().expand(8.0);
    let ppp = painter.pixels_per_point().max(0.1);
    let map = Map::new(rect, view, scale);
    let mut out: Vec<egui::Shape> = Vec::new();
    // Outlines of what is marked go over every shape, so a paper fill can't hide them.
    let mut over: Vec<egui::Shape> = Vec::new();

    for shape in &drawing.shapes {
        let pen = shape.pen.map(|p| {
            let look = style.pen(p);
            // A hidden line is dashed whatever the style says of it.
            let dash = look.dash.or((p == Pen::Hidden).then_some([2.8, 2.8]));
            (
                dash,
                screen_pen(look.width as f32 * map.pt, tone(look.color), ppp),
            )
        });
        let width = pen.map_or(1.0 / ppp, |(_, s)| s.width);
        // A fill with no pen ends on pixel edges, not through their middles.
        let snap_width = pen.map_or(0.0, |(_, s)| s.width);
        let rings: Vec<Vec<Pos2>> = shape
            .rings
            .iter()
            .map(|r| {
                r.iter()
                    .filter(|p| p.is_finite())
                    .map(|p| snap(map.at(*p), snap_width, ppp))
                    .collect()
            })
            .collect();
        let mut bounds = Rect::NOTHING;
        for p in rings.iter().flatten() {
            bounds.extend_with(*p);
        }
        if !bounds.intersects(clip) {
            continue;
        }
        let mark = marks.of_ref(shape.of.as_ref());
        if shape.closed {
            let fill = match &shape.fill {
                Fill::None => None,
                Fill::Paper => Some(PAPER),
                // A tone that is the sheet's paper is the canvas's paper here.
                Fill::Tone(hex) if hex.eq_ignore_ascii_case(style.paper) => Some(PAPER),
                Fill::Tone(hex) => Some(tone(hex)),
            };
            if let Some(color) = fill {
                let color = if mark == Mark::Selected {
                    mix(color, ACCENT, 0.14)
                } else {
                    color
                };
                if let Some(mesh) = fill_mesh(&rings, color) {
                    out.push(egui::Shape::mesh(mesh));
                }
            }
        }
        if let Some((dash, stroke)) = pen {
            let dash = dash.map(|d| [d[0] as f32 * map.pt, d[1] as f32 * map.pt]);
            for ring in &rings {
                stroke_ring(ring, shape.closed, dash, stroke, clip, &mut out);
            }
        }
        // A pattern's joints don't light up with their band: its outline does.
        if mark != Mark::None && shape.pen != Some(Pen::Joint) {
            let w: f32 = if mark == Mark::Selected { 2.0 } else { 1.5 };
            let stroke = Stroke::new(w.max(width), ACCENT);
            for ring in &rings {
                stroke_ring(ring, shape.closed, None, stroke, clip, &mut over);
            }
        }
    }
    painter.extend(out);
    painter.extend(over);

    let fraction = style.fraction as f32;
    let cap = style.cap_height as f32;
    // The width at the size asked for, whatever size the glyphs were made at.
    let measure = |text: &str, size: f32, stacked: bool| {
        let (galley, set) = text_galley(&painter, text, size, stacked, fraction, Color32::BLACK);
        galley.size().x * size / set
    };
    let estimate =
        |text: &str, size: f32, stacked: bool| estimate_width(text, size, stacked, fraction);
    for noted in &drawing.notes {
        // Off the canvas by a guess of its size (with room for the guess to be wrong): not
        // worth setting its text to find out exactly.
        let rough = laid_bounds(&layout_note(&noted.note, &map, style, &estimate));
        let slack = 0.3 * rough.width().max(rough.height()) + 8.0;
        if !(rough.is_finite() && rough.expand(slack).intersects(clip)) {
            continue;
        }
        let laid = layout_note(&noted.note, &map, style, &measure);
        let mark = marks.of_note(&noted.key, noted.of.as_ref());
        for prim in &laid.prims {
            paint_prim(&painter, prim, mark, clip, ppp, fraction, cap);
        }
    }
}

/// What a laid-out note covers on screen: its boxes and its lines.
fn laid_bounds(laid: &Laid) -> Rect {
    let mut r = laid
        .zones
        .iter()
        .fold(Rect::NOTHING, |r, z| r.union(z.rect));
    for (l, _) in &laid.lines {
        r.extend_with(l[0]);
        r.extend_with(l[1]);
    }
    for prim in &laid.prims {
        match prim {
            Prim::Line { pts, .. } | Prim::Poly { pts, .. } => {
                pts.iter().for_each(|p| r.extend_with(*p));
            }
            Prim::Circle { c, r: radius, .. } => {
                r = r.union(Rect::from_center_size(*c, Vec2::splat(2.0 * radius)));
            }
            Prim::Text { .. } => {}
        }
    }
    r
}

/// The part of segment `a`-`b` inside `clip`, as the two fractions of the way along it.
fn clip_segment(a: Pos2, b: Pos2, clip: Rect) -> Option<(f32, f32)> {
    let d = b - a;
    let (mut t0, mut t1) = (0.0_f32, 1.0_f32);
    for (p, q) in [
        (-d.x, a.x - clip.min.x),
        (d.x, clip.max.x - a.x),
        (-d.y, a.y - clip.min.y),
        (d.y, clip.max.y - a.y),
    ] {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
        } else {
            let t = q / p;
            if p < 0.0 {
                t0 = t0.max(t);
            } else {
                t1 = t1.min(t);
            }
        }
    }
    (t0 <= t1 && t0.is_finite() && t1.is_finite()).then_some((t0, t1))
}

/// A path as dashes, only those in `clip`: the pattern runs on round corners and stays where
/// it is on the line as the view moves, and a line running far off the canvas costs nothing.
fn dashes(
    path: &[Pos2],
    dash: f32,
    gap: f32,
    clip: Rect,
    stroke: Stroke,
    out: &mut Vec<egui::Shape>,
) {
    let period = f64::from(dash + gap);
    if !(period.is_finite() && period > 0.5 && dash > 0.0) {
        return;
    }
    let dash = f64::from(dash);
    let mut run = 0.0_f64;
    for w in path.windows(2) {
        let (a, b) = (w[0], w[1]);
        let len = f64::from((b - a).length());
        if !len.is_finite() {
            return;
        }
        if len > 0.0
            && let Some((t0, t1)) = clip_segment(a, b, clip)
        {
            let (from, to) = (run + f64::from(t0) * len, run + f64::from(t1) * len);
            let mut k = (from / period).floor();
            while k * period < to {
                let s = (k * period).max(run);
                let e = (k * period + dash).min(run + len);
                if e > s && e >= from {
                    // In f64: far off the canvas an f32 has no fractions of a pixel left.
                    let at = |d: f64| {
                        let t = (d - run) / len;
                        Pos2::new(
                            (f64::from(a.x) + f64::from(b.x - a.x) * t) as f32,
                            (f64::from(a.y) + f64::from(b.y - a.y) * t) as f32,
                        )
                    };
                    out.push(egui::Shape::line_segment([at(s), at(e)], stroke));
                }
                k += 1.0;
            }
        }
        run += len;
    }
}

fn stroke_ring(
    ring: &[Pos2],
    closed: bool,
    dash: Option<[f32; 2]>,
    stroke: Stroke,
    clip: Rect,
    out: &mut Vec<egui::Shape>,
) {
    if ring.len() < 2 {
        return;
    }
    if let Some([dash, gap]) = dash {
        let mut path = ring.to_vec();
        if closed {
            path.push(ring[0]);
        }
        // Never so short on screen that the dashes close up.
        let (dash, gap) = (dash.max(3.0), gap.max(2.0));
        dashes(&path, dash, gap, clip, stroke, out);
    } else if closed && ring.len() > 2 {
        out.push(egui::Shape::closed_line(ring.to_vec(), stroke));
    } else if ring.len() == 2 {
        out.push(egui::Shape::line_segment([ring[0], ring[1]], stroke));
    } else {
        out.push(egui::Shape::line(ring.to_vec(), stroke));
    }
}

/// A text set as the office writes lengths: a fraction's digits small, the numerator high
/// and the denominator low.
fn text_galley(
    painter: &egui::Painter,
    text: &str,
    size: f32,
    stacked: bool,
    fraction: f32,
    color: Color32,
) -> (std::sync::Arc<egui::Galley>, f32) {
    use egui::text::{LayoutJob, TextFormat};
    let size = font_size(size);
    let mut job = LayoutJob::default();
    let runs = if stacked {
        pieces(text)
    } else {
        vec![(text, false)]
    };
    let mut small_seen = 0;
    for (run, small) in runs {
        let mut format = TextFormat {
            font_id: egui::FontId::proportional(if small { size * fraction } else { size }),
            color,
            ..Default::default()
        };
        if small {
            format.valign = if small_seen % 2 == 0 {
                egui::Align::TOP
            } else {
                egui::Align::BOTTOM
            };
            small_seen += 1;
        }
        job.append(run, 0.0, format);
    }
    job.wrap.max_width = f32::INFINITY;
    (painter.layout_job(job), size)
}

/// Text is never set larger than this many points on screen: a glyph is a picture in the
/// font atlas, and one as big as the window costs seconds to make (and past the atlas's
/// width cannot be made at all). Zoomed in further, text stays this size in its box.
pub const MAX_TEXT: f32 = 160.0;

/// The size a text of `size` is set at: in steps, so a zoom does not fill the font atlas with
/// a new set of glyphs every frame, and no larger than [`MAX_TEXT`].
fn font_size(size: f32) -> f32 {
    if !size.is_finite() {
        return 1.0;
    }
    let step = if size < 32.0 { 0.25 } else { 1.0 };
    ((size / step).round() * step).clamp(0.25, MAX_TEXT)
}

fn paint_prim(
    painter: &egui::Painter,
    prim: &Prim,
    mark: Mark,
    clip: Rect,
    ppp: f32,
    fraction: f32,
    cap: f32,
) {
    let marked = mark != Mark::None;
    let ink = |c: Color32| if marked { ACCENT } else { c };
    let pen = |width: f32, color: Color32| {
        if marked {
            let s = screen_pen(width, ACCENT, ppp);
            Stroke::new(s.width, ACCENT)
        } else {
            screen_pen(width, color, ppp)
        }
    };
    match prim {
        Prim::Line {
            pts,
            closed,
            width,
            color,
        } => {
            let stroke = pen(*width, *color);
            let pts: Vec<Pos2> = pts.iter().map(|p| snap(*p, stroke.width, ppp)).collect();
            if *closed {
                painter.add(egui::Shape::closed_line(pts, stroke));
            } else {
                painter.add(egui::Shape::line(pts, stroke));
            }
        }
        Prim::Poly {
            pts,
            fill,
            width,
            color,
        } => {
            let fill = fill.unwrap_or(Color32::TRANSPARENT);
            if *width > 0.0 {
                let stroke = pen(*width, *color);
                let pts: Vec<Pos2> = pts.iter().map(|p| snap(*p, stroke.width, ppp)).collect();
                painter.add(egui::Shape::convex_polygon(pts, fill, stroke));
            } else {
                // An arrowhead: solid, no outline.
                painter.add(egui::Shape::convex_polygon(
                    pts.clone(),
                    ink(fill),
                    Stroke::NONE,
                ));
            }
        }
        Prim::Circle {
            c,
            r,
            fill,
            width,
            color,
        } => {
            let stroke = pen(*width, *color);
            match fill {
                Some(f) => painter.circle(*c, *r, *f, stroke),
                None => painter.circle_stroke(*c, *r, stroke),
            };
        }
        Prim::Text {
            at,
            text,
            size,
            h,
            upright,
            stacked,
            color,
        } => {
            // Too small to read: nothing but grey noise.
            if *size * ppp < 2.5 || text.is_empty() {
                return;
            }
            // Nowhere near the canvas: its glyphs need not be made.
            let reach = *size * (text.chars().count() as f32 + 1.0);
            if !(at.x.is_finite() && at.y.is_finite())
                || !Rect::from_center_size(*at, Vec2::splat(2.0 * reach)).intersects(clip)
            {
                return;
            }
            let (galley, set) = text_galley(painter, text, *size, *stacked, fraction, ink(*color));
            let w = galley.size().x;
            let ascent = galley
                .rows
                .first()
                .and_then(|r| r.glyphs.iter().map(|g| g.font_ascent).reduce(f32::max))
                .unwrap_or(set * 0.8);
            // From the galley's top down to the middle of the capitals.
            let up = ascent - set * cap * 0.5;
            let corner = Pos2::new(at.x - h * w, at.y - up);
            if *upright {
                let shape = egui::epaint::TextShape::new(turn(*at, corner), galley, ink(*color))
                    .with_angle(-std::f32::consts::FRAC_PI_2);
                painter.add(shape);
            } else {
                let px = |v: f32| (v * ppp).round() / ppp;
                painter.galley(Pos2::new(px(corner.x), px(corner.y)), galley, ink(*color));
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Picking

/// The nearest point of segment `a`-`b` to `p`.
fn nearest_on(a: DVec2, b: DVec2, p: DVec2) -> DVec2 {
    let d = b - a;
    let l2 = d.length_squared();
    if l2 < 1e-18 {
        return a;
    }
    a + d * ((p - a).dot(d) / l2).clamp(0.0, 1.0)
}

/// Whether `p` is inside an area (outline and holes, even-odd).
fn inside(rings: &[Vec<DVec2>], p: DVec2) -> bool {
    let mut odd = false;
    for ring in rings {
        let n = ring.len();
        if n < 3 {
            continue;
        }
        for i in 0..n {
            let (a, b) = (ring[i], ring[(i + 1) % n]);
            if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x) {
                odd = !odd;
            }
        }
    }
    odd
}

/// How far `p` is from the nearest edge of an area.
fn edge_distance(rings: &[Vec<DVec2>], p: DVec2) -> f64 {
    let mut best = f64::INFINITY;
    for ring in rings {
        let n = ring.len();
        for i in 0..n {
            best = best.min((nearest_on(ring[i], ring[(i + 1) % n], p) - p).length());
        }
    }
    best
}

fn screen_rings(shape: &Shape, rect: Rect, view: &View2d) -> Vec<Vec<DVec2>> {
    shape
        .rings
        .iter()
        .map(|r| {
            r.iter()
                .filter(|p| p.is_finite())
                .map(|p| view.screen_f64(rect, *p))
                .collect()
        })
        .collect()
}

/// What of `drawing` is under `pos`, nearest first: note boxes (a dimension's text, a tag, a
/// title) the pointer is in, the topmost first; then lines within [`LINE_REACH`] pixels,
/// the closest first (a line hidden by a filled area in front of it doesn't count, nor do
/// pattern joints); then the areas the pointer is in, front to back. Shapes that are `of`
/// nothing are not picked.
pub fn hit(
    rect: Rect,
    view: &View2d,
    drawing: &Drawing,
    style: &Style,
    scale: f64,
    pos: Pos2,
) -> Vec<Hit> {
    // Nothing is drawn outside the canvas, so nothing is found there.
    if !(pos.x.is_finite() && pos.y.is_finite() && rect.contains(pos)) {
        return Vec::new();
    }
    let map = Map::new(rect, view, scale);
    let fraction = style.fraction as f32;
    let estimate =
        |text: &str, size: f32, stacked: bool| estimate_width(text, size, stacked, fraction);
    let p = DVec2::new(f64::from(pos.x), f64::from(pos.y));
    let mut hits: Vec<Hit> = Vec::new();
    let mut lines: Vec<(f32, usize, Hit)> = Vec::new();

    let n_shapes = drawing.shapes.len();
    for (i, noted) in drawing.notes.iter().enumerate().rev() {
        let laid = layout_note(&noted.note, &map, style, &estimate);
        for zone in &laid.zones {
            if zone.rect.contains(pos) {
                hits.push(Hit {
                    of: noted.of.clone(),
                    note: Some(noted.key.clone()),
                    part: zone.part.clone(),
                    distance: 0.0,
                    rect: Some(zone.rect),
                });
            }
        }
        let text_box = laid.zones.last().map(|z| z.rect);
        for ([a, b], part) in &laid.lines {
            let a = DVec2::new(f64::from(a.x), f64::from(a.y));
            let b = DVec2::new(f64::from(b.x), f64::from(b.y));
            let d = (nearest_on(a, b, p) - p).length() as f32;
            if d <= LINE_REACH {
                let hit = Hit {
                    of: noted.of.clone(),
                    note: Some(noted.key.clone()),
                    part: part.clone(),
                    distance: d,
                    rect: text_box,
                };
                lines.push((d, n_shapes + i, hit));
            }
        }
    }

    let rings: Vec<Vec<Vec<DVec2>>> = drawing
        .shapes
        .iter()
        .map(|s| screen_rings(s, rect, view))
        .collect();
    let hides = |s: &Shape| s.closed && s.fill != Fill::None;
    for (i, shape) in drawing.shapes.iter().enumerate() {
        if shape.of.is_none() || shape.pen.is_none() || shape.pen == Some(Pen::Joint) {
            continue;
        }
        let mut best: Option<(f64, DVec2)> = None;
        for ring in &rings[i] {
            let n = ring.len();
            let segments = if shape.closed && n > 2 {
                n
            } else {
                n.saturating_sub(1)
            };
            for k in 0..segments {
                let q = nearest_on(ring[k], ring[(k + 1) % n], p);
                let d = (q - p).length();
                if best.is_none_or(|(b, _)| d < b) {
                    best = Some((d, q));
                }
            }
        }
        let Some((d, q)) = best else { continue };
        if d as f32 > LINE_REACH {
            continue;
        }
        // Well inside it: an edge two areas share is not hidden by the later of them.
        let hidden = (i + 1..n_shapes).any(|j| {
            hides(&drawing.shapes[j]) && inside(&rings[j], q) && edge_distance(&rings[j], q) > 0.5
        });
        if hidden {
            continue;
        }
        let hit = Hit {
            of: shape.of.clone(),
            note: None,
            part: Part::Line,
            distance: d as f32,
            rect: None,
        };
        lines.push((d as f32, i, hit));
    }
    // Closest first; of two as close, the one drawn later (in front).
    lines.sort_by(|a, b| a.0.total_cmp(&b.0).then(b.1.cmp(&a.1)));
    hits.extend(lines.into_iter().map(|(_, _, h)| h));

    for (i, shape) in drawing.shapes.iter().enumerate().rev() {
        if shape.closed && shape.of.is_some() && inside(&rings[i], p) {
            hits.push(Hit {
                of: shape.of.clone(),
                note: None,
                part: Part::Area,
                distance: 0.0,
                rect: None,
            });
        }
    }
    let mut seen: Vec<(Option<Ref>, Option<String>, Part)> = Vec::new();
    hits.retain(|h| {
        let key = (h.of.clone(), h.note.clone(), h.part.clone());
        if seen.contains(&key) {
            false
        } else {
            seen.push(key);
            true
        }
    });
    hits
}

#[cfg(test)]
#[path = "canvas_tests.rs"]
mod tests;
