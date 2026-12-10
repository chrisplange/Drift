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

use std::collections::HashSet;
use std::rc::Rc;

use drift_core::{CornerKey, Layer, LayerId, OpeningId, Station, WallFace};

use super::*;

/// The name of the locked layer guides are made on.
pub const GUIDES_LAYER: &str = "Guides";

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
        let s = (p - self.s_origin).dot(self.u);
        let foot = self.t_origin + s * self.v;
        let across = self.v.perp();
        (foot + self.reach[0] * across, foot + self.reach[1] * across)
    }
}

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
        let (u, v) = (s.1.normalize_or_zero(), t.1.normalize_or_zero());
        if u == DVec2::ZERO || v == DVec2::ZERO {
            return Err(EditError::Invalid("A link needs two directions".into()));
        }
        let mut link = ProofLink {
            source,
            s_origin: s.0,
            u,
            t_origin: t.0,
            v,
            reach,
            guide: GuideMade {
                line: EntityId(0),
                a: EntityId(0),
                b: EntityId(0),
            },
            broken: false,
        };
        let p = self
            .link_source_at(&link)
            .ok_or_else(|| EditError::Invalid("No such source".into()))?;
        let (pa, pb) = link.guide_ends(p);
        if !(pa.is_finite() && pb.is_finite()) || pa == pb {
            return Err(EditError::Invalid("That guide can't be".into()));
        }
        self.doc.begin();
        let layer = self.guides_layer();
        let a = self.doc.add_point(pa);
        let b = self.doc.add_point(pb);
        let line = match self.doc.add_line(a, b) {
            Ok(l) => l,
            Err(e) => {
                self.doc.rollback();
                self.sync();
                return Err(EditError::Invalid(e.to_string()));
            }
        };
        self.doc.set_style(line, LineKind::Construction);
        for id in [line, a, b] {
            let _ = self.doc.set_entity_layer(id, layer);
        }
        link.guide = GuideMade { line, a, b };
        self.links.push(link);
        if !self.commit("Project") {
            self.links.pop();
            return Err(EditError::Conflict);
        }
        Ok(GuideMade { line, a, b })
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
    fn guides_layer(&mut self) -> LayerId {
        if let Some((id, _)) = self
            .doc
            .layers()
            .find(|(_, l)| l.name == GUIDES_LAYER && l.locked)
        {
            return id;
        }
        self.doc.add_layer(Layer {
            locked: true,
            ..Layer::new(GUIDES_LAYER)
        })
    }

    /// Where a link's source is now, or None if it is gone.
    pub(crate) fn link_source_at(&self, link: &ProofLink) -> Option<DVec2> {
        match link.source {
            LinkSource::Point(id) => self.doc.point(id).ok(),
            LinkSource::Jamb { opening, n, face } => {
                // (`Gen::end`: jamb 0 leaves back along its segment, so its counter-clockwise
                // face is the right one; jamb 1 leaves forward, its counter-clockwise face the
                // left one.)
                let want_ccw = matches!((n, face), (0, WallFace::Right) | (1, WallFace::Left));
                let wall = self.doc.wall(self.doc.opening(opening)?.wall)?;
                let id = wall.made.points.iter().find_map(|(k, id)| match k {
                    CornerKey::Own(e, ccw)
                        if e.at == Station::Jamb(opening, n) && *ccw == want_ccw =>
                    {
                        Some(*id)
                    }
                    _ => None,
                })?;
                self.doc.point(id).ok()
            }
        }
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
    /// centreline, what it and its openings made). A part holding one would let the target's
    /// solve move the plan. (A link's source point is refused only in the part that holds
    /// that link's own guide, a cycle: see [`Self::feeds_itself`]. A part holding the source
    /// of another link is a chain, and that link follows in the next round, §5.2 stage 5.)
    fn plan_entities(&self) -> HashSet<EntityId> {
        let mut out: HashSet<EntityId> = self.doc.generated_entities();
        for (_, w) in self.doc.walls() {
            if let Some(path) = self.doc.path(w.centre) {
                out.extend(path.curves.iter().copied());
                out.extend(self.doc.defining_points(path.curves.iter().copied()));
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
    /// as it was and its unmet relations reported (decision 1).
    pub(super) fn follow_links_staged(&mut self) {
        let rounds = self.links.len();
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
        let mut told = Vec::new();
        if held_now {
            told.push(format!(
                "A linked drawing can't follow: {} relations unmet",
                self.links_unmet.len()
            ));
        }
        if refused > 0 {
            told.push(format!(
                "{refused} linked drawing{} tied to the plan {} guides come from: not solved",
                if refused == 1 { " is" } else { "s are" },
                if refused == 1 { "its" } else { "their" }
            ));
        }
        if cycle {
            told.push("Links go round in a cycle: some guides are stale".into());
        }
        if !told.is_empty() {
            self.out.notice = Some(told.join(". "));
        }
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

/// How far off a relation may be and still count as met, when the proof looks for unmet ones
/// (as `drag_props` judges them).
const LINK_SLACK: f64 = 1e-8;
