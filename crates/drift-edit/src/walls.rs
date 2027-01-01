//! Walls in the editor: keeping them regenerated as the drawing changes
//! ([`Editor::follow_walls`], run by every commit and drag step), who owns what, the owner
//! guard modify tools ask, picking a wall by any of its parts, and the wall commands (set
//! its thickness, justification or poché, explode it, make walls from curves).
//!
//! The geometry is `drift_geom::walls`; the record is `drift_core::Wall`. See
//! `docs/walls-design.md`.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::rc::Rc;

use drift_core::{
    DVec2, Document, EntityId, EntityKind, FillStyle, Justify, Kind, LineKind, Owner, Owners, Path,
    PropertyDim, PropertyRef, Shape, Wall, WallEnd, WallId,
};

use crate::editor::{EditError, Editor};

/// What a modify tool wants to do to entities that may belong to walls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    /// Trim, extend or split.
    Cut,
    /// Fillet or chamfer.
    Round,
    /// Make construction (or solid).
    Construction,
    /// Make walls from them.
    MakeWalls,
    /// Move, turn or scale them (G, R, a drag, a nudge, the transform box).
    Move,
}

/// Thickness presets for the tool bar and Inspector: (label, actual thickness in mm).
#[derive(Clone, Debug)]
pub struct Preset {
    pub label: &'static str,
    pub mm: f64,
}

const INCH: f64 = drift_core::units::MM_PER_INCH;

impl Editor {
    /// Who owns which entity among what walls, offsets and arrays made, if it is known
    /// without going through them all.
    pub(crate) fn owners_known(&self) -> Option<Rc<Owners>> {
        let kept = self.wall_owner_cache.borrow();
        let (of, owners) = kept.as_ref()?;
        (*of == self.doc.make_up()).then(|| owners.clone())
    }

    /// Who owns which entity among the walls (kept while the drawing's make-up is the same:
    /// moving things changes no owner, so a drag doesn't ask again).
    pub fn wall_owners(&self) -> Rc<Owners> {
        if let Some(o) = self.owners_known() {
            debug_assert!(
                self.doc.len() > 2000 || *o == self.doc.wall_owners(),
                "the owners kept aren't the drawing's"
            );
            return o;
        }
        let revision = self.doc.make_up();
        let o = Rc::new(self.doc.wall_owners());
        *self.wall_owner_cache.borrow_mut() = Some((revision, o.clone()));
        o
    }

    /// The wall an entity belongs to (a face, corner or centreline curve or point).
    pub fn wall_of(&self, id: EntityId) -> Option<WallId> {
        if !self.doc.has_walls() {
            return None;
        }
        self.wall_owners().wall(id)
    }

    /// The thickness new walls get: the tool bar's, else 4½″ (a 2×4 wall, finished) in
    /// imperial drawings and 100 mm in metric ones.
    pub fn wall_thickness_now(&self) -> f64 {
        if self.prefs.wall_thickness > 0.0 {
            self.prefs.wall_thickness
        } else if self.doc.units().length.is_metric() {
            100.0
        } else {
            4.5 * INCH
        }
    }

    /// The thickness presets of the drawing's size set (by its units unless it names one).
    pub fn wall_presets(&self) -> &'static [Preset] {
        crate::library::sizes::for_doc(&self.doc).wall_presets()
    }

    /// The poché new walls get.
    pub fn wall_poche_now(&self) -> Option<FillStyle> {
        self.prefs
            .wall_poche
            .on
            .then(|| self.prefs.wall_poche.style.clone())
    }

    /// A wall's centreline curves.
    pub fn wall_curves(&self, w: WallId) -> Vec<EntityId> {
        self.doc
            .wall(w)
            .and_then(|w| self.doc.path(w.centre))
            .map(|p| p.curves.clone())
            .unwrap_or_default()
    }

    /// What picking a wall selects: its centreline curves (and its group, if it is in one
    /// that isn't open).
    pub fn wall_pick_set(&self, w: WallId) -> BTreeSet<EntityId> {
        let curves = self.wall_curves(w);
        let Some(&first) = curves.first() else {
            return BTreeSet::new();
        };
        let mut set = match self.doc.group_of(first) {
            Some(g) if self.open_group != Some(g) => self
                .doc
                .group(g)
                .map(|g| g.members.clone())
                .unwrap_or_default(),
            _ => BTreeSet::new(),
        };
        set.extend(curves);
        set
    }

    /// The walls picked, whole or by any of their segments: what the Inspector and wall
    /// commands act on (thickness, justification, fill and joins are the whole wall's).
    pub fn selected_walls(&self) -> BTreeSet<WallId> {
        if !self.doc.has_walls() {
            return BTreeSet::new();
        }
        let owners = self.wall_owners();
        let curve = |id: &EntityId| self.doc.get(*id).is_some_and(|e| !e.kind.is_point());
        self.selection
            .iter()
            .filter(|id| curve(id))
            .filter_map(|id| match owners.get(*id) {
                Some(Owner::Centre(w)) => Some(w),
                _ => None,
            })
            .collect()
    }

    /// The walls all of whose centreline curves are among `ids`.
    pub(crate) fn walls_among(&self, ids: &BTreeSet<EntityId>) -> BTreeSet<WallId> {
        if !self.doc.has_walls() {
            return BTreeSet::new();
        }
        let owners = self.wall_owners();
        let candidates: BTreeSet<WallId> = ids
            .iter()
            .filter_map(|id| match owners.get(*id) {
                Some(Owner::Centre(w)) => Some(w),
                _ => None,
            })
            .collect();
        candidates
            .into_iter()
            .filter(|w| {
                let curves = self.wall_curves(*w);
                !curves.is_empty() && curves.iter().all(|c| ids.contains(c))
            })
            .collect()
    }

    /// Picking a wall's face, corner or poché picks the wall: its centreline curves. Points
    /// of its centreline stay points (they are its grips).
    pub(crate) fn walls_for_picks(&self, ids: impl IntoIterator<Item = EntityId>) -> Vec<EntityId> {
        if !self.doc.has_made() {
            return ids.into_iter().collect();
        }
        let owners = self.wall_owners();
        let mut out = Vec::new();
        let mut copies = Vec::new();
        for id in ids {
            match owners.get(id) {
                Some(Owner::Wall(w)) => out.extend(self.wall_curves(w)),
                Some(Owner::Opening(o, _)) => out.extend(self.opening_pick_set(o)),
                Some(Owner::Offset(x)) => out.extend(self.offset_curves(x)),
                Some(Owner::Sweep(s)) => out.extend(self.sweep_pick_set(s)),
                Some(Owner::Array(_)) => copies.push(id),
                _ => out.push(id),
            }
        }
        if !copies.is_empty() {
            out.extend(self.whole_copies(copies));
        }
        out
    }

    /// The walls whose poché `fill` is (none if it isn't a poché).
    pub(crate) fn walls_of_fill(&self, fill: drift_core::FillId) -> BTreeSet<WallId> {
        if !self.doc.has_walls() {
            return BTreeSet::new();
        }
        let owners = self.wall_owners();
        if !owners.fills.contains_key(&fill) {
            return BTreeSet::new();
        }
        let outline: BTreeSet<EntityId> = self
            .doc
            .fill(fill)
            .map(|f| f.boundary.iter().copied().collect())
            .unwrap_or_default();
        // The walls of its region: owners of its outline (and of its holes).
        let mut walls: BTreeSet<WallId> = outline.iter().filter_map(|c| owners.wall(*c)).collect();
        if let Some(lead) = owners.fills.get(&fill).copied()
            && let Some(w) = self.doc.wall(lead)
        {
            for p in w.made.outlines.values() {
                if let Some(path) = self.doc.path(*p) {
                    walls.extend(path.curves.iter().filter_map(|c| owners.wall(*c)));
                }
            }
        }
        walls
    }

    /// Centreline curves and points not shown: those of walls neither picked nor hovered,
    /// unless centrelines are shown (the Wall or Dimension tool, or View → Wall centrelines).
    pub fn hidden_centrelines(&self) -> BTreeSet<EntityId> {
        if !self.doc.has_walls() || self.show_centrelines {
            return BTreeSet::new();
        }
        let owners = self.wall_owners();
        let mut shown: BTreeSet<WallId> = self.selected_walls();
        let lit = self
            .hovered
            .iter()
            .chain(self.selection.iter())
            .chain(self.highlight.iter());
        for id in lit {
            if let Some(w) = owners.wall(*id) {
                shown.insert(w);
            }
        }
        owners
            .of
            .iter()
            .filter(|(_, o)| matches!(o, Owner::Centre(w) if !shown.contains(w)))
            .map(|(id, _)| *id)
            .collect()
    }

    /// Centreline curves and points of walls that aren't picked (none while centrelines are
    /// shown): their relations' glyphs stay hidden, so they don't sit in a poché taking
    /// clicks meant for the wall.
    pub fn unpicked_centrelines(&self) -> BTreeSet<EntityId> {
        if !self.doc.has_walls() || self.show_centrelines {
            return BTreeSet::new();
        }
        let picked = self.selected_walls();
        self.wall_owners()
            .of
            .iter()
            .filter(|(_, o)| matches!(o, Owner::Centre(w) if !picked.contains(w)))
            .map(|(id, _)| *id)
            .collect()
    }

    /// The owner guard: what a modify tool may do to `ids`. Cuts and rounds of a wall's
    /// faces are refused (its centreline is what to edit), as is making walls of a wall or
    /// making its parts construction. Returns false (with a notice) when refused.
    pub fn guard_owned(&mut self, ids: &[EntityId], op: Op) -> bool {
        if !self.doc.has_made() {
            return true;
        }
        let owners = self.wall_owners();
        let generated = ids.iter().any(|id| owners.by_wall(*id));
        let centre = ids
            .iter()
            .any(|id| matches!(owners.get(*id), Some(Owner::Centre(_))));
        let piece = ids.iter().any(|id| owners.offset(*id).is_some());
        let only_pieces = piece && ids.iter().all(|id| owners.offset(*id).is_some());
        let copy = ids.iter().any(|id| owners.array(*id).is_some());
        let only_copies = copy && ids.iter().all(|id| owners.array(*id).is_some());
        let trim = ids.iter().any(|id| owners.sweep(*id).is_some());
        let only_trim = trim && ids.iter().all(|id| owners.sweep(*id).is_some());
        let refused = match op {
            Op::Cut | Op::Round | Op::Construction | Op::MakeWalls if trim => {
                Some(crate::sweeps::FOLLOWS.to_owned())
            }
            Op::Move if only_trim => Some(crate::sweeps::FOLLOWS.to_owned()),
            Op::Cut | Op::Round | Op::Construction if copy => {
                Some(crate::arrays::FOLLOWS.to_owned())
            }
            Op::MakeWalls if self.array_in_the_way(ids.iter().copied()).is_some() => self
                .array_in_the_way(ids.iter().copied())
                .map(str::to_owned),
            Op::Move if only_copies => Some(crate::arrays::FOLLOWS.to_owned()),
            Op::Cut if generated => {
                Some("Wall faces follow the wall: trim its centreline, or Explode it".to_owned())
            }
            Op::Cut if piece => Some(
                "An offset's curves follow its source: trim the source, or Detach the offset"
                    .to_owned(),
            ),
            Op::Round if generated => Some(
                "Wall faces follow the wall: round its centreline's corner, or Explode it"
                    .to_owned(),
            ),
            Op::Round if piece => Some(
                "An offset's curves follow its source: round the source's corner, or Detach \
                 the offset"
                    .to_owned(),
            ),
            Op::Construction if generated || centre => {
                Some("A wall's lines follow the wall: Explode it to change them".to_owned())
            }
            Op::MakeWalls if generated || centre => Some("That is already a wall".to_owned()),
            Op::MakeWalls if piece => Some("Detach the offset first".to_owned()),
            Op::Move if only_pieces => Some(
                "An offset's curves follow its source: move the source, or Detach the offset"
                    .to_owned(),
            ),
            _ => None,
        };
        match refused {
            Some(n) => {
                self.out.notice = Some(n);
                false
            }
            None => true,
        }
    }

    /// [`guard_owned`](Self::guard_owned) as an edit's error.
    pub(crate) fn refuse_owned(&mut self, ids: &[EntityId], op: Op) -> Result<(), EditError> {
        if self.guard_owned(ids, op) {
            Ok(())
        } else {
            Err(EditError::Invalid(
                self.out.notice.take().unwrap_or_default(),
            ))
        }
    }

    // ----- Keeping walls generated --------------------------------------------------------

    /// What the open transaction did to what walls are made from: nothing; only moved
    /// centreline points or curves, by segment; or more (a
    /// wall or its centreline changed otherwise), when every wall is made again.
    fn wall_edit(&self) -> WallEdit {
        let (walls, paths) = self.doc.walls_and_paths_touched_in_transaction();
        // An opening added, moved or resized: the segments it was and is on are cut again
        // (only where it is, if its keys stay: sliding it along).
        let mut cut: BTreeSet<(WallId, u16)> = BTreeSet::new();
        for o in self.doc.openings_touched_in_transaction() {
            let before = self.doc.opening_before_transaction(o);
            let now = self.doc.opening(o).cloned();
            if before.is_none() || now.is_none() {
                return WallEdit::Full;
            }
            cut.extend(before.iter().chain(&now).map(|x| (x.wall, x.seg)));
        }
        // A wall's record changed (not just what it made): added, removed, re-thickened…
        for w in walls {
            let strip = |w: Option<Wall>| {
                w.map(|w| Wall {
                    made: Default::default(),
                    ..w
                })
            };
            if strip(self.doc.wall_before_transaction(w)) != strip(self.doc.wall(w).cloned()) {
                return WallEdit::Full;
            }
        }
        // Each centreline curve and point, the segments it is part of.
        let mut segments: HashMap<EntityId, Vec<(WallId, u16)>> = HashMap::new();
        let mut centres: HashSet<drift_core::PathId> = HashSet::new();
        for (id, w) in self.doc.walls() {
            centres.insert(w.centre);
            let Some(path) = self.doc.path(w.centre) else {
                continue;
            };
            for (k, c) in path.curves.iter().enumerate() {
                let seg = (id, k as u16);
                segments.entry(*c).or_default().push(seg);
                if let Some(e) = self.doc.get(*c) {
                    for p in e.kind.points() {
                        segments.entry(p).or_default().push(seg);
                    }
                }
            }
        }
        if paths.iter().any(|p| centres.contains(p)) {
            return WallEdit::Full;
        }
        let mut moved: BTreeSet<(WallId, u16)> = BTreeSet::new();
        let mut shifted: BTreeSet<WallId> = BTreeSet::new();
        for id in self.doc.entities_touched_in_transaction() {
            let Some(segs) = segments.get(&id) else {
                continue;
            };
            // A centreline curve split, trimmed, made or deleted: more than a move.
            let curve = self.doc.get(id).is_some_and(|e| !e.kind.is_point());
            if curve
                && (self.doc.reshaped_in_transaction(id)
                    || self.doc.entity_before_transaction(id).is_none())
            {
                return WallEdit::Full;
            }
            moved.extend(segs.iter().copied());
            shifted.extend(segs.iter().map(|(w, _)| *w));
        }
        moved.extend(cut);
        if moved.is_empty() {
            WallEdit::None
        } else {
            WallEdit::Moved(moved, shifted)
        }
    }

    /// Regenerate the walls an edit touched, inside its open transaction (so undo takes the
    /// regeneration back with the edit): centrelines follow splits, trims and fillets, runs
    /// cut in two become two walls, tee ends follow their hosts, and faces, corners, outlines
    /// and pochés are updated by key. Where only centreline points moved and the joins stay
    /// what they were, only the nodes round the moved segments are worked out again.
    /// Whether joined ends were made to share a point (after the edit's solve, so driven
    /// dimensions on them want measuring again).
    ///
    /// This is a commit's: a dimension on an opening that can't be met as things end up
    /// becomes a reference (see [`crate::opening_dims`]). An edit that makes walls again on
    /// its way asks [`follow_walls_within`](Self::follow_walls_within).
    pub(crate) fn follow_walls(&mut self) -> bool {
        self.follow_walls_held(None, true)
    }

    /// [`follow_walls`](Self::follow_walls) part-way through an edit (a slide's frame, a
    /// step of a distribute): nothing is settled yet.
    pub(crate) fn follow_walls_within(&mut self) -> bool {
        self.follow_walls_held(None, false)
    }

    /// [`follow_walls`](Self::follow_walls), keeping `joins` (a drag's) for the ends that
    /// aren't live. Without them (a commit), an end left joined to another by where it is
    /// takes that end's point: made by the Wall tool or a drag, an L moves together after.
    /// Whether any did (never with `joins`).
    ///
    /// Openings that dimensions hold go where those say (see [`crate::opening_dims`]): before
    /// the walls are made, and again after, the walls then made once more for any that moved.
    pub(crate) fn follow_walls_with(&mut self, joins: Option<&drift_geom::walls::Joins>) -> bool {
        self.follow_walls_held(joins, false)
    }

    fn follow_walls_held(
        &mut self,
        joins: Option<&drift_geom::walls::Joins>,
        settle: bool,
    ) -> bool {
        self.hold_openings_before();
        let mut shared = self.follow_walls_once(joins);
        for _ in 0..crate::opening_dims::HOLD_ROUNDS {
            if !self.hold_openings_after(settle) {
                break;
            }
            shared |= self.follow_walls_once(joins);
        }
        shared
    }

    /// [`follow_walls_with`](Self::follow_walls_with), the openings left where their records
    /// have them.
    pub(crate) fn follow_walls_once(&mut self, joins: Option<&drift_geom::walls::Joins>) -> bool {
        // (Openings that went with their walls say so, even when no wall is left.)
        self.note_gone_openings();
        if !self.doc.has_walls() || !self.doc.in_transaction() {
            return false;
        }
        let report = match self.wall_edit() {
            WallEdit::None => return false,
            WallEdit::Moved(moved, shifted) => {
                // Tees follow what moved first. (Only walls whose
                // centrelines moved: an opening added, slid or resized moves no wall, and its
                // edit moves nothing else.)
                let before = self.doc.revision();
                if !shifted.is_empty() {
                    self.follow_tees(Some(&shifted), None);
                }
                let edit = if self.doc.revision() == before {
                    WallEdit::Moved(moved, shifted)
                } else {
                    self.wall_edit()
                };
                // Openings stay where they are while one end of their segment moves.
                if let WallEdit::Moved(moved, _) = &edit {
                    self.keep_openings_in_place(Some(moved));
                }
                let fast = match &edit {
                    WallEdit::Moved(moved, _) => {
                        drift_geom::walls::regenerate_moved_with(&mut self.doc, moved, joins)
                    }
                    WallEdit::None => Some(Default::default()),
                    WallEdit::Full => None,
                };
                match fast {
                    Some(r) => {
                        // Openings ride along with the segments that moved.
                        if let WallEdit::Moved(moved, _) = &edit {
                            self.follow_openings(Some(moved));
                        }
                        r
                    }
                    None => self.regenerate_walls(joins),
                }
            }
            WallEdit::Full => self.regenerate_walls(joins),
        };
        let shared = joins.is_none() && self.share_joined_points(&report.aliased);
        let report = if shared {
            let r = drift_geom::walls::regenerate(&mut self.doc);
            self.follow_openings(None);
            r
        } else {
            report
        };
        if self.out.notice.is_none()
            && let Some(n) = report.notices.first()
        {
            self.out.notice = Some(n.clone());
        }
        shared
    }

    /// Every wall made again after a structural edit: centrelines normalized, openings
    /// re-seated on what runs where they were, then the walls (keeping `joins`, a drag's)
    /// and the openings' symbols.
    fn regenerate_walls(
        &mut self,
        joins: Option<&drift_geom::walls::Joins>,
    ) -> drift_geom::walls::Report {
        self.normalize_walls();
        // (An opening a dimension holds stays measured from the end it was: see
        // `opening_dims`.)
        let sides = self.held_sides();
        self.reseat_openings();
        self.keep_held_sides(&sides);
        self.keep_openings_in_place(None);
        let report = drift_geom::walls::regenerate_with(&mut self.doc, joins);
        self.follow_openings(None);
        report
    }

    /// Two ends joined by where they are (`aliased`: each point to the one naming its join),
    /// one of whose points this transaction moved or made, become one point, where their
    /// straight centrelines cross (when that is near both ends): the faces were made meeting there already, so nothing
    /// moves but the centrelines' ends, and the walls move together from then on. (Not where
    /// more than two meet, or a centreline there is curved or runs straight on.) Whether
    /// any did.
    ///
    /// This runs after the edit's solve, so it never moves an end that relations hold (see
    /// [`held_by_relations`](Self::held_by_relations)): the corner is the held end, and the
    /// other wall comes to it across, keeping its direction, where nothing holds its far end
    /// either (else, and where both ends are held, they stay joined by where they are). (A
    /// held end moved here would commit its relation unmet, and the next solving edit would
    /// jump the wall and its openings back to it.) Tees on the walls that moved follow them.
    fn share_joined_points(&mut self, aliased: &BTreeMap<EntityId, EntityId>) -> bool {
        let mut groups: BTreeMap<EntityId, Vec<EntityId>> = BTreeMap::new();
        for (&p, &root) in aliased {
            if p != root {
                groups.entry(root).or_insert_with(|| vec![root]).push(p);
            }
        }
        if groups.is_empty() {
            return false;
        }
        let holds = Holds::of(self);
        // Each run end's point: its wall, its segment's line (from the end, inwards), and, for
        // a run of one segment, its other end's point and which end of the run that is.
        type End = (WallId, Option<(DVec2, DVec2)>, Option<(EntityId, usize)>);
        let mut ends: HashMap<EntityId, End> = HashMap::new();
        for (id, wall) in self.doc.walls() {
            let Ok((segs, points, closed)) = drift_geom::walls::regen::centreline(&self.doc, wall)
            else {
                continue;
            };
            if closed || segs.is_empty() {
                continue;
            }
            let line = |s: &drift_geom::walls::Seg, start: bool| match *s {
                drift_geom::walls::Seg::Line { a, b } => Some(if start { (a, b) } else { (b, a) }),
                drift_geom::walls::Seg::Arc { .. } => None,
            };
            let n = points.len();
            let one = segs.len() == 1;
            ends.insert(
                points[0],
                (id, line(&segs[0], true), one.then(|| (points[n - 1], 1))),
            );
            ends.insert(
                points[n - 1],
                (
                    id,
                    line(&segs[segs.len() - 1], false),
                    one.then(|| (points[0], 0)),
                ),
            );
        }
        let joined: HashSet<EntityId> = aliased.iter().flat_map(|(&p, &q)| [p, q]).collect();
        let mut moved_walls: BTreeSet<WallId> = BTreeSet::new();
        let mut any = false;
        for (_, members) in groups {
            let &[a, b] = members.as_slice() else {
                continue;
            };
            let touched = |id: EntityId| {
                self.doc.touched_in_transaction(id)
                    || self.doc.entity_before_transaction(id).is_none()
            };
            if !(touched(a) || touched(b)) || !self.doc.contains(a) || !self.doc.contains(b) {
                continue;
            }
            // Walls on different layers join by where they are, never by one point (#428):
            // with automatic relations, a Coincident relation holds the corner together.
            // Only for an end made now (the Wall tool's): a hold taken off later isn't put back
            // by the next edit there.
            let across = !crate::editor::points_share_layer(&self.doc, a, b);
            let made = |id: EntityId| self.doc.entity_before_transaction(id).is_none();
            if across && !(self.prefs.auto_relations && (made(a) || made(b))) {
                continue;
            }
            let (Some(&(wa, Some((pa, qa)), far_a)), Some(&(wb, Some((pb, qb)), far_b))) =
                (ends.get(&a), ends.get(&b))
            else {
                continue;
            };
            let Some(x) = drift_geom::intersect::line_line(pa, qa - pa, pb, qb - pb) else {
                continue;
            };
            let x = x.at;
            // (Only a corner where the ends are: not where the lines happen to cross far off.)
            let thick = |w: WallId| self.doc.wall(w).map_or(0.0, |w| w.thickness);
            let reach = thick(wa).max(thick(wb)) + drift_geom::walls::regen::snap(&self.doc);
            if x.distance(pa) > reach || x.distance(pb) > reach {
                continue;
            }
            // An end relations hold stays where the solve put it: the corner is there, and the
            // other wall comes to it across (along its own line, if it already passes there).
            let x = match (
                self.held_by_relations(a, b, wa, &holds),
                self.held_by_relations(b, a, wb, &holds),
            ) {
                (false, false) => x,
                (true, true) => continue,
                (held_a, _) => {
                    let (to, (pc, qc), far, wc) = if held_a {
                        (pa, (pb, qb), far_b, wb)
                    } else {
                        (pb, (pa, qa), far_a, wa)
                    };
                    let u = (qc - pc).normalize_or_zero();
                    let off = (to - pc) - u * (to - pc).dot(u);
                    let scale = to.abs().max_element().max(pc.abs().max_element());
                    if off.length() > drift_core::tolerance::same(scale) {
                        let Some((far, which)) = far else {
                            continue;
                        };
                        if !self.shifts_freely(wc, far, which, &holds, &joined) {
                            continue;
                        }
                        let at = self.doc.point(far).unwrap_or(qc);
                        let _ = self.doc.set_point(far, at + off);
                    }
                    to
                }
            };
            moved_walls.extend([wa, wb]);
            if across {
                let moved = [a, b]
                    .iter()
                    .any(|p| self.doc.point(*p).is_ok_and(|q| q != x));
                let _ = self.doc.set_point(a, x);
                let _ = self.doc.set_point(b, x);
                let held = self.doc.constraints_on(a).any(|c| {
                    matches!(
                        self.doc.constraint(c),
                        Some(&drift_core::Constraint::Coincident { a: p, b: q })
                            if (p, q) == (a, b) || (p, q) == (b, a)
                    )
                });
                let added = !held
                    && self
                        .doc
                        .add_constraint(drift_core::Constraint::Coincident { a, b })
                        .is_ok();
                any |= moved || added;
                continue;
            }
            let _ = self.doc.set_point(a, x);
            let _ = self.doc.set_point(b, x);
            if self.doc.merge_points(b, a).is_err() {
                continue;
            }
            any = true;
            // A run joined to its own start closes.
            if wa == wb
                && let Some(w) = self.doc.wall(wa)
                && let Some(mut path) = self.doc.path(w.centre).cloned()
                && !path.closed
            {
                let centre = w.centre;
                path.closed = true;
                let _ = self.doc.set_path(centre, path);
            }
        }
        if !moved_walls.is_empty() {
            self.follow_tees(Some(&moved_walls), Some(&holds));
        }
        any
    }

    /// Whether a solve put centreline end `p` of wall `wall` where it is, so the join mustn't
    /// move it: it is on a locked layer, or a driving relation (stored, or lowered from the
    /// walls' own: see [`Holds`]) names it, or another curve than the wall's own centreline
    /// uses it (moving `p` along the wall's line would turn that curve or take its end off
    /// it), or a relation names the wall's own segment through it other than for its
    /// direction (moving the end along its own line to where the centrelines cross keeps the
    /// line horizontal, parallel or on another's line). A Coincident with `other`, the end it
    /// is joined to, doesn't count: it holds the join itself.
    fn held_by_relations(&self, p: EntityId, other: EntityId, wall: WallId, holds: &Holds) -> bool {
        if holds.locked.contains(&p) || holds.lowered.contains(&p) {
            return true;
        }
        let centre = self.doc.wall(wall).map(|w| w.centre);
        let join = |c: &drift_core::Constraint| {
            matches!(*c, drift_core::Constraint::Coincident { a: q, b: r }
                if (q, r) == (p, other) || (q, r) == (other, p))
        };
        self.doc
            .constraints_on(p)
            .any(|c| !self.doc.is_driven(c) && self.doc.constraint(c).is_some_and(|c| !join(c)))
            || self.doc.users_of(p).any(|curve| {
                centre.is_none()
                    || self.doc.path_of(curve) != centre
                    || holds.locked.contains(&curve)
                    || holds.lowered.contains(&curve)
                    || self.doc.constraints_on(curve).any(|c| {
                        !self.doc.is_driven(c)
                            && self
                                .doc
                                .constraint(c)
                                .is_some_and(|c| !slide_keeps(c, curve))
                    })
            })
    }

    /// Whether wall `w`, a run of one segment, can move across (keeping its direction) by
    /// moving its other end `far` (the run's end `which`) as well: nothing holds that end (no
    /// relation, no other curve, no join, no lock), its segment's relations are all kept by a
    /// move across (they set only its direction), and no wall teed onto it has its end held
    /// there.
    fn shifts_freely(
        &self,
        w: WallId,
        far: EntityId,
        which: usize,
        holds: &Holds,
        joined: &HashSet<EntityId>,
    ) -> bool {
        let Some(wall) = self.doc.wall(w) else {
            return false;
        };
        let end = &wall.ends[which];
        if end.tee.is_some() || joined.contains(&far) {
            return false;
        }
        if holds.locked.contains(&far)
            || holds.mentioned.contains(&far)
            || self.doc.constraints_on(far).any(|c| !self.doc.is_driven(c))
        {
            return false;
        }
        let mut users = self.doc.users_of(far);
        let (Some(seg), None) = (users.next(), users.next()) else {
            return false;
        };
        // (Walls teed onto it follow it across, unless their ends are held.)
        let teed = self.doc.walls().any(|(id, other)| {
            (0..2).any(|k| {
                other.ends[k].tee.is_some_and(|(h, _)| h == w)
                    && self
                        .run_end_point(other, k)
                        .is_none_or(|q| self.held_by_relations(q, q, id, holds))
            })
        });
        if teed {
            return false;
        }
        !holds.locked.contains(&seg)
            && !holds.mentioned.contains(&seg)
            && self
                .doc
                .constraints_on(seg)
                .all(|c| self.doc.is_driven(c) || self.doc.constraint(c).is_some_and(shift_keeps))
    }

    /// Every wall regenerated, inside the open transaction (opening a file: what an older
    /// build edited is made again). The number of generated entities that had to change.
    pub(crate) fn repair_walls(&mut self) -> usize {
        if !self.doc.has_walls() {
            return 0;
        }
        self.normalize_walls();
        let rebuilt = drift_geom::walls::regenerate(&mut self.doc).rebuilt;
        self.follow_openings(None);
        rebuilt
    }

    /// Centrelines as the edit left them: a centreline curve split, trimmed or filleted takes
    /// the new curves into its path; a run cut in two becomes two walls; centrelines stay
    /// construction; tee ends follow what they meet.
    fn normalize_walls(&mut self) {
        let created: Vec<EntityId> = self
            .doc
            .created_in_transaction()
            .into_iter()
            .filter(|c| {
                matches!(
                    self.doc.get(*c).map(|e| e.kind),
                    Some(EntityKind::Line { .. } | EntityKind::Arc { .. })
                ) && self.doc.path_of(*c).is_none()
            })
            .collect();
        let ids: Vec<WallId> = self.doc.walls().map(|(id, _)| id).collect();
        let (_, paths) = self.doc.walls_and_paths_touched_in_transaction();
        // Each run cut in two (or with a piece gone): the walls its pieces are now.
        let mut cut_runs: Vec<(WallId, Vec<WallId>)> = Vec::new();
        for id in ids {
            let Some(wall) = self.doc.wall(id).cloned() else {
                continue;
            };
            let Some(path) = self.doc.path(wall.centre).cloned() else {
                continue;
            };
            let own: Vec<EntityId> = path
                .curves
                .iter()
                .copied()
                .filter(|c| self.doc.contains(*c))
                .collect();
            let reshaped = own.iter().any(|c| self.doc.reshaped_in_transaction(*c));
            let mut pool: Vec<EntityId> = own.clone();
            if reshaped {
                // New curves meeting this centreline's points (a split's other half, a
                // fillet's arc).
                let pts: HashSet<EntityId> = self
                    .doc
                    .defining_points(own.iter().copied())
                    .into_iter()
                    .collect();
                for c in &created {
                    if self
                        .doc
                        .get(*c)
                        .and_then(|e| e.kind.ends())
                        .is_some_and(|e| e.iter().any(|p| pts.contains(p)))
                    {
                        pool.push(*c);
                    }
                }
            }
            // A deleted centreline curve is already gone from its path (the document drops
            // it, #338): what is left may no longer run end to end. Checked in the path's
            // order, as regeneration walks it (a run may start on a curve drawn end to start).
            let broken = paths.contains(&wall.centre)
                && !matches!(
                    runs_in_order(&own, path.closed, |c| self.live_ends(c)).as_slice(),
                    [r] if r.curves == own && r.closed == path.closed
                );
            // A curve gone from the run, even with the rest still end to end (its end
            // segment trimmed away): the run has lost an end, or more.
            let before = self.doc.path_before_transaction(wall.centre);
            let lost = before
                .as_ref()
                .is_some_and(|p| p.curves.iter().any(|c| !self.doc.contains(*c)));
            if !reshaped && !broken && !lost && own.len() == path.curves.len() {
                self.keep_construction(&own);
                continue;
            }
            let pieces: Vec<(Vec<EntityId>, bool)> = if reshaped {
                chains(&self.doc, &pool)
            } else {
                // Only curves gone: the pieces left, each in the run's order.
                let wrap = before.as_ref().map_or(path.closed, |p| p.closed);
                runs_in_order(&own, wrap, |c| self.live_ends(c))
                    .into_iter()
                    .map(|r| (r.curves, r.closed))
                    .collect()
            };
            if pieces.is_empty() {
                continue;
            }
            let cut = broken || lost || pieces.len() > 1;
            // The run as it was, to keep each piece's way (whenever it is chained again) and,
            // when it was cut, the ends that are still each piece's.
            let was = before.and_then(|p| {
                let then = |c: EntityId| {
                    self.doc
                        .entity_before_transaction(c)
                        .and_then(|e| e.kind.ends())
                };
                let mut runs = runs_in_order(&p.curves, p.closed, then);
                (runs.len() == 1).then(|| runs.remove(0))
            });
            let mut made: Vec<(Vec<EntityId>, bool, [WallEnd; 2])> = Vec::new();
            for (k, (mut curves, closed)) in pieces.into_iter().enumerate() {
                let mut ends = if k == 0 {
                    wall.ends.clone()
                } else {
                    Default::default()
                };
                if let Some(was) = &was {
                    if !closed && self.runs_against(&curves, was) {
                        match curves.as_slice() {
                            [c] => {
                                // (A lone line turns round; a lone arc can't.)
                                if let Some(EntityKind::Line { a, b }) =
                                    self.doc.get(*c).map(|e| e.kind)
                                {
                                    let _ = self
                                        .doc
                                        .set_entity_kind(*c, EntityKind::Line { a: b, b: a });
                                }
                            }
                            _ => curves.reverse(),
                        }
                    }
                    if cut {
                        ends = self.ends_still_at(&curves, closed, was, &wall);
                    }
                }
                made.push((curves, closed, ends));
            }
            let mut pieces_made = vec![id];
            let mut made = made.into_iter();
            // (One for each piece, and there are pieces: checked above.)
            let Some((curves, closed, ends)) = made.next() else {
                continue;
            };
            let new_path = Path { curves, closed };
            if self.doc.path(wall.centre) != Some(&new_path) {
                let _ = self.doc.set_path(wall.centre, new_path);
            }
            if ends != wall.ends {
                let mut first = wall.clone();
                first.ends = ends;
                let _ = self.doc.set_wall(id, first);
            }
            self.keep_construction(&pool);
            // The other pieces of a run cut in two are walls of their own, like it.
            for (curves, closed, ends) in made {
                if let Ok(p) = self.doc.add_path(Path { curves, closed }) {
                    let mut copy = wall.clone();
                    copy.centre = p;
                    copy.made = Default::default();
                    copy.ends = ends;
                    if let Ok(w) = self.doc.add_wall(copy) {
                        let of = drift_core::ViewThing::Wall;
                        self.doc.carry_thing(of(id), &[of(w)]);
                        pieces_made.push(w);
                    }
                }
            }
            if cut {
                cut_runs.push((id, pieces_made));
            }
        }
        self.retarget_tees(&cut_runs);
        // (Not for an opening placed or deleted alone: it moves no wall, so no end follows
        // anything, and an end left off its host's centreline stays where it is.)
        if !self.doc.only_openings_touched_in_transaction() {
            self.follow_tees(None, None);
        }
    }

    /// A curve's end points as it is now.
    fn live_ends(&self, c: EntityId) -> Option<[EntityId; 2]> {
        self.doc.get(c).and_then(|e| e.kind.ends())
    }

    /// `curves` walked as one open run, as they are now: None if they don't make one.
    fn one_run(&self, curves: &[EntityId]) -> Option<Run> {
        let mut runs = runs_in_order(curves, false, |c| self.live_ends(c));
        (runs.len() == 1 && !runs[0].points.is_empty()).then(|| runs.remove(0))
    }

    /// Whether a piece of a run, `curves` in order, runs the other way to the run it was
    /// (`was`): judged by the first curve both have.
    fn runs_against(&self, curves: &[EntityId], was: &Run) -> bool {
        let Some(now) = self.one_run(curves) else {
            return false;
        };
        let n = was.points.len();
        now.curves.iter().enumerate().find_map(|(i, c)| {
            let j = was.curves.iter().position(|w| w == c)?;
            let (s, e) = (now.points[i], now.points[i + 1]);
            let (ws, we) = (*was.points.get(j)?, *was.points.get((j + 1) % n)?);
            Some(s == we || e == ws)
        }) == Some(true)
    }

    /// The ends a piece of a run keeps: those of the run (`wall`, as it was: `was`) that its
    /// own start and end still are. A ring's pieces, and a piece's new ends, are free.
    fn ends_still_at(
        &self,
        curves: &[EntityId],
        closed: bool,
        was: &Run,
        wall: &Wall,
    ) -> [WallEnd; 2] {
        let mut out: [WallEnd; 2] = Default::default();
        if closed || was.closed || was.points.is_empty() {
            return out;
        }
        let Some(now) = self.one_run(curves) else {
            return out;
        };
        let then = [was.points[0], was.points[was.points.len() - 1]];
        let here = [now.points[0], now.points[now.points.len() - 1]];
        for (k, p) in here.iter().enumerate() {
            if let Some(w) = then.iter().position(|q| q == p) {
                out[k] = wall.ends[w].clone();
            }
        }
        out
    }

    /// Tee ends whose host run was cut (`cut_runs`: the run, the walls of its pieces): each
    /// tees into the piece holding the segment it is on, or lets go where it is when that
    /// segment is gone.
    fn retarget_tees(&mut self, cut_runs: &[(WallId, Vec<WallId>)]) {
        if cut_runs.is_empty() {
            return;
        }
        let snap = drift_geom::walls::regen::snap(&self.doc);
        let walls: Vec<(WallId, Wall)> = self.doc.walls().map(|(id, w)| (id, w.clone())).collect();
        for (id, wall) in walls {
            let mut changed = wall.clone();
            for which in 0..2 {
                let Some((host, _)) = wall.ends[which].tee else {
                    continue;
                };
                let Some((_, pieces)) = cut_runs.iter().find(|(h, _)| *h == host) else {
                    continue;
                };
                let at = self
                    .run_end_point(&wall, which)
                    .and_then(|p| self.doc.point(p).ok());
                changed.ends[which].tee = at.and_then(|at| {
                    pieces
                        .iter()
                        .filter_map(|pw| {
                            let w = self.doc.wall(*pw)?;
                            let (segs, ..) =
                                drift_geom::walls::regen::centreline(&self.doc, w).ok()?;
                            let reach = w.thickness / 2.0 + snap;
                            segs.iter()
                                .enumerate()
                                .map(|(k, s)| (drift_geom::distance(&s.shape(), at), k))
                                .filter(|(d, _)| *d <= reach)
                                .min_by(|a, b| a.0.total_cmp(&b.0))
                                .map(|(d, k)| (d, *pw, k as u16))
                        })
                        .min_by(|a, b| a.0.total_cmp(&b.0))
                        .map(|(_, pw, k)| (pw, k))
                });
            }
            if changed != wall {
                let _ = self.doc.set_wall(id, changed);
            }
        }
    }

    fn keep_construction(&mut self, curves: &[EntityId]) {
        for c in curves {
            if self
                .doc
                .get(*c)
                .is_some_and(|e| e.style != LineKind::Construction)
            {
                self.doc.set_style(*c, LineKind::Construction);
            }
        }
    }

    /// Tee ends sit on their host's centreline: an end the host moved away from goes back
    /// onto it; one pulled clear of it lets go.
    /// (Only ends of `walls`, and ends on them, when given.) After a join shared a corner
    /// (`after`, what held ends then: see [`share_joined_points`](Self::share_joined_points)),
    /// no solve follows, so an end is held only as the join judged it, not by what the corner
    /// now joins it to.
    fn follow_tees(&mut self, only: Option<&BTreeSet<WallId>>, after: Option<&Holds>) {
        let snap = drift_geom::walls::regen::snap(&self.doc);
        let walls: Vec<(WallId, Wall)> = self
            .doc
            .walls()
            .filter(|(id, w)| {
                only.is_none_or(|o| {
                    o.contains(id)
                        || w.ends
                            .iter()
                            .any(|e| e.tee.is_some_and(|(h, _)| o.contains(&h)))
                })
            })
            .filter(|(_, w)| w.ends.iter().any(|e| e.tee.is_some()))
            .map(|(id, w)| (id, w.clone()))
            .collect();
        let solved = ends_solved(self.lowering().as_deref());
        for (id, wall) in walls {
            let mut changed = wall.clone();
            for which in 0..2 {
                let Some(point) = self.run_end_point(&wall, which) else {
                    continue;
                };
                let Ok(at) = self.doc.point(point) else {
                    continue;
                };
                // A point held by relations goes where they say.
                let held = match after {
                    Some(holds) => self.held_by_relations(point, point, id, holds),
                    None => {
                        self.doc.constraints_on(point).next().is_some() || solved.contains(&point)
                    }
                };
                // An end that wasn't moved itself follows what it meets however far that
                // went; one pulled away lets go beyond its reach.
                let pulled = self.moved_in_edit(point);
                if let Some((host, _)) = wall.ends[which].tee {
                    let target = self.doc.wall(host).and_then(|h| {
                        let (k, on) = self.nearest_on(h, at)?;
                        Some((k, on, h.thickness / 2.0 + snap))
                    });
                    match target {
                        Some((k, on, reach)) if !pulled || on.distance(at) <= reach => {
                            changed.ends[which].tee = Some((host, k as u16));
                            if on != at && !held {
                                let _ = self.doc.set_point(point, on);
                            }
                        }
                        _ => changed.ends[which].tee = None,
                    }
                }
            }
            if changed != wall {
                let _ = self.doc.set_wall(id, changed);
            }
        }
    }

    /// Whether the open transaction moved a point: one put back where it was isn't.
    fn moved_in_edit(&self, point: EntityId) -> bool {
        let was = self.doc.entity_before_transaction(point);
        was.map(|e| e.kind) != self.doc.get(point).map(|e| e.kind)
    }

    /// The place on a wall's centreline nearest to `at`, and the segment it is on. (A wall may
    /// have more or fewer segments than when an end was teed into it.)
    fn nearest_on(&self, host: &Wall, at: DVec2) -> Option<(usize, DVec2)> {
        let (segs, ..) = drift_geom::walls::regen::centreline(&self.doc, host).ok()?;
        let (k, s) = segs.iter().enumerate().min_by(|a, b| {
            let d = |s: &drift_geom::walls::Seg| drift_geom::distance(&s.shape(), at);
            d(a.1).total_cmp(&d(b.1)).then(a.0.cmp(&b.0))
        })?;
        Some((k, s.at(s.param(at).clamp(0.0, s.length()))))
    }

    /// The teed ends a turn of `points` parts from their hosts: each end, which end of which
    /// wall it is, that turns while its host doesn't, or stays while (some of) its host turns.
    pub(crate) fn tees_parted_by(&self, points: &BTreeSet<EntityId>) -> Vec<TeedEnd> {
        // Whether a wall has a centreline point that turns (or one that doesn't).
        let has = |w: &Wall, turns: bool| {
            let curves = self.doc.path(w.centre).map_or(&[][..], |c| &c.curves);
            let mut on = curves.iter().filter_map(|c| self.doc.get(*c));
            on.any(|e| e.kind.points().any(|p| points.contains(&p) == turns))
        };
        let mut out = Vec::new();
        for (wall, w) in self.doc.walls() {
            for (which, end) in w.ends.iter().enumerate() {
                let Some((host, _)) = end.tee.filter(|_| end.join) else {
                    continue;
                };
                // (Most of a plan is far from what turns: asked first, on every frame.)
                if let Some(host) = self.doc.wall(host)
                    && (has(w, true) || has(host, true))
                    && let Some(point) = self.run_end_point(w, which)
                    && has(host, !points.contains(&point))
                {
                    out.push(TeedEnd { wall, which, point });
                }
            }
        }
        out
    }

    /// Settle the teed `ends` a turn of `points` [parts](Self::tees_parted_by) from their hosts,
    /// once the turned points are where the turn puts them and before anything is solved: what
    /// is turned stays there, and the other wall comes to it (#985). An end whose host turned
    /// goes to the nearest place on it, and is given back, for the solve to keep there; one that
    /// turned away from its host lets go of it, or goes onto its line if still in reach. This is
    /// what a commit does with walls no relations hold ([`follow_tees`](Self::follow_tees)). It
    /// can't be left to the commit where they do: its solve comes first, holds the end on its
    /// host's line, and knows nothing of which of the two was turned.
    ///
    /// An end that is `locked`, or that relations hold ([`curves_at`](Self::curves_at)), is left
    /// for the solve to bring. `scope` is what that solves.
    pub(crate) fn follow_turned_hosts(
        &mut self,
        ends: &[TeedEnd],
        points: &BTreeSet<EntityId>,
        locked: impl Fn(EntityId) -> bool,
        scope: &HashSet<EntityId>,
    ) -> Vec<EntityId> {
        let snap = drift_geom::walls::regen::snap(&self.doc);
        let (uses, held) = self.curves_at(ends, scope);
        let mut brought = Vec::new();
        for &TeedEnd { wall, which, point } in ends {
            let Some(mut changed) = self.doc.wall(wall).cloned() else {
                continue;
            };
            let Some((id, host)) = changed.ends[which]
                .tee
                .and_then(|(h, _)| Some((h, self.doc.wall(h)?)))
            else {
                continue;
            };
            let Ok(at) = self.doc.point(point) else {
                continue;
            };
            let Some((seg, mut to)) = self.nearest_on(host, at) else {
                continue;
            };
            let turned = points.contains(&point);
            if turned && to.distance(at) > host.thickness / 2.0 + snap {
                changed.ends[which].tee = None;
                let _ = self.doc.set_wall(wall, changed);
                continue;
            }
            if locked(point) || held.contains(&point) {
                continue;
            }
            // (Near a free end of the run they make a corner, which would take that end back to
            // where this one is: it goes to the run's end instead.)
            if !turned {
                let corner = changed.thickness / 2.0 + host.thickness + snap;
                let free = (0..2)
                    .filter(|&k| host.ends[k].join)
                    .filter_map(|k| self.run_end_point(host, k))
                    .filter(|p| uses.get(p) == Some(&1))
                    .filter_map(|p| self.doc.point(p).ok())
                    .filter(|end| end.distance(to) <= corner)
                    .min_by(|a, b| a.distance(to).total_cmp(&b.distance(to)));
                to = free.unwrap_or(to);
                brought.push(point);
            }
            changed.ends[which].tee = Some((id, seg as u16));
            let _ = self.doc.set_wall(wall, changed);
            let _ = self.doc.set_point(point, to);
        }
        brought
    }

    /// How many curves end at each of the teed `ends` and of their hosts' own, and which of the
    /// teed ends relations hold: a driving one that names the end (a Fix, a dimension from it), or
    /// that holds more of a curve there than its direction, so that the curve can't just stretch
    /// to take the end elsewhere.
    ///
    /// (Asked on every frame of a turn: one look through `scope`, which holds all that ends
    /// there, and one through the relations, however many ends there are.)
    fn curves_at(
        &self,
        ends: &[TeedEnd],
        scope: &HashSet<EntityId>,
    ) -> (HashMap<EntityId, usize>, HashSet<EntityId>) {
        let teed: HashSet<EntityId> = ends.iter().map(|t| t.point).collect();
        let hosts = (ends.iter())
            .filter_map(|t| self.doc.wall(t.wall)?.ends[t.which].tee)
            .filter_map(|(h, _)| self.doc.wall(h));
        let mut uses: HashMap<EntityId, usize> = hosts
            .flat_map(|h| [self.run_end_point(h, 0), self.run_end_point(h, 1)])
            .flatten()
            .chain(teed.iter().copied())
            .map(|p| (p, 0))
            .collect();
        let mut curves: HashMap<EntityId, Vec<EntityId>> = HashMap::new();
        for &id in scope {
            let points = self.doc.get(id).into_iter().flat_map(|e| e.kind.points());
            for p in points {
                if let Some(n) = uses.get_mut(&p) {
                    *n += 1;
                    if teed.contains(&p) {
                        curves.entry(id).or_default().push(p);
                    }
                }
            }
        }
        let mut held = HashSet::new();
        for (id, c) in self.doc.constraints() {
            for e in c.entities() {
                let at = curves.get(&e).filter(|_| !slide_keeps(c, e));
                let at = at.map_or(&[][..], |at| at).iter().copied();
                let named = teed.contains(&e).then_some(e);
                for p in at.chain(named) {
                    if !self.doc.is_driven(id) {
                        held.insert(p);
                    }
                }
            }
        }
        (uses, held)
    }

    /// Whether every wall that ends on another still does where a solve of `scope` put them, but
    /// for the ends `left` to it: no end it moved, or held on what it meets, is out of reach.
    /// (One that it did neither to follows at the commit, see
    /// [`follow_tees`](Self::follow_tees).)
    pub(crate) fn tees_still_meet(
        &self,
        scope: &HashSet<EntityId>,
        lowering: Option<&drift_solver::Lowering>,
        left: &HashSet<EntityId>,
    ) -> bool {
        let snap = drift_geom::walls::regen::snap(&self.doc);
        let solved = ends_solved(lowering);
        self.doc.walls().all(|(_, wall)| {
            let path = self.doc.path(wall.centre);
            if !path.is_some_and(|p| p.curves.iter().any(|c| scope.contains(c))) {
                return true;
            }
            (wall.ends.iter().enumerate()).all(|(which, end)| {
                let host = end.tee.and_then(|(host, _)| self.doc.wall(host));
                let (Some(host), Some(p)) = (host, self.run_end_point(wall, which)) else {
                    return true;
                };
                let off = (self.doc.point(p).ok())
                    .and_then(|at| Some(self.nearest_on(host, at)?.1.distance(at)));
                off.is_none_or(|off| off <= host.thickness / 2.0 + snap)
                    || left.contains(&p)
                    || !(solved.contains(&p) || self.moved_in_edit(p))
            })
        })
    }

    /// The points of the walls the teed `ends` that are among `points` are on.
    pub(crate) fn hosts_of_turned(
        &self,
        ends: &[TeedEnd],
        points: &BTreeSet<EntityId>,
    ) -> Vec<EntityId> {
        (ends.iter())
            .filter(|t| points.contains(&t.point))
            .filter_map(|t| self.doc.wall(t.wall)?.ends[t.which].tee)
            .filter_map(|(host, _)| self.doc.path(self.doc.wall(host)?.centre))
            .flat_map(|path| self.doc.defining_points(path.curves.iter().copied()))
            .collect()
    }

    /// The centreline point at a run's start (0) or end (1); None for a closed run.
    fn run_end_point(&self, wall: &Wall, which: usize) -> Option<EntityId> {
        let (_, points, closed) = drift_geom::walls::regen::centreline(&self.doc, wall).ok()?;
        if closed {
            return None;
        }
        if which == 0 {
            points.first().copied()
        } else {
            points.last().copied()
        }
    }

    // ----- Commands -------------------------------------------------------------------------

    /// Change walls' records in one undo step.
    pub fn edit_walls(
        &mut self,
        walls: &[WallId],
        label: &str,
        mut f: impl FnMut(&mut Wall),
    ) -> bool {
        self.doc.begin();
        let mut any = false;
        for w in walls {
            if let Some(mut wall) = self.doc.wall(*w).cloned() {
                f(&mut wall);
                if self.doc.wall(*w) != Some(&wall) && self.doc.set_wall(*w, wall).is_ok() {
                    any = true;
                }
            }
        }
        if !any {
            self.doc.rollback();
            self.sync();
            return false;
        }
        self.commit(label)
    }

    /// Set walls' thickness from typed text (a length, or an expression of variables, which
    /// is kept and re-evaluated when they change).
    pub fn set_wall_thickness(&mut self, walls: &[WallId], text: &str) -> Result<(), EditError> {
        let e = self.evaluate_text(text, Kind::Length)?;
        if !(e.value > 0.0 && e.value.is_finite()) {
            return Err(EditError::Invalid(
                "A wall's thickness must be more than 0".into(),
            ));
        }
        let expr = (!e.references.is_empty()).then(|| e.text.clone());
        let done = self.edit_walls(walls, "Wall thickness", |w| {
            w.thickness = e.value;
            w.thickness_expr = expr.clone();
        });
        if !done
            && self
                .out
                .notice
                .as_deref()
                .is_some_and(|n| n.contains("undone"))
            && walls.iter().any(|w| self.both_faces_held(*w))
        {
            self.out.notice = Some(
                "Both faces of that wall are dimensioned, so its thickness can't change: make \
                 one of those dimensions a reference (or delete it) first"
                    .into(),
            );
        }
        Ok(())
    }

    /// Whether driving relations hold both faces of a wall (so its thickness is fixed by
    /// them).
    fn both_faces_held(&self, w: WallId) -> bool {
        let Some(wall) = self.doc.wall(w) else {
            return false;
        };
        let held = |part: drift_core::Part| {
            wall.made.curves.iter().any(|(k, id)| {
                k.part == part && self.doc.constraints_on(*id).any(|c| !self.doc.is_driven(c))
            })
        };
        held(drift_core::Part::Left) && held(drift_core::Part::Right)
    }

    pub fn set_wall_justify(&mut self, walls: &[WallId], j: Justify) -> bool {
        self.edit_walls(walls, "Wall justification", |w| w.justify = j)
    }

    pub fn set_wall_poche(&mut self, walls: &[WallId], poche: Option<FillStyle>) -> bool {
        self.edit_walls(walls, "Wall fill", |w| w.poche = poche.clone())
    }

    /// Re-evaluate walls' thickness expressions (inside a transaction, before a solve).
    pub(crate) fn apply_wall_thickness(&mut self) -> Result<(), EditError> {
        let walls: Vec<(WallId, Wall)> = self
            .doc
            .walls()
            .filter(|(_, w)| w.thickness_expr.is_some())
            .map(|(id, w)| (id, w.clone()))
            .collect();
        if walls.is_empty() {
            return Ok(());
        }
        let eval = drift_core::params::evaluate(&self.doc);
        for (id, w) in walls {
            let expr = w.thickness_expr.clone().unwrap_or_default();
            let v = drift_core::params::evaluate_text(&self.doc, &eval, &expr, Kind::Length)
                .map_err(|e| EditError::Invalid(format!("Wall {id}'s thickness: {}", e.0)))?
                .value;
            if v > 0.0 && v.is_finite() && v != w.thickness {
                let _ = self.doc.set_wall(id, Wall { thickness: v, ..w });
            }
        }
        Ok(())
    }

    /// The open ends of a wall: (which, its point, where it is, the way it points out of
    /// the wall if its last segment is straight, that segment's length).
    fn open_ends(&self, w: WallId) -> Vec<(usize, EntityId, DVec2, Option<DVec2>, f64)> {
        let Some(wall) = self.doc.wall(w) else {
            return Vec::new();
        };
        let Ok((segs, points, closed)) = drift_geom::walls::regen::centreline(&self.doc, wall)
        else {
            return Vec::new();
        };
        if closed || segs.is_empty() {
            return Vec::new();
        }
        let mut out = Vec::new();
        for which in 0..2 {
            let (s, pt) = if which == 0 {
                (segs[0], points[0])
            } else {
                (segs[segs.len() - 1], points[points.len() - 1])
            };
            let (at, out_dir) = match s {
                drift_geom::walls::Seg::Line { a, b } => {
                    if which == 0 {
                        (a, (a - b).try_normalize())
                    } else {
                        (b, (b - a).try_normalize())
                    }
                }
                drift_geom::walls::Seg::Arc { .. } => {
                    (if which == 0 { s.start() } else { s.end() }, None)
                }
            };
            out.push((which, pt, at, out_dir, s.length()));
        }
        out
    }

    /// Join two picked walls where they come nearest: their nearest ends meet where their
    /// centrelines cross (an L, or straight on where they run in line), or one end runs on to
    /// (or back to) the other wall's centreline (a T), whichever moves the ends least. Ends
    /// set not to join join again. One undo step; false, with a notice, when they can't.
    pub fn join_walls(&mut self, walls: &[WallId]) -> bool {
        let &[a, b] = walls else {
            self.out.notice = Some("Pick two walls to join".into());
            return false;
        };
        enum Plan {
            /// Both ends to this point, made one.
            L(WallId, usize, EntityId, WallId, usize, EntityId, DVec2),
            /// This end onto that wall's segment, at this point.
            T(WallId, usize, EntityId, WallId, u16, DVec2),
        }
        let snap = drift_geom::walls::regen::snap(&self.doc);
        let mut best: Option<(f64, Plan)> = None;
        let mut offer = |cost: f64, plan: Plan| {
            if best.as_ref().is_none_or(|(c, _)| cost < *c) {
                best = Some((cost, plan));
            }
        };
        let (ea, eb) = (self.open_ends(a), self.open_ends(b));
        // L: two straight ends to where their lines cross.
        for &(wa, pa, at_a, da, la) in &ea {
            for &(wb, pb, at_b, db, lb) in &eb {
                let (Some(da), Some(db)) = (da, db) else {
                    continue;
                };
                let x = if let Some(x) = drift_geom::intersect::line_line(at_a, da, at_b, db) {
                    x.at
                } else {
                    // In line and facing each other: meet half way.
                    let off = (at_b - at_a).perp_dot(da).abs();
                    if off > snap.max(1e-6) || da.dot(db) >= 0.0 || (at_b - at_a).dot(da) < 0.0 {
                        continue;
                    }
                    (at_a + at_b) / 2.0
                };
                // How far each end moves out (negative: back), never past its segment.
                let (ta, tb) = ((x - at_a).dot(da), (x - at_b).dot(db));
                if ta <= -la + snap || tb <= -lb + snap {
                    continue;
                }
                offer(ta.abs() + tb.abs(), Plan::L(a, wa, pa, b, wb, pb, x));
            }
        }
        // T: one wall's straight end on to the other's centreline.
        for (me, ends, other) in [(a, &ea, b), (b, &eb, a)] {
            let Some(host) = self.doc.wall(other).cloned() else {
                continue;
            };
            let Ok((segs, points, closed)) = drift_geom::walls::regen::centreline(&self.doc, &host)
            else {
                continue;
            };
            let me_thick = self.doc.wall(me).map_or(0.0, |w| w.thickness);
            for &(which, pt, at, d, len) in ends {
                let Some(d) = d else {
                    continue;
                };
                let reach = 1e3 * (1.0 + len + at.abs().max_element());
                let ray = Shape::Line {
                    a: at - d * len,
                    b: at + d * reach,
                };
                for (k, s) in segs.iter().enumerate() {
                    for hit in drift_geom::intersect::intersect(&ray, &s.shape()) {
                        let u = s.param(hit.at);
                        // Near one of its free ends that is an L, not a T.
                        let free = |i: usize| !closed && (i == 0 || i + 1 == points.len());
                        let corner = me_thick / 2.0 + host.thickness + snap;
                        if u <= snap
                            || u >= s.length() - snap
                            || (free(k) && u <= corner)
                            || (free(k + 1) && s.length() - u <= corner)
                        {
                            continue;
                        }
                        let t = (hit.at - at).dot(d);
                        if t <= -len + snap {
                            continue;
                        }
                        offer(t.abs(), Plan::T(me, which, pt, other, k as u16, hit.at));
                    }
                }
            }
        }
        let Some((_, plan)) = best else {
            self.out.notice = Some(
                "Those walls' straight ends don't point at each other: drag an end onto the \
                 other wall instead"
                    .into(),
            );
            return false;
        };
        self.doc.begin();
        let join_end = |doc: &mut Document, w: WallId, which: usize, tee| {
            if let Some(mut wall) = doc.wall(w).cloned() {
                wall.ends[which].join = true;
                wall.ends[which].tee = tee;
                let _ = doc.set_wall(w, wall);
            }
        };
        match plan {
            Plan::L(wa, ia, pa, wb, ib, pb, x) => {
                let _ = self.doc.set_point(pa, x);
                let _ = self.doc.set_point(pb, x);
                if pa != pb && self.doc.merge_points(pb, pa).is_err() {
                    self.doc.rollback();
                    self.out.notice = Some("Those walls can't be joined there".into());
                    self.sync();
                    return false;
                }
                join_end(&mut self.doc, wa, ia, None);
                join_end(&mut self.doc, wb, ib, None);
            }
            Plan::T(w, which, pt, host, seg, x) => {
                let _ = self.doc.set_point(pt, x);
                join_end(&mut self.doc, w, which, Some((host, seg)));
            }
        }
        self.commit("Join walls")
    }

    /// Stop walls joining: each end of a picked wall that joins another wall (one of the
    /// picked, when more than one is picked) is set not to join, and is capped. One undo
    /// step; false, with a notice, when no end of theirs joins one.
    pub fn unjoin_walls(&mut self, walls: &[WallId]) -> bool {
        if walls.is_empty() {
            return false;
        }
        let (inputs, _) = drift_geom::walls::regen::wall_inputs(&self.doc);
        let g = drift_geom::walls::generate(&inputs, drift_geom::walls::regen::snap(&self.doc));
        let picked: BTreeSet<WallId> = walls.iter().copied().collect();
        let ends: Vec<(WallId, usize)> = g
            .joined
            .iter()
            .filter(|((w, _), met)| {
                picked.contains(w)
                    && (picked.len() == 1 || met.iter().any(|m| picked.contains(m) && m != w))
            })
            .map(|((w, e), _)| (*w, usize::from(*e)))
            .collect();
        if ends.is_empty() {
            self.out.notice = Some(if picked.len() == 1 {
                "That wall's ends don't join anything".into()
            } else {
                "Those walls' ends don't join each other".into()
            });
            return false;
        }
        self.doc.begin();
        for (w, which) in ends {
            if let Some(mut wall) = self.doc.wall(w).cloned() {
                wall.ends[which].join = false;
                wall.ends[which].tee = None;
                let _ = self.doc.set_wall(w, wall);
            }
        }
        self.commit("Unjoin walls")
    }

    /// Explode walls into plain lines, arcs and shape fills: the records go, what they made
    /// stays as unowned geometry, and their centrelines go.
    pub fn explode_walls(&mut self, walls: &[WallId]) -> bool {
        if walls.is_empty() {
            return false;
        }
        self.doc.begin();
        // Their fills, plain ones from now on, are in each view as they were drawn there: gone
        // where all of their walls are hidden, and with the look those give them. (One led by a
        // wall that stays is that wall's.)
        let led = self.wall_owners();
        let led = led.fills.iter().filter(|(_, lead)| walls.contains(lead));
        let fills: Vec<_> = led.map(|(f, _)| *f).collect();
        let views = self
            .doc
            .views()
            .filter(|(_, v)| !v.hidden_things.is_empty() || !v.thing_looks.is_empty());
        for id in views.map(|(id, _)| id).collect::<Vec<_>>() {
            let Some(mut v) = self.doc.view(id).cloned() else {
                continue;
            };
            let out = self.doc.left_out(&v);
            let looks = self.doc.thing_looks_of(&v.thing_looks, &out).fills;
            for f in &fills {
                let thing = drift_core::ViewThing::Fill(*f);
                if out.fill(*f) {
                    v.hidden_things.insert(thing);
                }
                v.thing_looks.extend(looks.get(f).map(|l| (thing, *l)));
            }
            self.doc.set_view(id, v);
        }
        // Their openings' symbols stay as plain lines and arcs too.
        self.explode_openings(walls);
        let mut centrelines = Vec::new();
        for w in walls {
            centrelines.extend(self.wall_curves(*w));
            if let Some(wall) = self.doc.wall(*w).cloned() {
                // (What a view hides of it, it hides of what is left.)
                let curves = wall.made.curves.values();
                let pieces: Vec<_> = curves.map(|e| drift_core::ViewThing::Curve(*e)).collect();
                self.doc
                    .carry_thing(drift_core::ViewThing::Wall(*w), &pieces);
                // (Its centreline path goes with its curves; its outlines and fills stay.)
                self.doc.remove_wall(*w);
            }
        }
        self.doc.delete(centrelines);
        let ok = self.commit("Explode walls");
        self.selection.clear();
        ok
    }

    /// Walls along existing curves (a chain of lines and arcs, a rectangle, a pen path's
    /// lines): they become construction and get walls at the tool bar's settings, one per
    /// chain.
    pub fn walls_from_curves(&mut self, curves: &[EntityId]) -> Result<Vec<WallId>, String> {
        let curves: Vec<EntityId> = curves
            .iter()
            .copied()
            .filter(|c| {
                matches!(
                    self.doc.get(*c).map(|e| e.kind),
                    Some(EntityKind::Line { .. } | EntityKind::Arc { .. })
                )
            })
            .collect();
        if curves.is_empty() {
            return Err("Pick lines or arcs to make walls along".into());
        }
        if !self.guard_owned(&curves, Op::MakeWalls) {
            return Err(self.out.notice.clone().unwrap_or_default());
        }
        let chains = chains(&self.doc, &curves);
        self.doc.begin();
        let mut made = Vec::new();
        for (cs, closed) in chains {
            let Ok(p) = self.doc.add_path(Path {
                curves: cs.clone(),
                closed,
            }) else {
                continue;
            };
            self.keep_construction(&cs);
            let layer = self.doc.get(cs[0]).map(|e| e.layer).unwrap_or_default();
            let mut w = Wall::new(p, self.wall_thickness_now(), layer);
            w.thickness_expr = self.prefs.wall_thickness_expr.clone();
            w.justify = self.prefs.wall_justify;
            w.poche = self.wall_poche_now();
            if let Ok(id) = self.doc.add_wall(w) {
                made.push(id);
            }
        }
        if made.is_empty() {
            self.doc.rollback();
            self.sync();
            return Err("No walls could be made along those curves".into());
        }
        self.commit("Walls from curves");
        self.selection = made.iter().flat_map(|w| self.wall_curves(*w)).collect();
        Ok(made)
    }

    /// Split a run into two walls at the node after segment `seg`.
    pub fn split_wall(&mut self, w: WallId, seg: usize) -> bool {
        let Some(wall) = self.doc.wall(w).cloned() else {
            return false;
        };
        let curves = self.wall_curves(w);
        let closed = self.doc.path(wall.centre).is_some_and(|p| p.closed);
        if seg + 1 >= curves.len() && !closed {
            return false;
        }
        self.doc.begin();
        let (a, b): (Vec<EntityId>, Vec<EntityId>) = if closed {
            // A ring opens there.
            let mut c = curves[seg + 1..].to_vec();
            c.extend_from_slice(&curves[..=seg]);
            (c, Vec::new())
        } else {
            (curves[..=seg].to_vec(), curves[seg + 1..].to_vec())
        };
        let _ = self.doc.set_path(
            wall.centre,
            Path {
                curves: a,
                closed: false,
            },
        );
        let mut first = wall.clone();
        if !closed {
            first.ends[1] = Default::default();
        }
        let _ = self.doc.set_wall(w, first);
        if !b.is_empty()
            && let Ok(p) = self.doc.add_path(Path {
                curves: b,
                closed: false,
            })
        {
            let mut second = wall.clone();
            second.centre = p;
            second.made = Default::default();
            second.ends[0] = Default::default();
            if let Ok(new) = self.doc.add_wall(second) {
                let of = drift_core::ViewThing::Wall;
                self.doc.carry_thing(of(w), &[of(new)]);
            }
        }
        self.commit("Split wall")
    }

    /// A dimension between the two faces of one straight wall segment is the wall's
    /// thickness: it is placed as the wall's thickness dimension there, with its label at
    /// `at` (one undo step; moving the one it has, if it has one), instead of a dimension.
    /// Whether it was.
    pub fn thickness_dimension_across(&mut self, c: &drift_core::Constraint, at: DVec2) -> bool {
        let drift_core::Constraint::PointLineDistance { point, line, .. } = *c else {
            return false;
        };
        if !self.doc.has_walls() {
            return false;
        }
        let face = |id| drift_geom::walls::lower::face_of(&self.doc, id);
        let (Some((w, seg, _)), Some((w2, seg2, _))) = (face(point), face(line)) else {
            return false;
        };
        w == w2 && seg == seg2 && self.place_thickness_dimension(w, seg, at)
    }

    /// Put a wall's thickness dimension across its straight segment `seg`, its label at `at`
    /// (one undo step; moving the one it has, if it has one). Whether it was.
    pub(crate) fn place_thickness_dimension(&mut self, w: WallId, seg: u16, at: DVec2) -> bool {
        let Some(wall) = self.doc.wall(w) else {
            return false;
        };
        let Ok((segs, ..)) = drift_geom::walls::regen::centreline(&self.doc, wall) else {
            return false;
        };
        let Some(s @ drift_geom::walls::Seg::Line { .. }) = segs.get(usize::from(seg)).copied()
        else {
            return false;
        };
        let u = s.param(at).clamp(0.0, s.length());
        let dim = PropertyDim {
            target: PropertyRef::WallThickness(w),
            seg,
            along: if s.length() > 0.0 {
                u / s.length()
            } else {
                0.5
            },
            out: s.tangent(u).perp().dot(at - s.at(u)),
        };
        let had = self
            .doc
            .property_dims()
            .find(|(_, d)| d.target == PropertyRef::WallThickness(w))
            .map(|(q, _)| q);
        self.doc.begin();
        match had {
            Some(q) => self.doc.set_property_dim(q, dim),
            None => {
                let _ = self.doc.add_property_dim(dim);
            }
        }
        self.commit("Thickness dimension")
    }

    /// Show a wall's thickness as a dimension across its first segment (one undo step).
    pub fn show_wall_thickness(&mut self, w: WallId) -> bool {
        let Some(wall) = self.doc.wall(w) else {
            return false;
        };
        if self
            .doc
            .property_dims()
            .any(|(_, d)| d.target == PropertyRef::WallThickness(w))
        {
            return false;
        }
        let out = wall.offsets().0 + wall.thickness;
        self.doc.begin();
        let _ = self.doc.add_property_dim(PropertyDim {
            target: PropertyRef::WallThickness(w),
            seg: 0,
            along: 0.5,
            out,
        });
        self.commit("Show wall thickness")
    }

    /// Copies of walls for copied curves, inside the open transaction: a wall all of whose
    /// centreline curves were copied (`curves` gives each one's copy) gets a copy along them,
    /// and one some of whose segments were, walls of those ([`wall_parts`]).
    /// Tees on walls that were copied too point at the copies; others let go. Fills bounded
    /// by the walls' faces (a room's floor) are copied onto the copies' faces, placed by
    /// `place`. A `mirrored` copy is justified to its other face (a reflection swaps left
    /// and right), so its faces are the mirror images of the original's.
    pub(crate) fn copy_walls_onto(
        &mut self,
        curves: &dyn Fn(EntityId) -> Option<EntityId>,
        place: &dyn Fn(DVec2) -> DVec2,
        mirrored: bool,
    ) {
        let walls: Vec<(WallId, Wall)> = self.doc.walls().map(|(id, w)| (id, w.clone())).collect();
        let mut parts = wall_parts(&self.doc, curves);
        for part in &mut parts {
            if mirrored {
                part.wall.justify = mirrored_justify(part.wall.justify);
            }
        }
        let marks = self.doc.opening_marks();
        let added = add_wall_parts(&mut self.doc, parts);
        self.doc.settle_marks(&added, &marks);
        let mut copies: BTreeMap<WallId, WallId> = BTreeMap::new();
        let mut made: Vec<WallId> = Vec::new();
        for (id, w) in &walls {
            let Some(path) = self.doc.path(w.centre).cloned() else {
                continue;
            };
            let Some(cs) = path
                .curves
                .iter()
                .map(|c| curves(*c))
                .collect::<Option<Vec<_>>>()
            else {
                continue;
            };
            // (Copying shapes' paths may have made its path already.)
            let existing = self
                .doc
                .path_of(cs[0])
                .filter(|p| self.doc.path(*p).is_some_and(|x| x.curves == cs));
            let p = match existing {
                Some(p) => p,
                None => match self.doc.add_path(Path {
                    curves: cs,
                    closed: path.closed,
                }) {
                    Ok(p) => p,
                    Err(_) => continue,
                },
            };
            let mut copy = w.clone();
            copy.centre = p;
            copy.made = Default::default();
            if mirrored {
                copy.justify = mirrored_justify(copy.justify);
            }
            if let Ok(new) = self.doc.add_wall(copy) {
                copies.insert(*id, new);
                made.push(new);
            }
        }
        for new in made {
            let Some(mut w) = self.doc.wall(new).cloned() else {
                continue;
            };
            for e in &mut w.ends {
                e.tee = e.tee.and_then(|(h, s)| Some((*copies.get(&h)?, s)));
            }
            let _ = self.doc.set_wall(new, w);
        }
        self.copy_openings_onto(&copies);
        // (The copies' faces are made now, for the floors to be copied onto.)
        let floors = face_fills(&self.doc, &copies, curves, place);
        if !floors.is_empty() {
            self.follow_walls_within();
            add_face_fills(&mut self.doc, floors);
        }
    }

    /// The poché of the cluster a wall is in.
    pub fn wall_fill(&self, w: WallId) -> Option<drift_core::FillId> {
        let mine: HashSet<EntityId> = self.doc.wall(w)?.made.curves.values().copied().collect();
        let owners = self.wall_owners();
        let mut fills: Vec<drift_core::FillId> = owners.fills.keys().copied().collect();
        fills.sort_unstable();
        fills.into_iter().find(|f| {
            self.doc
                .fill(*f)
                .is_some_and(|fill| fill.boundary.iter().any(|c| mine.contains(c)))
        })
    }

    /// The region of a wall cluster's poché (its outline and holes, known exactly), as last
    /// found while none of their curves has changed (see [`WallFillFound`]).
    pub(crate) fn wall_fill_region(
        &self,
        fill: drift_core::FillId,
    ) -> Option<drift_geom::regions::Region> {
        let owners = self.wall_owners();
        let lead = *owners.fills.get(&fill)?;
        let wall = self.doc.wall(lead)?;
        let key = wall
            .made
            .fills
            .iter()
            .find(|(_, f)| **f == fill)
            .map(|(k, _)| *k)?;
        let outer = *wall.made.outlines.get(&key)?;
        let holes: Vec<drift_core::PathId> = wall
            .made
            .outlines
            .iter()
            .filter(|(k, _)| k.outer == key.outer && k.hole != 0)
            .map(|(_, p)| *p)
            .collect();
        let (lineage, revision, structure) = (
            self.doc.lineage(),
            self.doc.revision(),
            self.doc.structure(),
        );
        let mut memo = self.wall_fill_memo.borrow_mut();
        if let Some(found) = memo.get_mut(&fill)
            && found.lineage == lineage
            && found.structure == structure
            && found.outer == outer
            && found.holes == holes
            && self
                .doc
                .changes_since(lineage, found.revision)
                .is_some_and(|c| c.entities.iter().all(|e| !found.uses.contains(e)))
        {
            found.revision = revision;
            return found.region.clone();
        }
        self.wall_fills_found.set(self.wall_fills_found.get() + 1);
        let region = drift_geom::walls::regen::outline_region(&self.doc, outer, &holes);
        // The paths' curves and their points: what moving changes the outline. Unchanged
        // while the structure is (a drag moving the walls finds the region every frame, but
        // not this).
        let uses = match memo.remove(&fill) {
            Some(was)
                if was.lineage == lineage
                    && was.structure == structure
                    && was.outer == outer
                    && was.holes == holes =>
            {
                was.uses
            }
            _ => std::iter::once(outer)
                .chain(holes.iter().copied())
                .filter_map(|p| self.doc.path(p))
                .flat_map(|p| p.curves.iter().copied())
                .flat_map(|c| {
                    std::iter::once(c)
                        .chain(self.doc.get(c).into_iter().flat_map(|e| e.kind.points()))
                })
                .collect(),
        };
        memo.insert(
            fill,
            WallFillFound {
                lineage,
                revision,
                structure,
                outer,
                holes,
                uses,
                region: region.clone(),
            },
        );
        region
    }

    /// The wall under `p` and where on its centreline the point nearest `p` is: (wall,
    /// segment, that point). Anywhere inside a wall is on it, poché or not (and up to half
    /// its thickness past a segment's end: a corner's outside, beyond a cap). Not segment
    /// `but.1` of wall `but.0` (the Wall tool's run, along the segment it is drawing from).
    pub fn wall_under(
        &mut self,
        p: DVec2,
        tol: f64,
        but: Option<(WallId, usize)>,
    ) -> Option<(WallId, u16, DVec2)> {
        if !self.doc.has_walls() {
            return None;
        }
        // The nearest segment of each wall `p` is inside of (within tolerance).
        let mut best: Option<(f64, WallId, u16, DVec2)> = None;
        for (id, wall) in self.doc.walls() {
            let Ok((segs, ..)) = drift_geom::walls::regen::centreline(&self.doc, wall) else {
                continue;
            };
            let (left, right) = wall.justify.offsets(wall.thickness);
            for (k, s) in segs.iter().enumerate() {
                if but == Some((id, k)) {
                    continue;
                }
                let u = s.param(p).clamp(0.0, s.length());
                let on = s.at(u);
                // How far to the left of the centreline `p` is, and whether that is in the wall.
                let side = s.tangent(u).perp().dot(p - on);
                let off = p.distance(on);
                let inside = side <= left + tol && side >= right - tol;
                // (Past a segment's end by up to half the wall: a corner's outside, a cap.)
                let reach = left.abs().max(right.abs()) + tol;
                let along = (p - on).dot(s.tangent(u)).abs() <= reach;
                if !(inside && along) {
                    continue;
                }
                if best.is_none_or(|b| (off, id, k as u16) < (b.0, b.1, b.2)) {
                    best = Some((off, id, k as u16, on));
                }
            }
        }
        best.map(|(_, w, k, on)| (w, k, on))
    }

    /// The faces of the Wall tool's next segment as they would be made: joined to the run it
    /// continues (`from`, its last corner, if placed), to `to` (a point it ends on), and to
    /// the walls it starts or ends in, by where it is. With them, the pieces of the walls it
    /// joins that it would change (a cap opening, a face split by a T), as they would be,
    /// and those pieces' entities as they are (which the preview stands in for).
    pub fn wall_preview(
        &self,
        seg: drift_geom::walls::Seg,
        offsets: (f64, f64),
        from: Option<EntityId>,
        to: Option<EntityId>,
    ) -> (Vec<Shape>, BTreeSet<EntityId>) {
        let me = WallId(u32::MAX);
        let snap = drift_geom::walls::regen::snap(&self.doc);
        let (mut inputs, _) = drift_geom::walls::regen::wall_inputs(&self.doc);
        // Its cluster: a wall's of the same poché and layer, if there is one.
        let layer = self.doc.current_layer();
        let poche = self.wall_poche_now();
        let cluster = self
            .doc
            .walls()
            .find(|(_, w)| w.layer == layer && w.poche == poche)
            .and_then(|(id, _)| inputs.iter().find(|i| i.id == id))
            .map_or(u32::MAX, |i| i.cluster);
        // Only the walls near it matter.
        let thick = (offsets.0 - offsets.1).abs();
        let reach = inputs
            .iter()
            .map(|w| (w.offsets.0 - w.offsets.1).abs())
            .fold(thick, f64::max)
            + snap;
        let b = seg.bounds();
        inputs.retain(|w| {
            w.segs.iter().any(|s| {
                let c = s.bounds();
                c.min.x <= b.max.x + reach
                    && c.max.x >= b.min.x - reach
                    && c.min.y <= b.max.y + reach
                    && c.max.y >= b.min.y - reach
            })
        });
        inputs.push(drift_geom::walls::WallIn {
            id: me,
            segs: vec![seg],
            points: vec![
                from.unwrap_or(EntityId(u32::MAX)),
                to.filter(|t| Some(*t) != from)
                    .unwrap_or(EntityId(u32::MAX - 1)),
            ],
            closed: false,
            offsets,
            cluster,
            cross: true,
            ends: Default::default(),
        });
        // (With the openings in them, so a host's cut stays cut in the preview.)
        let openings = drift_geom::walls::opening_inputs(&self.doc, &inputs);
        let g = drift_geom::walls::generate_cut(&inputs, &openings, snap);
        let mut shapes: Vec<Shape> = g
            .curves
            .iter()
            .filter(|((w, _), p)| *w == me && p.stroke)
            .filter_map(|(_, p)| g.shape(p))
            .collect();
        // The walls it joins: their pieces near it that come out otherwise than they are.
        let joined: BTreeSet<WallId> = g
            .joined
            .iter()
            .filter(|((w, _), _)| *w == me)
            .flat_map(|(_, met)| met.iter().copied())
            .chain(
                g.tees
                    .iter()
                    .filter(|((w, _), _)| *w == me)
                    .filter_map(|(_, t)| t.map(|t| t.0)),
            )
            .filter(|w| *w != me)
            .collect();
        let mut hidden = BTreeSet::new();
        let near = |s: &Shape| {
            let c = s.bounds();
            c.min.x <= b.max.x + reach
                && c.max.x >= b.min.x - reach
                && c.min.y <= b.max.y + reach
                && c.max.y >= b.min.y - reach
        };
        for w in joined {
            let Some(wall) = self.doc.wall(w) else {
                continue;
            };
            let made: BTreeMap<drift_core::FaceKey, EntityId> = wall.made.curves.clone();
            let new: BTreeMap<drift_core::FaceKey, (Shape, bool)> = g
                .curves
                .iter()
                .filter(|((x, _), _)| *x == w)
                .filter_map(|((_, k), p)| Some((*k, (g.shape(p)?, p.stroke))))
                .collect();
            for (k, id) in &made {
                let now = self.doc.shape(*id);
                let stays = now.is_some() && new.get(k).map(|(s, _)| Some(*s)) == Some(now);
                if !stays && now.as_ref().is_some_and(near) {
                    hidden.insert(*id);
                }
            }
            for (k, (s, stroke)) in &new {
                let same = made.get(k).and_then(|id| self.doc.shape(*id)) == Some(*s);
                if *stroke && !same && near(s) {
                    shapes.push(*s);
                }
            }
        }
        (shapes, hidden)
    }
}

/// A wall's thickness dimension as the dimension renderer draws it: from a corner of its
/// left face to its right face, on segment `seg`, with the label offset from its anchor;
/// None for a curved segment or a wall not made.
pub fn thickness_dimension(
    doc: &drift_core::Document,
    d: &PropertyDim,
) -> Option<(drift_core::Constraint, DVec2)> {
    let PropertyRef::WallThickness(w) = d.target else {
        return None;
    };
    let wall = doc.wall(w)?;
    let (segs, ..) = drift_geom::walls::regen::centreline(doc, wall).ok()?;
    let seg = segs.get(usize::from(d.seg))?;
    if !matches!(seg, drift_geom::walls::Seg::Line { .. }) {
        return None;
    }
    let piece = |part: drift_core::Part| {
        wall.made
            .curves
            .iter()
            .filter(|(k, _)| k.seg == d.seg && k.part == part)
            .map(|(_, id)| *id)
            .next()
    };
    let (left, right) = (
        piece(drift_core::Part::Left)?,
        piece(drift_core::Part::Right)?,
    );
    let at = seg.at(seg.length() * d.along.clamp(0.0, 1.0));
    // The left face's end nearest the place along the wall.
    let point = match doc.get(left)?.kind {
        EntityKind::Line { a, b } => {
            let (pa, pb) = (doc.point(a).ok()?, doc.point(b).ok()?);
            if pa.distance(at) <= pb.distance(at) {
                a
            } else {
                b
            }
        }
        _ => return None,
    };
    let c = drift_core::Constraint::PointLineDistance {
        point,
        line: right,
        value: wall.thickness,
    };
    let label = at + seg.tangent(0.0).perp() * d.out;
    let anchor = crate::labels::dimension_anchor(doc, &c)?;
    Some((c, label - anchor))
}

/// A run of centreline curves as regeneration walks it: its curves in order, its points
/// (start, each joint, end; a ring's start once), and whether it closes.
#[derive(Clone, Debug, Default, PartialEq)]
struct Run {
    curves: Vec<EntityId>,
    points: Vec<EntityId>,
    closed: bool,
}

/// `curves` cut into runs in their order, where one doesn't go on from the one before (as
/// `drift_geom::walls::regen::centreline` walks a path: a run's first curve goes whichever
/// way meets the next). With `wrap` (a ring's curves), the last run going on into the first
/// is one with it, or the ring when it is the only one. `ends` gives each curve's ends.
fn runs_in_order(
    curves: &[EntityId],
    wrap: bool,
    ends: impl Fn(EntityId) -> Option<[EntityId; 2]>,
) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();
    for &c in curves {
        let Some([s, e]) = ends(c) else {
            runs.push(Run {
                curves: vec![c],
                ..Default::default()
            });
            continue;
        };
        if let Some(r) = runs.last_mut()
            && r.points.len() >= 2
        {
            let meets = |p: EntityId| p == s || p == e;
            // A run of one curve turns round to meet this one if it must.
            if r.curves.len() == 1 && !meets(r.points[1]) && meets(r.points[0]) {
                r.points.reverse();
            }
            let at = r.points[r.points.len() - 1];
            if meets(at) {
                r.curves.push(c);
                r.points.push(if at == s { e } else { s });
                continue;
            }
        }
        runs.push(Run {
            curves: vec![c],
            points: vec![s, e],
            closed: false,
        });
    }
    if wrap && !runs.is_empty() {
        let joins = {
            let (first, last) = (&runs[0], &runs[runs.len() - 1]);
            !first.points.is_empty() && first.points.first() == last.points.last()
        };
        if runs.len() == 1 {
            if joins && runs[0].curves.len() > 1 {
                runs[0].closed = true;
                runs[0].points.pop();
            }
        } else if joins && let Some(mut last) = runs.pop() {
            let first = runs.remove(0);
            last.curves.extend(first.curves);
            last.points.extend(first.points.into_iter().skip(1));
            runs.insert(0, last);
        }
    }
    runs
}

/// `curves` (lines and arcs) chained end to end through the points they share: each chain
/// in order, and whether it closes. The first chain holds the first curve.
pub(crate) fn chains(
    doc: &drift_core::Document,
    curves: &[EntityId],
) -> Vec<(Vec<EntityId>, bool)> {
    let ends = |c: EntityId| doc.get(c).and_then(|e| e.kind.ends());
    let mut left: Vec<EntityId> = curves.to_vec();
    let mut out = Vec::new();
    while let Some(first) = left.first().copied() {
        left.remove(0);
        let Some([start, mut at]) = ends(first) else {
            continue;
        };
        let mut chain = vec![first];
        let mut closed = false;
        // Forward from its end, then back from its start.
        for forward in [true, false] {
            if !forward {
                if closed {
                    break;
                }
                at = start;
            }
            loop {
                if forward && at == start && chain.len() > 1 {
                    closed = true;
                    break;
                }
                let next = left.iter().enumerate().find_map(|(i, c)| {
                    ends(*c).filter(|e| e.contains(&at)).map(|found| (i, found))
                });
                let Some((i, [s, e])) = next else {
                    break;
                };
                let c = left.remove(i);
                if forward {
                    chain.push(c);
                } else {
                    chain.insert(0, c);
                }
                at = if s == at { e } else { s };
            }
        }
        out.push((chain, closed));
    }
    out
}

/// What an edit did to what walls are made from (see `Editor::wall_edit`).
enum WallEdit {
    None,
    /// Only these segments moved (or were cut again by an opening); the walls whose
    /// centrelines moved.
    Moved(BTreeSet<(WallId, u16)>, BTreeSet<WallId>),
    Full,
}

/// Whether new walls get a poché, and its style (solid in the layer's colour by default).
#[derive(Clone, Debug, PartialEq)]
pub struct PocheSetting {
    pub on: bool,
    pub style: FillStyle,
}

impl Default for PocheSetting {
    fn default() -> Self {
        Self {
            on: true,
            style: FillStyle::solid(),
        }
    }
}

/// A fill bounded by walls' faces (a room's floor), to copy with its walls once their copies
/// have made their faces (see [`face_fills`]).
pub(crate) struct FaceFill {
    /// The fill copied.
    pub source: drift_core::FillId,
    /// Its copy, placed (its boundary is made by [`add_face_fills`]).
    pub fill: drift_core::Fill,
    boundary: Vec<Edge>,
}

/// One curve of a [`FaceFill`]'s boundary.
enum Edge {
    /// Copied: its copy.
    Curve(EntityId),
    /// A face of a wall copied: the copy wall, and where its face is to be (start, middle
    /// and end).
    Face(WallId, [DVec2; 3]),
}

/// The same face of a wall, in its mirror image.
fn mirrored_justify(j: Justify) -> Justify {
    match j {
        Justify::Left => Justify::Right,
        Justify::Right => Justify::Left,
        Justify::Centre => Justify::Centre,
    }
}

/// A copy to make of some of a wall's segments: the wall (its centreline still to add), the
/// copied curves it runs along, and the openings on them.
pub(crate) struct WallPart {
    pub wall: Wall,
    curves: Vec<EntityId>,
    pub openings: Vec<drift_core::Opening>,
}

/// The walls to make of copied segments of walls not copied whole (`curves` gives each
/// centreline curve's copy): one for each run of segments next to each other, capped where
/// it was cut out, with the openings on them.
pub(crate) fn wall_parts(
    src: &Document,
    curves: &dyn Fn(EntityId) -> Option<EntityId>,
) -> Vec<WallPart> {
    let mut out = Vec::new();
    for (id, w) in src.walls() {
        let Some(path) = src.path(w.centre) else {
            continue;
        };
        let copied: Vec<Option<EntityId>> = path.curves.iter().map(|c| curves(*c)).collect();
        let n = copied.len();
        if copied.iter().all(Option::is_some) || copied.iter().all(Option::is_none) {
            continue;
        }
        // (A closed run is walked from a segment left out, so none is cut at its seam.)
        let from = if path.closed {
            copied.iter().position(Option::is_none).unwrap_or(0)
        } else {
            0
        };
        let mut runs: Vec<Vec<(usize, EntityId)>> = Vec::new();
        let mut run: Vec<(usize, EntityId)> = Vec::new();
        for k in (0..n).map(|i| (from + i) % n) {
            match copied[k] {
                Some(c) => run.push((k, c)),
                None => runs.push(std::mem::take(&mut run)),
            }
        }
        runs.push(run);
        for run in runs {
            let (Some(first), Some(last)) = (run.first(), run.last()) else {
                continue;
            };
            let mut wall = w.clone();
            wall.made = Default::default();
            let own = [
                !path.closed && first.0 == 0,
                !path.closed && last.0 + 1 == n,
            ];
            for (end, own) in wall.ends.iter_mut().zip(own) {
                end.tee = None;
                if !own {
                    *end = Default::default();
                }
            }
            let openings = src
                .openings()
                .filter(|(_, o)| o.wall == id)
                .filter_map(|(_, o)| {
                    let seg = run.iter().position(|(k, _)| *k == usize::from(o.seg))?;
                    let mut o = o.clone();
                    o.seg = u16::try_from(seg).ok()?;
                    o.made = Default::default();
                    Some(o)
                })
                .collect();
            out.push(WallPart {
                wall,
                curves: run.into_iter().map(|(_, c)| c).collect(),
                openings,
            });
        }
    }
    out
}

/// Add those walls and their openings, inside the open transaction. Returns the openings,
/// marked as they were (see [`Document::settle_marks`]).
pub(crate) fn add_wall_parts(
    dst: &mut Document,
    parts: Vec<WallPart>,
) -> Vec<drift_core::OpeningId> {
    let mut added = Vec::new();
    for part in parts {
        let path = Path {
            curves: part.curves,
            closed: false,
        };
        let Ok(centre) = dst.add_path(path) else {
            continue;
        };
        let wall = Wall {
            centre,
            ..part.wall
        };
        let Ok(id) = dst.add_wall(wall) else {
            continue;
        };
        for mut o in part.openings {
            o.wall = id;
            added.extend(dst.add_opening_as_marked(o));
        }
    }
    added
}

/// The fills of `src` bounded by faces of walls that were copied (`walls`: each one's copy),
/// the rest of their boundary copied too (`curves`), placed by `place`. Pochés aren't among
/// them: the copied walls make their own.
pub(crate) fn face_fills(
    src: &Document,
    walls: &BTreeMap<WallId, WallId>,
    curves: &dyn Fn(EntityId) -> Option<EntityId>,
    place: &dyn Fn(DVec2) -> DVec2,
) -> Vec<FaceFill> {
    if walls.is_empty() {
        return Vec::new();
    }
    let owners = src.wall_owners();
    let mut out = Vec::new();
    'fills: for (id, f) in src.fills() {
        if owners.fills.contains_key(&id) || f.boundary.is_empty() || f.path.is_some() {
            continue;
        }
        let mut boundary = Vec::new();
        for e in &f.boundary {
            if let Some(c) = curves(*e) {
                boundary.push(Edge::Curve(c));
                continue;
            }
            let copy = match owners.get(*e) {
                Some(Owner::Wall(w)) => walls.get(&w).copied(),
                _ => None,
            };
            let (Some(copy), Some(marks)) = (copy, src.shape(*e).as_ref().and_then(marks)) else {
                continue 'fills;
            };
            boundary.push(Edge::Face(copy, marks.map(place)));
        }
        if boundary.iter().any(|e| matches!(e, Edge::Face(..))) {
            out.push(FaceFill {
                source: id,
                fill: crate::fills::placed_fill(f.clone(), place),
                boundary,
            });
        }
    }
    out
}

/// Add the fills [`face_fills`] found, once the walls copied have made their faces: each face
/// in a boundary is the copy wall's face where its image is. A fill whose faces aren't all
/// found isn't copied. Returns each copy, by the fill it copies.
pub(crate) fn add_face_fills(
    dst: &mut Document,
    fills: Vec<FaceFill>,
) -> Vec<(drift_core::FillId, drift_core::FillId)> {
    let mut out = Vec::new();
    'fills: for FaceFill {
        source,
        mut fill,
        boundary,
    } in fills
    {
        let mut ids = Vec::with_capacity(boundary.len());
        for edge in boundary {
            let id = match edge {
                Edge::Curve(c) => Some(c),
                Edge::Face(w, at) => dst.wall(w).and_then(|w| {
                    w.made.curves.values().copied().find(|c| {
                        dst.shape(*c)
                            .as_ref()
                            .and_then(marks)
                            .is_some_and(|m| same_marks(m, at))
                    })
                }),
            };
            let Some(id) = id else {
                continue 'fills;
            };
            ids.push(id);
        }
        ids.sort_unstable();
        ids.dedup();
        fill.boundary = ids;
        // On the original's layer, just above it.
        let copy = dst.add_fill(fill.clone());
        dst.set_fill(copy, fill);
        out.push((source, copy));
    }
    out
}

/// A face's start, middle and end (faces are lines and arcs).
fn marks(s: &Shape) -> Option<[DVec2; 3]> {
    match *s {
        Shape::Line { a, b } => Some([a, (a + b) * 0.5, b]),
        Shape::Arc {
            center,
            radius,
            start,
            sweep,
        } => Some([0.0, 0.5, 1.0].map(|t| center + radius * DVec2::from_angle(start + sweep * t))),
        _ => None,
    }
}

/// Whether two faces' marks are the same curve's, either way round.
fn same_marks(a: [DVec2; 3], b: [DVec2; 3]) -> bool {
    let near = |p: DVec2, q: DVec2| p.distance(q) <= 1e-6 * (1.0 + q.abs().max_element());
    near(a[1], b[1])
        && ((near(a[0], b[0]) && near(a[2], b[2])) || (near(a[0], b[2]) && near(a[2], b[0])))
}

/// A wall poché's area as [`Editor::wall_fill_region`] last found it, and what from: the
/// document (lineage) and its structure then (the walls' paths and what they hold), the
/// outline and holes, and the curves and points they are made of. It stays while no change
/// since `revision` touched one of those.
pub(crate) struct WallFillFound {
    lineage: u64,
    revision: u64,
    structure: u64,
    outer: drift_core::PathId,
    holes: Vec<drift_core::PathId>,
    uses: std::collections::HashSet<EntityId>,
    region: Option<drift_geom::regions::Region>,
}

/// An end of a wall that tees into another: which end of which wall, and its centreline point.
#[derive(Clone, Copy, Debug)]
pub(crate) struct TeedEnd {
    pub wall: WallId,
    pub which: usize,
    pub point: EntityId,
}

/// What holds geometry where a solve put it, beyond the stored relations, for a join made
/// after the solve ([`Editor::share_joined_points`]).
struct Holds {
    /// What the walls' lowered relations hold in place: points they name, and curves they
    /// name other than for their direction (see [`slide_keeps`]).
    lowered: HashSet<EntityId>,
    /// Everything the lowered relations name.
    mentioned: HashSet<EntityId>,
    /// Geometry on locked layers (the solver pins it).
    locked: BTreeSet<EntityId>,
}

impl Holds {
    fn of(ed: &Editor) -> Self {
        let mut lowered = HashSet::new();
        let mut mentioned = HashSet::new();
        if let Some(l) = ed.lowering() {
            for x in l.of.values().flatten().chain(&l.extra) {
                match x {
                    drift_solver::Lowered::Relation(c) => {
                        for e in c.entities() {
                            mentioned.insert(e);
                            let curve = ed.doc.get(e).is_some_and(|x| !x.kind.is_point());
                            if !curve || !slide_keeps(c, e) {
                                lowered.insert(e);
                            }
                        }
                    }
                    // (An offset from a line holds the line, not where it ends.)
                    drift_solver::Lowered::OffsetFrom { point, curve, .. } => {
                        mentioned.extend([*point, *curve]);
                        lowered.insert(*point);
                    }
                }
            }
        }
        let locked = if ed.doc.layers().any(|(_, l)| l.locked) {
            ed.doc.locked_entities()
        } else {
            BTreeSet::new()
        };
        Self {
            lowered,
            mentioned,
            locked,
        }
    }
}

/// Whether relation `c` on line `line` still holds when one of the line's ends slides along
/// the line itself (it reads only the line's direction, or where the infinite line lies).
fn slide_keeps(c: &drift_core::Constraint, line: EntityId) -> bool {
    use drift_core::Constraint as C;
    match *c {
        C::Horizontal { .. }
        | C::Vertical { .. }
        | C::Parallel { .. }
        | C::Perpendicular { .. }
        | C::Angle { .. }
        | C::Collinear { .. }
        | C::Tangent { .. } => true,
        // (A line named as a point means its midpoint, which moves.)
        C::PointOnCurve { point, curve } => curve == line && point != line,
        C::PointLineDistance { point, line: l, .. } => l == line && point != line,
        C::Symmetric { a, b, axis } => axis == line && a != line && b != line,
        _ => false,
    }
}

/// The ends a solve with this `lowering` holds on the walls they meet, where relations hold
/// either (see `drift_geom::walls::lower`): they are where it put them.
fn ends_solved(lowering: Option<&drift_solver::Lowering>) -> HashSet<EntityId> {
    use drift_solver::Lowered;
    let extra = lowering.into_iter().flat_map(|l| &l.extra);
    extra
        .filter_map(|x| match x {
            Lowered::Relation(drift_core::Constraint::PointOnCurve { point, .. }) => Some(*point),
            _ => None,
        })
        .collect()
}

/// Whether relation `c` on a line still holds when the line moves across, keeping its
/// direction (its length may change: the joined end also slides along it to the corner).
fn shift_keeps(c: &drift_core::Constraint) -> bool {
    use drift_core::Constraint as C;
    matches!(
        *c,
        C::Horizontal { .. }
            | C::Vertical { .. }
            | C::Parallel { .. }
            | C::Perpendicular { .. }
            | C::Angle { .. }
    )
}

/// The region of wall poché `fill` in `doc` (its cluster's outline and holes), found afresh
/// from the walls' faces as `doc` has them: for a frame drawn from a changed copy of the
/// drawing. None if it isn't a wall's poché.
pub fn wall_poche_region(
    doc: &drift_core::Document,
    fill: drift_core::FillId,
) -> Option<drift_geom::regions::Region> {
    let (key, wall) = doc.walls().find_map(|(_, w)| {
        w.made
            .fills
            .iter()
            .find(|(_, f)| **f == fill)
            .map(|(k, _)| (*k, w))
    })?;
    let outer = *wall.made.outlines.get(&key)?;
    let holes: Vec<drift_core::PathId> = wall
        .made
        .outlines
        .iter()
        .filter(|(k, _)| k.outer == key.outer && k.hole != 0)
        .map(|(_, p)| *p)
        .collect();
    drift_geom::walls::regen::outline_region(doc, outer, &holes)
}
