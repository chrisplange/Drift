//! The Scale command: a modal scale of the selection about a base point, run by the select
//! tool (as Rotate is). Where the pointer is when it starts is 100% (it never jumps): its
//! distance from the base over that distance sets the factor; with the pointer on the base
//! or off the canvas, 100% is where it first moves a little way out (as Blender's S). A
//! factor can be typed; B picks the base; R scales by reference: pick the two ends of a
//! known length, then stretch its far end to where the length should reach (measured from
//! its first end, so it is 100% the moment the second is picked), or type the length it
//! should be. As with the box's handles, dimensions hold the sizes they drive, and Alt
//! scales them too.

use super::*;
use crate::transform::TransformBox;

/// A pointer factor within this of a quarter step (25%, 50%, 75%, 100%, …) sticks to it.
const MAGNET: f64 = 0.02;

/// How far from the base the pointer must be to set 100%: this many picking tolerances, and
/// this much of the size of what scales (from nearer, every small move would be a big step).
const REACH: f64 = 4.0;
const REACH_OF_SIZE: f64 = 0.25;

/// Where a scale by reference is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Reference {
    /// No reference: the factor is the pointer's distance from the base over the 100% one.
    None,
    /// Picking the reference's first point.
    First,
    /// Picking its second point (the first is given).
    Second(DVec2),
    /// The reference: two points, the known length between them. The new length is the
    /// pointer's distance from the first.
    Picked(DVec2, DVec2),
}

pub(super) struct Sizing {
    /// What scales: the selection's transform box (its curves and bounds).
    pub(super) frame: TransformBox,
    pub(super) points: BTreeSet<EntityId>,
    pub(super) base: DVec2,
    pub(super) pointer: DVec2,
    /// The factor the pointer gives.
    pub(super) factor: f64,
    /// The pointer's distance from the base that is 100%: where it was when the scale
    /// began, or (none yet) where it first moves to clear of the base.
    pub(super) reach: Option<f64>,
    /// A typed factor, or (by reference) a typed new length.
    pub(super) typed: Option<f64>,
    pub(super) picking_base: bool,
    pub(super) reference: Reference,
    /// Alt was held at the last input: the dimensions scale too.
    pub(super) dims: bool,
    /// What is applied now: the factor and whether the dimensions went with it.
    pub(super) applied: Option<(f64, bool)>,
}

impl Sizing {
    /// Picking a point (the base or a reference point): nothing is scaled meanwhile.
    pub(super) fn picking(&self) -> bool {
        self.picking_base || matches!(self.reference, Reference::First | Reference::Second(_))
    }

    /// The known length of a picked reference.
    fn reference_length(&self) -> Option<f64> {
        match self.reference {
            Reference::Picked(a, b) => Some(a.distance(b)),
            _ => None,
        }
    }

    /// 100% from `at` if it is far enough from the base to measure from: a few picking
    /// tolerances, and a quarter of the size of what scales, so the factor doesn't race when
    /// the pointer starts on or near the base (just after B, say).
    fn reach_from(&self, at: DVec2, tolerance: f64) -> Option<f64> {
        let d = at.distance(self.base);
        let size = (self.frame.bounds.max - self.frame.bounds.min).max_element();
        (d > (REACH * tolerance).max(REACH_OF_SIZE * size)).then_some(d)
    }

    /// The factor now: typed (a factor, or by reference a new length), else the pointer's.
    pub(super) fn current(&self) -> f64 {
        match (self.typed, self.reference_length()) {
            (Some(length), Some(known)) if known > 0.0 => length / known,
            (Some(factor), _) => factor,
            (None, _) => self.factor,
        }
    }

    /// Follow the pointer: its distance from the base over the 100% distance. Until there is
    /// a 100% distance, the first place clear of the base is it, so the scale starts from
    /// 100% wherever the pointer is. By reference: its distance from the reference's first
    /// point over the known length (the pointer stretches the reference's far end, from 100%
    /// where that end was picked). An exact snap gives an exact factor; otherwise quarter
    /// steps stick.
    pub(super) fn track(&mut self, p: &Pointer) {
        self.dims = p.alt;
        self.pointer = p.exact_snap().map_or(p.raw, |s| s.at);
        // (By reference too: the reference's second end is the grip, as if it were dragged,
        // 100% when it was picked; the known length only sets what a typed length means.)
        let (from, over) = match self.reach {
            Some(reach) => (self.base, reach),
            None => {
                self.reach = self.reach_from(self.pointer, p.tolerance);
                return;
            }
        };
        if over <= 0.0 {
            return;
        }
        let mut f = self.pointer.distance(from) / over;
        if p.exact_snap().is_none() {
            let step = (f * 4.0).round() / 4.0;
            if step > 0.0 && (f - step).abs() <= MAGNET {
                f = step;
            }
        }
        if f > 1e-6 {
            self.factor = f;
        }
    }

    /// Re-apply the scale from the original geometry (if it changed). A scale the drawing
    /// can't take stays at the last one that worked.
    pub(super) fn apply(&mut self, ed: &mut Editor) {
        let f = if self.picking() { 1.0 } else { self.current() };
        let wanted = (f, self.dims);
        if self.applied == Some(wanted) || f <= 1e-6 || !f.is_finite() {
            return;
        }
        ed.doc.rollback();
        ed.doc.begin();
        let scale = DVec2::splat(f);
        let arrays = ed.arrays_moving(&self.frame.ids, &[]);
        let (ids, points) = (&self.frame.ids, &self.points);
        if ed.scale_geometry(ids, points, self.base, scale, self.dims, &arrays) {
            self.applied = Some(wanted);
        } else {
            ed.doc.rollback();
            ed.doc.begin();
            if let Some((f, dims)) = self.applied {
                let scale = DVec2::splat(f);
                ed.scale_geometry(ids, points, self.base, scale, dims, &arrays);
            }
        }
        ed.region_motion = self
            .applied
            .map(|(f, _)| crate::editor::RegionMotion::Scale {
                anchor: self.base,
                scale: DVec2::splat(f),
            });
        ed.sync();
    }
}

impl SelectTool {
    /// Start scaling the selection about the middle of its box. False (with a notice) when
    /// nothing that scales is picked.
    pub(super) fn start_sizing(&mut self, p: Option<&Pointer>, ed: &mut Editor) -> bool {
        if self.drag.is_some() || self.grab.is_some() || self.spin.is_some() {
            return false;
        }
        let (frame, points) = match sizing_frame(ed) {
            Ok(found) => found,
            Err(why) => {
                ed.out.notice = Some(why);
                return true;
            }
        };
        let base = frame.bounds.center();
        ed.doc.begin();
        let mut sizing = Sizing {
            frame,
            points,
            base,
            pointer: base,
            factor: 1.0,
            reach: None,
            typed: None,
            picking_base: false,
            reference: Reference::None,
            dims: false,
            applied: Some((1.0, false)),
        };
        // Where the pointer is now is 100%. (From the rail or a menu there is no pointer on
        // the canvas: 100% is where it comes back to.)
        if let Some(p) = p {
            sizing.pointer = p.raw;
            sizing.reach = sizing.reach_from(p.raw, p.tolerance);
        }
        self.sizing = Some(sizing);
        true
    }

    /// Place the scale: what is shown is what is placed (a factor the drawing can't take
    /// stays at the last one that worked, and says so). A typed factor or length of 0 or
    /// less is refused, and the scale goes on.
    pub(super) fn confirm_sizing(&mut self, ed: &mut Editor) {
        let Some(sizing) = self.sizing.as_mut() else {
            return;
        };
        if sizing.typed.is_some() && !sizing.picking() {
            let f = sizing.current();
            if !(f > 1e-6 && f.is_finite()) {
                let what = if sizing.reference_length().is_some() {
                    "a length"
                } else {
                    "a factor"
                };
                ed.out.notice = Some(format!("Type {what} above 0"));
                sizing.typed = None;
                sizing.apply(ed);
                return;
            }
            // (A typed value is shown once it is placed: apply it first.)
            sizing.apply(ed);
        }
        let Some(sizing) = self.sizing.take() else {
            return;
        };
        let wanted = sizing.current();
        let applied = match sizing.applied {
            Some((f, dims)) if !sizing.picking() && (f - 1.0).abs() > 1e-12 => {
                Some((sizing.base, DVec2::splat(f), dims))
            }
            _ => None,
        };
        if let Some((f, _)) = sizing.applied
            && !sizing.picking()
            && (f - wanted).abs() > 1e-9
        {
            ed.out.notice = Some(format!(
                "Can't scale to {}%: its constraints stop it at {}%",
                trim(wanted * 100.0),
                trim(f * 100.0)
            ));
        }
        // As a handle let go: applied again in one step, and said when dimensions held it.
        super::select::end_scale(ed, &sizing.frame, &sizing.points, applied);
    }

    pub(super) fn cancel_sizing(&mut self, ed: &mut Editor) -> bool {
        if self.sizing.take().is_none() {
            return false;
        }
        ed.region_motion = None;
        ed.doc.rollback();
        ed.sync();
        true
    }

    /// Pointer input during a scale. Returns false when not scaling.
    pub(super) fn sizing_input(&mut self, input: Input, ed: &mut Editor) -> bool {
        let Some(sizing) = &mut self.sizing else {
            return false;
        };
        ed.hovered = None;
        ed.hovered_midpoint = None;
        match input {
            Input::Hover(p) | Input::Drag(p) => {
                if sizing.picking() {
                    sizing.pointer = p.pos();
                } else {
                    sizing.track(&p);
                    sizing.apply(ed);
                }
            }
            Input::Click(p, _) | Input::DragStart(p, _) => {
                let at = p.pos();
                if !sizing.picking() && sizing.dims != p.alt {
                    // (Alt pressed or let go since the pointer last moved.)
                    sizing.dims = p.alt;
                    sizing.apply(ed);
                }
                if sizing.picking_base {
                    sizing.base = at;
                    sizing.pointer = at;
                    sizing.picking_base = false;
                    sizing.factor = 1.0;
                    // (From the new base, 100% is where the pointer first moves out to.)
                    sizing.reach = None;
                    sizing.typed = None;
                    sizing.apply(ed);
                } else {
                    match sizing.reference {
                        Reference::First => {
                            sizing.reference = Reference::Second(at);
                            sizing.pointer = at;
                        }
                        Reference::Second(a) if a.distance(at) > p.tolerance => {
                            sizing.reference = Reference::Picked(a, at);
                            sizing.pointer = at;
                            sizing.typed = None;
                            // The end just picked is the grip: 100% here, and it follows
                            // the pointer out from the base (or, on the base, 100% is
                            // where the pointer first moves out to).
                            sizing.factor = 1.0;
                            sizing.reach = sizing.reach_from(at, p.tolerance);
                            sizing.apply(ed);
                        }
                        Reference::Second(_) => {}
                        Reference::None | Reference::Picked(..) => self.confirm_sizing(ed),
                    }
                }
            }
            Input::Finish => self.confirm_sizing(ed),
            _ => {}
        }
        true
    }

    /// Modal keys during a scale: B picks a new base point; R scales by reference; others
    /// are swallowed.
    pub(super) fn sizing_key(&mut self, key: ToolKey, ed: &mut Editor) -> bool {
        let Some(sizing) = &mut self.sizing else {
            return false;
        };
        match key {
            ToolKey::B => {
                // (A picked reference is kept: only one half picked is dropped.)
                if !matches!(sizing.reference, Reference::Picked(..)) {
                    sizing.reference = Reference::None;
                }
                sizing.picking_base = true;
                sizing.typed = None;
                sizing.apply(ed);
                self.centre = ed.picked_centre(&sizing.frame.ids, None);
            }
            ToolKey::R if !sizing.picking_base => {
                sizing.reference = Reference::First;
                sizing.typed = None;
                sizing.apply(ed);
            }
            _ => {}
        }
        true
    }

    pub(super) fn sizing_overlay(&self) -> Option<Overlay> {
        let sizing = self.sizing.as_ref()?;
        Some(Overlay::Scale {
            base: if sizing.picking_base {
                sizing.pointer
            } else {
                sizing.base
            },
            pointer: sizing.pointer,
            reference: match sizing.reference {
                Reference::Second(a) => Some((a, sizing.pointer)),
                // (The reference as it is scaled: the length it comes to.)
                Reference::Picked(a, b) if !sizing.picking_base => {
                    let f = sizing.current();
                    let to = |q: DVec2| sizing.base + (q - sizing.base) * f;
                    Some((to(a), to(b)))
                }
                Reference::Picked(a, b) => Some((a, b)),
                _ => None,
            },
            factor: (!sizing.picking()).then(|| sizing.current()),
        })
    }

    pub(super) fn sizing_fields(&self) -> Option<&'static [&'static str]> {
        let sizing = self.sizing.as_ref()?;
        Some(if sizing.picking() {
            &[]
        } else if sizing.reference_length().is_some() {
            &["Length"]
        } else {
            &["Factor"]
        })
    }

    pub(super) fn sizing_measurement(&self, p: &Pointer) -> Option<String> {
        let sizing = self.sizing.as_ref()?;
        Some(if sizing.picking_base {
            "Base point".into()
        } else {
            match sizing.reference {
                Reference::First => "Reference: first point".into(),
                Reference::Second(a) => format!(
                    "Reference {}",
                    p.units.format_readout(a.distance(sizing.pointer))
                ),
                _ => {
                    let f = sizing.current();
                    let pct = format!("Scale {}%", trim(f * 100.0));
                    match (sizing.reference_length(), sizing.dims) {
                        (Some(known), _) => format!(
                            "{pct} · {} → {}",
                            p.units.format_readout(known),
                            p.units.format_readout(known * f)
                        ),
                        (None, true) => format!("{pct} (dimensions too)"),
                        (None, false) => pct,
                    }
                }
            }
        })
    }

    pub(super) fn sizing_hint(&self) -> Option<String> {
        let sizing = self.sizing.as_ref()?;
        Some(if sizing.picking_base {
            "Click the base point: it stays put (snaps to points and the centroid) · Esc: cancel"
                .into()
        } else {
            match sizing.reference {
                Reference::First => {
                    "Scale by reference: click the first end of a length you know (snaps) · \
                     Esc: cancel"
                        .into()
                }
                Reference::Second(_) => {
                    "Click the other end of the length you know · Esc: cancel".into()
                }
                Reference::Picked(..) => {
                    "Drag the end you picked to where it should reach (out from the base \
                     grows), or type the length it should be · click / Enter to place · \
                     B: base · Alt: dimensions too · Esc: cancel"
                        .into()
                }
                Reference::None if sizing.reach.is_none() => {
                    "Scale: move away from the base to start (there is 100%) · type a \
                     factor · B: base · R: by reference · Esc: cancel"
                        .into()
                }
                Reference::None => {
                    "Scale: out grows, in shrinks · click / Enter to place · type a factor · \
                     B: base · R: by reference · Alt: dimensions too · Esc: cancel"
                        .into()
                }
            }
        })
    }
}

/// What the Scale command scales, and the points that define it: the picked curves (a
/// lone line or arc too) and standalone points, or a picked area's outline; what follows
/// something else (a wall's faces, an opening, an offset's pieces) goes with what it follows.
/// Otherwise why not.
fn sizing_frame(ed: &mut Editor) -> Result<(TransformBox, BTreeSet<EntityId>), String> {
    if ed.selection.is_empty() {
        return Err(match ed.selected_fill_curves() {
            Some(_) => "Pick the shape's outline to scale it with its fill".into(),
            None if !ed.selected_instances.is_empty() => {
                "Scale works on geometry: a copy of a block keeps its block's size".into()
            }
            None if ed.picks_annotations() => {
                "Scale works on geometry: text and notes keep their size".into()
            }
            None => "Pick the geometry to scale first".into(),
        });
    }
    if !ed.selected_instances.is_empty() || ed.picks_annotations() {
        return Err(
            "Scale works on geometry alone: let go of the copies of blocks, text and notes \
             first"
                .into(),
        );
    }
    let picked: Vec<EntityId> = match ed.region() {
        Some(r)
            if ed
                .selection
                .iter()
                .all(|id| ed.region_curves(&r).contains(id)) =>
        {
            ed.region_curves(&r)
        }
        _ => ed.selection.iter().copied().collect(),
    };
    if ed.refuse_locked(&picked) {
        return Err(ed.out.notice.take().unwrap_or_default());
    }
    if ed.only_offset_pieces(&picked) {
        return Err("An offset follows its source: scale the source".into());
    }
    let moved = ed.movable_ids(&picked);
    if moved.ids.is_empty() {
        return Err(if moved.slides.is_empty() {
            "That follows its wall: pick the wall to scale it".into()
        } else {
            "An opening scales with its wall: pick the wall".into()
        });
    }
    let ids: Vec<EntityId> = moved
        .ids
        .iter()
        .copied()
        .filter(|id| ed.doc.get(*id).is_some_and(|e| !e.kind.is_point()))
        .collect();
    let mut points = ed.doc.defining_points(ids.iter().copied());
    points.extend(
        moved
            .ids
            .iter()
            .copied()
            .filter(|id| ed.doc.get(*id).is_some_and(|e| e.kind.is_point())),
    );
    // Round what is picked (a wall's faces with its centreline).
    let mut bounds = Bounds::EMPTY;
    for id in &picked {
        if let Some(shape) = ed.doc.shape(*id) {
            let b = shape.bounds();
            bounds.include(b.min);
            bounds.include(b.max);
        }
    }
    for p in &points {
        if let Ok(at) = ed.doc.point(*p) {
            bounds.include(at);
        }
    }
    if bounds.is_empty() || (bounds.max - bounds.min).max_element() <= drift_core::tolerance::NONE {
        return Err("A single point has no size to scale".into());
    }
    Ok((
        TransformBox {
            ids,
            bounds,
            lone: false,
            uniform: false,
        },
        points,
    ))
}

/// A percentage without trailing zeros (150, 37.5, 33.33).
fn trim(v: f64) -> String {
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_owned()
}
