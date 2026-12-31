//! Dimensions and notes as they are drawn: the box a note's text takes up, and what a view's
//! crop cuts off.

use drift_core::{
    Annotation, AnnotationId, AnnotationRef, Bounds, ConstraintId, DVec2, Document, DraftStyle,
    NoteStyle, Shape, Sheet, SheetAnnotation, SheetAnnotationId, SheetId, View, ViewId,
};
use drift_render::Camera;
use eframe::egui::{Painter, Pos2, Rect, vec2};
use serde_json::{Value, json};

use super::{Session, args};
use crate::annotations::{AnnoSpace, PT_PER_MM};
use crate::overlay::ScreenMap;
use crate::sheet_notes::{Named, SheetFields, SheetLayout, SheetShape};

/// The way a page has `center` in its middle at 1 : `n`.
fn space_at(center: DVec2, n: f64) -> AnnoSpace {
    let map = ScreenMap {
        rect: Rect::from_center_size(Pos2::ZERO, vec2(1.0, 1.0)),
        camera: Camera {
            turn: drift_core::QuarterTurn::None,
            center,
            scale: f64::from(PT_PER_MM) / n,
        },
    };
    AnnoSpace::sheet(&map, n)
}

/// An edge of a note's text, or its middle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Edge {
    Left,
    Center,
    Right,
}

impl Edge {
    /// How far along the text it is from the middle, as a part of half its width.
    fn along(self) -> f64 {
        match self {
            Edge::Left => -1.0,
            Edge::Center => 0.0,
            Edge::Right => 1.0,
        }
    }

    pub(super) fn parse(name: &str) -> Result<Self, String> {
        Ok(match name {
            "left" => Edge::Left,
            "center" | "centre" => Edge::Center,
            "right" => Edge::Right,
            other => return Err(format!("unknown edge `{other}` (left, center or right)")),
        })
    }

    pub(super) fn of(align: drift_core::TextAlign) -> Self {
        match align {
            drift_core::TextAlign::Left => Edge::Left,
            drift_core::TextAlign::Center => Edge::Center,
            drift_core::TextAlign::Right => Edge::Right,
        }
    }
}

/// How big a note's text is: half its box, as it is before it is turned, and the turn. In mm
/// where the note is (the model's, or the paper's).
#[derive(Clone, Copy, Debug)]
pub(super) struct Size {
    half: DVec2,
    angle: f64,
}

impl Size {
    /// `text` in `style`, in the drafting style `draft`, in a drawing at 1 : `n` (1 on paper).
    fn of(painter: &Painter, text: &str, style: &NoteStyle, draft: &DraftStyle, n: f64) -> Self {
        let space = space_at(DVec2::ZERO, 1.0);
        let level = NoteStyle {
            angle: 0.0,
            ..style.clone()
        };
        let font = space.style(draft).text;
        let id = AnnotationId(0);
        let laid = crate::notes::layout_note(
            painter,
            id,
            text,
            Pos2::ZERO,
            &[],
            &level,
            font,
            space.sizing,
        );
        let half = laid.text.map_or(DVec2::ZERO, |t| {
            let half = t.half - crate::notes::TEXT_ROOM;
            DVec2::new(f64::from(half.x), f64::from(half.y))
        });
        Size {
            half: half * n / f64::from(PT_PER_MM),
            angle: style.angle,
        }
    }

    /// A model note's.
    pub(super) fn of_model(
        painter: &Painter,
        doc: &Document,
        id: AnnotationId,
        a: &Annotation,
    ) -> Option<Self> {
        let Annotation::Note { text, style, .. } = a else {
            return None;
        };
        let draft = doc.draft_style_for(AnnotationRef::Annotation(id));
        Some(Self::of(
            painter,
            text,
            style,
            &draft,
            doc.draft_style().scale,
        ))
    }

    /// A sheet note's, its `{fields}` filled as it prints.
    pub(super) fn of_sheet(
        painter: &Painter,
        doc: &Document,
        (sheet, sh): (SheetId, &Sheet),
        a: &SheetAnnotation,
    ) -> Option<Self> {
        let SheetAnnotation::Note {
            text,
            leaders,
            style,
            reads,
            keynote,
            ..
        } = a
        else {
            return None;
        };
        let names = Named {
            view: *reads,
            keynote: *keynote,
        };
        let on = SheetFields::at(doc, sh, sheet);
        let (text, style) = on.fill_note(text, style, leaders, names);
        let draft = a.look().apply(&doc.draft_style());
        Some(Self::of(painter, &text, &style, &draft, 1.0))
    }

    fn axes(&self) -> (DVec2, DVec2) {
        let along = DVec2::from_angle(self.angle.to_radians());
        (along, along.perp())
    }

    /// From the text's middle to the middle of `edge`.
    pub(super) fn edge_from_middle(&self, edge: Edge) -> DVec2 {
        self.axes().0 * (edge.along() * self.half.x)
    }

    /// From the text's middle to `edge`, at the height its leader lands at: the top (its
    /// first line), the middle or the bottom.
    pub(super) fn hold_from_middle(&self, edge: Edge, attach: Option<drift_core::Attach>) -> DVec2 {
        use drift_core::Attach;
        let up = match attach.unwrap_or_default() {
            Attach::Top | Attach::Underline => 1.0,
            Attach::Middle => 0.0,
            Attach::Bottom => -1.0,
        };
        self.edge_from_middle(edge) + self.axes().1 * (up * self.half.y)
    }

    /// The box the text takes up with its middle at `at`.
    pub(super) fn bounds(&self, at: DVec2) -> Bounds {
        let (x, y) = self.axes();
        let reach = (x * self.half.x).abs() + (y * self.half.y).abs();
        Bounds {
            min: at - reach,
            max: at + reach,
        }
    }
}

/// Something new in the model that a view's crop could cut.
#[derive(Clone, Copy, Debug)]
pub(super) enum New {
    Dimension(ConstraintId),
    Note(AnnotationId),
}

/// A view as it is somewhere: on a sheet, in its own crop there if it has one, or on none.
struct Seen {
    id: ViewId,
    sheet: Option<SheetId>,
    view: View,
}

impl Seen {
    fn all(doc: &Document) -> Vec<Self> {
        let mut out = Vec::new();
        for (id, v) in doc.views() {
            let placed = doc.placements(id).filter_map(|(sheet, k)| {
                let port = doc.sheet(sheet)?.viewports.get(k)?;
                Some(Seen {
                    id,
                    sheet: Some(sheet),
                    view: doc.framed(port)?.into_owned(),
                })
            });
            let from = out.len();
            out.extend(placed);
            if out.len() == from {
                out.push(Seen {
                    id,
                    sheet: None,
                    view: v.clone(),
                });
            }
        }
        out
    }

    fn holds(&self, b: Bounds, slack: f64) -> bool {
        let crop = self.view.crop();
        if self.view.is_round() {
            let far = (b.min - crop.center())
                .abs()
                .max((b.max - crop.center()).abs());
            return far.length() <= crop.size().min_element() * 0.5 + slack;
        }
        (b.min + slack).cmpge(crop.min).all() && (b.max - slack).cmple(crop.max).all()
    }
}

fn touches(a: Bounds, b: Bounds) -> bool {
    a.min.cmple(b.max).all() && b.min.cmple(a.max).all()
}

/// Whether the view shows `new`, and what it is on: a dimension with all it measures at least
/// partly in the crop, a note with what it points at (or, with no leader, itself) in it.
fn shows(doc: &Document, seen: &Seen, new: New) -> bool {
    let v = &seen.view;
    let crop = v.crop();
    let inside = |p: DVec2| p.cmpge(crop.min).all() && p.cmple(crop.max).all();
    match new {
        New::Dimension(id) => {
            let Some(c) = doc.constraint(id) else {
                return false;
            };
            let at = |e| match doc.shape(e) {
                Some(Shape::Point(p)) => inside(p),
                Some(shape) => touches(shape.bounds(), crop),
                None => doc.ref_point(e).is_some_and(inside),
            };
            v.dimensions
                && c.entities().all(at)
                && doc.view_could_print_with(seen.id, id, &doc.left_out(v))
        }
        New::Note(id) => {
            let Some(a @ Annotation::Note { leaders, .. }) = doc.annotation(id) else {
                return false;
            };
            let r = AnnotationRef::Annotation(id);
            let tips: Vec<DVec2> = (leaders.iter())
                .filter_map(|l| doc.anchor_pos(&l.to))
                .collect();
            let on = match tips.is_empty() {
                true => drift_edit::labels::label_world(doc, a).is_some_and(inside),
                false => tips.into_iter().all(inside),
            };
            v.notes && on && doc.shown(r).sheets && doc.mark_in_view(r, seen.id, v.scale)
        }
    }
}

/// The box round all that a view draws of `new` (its text and its lines), in the model.
fn drawn(painter: &Painter, doc: &Document, v: &View, new: New) -> Option<Bounds> {
    let space = space_at(v.center, v.scale);
    let (shape, style) = match new {
        New::Dimension(id) => {
            let c = doc.constraint(id)?;
            let placed = space.placement(doc, id);
            let laid = space.layout_dimension(painter, doc, Some(id), c, placed)?;
            let style = doc.draft_style_for(AnnotationRef::Dimension(id));
            (SheetShape::Dimension(Box::new(laid)), style)
        }
        New::Note(id) => {
            let laid = space.layout_annotations(painter, doc);
            let laid = laid.into_iter().find(|l| l.id == id)?;
            let style = doc.draft_style_for(AnnotationRef::Annotation(id));
            (SheetShape::Note(laid), style)
        }
    };
    let laid = SheetLayout {
        id: SheetAnnotationId(0),
        shape,
        space: space.clone(),
        style,
    };
    let rect = laid.drawn_rect();
    if !rect.is_finite() {
        return None;
    }
    let mut b = Bounds::from_point(space.map.to_world(rect.min));
    b.include(space.map.to_world(rect.max));
    Some(b)
}

/// Less than this over the edge of a crop isn't cut (paper mm).
const SLACK: f64 = 0.1;

/// Which of `new` no view shows whole, though some show what it is on: which views cut it, and
/// the region each would need.
pub(super) fn cut_off(s: &mut Session, new: &[New]) -> Vec<Value> {
    let views = Seen::all(&s.editor.doc);
    let doc = &s.editor.doc;
    let shown: Vec<(New, Vec<&Seen>)> = (new.iter())
        .map(|n| (*n, views.iter().filter(|v| shows(doc, v, *n)).collect()))
        .filter(|(_, by): &(New, Vec<&Seen>)| !by.is_empty())
        .collect();
    if shown.is_empty() {
        return Vec::new();
    }
    let painter = s.painter();
    crate::output::fonts_known(&s.editor);
    let doc = &s.editor.doc;
    let mut out = Vec::new();
    for (new, by) in shown {
        let mut cut = Vec::new();
        let mut whole = false;
        for v in by {
            let Some(b) = drawn(&painter, doc, &v.view, new) else {
                continue;
            };
            if v.holds(b, SLACK * v.view.scale) {
                whole = true;
                break;
            }
            let mut need = v.view.crop();
            need.include(b.min.floor());
            need.include(b.max.ceil());
            cut.push(json!({
                "view": format!("v{}", v.id.0),
                "name": v.view.name,
                "sheet": v.sheet.map(|id| id.to_string()),
                "region_that_holds_it": super::sheets::bounds_json(need),
            }));
        }
        if whole || cut.is_empty() {
            continue;
        }
        let (id, how) = match new {
            New::Dimension(id) => (
                id.to_string(),
                "bring its line in (set_dimension `label_offset`)",
            ),
            New::Note(id) => (id.to_string(), "move it in (notes update `at`)"),
        };
        let names: Vec<String> = (cut.iter())
            .map(|v| format!("\"{}\"", v["name"].as_str().unwrap_or_default()))
            .collect();
        out.push(json!({
            "warning": format!(
                "{id} is cut off by the crop of {}, the only place that shows what it is on: \
                 {how}, or widen the view (views update `region`)",
                names.join(" and ")
            ),
            "id": id,
            "views": cut,
        }));
    }
    out
}

/// `v` with what no view shows whole of `new` said in it.
pub(super) fn say_cut_off(s: &mut Session, v: &mut Value, new: &[New]) {
    let cut = cut_off(s, new);
    if !cut.is_empty() {
        v["cut_off"] = Value::Array(cut);
    }
}

/// `b` as `[min_x, min_y, max_x, max_y]`.
pub(super) fn box_json(b: Bounds) -> Value {
    json!([
        args::num(b.min.x),
        args::num(b.min.y),
        args::num(b.max.x),
        args::num(b.max.y)
    ])
}
