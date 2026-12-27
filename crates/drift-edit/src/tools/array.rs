//! Array: set an array out on the canvas (#874), from the Array section, B there, or a drag of
//! one of its handles. The pointer carries the base point: from the source's to the pointer is
//! the spacing, or with Tab the whole length, the last copy landing there; round a center, the
//! pointer is the center. B picks another base point; a value can be typed, the pointer then
//! giving the direction. On a point of the drawing, the end or the center is tied to it and
//! goes where it does (with automatic relations on; Ctrl only places it). A click or Enter sets it; Esc leaves the array as it was.

use super::*;
use crate::arrays::{CanvasSet, OnCanvas};
use drift_core::{ArrayLayout, InstanceId, Sizing};

/// How near an eighth of a turn, in degrees, the pointer's direction sticks to it.
const STICK: f64 = 3.0;

#[derive(Default)]
pub struct ArrayTool {
    /// Where the base goes now, for the overlay.
    from: Option<DVec2>,
    to: Option<DVec2>,
    picking_base: bool,
    typed: Option<f64>,
    /// It goes along a path already: there is no direction to it, nor a length.
    has_path: bool,
    /// The value being set, for the readout and the typed field.
    set: Option<CanvasSet>,
    readout: String,
    /// The point it would be tied to, set here.
    tie: Option<EntityId>,
    /// Picking a path: the pointer is on one, or why not on that.
    on_path: bool,
    why_not: Option<String>,
    /// The block copies of the array being changed: they move, so nothing snaps to them.
    own: BTreeSet<InstanceId>,
}

impl ArrayTool {
    /// Where the pointer puts the base: a snap, or the pointer, stuck to an eighth of a turn
    /// from the base, or to the way the row goes already (`own`, in degrees), when it is near
    /// one.
    fn target(p: &Pointer, base: Option<DVec2>, own: Option<f64>, center: bool) -> DVec2 {
        if let Some(s) = p.exact_snap() {
            return s.at;
        }
        let at = p.pos();
        let Some(base) = base.filter(|_| !center && !p.alt) else {
            return at;
        };
        let way = at - base;
        let degrees = way.to_angle().to_degrees();
        let off = |to: f64| {
            let d = (degrees - to).rem_euclid(360.0);
            d.min(360.0 - d)
        };
        let eighth = (degrees / 45.0).round() * 45.0;
        let near = (own.into_iter().chain([eighth]))
            .min_by(|a, b| off(*a).total_cmp(&off(*b)))
            .filter(|to| off(*to) <= STICK);
        let Some(near) = near else {
            return at;
        };
        let along = drift_core::blocks::exact_rotor(near).normalize_or_zero();
        base + along * way.dot(along)
    }

    fn follow(&mut self, p: &Pointer, ed: &mut Editor) {
        // (Once it is set, the pointer has no more say.)
        let Some(mut on) = ed.array_on_canvas.take_if(|on| !on.done) else {
            return;
        };
        self.as_it_is(&mut on, ed);
        self.set = Some(on.set);
        if let Some(a) = on.id.and_then(|id| ed.doc.array(id)) {
            self.own = a.made.blocks.values().copied().collect();
        }
        self.from = ed.array_base(&on.array);
        self.tie = None;
        self.has_path = !on.array.layout.path().is_empty();
        if on.set == CanvasSet::Path {
            self.along(&mut on, p, ed);
            ed.array_on_canvas = Some(on);
            return;
        }
        if self.picking_base {
            self.to = None;
        } else {
            // (The way its copies go: backwards, by a spacing below 0, isn't its direction.)
            let across = matches!(on.set, CanvasSet::AcrossSpacing | CanvasSet::AcrossLength);
            let own = on.id.and_then(|_| {
                let steps = ed.array_steps(&on.array).ok()?;
                match steps.step {
                    drift_core::Step::Move(_) if across => Some(steps.across),
                    drift_core::Step::Move(d) => Some(d),
                    _ => None,
                }
            });
            let own = own.map(|d| d.to_angle().to_degrees());
            // (Along a path there is no direction to stick to.)
            let free = on.set == CanvasSet::Center || !on.array.layout.path().is_empty();
            let to = Self::target(p, self.from, own, free);
            self.to = Some(to);
            // (Ctrl only places it there. A length typed is that long, wherever the pointer is.)
            let ties = p.relations && !p.command && self.typed.is_none();
            let at = p.snapped_point().filter(|_| ties);
            self.tie = ed.array_tie(on.set, at);
            on.array = ed.array_set_to(&on.array, on.set, to, self.typed, self.tie);
            self.readout = readout(ed, &on, p);
            if self.tie.is_some() {
                self.readout.push_str(" · tied to the point");
            }
        }
        ed.array_on_canvas = Some(on);
    }

    /// Along the curve the pointer is on, with those joined to it; on none, as it was last.
    fn along(&mut self, on: &mut OnCanvas, p: &Pointer, ed: &mut Editor) {
        (self.from, self.to) = (None, None);
        let (a, doc) = (&on.array, &ed.doc);
        let curve = ed.index.pick(p.raw, p.tolerance, |id| {
            doc.get(id).is_some_and(|e| !e.kind.is_point())
                && !a.source.contains(&id)
                // (Not its own copies, which are over the path as it is shown along another.)
                && (on.id.is_none() || ed.array_of(id) != on.id)
                && ed.can_stay_picked(id)
        });
        ed.hovered = curve;
        ed.highlight.clear();
        self.why_not = None;
        self.readout.clear();
        if let Some(c) = curve {
            match ed.array_along(&on.array, c, on.other_way) {
                Ok(layout) => {
                    ed.highlight.extend(layout.path());
                    on.array.layout = layout;
                    let n = ed.array_steps(&on.array).map_or(0, |s| s.count);
                    self.readout = format!("{n} along this");
                }
                Err(e) => self.why_not = Some(e.to_string()),
            }
        }
        self.on_path = curve.is_some() && self.why_not.is_none();
    }

    /// The array being changed as it is in the drawing now (its count typed meanwhile, say),
    /// but for the base point picked.
    fn as_it_is(&self, on: &mut OnCanvas, ed: &Editor) {
        if let Some(a) = on.id.and_then(|id| ed.doc.array(id)) {
            let base = on.array.base;
            // (One about to go along a path has its sizing from the panel.)
            let layout = (on.set == CanvasSet::Path).then(|| on.array.layout.clone());
            on.array = a.clone();
            on.array.base = base;
            if let Some(l) = layout {
                on.array.layout = l;
            }
        }
    }

    fn confirm(&mut self, ed: &mut Editor) {
        let Some(mut on) = ed.array_on_canvas.take() else {
            ed.out.tool_done = true;
            return;
        };
        self.as_it_is(&mut on, ed);
        if on.set == CanvasSet::Path && !self.on_path {
            let why = self.why_not.clone();
            let why = why.unwrap_or_else(|| "click a line or a curve to go along".into());
            ed.out.notice = Some(format!("Array: {why}"));
            ed.array_on_canvas = Some(on);
            return;
        }
        if let Some(to) = self.to {
            on.array = ed.array_set_to(&on.array, on.set, to, self.typed, self.tie);
        }
        if let Err(e) = ed.array_steps(&on.array) {
            ed.out.notice = Some(format!("Array: {e}"));
            ed.array_on_canvas = Some(on);
            return;
        }
        ed.out.tool_done = true;
        if on.set == CanvasSet::Path {
            ed.highlight.clear();
        }
        match on.id {
            Some(id) => {
                let to = on.array;
                let set = ed.edit_array(id, "Array", |a| {
                    (a.layout, a.base, a.ties) = (to.layout, to.base, to.ties);
                });
                if let Err(e) = set {
                    ed.out.notice = Some(e.to_string());
                }
            }
            None => {
                on.done = true;
                ed.array_on_canvas = Some(on);
            }
        }
    }
}

/// What the pointer has set, beside it.
fn readout(ed: &Editor, on: &OnCanvas, p: &Pointer) -> String {
    let length = |v: f64| p.units.format_readout(v);
    let steps = ed.array_steps(&on.array).ok();
    let (first, second) = steps.as_ref().map_or((0, 0), |s| (s.count, s.rows));
    let (sizing, clear, count, step) = match &on.array.layout {
        ArrayLayout::Circular { center: [x, y], .. } => {
            return format!("Center {}, {}", length(x.value), length(y.value));
        }
        ArrayLayout::Path { sizing, .. } => {
            let far = sizing.clone().spacing_mut().map_or(0.0, |v| v.value);
            return format!("Spacing {} · {first}", length(far));
        }
        ArrayLayout::Linear {
            across: Some(x), ..
        } if matches!(on.set, CanvasSet::AcrossSpacing | CanvasSet::AcrossLength) => {
            let step = steps.as_ref().map_or(0.0, |s| s.across.length());
            (&x.sizing, x.clear, second, step)
        }
        ArrayLayout::Linear { sizing, clear, .. } => {
            let step = steps.as_ref().map_or(0.0, |s| match s.step {
                drift_core::Step::Move(d) => d.length(),
                _ => 0.0,
            });
            (sizing, *clear, first, step)
        }
    };
    let next = matches!(on.set, CanvasSet::Spacing | CanvasSet::AcrossSpacing);
    match sizing {
        Sizing::Spacing { spacing, .. } if next => {
            let gap = if clear { "Gap" } else { "Spacing" };
            format!("{gap} {} · {count}", length(spacing.value))
        }
        Sizing::Spacing { .. } => {
            let reach = step * f64::from(count.max(1) - 1);
            format!("Length {} · {count}", length(reach))
        }
        Sizing::Length { length: l, .. } | Sizing::Fill { length: l, .. } => {
            format!("Length {} · {count}", length(l.value))
        }
    }
}

impl Tool for ArrayTool {
    fn kind(&self) -> ToolKind {
        ToolKind::Array
    }

    fn hint(&self) -> String {
        if self.picking_base {
            return "Click the array's base point · Esc keeps the one it has".into();
        }
        match self.set {
            Some(CanvasSet::Path) => {
                "Click a line or a curve to array along, with those joined to it · Esc cancels"
            }
            _ if self.has_path => {
                "Click where on the path the next copy goes, or type the spacing · B: base \
                 point · Esc cancels"
            }
            Some(CanvasSet::Center) => "Click the center to array round · Esc cancels",
            Some(CanvasSet::Length | CanvasSet::AcrossLength) => {
                "Click where the last copy goes, or type the length · Tab: the spacing · B: \
                 base point · Alt: any direction · Esc cancels"
            }
            _ => {
                "Click where the next copy goes, or type the spacing · Tab: the whole length · \
                 B: base point · Alt: any direction · Esc cancels"
            }
        }
        .into()
    }

    fn is_busy(&self) -> bool {
        true
    }

    fn wants_snap(&self) -> bool {
        self.set != Some(CanvasSet::Path)
    }

    /// (The pointer isn't held on the canvas while a path is picked: it is free to go to the
    /// panel and back.)
    fn is_modal(&self) -> bool {
        !matches!(self.set, None | Some(CanvasSet::Path))
    }

    fn handle(&mut self, input: Input, ed: &mut Editor) {
        let dragged = ed.array_on_canvas.as_ref().is_some_and(|on| on.dragged);
        match input {
            Input::Hover(p) | Input::Drag(p) | Input::DragStart(p, _) => self.follow(&p, ed),
            Input::Click(p, _) if self.picking_base => {
                if let Some(mut on) = ed.array_on_canvas.take() {
                    on.array.base = ed.array_base_at(&on.array, p.pos());
                    ed.array_on_canvas = Some(on);
                }
                self.picking_base = false;
            }
            Input::Click(p, _) => {
                self.follow(&p, ed);
                self.confirm(ed);
            }
            Input::DragEnd(p, _) if dragged => {
                self.follow(&p, ed);
                self.confirm(ed);
            }
            Input::Finish if !self.picking_base => self.confirm(ed),
            _ => {}
        }
    }

    fn cancel(&mut self, ed: &mut Editor) -> bool {
        if std::mem::take(&mut self.picking_base) {
            return true;
        }
        // (One set, on its way to being made as the tool is put down, isn't given up.)
        if ed.array_on_canvas.as_ref().is_none_or(|on| on.done) {
            return false;
        }
        if self.set == Some(CanvasSet::Path) {
            ed.highlight.clear();
        }
        ed.array_on_canvas = None;
        ed.out.tool_done = true;
        true
    }

    fn secondary_click(&mut self, ed: &mut Editor) {
        self.cancel(ed);
    }

    fn key(&mut self, key: ToolKey, pointer: Option<&Pointer>, ed: &mut Editor) -> bool {
        let Some(on) = &mut ed.array_on_canvas else {
            return false;
        };
        match (key, on.set) {
            (_, CanvasSet::Center | CanvasSet::Path) => return false,
            (ToolKey::Next, _) if !on.array.layout.path().is_empty() => return false,
            (ToolKey::B, _) => self.picking_base = true,
            (ToolKey::Next, CanvasSet::Spacing) => on.set = CanvasSet::Length,
            (ToolKey::Next, CanvasSet::Length) => on.set = CanvasSet::Spacing,
            (ToolKey::Next, CanvasSet::AcrossSpacing) => on.set = CanvasSet::AcrossLength,
            (ToolKey::Next, CanvasSet::AcrossLength) => on.set = CanvasSet::AcrossSpacing,
            _ => return false,
        }
        self.typed = None;
        self.set = Some(on.set);
        if let Some(p) = pointer {
            self.follow(p, ed);
        }
        true
    }

    fn fields(&self) -> &'static [&'static str] {
        match self.set {
            _ if self.picking_base => &[],
            Some(CanvasSet::Spacing | CanvasSet::AcrossSpacing) => &["Spacing"],
            Some(CanvasSet::Length | CanvasSet::AcrossLength) => &["Length"],
            _ => &[],
        }
    }

    fn set_typed(&mut self, values: [Option<f64>; 2]) {
        self.typed = values[0].filter(|v| *v > 0.0);
    }

    fn commit_typed(&mut self, pointer: &Pointer, ed: &mut Editor) {
        self.follow(pointer, ed);
        self.confirm(ed);
    }

    fn overlay(&self) -> Option<Overlay> {
        Some(Overlay::Move {
            base: self.from.filter(|_| self.set != Some(CanvasSet::Center))?,
            to: self.to,
        })
    }

    fn measurement(&self, _pointer: &Pointer) -> Option<String> {
        (!self.picking_base && !self.readout.is_empty()).then(|| self.readout.clone())
    }

    fn snap_excludes(&self, ed: &Editor, id: EntityId) -> bool {
        let of = ed.array_on_canvas.as_ref().and_then(|on| on.id);
        of.is_some() && ed.array_of(id) == of
    }

    fn snap_excludes_copy(&self, id: InstanceId) -> bool {
        self.own.contains(&id)
    }

    fn snap_from(&self) -> Option<DVec2> {
        self.from.filter(|_| !self.picking_base)
    }

    fn preview_hides(&self, ed: &Editor) -> BTreeSet<EntityId> {
        ed.array_on_canvas
            .as_ref()
            .and_then(|on| ed.doc.array(on.id?))
            .map(|a| a.made.entities().collect())
            .unwrap_or_default()
    }

    fn editor_preview(&self, ed: &Editor) -> Vec<SketchItem> {
        let Some(on) = &ed.array_on_canvas else {
            return Vec::new();
        };
        let Ok(steps) = ed.array_steps(&on.array) else {
            return Vec::new();
        };
        let a = &on.array;
        ed.array_preview(&a.source, &a.blocks, &on.riders, &steps, &a.skip)
    }
}
