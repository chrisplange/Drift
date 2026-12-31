//! Sweep: trim run along a path (#1013). Click point by point (or type lengths and angles) as
//! with the Wall tool, and each segment becomes part of one run of trim in the tool bar's
//! profile, shown at full width with its mitres as it is drawn: a baseboard, a chair rail, a
//! crown, a casing, needing nothing there first. The tool's key again (or A / L mid-run)
//! switches between straight and arc segments; a click-drag bends the next one; Space puts the
//! trim on the path's other side; back on the start closes it. Each segment is one undo step,
//! and Backspace takes the last one back. The path is kept as construction lines and arcs of
//! the trim's own.
//!
//! Or pick a path that is there (an opening's edge, any line or curve): the chain it belongs
//! to, then the side the trim lies on.

use drift_core::{Amount, Document, LineKind, Side, Sweep, SweepId};
use drift_geom::sweeps::{Settings, sweep};
use drift_geom::walls::Seg;

use super::curve_ops::curve_under;
use super::*;

/// A chain of curves to follow (each with whether it runs as stored), and whether it closes.
type Chain = (Vec<(EntityId, bool)>, bool);

#[derive(Default)]
pub struct SweepTool {
    /// The run's corners so far (once placed, the points they are).
    corners: Vec<Anchor>,
    /// The run touches points that were there before it.
    joined: bool,
    /// Its segments.
    segs: Vec<Seg>,
    /// The start as it was clicked, for when every segment has been taken back.
    start: Option<Anchor>,
    /// The sweep being drawn (from its first segment on).
    sweep: Option<SweepId>,
    /// How many steps the history had recorded once each segment was in: whether the last is
    /// still the last step (another command can come between, a change of layer say).
    steps: Vec<u64>,
    /// The run that has just closed, and where: a double-click there closes it with its first
    /// click.
    closed: Option<(SweepId, DVec2)>,
    /// An arc's end, waiting for the point it bows through.
    arc_end: Option<Anchor>,
    /// A click-drag from the next corner: the corner, where it was pressed, and the way it
    /// pulls.
    bend: Option<(Anchor, DVec2, DVec2)>,
    typed: [Option<f64>; 2],
    lock: Option<DrawLock>,
    /// The coordinate base, which X and Y follow.
    base: Option<BaseAxes>,
    hover: Option<Pointer>,
    /// A path that is there is picked, not drawn (as the bar said when last asked).
    picks: bool,
    /// The path picked, whose side is next.
    picked: Option<Chain>,
}

fn arc_run(seg: &Seg) -> bool {
    matches!(seg, Seg::Arc { .. })
}

/// `segs` as a drawing of their own, for a preview: the chain, joined end to end.
fn as_chain(segs: &[Seg]) -> Option<(Document, Chain)> {
    let mut doc = Document::new();
    let (first, last) = (segs.first()?.start(), segs.last()?.end());
    let closes = segs.len() > 1 && first.distance(last) <= drift_core::tolerance::NEAR;
    let start = doc.add_point(first);
    let mut at = start;
    let mut chain = Vec::with_capacity(segs.len());
    for (k, seg) in segs.iter().enumerate() {
        let to = match closes && k + 1 == segs.len() {
            true => start,
            false => doc.add_point(seg.end()),
        };
        chain.push(add_segment(&mut doc, seg, at, to)?);
        at = to;
    }
    Some((doc, (chain, closes)))
}

/// A segment as a curve from `a` to `b`, and whether it is stored that way round.
fn add_segment(
    doc: &mut Document,
    seg: &Seg,
    a: EntityId,
    b: EntityId,
) -> Option<(EntityId, bool)> {
    match *seg {
        Seg::Line { .. } => Some((doc.add_line(a, b).ok()?, true)),
        Seg::Arc { center, ccw, .. } => {
            let c = doc.add_point(center);
            let (from, to) = if ccw { (a, b) } else { (b, a) };
            Some((doc.add_arc(c, from, to).ok()?, ccw))
        }
    }
}

impl SweepTool {
    fn last(&self) -> Option<DVec2> {
        self.corners.last().map(|c| c.pos)
    }

    /// Where the next corner goes: typed length/angle from the last corner, else the pointer.
    fn target(&self, p: &Pointer) -> DVec2 {
        chain_target(self.last(), self.typed, self.lock, p)
    }

    /// The segment from the last corner to `to`.
    fn seg_to(&self, to: DVec2, through: Option<DVec2>, bend: Option<DVec2>) -> Option<Seg> {
        let a = self.last()?;
        if a.distance(to) <= drift_core::tolerance::NEAR {
            return None;
        }
        if let Some(t) = bend
            && let Some(s) = wall::bent(a, to, t)
        {
            return Some(s);
        }
        match through {
            Some(m) => Seg::arc_through(a, m, to),
            None => Some(Seg::Line { a, b: to }),
        }
    }

    /// Whether the next segment, ending at `to`, closes the run. (A line back along the one line
    /// there is encloses nothing.)
    fn closes(&self, to: &Anchor, seg: &Seg) -> bool {
        let Some(first) = self.corners.first() else {
            return false;
        };
        (self.segs.len() > 1 || self.segs.iter().chain([seg]).any(arc_run))
            && !self.segs.is_empty()
            && (to.existing.is_some() && to.existing == first.existing
                || to.pos.distance(first.pos) <= drift_core::tolerance::NEAR)
    }

    /// A side and ends of the path as it is drawn, for the record, or the other way about. A path
    /// of one curve, or two that close, goes by how its first is stored, which for an arc drawn
    /// clockwise is the other way.
    fn as_stored(&self, side: Side, caps: [bool; 2], closes: bool) -> (Side, [bool; 2]) {
        let turned = matches!(self.segs.first(), Some(Seg::Arc { ccw: false, .. }))
            && (self.segs.len() == 1 || self.segs.len() == 2 && closes);
        let [start, end] = caps;
        match turned {
            true => (side.flipped(), [end, start]),
            false => (side, caps),
        }
    }

    /// Put the bar's settings into the run's record.
    fn set_record(&self, ed: &Editor, s: &mut Sweep, closes: bool) {
        let set = &ed.prefs.sweep;
        (s.side, s.caps) = self.as_stored(ed.trim_side_now(), set.caps, closes);
        if s.reveal.value != set.reveal {
            s.reveal = Amount::new(set.reveal);
        }
        (s.flip, s.mitres) = (set.flip, set.mitres);
    }

    /// Bring the tool up to what the bar says now: the way of drawing, and, on the run being
    /// drawn, the profile and settings (in its last step). What can't be made as set goes back.
    fn follow_bar(&mut self, ed: &mut Editor) {
        self.picks = ed.sweep_picks;
        if self.picks && !self.corners.is_empty() {
            self.finish();
        }
        if !self.picks && self.picked.take().is_some() {
            ed.highlight.clear();
        }
        let Some(id) = self.sweep else {
            return;
        };
        let Some(was) = ed.doc.sweep(id).cloned() else {
            // (Gone some other way.)
            self.finish();
            return;
        };
        let mut s = was.clone();
        self.set_record(ed, &mut s, false);
        // (A starter's block isn't made for only looking.)
        let profile = match ed.trim_profile_now() {
            crate::trim_profiles::TrimProfile::Block(b, set) => {
                (s.profile, s.set) = (b, set);
                None
            }
            starter => Some(starter),
        };
        if s == was && profile.is_none() {
            return;
        }
        ed.doc.begin();
        if profile.is_some() {
            (s.profile, s.set) = ed.trim_block();
        }
        if let Err(why) = drift_geom::sweeps::check(&ed.doc, &s) {
            ed.doc.rollback();
            ed.sync();
            ed.out.notice = Some(format!("Not changed: {why}"));
            let (side, caps) = self.as_stored(was.side, was.caps, false);
            ed.trim_side = Some(side);
            let set = &mut ed.prefs.sweep;
            (set.caps, set.reveal) = (caps, was.reveal.value);
            (set.flip, set.mitres) = (was.flip, was.mitres);
            ed.trim_profile = Some(crate::trim_profiles::TrimProfile::Block(
                was.profile,
                was.set,
            ));
            return;
        }
        let of = s.profile;
        let _ = ed.doc.set_sweep(id, s);
        if of != was.profile {
            ed.drop_unused_stock([was.profile]);
        }
        let last = self.last_step(ed);
        if ed.commit("Sweep") && last {
            ed.history.squash_last(2, "Sweep");
        }
    }

    /// Whether the last segment is the last step of the history.
    fn last_step(&self, ed: &Editor) -> bool {
        self.steps.last() == Some(&ed.history.recorded())
    }

    fn click(&mut self, p: &Pointer, ed: &mut Editor) {
        if self.corners.is_empty() {
            let at = self.target(p);
            let mut anchor = p.anchor();
            if any_typed(self.typed) {
                anchor = Anchor::at(at);
            }
            self.start(anchor, ed);
            return;
        }
        if ed.prefs.sweep.arc {
            match self.arc_end.take() {
                None => {
                    let end = self.onto(p.anchor(), p);
                    // (Not where it starts.)
                    let away = |at: DVec2| at.distance(end.pos) > drift_core::tolerance::NEAR;
                    if self.last().is_some_and(away) {
                        self.arc_end = Some(end);
                    }
                }
                Some(end) => match self.seg_to(end.pos, Some(p.pos()), None) {
                    Some(seg) => self.place(ed, end, seg, None),
                    // (In line with the ends: it curves nowhere yet.)
                    None => self.arc_end = Some(end),
                },
            }
            return;
        }
        let anchor = match any_typed(self.typed) {
            true => Anchor::at(self.target(p)),
            false => self.onto(p.anchor(), p),
        };
        let relation = self.lock.map(|l| l.relation).or(p.auto_relation());
        if let Some(seg) = self.seg_to(anchor.pos, None, None) {
            self.place(ed, anchor, seg, relation);
        }
    }

    /// `anchor`, or the run's own start where the pointer has snapped there: that closes it, with
    /// or without Auto merge.
    fn onto(&self, anchor: Anchor, p: &Pointer) -> Anchor {
        match self.corners.first() {
            Some(first)
                if self.corners.len() > 1
                    && p.snapped_point().is_some()
                    && first.pos.distance(p.pos()) <= p.tolerance =>
            {
                *first
            }
            _ => anchor,
        }
    }

    fn start(&mut self, anchor: Anchor, ed: &mut Editor) {
        ed.selection.clear();
        self.joined = anchor.on_geometry();
        self.start = Some(anchor);
        self.corners.push(anchor);
    }

    /// Add a segment to `to` (one undo step), and finish the run if it closed.
    fn place(&mut self, ed: &mut Editor, to: Anchor, seg: Seg, relation: Option<GuideKind>) {
        let (Some(first), Some(last)) = (self.corners.first(), self.corners.last()) else {
            return;
        };
        let (first, last) = (*first, *last);
        let closes = self.closes(&to, &seg);
        ed.doc.begin();
        // (The run's own corners are its points as they are, whatever the current layer is.)
        let own = |ed: &Editor, c: &Anchor| c.existing.filter(|id| ed.doc.contains(*id));
        let a = match own(ed, &last).filter(|_| self.sweep.is_some()) {
            Some(a) => a,
            None => ed.resolve_anchor(&last),
        };
        let b = match own(ed, &first).filter(|_| closes) {
            Some(b) => b,
            None => ed.resolve_anchor(&to),
        };
        let give_up = |ed: &mut Editor, why: Option<String>| {
            ed.doc.rollback();
            ed.sync();
            if let Some(why) = why {
                ed.out.notice = Some(format!("No sweep: {why}"));
            }
        };
        let Some((curve, _)) = add_segment(&mut ed.doc, &seg, a, b) else {
            return give_up(ed, None);
        };
        ed.doc.set_style(curve, LineKind::Construction);
        self.segs.push(seg);
        let record = match self
            .sweep
            .and_then(|id| Some((id, ed.doc.sweep(id)?.clone())))
        {
            Some((id, mut s)) => {
                s.source.push(curve);
                self.set_record(ed, &mut s, closes);
                Ok((Some(id), s))
            }
            None => {
                let (profile, set) = ed.trim_block();
                let mut s = Sweep::new(vec![curve], Side::Left, profile);
                (s.set, s.own_path) = (set, true);
                self.set_record(ed, &mut s, closes);
                Ok((None, s))
            }
        }
        .and_then(|(id, s)| {
            drift_geom::sweeps::check(&ed.doc, &s).map_err(|e| e.to_string())?;
            match id {
                Some(id) => ed.doc.set_sweep(id, s).map(|()| id),
                None => ed.doc.add_sweep(s),
            }
            .map_err(|e| e.to_string())
        });
        let id = match record {
            Ok(id) => id,
            Err(why) => {
                self.segs.pop();
                return give_up(ed, Some(why));
            }
        };
        if !arc_run(&seg) {
            let onto = closes || to.existing.is_some();
            auto_relation(ed, relation, curve, onto, closes && !self.joined);
        }
        if !ed.commit("Sweep") {
            self.segs.pop();
            return;
        }
        if let Some(c) = self.corners.last_mut() {
            c.existing = Some(a);
        }
        self.joined |= !closes && to.on_geometry();
        self.sweep = Some(id);
        self.steps.push(ed.history.recorded());
        let pos = ed.doc.point(b).unwrap_or(to.pos);
        self.corners.push(Anchor::existing(pos, b));
        self.lock = None;
        if closes {
            self.end_run(ed);
            self.closed = Some((id, first.pos));
        }
    }

    /// The run is done: it is picked, for the Inspector to show.
    fn end_run(&mut self, ed: &mut Editor) {
        if let Some(id) = self.sweep {
            self.pick(id, ed);
        }
        self.finish();
    }

    fn pick(&self, id: SweepId, ed: &mut Editor) {
        ed.selection = ed.sweep_pick_set(id);
        ed.selected_fills.clear();
        ed.selected_region = None;
    }

    fn finish(&mut self) {
        *self = Self {
            hover: self.hover,
            base: self.base,
            picks: self.picks,
            ..Self::default()
        };
    }

    /// Take the last segment back (Backspace).
    fn back(&mut self, ed: &mut Editor) -> bool {
        if self.arc_end.take().is_some() {
            return true;
        }
        if self.corners.len() <= 1 {
            let busy = !self.corners.is_empty();
            self.finish();
            return busy;
        }
        if self.last_step(ed) {
            ed.history.discard_last(1, &mut ed.doc);
            ed.sync();
        } else {
            self.take_out_last(ed);
        }
        self.steps.pop();
        self.corners.pop();
        self.segs.pop();
        if self.segs.is_empty() {
            self.sweep = None;
            // (As it was clicked: the point made there went with the segment.)
            if let (Some(c), Some(start)) = (self.corners.last_mut(), self.start) {
                *c = start;
                c.existing = c.existing.filter(|id| ed.doc.contains(*id));
                self.joined = start.on_geometry();
            }
        }
        true
    }

    /// Take the last segment out as an edit of its own: something else has been done since it was
    /// drawn, which stays.
    fn take_out_last(&self, ed: &mut Editor) {
        let Some((id, mut s)) = self
            .sweep
            .and_then(|id| Some((id, ed.doc.sweep(id)?.clone())))
        else {
            return;
        };
        ed.doc.begin();
        let mut gone: Vec<EntityId> = s.source.pop().into_iter().collect();
        if s.source.is_empty() {
            gone.extend(s.made.entities());
            ed.doc.remove_sweep(id);
        } else {
            self.set_record_back(ed, &mut s);
            let _ = ed.doc.set_sweep(id, s);
        }
        let start = self.start.and_then(|a| a.existing);
        let points: Vec<EntityId> = (ed.doc.defining_points(gone.iter().copied()).into_iter())
            .filter(|p| Some(*p) != start)
            .collect();
        ed.doc.delete(gone);
        let loose = |p: &EntityId| ed.doc.contains(*p) && ed.doc.users_of(*p).next().is_none();
        let loose: Vec<EntityId> = points.into_iter().filter(loose).collect();
        ed.doc.delete(loose);
        ed.commit("Sweep");
    }

    /// The bar's settings for the run without its last segment.
    fn set_record_back(&self, ed: &Editor, s: &mut Sweep) {
        let before = Self {
            segs: self.segs[..self.segs.len().saturating_sub(1)].to_vec(),
            ..Self::default()
        };
        before.set_record(ed, s, false);
    }

    /// The run so far with the next segment to the pointer.
    fn preview_segs(&self) -> Vec<Seg> {
        let mut segs = self.segs.clone();
        let next = match (&self.bend, &self.arc_end, &self.hover) {
            (Some((to, _, t)), ..) => self.seg_to(to.pos, None, Some(*t)),
            (None, Some(end), Some(p)) => self
                .seg_to(end.pos, Some(p.pos()), None)
                .or_else(|| self.seg_to(end.pos, None, None)),
            (None, None, Some(p)) => self.seg_to(self.target(p), None, None),
            _ => None,
        };
        segs.extend(next);
        segs
    }

    /// The trim along `chain` as the bar has it, on `side`. None if it can't be made.
    fn trim(
        ed: &Editor,
        doc: &Document,
        (chain, closed): &Chain,
        side: Side,
    ) -> Option<Vec<Shape>> {
        let set = &ed.prefs.sweep;
        let settings = Settings {
            side,
            reveal: set.reveal,
            flip: set.flip,
            caps: set.caps,
            mitres: set.mitres,
        };
        let made = sweep(doc, chain, *closed, &ed.trim_lines_now(), &settings).ok()?;
        Some(made.into_iter().map(|p| p.shape).collect())
    }

    /// The whole run's trim with the next segment, if there is one to draw.
    fn next_trim(&self, ed: &Editor) -> Option<Vec<Shape>> {
        let segs = self.preview_segs();
        if segs.len() <= self.segs.len() {
            return None;
        }
        let (doc, chain) = as_chain(&segs)?;
        Self::trim(ed, &doc, &chain, ed.trim_side_now())
    }

    // ----- Picking a path ----------------------------------------------------------------

    /// The chain under the pointer that a click would take.
    fn chain_under(ed: &mut Editor, p: &Pointer) -> Option<(EntityId, Chain)> {
        let id = curve_under(ed, p)?;
        Some((id, ed.chain(id)))
    }

    /// Run the trim along the path picked, on the pointer's side (one undo step).
    fn place_along(&mut self, ed: &mut Editor, at: DVec2) {
        let Some(chain) = self.picked.take() else {
            return;
        };
        ed.highlight.clear();
        let side = drift_geom::offsets::side_of(&ed.doc, &chain.0, at);
        ed.doc.begin();
        let (profile, set) = ed.trim_block();
        let bar = ed.prefs.sweep.clone();
        let source = chain.0.iter().map(|(c, _)| *c).collect();
        let s = Sweep {
            set,
            reveal: Amount::new(bar.reveal),
            flip: bar.flip,
            caps: bar.caps,
            mitres: bar.mitres,
            ..Sweep::new(source, side, profile)
        };
        let made = (drift_geom::sweeps::check(&ed.doc, &s).map_err(|e| e.to_string()))
            .and_then(|()| ed.doc.add_sweep(s).map_err(|e| e.to_string()));
        let id = match made {
            Ok(id) => id,
            Err(why) => {
                ed.doc.rollback();
                ed.sync();
                ed.out.notice = Some(format!("No sweep: {why}"));
                return;
            }
        };
        // (Drawn as anything new is, on the current layer, whatever the path is on.)
        drift_geom::sweeps::regenerate_some(&mut ed.doc, &[id].into());
        let layer = ed.doc.current_layer();
        for c in ed.sweep_curves(id) {
            let _ = ed.doc.set_entity_layer(c, layer);
            let _ = ed.doc.set_appearance(c, drift_core::Appearance::default());
        }
        if ed.commit("Sweep") {
            self.pick(id, ed);
        }
    }

    fn handle_pick(&mut self, input: Input, ed: &mut Editor) {
        match input {
            Input::Hover(p) => {
                self.hover = Some(p);
                if self.picked.is_none() {
                    ed.hovered = curve_under(ed, &p);
                }
            }
            Input::Click(p, _) => {
                self.hover = Some(p);
                if self.picked.is_some() {
                    self.place_along(ed, p.raw);
                } else if let Some((_, chain)) = Self::chain_under(ed, &p) {
                    if chain.0.iter().any(|(c, _)| ed.sweep_of(*c).is_some()) {
                        ed.out.notice = Some(format!("No sweep: {}", crate::sweeps::FOLLOWS));
                        return;
                    }
                    ed.selection.clear();
                    ed.hovered = None;
                    ed.highlight = chain.0.iter().map(|(c, _)| *c).collect();
                    self.picked = Some(chain);
                } else {
                    ed.out.notice = Some(
                        "No line or curve there for the trim to follow. Shift+W draws a path instead"
                            .into(),
                    );
                }
            }
            _ => {}
        }
    }
}

impl Tool for SweepTool {
    fn kind(&self) -> ToolKind {
        ToolKind::Sweep
    }

    fn hint(&self) -> String {
        if self.picks {
            return match self.picked {
                None => "Click a line or curve for the trim to follow (with those connected to it)"
                    .into(),
                Some(_) => "Click the side the trim lies on · Esc: another path".into(),
            };
        }
        if self.corners.is_empty() {
            "Click where the trim starts · Shift+W: arc, or pick a path · Space: the other side"
                .into()
        } else if self.arc_end.is_some() {
            "Click a point the trim curves through".into()
        } else if let Some(lock) = self.lock {
            format!("{} · click the next corner or type a length", lock.hint())
        } else if self.base.is_some() {
            format!(
                "Click the next corner or type a length · {} · Shift+W: arc · Enter: finish",
                local_axes::BASE_KEYS
            )
        } else {
            "Click the next corner, drag to bend, or type a length · Shift+W: arc · Space: the \
             other side · Backspace: undo a segment · Enter: finish"
                .into()
        }
    }

    fn is_busy(&self) -> bool {
        !self.corners.is_empty() || self.picked.is_some()
    }

    fn wants_snap(&self) -> bool {
        !self.picks
    }

    fn joins_points(&self) -> bool {
        !self.picks
    }

    fn handle(&mut self, input: Input, ed: &mut Editor) {
        self.follow_bar(ed);
        if self.picks {
            return self.handle_pick(input, ed);
        }
        match input {
            Input::Hover(p) => self.hover = Some(p),
            Input::Click(p, _) => {
                self.hover = Some(p);
                self.click(&p, ed);
            }
            Input::DragStart(p, _) => {
                self.hover = Some(p);
                if self.corners.is_empty() || ed.prefs.sweep.arc {
                    self.click(&p, ed);
                } else {
                    let anchor = match any_typed(self.typed) {
                        true => Anchor::at(self.target(&p)),
                        false => self.onto(p.anchor(), &p),
                    };
                    // (Pulled from the corner, or by as much, where it was typed elsewhere.)
                    let from = if any_typed(self.typed) {
                        p.raw
                    } else {
                        anchor.pos
                    };
                    self.bend = Some((anchor, from, DVec2::ZERO));
                }
            }
            Input::Drag(p) => {
                self.hover = Some(p);
                if let Some((_, from, t)) = &mut self.bend {
                    *t = p.raw - *from;
                }
            }
            Input::DragEnd(p, _) => {
                self.hover = Some(p);
                if let Some((to, _, t)) = self.bend.take() {
                    let pull = t.length() > p.tolerance;
                    if let Some(seg) = self.seg_to(to.pos, None, pull.then_some(t)) {
                        self.place(ed, to, seg, None);
                    }
                }
            }
            Input::DoubleClick(p) => {
                // (Its first click may have closed the run, and its second begun another there.)
                let closed = self.closed.filter(|(id, at)| {
                    ed.doc.sweep(*id).is_some()
                        && self.sweep.is_none()
                        && at.distance(p.pos()) <= p.tolerance
                });
                self.end_run(ed);
                if let Some((id, _)) = closed {
                    self.pick(id, ed);
                }
            }
            Input::Finish => self.end_run(ed),
        }
    }

    fn cancel(&mut self, ed: &mut Editor) -> bool {
        // Esc keeps what was drawn, as the Line tool does.
        let busy = self.is_busy();
        // (What the bar was set to since the last segment.)
        self.follow_bar(ed);
        if self.picked.is_some() {
            ed.highlight.clear();
        }
        self.finish();
        busy
    }

    fn refine_pointer(&self, p: &mut Pointer) {
        if let Some(last) = self.last()
            && self.arc_end.is_none()
        {
            let closes = !self.joined
                && self.corners.len() >= 2
                && p.snapped_point().is_some()
                && p.snapped_point() == self.corners[0].existing;
            line::steer(last, self.lock, closes, p);
            if self.lock.is_none() {
                line::follow_lines(last, p);
            }
        }
    }

    fn guide_points(&self, _ed: &Editor) -> [Option<DVec2>; 2] {
        let start = self.corners.first().filter(|_| self.corners.len() > 1);
        [start.map(|c| c.pos), None]
    }

    fn snap_from(&self) -> Option<DVec2> {
        self.last()
    }

    fn fields(&self) -> &'static [&'static str] {
        if self.picks {
            &[]
        } else if self.corners.is_empty() {
            XY
        } else {
            &["Length", "Angle"]
        }
    }

    fn set_typed(&mut self, values: [Option<f64>; 2]) {
        self.typed = values;
    }

    fn commit_typed(&mut self, p: &Pointer, ed: &mut Editor) {
        self.follow_bar(ed);
        if self.picks {
            return;
        }
        let at = self.target(p);
        if self.typed[1].is_some() {
            self.lock = None;
        }
        let relation = (self.lock.map(|l| l.relation))
            .or(self.typed[1].and_then(relation_for_angle))
            .or(p.auto_relation().filter(|_| self.typed[1].is_none()));
        self.typed = [None; 2];
        if self.corners.is_empty() {
            self.start(Anchor::at(at), ed);
            return;
        }
        self.arc_end = None;
        if let Some(seg) = self.seg_to(at, None, None) {
            self.place(ed, Anchor::at(at), seg, relation);
        }
    }

    fn key(&mut self, key: ToolKey, _pointer: Option<&Pointer>, ed: &mut Editor) -> bool {
        let handled = match key {
            ToolKey::Space if !self.picks => {
                ed.trim_side = Some(ed.trim_side_now().flipped());
                true
            }
            // Straight, arcs, then (between runs) picking a path, and round again.
            ToolKey::Again => {
                let mid_run = !self.corners.is_empty();
                (ed.prefs.sweep.arc, ed.sweep_picks) = match (ed.prefs.sweep.arc, ed.sweep_picks) {
                    (_, true) => (false, false),
                    (false, _) => (true, false),
                    (true, _) => (false, !mid_run),
                };
                self.arc_end = None;
                true
            }
            ToolKey::ArcNext | ToolKey::LineNext => {
                (ed.prefs.sweep.arc, ed.sweep_picks) = (key == ToolKey::ArcNext, false);
                self.arc_end = None;
                true
            }
            ToolKey::Backspace => self.back(ed),
            _ => match (key.axis(), self.last()) {
                (Some(axis), Some(last)) => {
                    self.lock = DrawLock::toggle(self.lock, axis, self.base, last);
                    true
                }
                _ => false,
            },
        };
        if handled {
            self.follow_bar(ed);
        }
        handled
    }

    fn axis_lock(&self) -> Option<(DVec2, Axis)> {
        Some((self.last()?, self.lock?.axis))
    }

    fn axis_dirs(&self) -> [DVec2; 2] {
        DrawLock::dirs(self.lock, self.base)
    }

    fn set_base_axes(&mut self, base: Option<BaseAxes>) {
        self.base = base.map(|b| b.relating(!b.of_wall));
    }

    fn follows_base(&self) -> bool {
        DrawLock::follows(self.lock, self.base)
    }

    fn editor_preview(&self, ed: &Editor) -> Vec<SketchItem> {
        if let Some(chain) = &self.picked {
            let Some(p) = &self.hover else {
                return Vec::new();
            };
            let side = drift_geom::offsets::side_of(&ed.doc, &chain.0, p.raw);
            let made = Self::trim(ed, &ed.doc, chain, side).unwrap_or_default();
            return made.into_iter().map(preview).collect();
        }
        if self.corners.is_empty() {
            return Vec::new();
        }
        // The run with the next segment, mitred to it, and its path faintly.
        let mut out: Vec<SketchItem> = (self.next_trim(ed).into_iter().flatten())
            .map(preview)
            .collect();
        out.extend(self.preview_segs().iter().map(|s| {
            SketchItem::new(s.shape())
                .with_kind(LineKind::Construction)
                .with_emphasis(Emphasis::Preview)
        }));
        out.extend(self.corners.iter().map(|c| preview_vertex(c.pos)));
        if let Some(end) = &self.arc_end {
            out.push(preview_vertex(end.pos));
        }
        out
    }

    fn preview_hides(&self, ed: &Editor) -> BTreeSet<EntityId> {
        match self.sweep.filter(|_| self.next_trim(ed).is_some()) {
            Some(id) => ed.sweep_curves(id),
            None => BTreeSet::new(),
        }
    }

    fn measurement(&self, p: &Pointer) -> Option<String> {
        let last = self.last()?;
        let d = self.target(p) - last;
        Some(format!(
            "L {}  A {:.2}°",
            p.units.format_readout(d.length()),
            d.y.atan2(d.x).to_degrees()
        ))
    }
}
