//! Project (docs/linked-views-design.md §2): guides projected from plan sources into a
//! linked drawing, to draw an elevation or section against. A prototype on the slice 0
//! proof's links (`editor::links`), never merged.
//!
//! Three stages: **Aim** (two points give the direction, a to b, as a section's cut; skipped
//! when started from a mark), **Place** (where the linked drawing goes, square to the source
//! within a few pixels; R turns it), and **Pick** (points, line ends and jambs, each previewed
//! before the click). Guides are made as they are picked, each pick one undo step, so the
//! tool is never busy while picking and Undo takes back the last guide.

use drift_core::LineKind;

use crate::editor::{LinkFrame, LinkSource, PlanExtent, ProjectStart};

use super::picking::{Rule, entity_at};
use super::*;

/// How close, in pick tolerances (8 px), the pointer must come to the square place for the
/// linked drawing to snap to it: about 12 px.
const SQUARE: f64 = 1.5;

#[derive(Clone, Debug, PartialEq)]
enum Stage {
    /// Picking the direction by two points (the Project command with no mark).
    Aim {
        first: Option<DVec2>,
        lock: Option<Axis>,
    },
    /// Placing the linked drawing. `from_mark`: the frame came from a mark (Esc then ends
    /// the tool rather than going back to aiming). `turn`: quarter turns of `v` from `u`.
    Place {
        start: ProjectStart,
        from_mark: bool,
        turn: u8,
        extent: Option<PlanExtent>,
    },
    /// Picking sources; `made` are the links made so far, last last.
    Pick { f: LinkFrame, made: Vec<usize> },
}

/// What the pointer is over while picking sources.
#[derive(Clone, Debug, Default, PartialEq)]
struct Hovered {
    /// The sources a click projects, with where each is.
    sources: Vec<(LinkSource, DVec2)>,
    /// A guide under the pointer (its link).
    guide: Option<usize>,
    /// Why nothing is offered, for the hint.
    note: Option<&'static str>,
}

pub struct ProjectTool {
    stage: Stage,
    hover: Option<Pointer>,
    picked: Hovered,
}

impl Default for ProjectTool {
    fn default() -> Self {
        Self {
            stage: Stage::Aim {
                first: None,
                lock: None,
            },
            hover: None,
            picked: Hovered::default(),
        }
    }
}

/// `u` turned by `turn` quarter turns (exactly).
fn turned(u: DVec2, turn: u8) -> DVec2 {
    match turn % 4 {
        0 => u,
        1 => u.perp(),
        2 => -u,
        _ => -u.perp(),
    }
}

impl ProjectTool {
    /// The stage the tool is in, by name (for tests and the context bar).
    pub fn stage_name(&self) -> &'static str {
        match self.stage {
            Stage::Aim { .. } => "aim",
            Stage::Place { .. } => "place",
            Stage::Pick { .. } => "pick",
        }
    }

    /// Take up a start the app left on the editor (Draw linked view, Add guides).
    fn adopt(&mut self, ed: &mut Editor) {
        if let Some(i) = ed.project_from_link.take()
            && let Some(l) = ed.proof_links().get(i)
        {
            self.stage = Stage::Pick {
                f: l.frame(),
                made: Vec::new(),
            };
            self.picked = Hovered::default();
            ed.project_from = None;
            return;
        }
        if let Some(start) = ed.project_from.take() {
            self.place(ed, start, true);
        }
    }

    fn place(&mut self, ed: &Editor, start: ProjectStart, from_mark: bool) {
        self.stage = Stage::Place {
            start,
            from_mark,
            turn: 0,
            extent: ed.plan_extent(&start),
        };
    }

    /// The linked drawing's frame with the pointer at `q` (decisions 2 and 3): square to the
    /// source when near it, `v` turned by `turn`, and guides as long as the source is deep,
    /// centred on the baseline but not reaching back over the source.
    fn frame_at(
        start: &ProjectStart,
        turn: u8,
        extent: Option<&PlanExtent>,
        q: DVec2,
        tol: f64,
    ) -> LinkFrame {
        let off_axis = (q - start.s).dot(start.u);
        let t_origin = if off_axis.abs() <= SQUARE * tol {
            start.s + (q - start.s).dot(start.look) * start.look
        } else {
            q
        };
        let v = turned(start.u, turn);
        let half = extent.map_or(40.0 * tol, |x| x.depth(20.0 * tol) * 0.5);
        // Along `look` from S: how far the band reaches back towards the source and on.
        let (mut back, mut on) = (half, half);
        let across = v.perp();
        let along_look = across.dot(start.look);
        if let Some(x) = extent
            && along_look.abs() > 0.5
        {
            let t = (t_origin - start.s).dot(start.look);
            if t >= x.far {
                back = back.min(t - x.far);
            }
            if t <= x.near {
                on = on.min(x.near - t);
            }
            // (Placed on the source's edge: a band out the far side only.)
            if back + on < tol {
                if t >= x.far {
                    on = half;
                } else {
                    back = half;
                }
            }
        }
        // In `across`'s terms: `back` is towards smaller look.
        let reach = if along_look >= 0.0 {
            [-back, on]
        } else {
            [-on, back]
        };
        LinkFrame {
            s_origin: start.s,
            u: start.u,
            t_origin,
            v,
            reach,
        }
    }

    /// The frame the pointer places now (Place only).
    fn placing(&self) -> Option<LinkFrame> {
        let Stage::Place {
            start,
            turn,
            extent,
            ..
        } = &self.stage
        else {
            return None;
        };
        let p = self.hover?;
        Some(Self::frame_at(
            start,
            *turn,
            extent.as_ref(),
            p.raw,
            p.tolerance,
        ))
    }

    /// The link frame a click picks with (Pick only).
    pub fn frame(&self) -> Option<LinkFrame> {
        match &self.stage {
            Stage::Pick { f, .. } => Some(*f),
            _ => self.placing(),
        }
    }

    /// What is under the pointer while picking with `f`.
    fn hovered_sources(ed: &Editor, f: &LinkFrame, p: &Pointer) -> Hovered {
        let is_guide = |id: EntityId| ed.guide_link(id).is_some();
        let mut out = Hovered::default();
        let point = entity_at(ed, p.raw, p.tolerance, Rule::ANY, |id| {
            !is_guide(id) && ed.doc.get(id).is_some_and(|e| e.kind.is_point())
        });
        if let Some(id) = point {
            match ed.point_source(id) {
                Some(s) => out.sources = ed.source_pos(s).map(|at| (s, at)).into_iter().collect(),
                None => out.note = Some("Wall corners can't be projected yet: pick a jamb"),
            }
        } else if let Some(id) = entity_at(ed, p.raw, p.tolerance, Rule::ANY, |id| !is_guide(id))
            && let Some(o) = ed.opening_of(id)
        {
            out.sources = ed.door_jambs(o, Some(f.look()), p.raw);
        } else {
            out.guide = entity_at(ed, p.raw, p.tolerance, Rule::ANY, is_guide)
                .and_then(|id| ed.guide_link(id));
        }
        // A source that has a guide in this frame already offers nothing.
        let had = !out.sources.is_empty();
        out.sources.retain(|(s, _)| {
            !ed.live_links()
                .any(|(_, l)| l.source == *s && l.frame().same(f))
        });
        if had && out.sources.is_empty() {
            out.note = Some("Already has a guide");
        }
        out
    }
}

impl Tool for ProjectTool {
    fn kind(&self) -> ToolKind {
        ToolKind::Project
    }

    fn hint(&self) -> String {
        match &self.stage {
            Stage::Aim { first: None, .. } => {
                "Pick the first point of the direction, or click a guide to add to its view".into()
            }
            Stage::Aim { .. } => "Pick the second point · X / Y: along an axis".into(),
            Stage::Place { .. } => "Click where the linked drawing goes · R: turn 90°".into(),
            Stage::Pick { .. } => match self.picked.note {
                Some(note) => note.into(),
                None => "Pick points, line ends or jambs to project · Backspace: take back the \
                         last · Enter: done"
                    .into(),
            },
        }
    }

    fn is_busy(&self) -> bool {
        match &self.stage {
            Stage::Aim { first, .. } => first.is_some(),
            Stage::Place { .. } => true,
            // (Each guide is its own undo step: Undo takes back the last and keeps picking.)
            Stage::Pick { .. } => false,
        }
    }

    fn wants_snap(&self) -> bool {
        matches!(self.stage, Stage::Aim { first: None, .. })
    }

    fn snap_from(&self) -> Option<DVec2> {
        match self.stage {
            Stage::Aim { first, .. } => first,
            _ => None,
        }
    }

    fn refine_pointer(&self, p: &mut Pointer) {
        if let Stage::Aim {
            first: Some(from),
            lock,
        } = self.stage
        {
            p.snap = None;
            super::line::steer(from, lock, p);
        }
    }

    fn axis_lock(&self) -> Option<(DVec2, Axis)> {
        match self.stage {
            Stage::Aim {
                first: Some(from),
                lock: Some(axis),
            } => Some((from, axis)),
            _ => None,
        }
    }

    fn key(&mut self, key: ToolKey, _pointer: Option<&Pointer>, ed: &mut Editor) -> bool {
        self.adopt(ed);
        match (&mut self.stage, key) {
            (
                Stage::Aim {
                    first: Some(_),
                    lock,
                },
                ToolKey::X | ToolKey::Y,
            ) => {
                let axis = if key == ToolKey::X { Axis::X } else { Axis::Y };
                *lock = if *lock == Some(axis) {
                    None
                } else {
                    Some(axis)
                };
                true
            }
            (Stage::Place { turn, .. }, ToolKey::R) => {
                *turn = (*turn + 1) % 4;
                true
            }
            (Stage::Pick { made, .. }, ToolKey::Backspace) => {
                let Some(i) = made.pop() else {
                    return false;
                };
                if ed.remove_guide(i) {
                    ed.out.inform("Removed guide");
                }
                true
            }
            _ => false,
        }
    }

    fn handle(&mut self, input: Input, ed: &mut Editor) {
        self.adopt(ed);
        match input {
            Input::Hover(p) | Input::Drag(p) => {
                self.hover = Some(p);
                self.picked = Hovered::default();
                match &self.stage {
                    Stage::Pick { f, .. } => {
                        self.picked = Self::hovered_sources(ed, f, &p);
                        ed.hovered = match self.picked.guide {
                            Some(i) => ed.proof_links().get(i).map(|l| l.guide.line),
                            None => self
                                .picked
                                .sources
                                .first()
                                .and_then(|(s, _)| ed.source_point(*s)),
                        };
                    }
                    Stage::Aim { first: None, .. } => {
                        // A guide under the pointer: a click adds guides to its view.
                        let guide = entity_at(ed, p.raw, p.tolerance, Rule::ANY, |id| {
                            ed.guide_link(id).is_some()
                        });
                        ed.hovered = guide;
                    }
                    _ => {}
                }
            }
            Input::Click(p, _) => {
                self.hover = Some(p);
                match self.stage.clone() {
                    Stage::Aim { first: None, .. } => {
                        let guide = entity_at(ed, p.raw, p.tolerance, Rule::ANY, |id| {
                            ed.guide_link(id).is_some()
                        })
                        .and_then(|id| ed.guide_link(id));
                        if let Some(i) = guide {
                            self.stage = Stage::Pick {
                                f: ed.proof_links()[i].frame(),
                                made: Vec::new(),
                            };
                        } else {
                            self.stage = Stage::Aim {
                                first: Some(p.pos()),
                                lock: None,
                            };
                        }
                    }
                    Stage::Aim { first: Some(a), .. } => {
                        let b = p.pos();
                        if a.distance(b) <= p.tolerance {
                            ed.out.notice = Some("Pick a second point apart from the first".into());
                            return;
                        }
                        if let Some(start) = ProjectStart::two_point(a, b) {
                            self.place(ed, start, false);
                        }
                    }
                    Stage::Place { .. } => {
                        if let Some(f) = self.placing() {
                            self.stage = Stage::Pick {
                                f,
                                made: Vec::new(),
                            };
                            self.picked = Hovered::default();
                        }
                    }
                    Stage::Pick { f, mut made } => {
                        let picked = Self::hovered_sources(ed, &f, &p);
                        if picked.sources.is_empty() {
                            if let Some(note) = picked.note {
                                ed.out.inform(note);
                            }
                            return;
                        }
                        let sources: Vec<LinkSource> =
                            picked.sources.iter().map(|(s, _)| *s).collect();
                        match ed.add_proof_links(&sources, f) {
                            Ok(new) => {
                                let n = new.len();
                                made.extend(new);
                                self.stage = Stage::Pick { f, made };
                                ed.out.inform(if n == 1 {
                                    "Added guide".to_owned()
                                } else {
                                    format!("Added {n} guides")
                                });
                            }
                            Err(e) => ed.out.notice = Some(format!("Can't project that: {e}")),
                        }
                        self.picked = Self::hovered_sources(ed, &f, &p);
                    }
                }
            }
            Input::Finish => {
                self.stage = Stage::Aim {
                    first: None,
                    lock: None,
                };
                self.picked = Hovered::default();
            }
            _ => {}
        }
    }

    fn cancel(&mut self, ed: &mut Editor) -> bool {
        self.adopt(ed);
        self.picked = Hovered::default();
        match &self.stage {
            Stage::Aim { first: Some(_), .. } => {
                self.stage = Stage::Aim {
                    first: None,
                    lock: None,
                };
                true
            }
            Stage::Place {
                start,
                from_mark: false,
                ..
            } => {
                self.stage = Stage::Aim {
                    first: Some(start.s),
                    lock: None,
                };
                true
            }
            _ => false,
        }
    }

    fn preview(&self, _pointer: Option<&Pointer>) -> Vec<SketchItem> {
        let Stage::Aim { first: Some(a), .. } = self.stage else {
            return Vec::new();
        };
        let Some(p) = self.hover else {
            return Vec::new();
        };
        let b = p.pos();
        let Some(start) = ProjectStart::two_point(a, b) else {
            return Vec::new();
        };
        // The direction, and a tick the way it looks.
        let mid = (a + b) * 0.5;
        let tick = 0.15 * a.distance(b);
        vec![
            preview(Shape::Line { a, b }).with_kind(LineKind::Center),
            preview(Shape::Line {
                a: mid,
                b: mid + start.look * tick,
            }),
            preview_vertex(a),
        ]
    }

    fn editor_preview(&self, ed: &Editor) -> Vec<SketchItem> {
        let mut out = Vec::new();
        match &self.stage {
            Stage::Place { extent, .. } => {
                let Some(f) = self.placing() else {
                    return out;
                };
                let across = f.v.perp();
                match extent {
                    Some(x) => {
                        let (fa, fb) = (f.foot(x.first), f.foot(x.last));
                        let pad = 0.05 * fa.distance(fb).max(1e-9);
                        let along = if fa.distance(fb) > 1e-9 {
                            (fb - fa).normalize()
                        } else {
                            f.v
                        };
                        // The baseline, the projection lines to it, and the band the guides
                        // will fill.
                        out.push(
                            preview(Shape::Line {
                                a: fa - along * pad,
                                b: fb + along * pad,
                            })
                            .with_kind(LineKind::Center),
                        );
                        for (from, to) in [(x.first, fa), (x.last, fb)] {
                            if from.distance(to) > 1e-9 {
                                out.push(
                                    preview(Shape::Line { a: from, b: to })
                                        .with_kind(LineKind::Center),
                                );
                            }
                        }
                        let corners = [
                            fa + across * f.reach[0],
                            fb + across * f.reach[0],
                            fb + across * f.reach[1],
                            fa + across * f.reach[1],
                        ];
                        for k in 0..4 {
                            out.push(
                                preview(Shape::Line {
                                    a: corners[k],
                                    b: corners[(k + 1) % 4],
                                })
                                .with_kind(LineKind::Construction),
                            );
                        }
                    }
                    None => out.push(preview_vertex(f.t_origin)),
                }
            }
            Stage::Pick { f, .. } => {
                for (_, at) in &self.picked.sources {
                    let (a, b) = f.guide_ends(*at);
                    out.push(preview(Shape::Line { a, b }).with_kind(LineKind::Construction));
                    // From the source to the nearer end of its guide.
                    let to = if at.distance(a) <= at.distance(b) {
                        a
                    } else {
                        b
                    };
                    if at.distance(to) > 1e-9 {
                        out.push(
                            preview(Shape::Line { a: *at, b: to }).with_kind(LineKind::Center),
                        );
                    }
                    out.push(preview_vertex(*at));
                }
                let _ = ed;
            }
            Stage::Aim { .. } => {}
        }
        out
    }
}

#[cfg(test)]
impl ProjectTool {
    /// The sources the pointer offers now (Pick).
    pub(crate) fn offered(&self) -> Vec<LinkSource> {
        self.picked.sources.iter().map(|(s, _)| *s).collect()
    }
}
