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
        /// The mark it came from (Draw linked view): placing records the view, with its
        /// range and automatic guides.
        mark: Option<drift_core::AnnotationId>,
    },
    /// Picking sources; `made` are the links made so far, last last (an undone one stays
    /// listed: a redo brings it back). `handed`: the frame came from the app (a mark's Draw
    /// linked view, a guide's Add guides), so Finish ends the tool rather than aiming anew.
    Pick {
        f: LinkFrame,
        made: Vec<usize>,
        handed: bool,
    },
}

/// What the pointer is over while picking sources.
#[derive(Clone, Debug, Default, PartialEq)]
struct Hovered {
    /// The sources a click projects, with where each is.
    sources: Vec<(LinkSource, DVec2)>,
    /// A guide under the pointer (its link).
    guide: Option<usize>,
    /// Sources under the pointer that have a guide in this view already.
    taken: Vec<LinkSource>,
    /// Why nothing is offered, for the hint.
    note: Option<&'static str>,
    /// The wall face (or end edge), or the drawing curve, whose ends or edges are offered:
    /// lit alone by the tool.
    face: Option<EntityId>,
}

pub struct ProjectTool {
    stage: Stage,
    hover: Option<Pointer>,
    picked: Hovered,
    /// The sources the last click made guides from: while the pointer stays on them, the
    /// hint doesn't say they have a guide already (it was just made).
    quiet: Vec<LinkSource>,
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
            quiet: Vec::new(),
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
                handed: true,
            };
            self.picked = Hovered::default();
            ed.project_from = None;
            return;
        }
        if let Some(start) = ed.project_from.take() {
            let mark = ed.project_mark.take();
            self.place(ed, start, true, mark);
        }
    }

    fn place(
        &mut self,
        ed: &Editor,
        start: ProjectStart,
        from_mark: bool,
        mark: Option<drift_core::AnnotationId>,
    ) {
        self.stage = Stage::Place {
            start,
            from_mark,
            turn: 0,
            extent: ed.plan_extent(&start),
            mark,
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

    /// Whether `id` is a wall's or an opening's (lit whole when hovered).
    fn built(ed: &Editor, id: EntityId) -> bool {
        ed.wall_of(id).is_some() || ed.opening_of(id).is_some()
    }

    /// What is under the pointer while picking with `f`.
    fn hovered_sources(ed: &Editor, f: &LinkFrame, p: &Pointer) -> Hovered {
        let is_guide = |id: EntityId| ed.guide_link(id).is_some();
        let mut out = Hovered::default();
        let mut point = entity_at(ed, p.raw, p.tolerance, Rule::ANY, |id| {
            !is_guide(id) && ed.doc.get(id).is_some_and(|e| e.kind.is_point())
        });
        let curve = entity_at(ed, p.raw, p.tolerance, Rule::ANY, |id| {
            !is_guide(id) && ed.doc.get(id).is_some_and(|e| !e.kind.is_point())
        });
        // A wall face, or a drawing curve: what a body pick takes the ends or edges of.
        let body = curve.filter(|id| ed.is_wall_face(*id) || !Self::built(ed, *id));
        // (Zoomed out, a point within reach can be a corner on the other face, or a small
        // circle's centre: the body right under the pointer wins over a point that isn't one
        // of its ends, isn't on it, and is farther away than it.)
        if let (Some(pt), Some(fc)) = (point, body) {
            let dist = |id: EntityId, to: DVec2| {
                ed.doc
                    .shape(id)
                    .map_or(f64::INFINITY, |s| drift_geom::distance(&s, to))
            };
            let on_body = ed
                .doc
                .point(pt)
                .is_ok_and(|q| dist(fc, q) <= drift_core::tolerance::NEAR);
            let an_end = ed
                .doc
                .get(fc)
                .and_then(|e| e.kind.ends())
                .is_some_and(|e| e.contains(&pt));
            if !an_end && !on_body && dist(fc, p.raw) < dist(pt, p.raw) {
                point = None;
            }
        }
        if let Some(id) = point {
            match ed.point_source(id) {
                Some(s) => out.sources = ed.source_pos(s).map(|at| (s, at)).into_iter().collect(),
                None => out.note = Some("This point can't be projected: pick another"),
            }
        } else if let Some(id) = curve
            && let Some(o) = ed.opening_of(id)
        {
            out.sources = ed.door_jambs(o, Some(f.look()), p.raw);
        } else if let Some(id) = curve
            && let ends @ [_, ..] = &ed.wall_face_sources(id, f)[..]
        {
            // A wall's face or end edge: both its ends, as one pick.
            out.sources = ends.to_vec();
            out.face = Some(id);
        } else if let Some(id) = curve
            && let ends @ [_, ..] = &ed.centreline_sources(id, f)[..]
        {
            out.sources = ends.to_vec();
        } else if let Some(id) = curve
            && !Self::built(ed, id)
        {
            // A drawing curve: a line's or pen segment's two ends, a circle's or arc's
            // silhouette edges as the view sees them, as one pick.
            out.sources = ed.curve_sources(id, f);
            if out.sources.is_empty() {
                out.note = Some("This curve can't be projected: pick another");
            } else {
                out.face = Some(id);
            }
        } else {
            out.guide = entity_at(ed, p.raw, p.tolerance, Rule::ANY, is_guide)
                .and_then(|id| ed.guide_link(id));
        }
        // What is drawn on this view's guides (directly, or offset from what is) can't be
        // projected into the view: its guides would follow themselves.
        let before = out.sources.len();
        out.sources.retain(|(s, _)| !ed.follows_view(*s, f));
        if before > 0 && out.sources.is_empty() {
            out.face = None;
            out.note = Some("This is drawn on this view's guides: it can't be projected into it");
        }
        // A source that has a guide in this frame already offers nothing. Judged by the
        // point each is now, not by name: a cut or a join can give one corner a new name,
        // and an arc's edge can lie on its end or on another curve's point (an edge is no
        // point in the drawing: judged by where it is).
        let taken: Vec<(LinkSource, Option<EntityId>, Option<DVec2>)> = ed
            .live_links()
            .filter(|(_, l)| l.frame().same(f))
            .map(|(_, l)| (l.source, ed.source_point(l.source), ed.source_pos(l.source)))
            .collect();
        let has_guide = |s: &LinkSource| {
            let at = ed.source_point(*s);
            let pos = ed.source_pos(*s);
            taken.iter().any(|(t, tp, tq)| {
                t == s
                    || (at.is_some() && *tp == at)
                    || matches!((pos, tq), (Some(a), Some(b))
                        if a.distance(*b) <= drift_core::tolerance::NEAR)
            })
        };
        out.taken = out
            .sources
            .iter()
            .map(|(s, _)| *s)
            .filter(|s| has_guide(s))
            .collect();
        out.sources.retain(|(s, _)| !has_guide(s));
        if out.sources.is_empty() {
            // (A face whose ends are all taken offers nothing: not lit as a pick.)
            out.face = None;
        }
        if out.sources.is_empty() && !out.taken.is_empty() {
            out.note = Some(if out.taken.len() > 1 {
                "These points already have guides in this view"
            } else {
                "This point already has a guide in this view"
            });
        }
        out
    }

    /// What is under the pointer while picking, with the note on sources just made quiet.
    fn rehover(&mut self, ed: &Editor, f: &LinkFrame, p: &Pointer) {
        self.picked = Self::hovered_sources(ed, f, p);
        // (Quiet until the pointer is over another source: passing over empty canvas
        // on the way doesn't make the guide just made read as an error.)
        let over_quiet = !self.picked.taken.is_empty()
            && self.picked.sources.is_empty()
            && self.picked.taken.iter().all(|s| self.quiet.contains(s));
        if over_quiet {
            self.picked.note = None;
        } else if !self.picked.sources.is_empty() || !self.picked.taken.is_empty() {
            self.quiet.clear();
        }
    }

    /// The linked view's frame as lines (decision 3): its baseline, the projection lines
    /// from the plan's ends to it, and the band the guides fill. Drawn while placing and
    /// for the whole of picking, so the view stays readable.
    fn frame_lines(f: &LinkFrame, extent: Option<&PlanExtent>) -> Vec<SketchItem> {
        // (Not previews: the app draws the frame faint and under the drawing, apart from the
        // guides, which often lie on its edges: a face's outer corners are the plan's ends.)
        Self::frame_preview(f, extent)
            .into_iter()
            .map(|i| {
                if matches!(i.shape, Shape::Point(_)) {
                    i
                } else {
                    i.with_emphasis(Emphasis::Normal)
                }
            })
            .collect()
    }

    fn frame_preview(f: &LinkFrame, extent: Option<&PlanExtent>) -> Vec<SketchItem> {
        let mut out = Vec::new();
        let Some(x) = extent else {
            out.push(preview_vertex(f.t_origin));
            return out;
        };
        let across = f.v.perp();
        let (fa, fb) = (f.foot(x.first), f.foot(x.last));
        let pad = 0.05 * fa.distance(fb).max(1e-9);
        let along = if fa.distance(fb) > 1e-9 {
            (fb - fa).normalize()
        } else {
            f.v
        };
        out.push(
            preview(Shape::Line {
                a: fa - along * pad,
                b: fb + along * pad,
            })
            .with_kind(LineKind::Center),
        );
        for (from, to) in [(x.first, fa), (x.last, fb)] {
            if from.distance(to) > 1e-9 {
                out.push(preview(Shape::Line { a: from, b: to }).with_kind(LineKind::Center));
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
                "Click the start of the view line, or a guide to add to its view".into()
            }
            Stage::Aim { .. } => "Click the end of the view line · the tick shows which way it \
                                  looks · X / Y: lock to an axis"
                .into(),
            Stage::Place { from_mark, .. } => format!(
                "Click to place the linked view (snaps square to the plan) · R: rotate 90° · \
                 Esc: {}",
                if *from_mark { "cancel" } else { "back" }
            ),
            Stage::Pick { .. } => match self.picked.note {
                Some(note) => note.into(),
                None => "Click points, lines, circles, arcs, wall faces or door jambs to add \
                         guides · Backspace: undo last guide · Enter: finish"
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
                // The last guide made here that is still there (Undo may have taken some
                // back already, and Redo brought some back). Always claimed while picking:
                // Backspace here never deletes what is picked.
                let live: Vec<usize> = ed.live_links().map(|(i, _)| i).collect();
                match made.iter().rev().find(|i| live.contains(i)) {
                    Some(&i) => {
                        if ed.remove_guide(i) {
                            ed.out.inform("Removed guide");
                        }
                    }
                    None => ed.out.inform("No guide to undo"),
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
                        let f = *f;
                        self.rehover(ed, &f, &p);
                        // (A wall's or opening's point hovered would light the whole wall
                        // and show its centreline: the tool lights what it offers itself,
                        // the face and its two ends, in its preview.)
                        ed.hovered = match self.picked.guide {
                            Some(i) => ed.proof_links().get(i).map(|l| l.guide.line),
                            // (A drawing curve whose ends or edges are offered: the curve.)
                            None => match self.picked.face.filter(|id| !Self::built(ed, *id)) {
                                Some(curve) => Some(curve),
                                None => self
                                    .picked
                                    .sources
                                    .first()
                                    .and_then(|(s, _)| ed.source_point(*s))
                                    .filter(|id| !Self::built(ed, *id)),
                            },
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
                                handed: false,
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
                            self.place(ed, start, false, None);
                        }
                    }
                    Stage::Place { .. } => {
                        if let Some(f) = self.placing() {
                            let Stage::Place {
                                from_mark, mark, ..
                            } = self.stage
                            else {
                                return;
                            };
                            // From a mark: the view is recorded with its range, and its
                            // automatic guides made, as one undo step.
                            if let Some(mark) = mark {
                                let auto = !ed.view_auto_off;
                                match ed.add_view(f, Some(mark), auto) {
                                    Ok(id) => {
                                        let n = ed
                                            .proof_view(id)
                                            .map_or(0, |v| ed.view_guide_counts(&v).0);
                                        if auto {
                                            let placed = match n {
                                                0 => "Linked view placed: it sees nothing in \
                                                      its range yet"
                                                    .to_owned(),
                                                1 => "Linked view placed with 1 guide".into(),
                                                n => format!("Linked view placed with {n} guides"),
                                            };
                                            ed.out.inform(format!(
                                                "{placed}. Pick its mark to drag the view range"
                                            ));
                                        }
                                    }
                                    Err(e) => {
                                        // (Not placed: no view to pick in.)
                                        ed.out.notice = Some(format!("Can't place the view: {e}"));
                                        return;
                                    }
                                }
                            }
                            self.stage = Stage::Pick {
                                f,
                                made: Vec::new(),
                                handed: from_mark,
                            };
                            self.picked = Hovered::default();
                        }
                    }
                    Stage::Pick {
                        f,
                        mut made,
                        handed,
                    } => {
                        let picked = Self::hovered_sources(ed, &f, &p);
                        if picked.sources.is_empty() {
                            if let Some(note) = picked.note {
                                ed.out.inform(note);
                            }
                            return;
                        }
                        let sources: Vec<LinkSource> =
                            picked.sources.iter().map(|(s, _)| *s).collect();
                        match ed.add_proof_links_on(&sources, f, picked.face) {
                            Ok(new) => {
                                let n = new.len();
                                made.extend(new);
                                self.stage = Stage::Pick { f, made, handed };
                                // (Just made: the hint doesn't call them taken.)
                                self.quiet = sources.clone();
                                ed.out.inform(if n == 1 {
                                    "Added guide".to_owned()
                                } else {
                                    format!("Added {n} guides")
                                });
                            }
                            Err(e) => ed.out.notice = Some(format!("Can't project that: {e}")),
                        }
                        self.rehover(ed, &f, &p);
                    }
                }
            }
            // Finish (Enter, the bar's Finish) ends picking: back to Select when the app
            // handed the frame over (a mark, a guide), else back to aiming for another view.
            // Placing and aiming have nothing to finish: their frame isn't thrown away.
            Input::Finish => {
                if let Stage::Pick { handed, .. } = self.stage {
                    if handed {
                        ed.out.tool_done = true;
                    }
                    self.stage = Stage::Aim {
                        first: None,
                        lock: None,
                    };
                    self.picked = Hovered::default();
                    self.quiet.clear();
                }
            }
            _ => {}
        }
    }

    /// A right-click: steps back while aiming or placing, as Esc does (but never ends the
    /// tool, and a mark's frame is kept); finishes picking, as Enter does.
    fn secondary_click(&mut self, ed: &mut Editor) {
        self.adopt(ed);
        match self.stage {
            Stage::Pick { .. } => self.handle(Input::Finish, ed),
            Stage::Place {
                from_mark: true, ..
            } => {}
            _ => {
                self.cancel(ed);
            }
        }
    }

    fn stage(&self) -> Option<&'static str> {
        Some(self.stage_name())
    }

    fn project_bar(&self, ed: &Editor) -> Option<(usize, bool)> {
        let Stage::Pick { f, made, .. } = &self.stage else {
            return None;
        };
        let live: Vec<usize> = ed
            .live_links()
            .filter(|(_, l)| l.frame().same(f))
            .map(|(i, _)| i)
            .collect();
        Some((live.len(), made.iter().any(|i| live.contains(i))))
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
                if let Some(f) = self.placing() {
                    out = Self::frame_lines(&f, extent.as_ref());
                }
            }
            Stage::Pick { f, .. } => {
                // The view's frame stays drawn while picking.
                let start = ProjectStart {
                    s: f.s_origin,
                    u: f.u,
                    look: f.look(),
                };
                out = Self::frame_lines(f, ed.plan_extent(&start).as_ref());
                // The view's range, faint with the frame.
                // (As the select tool draws it with the mark picked: solid, the near plane
                // heavier; the app keeps each line's weight.)
                if let Some(v) = ed.proof_views().iter().find(|v| v.frame.same(f)) {
                    for (k, (a, b)) in ed.view_range_lines(v, &v.range).into_iter().enumerate() {
                        out.push(
                            preview(Shape::Line { a, b })
                                .with_kind(LineKind::Solid)
                                .with_emphasis(Emphasis::Normal)
                                .with_look(
                                    None,
                                    if k == 0 { 50 } else { 0 },
                                    drift_core::LineType::Continuous,
                                ),
                        );
                    }
                }
                // The face whose ends are offered, lit alone (not the whole wall), and each
                // offered wall or opening point.
                if let Some(shape) = self.picked.face.and_then(|id| ed.doc.shape(id)) {
                    out.push(SketchItem::new(shape).with_emphasis(Emphasis::Hovered));
                }
                for (s, at) in &self.picked.sources {
                    // (A silhouette edge is no point in the drawing: marked, as a wall's are.)
                    let marked = match ed.source_point(*s) {
                        Some(id) => Self::built(ed, id),
                        None => true,
                    };
                    if marked {
                        out.push(
                            SketchItem::new(Shape::Point(*at))
                                .as_vertex()
                                .with_emphasis(Emphasis::Hovered),
                        );
                    }
                }
                for (_, at) in &self.picked.sources {
                    let (a, b) = f.guide_ends(*at);
                    out.push(preview(Shape::Line { a, b }));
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
