//! Slice 0 of projected guides (docs/linked-views-design.md §8): a proof, never merged.
//!
//! A [`ProofLink`] projects one source (a sketch point, or an opening's jamb at a wall face)
//! onto a guide: a construction line square to the target direction `v`, through
//! `T + s v` where `s = (p - S) · u` (§3). The guide is ordinary geometry on a locked layer
//! ("Guides"), so the solver pins its points where [`Editor::follow_links`] last wrote them
//! and relations to it are usable (option A of the slice 0 critique: no change in drift-core
//! or drift-solver).
//!
//! The commit gains stages after walls and offsets ([`Editor::follow_links_staged`], §5.2):
//! follow the links whose sources moved, solve only the parts the moved guides hold, repeat
//! for links fed by those parts. A part that can't follow keeps its last shape and its unmet
//! relations are reported (decision 1); the source edit stands.
//!
//! The links live in the editor, not the document, for the proof: only guide and target
//! points change in a follow, and those are journalled, so undo is exact. `broken` and the
//! held relations are found again on every follow and after every undo and redo
//! ([`Editor::links_after_history`]). Undoing the step that made a link leaves the link
//! without its guide, and it is then skipped (slice 2 moves links into the document).

use std::collections::{BTreeSet, HashSet};
use std::rc::Rc;

use drift_core::{Annotation, CornerKey, Layer, LayerId, OpeningId, Station, WallFace};

use super::*;

/// The name the locked layer guides are made on is given. The layer is known by its id
/// ([`Editor::guides_layer`]), never by this name: a user's own layer called this is theirs.
pub const GUIDES_LAYER: &str = "Projection guides";

/// What a guide follows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LinkSource {
    /// A sketch point (a line's end, an arc's centre, a lone point).
    Point(EntityId),
    /// An opening's jamb `n` (0 where its cut starts, 1 where it ends) at a wall face. Named
    /// by the opening, not by the generated point's id, so it survives joins and re-hosting.
    Jamb {
        opening: OpeningId,
        n: u8,
        face: WallFace,
    },
}

/// A guide's line and its two points.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GuideMade {
    pub line: EntityId,
    pub a: EntityId,
    pub b: EntityId,
}

impl GuideMade {
    pub fn ids(&self) -> [EntityId; 3] {
        [self.line, self.a, self.b]
    }
}

/// A hand-made link with one guide (§3's two frames).
#[derive(Clone, Debug)]
pub struct ProofLink {
    pub source: LinkSource,
    /// The source frame: origin `S` and unit direction `u`.
    pub s_origin: DVec2,
    pub u: DVec2,
    /// The target frame: origin `T` and unit direction `v`.
    pub t_origin: DVec2,
    pub v: DVec2,
    /// How far the guide's two ends reach from the foot `T + s v`, along `v.perp()`.
    pub reach: [f64; 2],
    pub guide: GuideMade,
    /// The source is gone (an opening that no longer fits its wall, a deleted point): the
    /// guide stays where it was.
    pub broken: bool,
}

impl ProofLink {
    /// Where the guide's ends go for a source at `p` (§3).
    pub fn guide_ends(&self, p: DVec2) -> (DVec2, DVec2) {
        self.frame().guide_ends(p)
    }

    /// The link's two frames and reach.
    pub fn frame(&self) -> LinkFrame {
        LinkFrame {
            s_origin: self.s_origin,
            u: self.u,
            t_origin: self.t_origin,
            v: self.v,
            reach: self.reach,
        }
    }
}

/// A link's two frames and how far its guides reach, without a source: what the Project tool
/// previews guides with before it makes them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LinkFrame {
    /// The source frame: origin `S` and unit direction `u`.
    pub s_origin: DVec2,
    pub u: DVec2,
    /// The target frame: origin `T` and unit direction `v`.
    pub t_origin: DVec2,
    pub v: DVec2,
    /// How far a guide's two ends reach from its foot `T + s v`, along `v.perp()`.
    pub reach: [f64; 2],
}

impl LinkFrame {
    /// Where a guide's ends go for a source at `p` (§3).
    pub fn guide_ends(&self, p: DVec2) -> (DVec2, DVec2) {
        let s = (p - self.s_origin).dot(self.u);
        let foot = self.t_origin + s * self.v;
        let across = self.v.perp();
        (foot + self.reach[0] * across, foot + self.reach[1] * across)
    }

    /// Where a source at `p` lands on the target's baseline (the line through `T` along `v`).
    pub fn foot(&self, p: DVec2) -> DVec2 {
        self.t_origin + (p - self.s_origin).dot(self.u) * self.v
    }

    /// The way the source is looked at: square to `u`, the looker's right (§3).
    pub fn look(&self) -> DVec2 {
        self.u.perp()
    }

    /// The same frame to the bit.
    pub fn same(&self, o: &LinkFrame) -> bool {
        same_bits(self.s_origin, o.s_origin)
            && same_bits(self.u, o.u)
            && same_bits(self.t_origin, o.t_origin)
            && same_bits(self.v, o.v)
            && self.reach[0].to_bits() == o.reach[0].to_bits()
            && self.reach[1].to_bits() == o.reach[1].to_bits()
    }
}

/// Where a Project starts from: the source origin `S`, the direction `u` the guides are
/// spaced along (the looker's right) and the way the source is looked at (`u.perp()`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProjectStart {
    pub s: DVec2,
    pub u: DVec2,
    pub look: DVec2,
}

impl ProjectStart {
    /// From two picked points: `u` along a to b, as a section's cut (None if they meet).
    pub fn two_point(a: DVec2, b: DVec2) -> Option<Self> {
        let d = b - a;
        let len = d.length();
        if !(len > 1e-9 && len.is_finite()) {
            return None;
        }
        let u = d / len;
        Some(Self {
            s: a,
            u,
            look: u.perp(),
        })
    }
}

/// A section or elevation mark's frame (§3): `u = -look.perp()`, a to b for a section (b to
/// a when flipped), the looker's right for an elevation. None for other annotations.
pub fn mark_frame(a: &Annotation) -> Option<ProjectStart> {
    match a {
        Annotation::Section { a, b, flip, .. } => {
            let len = a.distance(*b);
            if len < 1e-9 {
                return None;
            }
            let along = (*b - *a) / len;
            let look = along.perp() * if *flip { -1.0 } else { 1.0 };
            Some(ProjectStart {
                s: *a,
                u: -look.perp(),
                look,
            })
        }
        Annotation::Elevation { at, angle, .. } => {
            let look = DVec2::from_angle(angle.to_radians());
            Some(ProjectStart {
                s: *at,
                u: -look.perp(),
                look,
            })
        }
        _ => None,
    }
}

/// A guide's colour on the canvas: a muted teal, apart from the selection's orange.
pub fn guide_rgb(dark: bool) -> [u8; 3] {
    if dark {
        [0x5f, 0xb3, 0xab]
    } else {
        [0x1f, 0x7a, 0x74]
    }
}

/// A broken guide's colour: the theme's error red (`theme::error_color`).
pub fn broken_guide_rgb(dark: bool) -> [u8; 3] {
    if dark {
        [0xff, 0x5d, 0x5d]
    } else {
        [0xc6, 0x28, 0x28]
    }
}

/// What a relation, dimension or join is refused with when it would tie a target held by
/// guides to the plan they come from (§5.3).
pub const TIES_PLAN: &str = "This would tie the plan to guides that come from it.";

/// Whether two points are the same to the bit.
fn same_bits(a: DVec2, b: DVec2) -> bool {
    a.x.to_bits() == b.x.to_bits() && a.y.to_bits() == b.y.to_bits()
}

impl Editor {
    /// Make a link from `source` with frames `s` (origin, direction) and `t`, and its guide on
    /// the locked "Guides" layer, as one undo step ("Project"). The directions are made unit.
    pub fn add_proof_link(
        &mut self,
        source: LinkSource,
        s: (DVec2, DVec2),
        t: (DVec2, DVec2),
        reach: [f64; 2],
    ) -> Result<GuideMade, EditError> {
        let f = LinkFrame {
            s_origin: s.0,
            u: s.1,
            t_origin: t.0,
            v: t.1,
            reach,
        };
        let i = self.add_proof_links(&[source], f)?;
        Ok(self.links[i[0]].guide)
    }

    /// Make a link and its guide for each of `sources`, all with frame `f`, as one undo step
    /// ("Project"): a door's two jambs are one step. Returns the new links' indices.
    pub fn add_proof_links(
        &mut self,
        sources: &[LinkSource],
        f: LinkFrame,
    ) -> Result<Vec<usize>, EditError> {
        let f = LinkFrame {
            u: f.u.normalize_or_zero(),
            v: f.v.normalize_or_zero(),
            ..f
        };
        if f.u == DVec2::ZERO || f.v == DVec2::ZERO {
            return Err(EditError::Invalid("A link needs two directions".into()));
        }
        if sources.is_empty() {
            return Err(EditError::Invalid("Nothing to project".into()));
        }
        // Checked first: nothing is begun for a source that can't be.
        let mut ends = Vec::new();
        for source in sources {
            let p = self
                .source_pos(*source)
                .ok_or_else(|| EditError::Invalid("No such source".into()))?;
            let (pa, pb) = f.guide_ends(p);
            if !(pa.is_finite() && pb.is_finite()) || pa == pb {
                return Err(EditError::Invalid("That guide can't be".into()));
            }
            ends.push((pa, pb));
        }
        let first = self.links.len();
        self.doc.begin();
        let layer = self.guides_layer_for_new();
        for (source, (pa, pb)) in sources.iter().zip(ends) {
            let a = self.doc.add_point(pa);
            let b = self.doc.add_point(pb);
            let line = match self.doc.add_line(a, b) {
                Ok(l) => l,
                Err(e) => {
                    self.doc.rollback();
                    self.links.truncate(first);
                    self.sync();
                    return Err(EditError::Invalid(e.to_string()));
                }
            };
            self.doc.set_style(line, LineKind::Construction);
            for id in [line, a, b] {
                let _ = self.doc.set_entity_layer(id, layer);
            }
            self.links.push(ProofLink {
                source: *source,
                s_origin: f.s_origin,
                u: f.u,
                t_origin: f.t_origin,
                v: f.v,
                reach: f.reach,
                guide: GuideMade { line, a, b },
                broken: false,
            });
        }
        if !self.commit("Project") {
            self.links.truncate(first);
            return Err(EditError::Conflict);
        }
        Ok((first..self.links.len()).collect())
    }

    /// The links (for the tests and the proof's report).
    pub fn proof_links(&self) -> &[ProofLink] {
        &self.links
    }

    /// The relations the last staged commits left unmet in a target that couldn't follow
    /// (decision 1), as still found unmet.
    pub fn links_unmet(&self) -> &[ConstraintId] {
        &self.links_unmet
    }

    /// The locked layer guides go on (made, inside the open transaction, if there is none).
    /// Only a layer this editor made for guides is used, never one found by its name.
    fn guides_layer_for_new(&mut self) -> LayerId {
        if let Some(id) = self.guides_layer() {
            return id;
        }
        let id = self.doc.add_layer(Layer {
            locked: true,
            ..Layer::new(GUIDES_LAYER)
        });
        self.guides_layer_id = Some(id);
        id
    }

    /// The layer this editor makes guides on, if it is in the drawing: kept out of the Layers
    /// panel and the layer pickers, so it can't be unlocked or drawn on.
    pub fn guides_layer(&self) -> Option<LayerId> {
        self.guides_layer_id
            .filter(|id| self.doc.layer(*id).is_some())
    }

    /// Where a link's source is now, or None if it is gone.
    pub(crate) fn link_source_at(&self, link: &ProofLink) -> Option<DVec2> {
        self.source_pos(link.source)
    }

    /// Where a source is now, or None if it is gone.
    pub fn source_pos(&self, source: LinkSource) -> Option<DVec2> {
        self.doc.point(self.source_point(source)?).ok()
    }

    /// The point a source is now: the sketch point, or the point a wall made at the jamb.
    pub fn source_point(&self, source: LinkSource) -> Option<EntityId> {
        match source {
            LinkSource::Point(id) => self.doc.contains(id).then_some(id),
            LinkSource::Jamb { opening, n, face } => self.jamb_point(opening, n, face),
        }
    }

    /// The point the wall made at an opening's jamb `n` on `face`.
    fn jamb_point(&self, opening: OpeningId, n: u8, face: WallFace) -> Option<EntityId> {
        // (`Gen::end`: jamb 0 leaves back along its segment, so its counter-clockwise
        // face is the right one; jamb 1 leaves forward, its counter-clockwise face the
        // left one.)
        let want_ccw = matches!((n, face), (0, WallFace::Right) | (1, WallFace::Left));
        let wall = self.doc.wall(self.doc.opening(opening)?.wall)?;
        wall.made.points.iter().find_map(|(k, id)| match k {
            CornerKey::Own(e, ccw) if e.at == Station::Jamb(opening, n) && *ccw == want_ccw => {
                Some(*id)
            }
            _ => None,
        })
    }

    /// Put every guide at its formula: points written only where their bits differ. A link
    /// whose source is gone is marked broken and its guide left where it is. Returns the
    /// guide lines that moved.
    pub(crate) fn follow_links(&mut self) -> Vec<EntityId> {
        let mut moved = Vec::new();
        for i in 0..self.links.len() {
            let g = self.links[i].guide;
            if !g.ids().iter().all(|id| self.doc.contains(*id)) {
                continue;
            }
            let Some(p) = self.link_source_at(&self.links[i]) else {
                self.links[i].broken = true;
                continue;
            };
            let (ea, eb) = self.links[i].guide_ends(p);
            if !(ea.is_finite() && eb.is_finite()) {
                self.links[i].broken = true;
                continue;
            }
            self.links[i].broken = false;
            let mut any = false;
            for (id, want) in [(g.a, ea), (g.b, eb)] {
                if self.doc.point(id).is_ok_and(|now| !same_bits(now, want)) {
                    let _ = self.doc.set_point(id, want);
                    any = true;
                }
            }
            if any {
                moved.push(g.line);
            }
        }
        moved
    }

    /// Every guide's entities.
    fn guide_ids(&self) -> HashSet<EntityId> {
        self.links.iter().flat_map(|l| l.guide.ids()).collect()
    }

    /// What a target part must never hold (the critique's F): anything of a wall (its
    /// centreline, what it and its openings made, and offsets of those). A part holding one
    /// would let the target's solve move the plan. (A link's source point is refused only in
    /// the part that holds that link's own guide, a cycle: see [`Self::feeds_itself`]. A
    /// part holding the source of another link is a chain, and that link follows in the next
    /// round, §5.2 stage 5.) An offset of the user's own curves isn't plan: an offset drawn
    /// in the linked view (a ceiling from its floor) is part of the view.
    fn plan_entities(&self) -> HashSet<EntityId> {
        let mut out: HashSet<EntityId> = self
            .doc
            .walls()
            .flat_map(|(_, w)| w.made.entities())
            .chain(self.doc.openings().flat_map(|(_, o)| o.made.entities()))
            .collect();
        for (_, w) in self.doc.walls() {
            if let Some(path) = self.doc.path(w.centre) {
                out.extend(path.curves.iter().copied());
                out.extend(self.doc.defining_points(path.curves.iter().copied()));
            }
        }
        // Offsets of the plan are plan too (and offsets of those).
        loop {
            let mut grew = false;
            for (_, o) in self.doc.offsets() {
                if o.source.iter().any(|c| out.contains(c)) {
                    for e in o.made.entities() {
                        grew |= out.insert(e);
                    }
                }
            }
            if !grew {
                break;
            }
        }
        out
    }

    /// Whether `scope` holds both a link's guide and that link's source point: solving it
    /// could move the source, and with it the guide it is solved against. (Longer cycles,
    /// through other parts, are caught by the round cap of
    /// [`follow_links_staged`](Self::follow_links_staged); the full walk of §5.3 is slice 3.)
    fn feeds_itself(&self, scope: &HashSet<EntityId>) -> bool {
        self.links.iter().any(|l| match l.source {
            LinkSource::Point(id) => scope.contains(&id) && scope.contains(&l.guide.line),
            LinkSource::Jamb { .. } => false,
        })
    }

    /// The commit's link stages (§5.2, stages 3 to 5), inside the open transaction, after the
    /// walls and offsets have followed: follow the links, solve only the parts that the
    /// moved guides hold, each judged against its own start, and again for links fed by those
    /// parts, until no guide moves. Never rolls back: a part that can't follow is put back
    /// as it was and its unmet relations reported (decision 1). Returns what to tell, once
    /// the held relations are pruned ([`Self::tell_links`]).
    pub(super) fn follow_links_staged(&mut self) -> LinksTold {
        let rounds = self.links.len();
        let was_broken: Vec<bool> = self.links.iter().map(|l| l.broken).collect();
        // (Every failure is told: a later part's doesn't hide an earlier one's.)
        let (mut refused, mut cycle) = (0usize, false);
        let mut held_now = false;
        for round in 0..=rounds {
            let moved = self.follow_links();
            if moved.is_empty() {
                break;
            }
            if round == rounds {
                cycle = true;
                break;
            }
            let lowering = self.lowering();
            let parts = drift_solver::connected_parts_with(
                &self.doc,
                moved.iter().copied(),
                lowering.as_deref(),
            );
            let guides = self.guide_ids();
            let plan = self.plan_entities();
            for part in parts {
                let scope: HashSet<EntityId> = part.into_iter().collect();
                // (Unmet relations a part was held with are judged again with it.)
                self.links_unmet.retain(|c| {
                    self.doc
                        .constraint(*c)
                        .is_some_and(|k| !k.entities().any(|e| scope.contains(&e)))
                });
                if scope.iter().any(|e| plan.contains(e)) || self.feeds_itself(&scope) {
                    // Refused, never solved: the target would move its own source.
                    self.links_refused += 1;
                    refused += 1;
                    continue;
                }
                let reasons = drift_solver::solve_reasons_with(
                    &self.doc,
                    &scope,
                    lowering.as_deref(),
                    |_| false,
                );
                if reasons.iter().all(|id| guides.contains(id)) {
                    // A guide nothing is drawn against.
                    continue;
                }
                // (After the guides moved: what is restored keeps them where they are.)
                let start = self.geometry_of(&scope);
                let report = self.solve_commit_in(Rc::new(scope.clone()));
                // (A guide is a constant: a solve that moved one (a merge relation on it,
                // whose group the solver fixes at its first pin and not at the guide's: the
                // cid-0 skip, until slice 1) didn't solve this part.)
                let moved_a_guide = start.points.iter().any(|(id, p)| {
                    guides.contains(id) && self.doc.point(*id).is_ok_and(|now| !same_bits(now, *p))
                });
                if moved_a_guide {
                    self.links_guides_moved += 1;
                }
                if !report.converged || report.unwritten || moved_a_guide {
                    self.restore_geometry(&start);
                    let mut unmet: Vec<ConstraintId> = report.conflicts.clone();
                    if unmet.is_empty() {
                        // (A failure naming nothing: the part's relations, as found unmet.)
                        let found =
                            drift_solver::unmet_with(&self.doc, LINK_SLACK, lowering.as_deref());
                        unmet = self
                            .doc
                            .constraints()
                            .filter(|(id, c)| {
                                found.contains(id) && c.entities().any(|e| scope.contains(&e))
                            })
                            .map(|(id, _)| id)
                            .collect();
                    }
                    for c in unmet {
                        if !self.links_unmet.contains(&c) {
                            self.links_unmet.push(c);
                        }
                    }
                    held_now = true;
                }
            }
            self.refresh_driven();
            // (A target's curve may be an offset's source. Walls can't be drawn against
            // guides yet (#313), so they needn't follow again.)
            if self.doc.has_offsets() {
                self.follow_offsets();
            }
        }
        // Guides whose source this edit took away (§6: the notice gives the number).
        let broke = self
            .links
            .iter()
            .zip(was_broken)
            .filter(|(l, was)| {
                l.broken && !was && l.guide.ids().iter().all(|id| self.doc.contains(*id))
            })
            .count();
        LinksTold {
            broke,
            held: held_now,
            refused,
            cycle,
        }
    }

    /// Tell what a commit's link stages did, after [`Self::prune_links_unmet`]: the held
    /// count is the one the status bar's pill shows.
    pub(super) fn tell_links(&mut self, t: LinksTold) {
        let mut told = Vec::new();
        if t.broke > 0 {
            told.push(if t.broke == 1 {
                "1 guide broken: its source is gone".to_owned()
            } else {
                format!("{} guides broken: their sources are gone", t.broke)
            });
        }
        let unmet = self.links_unmet.len();
        if t.held && unmet > 0 {
            told.push(format!(
                "A linked view can't follow: {unmet} relation{} unmet",
                if unmet == 1 { "" } else { "s" }
            ));
        }
        if t.refused > 0 {
            told.push(format!(
                "{} linked view{} tied to the plan {} guides come from: not solved",
                t.refused,
                if t.refused == 1 { " is" } else { "s are" },
                if t.refused == 1 { "its" } else { "their" }
            ));
        }
        if t.cycle {
            told.push("Links go round in a cycle: some guides are stale".into());
        }
        if !told.is_empty() {
            self.out.notice = Some(told.join(". "));
        }
    }

    /// Whether every one of `conflicts` lies in a part held by guides that can't follow (the
    /// held pill then says it all; a second "conflicting" pill would count the same thing).
    pub fn conflicts_all_held(&self, conflicts: &[ConstraintId]) -> bool {
        if self.links_unmet.is_empty() || conflicts.is_empty() {
            return false;
        }
        let lowering = self.lowering();
        let seeds: Vec<EntityId> = self
            .links_unmet
            .iter()
            .filter_map(|c| self.doc.constraint(*c))
            .flat_map(|c| c.entities().collect::<Vec<_>>())
            .collect();
        let held: HashSet<EntityId> =
            drift_solver::connected_parts_with(&self.doc, seeds, lowering.as_deref())
                .into_iter()
                .flatten()
                .collect();
        conflicts.iter().all(|c| {
            self.doc
                .constraint(*c)
                .is_some_and(|k| k.entities().any(|e| held.contains(&e)))
        })
    }

    /// At the end of a commit that stands: drop the held relations that are met now (the edit
    /// removed, changed or met them), so the target is no longer held.
    pub(super) fn prune_links_unmet(&mut self) {
        if self.links_unmet.is_empty() {
            return;
        }
        let lowering = self.lowering();
        let found = drift_solver::unmet_with(&self.doc, LINK_SLACK, lowering.as_deref());
        self.links_unmet
            .retain(|c| found.contains(c) && self.doc.constraint(*c).is_some());
    }

    /// After an undo or a redo: the links' state as the drawing now has it. `broken` where the
    /// source is gone; held, the unmet relations of the parts the guides hold (what a staged
    /// commit leaves held, found again from the geometry, so an undo of the edit that held a
    /// target frees it and a redo holds it again).
    pub(super) fn links_after_history(&mut self) {
        let mut lines = Vec::new();
        for i in 0..self.links.len() {
            let g = self.links[i].guide;
            if !g.ids().iter().all(|id| self.doc.contains(*id)) {
                continue;
            }
            let ends = self
                .link_source_at(&self.links[i])
                .map(|p| self.links[i].guide_ends(p));
            self.links[i].broken = !ends.is_some_and(|(a, b)| a.is_finite() && b.is_finite());
            lines.push(g.line);
        }
        self.links_unmet.clear();
        if lines.is_empty() {
            return;
        }
        let lowering = self.lowering();
        let found = drift_solver::unmet_with(&self.doc, LINK_SLACK, lowering.as_deref());
        if found.is_empty() {
            return;
        }
        let plan = self.plan_entities();
        let held: HashSet<EntityId> =
            drift_solver::connected_parts_with(&self.doc, lines, lowering.as_deref())
                .into_iter()
                .filter(|part| !part.iter().any(|e| plan.contains(e)))
                .flatten()
                .collect();
        self.links_unmet = self
            .doc
            .constraints()
            .filter(|(id, c)| found.contains(id) && c.entities().any(|e| held.contains(&e)))
            .map(|(id, _)| id)
            .collect();
    }

    /// The scope an edit's whole-drawing solve takes while a target is held (decision 1):
    /// everything but the parts holding relations a staged commit left unmet, unless the
    /// open transaction touched them (an edit of the target itself solves it). None for the
    /// whole drawing. (The rest is closed: a held part reaches the plan only through its
    /// guides, which are relations to constants, and the parts are whole components.)
    pub(super) fn held_out_scope(&mut self) -> Option<Rc<HashSet<EntityId>>> {
        if self.links_unmet.is_empty() {
            return None;
        }
        let lowering = self.lowering();
        // Held while still unmet: the edit may have met them. (Only read here: the list is
        // pruned when a commit stands, so an edit rolled back leaves it as it was.)
        let found = drift_solver::unmet_with(&self.doc, LINK_SLACK, lowering.as_deref());
        let seeds: Vec<EntityId> = self
            .links_unmet
            .iter()
            .filter(|c| found.contains(c))
            .filter_map(|c| self.doc.constraint(*c))
            .flat_map(|c| c.entities().collect::<Vec<_>>())
            .collect();
        if seeds.is_empty() {
            return None;
        }
        // Touched: an entity the edit moved, added or removed, or one a relation it added,
        // removed or changed names (deleting the relation in the way, or typing a value the
        // target can meet, solves the target again).
        let touched: HashSet<EntityId> = self
            .doc
            .entities_touched_in_transaction()
            .into_iter()
            .chain(self.doc.constraint_entities_touched_in_transaction())
            .collect();
        let guides = self.guide_ids();
        let held: HashSet<EntityId> =
            drift_solver::connected_parts_with(&self.doc, seeds, lowering.as_deref())
                .into_iter()
                // (A guide moved by this commit's follow isn't the target being edited.)
                .filter(|part| {
                    !part
                        .iter()
                        .any(|e| touched.contains(e) && !guides.contains(e))
                })
                .flatten()
                .collect();
        if held.is_empty() {
            return None;
        }
        Some(Rc::new(
            self.doc
                .iter()
                .map(|(id, _)| id)
                .filter(|id| !held.contains(id))
                .collect(),
        ))
    }
}

/// What a commit's link stages found, to tell once the held relations are pruned.
pub(super) struct LinksTold {
    broke: usize,
    held: bool,
    refused: usize,
    cycle: bool,
}

/// How far off a relation may be and still count as met, when the proof looks for unmet ones
/// (as `drag_props` judges them).
const LINK_SLACK: f64 = 1e-8;

/// How far the source reaches along the Project frame, for placing the linked drawing: the
/// span of its points along `u` (with the points at each end) and along `look`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlanExtent {
    /// The points furthest back and furthest on along `u`.
    pub first: DVec2,
    pub last: DVec2,
    /// The span along `look`, from `S`.
    pub near: f64,
    pub far: f64,
}

impl PlanExtent {
    /// How deep the source is along `look` (at least `min`).
    pub fn depth(&self, min: f64) -> f64 {
        (self.far - self.near).max(min)
    }
}

impl Editor {
    /// The links whose guides are in the drawing (a link whose making was undone isn't).
    pub fn live_links(&self) -> impl Iterator<Item = (usize, &ProofLink)> {
        self.links
            .iter()
            .enumerate()
            .filter(|(_, l)| l.guide.ids().iter().all(|id| self.doc.contains(*id)))
    }

    /// Where link `i`'s source is now.
    pub fn link_source_pos(&self, i: usize) -> Option<DVec2> {
        self.source_pos(self.links.get(i)?.source)
    }

    /// The point link `i`'s source is now (a sketch point, or a jamb's generated point).
    pub fn link_source_id(&self, i: usize) -> Option<EntityId> {
        self.source_point(self.links.get(i)?.source)
    }

    /// An opening's four jamb sources (jambs 0 and 1 at each face), with where each is.
    pub fn jamb_sources(&self, o: OpeningId) -> Vec<(LinkSource, DVec2)> {
        let mut out = Vec::new();
        for face in [WallFace::Left, WallFace::Right] {
            for n in [0u8, 1] {
                let source = LinkSource::Jamb {
                    opening: o,
                    n,
                    face,
                };
                if let Some(p) = self.source_pos(source) {
                    out.push((source, p));
                }
            }
        }
        out
    }

    /// The source a point under the pointer is: an opening's jamb if a wall made it there,
    /// a sketch point if it is one; None for other generated points (a wall's corner).
    pub fn point_source(&self, id: EntityId) -> Option<LinkSource> {
        let at = self.doc.point(id).ok()?;
        if self.opening_of(id).is_none() && !self.doc.generated_entities().contains(&id) {
            return Some(LinkSource::Point(id));
        }
        // (A wall's point at a jamb and the opening's own point there are two points in one
        // place: either is the jamb.)
        let openings: Vec<OpeningId> = self.doc.openings().map(|(o, _)| o).collect();
        openings.into_iter().find_map(|o| {
            self.jamb_sources(o)
                .into_iter()
                .find(|(_, p)| p.distance(at) <= drift_core::tolerance::NEAR)
                .map(|(s, _)| s)
        })
    }

    /// The two jambs of opening `o` a Project of a whole door takes (decision 6): those on the
    /// face the looker sees (whose outward side faces against `look`), else, with no `look`,
    /// those on the face nearer `near`.
    pub fn door_jambs(
        &self,
        o: OpeningId,
        look: Option<DVec2>,
        near: DVec2,
    ) -> Vec<(LinkSource, DVec2)> {
        let all = self.jamb_sources(o);
        let face_of = |f: WallFace| -> Vec<(LinkSource, DVec2)> {
            all.iter()
                .copied()
                .filter(|(s, _)| matches!(s, LinkSource::Jamb { face, .. } if *face == f))
                .collect()
        };
        let (left, right) = (face_of(WallFace::Left), face_of(WallFace::Right));
        let mid = |v: &[(LinkSource, DVec2)]| -> Option<DVec2> {
            (!v.is_empty()).then(|| v.iter().map(|(_, p)| *p).sum::<DVec2>() / v.len() as f64)
        };
        let (Some(ml), Some(mr)) = (mid(&left), mid(&right)) else {
            return if left.is_empty() { right } else { left };
        };
        let take_left = match look {
            // The left face's outward side runs from the right face to it.
            Some(look) if (ml - mr).dot(look).abs() > 1e-9 => (ml - mr).dot(look) < 0.0,
            _ => ml.distance(near) <= mr.distance(near),
        };
        if take_left { left } else { right }
    }

    /// The live link whose guide `id` is (its line or either end).
    pub fn guide_link(&self, id: EntityId) -> Option<usize> {
        self.live_links()
            .find(|(_, l)| l.guide.ids().contains(&id))
            .map(|(i, _)| i)
    }

    /// The live links that are broken (their source is gone).
    pub fn broken_guides(&self) -> Vec<usize> {
        self.live_links()
            .filter(|(_, l)| l.broken)
            .map(|(i, _)| i)
            .collect()
    }

    /// What lights up with `ids` (hovered or picked): a guide's source, a source's guides, and
    /// an opening's jamb guides.
    pub fn link_partners(&self, ids: impl IntoIterator<Item = EntityId>) -> BTreeSet<EntityId> {
        let mut out = BTreeSet::new();
        if self.links.is_empty() {
            return out;
        }
        let live: Vec<(usize, &ProofLink)> = self.live_links().collect();
        let sources: Vec<Option<EntityId>> = live
            .iter()
            .map(|(_, l)| self.source_point(l.source))
            .collect();
        for id in ids {
            let opening = self.opening_of(id);
            for ((_, l), source) in live.iter().zip(&sources) {
                if l.guide.ids().contains(&id) {
                    out.extend(*source);
                } else if *source == Some(id)
                    || matches!(l.source, LinkSource::Jamb { opening: o, .. } if Some(o) == opening)
                {
                    out.insert(l.guide.line);
                }
            }
        }
        out
    }

    /// Take link `i`'s guide out as one undo step ("Remove guide"): relations drawn on it go
    /// with it (decision 5). The link stays, without its guide, so undo brings both back.
    pub fn remove_guide(&mut self, i: usize) -> bool {
        self.remove_guides(&[i]) == 1
    }

    /// Take the guides of links `of` out as one undo step ("Remove guide"), with the
    /// relations drawn on them. Returns how many went (0: none was live, or the edit failed).
    pub fn remove_guides(&mut self, of: &[usize]) -> usize {
        let ids: Vec<EntityId> = of
            .iter()
            .filter_map(|i| self.links.get(*i))
            .map(|l| l.guide.ids())
            .filter(|ids| ids.iter().all(|id| self.doc.contains(*id)))
            .flatten()
            .collect();
        if ids.is_empty() {
            return 0;
        }
        let n = ids.len() / 3;
        self.doc.begin();
        self.doc.delete(ids);
        if self.commit(if n == 1 {
            "Remove guide"
        } else {
            "Remove guides"
        }) {
            n
        } else {
            0
        }
    }

    /// The span of the source's points along `start`'s frame (guides and points on no curve
    /// but guides left out), or None for an empty drawing.
    pub fn plan_extent(&self, start: &ProjectStart) -> Option<PlanExtent> {
        let guides = self.guide_ids();
        let mut out: Option<(PlanExtent, f64, f64)> = None;
        for (id, e) in self.doc.iter() {
            let EntityKind::Point(p) = e.kind else {
                continue;
            };
            if guides.contains(&id) {
                continue;
            }
            let (s, d) = ((p - start.s).dot(start.u), (p - start.s).dot(start.look));
            match &mut out {
                None => {
                    out = Some((
                        PlanExtent {
                            first: p,
                            last: p,
                            near: d,
                            far: d,
                        },
                        s,
                        s,
                    ))
                }
                Some((x, lo, hi)) => {
                    if s < *lo {
                        *lo = s;
                        x.first = p;
                    }
                    if s > *hi {
                        *hi = s;
                        x.last = p;
                    }
                    x.near = x.near.min(d);
                    x.far = x.far.max(d);
                }
            }
        }
        out.map(|(x, _, _)| x)
    }

    /// The sets the snap passes over for guides: their points (never snapped to), and their
    /// lines (snapped to only along themselves). Empty without links.
    pub(crate) fn guide_snap_sets(&self) -> (HashSet<EntityId>, HashSet<EntityId>) {
        let mut points = HashSet::new();
        let mut lines = HashSet::new();
        for l in &self.links {
            points.insert(l.guide.a);
            points.insert(l.guide.b);
            lines.insert(l.guide.line);
        }
        (points, lines)
    }

    /// Whether the open transaction ties a part that guides hold to the plan they come from
    /// (§5.3, the proof's open problem 1): a part it made or related, holding a guide, that
    /// also holds wall geometry or the source of a guide it holds. Solving such a part could
    /// move the plan the guides come from.
    pub(crate) fn ties_plan_to_guides(&self) -> bool {
        let lines: Vec<EntityId> = self.live_links().map(|(_, l)| l.guide.line).collect();
        if lines.is_empty() {
            return false;
        }
        let guides = self.guide_ids();
        // What this edit made, related, or joined (a merge re-points curves; moving a point
        // touches only the point).
        let touched: HashSet<EntityId> = self
            .doc
            .created_in_transaction()
            .into_iter()
            .chain(self.doc.constraint_entities_touched_in_transaction())
            .chain(
                self.doc
                    .entities_touched_in_transaction()
                    .into_iter()
                    .filter(|id| self.doc.get(*id).is_some_and(|e| !e.kind.is_point())),
            )
            .filter(|id| !guides.contains(id))
            .collect();
        if touched.is_empty() {
            return false;
        }
        let lowering = self.lowering();
        let parts = drift_solver::connected_parts_with(&self.doc, lines, lowering.as_deref());
        let plan = self.plan_entities();
        parts.into_iter().any(|part| {
            let scope: HashSet<EntityId> = part.into_iter().collect();
            scope.iter().any(|e| touched.contains(e))
                && (scope.iter().any(|e| plan.contains(e)) || self.feeds_itself(&scope))
        })
    }
}
