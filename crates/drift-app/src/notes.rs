//! Drafting annotations on the canvas: notes and leaders, centre marks and centre lines, hole
//! and chamfer callouts, and ordinate dimensions. Their text and leaders are laid out in screen
//! space (like dimensions); centre marks and centre lines are world geometry drawn by the GPU.

use drift_core::note_runs::Span;
use drift_core::{
    Anchor, Annotation, AnnotationId, Attach, DVec2, Document, DraftStyle, Emphasis, EntityId,
    EntityKind, Leader, LeaderEnd, LeaderShape, LineKind, NoteFrame, NoteList, NoteStyle,
    OrdinateAxis, Shape, SketchItem, SpotKind, SpotValue, TextAlign,
};
use eframe::egui::{self, Color32, Pos2, Rect, Stroke, vec2};

use crate::annotations::{
    AnnoSpace, AnnotationColors, AnnotationState, DimStyle, PT_PER_MM, Pen, Sizing, Zoom,
};
use drift_edit::labels::{centre, line_ends};

/// Paper millimetres a centre line runs past its circle.
const CENTRE_OVERRUN_MM: f64 = 2.5;
/// Gap between a measured point and an ordinate's leader, in logical points. (The CAD export's
/// `ORDINATE_GAP` is it on paper.)
const ORDINATE_GAP: f32 = 4.0;

/// Text of an annotation and where it sits on screen.
#[derive(Clone, Debug)]
pub struct NoteText {
    pub text: String,
    pub center: Pos2,
    /// Rotation (screen, radians): ordinate X labels read vertically.
    pub angle: f32,
    pub rect: Rect,
    /// How it's set: size (logical points), weight and slant, the width it wraps to, and how
    /// its lines align.
    pub size: f32,
    pub bold: bool,
    pub italic: bool,
    pub wrap: f32,
    pub align: egui::Align,
    /// The heights of its first and last lines, and the first one's width (where leaders
    /// land).
    pub first_line: f32,
    pub last_line: f32,
    pub first_width: f32,
    /// Its font, if not the drawing's; its stretches, each set alike; how far its lines are
    /// apart, in the font's own spacing; and what its paragraphs have before them.
    pub font: Option<drift_core::TextFont>,
    pub spans: Vec<Span>,
    pub spacing: Option<f64>,
    pub list: NoteList,
    /// Half its box as it is before it is turned, with the room round it.
    pub half: egui::Vec2,
}

/// A note's text as it is set: all of it in one galley, from which each part is drawn, the caret
/// put and leaders landed.
pub struct NoteSet {
    pub galley: std::sync::Arc<egui::Galley>,
    /// From the text's middle to the galley's top left corner, before it is turned.
    pub origin: egui::Vec2,
    /// The box of the text and of what is before its paragraphs.
    pub size: egui::Vec2,
    indent: f32,
    /// What goes before each paragraph, by the row it is on, and how wide it is.
    markers: Vec<(usize, String, f32)>,
    /// From a row's top to its baseline.
    ascent: f32,
    /// The height of a line, as the font has it.
    line: f32,
}

/// A piece of one line of a note, all of it set alike.
#[derive(Clone, Debug)]
pub struct NotePiece {
    /// The start of its baseline, from the note's middle before it is turned.
    pub at: egui::Vec2,
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    /// It goes on from the piece before it.
    pub joined: bool,
    /// It is the first of its line (what is before a paragraph is, of that).
    pub starts: bool,
    /// It is underlined; and whether the line goes on from the piece before it, and on into the
    /// next (over the spaces between).
    pub underline: Option<[bool; 2]>,
}

/// From where to where along `text`, `wide` as it is set, a line under it goes ([`NotePiece`]).
pub fn underlined(text: &str, on: [bool; 2], wide: &dyn Fn(&str) -> f64) -> Option<[f64; 2]> {
    let from = if on[0] {
        0
    } else {
        text.len() - text.trim_start().len()
    };
    let to = if on[1] {
        text.len()
    } else {
        text.trim_end().len()
    };
    (from < to).then(|| [wide(&text[..from]), wide(&text[..to])])
}

impl NotePieces {
    /// Where each piece starts and its line under it, along its row from the note's middle: the
    /// pieces of a line follow each other as wide as they are drawn. `drawn` gives a piece as it
    /// is, and how much bigger it is to be. (The text is laid out small, its letters' places
    /// rounded, and drawn at any size.)
    pub fn placed(
        &self,
        drawn: &dyn Fn(&NotePiece) -> (std::sync::Arc<egui::Galley>, f32),
    ) -> Vec<(f32, Option<[f32; 2]>)> {
        let mut end = 0.0;
        let place = |p: &NotePiece| {
            let (galley, k) = drawn(p);
            let glyphs = galley.rows.first().map_or(&[][..], |r| &r.row.glyphs);
            let left = glyphs.first().map_or(0.0, |g| g.pos.x);
            // As far as the end of `t`, the start of its text.
            let wide = |t: &str| {
                let last = t.chars().count().min(glyphs.len()).checked_sub(1);
                let to = last.and_then(|k| glyphs.get(k));
                f64::from(to.map_or(0.0, |g| (g.pos.x + g.advance_width - left) * k))
            };
            let start = if p.joined { end } else { p.at.x };
            end = start + wide(&p.text) as f32;
            let line = p.underline.and_then(|on| underlined(&p.text, on, &wide));
            (start, line.map(|l| l.map(|x| start + x as f32)))
        };
        self.pieces.iter().map(place).collect()
    }
}

/// How text of a note in `font` (`None`: the drawing's) is set on the page: a font of its own with
/// no bold face is regular there, as it is on screen.
pub fn page_style(
    font: Option<&drift_core::TextFont>,
    bold: bool,
    italic: bool,
) -> drift_draft::page::TextStyle {
    drift_draft::page::TextStyle {
        bold: bold && font.is_none_or(crate::fonts::has_bold),
        italic,
        tracking: 0.0,
    }
}

/// Capital height over the size of `font` on the page.
pub fn page_cap(font: Option<&drift_core::TextFont>) -> f64 {
    font.map_or_else(
        drift_draft::font::cap_ratio,
        drift_draft::outline::cap_ratio_of,
    )
}

/// A note's text to be drawn a piece at a time.
pub struct NotePieces {
    pub pieces: Vec<NotePiece>,
    pub size: f32,
    pub font: Option<drift_core::TextFont>,
}

impl NotePiece {
    /// It set in `font` at `size`, and where its baseline starts in that.
    pub fn galley(
        &self,
        painter: &egui::Painter,
        of: &NotePieces,
        color: Color32,
    ) -> (std::sync::Arc<egui::Galley>, egui::Vec2) {
        let format = egui::TextFormat {
            font_id: crate::fonts::note_font(of.size, of.font.as_ref(), self.bold),
            color,
            italics: self.italic,
            ..Default::default()
        };
        let job = egui::text::LayoutJob::single_section(self.text.clone(), format);
        let galley = painter.layout_job(job);
        let base = galley.rows.first().map_or(egui::Vec2::ZERO, |r| {
            let first = r
                .row
                .glyphs
                .first()
                .map_or(egui::Vec2::ZERO, |g| g.pos.to_vec2());
            r.pos.to_vec2() + first
        });
        (galley, base)
    }
}

/// How far under its baseline a line under text is, over the text's size.
pub const UNDERLINE: f32 = 0.12;

/// Room round a text's own box in its bounds: beside it, and over and under it.
const TEXT_ROOM: egui::Vec2 = vec2(3.0, 1.0);
/// Room between a text's bounds and its frame.
pub(crate) const FRAME_ROOM: f32 = 2.0;

impl NoteText {
    /// Whether all of it is set alike and there is nothing before its lines or under them: it is
    /// drawn as the one text it is.
    fn plain(&self) -> bool {
        let alike = self.spans.len() < 2 && self.spans.iter().all(|s| !s.underline);
        alike && self.font.is_none() && self.spacing.is_none() && self.list == NoteList::None
    }

    /// The text set as it is drawn, in `color`.
    pub fn set(&self, painter: &egui::Painter, color: Color32) -> NoteSet {
        let font = |bold| crate::fonts::note_font(self.size, self.font.as_ref(), bold);
        let mut job = egui::text::LayoutJob::default();
        let plain = self.plain();
        // One letter as the font sets it: a line's height, and where its baseline is.
        let (line, ascent) = if plain {
            (0.0, 0.0)
        } else {
            let one = painter.layout_no_wrap("0".to_owned(), font(false), color);
            let row = one.rows.first();
            let glyph = row.and_then(|r| r.row.glyphs.first());
            let height = row.map_or(self.size, |r| r.size.y);
            (height, glyph.map_or(self.size, |g| g.pos.y))
        };
        let spacing = self.spacing.map_or(1.0, |s| s as f32);
        for span in &self.spans {
            let words = self.text.get(span.bytes.clone()).unwrap_or_default();
            let format = egui::TextFormat {
                font_id: font(span.bold),
                color,
                italics: span.italic,
                // (The same for every part: a bold face may stand taller than the regular one.)
                line_height: (!plain).then_some(line * spacing),
                ..Default::default()
            };
            job.append(words, 0.0, format);
        }
        let mut texts = Vec::new();
        let mut number = 0;
        for paragraph in self.text.split('\n') {
            let blank = paragraph.trim().is_empty();
            number += usize::from(!blank);
            texts.push(match self.list {
                _ if blank => String::new(),
                NoteList::None => String::new(),
                NoteList::Numbers => format!("{number}."),
                NoteList::Bullets => "\u{2022}".to_owned(),
            });
        }
        let whole = self.spans.first().is_some_and(|s| s.bold) && self.bold;
        let width = |t: &String| {
            let set = |t: &String| {
                painter
                    .layout_no_wrap(t.clone(), font(whole), color)
                    .size()
                    .x
            };
            if t.is_empty() { 0.0 } else { set(t) }
        };
        let widths: Vec<f32> = texts.iter().map(width).collect();
        let widest = widths.iter().copied().fold(0.0, f32::max);
        let indent = if widest > 0.0 {
            widest + 0.4 * self.size
        } else {
            0.0
        };
        job.wrap.max_width = if indent > 0.0 {
            (self.wrap - indent).max(self.size * 2.0)
        } else {
            self.wrap
        };
        job.halign = self.align;
        let galley = painter.layout_job(job);
        let mut markers = Vec::new();
        let mut all = texts.into_iter().zip(widths);
        let mut starts = true;
        for (k, row) in galley.rows.iter().enumerate() {
            if starts
                && let Some((text, wide)) = all.next()
                && !text.is_empty()
            {
                markers.push((k, text, wide));
            }
            starts = row.ends_with_newline;
        }
        // (The room a wider spacing leaves under the last line is no part of the text.)
        let extra = (spacing - 1.0) * line;
        let size = if plain {
            galley.size()
        } else {
            let r = galley.rect.size();
            vec2(r.x + indent, (r.y - extra).max(1.0))
        };
        let origin = vec2(indent, extra) / 2.0 - galley.rect.center().to_vec2();
        NoteSet {
            galley,
            origin,
            size,
            indent,
            markers,
            ascent,
            line,
        }
    }

    /// What the paragraph the caret `at` is on is to have before it once there is something in it
    /// (`None`: there is, or it is no list).
    pub fn next_marker(&self, at: usize) -> Option<String> {
        let mut to = 0;
        let mut number = 0;
        for p in self.text.split('\n') {
            let blank = p.trim().is_empty();
            number += 1;
            let end = to + p.chars().count();
            if (to..=end).contains(&at) {
                return match self.list {
                    _ if !blank => None,
                    NoteList::None => None,
                    NoteList::Numbers => Some(format!("{number}.")),
                    NoteList::Bullets => Some("\u{2022}".to_owned()),
                };
            }
            number -= usize::from(blank);
            to = end + 1;
        }
        None
    }

    /// The pieces it is drawn in, `None` for one drawn whole.
    pub fn pieces(&self, set: &NoteSet) -> Option<NotePieces> {
        if self.plain() {
            return None;
        }
        let chars: Vec<(usize, char)> = self.text.char_indices().collect();
        let mut pieces: Vec<NotePiece> = Vec::new();
        let (mut at, mut span) = (0, 0);
        for (k, row) in set.galley.rows.iter().enumerate() {
            let corner = set.origin + row.pos.to_vec2();
            let y = corner.y + set.ascent;
            if let Some((_, text, wide)) = set.markers.iter().find(|m| m.0 == k) {
                let first = row.row.glyphs.first().map_or(0.0, |g| g.pos.x);
                pieces.push(NotePiece {
                    at: vec2(corner.x + first - 0.4 * self.size - wide, y),
                    text: text.clone(),
                    bold: self.bold,
                    italic: self.italic,
                    joined: false,
                    starts: true,
                    underline: None,
                });
            }
            let marked = set.markers.iter().any(|m| m.0 == k);
            let mut last: Option<usize> = None;
            for glyph in &row.row.glyphs {
                let Some(&(byte, c)) = chars.get(at) else {
                    break;
                };
                at += 1;
                while self.spans.get(span).is_some_and(|s| byte >= s.bytes.end) {
                    span += 1;
                }
                let Some(s) = self.spans.get(span) else {
                    break;
                };
                let x = corner.x + glyph.pos.x;
                if last != Some(span) {
                    pieces.push(NotePiece {
                        at: vec2(x, y),
                        text: String::new(),
                        bold: s.bold,
                        italic: s.italic,
                        joined: last.is_some(),
                        starts: last.is_none() && !marked,
                        underline: s.underline.then_some([false; 2]),
                    });
                    last = Some(span);
                }
                if let Some(p) = pieces.last_mut() {
                    p.text.push(c);
                }
            }
            at += usize::from(row.ends_with_newline);
        }
        for k in 1..pieces.len() {
            let [a, b] = [k - 1, k].map(|k| pieces[k].underline);
            if let (true, Some(a), Some(b)) = (pieces[k].joined, a, b) {
                pieces[k - 1].underline = Some([a[0], true]);
                pieces[k].underline = Some([true, b[1]]);
            }
        }
        Some(NotePieces {
            pieces,
            size: self.size,
            font: self.font.clone(),
        })
    }

    /// Its corners, `out` further off than its bounds are, in order round it.
    pub fn corners(&self, out: f32) -> [Pos2; 4] {
        let h = self.half + egui::Vec2::splat(out);
        let rot = egui::emath::Rot2::from_angle(self.angle);
        [
            vec2(-h.x, -h.y),
            vec2(h.x, -h.y),
            vec2(h.x, h.y),
            vec2(-h.x, h.y),
        ]
        .map(|c| self.center + rot * c)
    }

    /// Whether `p` is on it, or within `out` of it.
    pub fn contains(&self, p: Pos2, out: f32) -> bool {
        let d = egui::emath::Rot2::from_angle(-self.angle) * (p - self.center);
        d.x.abs() <= self.half.x + out && d.y.abs() <= self.half.y + out
    }

    /// The text as it is set on screen, for a caret: where each character is.
    pub fn caret_map(&self, painter: &egui::Painter) -> NoteCaret {
        let set = self.set(painter, Color32::WHITE);
        // (An empty note is set as one space, to have a size.)
        let count = if self.text == " " {
            0
        } else {
            self.text.chars().count()
        };
        NoteCaret {
            galley: set.galley,
            center: self.center,
            rot: egui::emath::Rot2::from_angle(self.angle),
            origin: set.origin,
            count,
        }
    }
}

/// A note's text as set on screen, to put a caret and a selection on it: characters are
/// counted (not bytes), from the start of the text.
#[derive(Clone, Debug)]
pub struct NoteCaret {
    galley: std::sync::Arc<egui::Galley>,
    /// The text's middle, how it is turned about it, and the galley's corner from it before that.
    center: Pos2,
    rot: egui::emath::Rot2,
    origin: egui::Vec2,
    count: usize,
}

impl NoteCaret {
    fn cursor(i: usize) -> egui::text::CCursor {
        egui::text::CCursor::new(i)
    }

    fn clamped(&self, c: egui::text::CCursor) -> usize {
        c.index.0.min(self.count)
    }

    /// A point of the galley on screen.
    fn shown(&self, p: Pos2) -> Pos2 {
        self.center + self.rot * (self.origin + p.to_vec2())
    }

    /// The character boundary nearest `p` (on screen).
    pub fn index_at(&self, p: Pos2) -> usize {
        let p = self.rot.inverse() * (p - self.center) - self.origin;
        self.clamped(self.galley.cursor_from_pos(p))
    }

    /// The caret before character `i`, from its foot to its head (on screen).
    pub fn caret(&self, i: usize) -> [Pos2; 2] {
        let r = self.galley.pos_from_cursor(Self::cursor(i.min(self.count)));
        [r.left_bottom(), r.left_top()].map(|p| self.shown(p))
    }

    /// The boxes a selection from `a` to `b` covers, a line at a time (on screen).
    pub fn selection(&self, a: usize, b: usize) -> Vec<[Pos2; 4]> {
        let (a, b) = (a.min(b).min(self.count), a.max(b).min(self.count));
        if a == b {
            return Vec::new();
        }
        let from = self.galley.layout_from_cursor(Self::cursor(a));
        let to = self.galley.layout_from_cursor(Self::cursor(b));
        let start = self.galley.pos_from_cursor(Self::cursor(a));
        let end = self.galley.pos_from_cursor(Self::cursor(b));
        let mut out = Vec::new();
        for (k, row) in self
            .galley
            .rows
            .iter()
            .enumerate()
            .take(to.row + 1)
            .skip(from.row)
        {
            let line = row.rect();
            // A line the selection runs on past shows a little of its end, as editors do.
            let left = if k == from.row {
                start.min.x
            } else {
                line.left()
            };
            let right = if k == to.row {
                end.min.x
            } else {
                line.right() + row.row.size.y * 0.25
            };
            let r = Rect::from_x_y_ranges(left..=right, row.min_y()..=row.max_y());
            out.push(
                [
                    r.left_top(),
                    r.right_top(),
                    r.right_bottom(),
                    r.left_bottom(),
                ]
                .map(|p| self.shown(p)),
            );
        }
        out
    }

    /// The caret a line up (`-1`) or down (`1`) from `i`, as the lines are set: at the same
    /// place along the line, or the start (end) of the text from the first (last) line.
    pub fn line_step(&self, i: usize, by: i32) -> usize {
        let c = Self::cursor(i.min(self.count));
        let (to, _) = if by < 0 {
            self.galley.cursor_up_one_row(&c, None)
        } else {
            self.galley.cursor_down_one_row(&c, None)
        };
        self.clamped(to)
    }

    /// The start and the end of the line (as set) the caret `i` is on.
    pub fn line_ends(&self, i: usize) -> (usize, usize) {
        let c = Self::cursor(i.min(self.count));
        (
            self.clamped(self.galley.cursor_begin_of_row(&c)),
            self.clamped(self.galley.cursor_end_of_row(&c)),
        )
    }
}

/// A leader as drawn: from its tip (on the geometry) to the text.
#[derive(Clone, Debug)]
pub struct LeaderPath {
    pub points: Vec<Pos2>,
    pub end: LeaderEnd,
    /// How long its end is (points), where it has a size of its own.
    pub size: Option<f32>,
    /// A bent leader's bend (its handle).
    pub bend: Option<Pos2>,
    /// Where the leader meets its shoulder (the handle that sets the shoulder's length), and
    /// where the shoulder meets the text.
    pub shoulder: Option<Pos2>,
    pub landing: Pos2,
    /// A curved leader's middle (its handle), and the ends of the chord it bows from.
    pub curve: Option<(Pos2, [Pos2; 2])>,
}

/// A piece of a section or elevation mark, on screen, in drawing order.
#[derive(Clone, Debug)]
pub enum Mark {
    /// A thin line through these points.
    Stroke(Vec<Pos2>),
    /// A filled convex shape (a flag's teardrop, a cutting line's heavy end).
    Solid(Vec<Pos2>),
    /// A filled convex shape with a convex hole in it, paper showing in the hole (a ring
    /// flag: its teardrop less the inside of its ring).
    Band { outer: Vec<Pos2>, hole: Vec<Pos2> },
    /// Text at a size (logical points), in the mark's colour (bold if the text is).
    Text(NoteText, f32),
    /// Text in the paper's colour, cut out of a solid shape under it (a solid flag's label).
    PaperText(NoteText, f32),
}

/// Whether `p` is inside the polygon `points` (closed from its last point to its first).
pub(crate) fn in_polygon(points: &[Pos2], p: Pos2) -> bool {
    let mut inside = false;
    let n = points.len();
    for i in 0..n {
        let (a, b) = (points[i], points[(i + n - 1) % n]);
        if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (b.x - a.x) * (p.y - a.y) / (b.y - a.y) {
            inside = !inside;
        }
    }
    inside
}

/// An annotation laid out for drawing and picking.
#[derive(Clone, Debug)]
pub struct NoteLayout {
    pub id: AnnotationId,
    pub text: Option<NoteText>,
    /// Leaders, in the note's order.
    pub leaders: Vec<LeaderPath>,
    /// A note's frame round its text, and whether paper shows behind the text.
    pub frame: NoteFrame,
    pub mask: bool,
    /// Its text drawn as a faint bar, for want of room (see [`crate::anno_crowding`]).
    pub bar: bool,
    /// The outline of a frame leaders land on and the background fills (a circle, a hexagon,
    /// a slot or a triangle); empty for the others.
    pub outline: Vec<Pos2>,
    /// Centre lines, on screen (for picking; the GPU draws them).
    pub segments: Vec<[Pos2; 2]>,
    /// The pieces of a section or elevation mark.
    pub marks: Vec<Mark>,
}

impl NoteLayout {
    /// Whether `p` picks this annotation on the canvas: on or just by its text, lines and
    /// leaders (close, so a click on geometry where a leader meets it picks the geometry).
    pub fn hit(&self, p: Pos2) -> bool {
        self.hit_within(p, 2.0, 4.0)
    }

    /// Whether `p` picks this annotation on a sheet: as near as the canvas picks a dimension
    /// (its text within the text's reach, a line as near as a curve picks), so a click, or a
    /// double-click to type in it, needn't land on the letters (#426).
    pub fn hit_on_sheet(&self, p: Pos2) -> bool {
        self.hit_within(p, crate::annotations::TEXT_REACH, crate::PICK_RADIUS as f32)
    }

    /// Where its text is seen and picked: its bounds, or its bar's.
    pub fn label_rect(&self) -> Option<Rect> {
        let t = self.text.as_ref()?;
        Some(if self.bar {
            Rect::from_points(&self.bar_of(t))
        } else {
            t.rect
        })
    }

    fn bar_of(&self, t: &NoteText) -> [Pos2; 4] {
        let size = t.half * 2.0;
        crate::anno_crowding::bar(t.center, vec2(size.x, t.first_line.min(size.y)), t.angle)
    }

    /// Whether `p` is within `out` of its text, or of the bar that stands for it.
    pub fn on_text(&self, p: Pos2, out: f32) -> bool {
        self.text.as_ref().is_some_and(|t| {
            if self.bar {
                Rect::from_points(&self.bar_of(t)).expand(out).contains(p)
            } else {
                t.contains(p, out)
            }
        })
    }

    /// Whether `p` is within `text` of its text or `line` of its lines and leaders.
    fn hit_within(&self, p: Pos2, text: f32, line: f32) -> bool {
        if self.on_text(p, text) || (!self.bar && in_polygon(&self.outline, p)) {
            return true;
        }
        let near = |a: Pos2, b: Pos2| {
            let ab = b - a;
            let t = if ab.length_sq() > 0.0 {
                ((p - a).dot(ab) / ab.length_sq()).clamp(0.0, 1.0)
            } else {
                0.0
            };
            (a + ab * t - p).length() <= line
        };
        // A flag picks anywhere on its teardrop (or a caption beside it), not just its edge.
        let on_mark = |m: &Mark| match m {
            Mark::Stroke(points) => points.windows(2).any(|w| near(w[0], w[1])),
            Mark::Solid(points) | Mark::Band { outer: points, .. } => {
                in_polygon(points, p)
                    || points
                        .iter()
                        .zip(points.iter().cycle().skip(1))
                        .any(|(a, b)| near(*a, *b))
            }
            Mark::Text(t, _) | Mark::PaperText(t, _) => t.rect.expand(text).contains(p),
        };
        self.segments.iter().any(|[a, b]| near(*a, *b))
            || self.leader_within(p, line).is_some()
            || self.marks.iter().any(on_mark)
    }

    /// The leader under `p` (its index), if any.
    pub fn leader_at(&self, p: Pos2) -> Option<usize> {
        self.leader_within(p, 4.0)
    }

    /// The leader within `reach` of `p` (its index), if any.
    fn leader_within(&self, p: Pos2, reach: f32) -> Option<usize> {
        let near = |a: Pos2, b: Pos2| {
            let ab = b - a;
            let t = if ab.length_sq() > 0.0 {
                ((p - a).dot(ab) / ab.length_sq()).clamp(0.0, 1.0)
            } else {
                0.0
            };
            (a + ab * t - p).length() <= reach
        };
        self.leaders
            .iter()
            .position(|l| l.points.windows(2).any(|w| near(w[0], w[1])))
    }
}

/// World segments of a centre mark or centre line.
pub fn centre_segments(doc: &Document, a: &Annotation) -> Vec<(DVec2, DVec2)> {
    let overrun = CENTRE_OVERRUN_MM * doc.draft_style().scale;
    match *a {
        Annotation::CentreMark { curve } => {
            let Some((c, r)) = centre(doc, curve) else {
                return Vec::new();
            };
            let reach = r + overrun.max(0.1 * r);
            vec![
                (c - DVec2::X * reach, c + DVec2::X * reach),
                (c - DVec2::Y * reach, c + DVec2::Y * reach),
            ]
        }
        Annotation::Centreline { a, b } => {
            if let (Some((a1, a2)), Some((b1, b2))) = (line_ends(doc, a), line_ends(doc, b)) {
                // Midway between two lines: pair the ends that point the same way.
                let (b1, b2) = if (a2 - a1).dot(b2 - b1) >= 0.0 {
                    (b1, b2)
                } else {
                    (b2, b1)
                };
                let (p, q) = ((a1 + b1) * 0.5, (a2 + b2) * 0.5);
                let u = (q - p).normalize_or_zero();
                return vec![(p - u * overrun, q + u * overrun)];
            }
            let (Some((p, rp)), Some((q, rq))) = (centre(doc, a), centre(doc, b)) else {
                return Vec::new();
            };
            let u = (q - p).normalize_or_zero();
            vec![(p - u * (rp + overrun), q + u * (rq + overrun))]
        }
        _ => Vec::new(),
    }
}

/// A grid line as a view shows it: where its ends are, and how far each bubble is set to one
/// side (paper mm).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridShown {
    pub ends: [DVec2; 2],
    pub shift: [f64; 2],
}

/// How `space` shows a grid line. Where the view's crop would cut a bubble off, the line stops
/// short of there, so that the bubble (on its elbow, if it has one) is just inside the crop;
/// one set too far to one side to fit is set as far as fits. With room for one bubble only,
/// the second end's comes in. An end without a bubble is as it is, and so is one whose bubble
/// has no place on the line inside the crop. `None` for other annotations.
pub fn grid_shown(
    doc: &Document,
    a: &Annotation,
    style: &DraftStyle,
    space: &AnnoSpace,
) -> Option<GridShown> {
    let Annotation::Grid {
        line, heads, shift, ..
    } = a
    else {
        return None;
    };
    let (p, q) = line_ends(doc, *line)?;
    let mut shown = GridShown {
        ends: [p, q],
        shift: *shift,
    };
    let Some(window) = space.window else {
        return Some(shown);
    };
    // World mm to a layout point, and to a paper mm.
    let point = 1.0 / space.map.camera.scale;
    let paper = f64::from(space.placed_mm()) * point;
    let r = f64::from(flag_radius(space.style(style).text)) * point;
    let along = (q - p).normalize_or_zero();
    // Each end that moves: how far along the line to, and its bubble's shift there.
    let mut moved: [Option<(f64, f64)>; 2] = [None; 2];
    for (k, out) in [(0, -along), (1, along)] {
        if !heads[k] {
            continue;
        }
        let bubble = |shift: f64| {
            let side = shift * paper;
            let reach = f64::from(crate::flags::bubble_reach(side.abs() as f32, r as f32));
            out * reach + along.perp() * side
        };
        if window.holds(shown.ends[k] + bubble(shift[k]), r) {
            continue;
        }
        // (In tenths: all of its shift, then less, then none.)
        moved[k] = (0..=10).rev().find_map(|tenths| {
            let shift = shift[k] * f64::from(tenths) / 10.0;
            let to = bubble(shift);
            let (first, last) = window.run(p + to, q + to, r)?;
            let t = if k == 0 { first } else { last };
            // (The line itself is seen there, not only its bubble.)
            window.holds(p + (q - p) * t, 0.0).then_some((t, shift))
        });
    }
    let at = |k: usize| moved[k].map_or(k as f64, |(t, _)| t);
    if at(0) >= at(1) {
        moved[0] = None;
    }
    for (k, to) in moved.into_iter().enumerate() {
        if let Some((t, shift)) = to {
            shown.ends[k] = p + (q - p) * t;
            shown.shift[k] = shift;
        }
    }
    Some(shown)
}

/// GPU items for every centre mark and centre line.
pub fn centre_items(
    doc: &Document,
    selected: Option<AnnotationId>,
    hovered: Option<AnnotationId>,
    shown: &dyn Fn(AnnotationId) -> bool,
) -> Vec<SketchItem> {
    let mut out = Vec::new();
    for (id, a) in doc.annotations().filter(|(id, _)| shown(*id)) {
        let emphasis = if selected == Some(id) {
            Emphasis::Selected
        } else if hovered == Some(id) {
            Emphasis::Hovered
        } else {
            Emphasis::Normal
        };
        // (A grid line is drawn with the sketch; its bubble picked or pointed at lights it up.)
        let lit = match a {
            Annotation::Grid { line, .. } if emphasis != Emphasis::Normal => line_ends(doc, *line),
            _ => None,
        };
        for (p, q) in centre_segments(doc, a).into_iter().chain(lit) {
            out.push(
                SketchItem::new(Shape::Line { a: p, b: q })
                    .with_kind(LineKind::Center)
                    .with_emphasis(emphasis),
            );
        }
    }
    out
}

/// The text of a hole callout: `4× Ø6 THRU` (counting visible circles of the same size).
pub fn hole_callout_text(
    doc: &Document,
    curve: EntityId,
    suffix: &str,
    style: &DraftStyle,
) -> Option<String> {
    let (_, r) = centre(doc, curve)?;
    let same = doc
        .iter()
        .filter(|(id, e)| {
            matches!(e.kind, EntityKind::Circle { .. })
                && e.style == LineKind::Solid
                && doc.is_visible(*id)
                && drift_solver::radius_of(doc, *id)
                    .is_some_and(|x| (x - r).abs() <= 1e-9 * r.max(1.0))
        })
        .count();
    let units = doc.units();
    let d = style.stepped_length(&units, 2.0 * r);
    let count = if same > 1 {
        format!("{same}× ")
    } else {
        String::new()
    };
    let suffix = if suffix.is_empty() {
        String::new()
    } else {
        format!(" {suffix}")
    };
    Some(format!("{count}Ø{d}{suffix}"))
}

/// The text of a chamfer callout: `2 × 45°` for equal legs, else `2 × 3`. Legs are measured
/// to the corner the chamfer cuts (where the lines on either side would meet).
pub fn chamfer_text(doc: &Document, line: EntityId, style: &DraftStyle) -> Option<String> {
    let EntityKind::Line { a, b } = doc.get(line)?.kind else {
        return None;
    };
    let (pa, pb) = (doc.point(a).ok()?, doc.point(b).ok()?);
    // The other line at each end, as a direction away from the chamfer.
    let neighbour = |point: EntityId, at: DVec2| -> Option<DVec2> {
        doc.users_of(point)
            .filter(|u| *u != line)
            .find_map(|u| line_ends(doc, u))
            .map(|(p, q)| {
                if p.distance(at) < q.distance(at) {
                    q - p
                } else {
                    p - q
                }
            })
    };
    let units = doc.units();
    let len = |v: f64| style.stepped_length(&units, v);
    let legs = match (neighbour(a, pa), neighbour(b, pb)) {
        (Some(ua), Some(ub)) => {
            // Extend both neighbours backwards to their crossing (the cut-off corner).
            drift_geom::intersect::line_line(pa, ua, pb, ub)
                .map(|x| (x.at.distance(pa), x.at.distance(pb)))
        }
        _ => None,
    };
    let (la, lb) = legs.unwrap_or_else(|| {
        let d = pb - pa;
        (d.x.abs(), d.y.abs())
    });
    let tol = 1e-9 * la.max(lb).max(1.0);
    Some(if (la - lb).abs() <= tol {
        format!("{} × 45°", len(la))
    } else {
        format!("{} × {}", len(la), len(lb))
    })
}

/// What a section or elevation mark's flag reads, over and under its rule: the linked view's
/// number and sheet number (`–` and `–` while the view is on no sheet), or else the mark's
/// own label and sheet. Worked out as it is drawn, so renumbering a sheet or moving a view
/// follows. `None` for other annotations.
pub fn mark_reference(doc: &Document, a: &Annotation) -> Option<(String, String)> {
    let (label, sheet, link) = match a {
        Annotation::Section {
            label,
            sheet,
            view,
            set,
            ..
        }
        | Annotation::Elevation {
            label,
            sheet,
            view,
            set,
            ..
        } => (label, sheet, (*view, set.port)),
        _ => return None,
    };
    Some(reference(doc, label, sheet, link))
}

/// What a flag of `label` and `sheet`, linked to a view (as the placement of it says) if it is,
/// reads.
fn reference(
    doc: &Document,
    label: &str,
    sheet: &str,
    (view, port): (Option<drift_core::ViewId>, Option<drift_core::PortId>),
) -> (String, String) {
    match view {
        Some(v) => doc
            .view_reference_at(v, port)
            .unwrap_or_else(|| ("–".to_owned(), "–".to_owned())),
        None => (label.to_owned(), sheet.to_owned()),
    }
}

/// The radius of a mark's flag for a text size (logical points).
pub fn flag_radius(font: f32) -> f32 {
    crate::flags::flag_radius(font)
}

/// What a spot marker says: its own text, or its value with what goes round it.
pub fn spot_text(doc: &Document, a: &Annotation, style: &DraftStyle) -> Option<String> {
    let Annotation::Spot {
        at,
        what,
        prefix,
        suffix,
        text,
        ..
    } = a
    else {
        return None;
    };
    let value = doc.spot_value(at, *what)?;
    if !text.trim().is_empty() {
        return Some(text.clone());
    }
    let value = style.spot(&doc.units(), value);
    let parts = [prefix.trim(), &value, suffix.trim()];
    let parts: Vec<&str> = parts.into_iter().filter(|p| !p.is_empty()).collect();
    Some(parts.join(" "))
}

/// Lay out a spot marker at `at` (on screen), its text `by` from there.
///
/// A level: a triangle standing on a level line through its point, `by` along it, the text on
/// a shelf from the triangle's top. Coordinates: a cross, and a leader to the text. A slope:
/// an arrow pointing downhill along the line, the text over it.
#[allow(clippy::too_many_arguments)]
fn lay_out_spot(
    painter: &egui::Painter,
    map: &crate::overlay::ScreenMap,
    doc: &Document,
    what: SpotKind,
    on: &Anchor,
    at: Pos2,
    by: egui::Vec2,
    text: String,
    font: f32,
    layout: &mut NoteLayout,
) {
    match what {
        SpotKind::Level { .. } => {
            // (Along the model's level, and up from it, whichever way those run here.)
            let (right, up) = (map.way(DVec2::X), map.way(DVec2::Y));
            let along = by.dot(right);
            let way = if along < 0.0 { -right } else { right };
            let foot = at + right * along;
            let (half, height) = (0.45 * font, 0.8 * font);
            let corners = [-way, way].map(|k| foot + k * half + up * height);
            let angle = crate::annotations::reading_angle(right);
            let probe = place_text(painter, text.clone(), foot, 0.0, font);
            let size = probe.rect.size();
            let end = corners[1] + way * size.x;
            let middle = corners[1] + (end - corners[1]) / 2.0 + up * (size.y / 2.0);
            let past = way * half;
            layout.marks.push(Mark::Stroke(vec![
                if along == 0.0 { at - past } else { at },
                foot + past,
            ]));
            layout
                .marks
                .push(Mark::Stroke(vec![corners[0], foot, corners[1]]));
            layout.marks.push(Mark::Stroke(vec![corners[0], end]));
            layout.text = Some(place_text(painter, text, middle, angle, font));
        }
        SpotKind::Coordinates { .. } => {
            let arm = 0.4 * font;
            for d in [vec2(arm, 0.0), vec2(0.0, arm)] {
                layout.marks.push(Mark::Stroke(vec![at - d, at + d]));
            }
            let t = place_text(painter, text, at + by, 0.0, font);
            if !t.rect.contains(at) {
                layout.leaders.push(callout_leader(at, &t, LeaderEnd::None));
            }
            layout.text = Some(t);
        }
        SpotKind::Slope { .. } => {
            let Some(SpotValue::Slope(down, _)) = doc.spot_value(on, what) else {
                return;
            };
            let down = down.normalize_or(DVec2::X);
            let way = map.way(down);
            // The text reads left to right, or up.
            let reads = if way.x > 1e-4 || (way.x > -1e-4 && way.y < 0.0) {
                way
            } else {
                -way
            };
            let angle = reads.angle();
            let probe = place_text(painter, text.clone(), at, 0.0, font);
            let half = (probe.rect.width() / 2.0).max(font);
            let middle = at + by;
            let over = vec2(reads.y, -reads.x) * (probe.rect.height() / 2.0);
            layout.leaders.push(LeaderPath {
                points: vec![middle + way * half, middle - way * half],
                end: LeaderEnd::Arrow,
                size: None,
                bend: None,
                shoulder: None,
                landing: middle - way * half,
                curve: None,
            });
            layout.text = Some(place_text(painter, text, middle + over, angle, font));
        }
    }
}

/// The value an ordinate dimension shows.
pub fn ordinate_value(
    doc: &Document,
    origin: EntityId,
    point: EntityId,
    axis: OrdinateAxis,
) -> Option<f64> {
    let (o, p) = (doc.ref_point(origin)?, doc.ref_point(point)?);
    Some(match axis {
        OrdinateAxis::X => p.x - o.x,
        OrdinateAxis::Y => p.y - o.y,
    })
}

/// Text centred at `center`, rotated by `angle`, with its screen bounds.
fn place_text(
    painter: &egui::Painter,
    text: String,
    center: Pos2,
    angle: f32,
    font: f32,
) -> NoteText {
    let style = NoteStyle {
        align: TextAlign::Center,
        ..NoteStyle::default()
    };
    let mut t = set_text(painter, text, center, &style, font, f32::INFINITY);
    t.turn(angle);
    t
}

impl NoteText {
    /// It turned by `angle` more about its middle.
    fn turn(&mut self, angle: f32) {
        self.angle += angle;
        let mut rect = Rect::NOTHING;
        for c in self.corners(0.0) {
            rect.extend_with(c);
        }
        self.rect = rect;
    }
}

/// Text at `size`, in `style`, wrapped to `wrap` (points), centred at `center`.
fn set_text(
    painter: &egui::Painter,
    text: String,
    center: Pos2,
    style: &NoteStyle,
    size: f32,
    wrap: f32,
) -> NoteText {
    let mut t = NoteText {
        spans: style.spans(&text),
        text,
        center,
        angle: 0.0,
        rect: Rect::NOTHING,
        size,
        bold: style.bold,
        italic: style.italic,
        wrap,
        align: match style.align {
            TextAlign::Left => egui::Align::Min,
            TextAlign::Center => egui::Align::Center,
            TextAlign::Right => egui::Align::Max,
        },
        first_line: size,
        last_line: size,
        first_width: 0.0,
        font: style.font.clone(),
        spacing: style.spacing,
        list: style.list,
        half: egui::Vec2::ZERO,
    };
    let set = t.set(painter, Color32::WHITE);
    let rows = &set.galley.rows;
    let height = |r: Option<&egui::epaint::text::PlacedRow>| match r {
        Some(_) if set.line > 0.0 => set.line,
        Some(r) => r.size.y,
        None => size,
    };
    (t.first_line, t.last_line) = (height(rows.first()), height(rows.last()));
    t.first_width = rows.first().map_or(0.0, |r| r.size.x) + set.indent;
    t.half = set.size / 2.0 + TEXT_ROOM;
    t.rect = Rect::from_center_size(center, set.size).expand2(TEXT_ROOM);
    t
}

/// A note's text set in its style, centred at `center`.
fn place_note_text(
    painter: &egui::Painter,
    text: String,
    center: Pos2,
    style: &NoteStyle,
    font: f32,
    sizing: Sizing,
) -> NoteText {
    // Its own height is a cap height on paper, as the drafting style's.
    let size = style.height.map_or(font, |h| match sizing {
        Sizing::Screen => (h as f32 * PT_PER_MM).clamp(4.0, 200.0),
        Sizing::Paper => crate::annotations::paper_font(h),
    });
    // (Capitals as high in a font of its own as in the drawing's.)
    let size = style.font.as_ref().map_or(size, |f| {
        let own = drift_draft::outline::cap_ratio_of(f);
        size * (drift_draft::font::cap_ratio() / own) as f32
    });
    let wrap = style
        .wrap
        .map_or(f32::INFINITY, |w| (w as f32 * PT_PER_MM).max(size * 2.0));
    set_text(painter, text, center, style, size, wrap)
}

/// Where a level line at `y` leaves the convex `outline`, on its left or its right side.
fn crossing(outline: &[Pos2], y: f32, left: bool) -> Option<f32> {
    let xs = outline.windows(2).filter_map(|w| {
        let (a, b) = (w[0], w[1]);
        if (a.y > y) == (b.y > y) {
            return None;
        }
        Some(a.x + (b.x - a.x) * (y - a.y) / (b.y - a.y))
    });
    if left {
        xs.min_by(f32::total_cmp)
    } else {
        xs.max_by(f32::total_cmp)
    }
}

/// A note's leader on screen: from its tip, through its bend or along its curve, to the
/// nearer side of the text (of its `outline`, if its frame has one) at the line it is
/// attached to, with a shoulder if it has one. One that underlines runs on under the first
/// line; in a frame it lands as one at the top does.
fn note_leader(
    tip: Pos2,
    bend: Option<Pos2>,
    l: &Leader,
    text: &NoteText,
    frame: NoteFrame,
    outline: &[Pos2],
    sizing: Sizing,
) -> LeaderPath {
    let from = bend.unwrap_or(tip);
    let left = from.x <= text.center.x;
    let inner = text.rect.shrink2(TEXT_ROOM);
    let underlines = l.attach == Attach::Underline && frame == NoteFrame::None;
    let y = match l.attach {
        Attach::Underline if underlines => inner.top() + text.first_line,
        Attach::Top | Attach::Underline => text.rect.top() + 1.0 + text.first_line / 2.0,
        Attach::Middle => text.rect.center().y,
        Attach::Bottom => inner.bottom() - text.last_line / 2.0,
    };
    let side = if left {
        text.rect.left()
    } else {
        text.rect.right()
    };
    let landing = egui::pos2(crossing(outline, y, left).unwrap_or(side), y);
    let reach = l.shoulder_len as f32 * PT_PER_MM;
    let shoulder = landing + vec2(if left { -reach } else { reach }, 0.0);
    let into = if l.shoulder { shoulder } else { landing };
    let mut points = vec![tip];
    let mut curve = None;
    match l.shape {
        LeaderShape::Straight => {}
        LeaderShape::Bent(_) => points.extend(bend),
        LeaderShape::Curved(k) => {
            // An arc through the tip and the shoulder, bowed by `k` of its length.
            let chord = into - tip;
            let n = chord.rot90() * k as f32;
            let mid = tip + chord * 0.5 + n;
            curve = Some((mid, [tip, into]));
            for i in 1..16 {
                let t = i as f32 / 16.0;
                // A quadratic through the bowed midpoint (control point = 2·mid − ends/2).
                let c = mid * 2.0 - (tip.to_vec2() + into.to_vec2()) * 0.5;
                let a = tip.to_vec2() * (1.0 - t) * (1.0 - t)
                    + c.to_vec2() * 2.0 * t * (1.0 - t)
                    + into.to_vec2() * t * t;
                points.push(a.to_pos2());
            }
        }
    }
    points.push(into);
    if l.shoulder {
        points.push(landing);
    }
    if underlines {
        // To the far end of the first line, which may be narrower than the box.
        let spare = inner.width() - text.first_width;
        let start = inner.left()
            + match text.align {
                egui::Align::Min => 0.0,
                egui::Align::Center => spare / 2.0,
                egui::Align::Max => spare,
            };
        let far = if left {
            start + text.first_width
        } else {
            start
        };
        points.push(egui::pos2(far, y));
    }
    LeaderPath {
        points,
        end: l.end,
        size: l.size.map(|mm| crate::annotations::head_points(mm, sizing)),
        bend,
        shoulder: l.shoulder.then_some(into),
        landing,
        curve,
    }
}

/// The bow (as [`LeaderShape::Curved`] holds it) that puts a curved leader's middle at `p`,
/// given the chord it bows from.
pub fn bow_through(p: Pos2, [a, b]: [Pos2; 2]) -> f64 {
    let chord = b - a;
    let len2 = chord.length_sq();
    if len2 <= 0.0 {
        return 0.0;
    }
    f64::from((p - (a + chord * 0.5)).dot(chord.rot90()) / len2).clamp(-1.0, 1.0)
}

/// A callout's leader, with an arrow.
fn callout_leader(tip: Pos2, text: &NoteText, end: LeaderEnd) -> LeaderPath {
    let points = leader_to(tip, text);
    LeaderPath {
        landing: points[2],
        points: points.to_vec(),
        end,
        size: None,
        bend: None,
        shoulder: None,
        curve: None,
    }
}

/// A leader from `tip` to a text box: it lands on the nearer side of the box with a short
/// horizontal shoulder.
fn leader_to(tip: Pos2, text: &NoteText) -> [Pos2; 3] {
    let side = if tip.x <= text.center.x {
        text.rect.left()
    } else {
        text.rect.right()
    };
    let landing = egui::pos2(side, text.center.y);
    let shoulder = egui::pos2(
        landing.x + if tip.x <= text.center.x { -8.0 } else { 8.0 },
        landing.y,
    );
    [tip, shoulder, landing]
}

/// A note laid out from where its text's middle (`pos`) and its leaders' tips and bends are
/// on the map it is drawn on: a model note's, or a sheet's own (#432), whose places come
/// through a viewport or are on the paper.
#[allow(clippy::too_many_arguments)]
pub fn layout_note(
    painter: &egui::Painter,
    id: AnnotationId,
    text: &str,
    pos: Pos2,
    leaders: &[(Leader, Pos2, Option<Pos2>)],
    style: &NoteStyle,
    font: f32,
    sizing: Sizing,
) -> NoteLayout {
    let shown = if text.is_empty() { " " } else { text };
    let t = place_note_text(painter, shown.to_owned(), pos, style, font, sizing);
    let outline = match style.frame {
        NoteFrame::None | NoteFrame::Box | NoteFrame::Rounded => Vec::new(),
        frame => frame_outline(t.rect.expand(FRAME_ROOM), frame),
    };
    // A turned note is laid out level, with what its leaders point at turned back round its
    // middle, and all of it turned at the end. (Screen angles run the other way.)
    let turned = -(style.angle.to_radians() as f32);
    let level = |p: Pos2| {
        if turned == 0.0 {
            p
        } else {
            pos + egui::emath::Rot2::from_angle(-turned) * (p - pos)
        }
    };
    let leader = |(l, tip, bend): &(Leader, Pos2, Option<Pos2>)| {
        note_leader(
            level(*tip),
            bend.map(level),
            l,
            &t,
            style.frame,
            &outline,
            sizing,
        )
    };
    let mut layout = NoteLayout {
        id,
        leaders: leaders.iter().map(leader).collect(),
        frame: style.frame,
        mask: style.mask,
        outline,
        text: Some(t),
        bar: false,
        segments: Vec::new(),
        marks: Vec::new(),
    };
    if turned != 0.0 {
        layout.turn(pos, turned);
    }
    layout
}

impl NoteLayout {
    /// A note turned by `angle` about `middle`, its leaders with it.
    fn turn(&mut self, middle: Pos2, angle: f32) {
        let rot = egui::emath::Rot2::from_angle(angle);
        let to = |p: &mut Pos2| *p = middle + rot * (*p - middle);
        if let Some(t) = &mut self.text {
            t.turn(angle);
        }
        self.outline.iter_mut().for_each(to);
        for l in &mut self.leaders {
            l.points.iter_mut().for_each(to);
            l.bend.iter_mut().for_each(to);
            l.shoulder.iter_mut().for_each(to);
            to(&mut l.landing);
            if let Some((mid, ends)) = &mut l.curve {
                to(mid);
                ends.iter_mut().for_each(to);
            }
        }
    }
}

/// Lay out every annotation.
pub fn layout_annotations(
    painter: &egui::Painter,
    doc: &Document,
    space: &AnnoSpace,
) -> Vec<NoteLayout> {
    let map = &space.map;
    let s = |p: DVec2| map.to_screen(p);
    let mut out = Vec::new();
    for (id, a) in doc.annotations() {
        // The drawing's style, with the annotation's own settings in place.
        let style: DraftStyle = doc.draft_style_for(drift_core::AnnotationRef::Annotation(id));
        let font = space.style(&style).text;
        let mut layout = NoteLayout {
            id,
            text: None,
            leaders: Vec::new(),
            frame: NoteFrame::None,
            mask: false,
            outline: Vec::new(),
            bar: false,
            segments: centre_segments(doc, a)
                .into_iter()
                .map(|(p, q)| [s(p), s(q)])
                .collect(),
            marks: Vec::new(),
        };
        let (label, sheet) = mark_reference(doc, a).unwrap_or_default();
        let beside = a.set().map_or("", |s| s.note.as_str());
        let mark = match style.mark {
            drift_core::MarkStyle::Solid if !space.knockout => drift_core::MarkStyle::Ring,
            m => m,
        };
        match a {
            Annotation::Note {
                text,
                at,
                leaders,
                style,
            } => {
                let Some(pos) = doc.note_text_pos(*at, leaders) else {
                    continue;
                };
                let tips: Vec<(Leader, Pos2, Option<Pos2>)> = leaders
                    .iter()
                    .filter_map(|l| {
                        let tip = doc.anchor_pos(&l.to)?;
                        let bend = match l.shape {
                            LeaderShape::Bent(b) => Some(s(tip + b)),
                            _ => None,
                        };
                        Some((*l, s(tip), bend))
                    })
                    .collect();
                let turn = space.map.camera.turn;
                let mut style = std::borrow::Cow::Borrowed(style);
                let angle = drift_core::note_runs::angle_on_paper(style.angle, turn);
                if angle != style.angle {
                    style.to_mut().angle = angle;
                }
                layout = layout_note(painter, id, text, s(pos), &tips, &style, font, space.sizing);
            }
            Annotation::CentreMark { .. } | Annotation::Centreline { .. } => {}
            Annotation::Section { flip, .. } => {
                let line = a.cutting_line();
                let points: Vec<Pos2> = line.iter().map(|p| s(*p)).collect();
                // The section looks to the left of a → b (in the sketch, y up), or the right:
                // square to its first stretch, whatever corners it goes through.
                let first = line.get(1).map_or(DVec2::X, |p| *p - line[0]);
                let world = first.normalize_or(DVec2::X).perp() * if *flip { -1.0 } else { 1.0 };
                let look = space.map.way(world);
                let r = flag_radius(font);
                // The cutting line, heavy at each end and corner. The flags stand clear of its
                // ends, so no line runs into a circle.
                let ends = crate::flags::cutting_line(&points, r, &mut layout.marks);
                let reach = r + crate::flags::line_gap(r);
                for (end, out) in ends {
                    // (On an end that runs the way it looks, the flag is turned square to it:
                    // its wedge never points along its own line.)
                    let look = if out.dot(look).abs() > 0.8 {
                        let side = if *flip { 1.0 } else { -1.0 };
                        let on = if end == points[0] { -out } else { out };
                        vec2(-on.y, on.x) * side
                    } else {
                        look
                    };
                    crate::flags::flag(
                        painter,
                        mark,
                        end + out * reach,
                        look,
                        Some(-out),
                        &label,
                        &sheet,
                        beside,
                        font,
                        &mut layout.marks,
                    );
                }
            }
            Annotation::Elevation { at, more, .. } => {
                let ways: Vec<(egui::Vec2, String, String)> = a
                    .arms()
                    .into_iter()
                    .map(|arm| {
                        let d = DVec2::from_angle(arm.angle.to_radians());
                        let (label, sheet) =
                            reference(doc, &arm.label, &arm.sheet, (arm.view, arm.port));
                        (space.map.way(d), label, sheet)
                    })
                    .collect();
                if more.is_empty() {
                    crate::flags::flag(
                        painter,
                        mark,
                        s(*at),
                        ways[0].0,
                        None,
                        &label,
                        &sheet,
                        beside,
                        font,
                        &mut layout.marks,
                    );
                } else {
                    crate::flags::arms(
                        painter,
                        mark,
                        s(*at),
                        &ways,
                        beside,
                        font,
                        &mut layout.marks,
                    );
                }
            }
            Annotation::Grid {
                line, name, heads, ..
            } => {
                // (With its line hidden, there is nothing to name.)
                let shown = grid_shown(doc, a, &style, space).filter(|_| doc.is_visible(*line));
                let Some(GridShown {
                    ends: [p, q],
                    shift,
                }) = shown
                else {
                    continue;
                };
                let (sp, sq) = (s(p), s(q));
                let along = (sq - sp).normalized();
                if !along.is_finite() {
                    continue;
                }
                let left = vec2(along.y, -along.x);
                for (k, end, out) in [(0, sp, -along), (1, sq, along)] {
                    if heads[k] {
                        let side = left * (shift[k] as f32 * space.placed_mm());
                        crate::flags::bubble(
                            painter,
                            end,
                            out,
                            side,
                            name,
                            font,
                            &mut layout.marks,
                        );
                    }
                }
            }
            Annotation::Spot {
                at, what, label, ..
            } => {
                let (Some(p), Some(text)) = (doc.anchor_pos(at), spot_text(doc, a, &style)) else {
                    continue;
                };
                // (It goes with what it marks when that is hidden.)
                if at.entity().is_some_and(|e| !doc.is_visible(e)) {
                    continue;
                }
                let by = space.map.way(*label) * space.placed_mm();
                lay_out_spot(
                    painter,
                    &space.map,
                    doc,
                    *what,
                    at,
                    s(p),
                    by,
                    text,
                    font,
                    &mut layout,
                );
            }
            Annotation::HoleCallout { curve, at, suffix } => {
                let (Some((c, r)), Some(text)) = (
                    centre(doc, *curve),
                    hole_callout_text(doc, *curve, suffix, &style),
                ) else {
                    continue;
                };
                let t = place_text(painter, text, s(c + *at), 0.0, font);
                let dir = (*at).normalize_or(DVec2::X);
                layout
                    .leaders
                    .push(callout_leader(s(c + dir * r), &t, LeaderEnd::Arrow));
                layout.text = Some(t);
            }
            Annotation::ChamferCallout { line, at } => {
                let (Some((p, q)), Some(text)) =
                    (line_ends(doc, *line), chamfer_text(doc, *line, &style))
                else {
                    continue;
                };
                let mid = (p + q) * 0.5;
                let t = place_text(painter, text, s(mid + *at), 0.0, font);
                layout
                    .leaders
                    .push(callout_leader(s(mid), &t, LeaderEnd::Arrow));
                layout.text = Some(t);
            }
            Annotation::Ordinate {
                origin,
                point,
                axis,
                at,
            } => {
                let (Some(o), Some(p), Some(v)) = (
                    doc.ref_point(*origin),
                    doc.ref_point(*point),
                    ordinate_value(doc, *origin, *point, *axis),
                ) else {
                    continue;
                };
                let units = doc.units();
                let text = if v.abs() < 1e-12 {
                    "0".to_owned()
                } else {
                    style.stepped_length(&units, v)
                };
                let end = match axis {
                    OrdinateAxis::X => DVec2::new(p.x, o.y + at),
                    OrdinateAxis::Y => DVec2::new(o.x + at, p.y),
                };
                let upright = (*axis == OrdinateAxis::X) != space.map.camera.turn.is_sideways();
                let angle = if upright {
                    -std::f32::consts::FRAC_PI_2
                } else {
                    0.0
                };
                let (sp, se) = (s(p), s(end));
                let away = (se - sp).normalized();
                let away = if away.is_finite() {
                    away
                } else {
                    vec2(0.0, 1.0)
                };
                // The label sits just past the leader's end, reading along it.
                let probe = place_text(painter, text.clone(), se, angle, font);
                let half = if upright {
                    probe.half.x - TEXT_ROOM.x + TEXT_ROOM.y
                } else {
                    probe.rect.width() / 2.0
                };
                let t = place_text(painter, text, se + away * (half + 2.0), angle, font);
                layout.leaders.push(LeaderPath {
                    points: vec![sp + away * ORDINATE_GAP, se],
                    end: LeaderEnd::None,
                    size: None,
                    bend: None,
                    shoulder: None,
                    landing: se,
                    curve: None,
                });
                layout.text = Some(t);
            }
        }
        out.push(layout);
    }
    out
}

/// Draw an annotation's text and leader (centre lines are drawn by the GPU).
pub fn paint_annotation(
    pen: &dyn Pen,
    layout: &NoteLayout,
    state: AnnotationState,
    colors: &AnnotationColors,
    style: &DimStyle,
) {
    let color = match state {
        AnnotationState::Normal => colors.normal,
        AnnotationState::Hovered => colors.hovered,
        AnnotationState::Selected => colors.selected,
        AnnotationState::Conflict => colors.conflict,
        AnnotationState::Preview => colors.preview,
    };
    // A mark's text is ink on paper, or paper cut out of ink: either way the colour must
    // read against the paper (a light highlight on light paper doesn't).
    let color = if layout.marks.is_empty() {
        color
    } else {
        crate::annotations::legible(color, colors.text_background)
    };
    let stroke = Stroke::new(1.0, color);
    paint_marks(pen, &layout.marks, color, colors.text_background);
    // Paper behind a masked note's text (and frame), under its leaders.
    if layout.mask
        && !layout.bar
        && let Some(t) = &layout.text
    {
        let behind = match layout.outline.split_last() {
            // (It ends where it starts.)
            Some((_, ring)) => ring.to_vec(),
            None => t.corners(FRAME_ROOM).to_vec(),
        };
        pen.mask(behind, colors.text_background);
    }
    for leader in &layout.leaders {
        paint_leader(pen, leader, stroke, color, style);
    }
    if layout.bar
        && let Some(t) = &layout.text
    {
        let faint = color.gamma_multiply(crate::annotations::BAR_FADE);
        pen.polygon(layout.bar_of(t).to_vec(), faint);
    } else if let Some(t) = &layout.text {
        if !layout.outline.is_empty() {
            pen.line(&layout.outline, stroke);
        } else if layout.frame != NoteFrame::None {
            let r = Rect::from_center_size(t.center, t.half * 2.0).expand(FRAME_ROOM);
            let rot = egui::emath::Rot2::from_angle(t.angle);
            let mut ring = frame_outline(r, layout.frame);
            if t.angle != 0.0 {
                for p in &mut ring {
                    *p = t.center + rot * (*p - t.center);
                }
            }
            pen.line(&ring, stroke);
        }
        let set = t.set(pen.painter(), color);
        match t.pieces(&set) {
            Some(pieces) => pen.note_pieces(t.center, t.angle, &pieces, color),
            None => {
                let rot = egui::emath::Rot2::from_angle(t.angle);
                // Centred on what the text covers: aligned (centre or right) lines start left of
                // the galley's origin, so its size alone would shift them sideways.
                pen.text(t.center + rot * set.origin, set.galley, t.angle, color);
            }
        }
        if state != AnnotationState::Normal {
            if t.angle == 0.0 {
                pen.highlight(t.rect, color);
            } else {
                let c = t.corners(0.0);
                pen.line(&[c[0], c[1], c[2], c[3], c[0]], stroke);
            }
        }
    }
    if state != AnnotationState::Normal && layout.text.is_none() && layout.marks.is_empty() {
        // Centre marks: mark their ends so a picked one shows.
        for [a, b] in &layout.segments {
            pen.dot(*a, 2.0, color);
            pen.dot(*b, 2.0, color);
        }
    }
}

/// A section or elevation mark's pieces, in `color` on `paper` (the paper's colour: inside a
/// ring, and text cut out of a solid flag).
pub fn paint_marks(pen: &dyn Pen, marks: &[Mark], color: Color32, paper: Color32) {
    let stroke = Stroke::new(1.0, color);
    for mark in marks {
        match mark {
            Mark::Stroke(points) => pen.line(points, stroke),
            Mark::Solid(points) => pen.polygon(points.clone(), color),
            Mark::Band { outer, hole } => pen.band(outer.clone(), hole.clone(), color, paper),
            Mark::Text(t, size) => {
                let galley = pen.painter().layout(
                    t.text.clone(),
                    crate::fonts::drafting_font(*size, t.bold),
                    color,
                    f32::INFINITY,
                );
                pen.text(t.center - galley.size() / 2.0, galley, 0.0, color);
            }
            Mark::PaperText(t, size) => {
                let galley = pen.painter().layout(
                    t.text.clone(),
                    crate::fonts::drafting_font(*size, t.bold),
                    paper,
                    f32::INFINITY,
                );
                pen.paper_text(t.center - galley.size() / 2.0, galley, 0.0, paper);
            }
        }
    }
}

/// A leader's line and its end mark.
pub fn paint_leader(
    pen: &dyn Pen,
    leader: &LeaderPath,
    stroke: Stroke,
    color: Color32,
    style: &DimStyle,
) {
    let points = &leader.points;
    if points.len() < 2 {
        return;
    }
    let head = leader.end.head();
    let len = leader.size.unwrap_or(style.arrow_len);
    let dot = f64::from((len / 3.5).max(2.0));
    let stop = crate::heads::stop(head, f64::from(len), dot) as f32;
    let shaft = crate::annotations::pull_back(points, stop);
    if shaft.len() >= 2 {
        pen.line(&shaft, stroke);
    }
    let (tip, next) = (points[0], points[1]);
    let d = (tip - next).normalized();
    let d = if d.is_finite() { d } else { vec2(1.0, 0.0) };
    let half = f64::from(crate::annotations::arrow_half_width(len));
    let parts = crate::heads::parts(head, f64::from(len), half, dot);
    crate::heads::paint(pen, parts, tip, d, stroke, color);
}

/// The outline of a note's frame round `r`, ending where it starts.
fn frame_outline(r: Rect, frame: NoteFrame) -> Vec<Pos2> {
    // Round `c` from `from` for `sweep` (degrees, clockwise on screen) in `n` chords.
    let arc = |c: Pos2, radius: f32, from: f32, sweep: f32, n: usize| {
        (0..=n).map(move |i| {
            let a = (from + sweep * i as f32 / n as f32).to_radians();
            c + vec2(a.cos(), a.sin()) * radius
        })
    };
    match frame {
        NoteFrame::Circle => {
            // Its chords clear the corners.
            let n = 48;
            let half_chord = std::f32::consts::PI / n as f32;
            let radius = r.size().length() / 2.0 / half_chord.cos();
            let mut points: Vec<Pos2> = arc(r.center(), radius, 0.0, 360.0, n).collect();
            points.truncate(n);
            points.push(points[0]);
            points
        }
        NoteFrame::Hexagon => {
            let (c, h) = (r.center(), r.height() / 2.0);
            // A regular one's flats are this long to each side, and its points this far on.
            let side = h / 3.0_f32.sqrt();
            let flat = side.max(r.width() / 2.0);
            let point = flat + side;
            let mut points = vec![
                c + vec2(-flat, -h),
                c + vec2(flat, -h),
                c + vec2(point, 0.0),
                c + vec2(flat, h),
                c + vec2(-flat, h),
                c + vec2(-point, 0.0),
            ];
            points.push(points[0]);
            points
        }
        NoteFrame::Slot => {
            let radius = r.height() / 2.0;
            let mut points: Vec<Pos2> = arc(r.right_center(), radius, -90.0, 180.0, 16).collect();
            points.extend(arc(r.left_center(), radius, 90.0, 180.0, 16));
            points.push(points[0]);
            points
        }
        NoteFrame::Triangle => {
            // As wide at the text's top as the text is.
            let side = r.width() + r.height() * 2.0 / 3.0_f32.sqrt();
            let foot = r.center_bottom();
            let left = foot - vec2(side / 2.0, 0.0);
            vec![
                left,
                foot - vec2(0.0, side * 3.0_f32.sqrt() / 2.0),
                foot + vec2(side / 2.0, 0.0),
                left,
            ]
        }
        NoteFrame::Rounded => {
            let k = (r.height().min(r.width()) * 0.3).min(6.0);
            let mut points = Vec::new();
            for (c, a0) in [
                (r.right_top() + vec2(-k, k), -90.0_f32),
                (r.right_bottom() + vec2(-k, -k), 0.0),
                (r.left_bottom() + vec2(k, -k), 90.0),
                (r.left_top() + vec2(k, k), 180.0),
            ] {
                for i in 0..=6 {
                    let a = (a0 + 15.0 * i as f32).to_radians();
                    points.push(c + vec2(a.cos(), a.sin()) * k);
                }
            }
            points.push(points[0]);
            points
        }
        _ => vec![
            r.left_top(),
            r.right_top(),
            r.right_bottom(),
            r.left_bottom(),
            r.left_top(),
        ],
    }
}

impl NoteText {
    /// Taken through `z`.
    pub fn mapped(self, z: &Zoom) -> Self {
        // (Named one by one, so one more length has to be given a thought here.)
        Self {
            text: self.text,
            center: z.p(self.center),
            angle: self.angle,
            rect: z.rect(self.rect),
            size: z.len(self.size),
            bold: self.bold,
            italic: self.italic,
            wrap: z.len(self.wrap),
            align: self.align,
            first_line: z.len(self.first_line),
            last_line: z.len(self.last_line),
            first_width: z.len(self.first_width),
            font: self.font,
            spans: self.spans,
            spacing: self.spacing,
            list: self.list,
            half: z.v(self.half),
        }
    }
}

impl LeaderPath {
    /// Taken through `z`.
    pub fn mapped(self, z: &Zoom) -> Self {
        let p = |q: Pos2| z.p(q);
        Self {
            points: self.points.into_iter().map(p).collect(),
            end: self.end,
            size: self.size.map(|s| z.len(s)),
            bend: self.bend.map(p),
            shoulder: self.shoulder.map(p),
            landing: p(self.landing),
            curve: self.curve.map(|(m, ends)| (p(m), ends.map(p))),
        }
    }
}

impl Mark {
    /// Taken through `z`.
    pub fn mapped(self, z: &Zoom) -> Self {
        let ps = |v: Vec<Pos2>| v.into_iter().map(|q| z.p(q)).collect();
        match self {
            Mark::Stroke(v) => Mark::Stroke(ps(v)),
            Mark::Solid(v) => Mark::Solid(ps(v)),
            Mark::Band { outer, hole } => Mark::Band {
                outer: ps(outer),
                hole: ps(hole),
            },
            Mark::Text(t, size) => Mark::Text(t.mapped(z), z.len(size)),
            Mark::PaperText(t, size) => Mark::PaperText(t.mapped(z), z.len(size)),
        }
    }
}

impl NoteLayout {
    /// The layout taken through `z` (from paper onto the canvas, or back).
    pub fn mapped(self, z: &Zoom) -> Self {
        Self {
            id: self.id,
            text: self.text.map(|t| t.mapped(z)),
            leaders: self.leaders.into_iter().map(|l| l.mapped(z)).collect(),
            frame: self.frame,
            mask: self.mask,
            bar: self.bar,
            outline: self.outline.into_iter().map(|p| z.p(p)).collect(),
            segments: self
                .segments
                .into_iter()
                .map(|[a, b]| [z.p(a), z.p(b)])
                .collect(),
            marks: self.marks.into_iter().map(|m| m.mapped(z)).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use drift_edit::labels::anchor_at;

    use super::*;

    #[test]
    fn hole_callouts_count_equal_holes() {
        let mut doc = Document::new();
        let mut circles = Vec::new();
        for x in [0.0, 10.0, 20.0] {
            let c = doc.add_point(DVec2::new(x, 0.0));
            circles.push(doc.add_circle(c, 3.0).unwrap());
        }
        let c = doc.add_point(DVec2::new(40.0, 0.0));
        let big = doc.add_circle(c, 5.0).unwrap();
        assert_eq!(
            hole_callout_text(&doc, circles[0], "THRU", &doc.draft_style()).as_deref(),
            Some("3× Ø6 THRU")
        );
        assert_eq!(
            hole_callout_text(&doc, big, "", &doc.draft_style()).as_deref(),
            Some("Ø10")
        );
    }

    /// The one marker of `what` at the middle of a line from `a` to `b`, laid out on a 1:10
    /// sheet, and where the line's middle is.
    fn spot_on(a: DVec2, b: DVec2, what: SpotKind, label: DVec2) -> (NoteLayout, Pos2) {
        let mut doc = Document::new();
        let (p, q) = (doc.add_point(a), doc.add_point(b));
        let curve = doc.add_line(p, q).unwrap();
        doc.add_annotation(Annotation::Spot {
            at: Anchor::Curve { curve, t: 0.5 },
            what,
            label,
            prefix: String::new(),
            suffix: String::new(),
            text: String::new(),
        })
        .unwrap();
        let map = crate::overlay::ScreenMap {
            rect: Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 800.0)),
            camera: drift_render::Camera {
                turn: Default::default(),
                center: DVec2::ZERO,
                scale: f64::from(PT_PER_MM) / 10.0,
            },
        };
        let space = AnnoSpace::sheet(&map, 10.0);
        let layout = layout_annotations(&painter(), &doc, &space).remove(0);
        (layout, map.to_screen((a + b) * 0.5))
    }

    #[test]
    fn a_slope_on_a_1_in_12_line_reads_1_to_12() {
        let slope = SpotKind::Slope {
            show: drift_core::SlopeFormat::Ratio,
        };
        let v = DVec2::new;
        for (a, b, downhill) in [
            (v(0.0, 0.0), v(1200.0, 100.0), -1.0),
            (v(0.0, 100.0), v(1200.0, 0.0), 1.0),
        ] {
            for (a, b) in [(a, b), (b, a)] {
                let (l, at) = spot_on(a, b, slope, v(0.0, 5.0));
                let text = l.text.as_ref().expect("a text");
                assert_eq!(text.text, "1:12");
                // The arrow points down the slope, over the line, and the text over it the
                // right way up along it.
                let arrow = &l.leaders[0];
                assert_eq!(arrow.end, LeaderEnd::Arrow);
                let way = arrow.points[0] - arrow.points[1];
                assert!(way.y > 0.0 && way.x.signum() == downhill, "{way:?}");
                assert!((way.x.abs() / way.y - 12.0).abs() < 0.01, "{way:?}");
                assert!(arrow.points[0].y < at.y && text.center.y < arrow.points[0].y);
                assert!((text.angle.tan().abs() - 1.0 / 12.0).abs() < 1e-3);
                assert!(text.angle.abs() < 1.0, "{}", text.angle);
            }
        }
    }

    #[test]
    fn a_level_stands_on_its_points_height_and_coordinates_have_a_leader() {
        let v = DVec2::new;
        let level = SpotKind::Level { datum: None };
        for along in [30.0, -30.0] {
            let (l, at) = spot_on(v(0.0, 0.0), v(100.0, 300.0), level, v(along, 0.0));
            let text = l.text.expect("a text");
            assert_eq!(text.text, "+150");
            let Mark::Stroke(line) = &l.marks[0] else {
                panic!("the level line");
            };
            assert!(line.iter().all(|p| (p.y - at.y).abs() < 1e-3));
            let Mark::Stroke(head) = &l.marks[1] else {
                panic!("the triangle");
            };
            let foot = head[1];
            assert!((foot.y - at.y).abs() < 1e-3, "it stands on the line");
            assert!((foot.x - at.x - along as f32 * PT_PER_MM).abs() < 1e-2);
            assert!(
                text.rect.bottom() <= head[0].y + 1e-2,
                "the text is over the shelf"
            );
            assert!((text.center.x - foot.x).signum() == along.signum() as f32);
        }
        let from_origin = SpotKind::Coordinates { base: None };
        let (l, at) = spot_on(v(0.0, 0.0), v(100.0, 300.0), from_origin, v(20.0, 15.0));
        assert_eq!(l.text.expect("a text").text, "X 50\nY 150");
        assert!((l.leaders[0].points[0] - at).length() < 1e-3);
    }

    #[test]
    fn chamfer_callouts_measure_legs_to_the_corner() {
        let mut doc = Document::new();
        // A 10 × 10 corner at the origin, chamfered 2 × 2 (and 2 × 3).
        let p = [(10.0, 0.0), (2.0, 0.0), (0.0, 2.0), (0.0, 10.0)]
            .map(|(x, y)| doc.add_point(DVec2::new(x, y)));
        doc.add_line(p[0], p[1]).unwrap();
        let chamfer = doc.add_line(p[1], p[2]).unwrap();
        doc.add_line(p[2], p[3]).unwrap();
        assert_eq!(
            chamfer_text(&doc, chamfer, &doc.draft_style()).as_deref(),
            Some("2 × 45°")
        );
        doc.set_point(p[2], DVec2::new(0.0, 3.0)).unwrap();
        assert_eq!(
            chamfer_text(&doc, chamfer, &doc.draft_style()).as_deref(),
            Some("2 × 3")
        );
    }

    fn painter() -> egui::Painter {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        ctx.run_ui(egui::RawInput::default(), |_| {})
            .textures_delta
            .clear();
        egui::Painter::new(
            ctx,
            egui::LayerId::background(),
            Rect::from_min_size(Pos2::ZERO, egui::vec2(1200.0, 800.0)),
        )
    }

    /// A section mark at `angle` degrees and an elevation mark, laid out on a 1200 × 800
    /// screen in `style`.
    fn marks(style: drift_core::MarkStyle, angle: f64) -> (Document, Vec<NoteLayout>) {
        let mut doc = Document::new();
        doc.set_draft_style(DraftStyle {
            mark: style,
            ..DraftStyle::default()
        });
        let d = DVec2::from_angle(angle.to_radians()) * 60.0;
        doc.add_annotation(Annotation::Section {
            set: Default::default(),
            via: Vec::new(),
            a: -d,
            b: d,
            label: "A".into(),
            sheet: "A-301".into(),
            flip: false,
            view: None,
        })
        .unwrap();
        doc.add_annotation(Annotation::Elevation {
            set: Default::default(),
            more: Vec::new(),
            at: DVec2::new(0.0, -100.0),
            angle,
            label: "1".into(),
            sheet: "A-401".into(),
            view: None,
        })
        .unwrap();
        let map = crate::ScreenMap {
            rect: Rect::from_min_size(Pos2::ZERO, egui::vec2(1200.0, 800.0)),
            camera: drift_render::Camera {
                turn: Default::default(),
                center: DVec2::ZERO,
                scale: 2.0,
            },
        };
        let space = AnnoSpace::screen(&map, 1.0);
        let layouts = layout_annotations(&painter(), &doc, &space);
        (doc, layouts)
    }

    /// The circles of a layout's flags: (centre, radius), from their teardrops.
    fn circles(l: &NoteLayout) -> Vec<(Pos2, f32)> {
        l.marks
            .iter()
            .filter_map(|m| match m {
                // A teardrop: the tip, then points round its circle.
                Mark::Solid(points) | Mark::Band { outer: points, .. } if points.len() > 8 => {
                    // The circle through three of its points.
                    let (a, b, c) = (
                        points[1],
                        points[points.len() / 2],
                        points[points.len() - 1],
                    );
                    let d = 2.0 * (a.x * (b.y - c.y) + b.x * (c.y - a.y) + c.x * (a.y - b.y));
                    let sq = |p: Pos2| p.to_vec2().length_sq();
                    let centre = Pos2::new(
                        (sq(a) * (b.y - c.y) + sq(b) * (c.y - a.y) + sq(c) * (a.y - b.y)) / d,
                        (sq(a) * (c.x - b.x) + sq(b) * (a.x - c.x) + sq(c) * (b.x - a.x)) / d,
                    );
                    Some((centre, (a - centre).length()))
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_cutting_line_stops_short_of_its_flags() {
        for style in drift_core::MarkStyle::ALL {
            for angle in (0..360).step_by(15) {
                let (_, layouts) = marks(style, f64::from(angle));
                let section = &layouts[0];
                let flags = circles(section);
                assert_eq!(flags.len(), 2, "{style:?} {angle}");
                let Mark::Stroke(line) = &section.marks[0] else {
                    panic!("the cutting line first");
                };
                let (a, b) = (line[0], line[1]);
                // No text on the line (a caption beside a flag keeps off it).
                for m in &section.marks {
                    if let Mark::Text(t, _) | Mark::PaperText(t, _) = m {
                        let crossed = (0..=200).any(|i| {
                            t.rect
                                .shrink(1.0)
                                .contains(a + (b - a) * (i as f32 / 200.0))
                        });
                        assert!(!crossed, "{style:?} {angle}: {} on the line", t.text);
                    }
                }
                for (c, r) in flags {
                    // The line's nearest point to the circle's centre is outside it, by the
                    // gap.
                    let ab = b - a;
                    let t = ((c - a).dot(ab) / ab.length_sq()).clamp(0.0, 1.0);
                    let gap = (a + ab * t - c).length() - r;
                    let want = crate::flags::line_gap(r);
                    assert!(gap > 0.0, "{style:?} {angle}: into the circle by {gap}");
                    assert!(
                        (gap - want).abs() < 0.05 * r,
                        "{style:?} {angle}: gap {gap}, want {want}"
                    );
                    // Close enough to read as the line's: under a radius away.
                    assert!(gap < r);
                    // Nor do the heavy ends (drawn next after the line) reach the circle.
                    for m in &section.marks[1..3] {
                        if let Mark::Solid(points) = m
                            && points.len() == 4
                        {
                            for p in points {
                                assert!((*p - c).length() > r, "{style:?} {angle}");
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_flag_picks_anywhere_on_its_teardrop_and_caption() {
        for style in drift_core::MarkStyle::ALL {
            let (_, layouts) = marks(style, 0.0);
            let elevation = &layouts[1];
            let [(c, r)] = circles(elevation)[..] else {
                panic!("one flag");
            };
            // Its middle, and inside the wedge near the tip (looking along +x).
            assert!(elevation.hit(c), "{style:?}");
            assert!(elevation.hit(c + egui::vec2(1.55 * r, 0.0)), "{style:?}");
            // Clear of it, nothing.
            assert!(!elevation.hit(c + egui::vec2(0.0, 2.0 * r)), "{style:?}");
            if style == drift_core::MarkStyle::Caption {
                // The caption, to the left (the wedge points right).
                let caption = elevation
                    .marks
                    .iter()
                    .find_map(|m| match m {
                        Mark::Text(t, _) if t.text == "A-401" => Some(t.rect),
                        _ => None,
                    })
                    .expect("a caption");
                assert!(caption.right() < c.x - r);
                assert!(elevation.hit(caption.center()));
            }
        }
    }

    #[test]
    fn centre_marks_and_lines() {
        let mut doc = Document::new();
        let c = doc.add_point(DVec2::new(5.0, 5.0));
        let circle = doc.add_circle(c, 4.0).unwrap();
        let mark = centre_segments(&doc, &Annotation::CentreMark { curve: circle });
        assert_eq!(mark.len(), 2);
        assert!((mark[0].0.distance(mark[0].1) - 2.0 * (4.0 + 2.5)).abs() < 1e-12);
        let p = [(0.0, 0.0), (10.0, 0.0), (10.0, 4.0), (0.0, 4.0)]
            .map(|(x, y)| doc.add_point(DVec2::new(x, y)));
        let bottom = doc.add_line(p[0], p[1]).unwrap();
        let top = doc.add_line(p[2], p[3]).unwrap(); // runs the other way
        let mid = centre_segments(&doc, &Annotation::Centreline { a: bottom, b: top });
        assert_eq!(mid.len(), 1);
        assert!((mid[0].0.y - 2.0).abs() < 1e-12 && (mid[0].1.y - 2.0).abs() < 1e-12);
        assert!((mid[0].0.x + 2.5).abs() < 1e-12 && (mid[0].1.x - 12.5).abs() < 1e-12);
    }

    #[test]
    fn ordinates_and_anchors() {
        let mut doc = Document::new();
        let o = doc.add_point(DVec2::new(1.0, 1.0));
        let p = doc.add_point(DVec2::new(26.0, 11.0));
        assert_eq!(ordinate_value(&doc, o, p, OrdinateAxis::X), Some(25.0));
        assert_eq!(ordinate_value(&doc, o, p, OrdinateAxis::Y), Some(10.0));
        let line = doc.add_line(o, p).unwrap();
        let a = anchor_at(&doc, None, Some(line), DVec2::new(13.5, 6.0));
        assert_eq!(doc.anchor_pos(&a), Some(DVec2::new(13.5, 6.0)));
        assert_eq!(
            anchor_at(&doc, Some(p), None, DVec2::ZERO),
            Anchor::Point(p)
        );
    }

    /// A note at (200, 100) on screen in `style`, with `leaders` whose tips are given.
    fn note(text: &str, style: NoteStyle, leaders: &[(Leader, Pos2)]) -> NoteLayout {
        let leaders: Vec<_> = leaders.iter().map(|(l, tip)| (*l, *tip, None)).collect();
        layout_note(
            &painter(),
            AnnotationId(1),
            text,
            egui::pos2(200.0, 100.0),
            &leaders,
            &style,
            12.0,
            Sizing::Screen,
        )
    }

    fn framed(frame: NoteFrame) -> NoteStyle {
        NoteStyle {
            frame,
            ..NoteStyle::default()
        }
    }

    fn attached(attach: Attach) -> Leader {
        Leader {
            attach,
            ..Leader::to(Anchor::Free(DVec2::ZERO))
        }
    }

    const LEFT: Pos2 = Pos2::new(20.0, 180.0);
    const RIGHT: Pos2 = Pos2::new(500.0, 180.0);

    #[test]
    fn a_note_in_a_hexagon_frame_fits_its_text() {
        for frame in [
            NoteFrame::Hexagon,
            NoteFrame::Circle,
            NoteFrame::Slot,
            NoteFrame::Triangle,
        ] {
            for text in ["A", "A much longer note than that\nand its second line"] {
                let leaders = [
                    (attached(Attach::Top), LEFT),
                    (attached(Attach::Middle), RIGHT),
                    (attached(Attach::Bottom), LEFT),
                    (attached(Attach::Underline), RIGHT),
                ];
                let l = note(text, framed(frame), &leaders);
                let t = l.text.as_ref().unwrap();
                assert_eq!(l.outline.first(), l.outline.last(), "closed");
                for c in [
                    t.rect.left_top(),
                    t.rect.right_top(),
                    t.rect.right_bottom(),
                    t.rect.left_bottom(),
                ] {
                    assert!(in_polygon(&l.outline, c), "{frame:?} {text}: {c:?}");
                }
                for leader in &l.leaders {
                    let on = l
                        .outline
                        .windows(2)
                        .map(|w| {
                            crate::sheet_lines::distance_to_segment(leader.landing, w[0], w[1])
                        })
                        .fold(f32::MAX, f32::min);
                    assert!(on < 0.01, "{frame:?} {text}: lands {on} off the frame");
                }
                // Its sides follow where the leaders come from, and it picks all over.
                assert!(l.leaders[0].landing.x < t.rect.left());
                assert!(l.leaders[1].landing.x > t.rect.right());
                assert!(l.hit(l.outline[0] + (t.center - l.outline[0]) * 0.02));
                // In a frame there is nothing to underline.
                assert_eq!(l.leaders[3].landing.y, l.leaders[0].landing.y);
                assert_eq!(l.leaders[3].points.last(), Some(&l.leaders[3].landing));
            }
        }
    }

    #[test]
    fn a_leader_meets_the_text_where_it_is_attached() {
        let text = "ONE\nA MUCH LONGER SECOND LINE\nTHREE";
        for align in [TextAlign::Left, TextAlign::Center, TextAlign::Right] {
            for tip in [LEFT, RIGHT] {
                for shoulder in [true, false] {
                    let style = NoteStyle {
                        align,
                        ..NoteStyle::default()
                    };
                    let leaders = Attach::ALL.map(|a| {
                        let mut l = attached(a);
                        l.shoulder = shoulder;
                        (l, tip)
                    });
                    let l = note(text, style, &leaders);
                    let t = l.text.as_ref().unwrap();
                    let galley = t.set(&painter(), Color32::WHITE).galley;
                    // The text as painted: its rows on screen.
                    let origin = t.center - galley.rect.center().to_vec2();
                    let row = |i: usize| galley.rows[i].rect().translate(origin.to_vec2());
                    let side = if tip == LEFT {
                        t.rect.left()
                    } else {
                        t.rect.right()
                    };
                    let [top, middle, bottom, under] = &l.leaders[..] else {
                        panic!("four leaders");
                    };
                    let near = |a: f32, b: f32| (a - b).abs() < 0.6;
                    assert!(near(top.landing.y, row(0).center().y));
                    assert_eq!(top.landing.y, t.rect.top() + 1.0 + t.first_line / 2.0);
                    assert!(near(middle.landing.y, t.center.y));
                    assert!(near(bottom.landing.y, row(2).center().y));
                    assert!(near(under.landing.y, row(0).bottom()));
                    for leader in &l.leaders {
                        assert_eq!(leader.landing.x, side, "on the near side");
                    }
                    for leader in &l.leaders[..3] {
                        assert_eq!(leader.points.last(), Some(&leader.landing));
                    }
                    // Underline runs level under all of the first line.
                    let [.., from, to] = under.points[..] else {
                        panic!("a line");
                    };
                    assert_eq!((from, to.y), (under.landing, under.landing.y));
                    let (a, b) = (from.x.min(to.x), from.x.max(to.x));
                    assert!(
                        a <= row(0).left() + 0.6 && b >= row(0).right() - 0.6,
                        "{align:?} {tip:?}: {a}..{b} under {:?}",
                        row(0)
                    );
                    // And no further than its far end.
                    let far = if tip == LEFT {
                        row(0).right()
                    } else {
                        row(0).left()
                    };
                    assert!(near(to.x, far), "{align:?} {tip:?}: {to:?} at {far}");
                }
            }
        }
    }

    #[test]
    fn box_and_rounded_notes_are_drawn_as_before() {
        for frame in [NoteFrame::Box, NoteFrame::Rounded, NoteFrame::None] {
            let style = NoteStyle {
                mask: true,
                ..framed(frame)
            };
            let l = note("NOTE\nTWO", style, &[(attached(Attach::Top), LEFT)]);
            let t = l.text.as_ref().unwrap();
            assert!(l.outline.is_empty());
            let landing = egui::pos2(t.rect.left(), t.rect.top() + 1.0 + t.first_line / 2.0);
            assert_eq!(l.leaders[0].landing, landing);
            let reach = Leader::SHOULDER as f32 * PT_PER_MM;
            assert_eq!(
                l.leaders[0].points,
                [LEFT, landing - vec2(reach, 0.0), landing]
            );
            let painter = painter();
            let pen = crate::annotations::Recorder::new(&painter);
            let colors = AnnotationColors::new(false);
            paint_annotation(
                &pen,
                &l,
                AnnotationState::Normal,
                &colors,
                &DimStyle::default(),
            );
            let rec = pen.take();
            let r = t.rect.expand(2.0);
            let corners = vec![
                r.left_top(),
                r.right_top(),
                r.right_bottom(),
                r.left_bottom(),
            ];
            use crate::annotations::Recorded;
            assert!(rec.contains(&Recorded::Mask(corners.clone())), "{frame:?}");
            let mut outline = corners;
            outline.push(outline[0]);
            let boxed = rec.contains(&Recorded::Line(outline, 1.0));
            assert_eq!(boxed, frame == NoteFrame::Box);
            if frame == NoteFrame::Rounded {
                let k = (r.height().min(r.width()) * 0.3).min(6.0);
                let round = rec.iter().find_map(|x| match x {
                    Recorded::Line(p, _) if p.len() == 29 => Some(p),
                    _ => None,
                });
                let round = round.expect("its outline");
                assert!(round[0].distance(r.right_top() - vec2(k, 0.0)) < 1e-3);
            }
        }
    }

    #[test]
    fn a_leaders_end_has_its_own_size() {
        let mut l = attached(Attach::Top);
        l.end = LeaderEnd::OpenDot;
        l.size = Some(5.0);
        let n = note("N", NoteStyle::default(), &[(l, LEFT)]);
        let len = 5.0 * PT_PER_MM;
        assert_eq!(n.leaders[0].size, Some(len));
        let painter = painter();
        let pen = crate::annotations::Recorder::new(&painter);
        let stroke = Stroke::new(1.0, Color32::BLACK);
        paint_leader(
            &pen,
            &n.leaders[0],
            stroke,
            Color32::BLACK,
            &DimStyle::default(),
        );
        let rec = pen.take();
        let [
            crate::annotations::Recorded::Line(shaft, _),
            crate::annotations::Recorded::Line(ring, _),
        ] = &rec[..]
        else {
            panic!("{rec:?}");
        };
        // The line stops at the ring's edge.
        let r = len / 3.5;
        assert!((shaft[0].distance(LEFT) - r).abs() < 1e-3);
        assert!(ring.iter().all(|p| (p.distance(LEFT) - r).abs() < 1e-3));
        // Taken onto a canvas at twice the size, it is twice as big.
        let z = Zoom {
            c: Pos2::ZERO,
            k: 2.0,
        };
        assert_eq!(n.mapped(&z).leaders[0].size, Some(len * 2.0));
    }

    /// A note in `style` on a sheet's paper, laid out and recorded.
    fn recorded(text: &str, style: &NoteStyle) -> (NoteLayout, Vec<crate::annotations::Recorded>) {
        let painter = painter();
        let at = Pos2::new(200.0, 150.0);
        let tips = [(attached(Attach::Middle), Pos2::new(20.0, 300.0), None)];
        let id = AnnotationId(1);
        let layout = layout_note(&painter, id, text, at, &tips, style, 12.0, Sizing::Paper);
        let recorder = crate::annotations::Recorder::new(&painter);
        let colors = AnnotationColors::new(false);
        let draft = DimStyle::default();
        paint_annotation(&recorder, &layout, AnnotationState::Normal, &colors, &draft);
        (layout, recorder.take())
    }

    /// The texts recorded: where each starts, what it says and whether it is bold.
    fn texts(all: &[crate::annotations::Recorded]) -> Vec<(Pos2, f32, String, bool)> {
        let text = |r: &crate::annotations::Recorded| match r {
            crate::annotations::Recorded::Text {
                baseline,
                angle,
                text,
                bold,
                ..
            } => Some((*baseline, *angle, text.trim_end().to_owned(), *bold)),
            _ => None,
        };
        all.iter().filter_map(text).collect()
    }

    #[test]
    fn a_numbered_note_numbers_each_paragraph() {
        let style = NoteStyle {
            list: NoteList::Numbers,
            wrap: Some(40.0),
            ..NoteStyle::default()
        };
        let words = "Fix\nPaint every face of the frame twice before it goes up\n\nClean";
        let (layout, all) = recorded(words, &style);
        let texts = texts(&all);
        let number = |t: &str| t.ends_with('.') && t.len() == 2;
        let (numbers, lines): (Vec<_>, Vec<_>) = texts.iter().partition(|t| number(&t.2));
        let said: Vec<&str> = numbers.iter().map(|t| t.2.as_str()).collect();
        assert_eq!(
            said,
            ["1.", "2.", "3."],
            "none on a wrapped line or an empty one"
        );
        assert!(lines.len() > 3, "the second wraps: {lines:?}");
        // The words share one left edge, the numbers clear of it; each number is on the line
        // its paragraph starts on.
        let left = lines[0].0.x;
        assert!(
            lines.iter().all(|t| (t.0.x - left).abs() < 0.6),
            "{lines:?}"
        );
        assert!(numbers.iter().all(|t| t.0.x < left - 5.0));
        for (number, first) in numbers.iter().zip(["Fix", "Paint", "Clean"]) {
            let line = lines.iter().find(|t| t.2.starts_with(first)).unwrap();
            assert!((line.0.y - number.0.y).abs() < 0.1, "{first}");
        }
        // All of it is in the note's box.
        let rect = layout.text.unwrap().rect;
        assert!(
            texts.iter().all(|t| rect.contains(t.0)),
            "{rect:?} {texts:?}"
        );
    }

    #[test]
    fn a_turned_note_draws_its_lines_at_its_angle() {
        let style = NoteStyle {
            angle: 30.0,
            frame: NoteFrame::Box,
            mask: true,
            ..NoteStyle::default()
        };
        let (layout, all) = recorded("Upper\nLower", &style);
        let turned = -30f32.to_radians();
        let texts = texts(&all);
        assert!(!texts.is_empty());
        assert!(
            texts.iter().all(|t| (t.1 - turned).abs() < 1e-4),
            "{texts:?}"
        );
        // One line under the other, square to the way they read.
        let along = egui::Vec2::angled(turned);
        let step = texts[1].0 - texts[0].0;
        assert!(
            step.dot(along).abs() < 1.0 && step.dot(along.rot90()) < -5.0,
            "{step:?}"
        );
        let t = layout.text.as_ref().unwrap();
        assert!((t.center - Pos2::new(200.0, 150.0)).length() < 1e-3);
        // The paper behind it, and its frame, turn with it; its leader ends on the frame.
        let corners = t.corners(FRAME_ROOM);
        let mask = all.iter().find_map(|r| match r {
            crate::annotations::Recorded::Mask(p) => Some(p.clone()),
            _ => None,
        });
        assert_eq!(mask, Some(corners.to_vec()));
        let land = layout.leaders[0].landing;
        let corners = t.corners(0.0);
        let on = |a: Pos2, b: Pos2| {
            let (d, v) = ((b - a).normalized(), land - a);
            (v - d * v.dot(d)).length() < 0.6
        };
        let sides = corners.iter().zip(corners.iter().cycle().skip(1));
        assert!(
            sides.into_iter().any(|(a, b)| on(*a, *b)),
            "{land:?} {corners:?}"
        );
        // It is picked where it is, not at the corners of the box round it.
        assert!(layout.hit(t.center + along * (t.half.x - 1.0)));
        assert!(!t.contains(t.rect.left_top() + vec2(1.0, 1.0), 0.0));
    }

    #[test]
    fn bold_on_part_of_a_note_draws_two_sections() {
        let mut style = NoteStyle::default();
        style.set_part(drift_core::note_runs::RunKind::Bold, 4..10, true);
        let (_, all) = recorded("SEE DETAIL", &style);
        let texts = texts(&all);
        let said: Vec<_> = texts.iter().map(|t| (t.2.as_str(), t.3)).collect();
        assert_eq!(said, [("SEE", false), ("DETAIL", true)]);
        assert!((texts[0].0.y - texts[1].0.y).abs() < 0.01);
        assert!(texts[1].0.x > texts[0].0.x + 15.0, "{texts:?}");
    }

    /// A note with nothing new set is one text a line, as it always was; twice the spacing puts
    /// its lines twice as far apart, the first where the note's top is.
    #[test]
    fn spacing_steps_the_lines_of_a_note() {
        let (_, plain) = recorded("One\nTwo\nThree", &NoteStyle::default());
        let wide = NoteStyle {
            spacing: Some(2.0),
            ..NoteStyle::default()
        };
        let (layout, wide) = recorded("One\nTwo\nThree", &wide);
        let step = |all: &[crate::annotations::Recorded]| {
            let t = texts(all);
            assert_eq!(t.len(), 3);
            (t[1].0.y - t[0].0.y, t[2].0.y - t[1].0.y, t[0].0.y)
        };
        let (a, b, _) = step(&plain);
        let (c, d, first) = step(&wide);
        assert!(
            (c / a - 2.0).abs() < 0.1 && (d / b - 2.0).abs() < 0.1,
            "{a} {b} {c} {d}"
        );
        let top = layout.text.unwrap().rect.top();
        assert!(
            (first - top) < 1.3 * a,
            "no room over the first line: {first} {top}"
        );
    }

    /// An underline is drawn under the words it is for, and no further.
    #[test]
    fn an_underlined_part_has_a_line_under_it() {
        let mut style = NoteStyle::default();
        style.set_part(drift_core::note_runs::RunKind::Underline, 4..10, true);
        let (_, all) = recorded("SEE DETAIL A", &style);
        let under = all.iter().find_map(|r| match r {
            crate::annotations::Recorded::Text {
                piece: Some(p),
                text,
                ..
            } if p.underline.is_some() => Some(text.trim().to_owned()),
            _ => None,
        });
        assert_eq!(under.as_deref(), Some("DETAIL"));
        // Under all of a note, it runs on through a bold word and the spaces round it.
        let mut style = NoteStyle {
            underline: true,
            ..NoteStyle::default()
        };
        style.set_part(drift_core::note_runs::RunKind::Bold, 4..10, true);
        let painter = painter();
        let t = set_text(
            &painter,
            "SEE DETAIL A".into(),
            Pos2::ZERO,
            &style,
            12.0,
            1e4,
        );
        let pieces = t.pieces(&t.set(&painter, Color32::WHITE)).unwrap();
        let lines: Vec<_> = pieces
            .placed(&|p| (p.galley(&painter, &pieces, Color32::WHITE).0, 1.0))
            .into_iter()
            .filter_map(|p| p.1)
            .collect();
        assert_eq!(lines.len(), 3);
        assert!(
            lines.windows(2).all(|w| (w[0][1] - w[1][0]).abs() < 0.01),
            "{lines:?}"
        );
    }
}
