use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::OnceLock;

use drift_core::{Bounds, DVec2, Document, EntityId, EntityKind, Shape};
use rstar::{AABB, Envelope, RTree, RTreeObject};

use crate::primitives::distance;

/// A hasher for ids (#253): the index's maps are looked up hundreds of thousands of times a
/// frame in a drag of a big drawing, and SipHash's guard against chosen keys is no use for
/// ids the document hands out. (Fx's multiply, as rustc's own maps use.)
#[derive(Clone, Copy, Default)]
pub struct IdHasher(u64);

impl std::hash::Hasher for IdHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.write_u64(b as u64);
        }
    }

    fn write_u32(&mut self, n: u32) {
        self.write_u64(n as u64);
    }

    fn write_u64(&mut self, n: u64) {
        self.0 = (self.0.rotate_left(5) ^ n).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95);
    }
}

pub type IdMap<V> = HashMap<EntityId, V, std::hash::BuildHasherDefault<IdHasher>>;
/// Entity ids looked up often: once per entity of the drawing, say (see [`IdHasher`]).
pub type IdSet = HashSet<EntityId, std::hash::BuildHasherDefault<IdHasher>>;

/// How a point entity is used by the curves around it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointRole {
    /// End of a line or arc.
    Endpoint,
    /// Centre of a circle or arc (and not also an end point).
    Center,
    /// A sketch point not used by any curve.
    Standalone,
    /// A Bézier's handle: dragged to shape the curve, but not snapped to.
    Handle,
}

#[derive(PartialEq)]
struct Entry {
    id: EntityId,
    envelope: AABB<[f64; 2]>,
}

/// A shape's box as the tree keeps it: finite and ordered. Bulk loading sorts entries by
/// their centres, and a box from -inf to inf, or with NaN in it, has no order (#578); such a
/// box is cut to a quarter of the f64 range (NaN as the whole of it), so it is still found.
fn envelope(shape: &Shape) -> AABB<[f64; 2]> {
    const FAR: f64 = f64::MAX / 4.0;
    let b = shape.bounds();
    let low = |v: f64| if v.is_nan() { -FAR } else { v.clamp(-FAR, FAR) };
    let high = |v: f64| if v.is_nan() { FAR } else { v.clamp(-FAR, FAR) };
    AABB::from_corners([low(b.min.x), low(b.min.y)], [high(b.max.x), high(b.max.y)])
}

/// How far box `now` is off box `then` moved by `shift` (the most of any side), and the
/// size of the numbers involved (what rounding is measured against).
fn off_by(now: &AABB<[f64; 2]>, then: &AABB<[f64; 2]>, shift: DVec2) -> (f64, f64) {
    let (n0, n1, t0, t1) = (now.lower(), now.upper(), then.lower(), then.upper());
    let mut off: f64 = 0.0;
    let mut scale: f64 = shift.abs().max_element().max(1.0);
    for k in 0..2 {
        for (n, t) in [(n0[k], t0[k]), (n1[k], t1[k])] {
            // (NaN counts as far off.)
            let d = (n - (t + shift[k])).abs();
            off = if d.is_nan() {
                f64::INFINITY
            } else {
                off.max(d)
            };
            scale = scale.max(n.abs()).max(t.abs());
        }
    }
    (off, scale)
}

impl RTreeObject for Entry {
    type Envelope = AABB<[f64; 2]>;

    fn envelope(&self) -> Self::Envelope {
        self.envelope
    }
}

/// How many moved shapes a search tests one by one; from this many on, they go in a tree of
/// their own ([`SceneIndex::query`]).
const MOVED_TREE_FROM: usize = 64;

/// What a drag moves whole carries by one offset (#253): its shapes in a tree of their own,
/// at the places they had when it was made, searched with the box shifted back. The main
/// tree keeps their old places (left out of its answers) until the drag ends, so a frame
/// that moves them all neither rebuilds the main tree nor makes a tree of them again.
struct Carried {
    /// The ids carried, as given to [`SceneIndex::update_carried`].
    ids: Vec<EntityId>,
    /// Each one's box when the tree was made (None: it had no shape in the index).
    boxes: Vec<Option<AABB<[f64; 2]>>>,
    /// Those in the tree.
    set: IdSet,
    tree: RTree<Entry>,
    /// The main tree's entries that aren't carried, in a tree of their own, when they are
    /// fewer than half of it (a drag of most of the drawing, #750): a search looks there
    /// instead of in the main tree, whose answer would be mostly carried ids to leave out.
    /// (The main tree doesn't change while a drag carries anything.)
    rest: Option<RTree<Entry>>,
    /// The offset they were at when the tree was made.
    shift_from: DVec2,
    /// How far they have gone since.
    shift: DVec2,
    /// The most any carried box is off its tree box moved by `shift` (rounding: one that's
    /// further off waits in `moved` instead).
    slack: f64,
    /// How each one's shape is made a frame ([`Make`]), for the drawing's
    /// [`make_up`](Document::make_up) `make_up`: the points these read, in `points`. (None:
    /// made while the index's own maps were out of date, so made again next frame.)
    makes: Vec<Make>,
    points: Vec<EntityId>,
    make_up: Option<u64>,
}

/// How a carried id's shape is made each frame (#253): what [`Document::shape`] gives for it,
/// or nothing where the index leaves it out (hidden), with a point's and a line's taken from
/// the carried points read once a frame (an index into [`Carried::points`]): a frame looks up
/// each point once, not once for itself and again for each line on it.
#[derive(Clone, Copy, Debug)]
enum Make {
    Hidden,
    Point(u32),
    Line(u32, u32),
    /// Any other curve: [`Document::shape`].
    Other,
}

/// Resolved shapes of a document plus an R-tree over them, for fast picking and snapping.
/// Rebuild with [`update`](Self::update) whenever the document changes.
pub struct SceneIndex {
    revision: Option<u64>,
    /// The drawing's [`make_up`](Document::make_up) when [`update`](Self::update) last
    /// looked at it: while the drawing's is another, `users`, `kinds` and the hidden maps
    /// may be out of date, and a drag frame leaves the index for `update` to bring up to date.
    make_up: Option<u64>,
    tree: RTree<Entry>,
    shapes: IdMap<Shape>,
    /// What each entity was at the last update (a change means roles need working out).
    kinds: IdMap<EntityKind>,
    /// Shapes moved during a drag whose places in the tree are out of date. Searches test
    /// them where they are now; the tree is rebuilt once there are many of them. (Ordered, so
    /// results don't depend on hash order.)
    moved: BTreeSet<EntityId>,
    /// The moved shapes where they are now, in a tree of their own once there are more than
    /// a few (`MOVED_TREE_FROM`): made by the first search after they changed. Without it a
    /// search tests every moved shape, and a pass searching around each curve of a big
    /// drawing (the overlap count after a move) tests each of them thousands of times (#253).
    moved_tree: OnceLock<RTree<Entry>>,
    /// What a drag moves whole, carried by one offset ([`update_carried`](Self::update_carried)).
    /// Those of them also in `moved` are found as moved shapes are.
    carried: Option<Carried>,
    roles: IdMap<PointRole>,
    /// The document indexed ([`Document::lineage`]).
    lineage: Option<u64>,
    /// The indexed curves using each point (what a point's move reshapes, and its role).
    users: IdMap<BTreeSet<EntityId>>,
    /// The curves left out because their layer is hidden, and the points each uses (as of
    /// the last full pass; empty while every layer is shown). A point used only by such
    /// curves is left out too, whatever its own layer (#359): see
    /// [`hidden_only`](Self::hidden_only).
    hidden_curves: IdSet,
    hidden_users: IdMap<BTreeSet<EntityId>>,
}

impl Default for SceneIndex {
    fn default() -> Self {
        Self {
            revision: None,
            make_up: None,
            tree: RTree::new(),
            shapes: IdMap::default(),
            kinds: IdMap::default(),
            moved: BTreeSet::new(),
            moved_tree: OnceLock::new(),
            carried: None,
            roles: IdMap::default(),
            lineage: None,
            users: IdMap::default(),
            hidden_curves: IdSet::default(),
            hidden_users: IdMap::default(),
        }
    }
}

/// The points an entity uses (none for a point), each once.
fn used_points(kind: &EntityKind) -> BTreeSet<EntityId> {
    if kind.is_point() {
        BTreeSet::new()
    } else {
        kind.points().collect()
    }
}

/// How `kind` (of an indexed entity) bears on point `p`'s role, as the full pass works
/// roles out: an end overrides anything; a centre or a handle only a lone point.
fn apply_role(kind: &EntityKind, p: EntityId, role: &mut Option<PointRole>) {
    let end = |q: EntityId, role: &mut Option<PointRole>| {
        if q == p {
            *role = Some(PointRole::Endpoint);
        }
    };
    let weak = |q: EntityId, as_role: PointRole, role: &mut Option<PointRole>| {
        if q == p && matches!(role, None | Some(PointRole::Standalone)) {
            *role = Some(as_role);
        }
    };
    match *kind {
        EntityKind::Point(_) => {}
        EntityKind::Line { a, b } => {
            end(a, role);
            end(b, role);
        }
        EntityKind::Circle { center, .. } => weak(center, PointRole::Center, role),
        EntityKind::Arc {
            center,
            start,
            end: e,
        } => {
            weak(center, PointRole::Center, role);
            end(start, role);
            end(e, role);
        }
        EntityKind::Ellipse {
            center,
            major,
            minor,
        } => {
            weak(center, PointRole::Center, role);
            end(major, role);
            end(minor, role);
        }
        EntityKind::Bezier { a, c1, c2, b } => {
            end(a, role);
            end(b, role);
            weak(c1, PointRole::Handle, role);
            weak(c2, PointRole::Handle, role);
        }
        EntityKind::EllipseArc {
            center,
            major,
            minor,
            start,
            end: e,
        } => {
            weak(center, PointRole::Center, role);
            for q in [major, minor, start, e] {
                end(q, role);
            }
        }
    }
}

impl SceneIndex {
    pub fn build(doc: &Document) -> Self {
        let mut index = Self::default();
        index.update(doc);
        index
    }

    /// Bring the index up to date with the document. Shapes are compared in place, point
    /// roles are worked out again only when the sketch's structure changed, and the tree is
    /// rebuilt only when something moved. Shapes moved by [`update_moved`](Self::update_moved)
    /// wait outside the tree until the document's transaction ends, or until there are many.
    pub fn update(&mut self, doc: &Document) {
        self.moved_tree = OnceLock::new();
        // A drag's carried shapes go back in the tree once it is over (the shapes as the
        // drag left them; what changed since is then looked at as always).
        if self.carried.is_some() && !doc.in_transaction() {
            self.rebuild_tree();
        }
        if self.revision == Some(doc.revision()) {
            self.rebuild_if_many_moved(doc);
            return;
        }
        // Since the last update only some entities changed (an edit, an undo): only those
        // are looked at.
        if let (Some(revision), Some(lineage)) = (self.revision, self.lineage)
            && let Some(changes) = doc.changes_since(lineage, revision)
            && !changes.layers
            // (When most of the drawing changed, the full pass over its entities is quicker
            // than looking at each change and the curves on it: a whole move rolled back or
            // undone, #371. Changes and the drawing both count points and curves.)
            && changes.entities.len() <= (doc.len() / 4).max(4096)
            && !self.touches_hidden_curves(doc, &changes.entities)
        {
            self.revision = Some(doc.revision());
            self.make_up = Some(doc.make_up());
            self.update_changed(doc, &changes.entities);
            return;
        }
        self.revision = Some(doc.revision());
        self.make_up = Some(doc.make_up());
        self.lineage = Some(doc.lineage());

        // The points only curves on hidden layers use, left out with them.
        let hidden_only = self.find_hidden(doc);
        let mut structure_changed = false;
        let mut changed: Vec<(EntityId, Option<Shape>)> = Vec::new();
        let mut seen = 0;
        for (id, entity) in doc.iter() {
            if !doc.is_visible(id) || (!hidden_only.is_empty() && hidden_only.contains(&id)) {
                continue;
            }
            let Some(shape) = doc.shape(id) else { continue };
            seen += 1;
            if self.kinds.get(&id) != Some(&entity.kind) {
                structure_changed = true;
            }
            match self.shapes.get_mut(&id) {
                Some(old) if *old == shape => {}
                Some(old) => {
                    changed.push((id, Some(*old)));
                    *old = shape;
                }
                None => {
                    changed.push((id, None));
                    self.shapes.insert(id, shape);
                }
            }
        }
        // Gone (deleted, hidden, or now used only by hidden curves).
        let mut removed: Vec<(EntityId, Shape)> = Vec::new();
        if seen != self.shapes.len() {
            structure_changed = true;
            removed = self
                .shapes
                .iter()
                .filter(|(id, _)| {
                    !doc.contains(**id) || !doc.is_visible(**id) || hidden_only.contains(*id)
                })
                .map(|(id, s)| (*id, *s))
                .collect();
            for (id, _) in &removed {
                self.shapes.remove(id);
                self.moved.remove(id);
            }
        }
        if structure_changed {
            self.kinds.clear();
            self.roles.clear();
            self.users.clear();
            for (id, entity) in doc.iter() {
                if !self.shapes.contains_key(&id) {
                    continue;
                }
                self.kinds.insert(id, entity.kind);
                for p in used_points(&entity.kind) {
                    self.users.entry(p).or_default().insert(id);
                }
                match entity.kind {
                    EntityKind::Point(_) => {
                        self.roles.entry(id).or_insert(PointRole::Standalone);
                    }
                    EntityKind::Line { a, b } => {
                        self.roles.insert(a, PointRole::Endpoint);
                        self.roles.insert(b, PointRole::Endpoint);
                    }
                    EntityKind::Circle { center, .. } => self.mark_center(center),
                    EntityKind::Arc { center, start, end } => {
                        self.mark_center(center);
                        self.roles.insert(start, PointRole::Endpoint);
                        self.roles.insert(end, PointRole::Endpoint);
                    }
                    EntityKind::Ellipse {
                        center,
                        major,
                        minor,
                    } => {
                        self.mark_center(center);
                        self.roles.insert(major, PointRole::Endpoint);
                        self.roles.insert(minor, PointRole::Endpoint);
                    }
                    EntityKind::Bezier { a, c1, c2, b } => {
                        self.roles.insert(a, PointRole::Endpoint);
                        self.roles.insert(b, PointRole::Endpoint);
                        for h in [c1, c2] {
                            // A point that's also an end elsewhere stays an end.
                            let role = self.roles.entry(h).or_insert(PointRole::Handle);
                            if *role == PointRole::Standalone {
                                *role = PointRole::Handle;
                            }
                        }
                    }
                    EntityKind::EllipseArc {
                        center,
                        major,
                        minor,
                        start,
                        end,
                    } => {
                        self.mark_center(center);
                        for p in [major, minor, start, end] {
                            self.roles.insert(p, PointRole::Endpoint);
                        }
                    }
                }
            }
        }
        // The tree is rebuilt in one go when anything moved: bulk loading is fast (about
        // 6 ms for 28,000 entries) and rstar 0.13 can panic on removes mixed with inserts.
        if !changed.is_empty() || !removed.is_empty() || !self.moved.is_empty() {
            // Within a transaction (a drag), geometry that only changed shape (walls' faces
            // following a dragged node, say) waits for the end of it like moved geometry;
            // anything added or removed rebuilds now, taking the moved shapes with it.
            let added = changed.iter().any(|(_, old)| old.is_none());
            if doc.in_transaction() && !added && removed.is_empty() {
                self.moved.extend(changed.iter().map(|(id, _)| *id));
                self.rebuild_if_many_moved(doc);
                return;
            }
            self.rebuild_tree();
        }
    }

    /// How many shapes may wait outside the tree (tested one by one) before it is rebuilt.
    fn moved_limit(&self) -> usize {
        (self.shapes.len() / 64).max(256)
    }

    /// How many shapes may wait outside the tree in the middle of a drag (a transaction):
    /// rebuilding it every frame costs a few milliseconds, which only pays once searches
    /// would otherwise look through a large share of the drawing one shape at a time (a drag
    /// of most of a big drawing, #253).
    fn moved_limit_in_drag(&self) -> usize {
        (self.shapes.len() / 8).max(256)
    }

    /// Rebuild the tree once too many shapes wait outside it (`moved_limit`; in a
    /// transaction, `moved_limit_in_drag`). Done by [`update`](Self::update), and to be
    /// called once a drag frame's [`update_moved`](Self::update_moved) calls are done.
    pub fn rebuild_if_many_moved(&mut self, doc: &Document) {
        let limit = if doc.in_transaction() {
            self.moved_limit_in_drag()
        } else {
            self.moved_limit()
        };
        if self.moved.len() > limit {
            self.rebuild_tree();
        }
    }

    /// [`update`](Self::update) for a few `changed` entities (sorted): their shapes, the
    /// shapes of curves on points among them, and the roles of the points concerned. Shapes
    /// that changed wait outside the tree, tested one by one (as during a drag), until there
    /// are many of them.
    fn update_changed(&mut self, doc: &Document, changed: &[EntityId]) {
        // Curves on a changed point change shape with it.
        let mut look: BTreeSet<EntityId> = changed.iter().copied().collect();
        for id in changed {
            if let Some(users) = self.users.get(id) {
                look.extend(users.iter().copied());
            }
        }
        let mut points: BTreeSet<EntityId> = BTreeSet::new();
        for id in look {
            let entity = doc
                .get(id)
                .filter(|e| doc.is_visible(id) && !(e.kind.is_point() && self.hidden_only(id)))
                .and_then(|e| Some((e.kind, doc.shape(id)?)));
            let old_kind = self.kinds.get(&id).copied();
            let new_kind = entity.map(|(k, _)| k);
            if old_kind != new_kind {
                let (before, after) = (
                    old_kind.as_ref().map(used_points).unwrap_or_default(),
                    new_kind.as_ref().map(used_points).unwrap_or_default(),
                );
                if before != after || old_kind.is_none() != new_kind.is_none() {
                    for p in before.difference(&after) {
                        if let Some(u) = self.users.get_mut(p) {
                            u.remove(&id);
                            if u.is_empty() {
                                self.users.remove(p);
                            }
                        }
                    }
                    for p in after.difference(&before) {
                        self.users.entry(*p).or_default().insert(id);
                    }
                    points.extend(before);
                    points.extend(after);
                    points.insert(id);
                }
                match new_kind {
                    Some(k) => self.kinds.insert(id, k),
                    None => self.kinds.remove(&id),
                };
            }
            match (entity, self.shapes.get_mut(&id)) {
                (Some((_, shape)), Some(old)) => {
                    if *old != shape {
                        *old = shape;
                        self.moved.insert(id);
                    }
                }
                (Some((_, shape)), None) => {
                    self.shapes.insert(id, shape);
                    self.moved.insert(id);
                }
                (None, Some(_)) => {
                    self.shapes.remove(&id);
                    self.moved.insert(id);
                }
                (None, None) => {}
            }
        }
        for p in points {
            self.reconcile_point(doc, p);
            let mut role = self
                .kinds
                .get(&p)
                .filter(|k| k.is_point())
                .map(|_| PointRole::Standalone);
            for u in self.users.get(&p).into_iter().flatten() {
                if let Some(kind) = self.kinds.get(u) {
                    apply_role(kind, p, &mut role);
                }
            }
            match role {
                Some(r) => self.roles.insert(p, r),
                None => self.roles.remove(&p),
            };
        }
        self.rebuild_if_many_moved(doc);
    }

    fn rebuild_tree(&mut self) {
        self.moved.clear();
        self.moved_tree = OnceLock::new();
        self.carried = None;
        let entries = self
            .shapes
            .iter()
            .map(|(id, shape)| Entry {
                id: *id,
                envelope: envelope(shape),
            })
            .collect();
        self.tree = RTree::bulk_load(entries);
    }

    /// During a drag: refresh just the shapes of `ids` (all that can have moved). The tree
    /// keeps their old places while there are few of them (rebuilding it costs more than
    /// the drag); meanwhile searches test the moved shapes one by one, so they're found where
    /// they are now. An id that was added or deleted leaves the index for the next
    /// [`update`](Self::update) to bring up to date.
    pub fn update_moved(&mut self, doc: &Document, ids: impl IntoIterator<Item = EntityId>) {
        self.moved_tree = OnceLock::new();
        let mut known = true;
        for id in ids {
            let shape = doc
                .shape(id)
                .filter(|_| doc.is_visible(id) && !self.hidden_only(id));
            match (shape, self.shapes.get_mut(&id)) {
                (Some(shape), Some(old)) => {
                    if *old != shape {
                        *old = shape;
                        self.moved.insert(id);
                    }
                }
                (None, None) => {}
                _ => known = false,
            }
        }
        // (Only moves since the last update: a change of make-up `update` hasn't seen, a line
        // re-pointed say, is left for it, #740.)
        if known && self.make_up == Some(doc.make_up()) {
            self.revision = Some(doc.revision());
        }
    }

    /// [`update_moved`](Self::update_moved) for `ids` that may be points moved without the
    /// curves on them (what a wall's regeneration touched: its faces' points, not the faces):
    /// those curves are refreshed too.
    pub fn update_moved_with_curves(
        &mut self,
        doc: &Document,
        ids: impl IntoIterator<Item = EntityId>,
    ) {
        let mut all: Vec<EntityId> = Vec::new();
        for id in ids {
            all.push(id);
            if let Some(users) = self.users.get(&id) {
                all.extend(users.iter().copied());
            }
        }
        all.sort_unstable();
        all.dedup();
        self.update_moved(doc, all);
    }

    /// During a drag: [`update_moved`](Self::update_moved) for `ids` that all move as one,
    /// by `offset` from where the drag found them (what it moves whole). The first call (or
    /// one with other ids) puts them in a tree of their own; later ones only refresh their
    /// shapes and how far they have gone, so the main tree isn't rebuilt for them every
    /// frame (#253). A shape that didn't go by the offset (more than rounding) is found as
    /// moved shapes are. The main tree takes them back when the drag is over.
    pub fn update_carried(&mut self, doc: &Document, ids: &[EntityId], offset: DVec2) {
        let mut carried = match self.carried.take() {
            Some(c) if c.ids == ids => c,
            other => {
                // Other ids carried in the same transaction: those carried until now keep
                // their old places in the main tree, so they wait in `moved` (found where
                // they are now) until it is rebuilt.
                if let Some(old) = other {
                    self.moved.extend(old.set);
                }
                return self.carry(doc, ids, offset);
            }
        };
        self.moved_tree = OnceLock::new();
        // (What shows and what each shape reads change only with the drawing's make-up, and
        // what shows also with the index's own maps, which `update` keeps: a recipe made
        // before `update` saw a new make-up is made again.)
        let maps_current = self.make_up == Some(doc.make_up());
        if carried.make_up != Some(doc.make_up()) {
            (carried.makes, carried.points) = self.makes(doc, ids);
            carried.make_up = maps_current.then(|| doc.make_up());
        }
        let at: Vec<Option<DVec2>> = (carried.points.iter())
            .map(|&p| doc.point(p).ok())
            .collect();
        let shift = offset - carried.shift_from;
        let mut known = true;
        let mut slack: f64 = 0.0;
        for ((&id, base), make) in ids.iter().zip(&carried.boxes).zip(&carried.makes) {
            let shape = match *make {
                Make::Hidden => None,
                Make::Point(i) => at[i as usize].map(Shape::Point),
                Make::Line(a, b) => at[a as usize]
                    .zip(at[b as usize])
                    .map(|(a, b)| Shape::Line { a, b }),
                Make::Other => doc.shape(id),
            };
            debug_assert_eq!(
                shape,
                doc.shape(id).filter(|_| self.shows(doc, id)),
                "carried {id:?} ({make:?})"
            );
            match (shape, self.shapes.get_mut(&id)) {
                (Some(shape), Some(old)) => {
                    if *old != shape {
                        *old = shape;
                    }
                    match base.map(|b| off_by(&envelope(&shape), &b, shift)) {
                        Some((off, scale)) if off <= 1e-9 * scale => slack = slack.max(off),
                        _ => {
                            self.moved.insert(id);
                        }
                    }
                }
                (None, None) => {}
                _ => known = false,
            }
        }
        carried.shift = shift;
        carried.slack = slack;
        self.carried = Some(carried);
        // (A change of make-up `update` hasn't seen is left for it: the index isn't up to
        // date with the drawing until it has.)
        if known && maps_current {
            self.revision = Some(doc.revision());
        }
    }

    /// Put what a drag carried back in the tree (its move has landed), else as
    /// [`rebuild_if_many_moved`](Self::rebuild_if_many_moved).
    pub fn settle(&mut self, doc: &Document) {
        if self.carried.is_some() {
            self.rebuild_tree();
        } else {
            self.rebuild_if_many_moved(doc);
        }
    }

    /// Whether the index holds `id`'s shape: on a shown layer, and not a point only hidden
    /// curves use.
    fn shows(&self, doc: &Document, id: EntityId) -> bool {
        doc.is_visible(id)
            && !(self.hidden_users.contains_key(&id) && !self.users.contains_key(&id))
    }

    /// How each of `ids` has its shape made a frame, and the points those read
    /// ([`Carried::makes`]).
    fn makes(&self, doc: &Document, ids: &[EntityId]) -> (Vec<Make>, Vec<EntityId>) {
        let mut slots: IdMap<u32> = IdMap::default();
        let mut points: Vec<EntityId> = Vec::new();
        let mut slot = |p: EntityId| {
            *slots.entry(p).or_insert_with(|| {
                points.push(p);
                (points.len() - 1) as u32
            })
        };
        let makes = (ids.iter())
            .map(|&id| {
                if !self.shows(doc, id) {
                    return Make::Hidden;
                }
                match doc.get(id).map(|e| e.kind) {
                    Some(EntityKind::Point(_)) => Make::Point(slot(id)),
                    Some(EntityKind::Line { a, b }) => Make::Line(slot(a), slot(b)),
                    _ => Make::Other,
                }
            })
            .collect();
        (makes, points)
    }

    /// Start carrying `ids` at `offset` ([`update_carried`](Self::update_carried)): their
    /// shapes brought up to date, and put in a tree of their own where they are now.
    fn carry(&mut self, doc: &Document, ids: &[EntityId], offset: DVec2) {
        let maps_current = self.make_up == Some(doc.make_up());
        self.update_moved(doc, ids.iter().copied());
        let boxes: Vec<Option<AABB<[f64; 2]>>> = ids
            .iter()
            .map(|id| self.shapes.get(id).map(envelope))
            .collect();
        let entries: Vec<Entry> = ids
            .iter()
            .zip(&boxes)
            .filter_map(|(&id, b)| {
                Some(Entry {
                    id,
                    envelope: (*b)?,
                })
            })
            .collect();
        for e in &entries {
            self.moved.remove(&e.id);
        }
        let (makes, points) = self.makes(doc, ids);
        let set: IdSet = entries.iter().map(|e| e.id).collect();
        let rest: Vec<Entry> = (self.tree.iter())
            .filter(|e| !set.contains(&e.id))
            .map(|e| Entry {
                id: e.id,
                envelope: e.envelope,
            })
            .collect();
        let rest = (rest.len() < self.tree.size() / 2).then(|| RTree::bulk_load(rest));
        self.carried = Some(Carried {
            ids: ids.to_vec(),
            set,
            rest,
            boxes,
            tree: RTree::bulk_load(entries),
            shift_from: offset,
            shift: DVec2::ZERO,
            slack: 0.0,
            makes,
            points,
            make_up: maps_current.then(|| doc.make_up()),
        });
    }

    /// For the full pass: note the curves on hidden layers and the points each uses (only
    /// when a layer is hidden), and return the points only they use that it would index. (Kept out of
    /// [`update`](Self::update), which stays as it was when nothing is hidden.)
    #[inline(never)]
    fn find_hidden(&mut self, doc: &Document) -> HashSet<EntityId> {
        self.hidden_curves.clear();
        self.hidden_users.clear();
        if !doc.layers().any(|(_, l)| !l.visible) {
            return HashSet::new();
        }
        let mut shown_users: HashSet<EntityId> = HashSet::new();
        for (id, entity) in doc.iter().filter(|(_, e)| !e.kind.is_point()) {
            if !doc.is_visible(id) {
                self.hidden_curves.insert(id);
                for p in used_points(&entity.kind) {
                    self.hidden_users.entry(p).or_default().insert(id);
                }
            } else if doc.shape(id).is_some() {
                shown_users.extend(used_points(&entity.kind));
            }
        }
        // (Those the full pass would index otherwise: on a shown layer, with a shape.)
        self.hidden_users
            .keys()
            .filter(|p| !shown_users.contains(p) && doc.is_visible(**p) && doc.shape(**p).is_some())
            .copied()
            .collect()
    }

    /// Whether `id` is a point used only by curves on hidden layers (not drawn, picked or
    /// snapped to, #359). A point no curve uses goes by its own layer.
    fn hidden_only(&self, id: EntityId) -> bool {
        self.hidden_users.contains_key(&id) && !self.users.contains_key(&id)
    }

    /// Whether changes to `ids` reach a curve on a hidden layer (made, changed, deleted,
    /// shown or hidden), which the points it uses follow: the full pass works them out
    /// again. A drag of shown geometry never does.
    fn touches_hidden_curves(&self, doc: &Document, ids: &[EntityId]) -> bool {
        ids.iter().any(|id| {
            self.hidden_curves.contains(id)
                || doc
                    .get(*id)
                    .is_some_and(|e| !e.kind.is_point() && !doc.is_visible(*id))
        })
    }

    /// Bring point `p` in or out of the index once the curves using it are up to date: out
    /// if only hidden curves use it.
    fn reconcile_point(&mut self, doc: &Document, p: EntityId) {
        let Some(e) = doc.get(p).filter(|e| e.kind.is_point()) else {
            return;
        };
        let want = doc.is_visible(p) && !self.hidden_only(p);
        match (want, self.shapes.contains_key(&p)) {
            (true, false) => {
                if let Some(shape) = doc.shape(p) {
                    self.shapes.insert(p, shape);
                    self.kinds.insert(p, e.kind);
                    self.moved.insert(p);
                }
            }
            (false, true) => {
                self.shapes.remove(&p);
                self.kinds.remove(&p);
                self.moved.insert(p);
            }
            _ => {}
        }
    }

    fn mark_center(&mut self, id: EntityId) {
        let role = self.roles.entry(id).or_insert(PointRole::Center);
        if *role == PointRole::Standalone {
            *role = PointRole::Center;
        }
    }

    pub fn shape(&self, id: EntityId) -> Option<&Shape> {
        self.shapes.get(&id)
    }

    /// Whether the index is up to date with `doc` (as of its last update).
    pub fn is_current(&self, doc: &Document) -> bool {
        self.revision == Some(doc.revision()) && self.lineage == Some(doc.lineage())
    }

    /// The curves on point `id` (as of the last update).
    pub fn users_of(&self, id: EntityId) -> impl Iterator<Item = EntityId> + '_ {
        self.users.get(&id).into_iter().flatten().copied()
    }

    pub fn role(&self, id: EntityId) -> Option<PointRole> {
        self.roles.get(&id).copied()
    }

    /// Entities whose bounding boxes intersect `rect`.
    pub fn query(&self, rect: Bounds) -> impl Iterator<Item = EntityId> + '_ {
        let envelope = AABB::from_corners(rect.min.to_array(), rect.max.to_array());
        // Moved shapes are left out of the tree's answer (their places there are old) and
        // found where they are now: tested one by one while few, else in their own tree (its
        // answer in id order, as testing them one by one gives it).
        let few = self.moved.len() < MOVED_TREE_FROM;
        let one_by_one = few
            .then(|| {
                self.moved.iter().copied().filter(move |id| {
                    self.shapes
                        .get(id)
                        .is_some_and(|s| self::envelope(s).intersects(&envelope))
                })
            })
            .into_iter()
            .flatten();
        let from_tree = (!few).then(|| {
            let tree = self.moved_tree.get_or_init(|| {
                RTree::bulk_load(
                    self.moved
                        .iter()
                        .filter_map(|&id| {
                            Some(Entry {
                                id,
                                envelope: self::envelope(self.shapes.get(&id)?),
                            })
                        })
                        .collect(),
                )
            });
            let mut found: Vec<EntityId> = tree
                .locate_in_envelope_intersecting(envelope)
                .map(|e| e.id)
                .collect();
            found.sort_unstable();
            found
        });
        // What a drag carries is looked for where it was when the drag began (the box moved
        // back by how far it has gone, a little more for rounding), then tested where it is
        // now; in id order. (Those also in `moved` are found with them.)
        let carried = self.carried.as_ref().map(|c| {
            let pad = c.slack
                + 1e-9
                    * rect
                        .min
                        .abs()
                        .max(rect.max.abs())
                        .max(c.shift.abs())
                        .max_element()
                        .max(1.0);
            let back = AABB::from_corners(
                (rect.min - c.shift - DVec2::splat(pad)).to_array(),
                (rect.max - c.shift + DVec2::splat(pad)).to_array(),
            );
            let mut found: Vec<EntityId> = c
                .tree
                .locate_in_envelope_intersecting(back)
                .map(|e| e.id)
                .filter(|id| {
                    !self.moved.contains(id)
                        && self
                            .shapes
                            .get(id)
                            .is_some_and(|s| self::envelope(s).intersects(&envelope))
                })
                .collect();
            found.sort_unstable();
            found.dedup();
            found
        });
        let main = (self.carried.as_ref())
            .and_then(|c| c.rest.as_ref())
            .unwrap_or(&self.tree);
        main.locate_in_envelope_intersecting(envelope)
            .map(|e| e.id)
            .filter(|id| {
                !self.moved.contains(id)
                    && !self.carried.as_ref().is_some_and(|c| c.set.contains(id))
            })
            .chain(one_by_one)
            .chain(from_tree.into_iter().flatten())
            .chain(carried.into_iter().flatten())
    }

    /// Entities within `tolerance` of `p`, with their distances.
    pub fn near(&self, p: DVec2, tolerance: f64) -> impl Iterator<Item = (EntityId, &Shape, f64)> {
        let rect = Bounds::from_center_half_size(p, DVec2::splat(tolerance));
        self.query(rect).filter_map(move |id| {
            let shape = self.shapes.get(&id)?;
            let d = distance(shape, p);
            (d <= tolerance).then_some((id, shape, d))
        })
    }

    /// The entity to select at `p`: the nearest point within tolerance if any, otherwise the
    /// nearest curve. `accept` filters candidates.
    #[expect(
        clippy::unwrap_used,
        reason = "`near` keeps only distances <= tolerance, so none is NaN and they all compare"
    )]
    pub fn pick(
        &self,
        p: DVec2,
        tolerance: f64,
        accept: impl Fn(EntityId) -> bool,
    ) -> Option<EntityId> {
        self.near(p, tolerance)
            .filter(|(id, ..)| accept(*id))
            // (Ties go to the older entity, whatever order the search finds them in.)
            .min_by(|(ia, sa, da), (ib, sb, db)| {
                let rank = |s: &Shape| u8::from(!matches!(s, Shape::Point(_)));
                (rank(sa), da)
                    .partial_cmp(&(rank(sb), db))
                    .unwrap()
                    .then(ia.cmp(ib))
            })
            .map(|(id, ..)| id)
    }

    /// The line whose midpoint is nearest to `p` within `tolerance`, if any.
    pub fn pick_midpoint(
        &self,
        p: DVec2,
        tolerance: f64,
        accept: impl Fn(EntityId) -> bool,
    ) -> Option<EntityId> {
        let rect = Bounds::from_center_half_size(p, DVec2::splat(tolerance));
        self.query(rect)
            .filter(|id| accept(*id))
            .filter_map(|id| match self.shapes.get(&id) {
                Some(Shape::Line { a, b }) => Some((id, ((*a + *b) * 0.5).distance(p))),
                _ => None,
            })
            .filter(|(_, d)| *d <= tolerance)
            .min_by(|x, y| x.1.total_cmp(&y.1))
            .map(|(id, _)| id)
    }

    /// Box selection of curves and standalone points. A crossing selection takes anything that
    /// touches the box; a window selection only what lies fully inside.
    pub fn select_in_rect(&self, rect: &Bounds, crossing: bool) -> Vec<EntityId> {
        self.select_in(&crate::SelectArea::Rect(*rect), crossing)
    }

    /// Selection of curves and standalone points by a box or a lasso, as
    /// [`select_in_rect`](Self::select_in_rect): the index finds what is near the area's box,
    /// and only that is tested exactly.
    pub fn select_in(&self, area: &crate::SelectArea, crossing: bool) -> Vec<EntityId> {
        let rect = area.bounds();
        let lasso = matches!(area, crate::SelectArea::Lasso(_));
        let mut ids: Vec<_> = self
            .query(rect)
            .filter(|id| {
                let shape = &self.shapes[id];
                let selectable = !matches!(shape, Shape::Point(_))
                    || self.role(*id) == Some(PointRole::Standalone);
                selectable
                    && (!lasso || crossing || rect.contains(&shape.bounds()))
                    && area.takes_shape(shape, crossing)
            })
            .collect();
        ids.sort();
        ids
    }
}

/// Boxes in a tree, to find the ones near a box quickly. Answers are a little generous
/// (padded for rounding) and in index order, for the caller to test exactly as it would
/// without the tree.
pub struct BoxIndex {
    /// None when a box isn't finite (every box is then an answer).
    tree: Option<
        RTree<rstar::primitives::GeomWithData<rstar::primitives::Rectangle<[f64; 2]>, usize>>,
    >,
    len: usize,
}

impl BoxIndex {
    pub fn new(boxes: impl ExactSizeIterator<Item = Bounds>) -> Self {
        let len = boxes.len();
        let mut finite = true;
        let entries: Vec<_> = boxes
            .enumerate()
            .map(|(i, b)| {
                finite &= b.min.is_finite() && b.max.is_finite();
                rstar::primitives::GeomWithData::new(
                    rstar::primitives::Rectangle::from_corners(b.min.to_array(), b.max.to_array()),
                    i,
                )
            })
            .collect();
        Self {
            tree: finite.then(|| RTree::bulk_load(entries)),
            len,
        }
    }

    /// The boxes that may meet `near` (every one that does), in index order.
    pub fn near(&self, near: &Bounds) -> Vec<usize> {
        let tree = match &self.tree {
            Some(tree) if near.min.is_finite() && near.max.is_finite() => tree,
            _ => return (0..self.len).collect(),
        };
        let pad = DVec2::splat(1e-9 * near.min.abs().max(near.max.abs()).max_element().max(1.0));
        let mut found: Vec<usize> = tree
            .locate_in_envelope_intersecting(AABB::from_corners(
                (near.min - pad).to_array(),
                (near.max + pad).to_array(),
            ))
            .map(|g| g.data)
            .collect();
        found.sort_unstable();
        found
    }
}

#[cfg(test)]
mod tests {
    use drift_core::DVec2;

    use super::*;

    fn v(x: f64, y: f64) -> DVec2 {
        DVec2::new(x, y)
    }

    /// Following a document's changes gives the index a fresh build would: shapes, kinds,
    /// roles, and what searches find, through random edits, undo, redo and drags.
    #[test]
    fn following_changes_matches_a_fresh_build() {
        use drift_core::{History, Layer};
        let mut seed = 5u64;
        let mut rnd = move || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 11) as f64 / (1u64 << 53) as f64
        };
        let mut doc = Document::new();
        let layers: Vec<_> = (0..3)
            .map(|k| doc.add_layer(Layer::new(format!("L{k}"))))
            .collect();
        let mut history = History::default();
        let mut index = SceneIndex::build(&doc);
        for step in 0..1500 {
            let points: Vec<EntityId> = doc
                .iter()
                .filter(|(_, e)| e.kind.is_point())
                .map(|(id, _)| id)
                .collect();
            let all: Vec<EntityId> = doc.iter().map(|(id, _)| id).collect();
            let pick = |list: &[EntityId], r: f64| list[(r * list.len() as f64) as usize];
            let op = (rnd() * 11.0) as u32;
            let drag = op == 10 && !points.is_empty();
            doc.begin();
            match op {
                _ if points.len() < 4 || op == 0 => {
                    doc.add_point(v(rnd() * 100.0, rnd() * 100.0));
                }
                1 => {
                    let (a, b) = (pick(&points, rnd()), pick(&points, rnd()));
                    let _ = doc.add_line(a, b);
                }
                2 => {
                    let _ = doc.add_circle(pick(&points, rnd()), 1.0 + rnd() * 9.0);
                }
                3 => {
                    let ps: Vec<EntityId> = (0..3).map(|_| pick(&points, rnd())).collect();
                    let _ = doc.add_arc(ps[0], ps[1], ps[2]);
                }
                4 => {
                    let ps: Vec<EntityId> = (0..4).map(|_| pick(&points, rnd())).collect();
                    let _ = doc.add_bezier(ps[0], ps[1], ps[2], ps[3]);
                }
                5 | 10 => {
                    let _ = doc.set_point(pick(&points, rnd()), v(rnd() * 100.0, rnd() * 100.0));
                }
                6 => doc.delete([pick(&all, rnd())]),
                7 => {
                    let _ = doc.set_entity_layer(pick(&all, rnd()), layers[(rnd() * 3.0) as usize]);
                }
                8 => {
                    let l = layers[(rnd() * 3.0) as usize];
                    let mut layer = doc.layer(l).unwrap().clone();
                    layer.visible = !layer.visible;
                    doc.set_layer(l, layer);
                }
                _ => {
                    let curves: Vec<EntityId> = all
                        .iter()
                        .copied()
                        .filter(|id| doc.get(*id).is_some_and(|e| !e.kind.is_point()))
                        .collect();
                    if let Some(&c) = curves.first() {
                        let _ = doc.set_radius(c, 2.0 + rnd() * 5.0);
                    }
                }
            }
            if drag {
                // Mid-drag the index follows moves only, then the drag is let go.
                index.update_moved_with_curves(&doc, doc.entities_touched_in_transaction());
                index.update(&doc);
                assert_eq!(
                    index.shapes,
                    SceneIndex::build(&doc).shapes,
                    "shapes mid-drag, step {step}"
                );
                doc.rollback();
            } else {
                let tx = doc.commit("Edit");
                history.push(tx);
            }
            if rnd() < 0.15 {
                history.undo(&mut doc);
            } else if rnd() < 0.1 {
                history.redo(&mut doc);
            }
            index.update(&doc);
            let fresh = SceneIndex::build(&doc);
            assert_eq!(index.shapes, fresh.shapes, "shapes, step {step}");
            assert_eq!(index.kinds, fresh.kinds, "kinds, step {step}");
            assert_eq!(index.roles, fresh.roles, "roles, step {step}");
            for _ in 0..4 {
                let c = v(rnd() * 100.0, rnd() * 100.0);
                let r = Bounds::from_center_half_size(c, v(rnd() * 30.0, rnd() * 30.0));
                let found = |i: &SceneIndex| {
                    let mut f: Vec<EntityId> = i.query(r).collect();
                    f.sort_unstable();
                    f
                };
                assert_eq!(found(&index), found(&fresh), "query, step {step}");
                assert_eq!(
                    index.pick(c, 3.0, |_| true),
                    fresh.pick(c, 3.0, |_| true),
                    "pick, step {step}"
                );
            }
        }
    }

    /// The end points of curves on a hidden layer are left out with them, though the points
    /// are on a shown layer (layer 0, as importers leave them): not found, not picked. A
    /// point a shown curve also uses stays (#359).
    #[test]
    fn points_only_hidden_curves_use_are_left_out() {
        use drift_core::Layer;
        let mut doc = Document::new();
        let walls = doc.add_layer(Layer::new("Walls"));
        let notes = doc.add_layer(Layer::new("Notes"));
        let a = doc.add_point(v(0.0, 0.0));
        let b = doc.add_point(v(10.0, 0.0));
        let c = doc.add_point(v(10.0, 10.0));
        let d = doc.add_point(v(20.0, 10.0));
        let ab = doc.add_line(a, b).unwrap();
        let bc = doc.add_line(b, c).unwrap();
        let cd = doc.add_line(c, d).unwrap();
        doc.set_entity_layer(ab, walls).unwrap();
        doc.set_entity_layer(bc, walls).unwrap();
        doc.set_entity_layer(cd, notes).unwrap();
        let hide = |doc: &mut Document, on: bool| {
            let mut layer = doc.layer(walls).unwrap().clone();
            layer.visible = on;
            doc.set_layer(walls, layer);
        };
        hide(&mut doc, false);
        let index = SceneIndex::build(&doc);
        for p in [a, b] {
            assert_eq!(index.shape(p), None, "{p}");
            assert_eq!(index.role(p), None, "{p}");
        }
        assert_eq!(index.pick(v(0.0, 0.0), 1.0, |_| true), None);
        let all = Bounds::from_center_half_size(v(10.0, 5.0), v(50.0, 50.0));
        let mut found: Vec<EntityId> = index.query(all).collect();
        found.sort_unstable();
        assert_eq!(found, vec![c, d, cd]);
        // The shared point stays, an end of the shown line.
        assert_eq!(index.role(c), Some(PointRole::Endpoint));
        // Shown again, all back.
        hide(&mut doc, true);
        let index = SceneIndex::build(&doc);
        assert_eq!(index.role(a), Some(PointRole::Endpoint));
        assert_eq!(index.pick(v(0.0, 0.0), 1.0, |_| true), Some(a));
    }

    /// Followed edit by edit with a layer hidden, the index keeps leaving out the points only
    /// hidden curves use, as a fresh build does: the last shown line on a shared point
    /// deleted, a shown line drawn from a hidden-only point, a shown line moved onto the
    /// hidden layer and back, and a hidden line deleted (#359).
    #[test]
    fn hidden_only_points_follow_edits() {
        use drift_core::Layer;
        let mut doc = Document::new();
        let walls = doc.add_layer(Layer::new("Walls"));
        let p: Vec<EntityId> = (0..5)
            .map(|k| doc.add_point(v(k as f64 * 10.0, 0.0)))
            .collect();
        let hidden = doc.add_line(p[0], p[1]).unwrap();
        doc.set_entity_layer(hidden, walls).unwrap();
        let shown = doc.add_line(p[1], p[2]).unwrap();
        let other = doc.add_line(p[3], p[4]).unwrap();
        let mut layer = doc.layer(walls).unwrap().clone();
        layer.visible = false;
        doc.set_layer(walls, layer);
        let mut index = SceneIndex::build(&doc);
        let check = |index: &mut SceneIndex, doc: &Document, what: &str| {
            index.update(doc);
            let fresh = SceneIndex::build(doc);
            assert_eq!(index.shapes, fresh.shapes, "{what}");
            assert_eq!(index.kinds, fresh.kinds, "{what}");
            assert_eq!(index.roles, fresh.roles, "{what}");
        };
        assert!(index.shape(p[0]).is_none() && index.shape(p[1]).is_some());
        // The last shown line on p1 deleted: p1 is hidden-only now.
        doc.delete([shown]);
        check(&mut index, &doc, "shared point's shown line deleted");
        assert!(index.shape(p[1]).is_none());
        // A shown line drawn from it brings it back (the deleted line took p2 with it).
        let q = doc.add_point(v(10.0, 10.0));
        doc.add_line(p[1], q).unwrap();
        check(&mut index, &doc, "shown line from a hidden-only point");
        assert!(index.shape(p[1]).is_some());
        // A shown line moved onto the hidden layer.
        doc.set_entity_layer(other, walls).unwrap();
        check(&mut index, &doc, "shown line hidden");
        assert!(index.shape(p[3]).is_none());
        // A hidden line deleted (with p0, which nothing else uses).
        doc.delete([hidden]);
        check(&mut index, &doc, "hidden line deleted");
        assert!(!doc.contains(p[0]));
        assert_eq!(index.role(p[1]), Some(PointRole::Endpoint));
        // A line moved back onto a shown layer.
        doc.set_entity_layer(other, drift_core::LayerId::DEFAULT)
            .unwrap();
        check(&mut index, &doc, "hidden line shown");
        assert_eq!(index.role(p[3]), Some(PointRole::Endpoint));
    }

    #[test]
    fn roles_and_picking_prefer_points() {
        let mut doc = Document::new();
        let a = doc.add_point(v(0.0, 0.0));
        let b = doc.add_point(v(10.0, 0.0));
        let line = doc.add_line(a, b).unwrap();
        let c = doc.add_point(v(5.0, 5.0));
        let circle = doc.add_circle(c, 2.0).unwrap();
        let lone = doc.add_point(v(20.0, 20.0));
        let index = SceneIndex::build(&doc);

        assert_eq!(index.role(a), Some(PointRole::Endpoint));
        assert_eq!(index.role(c), Some(PointRole::Center));
        assert_eq!(index.role(lone), Some(PointRole::Standalone));

        // Near the line's end: the end point wins over the line.
        assert_eq!(index.pick(v(0.3, 0.2), 1.0, |_| true), Some(a));
        // Mid-line: the line.
        assert_eq!(index.pick(v(5.0, 0.4), 1.0, |_| true), Some(line));
        // On the circle.
        assert_eq!(index.pick(v(5.0, 7.1), 0.5, |_| true), Some(circle));
        // Midpoints are pickable separately.
        assert_eq!(index.pick_midpoint(v(5.2, 0.3), 1.0, |_| true), Some(line));
        assert_eq!(index.pick_midpoint(v(2.0, 0.0), 1.0, |_| true), None);
        // Excluded candidates are skipped.
        assert_eq!(index.pick(v(0.3, 0.2), 1.0, |id| id != a), Some(line));
        assert_eq!(index.pick(v(50.0, 50.0), 1.0, |_| true), None);
    }

    #[test]
    fn rebuilds_only_on_change() {
        let mut doc = Document::new();
        let p = doc.add_point(v(1.0, 1.0));
        let mut index = SceneIndex::build(&doc);
        assert_eq!(index.pick(v(1.0, 1.0), 0.1, |_| true), Some(p));
        doc.set_point(p, v(5.0, 5.0)).unwrap();
        index.update(&doc);
        assert_eq!(index.pick(v(1.0, 1.0), 0.1, |_| true), None);
        assert_eq!(index.pick(v(5.0, 5.0), 0.1, |_| true), Some(p));
    }

    #[test]
    fn moves_in_a_transaction_are_found_before_the_rebuild() {
        let mut doc = Document::new();
        let p = doc.add_point(v(1.0, 1.0));
        let q = doc.add_point(v(-3.0, -3.0));
        let mut index = SceneIndex::build(&doc);
        doc.begin();
        doc.set_point(p, v(5.0, 5.0)).unwrap();
        index.update_moved(&doc, [p]);
        index.update(&doc);
        assert!(!index.moved.is_empty(), "no rebuild while the drag goes on");
        assert_eq!(index.pick(v(1.0, 1.0), 0.1, |_| true), None);
        assert_eq!(index.pick(v(5.0, 5.0), 0.1, |_| true), Some(p));
        assert_eq!(index.pick(v(-3.0, -3.0), 0.1, |_| true), Some(q));
        // A change the index finds itself (not told of) waits too, an addition included.
        doc.set_point(q, v(-8.0, -8.0)).unwrap();
        index.update(&doc);
        assert!(index.moved.contains(&q));
        assert_eq!(index.pick(v(-8.0, -8.0), 0.1, |_| true), Some(q));
        let r = doc.add_point(v(30.0, 30.0));
        index.update(&doc);
        assert!(
            index.moved.contains(&r),
            "an addition waits outside the tree too"
        );
        assert_eq!(index.pick(v(30.0, 30.0), 0.1, |_| true), Some(r));
        assert_eq!(index.pick(v(5.0, 5.0), 0.1, |_| true), Some(p));
        doc.set_point(p, v(6.0, 6.0)).unwrap();
        index.update_moved(&doc, [p]);
        doc.commit("move");
        index.update(&doc);
        // A few changes go on waiting after the transaction (the tree is rebuilt once
        // there are many).
        assert!(index.moved.contains(&p));
        assert_eq!(index.pick(v(6.0, 6.0), 0.1, |_| true), Some(p));
        assert_eq!(index.pick(v(1.0, 1.0), 0.1, |_| true), None);
    }

    /// A drag of most of a big drawing doesn't leave every search testing all it moved one
    /// by one (#253): the tree is rebuilt once many shapes wait outside it, mid-drag too.
    #[test]
    fn a_drag_of_many_shapes_puts_them_back_in_the_tree() {
        let mut doc = Document::new();
        let points: Vec<EntityId> = (0..2000).map(|k| doc.add_point(v(k as f64, 0.0))).collect();
        let mut index = SceneIndex::build(&doc);
        doc.begin();
        // A few hundred moved wait outside the tree: rebuilding it every frame for them
        // would cost more than searching them.
        for &p in &points[..200] {
            let at = doc.point(p).unwrap();
            doc.set_point(p, at + v(0.0, 50.0)).unwrap();
        }
        index.update_moved(&doc, points[..200].iter().copied());
        index.rebuild_if_many_moved(&doc);
        assert_eq!(index.moved.len(), 200, "rebuilt for a few");
        assert_eq!(index.pick(v(7.0, 50.0), 0.1, |_| true), Some(points[7]));
        for &p in &points[..200] {
            let at = doc.point(p).unwrap();
            doc.set_point(p, at - v(0.0, 50.0)).unwrap();
        }
        for &p in &points {
            let at = doc.point(p).unwrap();
            doc.set_point(p, at + v(0.0, 50.0)).unwrap();
        }
        index.update_moved(&doc, points.iter().copied());
        index.rebuild_if_many_moved(&doc);
        assert!(
            index.moved.is_empty(),
            "{} left out of the tree",
            index.moved.len()
        );
        assert_eq!(index.pick(v(7.0, 50.0), 0.1, |_| true), Some(points[7]));
        assert_eq!(index.pick(v(7.0, 0.0), 0.1, |_| true), None);
        // Found by an update as well (what the canvas runs every frame).
        for &p in &points {
            let at = doc.point(p).unwrap();
            doc.set_point(p, at + v(0.0, 50.0)).unwrap();
        }
        index.update(&doc);
        assert!(
            index.moved.is_empty(),
            "{} left out of the tree",
            index.moved.len()
        );
        assert_eq!(index.pick(v(7.0, 100.0), 0.1, |_| true), Some(points[7]));
        doc.commit("Move");
    }

    /// Searches find the shapes waiting outside the tree in their own tree once there are
    /// many (#253), with the same answer, in the same order, as testing each of them: frame
    /// after frame of a drag (each frame's moves making that tree again), and after the
    /// drag's commit. The answer's set is what a fresh build finds.
    #[test]
    fn many_moved_shapes_are_found_as_one_by_one() {
        let mut seed = 11u64;
        let mut rnd = move || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 11) as f64 / (1u64 << 53) as f64
        };
        let mut doc = Document::new();
        let mut lines = Vec::new();
        for _ in 0..1500 {
            let a = v(rnd() * 1000.0, rnd() * 1000.0);
            let b = a + v(rnd() * 120.0 - 60.0, rnd() * 120.0 - 60.0);
            let (a, b) = (doc.add_point(a), doc.add_point(b));
            lines.push((doc.add_line(a, b).unwrap(), a, b));
        }
        let mut index = SceneIndex::build(&doc);
        // What testing each moved shape gives: the tree's answer without them, then each of
        // them that meets `rect`, in id order.
        let one_by_one = |index: &SceneIndex, rect: Bounds| -> Vec<EntityId> {
            let envelope = AABB::from_corners(rect.min.to_array(), rect.max.to_array());
            index
                .tree
                .locate_in_envelope_intersecting(envelope)
                .map(|e| e.id)
                .filter(|id| !index.moved.contains(id))
                .chain(index.moved.iter().copied().filter(|id| {
                    index
                        .shapes
                        .get(id)
                        .is_some_and(|s| super::envelope(s).intersects(&envelope))
                }))
                .collect()
        };
        let mut rects: Vec<Bounds> = (0..200)
            .map(|_| {
                let min = v(rnd() * 1100.0 - 50.0, rnd() * 1100.0 - 50.0);
                Bounds {
                    min,
                    max: min + v(rnd() * 80.0, rnd() * 80.0),
                }
            })
            .collect();
        // A point on a moved line's end, exactly: boxes that only touch are found too.
        let corner = doc.point(lines[3].1).unwrap();
        rects.push(Bounds {
            min: corner + v(0.0, 25.0),
            max: corner + v(10.0, 30.0),
        });
        let check = |index: &SceneIndex, what: &str| {
            for (k, rect) in rects.iter().enumerate() {
                let got: Vec<EntityId> = index.query(*rect).collect();
                assert_eq!(got, one_by_one(index, *rect), "{what}, box {k}");
            }
        };
        doc.begin();
        // 150 lines (with their 300 ends) dragged up over four frames: more than are tested
        // one by one, fewer than a drag rebuilds the tree for.
        let dragged = &lines[..150];
        for frame in 1..=4 {
            for &(_, a, b) in dragged {
                for p in [a, b] {
                    let at = doc.point(p).unwrap();
                    doc.set_point(p, at + v(0.0, 25.0 / 4.0)).unwrap();
                }
            }
            index.update_moved(&doc, dragged.iter().flat_map(|&(l, a, b)| [l, a, b]));
            index.rebuild_if_many_moved(&doc);
            assert!(
                index.moved.len() >= MOVED_TREE_FROM,
                "frame {frame}: {} wait outside the tree",
                index.moved.len()
            );
            check(&index, &format!("frame {frame}"));
        }
        assert!(
            index
                .query(rects[rects.len() - 1])
                .any(|id| id == lines[3].0),
            "the moved line found where it is now"
        );
        doc.commit("Move");
        index.update(&doc);
        check(&index, "after the commit");
        // A move of 30 lines (90 entities) committed: they wait outside the tree after it.
        doc.begin();
        for &(_, a, b) in &lines[500..530] {
            for p in [a, b] {
                let at = doc.point(p).unwrap();
                doc.set_point(p, at + v(15.0, -5.0)).unwrap();
            }
        }
        doc.commit("Move");
        index.update(&doc);
        assert!(
            (MOVED_TREE_FROM..index.moved_limit()).contains(&index.moved.len()),
            "{} wait outside the tree",
            index.moved.len()
        );
        check(&index, "after a smaller move");
        let fresh = SceneIndex::build(&doc);
        for rect in &rects {
            let mut got: Vec<EntityId> = index.query(*rect).collect();
            let mut want: Vec<EntityId> = fresh.query(*rect).collect();
            got.sort_unstable();
            want.sort_unstable();
            assert_eq!(got, want);
        }
    }

    #[test]
    fn box_selection_skips_end_points() {
        let mut doc = Document::new();
        let a = doc.add_point(v(0.0, 0.0));
        let b = doc.add_point(v(10.0, 0.0));
        let line = doc.add_line(a, b).unwrap();
        let lone = doc.add_point(v(2.0, 1.0));
        let index = SceneIndex::build(&doc);
        let all = Bounds {
            min: v(-1.0, -1.0),
            max: v(11.0, 2.0),
        };
        assert_eq!(index.select_in_rect(&all, false), vec![line, lone]);
        let part = Bounds {
            min: v(-1.0, -1.0),
            max: v(5.0, 2.0),
        };
        assert_eq!(index.select_in_rect(&part, false), vec![lone]);
        assert_eq!(index.select_in_rect(&part, true), vec![line, lone]);
    }

    #[test]
    fn shapes_out_to_infinity_or_nan_still_index() {
        // Bulk loading sorts by envelope centres: one from -inf to inf, or with NaN in it,
        // has no order. Enough entries that the tree is split.
        let (inf, nan) = (f64::INFINITY, f64::NAN);
        let shapes: Vec<Shape> = (0..40)
            .map(|k| {
                let y = f64::from(k);
                match k % 4 {
                    0 => Shape::Line {
                        a: v(-inf, y),
                        b: v(inf, y),
                    },
                    1 => Shape::Line {
                        a: v(nan, y),
                        b: v(0.0, nan),
                    },
                    2 => Shape::Circle {
                        center: v(1e308, y),
                        radius: 1e308,
                    },
                    _ => Shape::Line {
                        a: v(0.0, y),
                        b: v(10.0, y),
                    },
                }
            })
            .collect();
        let entries: Vec<Entry> = shapes
            .iter()
            .enumerate()
            .map(|(i, s)| Entry {
                id: EntityId(i as u32),
                envelope: envelope(s),
            })
            .collect();
        let tree = RTree::bulk_load(entries);
        // The ordinary lines are still found where they are.
        let near = AABB::from_corners([1.0, 2.5], [2.0, 3.5]);
        assert!(
            tree.locate_in_envelope_intersecting(near)
                .any(|e| e.id == EntityId(3))
        );
    }

    /// What a drag carries by one offset is found as a fresh build finds it: frame after
    /// frame without the main tree being made again, with shapes that didn't go by the offset
    /// and other moved shapes mixed in, a frame put back, and the drag's end.
    #[test]
    fn carried_shapes_are_found_as_a_fresh_build_finds_them() {
        let mut seed = 17u64;
        let mut rnd = move || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 11) as f64 / (1u64 << 53) as f64
        };
        let mut doc = Document::new();
        // (Far from the origin, as an imported drawing can be: rounding is bigger there.)
        let far = v(2.0e6, -3.0e6);
        let mut parts: Vec<Vec<EntityId>> = Vec::new();
        for k in 0..1200 {
            let at = far + v(rnd() * 1000.0, rnd() * 1000.0);
            let a = doc.add_point(at);
            let ids = if k % 4 == 0 {
                let r = 5.0 + rnd() * 40.0;
                let t0 = rnd() * 6.0;
                let t1 = t0 + 0.5 + rnd() * 4.0;
                let s = doc.add_point(at + r * v(t0.cos(), t0.sin()));
                let e = doc.add_point(at + r * v(t1.cos(), t1.sin()));
                vec![a, s, e, doc.add_arc(a, s, e).unwrap()]
            } else {
                let b = doc.add_point(at + v(rnd() * 120.0 - 60.0, rnd() * 120.0 - 60.0));
                vec![a, b, doc.add_line(a, b).unwrap()]
            };
            parts.push(ids);
        }
        let mut index = SceneIndex::build(&doc);
        let mut rects: Vec<Bounds> = (0..300)
            .map(|_| {
                let min = far + v(rnd() * 1400.0 - 200.0, rnd() * 1400.0 - 200.0);
                Bounds {
                    min,
                    max: min + v(rnd() * 90.0, rnd() * 90.0),
                }
            })
            .collect();
        rects.push(Bounds {
            min: far - v(1.0e4, 1.0e4),
            max: far + v(1.0e4, 1.0e4),
        });
        let check = |index: &SceneIndex, doc: &Document, what: &str| {
            let fresh = SceneIndex::build(doc);
            for (k, rect) in rects.iter().enumerate() {
                let got: Vec<EntityId> = index.query(*rect).collect();
                let mut sorted = got.clone();
                sorted.sort_unstable();
                sorted.dedup();
                assert_eq!(sorted.len(), got.len(), "{what}, box {k}: found twice");
                let mut want: Vec<EntityId> = fresh.query(*rect).collect();
                want.sort_unstable();
                assert_eq!(sorted, want, "{what}, box {k}");
            }
            for (id, shape) in &fresh.shapes {
                assert_eq!(index.shape(*id), Some(shape), "{what}: shape of {id:?}");
            }
        };
        // Three in four parts carried; their points as a drag writes them, from where it
        // found them plus the offset, arcs then normalised.
        let carried: Vec<EntityId> = parts
            .iter()
            .enumerate()
            .filter(|(k, _)| k % 4 != 3)
            .flat_map(|(_, ids)| ids.iter().copied())
            .collect();
        let points: Vec<(EntityId, DVec2)> = carried
            .iter()
            .filter_map(|&id| Some((id, doc.point(id).ok()?)))
            .collect();
        let moved: BTreeSet<EntityId> = points.iter().map(|(id, _)| *id).collect();
        let others: Vec<EntityId> = parts
            .iter()
            .enumerate()
            .filter(|(k, _)| k % 4 == 3)
            .flat_map(|(_, ids)| ids.iter().copied())
            .collect();
        let go = |doc: &mut Document, index: &mut SceneIndex, to: DVec2| {
            for &(id, p) in &points {
                doc.set_point(id, p + to).unwrap();
            }
            doc.normalize_arcs_using(&moved);
            index.update_carried(doc, &carried, to);
            index.rebuild_if_many_moved(doc);
        };
        doc.begin();
        let mut tree_made = None;
        let offsets = [
            v(3.3, 1.7),
            v(41.0, -12.5),
            v(140.25, 77.0),
            v(-300.1, 410.9),
            v(0.1, 0.0),
        ];
        for (frame, &to) in offsets.iter().enumerate() {
            go(&mut doc, &mut index, to);
            let c = index.carried.as_ref().expect("carried");
            // (A quarter isn't carried: searches look in a tree of those, not the main one.)
            assert!(
                c.rest.is_some(),
                "frame {frame}: the rest in a tree of its own"
            );
            let tree = (&c.tree as *const RTree<Entry>, c.shift_from);
            assert_eq!(
                *tree_made.get_or_insert(tree),
                tree,
                "frame {frame}: tree made again"
            );
            assert!(
                index.moved.is_empty(),
                "frame {frame}: {} off the offset",
                index.moved.len()
            );
            check(&index, &doc, &format!("frame {frame}"));
        }
        // Some others moved as a drag's follow-ups move them, and one carried line's end
        // moved off the offset: both found where they are now.
        for &id in others.iter().step_by(7) {
            if let Ok(p) = doc.point(id) {
                doc.set_point(id, p + v(9.0, -4.0)).unwrap();
            }
        }
        index.update_moved_with_curves(&doc, others.iter().copied());
        let line = parts[1].clone();
        let p = doc.point(line[1]).unwrap();
        doc.set_point(line[1], p + v(250.0, 0.0)).unwrap();
        index.update_moved(&doc, line.iter().copied());
        index.rebuild_if_many_moved(&doc);
        check(&index, &doc, "with others moved");
        // The next frame carries that line's end back onto the offset; then a refused frame
        // puts the last one back (a smaller offset than the tree's).
        go(&mut doc, &mut index, v(22.0, 5.0));
        check(&index, &doc, "the next frame");
        go(&mut doc, &mut index, v(0.1, 0.0));
        check(&index, &doc, "put back");
        assert!(index.carried.is_some(), "still carried");
        // A carried line put on a hidden layer mid-drag (its ends, which only it uses, are
        // then left out too), then shown again: what each frame makes of the carried shapes
        // follows the drawing's make-up.
        let hidden = doc.add_layer(drift_core::Layer {
            visible: false,
            ..drift_core::Layer::new("Hidden")
        });
        let line = parts[2][2];
        doc.set_entity_layer(line, hidden).unwrap();
        index.update(&doc);
        go(&mut doc, &mut index, v(17.0, -3.5));
        check(&index, &doc, "a carried line hidden");
        assert!(index.shape(line).is_none(), "the hidden line left out");
        doc.set_entity_layer(line, drift_core::LayerId::DEFAULT)
            .unwrap();
        index.update(&doc);
        go(&mut doc, &mut index, v(-8.25, 12.0));
        check(&index, &doc, "shown again");
        // A carried line put on another carried part's point (the same entities, so the
        // index keeps its trees): its shape reads that point from then on.
        let (line, a) = (parts[5][2], parts[5][0]);
        doc.set_entity_kind(line, EntityKind::Line { a, b: parts[6][1] })
            .unwrap();
        index.update(&doc);
        assert!(
            index.carried.is_some(),
            "still carried after the line changed"
        );
        go(&mut doc, &mut index, v(-8.0, 12.5));
        check(&index, &doc, "a line on another point");
        doc.commit("Move");
        index.update(&doc);
        assert!(index.carried.is_none(), "back in the tree after the drag");
        check(&index, &doc, "after the commit");
    }

    /// Every search and shape as a fresh build gives them.
    fn as_fresh(index: &SceneIndex, doc: &Document, what: &str) {
        let fresh = SceneIndex::build(doc);
        let sorted = |i: &SceneIndex, b: Bounds| {
            let mut ids: Vec<EntityId> = i.query(b).collect();
            ids.sort_unstable();
            ids
        };
        for x in -2..50 {
            for y in -2..120 {
                let min = v(x as f64 * 100.0, y as f64 * 10.0);
                let b = Bounds {
                    min,
                    max: min + v(99.0, 9.0),
                };
                assert_eq!(sorted(index, b), sorted(&fresh, b), "{what}: box at {min}");
            }
        }
        assert_eq!(index.shapes.len(), fresh.shapes.len(), "{what}: shapes");
        for (id, shape) in &fresh.shapes {
            assert_eq!(index.shape(*id), Some(shape), "{what}: shape of {id:?}");
        }
    }

    /// Other ids carried in the same transaction (a second move, or the first's ids changed
    /// by a delete): those carried before are found where they are now, not where the main
    /// tree last had them (#739's review).
    #[test]
    fn ids_carried_before_others_are_found_where_they_are() {
        let mut doc = Document::new();
        let parts: Vec<[EntityId; 3]> = (0..400)
            .map(|k| {
                let a = doc.add_point(v(k as f64 * 10.0, 0.0));
                let b = doc.add_point(v(k as f64 * 10.0 + 5.0, 3.0));
                [a, b, doc.add_line(a, b).unwrap()]
            })
            .collect();
        let mut index = SceneIndex::build(&doc);
        doc.begin();
        let mv = |doc: &mut Document, index: &mut SceneIndex, n: std::ops::Range<usize>, to| {
            let ids: Vec<EntityId> = parts[n].iter().flatten().copied().collect();
            let start: Vec<(EntityId, DVec2)> = (ids.iter())
                .filter_map(|&id| Some((id, doc.point(id).ok()? - index_shift(index, &ids))))
                .collect();
            doc.move_points(&start, to);
            index.update_carried(doc, &ids, to);
            index.rebuild_if_many_moved(doc);
        };
        mv(&mut doc, &mut index, 0..200, v(0.0, 500.0));
        mv(&mut doc, &mut index, 0..200, v(0.0, 1000.0));
        as_fresh(&index, &doc, "the first move");
        mv(&mut doc, &mut index, 300..303, v(0.0, 700.0));
        as_fresh(&index, &doc, "a second move");
        index.update(&doc);
        as_fresh(&index, &doc, "a second move, updated");
        doc.commit("Move");
        index.update(&doc);
        as_fresh(&index, &doc, "after the commit");
    }

    /// A follow-up's `update_moved` (walls or offsets following a drag) after a change of
    /// make-up the index hasn't seen: it leaves the change for `update` too, which then sees
    /// it, and the drag goes on keeping its recipe (#740).
    #[test]
    fn moves_after_an_unseen_change_leave_it_to_update() {
        let mut doc = Document::new();
        let hidden = doc.add_layer(drift_core::Layer {
            visible: false,
            ..drift_core::Layer::new("Hidden")
        });
        let [p, q, r, s] =
            [v(0.0, 0.0), v(10.0, 0.0), v(0.0, 10.0), v(-10.0, -10.0)].map(|at| doc.add_point(at));
        let h = doc.add_line(p, s).unwrap();
        doc.set_entity_layer(h, hidden).unwrap();
        let l = doc.add_line(p, q).unwrap();
        let mut index = SceneIndex::build(&doc);
        let ids = vec![p, q, r, l];
        let start: Vec<(EntityId, DVec2)> = [p, q, r].map(|i| (i, doc.point(i).unwrap())).to_vec();
        doc.begin();
        let go = |doc: &mut Document, index: &mut SceneIndex, to: DVec2| {
            doc.move_points(&start, to);
            index.update_carried(doc, &ids, to);
            index.rebuild_if_many_moved(doc);
        };
        go(&mut doc, &mut index, v(1.0, 1.0));
        index.update(&doc);
        // (p is then used only by the hidden line, so it leaves the index.)
        doc.set_entity_kind(l, EntityKind::Line { a: r, b: q })
            .unwrap();
        index.update_moved(&doc, [l]);
        assert!(!index.is_current(&doc), "the re-point left for update");
        index.update(&doc);
        as_fresh(&index, &doc, "the re-point, updated");
        for f in 2..6 {
            go(&mut doc, &mut index, v(f as f64, 1.0));
            index.update_moved(&doc, [q]);
            assert!(index.is_current(&doc), "frame {f}");
            assert!(
                index.carried.as_ref().is_some_and(|c| c.make_up.is_some()),
                "frame {f}: the recipe kept"
            );
            as_fresh(&index, &doc, &format!("frame {f}"));
        }
    }

    /// How far `ids` are carried now (none if they aren't).
    fn index_shift(index: &SceneIndex, ids: &[EntityId]) -> DVec2 {
        (index.carried.as_ref())
            .filter(|c| c.ids == ids)
            .map_or(DVec2::ZERO, |c| c.shift_from + c.shift)
    }

    /// A drag frame after a change of the drawing's make-up the index hasn't seen yet (a line
    /// re-pointed, a point deleted): it leaves the index for `update`, and the frames after
    /// it make each carried shape again (#739's review).
    #[test]
    fn a_frame_before_update_leaves_the_make_up_to_it() {
        let mut doc = Document::new();
        let hidden = doc.add_layer(drift_core::Layer {
            visible: false,
            ..drift_core::Layer::new("Hidden")
        });
        let [p, q, r, s, t] = [
            v(0.0, 0.0),
            v(10.0, 0.0),
            v(0.0, 10.0),
            v(-10.0, -10.0),
            v(30.0, 30.0),
        ]
        .map(|at| doc.add_point(at));
        let h = doc.add_line(p, s).unwrap();
        doc.set_entity_layer(h, hidden).unwrap();
        let l = doc.add_line(p, q).unwrap();
        let mut index = SceneIndex::build(&doc);
        let ids = vec![p, q, r, t, l];
        let start: Vec<(EntityId, DVec2)> = [p, q, r].map(|i| (i, doc.point(i).unwrap())).to_vec();
        doc.begin();
        let go = |doc: &mut Document, index: &mut SceneIndex, to: DVec2| {
            doc.move_points(&start, to);
            index.update_carried(doc, &ids, to);
            index.rebuild_if_many_moved(doc);
        };
        go(&mut doc, &mut index, v(1.0, 1.0));
        assert!(index.is_current(&doc), "a frame of only moves");
        as_fresh(&index, &doc, "frame 1");
        // (p is then used only by the hidden line, so it leaves the index.)
        doc.set_entity_kind(l, EntityKind::Line { a: r, b: q })
            .unwrap();
        doc.delete([t]);
        go(&mut doc, &mut index, v(2.0, 1.0));
        assert!(!index.is_current(&doc), "the change left for update");
        index.update(&doc);
        assert!(index.carried.is_some(), "still carried");
        as_fresh(&index, &doc, "frame 2, updated");
        go(&mut doc, &mut index, v(3.0, 1.0));
        assert!(index.is_current(&doc), "frame 3");
        as_fresh(&index, &doc, "frame 3");
    }
}
