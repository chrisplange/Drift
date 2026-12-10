//! Openings in the editor: placing doors, windows and cased openings in walls, keeping their
//! symbols generated as their walls change ([`Editor::follow_openings`], run with the walls'
//! regeneration), picking, sliding along the wall, flipping, sizing, and what happens to
//! them when their wall is split, joined, exploded or deleted.
//!
//! The cut is the walls' generator's (`drift_geom::walls::openings`); the record is
//! `drift_core::Opening`; the symbols are the library's hosted families
//! (`library::hosted`), in the sizes of the drawing's size set (`library::sizes`). See
//! `docs/walls-design.md` §6.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use drift_core::{
    Appearance, Constraint, DVec2, EntityId, EntityKind, Hand, Kind, LayerId, Opening, OpeningAt,
    OpeningId, Part, SegEnd, Shape, Station, Symbol, WallFace, WallId,
};
use drift_geom::walls::{Frame, Seg};

use crate::editor::{EditError, Editor};

/// Which of a picked opening's canvas dimensions: its width, or its offset from the nearer
/// corner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpeningDim {
    Width,
    Offset,
}
use crate::library::{hosted, sizes};

/// How far an opening keeps from the corners either side (mm): a jamb on a corner would make
/// a sliver of face.
pub const CLEARANCE: f64 = 1.0;

/// The Opening tool bar's settings, kept for the next drawing too.
#[derive(Clone, Debug, PartialEq)]
pub struct OpeningSettings {
    /// The family placed (`door.single`).
    pub family: String,
    /// The type picked from the size set (its name), if one was.
    pub type_name: String,
    /// The cut, the leaf and the height (mm): 0 until set (then the set's usual size).
    pub width: f64,
    pub leaf: f64,
    pub height: f64,
    pub hand: Hand,
    pub facing: WallFace,
}

impl Default for OpeningSettings {
    fn default() -> Self {
        Self {
            family: "door.single".into(),
            type_name: String::new(),
            width: 0.0,
            leaf: 0.0,
            height: 0.0,
            hand: Hand::Left,
            facing: WallFace::Right,
        }
    }
}

/// Which of an opening's two flips a canvas arrow does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flip {
    /// The hinge to the other jamb.
    Hand,
    /// The swing to the other face.
    Facing,
}

/// A segment of a wall and where its faces lie, for an opening on it.
#[derive(Clone, Copy, Debug)]
pub struct Host {
    pub seg: Seg,
    pub offsets: (f64, f64),
    pub thickness: f64,
}

/// An opening's first jamb `u0`, kept in the room `(a, b)` an opening `width` wide has. The
/// room is at least `width` long, but `b - width` can still land a hair below `a` by
/// round-off (room exactly its width, #297): then the jamb goes at `a`, never a panic.
fn first_jamb_in(u0: f64, (a, b): (f64, f64), width: f64) -> f64 {
    u0.clamp(a, (b - width).max(a))
}

/// An opening sliding along its wall, as it was when the slide began.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Slide {
    pub(crate) opening: OpeningId,
    /// Its first jamb along its segment.
    u0: f64,
    /// The middle of its span, on the centreline.
    at: DVec2,
}

impl Editor {
    // ----- The tool bar's settings ------------------------------------------------------------

    /// The size set the drawing uses.
    pub fn size_set(&self) -> &'static sizes::SizeSet {
        sizes::for_doc(&self.doc)
    }

    /// The type placed now: the tool bar's, else the set's usual one for the family (a
    /// door's 3′0″ or 900 mm leaf; a window or opening's nearest to 3′0″ by 4′0″).
    pub fn opening_type_now(&self) -> sizes::SizeRow {
        let s = &self.prefs.opening;
        let set = self.size_set();
        if s.width > 0.0 {
            return sizes::SizeRow {
                family: hosted::family(&s.family).map_or("door.single", |f| f.id),
                name: s.type_name.clone(),
                leaf: (if s.leaf > 0.0 { s.leaf } else { s.width }, s.height),
                opening: (s.width, s.height),
            };
        }
        let usual = |r: &&sizes::SizeRow| {
            let (w, h) = r.leaf;
            ((w - 900.0).abs() + 0.1 * (h - 1200.0).abs()).round() as i64
        };
        set.rows_of(&s.family)
            .min_by_key(usual)
            .or_else(|| set.doors.first())
            .cloned()
            .unwrap_or(sizes::SizeRow {
                family: "door.single",
                name: String::new(),
                leaf: (900.0, 2040.0),
                opening: (970.0, 2075.0),
            })
    }

    /// Pick a type from the size set for the tool bar.
    pub fn set_opening_type(&mut self, row: &sizes::SizeRow) {
        self.prefs.opening.family = row.family.to_owned();
        self.prefs.opening.type_name = row.name.clone();
        self.prefs.opening.width = row.opening.0;
        self.prefs.opening.leaf = row.leaf.0;
        self.prefs.opening.height = row.opening.1;
    }

    /// Pick a family for the tool bar: its usual type.
    pub fn set_opening_family(&mut self, family: &str) {
        self.prefs.opening.family = family.to_owned();
        self.prefs.opening.width = 0.0;
        let row = self.opening_type_now();
        self.set_opening_type(&row);
    }

    // ----- Where openings are ---------------------------------------------------------------

    /// The segment an opening is on, and its wall's faces.
    pub fn opening_host(&self, w: WallId, seg: u16) -> Option<Host> {
        let wall = self.doc.wall(w)?;
        let (segs, ..) = drift_geom::walls::regen::centreline(&self.doc, wall).ok()?;
        Some(Host {
            seg: *segs.get(usize::from(seg))?,
            offsets: wall.offsets(),
            thickness: wall.thickness,
        })
    }

    /// Where an opening's jambs are along its segment.
    pub fn opening_span(&self, o: OpeningId) -> Option<(f64, f64)> {
        let op = self.doc.opening(o)?;
        let host = self.opening_host(op.wall, op.seg)?;
        Some(op.span_on(host.seg.length()))
    }

    /// An opening's symbol frame.
    pub fn opening_frame(&self, o: OpeningId) -> Option<Frame> {
        let op = self.doc.opening(o)?;
        let host = self.opening_host(op.wall, op.seg)?;
        Frame::of(
            &host.seg,
            host.offsets,
            op.span_on(host.seg.length()),
            op.hand,
            op.facing,
        )
    }

    /// An opening's symbol in the drawing: lines and arcs, with their look.
    pub fn opening_symbol(&self, op: &Opening, frame: &Frame) -> Vec<(Shape, Appearance)> {
        let Symbol::Library { family, .. } = &op.symbol else {
            return Vec::new();
        };
        let jamb = op.jamb_on(frame.width, frame.thickness);
        // The way the wall's cut runs at each jamb, in the frame: across a straight wall,
        // radial in a curved one (the frame's x axis is then the chord).
        let host = self.opening_host(op.wall, op.seg).map(|h| h.seg);
        let cut = |x: f64| {
            let Some(Seg::Arc { center, .. }) = host else {
                return DVec2::Y;
            };
            let Some(r) = (frame.point(DVec2::new(x, 0.0)) - center).try_normalize() else {
                return DVec2::Y;
            };
            let d = DVec2::new(r.dot(frame.x), r.dot(frame.y));
            if d.y < 0.0 { -d } else { d }
        };
        let cuts = [cut(0.0), cut(frame.width)];
        hosted::symbol_with_jambs(family, frame.width, op.leaf, frame.thickness, jamb, cuts)
            .into_iter()
            .filter_map(|(s, look)| Some((frame.shape(&s)?, look)))
            .collect()
    }

    /// Where along segment `seg` of wall `w` an opening `width` wide can go near `u` (along
    /// the centreline): the stretch between corners it would sit in, kept `CLEARANCE` clear
    /// of them. None if none is long enough.
    pub fn opening_room(
        &self,
        w: WallId,
        seg: u16,
        u: f64,
        width: f64,
        but: Option<OpeningId>,
    ) -> Option<(f64, f64)> {
        let spans = drift_geom::walls::free_spans(&self.doc, w, seg, but);
        spans
            .into_iter()
            .map(|(a, b)| (a + CLEARANCE, b - CLEARANCE))
            .filter(|(a, b)| b - a >= width)
            .min_by(|x, y| {
                let d = |(a, b): (f64, f64)| {
                    if u < a {
                        a - u
                    } else if u > b {
                        u - b
                    } else {
                        0.0
                    }
                };
                d(*x).total_cmp(&d(*y))
            })
    }

    /// Where an opening `width` wide centred on `u` goes: its first jamb, clamped into the
    /// room there is.
    pub fn opening_start_near(
        &self,
        w: WallId,
        seg: u16,
        u: f64,
        width: f64,
        but: Option<OpeningId>,
    ) -> Option<f64> {
        let (a, b) = self.opening_room(w, seg, u, width, but)?;
        Some(first_jamb_in(u - width / 2.0, (a, b), width))
    }

    // ----- Picking ------------------------------------------------------------------------

    /// What picking an opening selects: its symbol and its jambs.
    pub fn opening_pick_set(&self, o: OpeningId) -> BTreeSet<EntityId> {
        let owners = self.wall_owners();
        owners
            .of
            .iter()
            .filter(|(_, ow)| matches!(ow, drift_core::Owner::Opening(x, _) if *x == o))
            .map(|(id, _)| *id)
            .filter(|id| self.doc.get(*id).is_some_and(|e| !e.kind.is_point()))
            .collect()
    }

    /// The one opening a move of the selection moves: nothing else picked moves itself
    /// ([`movable_ids`](Self::movable_ids)), and that opening's wall isn't picked. Such a move
    /// slides it along its wall.
    pub fn opening_moved_alone(&self) -> Option<OpeningId> {
        if !self.doc.has_openings() || self.selection.is_empty() {
            return None;
        }
        let picks: Vec<EntityId> = self.selection.iter().copied().collect();
        let moved = self.movable_ids(&picks);
        match moved.slides[..] {
            [o] if moved.ids.is_empty() => Some(o),
            _ => None,
        }
    }

    /// Whether a move of the selection only slides openings picked without their walls:
    /// nothing else picked (curves, block copies, texts) moves. A nudge such openings can't
    /// take is refused for want of room along the wall, not for relations.
    pub fn moves_only_openings(&self) -> bool {
        if !self.doc.has_openings() || self.selection.is_empty() {
            return false;
        }
        let picks: Vec<EntityId> = self.selection.iter().copied().collect();
        let moved = self.movable_ids(&picks);
        !moved.slides.is_empty()
            && moved.ids.is_empty()
            && self.picked_instances().is_empty()
            && self.riders().is_empty()
    }

    /// Whether an opening is picked without its wall. Such an opening doesn't copy to the
    /// clipboard (its wall makes it), so a cut refuses it.
    pub fn openings_picked_alone(&self) -> bool {
        if !self.doc.has_openings() || self.selection.is_empty() {
            return false;
        }
        let picks: Vec<EntityId> = self.selection.iter().copied().collect();
        !self.movable_ids(&picks).slides.is_empty()
    }

    /// Slide an opening along its wall by as much of `delta` as runs along it (one undo
    /// step). Whether it moved.
    pub fn slide_opening_by(&mut self, o: OpeningId, delta: DVec2) -> bool {
        self.doc.begin();
        if !self.slide_opening_along(o, delta) {
            self.doc.rollback();
            self.sync();
            return false;
        }
        self.commit("Move opening")
    }

    /// Slide an opening along its wall by as much of `delta` as runs along it, inside the
    /// open transaction. Whether it moved.
    pub(crate) fn slide_opening_along(&mut self, o: OpeningId, delta: DVec2) -> bool {
        self.slide_openings(&self.slide_start(o).into_iter().collect::<Vec<_>>(), delta)
    }

    /// Where an opening is as a slide of it begins.
    pub(crate) fn slide_start(&self, o: OpeningId) -> Option<Slide> {
        let op = self.doc.opening(o)?;
        let host = self.opening_host(op.wall, op.seg)?;
        let (u0, u1) = self.opening_span(o)?;
        Some(Slide {
            opening: o,
            u0,
            at: host.seg.at((u0 + u1) / 2.0),
        })
    }

    /// Slide an opening to where a move by `offset` from where `slide` began takes it: as
    /// far along its segment as the offset runs (round an arc, as far round), kept in the
    /// room there is. Inside the open transaction; the walls are left to follow (see
    /// [`slide_openings`](Self::slide_openings)). Whether it moved.
    fn slide_moved(&mut self, slide: &Slide, offset: DVec2) -> bool {
        let o = slide.opening;
        let Some(op) = self.doc.opening(o).cloned() else {
            return false;
        };
        let Some(host) = self.opening_host(op.wall, op.seg) else {
            return false;
        };
        let to = Self::slide_to(&host, slide, &op, offset);
        let now = self.opening_span(o).map_or(slide.u0, |(u0, _)| u0);
        if (to - now).abs() <= drift_core::tolerance::NEAR {
            return false;
        }
        self.place_slid(o, to).is_some_and(|moved| moved)
    }

    /// Slide openings to where a move by `offset` from where their slides began takes
    /// them (see [`slide_moved`](Self::slide_moved)). Openings on one segment go leading
    /// one first, so one still in its old place never blocks another. Whether any moved.
    pub(crate) fn slide_openings(&mut self, slides: &[Slide], offset: DVec2) -> bool {
        let mut order: Vec<(Slide, (WallId, u16, f64))> = slides
            .iter()
            .filter_map(|s| Some((*s, self.slide_order(s, offset)?)))
            .collect();
        order.sort_by(|(_, x), (_, y)| (x.0, x.1).cmp(&(y.0, y.1)).then(x.2.total_cmp(&y.2)));
        // The walls follow once for them all, but before a slide on a segment one already
        // slid on: the room there is read off its cut faces. (A wall rebuild apiece made many
        // lone doors nudged together slow.)
        let mut pending: BTreeSet<(WallId, u16)> = BTreeSet::new();
        let mut slid = false;
        for (s, (wall, seg, _)) in &order {
            if pending.contains(&(*wall, *seg)) {
                self.follow_walls();
                pending.clear();
            }
            if self.slide_moved(s, offset) {
                slid = true;
                pending.insert((*wall, *seg));
            }
        }
        if !pending.is_empty() {
            self.follow_walls();
        }
        slid
    }

    /// Where along its segment (as it is now) an opening's start goes when a move by
    /// `offset` from where `slide` began takes it: its middle as near as can be to where it
    /// was moved to. (Taken from the point in the drawing, not from how far along it was:
    /// its segment's start may have moved too, a wall joined to one that moves.)
    fn slide_to(host: &Host, slide: &Slide, op: &Opening, offset: DVec2) -> f64 {
        host.seg.param(slide.at + offset) - op.width / 2.0
    }

    /// Where a slide comes in the order [`slide_openings`](Self::slide_openings) slides in:
    /// by its wall and segment, then the one furthest along the way it goes first.
    fn slide_order(&self, slide: &Slide, offset: DVec2) -> Option<(WallId, u16, f64)> {
        let op = self.doc.opening(slide.opening)?;
        let host = self.opening_host(op.wall, op.seg)?;
        let now = self
            .opening_span(slide.opening)
            .map_or(slide.u0, |(u0, _)| u0);
        let to = Self::slide_to(&host, slide, op, offset);
        Some((op.wall, op.seg, if to >= now { -now } else { now }))
    }

    /// Slide openings along their walls by as much of `delta` as runs along each, inside
    /// the open transaction (see [`slide_openings`](Self::slide_openings)). Whether any
    /// moved.
    pub(crate) fn slide_openings_by(&mut self, openings: &[OpeningId], delta: DVec2) -> bool {
        let slides: Vec<Slide> = openings
            .iter()
            .filter_map(|o| self.slide_start(*o))
            .collect();
        self.slide_openings(&slides, delta)
    }

    /// Copies of openings picked without their wall, inside the open transaction: each in
    /// its own wall, at the nearest place along its segment with room for it (a copy in
    /// place would sit on the original), as Revit copies a door along its host. Those with
    /// no room aren't copied, and a notice says so.
    pub(crate) fn duplicate_openings_in(&mut self, openings: &[OpeningId]) -> Vec<OpeningId> {
        let made: Vec<OpeningId> = openings
            .iter()
            .filter_map(|o| self.duplicate_opening(*o))
            .collect();
        let left = openings.len() - made.len();
        if left > 0 {
            self.out.notice = Some(if made.is_empty() {
                "No room in the wall for a copy".into()
            } else {
                let plural = if left == 1 { "" } else { "s" };
                format!(
                    "Copied {} opening{}; no room in the wall for {left} other{plural}",
                    made.len(),
                    if made.len() == 1 { "" } else { "s" }
                )
            });
        }
        made
    }

    /// A copy of an opening in its own wall, at the nearest place along its segment with
    /// room for it, inside the open transaction. None where there is no room.
    fn duplicate_opening(&mut self, o: OpeningId) -> Option<OpeningId> {
        let op = self.doc.opening(o).cloned()?;
        let host = self.opening_host(op.wall, op.seg)?;
        let (u0, u1) = self.opening_span(o)?;
        let start = self.opening_start_near(op.wall, op.seg, (u0 + u1) / 2.0, op.width, None)?;
        let mut copy = op.clone();
        copy.made = Default::default();
        copy.at = match op.at {
            OpeningAt::From {
                end: SegEnd::End, ..
            } => OpeningAt::From {
                end: SegEnd::End,
                offset: host.seg.length() - start - op.width,
                expr: None,
            },
            _ => OpeningAt::from_start(start),
        };
        self.doc.add_opening(copy).ok()
    }

    /// The opening an entity is part of (its symbol, or a jamb of its cut).
    pub fn opening_of(&self, id: EntityId) -> Option<OpeningId> {
        if !self.doc.has_openings() {
            return None;
        }
        self.wall_owners().opening(id)
    }

    /// The openings picked: those whose symbol and jambs are all in the selection.
    pub fn selected_openings(&self) -> BTreeSet<OpeningId> {
        self.openings_among(&self.selection)
    }

    /// The openings whose symbol and jambs are all among `ids`.
    pub(crate) fn openings_among(&self, ids: &BTreeSet<EntityId>) -> BTreeSet<OpeningId> {
        if !self.doc.has_openings() {
            return BTreeSet::new();
        }
        let owners = self.wall_owners();
        let candidates: BTreeSet<OpeningId> =
            ids.iter().filter_map(|id| owners.opening(*id)).collect();
        candidates
            .into_iter()
            .filter(|o| {
                let set = self.opening_pick_set(*o);
                !set.is_empty() && set.iter().all(|e| ids.contains(e))
            })
            .collect()
    }

    // ----- Keeping them generated -----------------------------------------------------------

    /// Write the symbols of openings on the segments in `on` (every opening when None),
    /// inside the open transaction. Openings whose wall is gone were removed with it (the
    /// notice says so).
    pub(crate) fn follow_openings(&mut self, on: Option<&BTreeSet<(WallId, u16)>>) {
        if !self.doc.in_transaction() {
            return;
        }
        if !self.doc.has_openings() {
            return;
        }
        let touched: BTreeSet<OpeningId> = self
            .doc
            .openings_touched_in_transaction()
            .into_iter()
            .collect();
        let todo: Vec<(OpeningId, Opening)> = self
            .doc
            .openings()
            .filter(|(id, o)| {
                touched.contains(id) || on.is_none_or(|s| s.contains(&(o.wall, o.seg)))
            })
            .map(|(id, o)| (id, o.clone()))
            .collect();
        let mut hosts: HashMap<(WallId, u16), Option<Host>> = HashMap::new();
        for (id, op) in todo {
            let host = *hosts
                .entry((op.wall, op.seg))
                .or_insert_with(|| self.opening_host(op.wall, op.seg));
            let items = match host.and_then(|h| {
                Frame::of(
                    &h.seg,
                    h.offsets,
                    op.span_on(h.seg.length()),
                    op.hand,
                    op.facing,
                )
            }) {
                Some(frame) => self.opening_symbol(&op, &frame),
                None => Vec::new(),
            };
            let layer = op
                .layer
                .or_else(|| self.doc.wall(op.wall).map(|w| w.layer))
                .unwrap_or(LayerId::DEFAULT);
            drift_geom::walls::write_symbol(&mut self.doc, id, &items, layer);
        }
    }

    /// Openings removed in the open transaction with their wall: say so.
    pub(crate) fn note_gone_openings(&mut self) {
        if !self.doc.in_transaction() || self.out.notice.is_some() {
            return;
        }
        let gone: Vec<OpeningId> = self
            .doc
            .openings_touched_in_transaction()
            .into_iter()
            .filter(|o| self.doc.opening(*o).is_none())
            .filter(|o| {
                // (Not exploded: its symbol would still be there.)
                self.doc.opening_before_transaction(*o).is_some_and(|b| {
                    self.doc.wall(b.wall).is_none()
                        && b.made.entities().all(|e| !self.doc.contains(e))
                })
            })
            .collect();
        if !gone.is_empty() && self.out.notice.is_none() {
            self.out.inform(match gone.len() {
                1 => format!("Opening {} went with its wall", gone[0]),
                n => format!("{n} openings went with their walls"),
            });
        }
    }

    /// Before walls are made again after their centrelines moved: an opening whose segment
    /// had one end moved (a wall stretched or turned about its other end) stays where it was,
    /// measured from the end that didn't move, unless a dimension measures it (that holds it
    /// from where it is measured). Worked out from where everything was when the edit began,
    /// so a drag's frames don't drift. A segment moved as a whole, an opening centred,
    /// resized or slid in this edit, or one with no room left there keeps its own measure.
    pub(crate) fn keep_openings_in_place(&mut self, on: Option<&BTreeSet<(WallId, u16)>>) {
        if !self.doc.in_transaction() || !self.doc.has_openings() {
            return;
        }
        let list: Vec<(OpeningId, Opening)> = self
            .doc
            .openings()
            .filter(|(_, o)| on.is_none_or(|s| s.contains(&(o.wall, o.seg))))
            .map(|(id, o)| (id, o.clone()))
            .collect();
        if list.is_empty() {
            return;
        }
        let dimensioned = self.dimensioned_openings();
        let tol = drift_core::tolerance::NEAR;
        for (id, op) in list {
            if dimensioned.contains(&id) || matches!(op.at, OpeningAt::Centred) {
                continue;
            }
            let Some(wall) = self.doc.wall(op.wall) else {
                continue;
            };
            let Ok((segs, points, closed)) = drift_geom::walls::regen::centreline(&self.doc, wall)
            else {
                continue;
            };
            let k = usize::from(op.seg);
            let (Some(&Seg::Line { a, b }), Some(&pa)) = (segs.get(k), points.get(k)) else {
                continue;
            };
            let Some(&pb) = points.get(k + 1).or(closed.then(|| &points[0])) else {
                continue;
            };
            let was = |p: EntityId| match self.doc.entity_before_transaction(p).map(|e| e.kind) {
                Some(drift_core::EntityKind::Point(v)) => Some(v),
                _ => None,
            };
            let (Some(a0), Some(b0)) = (was(pa), was(pb)) else {
                continue;
            };
            let fixed = match (a0.distance(a) > tol, b0.distance(b) > tol) {
                (false, true) => SegEnd::Start,
                (true, false) => SegEnd::End,
                _ => continue,
            };
            // Where it was along the segment when the edit began, from the end that stays.
            let before = self
                .doc
                .opening_before_transaction(id)
                .unwrap_or(op.clone());
            if before.wall != op.wall || before.seg != op.seg || before.width != op.width {
                continue;
            }
            let len0 = a0.distance(b0);
            let u0 = before.at.start_on(len0, before.width);
            let offset = match fixed {
                SegEnd::Start => u0,
                SegEnd::End => len0 - u0 - before.width,
            };
            if offset < 0.0 || offset + op.width + CLEARANCE > a.distance(b) {
                continue;
            }
            let mut kept = op.clone();
            kept.at = OpeningAt::From {
                end: fixed,
                offset,
                expr: None,
            };
            // (One something else moved in this edit, a slide, keeps where that put it. What
            // this keeps it at, from either end (which end stays can change within an edit),
            // comes out the same each time it runs, so that isn't it.)
            let kept_from = |end, offset| OpeningAt::From {
                end,
                offset,
                expr: None,
            };
            if op.at != before.at
                && op.at != kept_from(SegEnd::Start, u0)
                && op.at != kept_from(SegEnd::End, len0 - u0 - before.width)
            {
                continue;
            }
            if kept != op {
                let _ = self.doc.set_opening(id, kept);
            }
        }
    }

    /// The opening on centreline curve `curve` that cutting it between `from` and `to` (at
    /// one place, when they are the same) would run into: one whose span, kept `CLEARANCE`
    /// clear, reaches theirs. A split, trim or fillet there is refused, so an opening keeps
    /// its place in the drawing.
    pub(crate) fn opening_cut_by(
        &self,
        curve: EntityId,
        from: DVec2,
        to: DVec2,
    ) -> Option<OpeningId> {
        if !self.doc.has_openings() {
            return None;
        }
        let hit = self.build_at(curve)?;
        let wall = hit.centre()?;
        let crate::build::BuildHit::Wall { seg, .. } = hit else {
            return None;
        };
        let host = self.opening_host(wall, seg)?;
        let (a, b) = (host.seg.param(from), host.seg.param(to));
        let (u0, u1) = (a.min(b), a.max(b));
        let len = host.seg.length();
        self.doc
            .openings()
            .find(|(_, o)| {
                let (s0, s1) = o.span_on(len);
                o.wall == wall && o.seg == seg && u1 > s0 - CLEARANCE && u0 < s1 + CLEARANCE
            })
            .map(|(id, _)| id)
    }

    /// [`opening_cut_by`](Self::opening_cut_by) as an edit's refusal.
    pub(crate) fn refuse_opening_cut(
        &self,
        curve: EntityId,
        from: DVec2,
        to: DVec2,
    ) -> Result<(), EditError> {
        match self.opening_cut_by(curve, from, to) {
            Some(o) => Err(EditError::Invalid(format!(
                "that cuts through opening {o}: move or delete it first"
            ))),
            None => Ok(()),
        }
    }

    /// Openings a dimension measures: to a point or curve of its symbol, or to a corner of
    /// its jambs.
    fn dimensioned_openings(&self) -> BTreeSet<OpeningId> {
        let owners = self.wall_owners();
        let mut jambs: HashMap<EntityId, OpeningId> = HashMap::new();
        for (_, wall) in self.doc.walls() {
            for (k, e) in &wall.made.points {
                let ends: Vec<drift_core::EndKey> = match k {
                    drift_core::CornerKey::Pair(x, y) | drift_core::CornerKey::PairB(x, y) => {
                        vec![*x, *y]
                    }
                    drift_core::CornerKey::Own(x, _) | drift_core::CornerKey::Node(x) => vec![*x],
                    _ => Vec::new(),
                };
                for end in ends {
                    if let Station::Jamb(o, _) = end.at {
                        jambs.insert(*e, o);
                    }
                }
            }
        }
        self.doc
            .constraints()
            .filter(|(_, c)| c.is_dimension())
            .flat_map(|(_, c)| c.entities().collect::<Vec<_>>())
            .filter_map(|e| owners.opening(e).or_else(|| jambs.get(&e).copied()))
            .collect()
    }

    /// Before every wall is made again (a structural edit): openings whose segment changed
    /// under them go where it went. A segment is its centreline curve: renumbered (a split, a
    /// join), the opening follows its curve to its new wall and segment; cut or trimmed, it
    /// goes to the segment that now runs through where its jambs were. One left with no wall
    /// there is removed, with a notice.
    pub(crate) fn reseat_openings(&mut self) {
        if !self.doc.has_openings() {
            return;
        }
        let list: Vec<(OpeningId, Opening)> =
            self.doc.openings().map(|(id, o)| (id, o.clone())).collect();
        // Where each centreline curve is now: wall and segment.
        let mut now: HashMap<EntityId, (WallId, u16)> = HashMap::new();
        for (w, wall) in self.doc.walls() {
            if let Some(p) = self.doc.path(wall.centre) {
                for (k, c) in p.curves.iter().enumerate() {
                    now.insert(*c, (w, k as u16));
                }
            }
        }
        let mut removed = 0;
        for (id, op) in list {
            // The curve it was on when the edit began.
            let was = self
                .doc
                .wall_before_transaction(op.wall)
                .and_then(|w| self.doc.path_before_transaction(w.centre))
                .and_then(|p| p.curves.get(usize::from(op.seg)).copied());
            let here = was.and_then(|c| now.get(&c).copied());
            // A curve split, trimmed or rounded may no longer run where the opening is, or
            // starts elsewhere: then its jambs say where it goes, as when it was cut.
            let reshaped = was.is_some_and(|c| self.doc.reshaped_in_transaction(c));
            if here == Some((op.wall, op.seg)) && !reshaped {
                continue;
            }
            // Cut at one end, it stays where it was on what's left, if it still fits there.
            if let (Some((w, k)), Some(c), true) = (here, was, reshaped)
                && let Some(at) = self.kept_on_cut(&op, c, w, k)
            {
                let mut kept = op.clone();
                (kept.wall, kept.seg) = (w, k);
                if let Some(at) = at {
                    kept.at = at;
                }
                if kept != op {
                    let _ = self.doc.set_opening(id, kept);
                }
                continue;
            }
            // Where its jambs were (as the walls last made them), on what runs there now.
            let jambs = self.jamb_middles(op.wall, id);
            let through =
                |ed: &Self, (p0, p1): (DVec2, DVec2)| ed.segment_through((p0 + p1) / 2.0, op.wall);
            let host = match (here, jambs) {
                (Some(_), Some(j)) if reshaped => through(self, j),
                (Some(h), _) => Some(h),
                (None, Some(j)) => through(self, j),
                (None, None) => None,
            };
            let Some((w, k)) = host else {
                if here.is_none() && jambs.is_none() && self.doc.wall(op.wall).is_some() {
                    // (Not cut and its curve gone: left for the regeneration to judge.)
                    continue;
                }
                let made: Vec<EntityId> = op.made.entities().collect();
                self.doc.remove_opening(id);
                self.doc.delete(made);
                removed += 1;
                continue;
            };
            let mut moved = op.clone();
            moved.wall = w;
            moved.seg = k;
            // At the same place: from its jambs where it was cut. (Its own measure, where that
            // puts it there still: a centred one, one from an end, or an expression stays.)
            if let (Some((p0, p1)), Some(h)) = (jambs, self.opening_host(w, k)) {
                let (a, b) = (h.seg.param(p0), h.seg.param(p1));
                let u = a.min(b);
                let len = h.seg.length();
                if (op.at.start_on(len, op.width) - u).abs() > drift_core::tolerance::MEASURE_MM {
                    moved.at = OpeningAt::from_start(u);
                }
            }
            let _ = self.doc.set_opening(id, moved);
        }
        if removed > 0 && self.out.notice.is_none() {
            self.out.inform(match removed {
                1 => "An opening was removed: no wall runs where it was".to_owned(),
                n => format!("{n} openings were removed: no wall runs where they were"),
            });
        }
    }

    /// Where opening `op` goes when its straight segment's curve `curve` was reshaped, now
    /// segment `k` of wall `w`: None to judge by its jambs (it is past the cut, or the
    /// segment isn't straight); Some(None) to keep it as it is (both ends where they were,
    /// both moved, or an end point moved rather than swapped, which
    /// [`keep_openings_in_place`](Self::keep_openings_in_place) sees to); else its new
    /// measure, from the end that stayed, as far from it as it was.
    fn kept_on_cut(
        &self,
        op: &Opening,
        curve: EntityId,
        w: WallId,
        k: u16,
    ) -> Option<Option<OpeningAt>> {
        let host = self.opening_host(w, k)?;
        let Seg::Line { a, b } = host.seg else {
            return None;
        };
        let before = self.doc.entity_before_transaction(curve)?.kind;
        let EntityKind::Line { a: ea, b: eb } = before else {
            return None;
        };
        let was = |p: EntityId| match self.doc.entity_before_transaction(p).map(|e| e.kind) {
            Some(EntityKind::Point(v)) => Some(v),
            _ => None,
        };
        let (e0, e1) = (was(ea)?, was(eb)?);
        let tol = drift_core::tolerance::NEAR;
        let at_end = |p: DVec2| p.distance(e0) <= tol || p.distance(e1) <= tol;
        let other = |p: DVec2| if p.distance(e0) <= tol { e1 } else { e0 };
        // The segment as it ran when the edit began, from the end that stayed.
        let (fixed, a0, b0) = match (at_end(a), at_end(b)) {
            (true, false) => (SegEnd::Start, a, other(a)),
            (false, true) => (SegEnd::End, other(b), b),
            _ => return Some(None),
        };
        // An end point moved (not swapped for another) is a stretch, not a cut: left as it was.
        let now = self.doc.get(curve)?.kind.ends()?;
        let moved = |p: EntityId| {
            let (then, here) = (was(p), self.doc.point(p).ok());
            then.zip(here).is_none_or(|(t, h)| t.distance(h) > tol)
        };
        if now.iter().any(|p| [ea, eb].contains(p) && moved(*p)) {
            return Some(None);
        }
        let len0 = a0.distance(b0);
        let u0 = op.at.start_on(len0, op.width);
        let offset = match fixed {
            SegEnd::Start => u0,
            SegEnd::End => len0 - u0 - op.width,
        };
        if offset < -tol || offset + op.width + CLEARANCE > a.distance(b) {
            return None;
        }
        Some(match op.at {
            OpeningAt::From { end, .. } if end == fixed => None,
            _ => Some(OpeningAt::From {
                end: fixed,
                offset: offset.max(0.0),
                expr: None,
            }),
        })
    }

    /// The wall segment `p` lies on (within its wall's thickness), `prefer`'s first.
    fn segment_through(&self, p: DVec2, prefer: WallId) -> Option<(WallId, u16)> {
        let mut best: Option<(bool, f64, WallId, u16)> = None;
        for (w, wall) in self.doc.walls() {
            let Ok((segs, ..)) = drift_geom::walls::regen::centreline(&self.doc, wall) else {
                continue;
            };
            for (k, s) in segs.iter().enumerate() {
                let u = s.param(p);
                if !(0.0..=s.length()).contains(&u) {
                    continue;
                }
                let d = s.at(u).distance(p);
                if d > wall.thickness.max(1.0) {
                    continue;
                }
                let key = (w != prefer, d, w, k as u16);
                if best.is_none_or(|b| (key.0, key.1) < (b.0, b.1)) {
                    best = Some(key);
                }
            }
        }
        best.map(|(_, _, w, k)| (w, k))
    }

    /// The middles of an opening's two jambs, as its wall last made them.
    fn jamb_middles(&self, w: WallId, o: OpeningId) -> Option<(DVec2, DVec2)> {
        let made = &self.doc.wall(w)?.made;
        let mid = |n: u8| {
            let (_, id) = made
                .curves
                .iter()
                .find(|(k, _)| k.part == Part::Jamb && k.from == Station::Jamb(o, n))?;
            match self.doc.shape(*id)? {
                Shape::Line { a, b } => Some((a + b) / 2.0),
                _ => None,
            }
        };
        Some((mid(0)?, mid(1)?))
    }

    /// Re-evaluate openings' width and offset expressions (inside a transaction, before a
    /// solve).
    pub(crate) fn apply_opening_sizes(&mut self) -> Result<(), EditError> {
        let list: Vec<(OpeningId, Opening)> = self
            .doc
            .openings()
            .filter(|(_, o)| {
                o.width_expr.is_some() || matches!(&o.at, OpeningAt::From { expr: Some(_), .. })
            })
            .map(|(id, o)| (id, o.clone()))
            .collect();
        if list.is_empty() {
            return Ok(());
        }
        let eval = drift_core::params::evaluate(&self.doc);
        for (id, mut o) in list {
            let value = |e: &str, what: &str| {
                drift_core::params::evaluate_text(&self.doc, &eval, e, Kind::Length)
                    .map(|v| v.value)
                    .map_err(|err| EditError::Invalid(format!("Opening {id}'s {what}: {}", err.0)))
            };
            if let Some(e) = o.width_expr.clone() {
                let v = value(&e, "width")?;
                if v > 0.0 && v.is_finite() {
                    o.leaf = (o.leaf - (o.width - v)).clamp(0.0, v);
                    o.width = v;
                }
            }
            if let OpeningAt::From {
                offset,
                expr: Some(e),
                ..
            } = &mut o.at
            {
                let v = value(e, "offset")?;
                if v.is_finite() {
                    *offset = v;
                }
            }
            let _ = self.doc.set_opening(id, o);
        }
        Ok(())
    }

    // ----- Commands -----------------------------------------------------------------------

    /// Place an opening of the tool bar's type in wall `w`, segment `seg`, its first jamb `u0`
    /// along the centreline (one undo step).
    pub fn place_opening(&mut self, w: WallId, seg: u16, u0: f64) -> Option<OpeningId> {
        let row = self.opening_type_now();
        let width = row.opening.0;
        let Some((a, b)) = self.opening_room(w, seg, u0 + width / 2.0, width, None) else {
            self.out.notice = Some(format!(
                "No room for a {} opening there",
                self.doc.units().format_readout(width)
            ));
            return None;
        };
        let u0 = first_jamb_in(u0, (a, b), width);
        let len = self.opening_host(w, seg)?.seg.length();
        let mut op = Opening::new(w, seg, width);
        // Measured from the nearer end of the segment.
        op.at = if u0 <= len - u0 - width {
            OpeningAt::from_start(u0)
        } else {
            OpeningAt::From {
                end: SegEnd::End,
                offset: len - u0 - width,
                expr: None,
            }
        };
        op.leaf = row.leaf.0.min(width);
        op.height = row.opening.1;
        op.symbol = Symbol::Library {
            family: row.family.to_owned(),
            type_name: row.name.clone(),
        };
        op.hand = self.prefs.opening.hand;
        op.facing = self.prefs.opening.facing;
        let label = match hosted::family(row.family).map(|f| f.kind) {
            Some(hosted::FamilyKind::Window) => "Window",
            Some(hosted::FamilyKind::Door) => "Door",
            _ => "Opening",
        };
        self.doc.begin();
        let id = match self.doc.add_opening(op) {
            Ok(id) => id,
            Err(e) => {
                self.doc.rollback();
                self.out.notice = Some(format!("No opening: {e}"));
                self.sync();
                return None;
            }
        };
        if !self.commit(label) {
            return None;
        }
        Some(id)
    }

    /// Change openings' records in one undo step.
    pub fn edit_openings(
        &mut self,
        openings: &[OpeningId],
        label: &str,
        mut f: impl FnMut(&mut Opening),
    ) -> bool {
        self.doc.begin();
        let mut any = false;
        for o in openings {
            if let Some(mut op) = self.doc.opening(*o).cloned() {
                f(&mut op);
                if self.doc.opening(*o) != Some(&op) && self.doc.set_opening(*o, op).is_ok() {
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

    /// Flip openings' hinge or swing.
    pub fn flip_openings(&mut self, openings: &[OpeningId], flip: Flip) -> bool {
        self.edit_openings(openings, "Flip opening", |o| match flip {
            Flip::Hand => o.hand = o.hand.flipped(),
            Flip::Facing => o.facing = o.facing.flipped(),
        })
    }

    /// Slide an opening along its segment so its first jamb is at `u0` (kept in the room
    /// there is), inside the open transaction (a drag), keeping the end it is measured from.
    pub fn slide_opening(&mut self, o: OpeningId, u0: f64) -> bool {
        match self.place_slid(o, u0) {
            None => false,
            Some(moved) => {
                if moved {
                    self.follow_walls();
                }
                true
            }
        }
    }

    /// [`slide_opening`](Self::slide_opening) without the walls following: whether it moved,
    /// none if there is no room there.
    fn place_slid(&mut self, o: OpeningId, u0: f64) -> Option<bool> {
        let op = self.doc.opening(o).cloned()?;
        let host = self.opening_host(op.wall, op.seg)?;
        let len = host.seg.length();
        let (a, b) = self.opening_room(op.wall, op.seg, u0 + op.width / 2.0, op.width, Some(o))?;
        let u0 = first_jamb_in(u0, (a, b), op.width);
        let mut moved = op.clone();
        moved.at = match op.at {
            OpeningAt::From {
                end: SegEnd::End, ..
            } => OpeningAt::From {
                end: SegEnd::End,
                offset: len - u0 - op.width,
                expr: None,
            },
            _ => OpeningAt::from_start(u0),
        };
        if moved == op {
            return Some(false);
        }
        Some(self.doc.set_opening(o, moved).is_ok())
    }

    /// The snaps a slid opening's first jamb takes: centred on its segment, and the offset
    /// from either corner its room there starts with being a round number is left to typing.
    pub fn opening_snaps(&self, o: OpeningId) -> Vec<f64> {
        let Some(op) = self.doc.opening(o) else {
            return Vec::new();
        };
        let Some(h) = self.opening_host(op.wall, op.seg) else {
            return Vec::new();
        };
        vec![(h.seg.length() - op.width) / 2.0]
    }

    /// Set an opening's offset from typed text: the distance from the nearer face corner to
    /// its near jamb (a length, or an expression of variables).
    pub fn set_opening_offset(&mut self, o: OpeningId, text: &str) -> Result<(), EditError> {
        let v = self.evaluate_text(text, Kind::Length)?;
        let op = self
            .doc
            .opening(o)
            .cloned()
            .ok_or_else(|| EditError::Invalid("No such opening".into()))?;
        let (lo, hi, from_start) = self
            .opening_offsets(o)
            .ok_or_else(|| EditError::Invalid("The opening isn't in its wall".into()))?;
        // From the corner it is measured from now: the nearer one.
        let target = if from_start {
            lo + v.value
        } else {
            hi - v.value - op.width
        };
        // Within the stretch it is in: never onto or past a neighbour. (Short of a corner it
        // stops at the corner's clearance, as ever.)
        if let Some((a, b)) = self.opening_own_room(o) {
            let neighbour_before = a - CLEARANCE > lo + 1e-6;
            let neighbour_after = b + CLEARANCE < hi - 1e-6;
            if (neighbour_before && target < a - 1e-6)
                || (neighbour_after && target + op.width > b + 1e-6)
            {
                return Err(EditError::Invalid(
                    "There is no room for it there: another opening is in the way".into(),
                ));
            }
        }
        self.doc.begin();
        if !self.slide_opening(o, target) {
            self.doc.rollback();
            self.sync();
            return Err(EditError::Invalid("There is no room for it there".into()));
        }
        self.commit("Opening offset");
        Ok(())
    }

    /// The corners either side of an opening (along its centreline, from the faces), and
    /// whether the start's is the nearer. Other openings in between don't count: its offset
    /// stays what it is when they are resized or moved.
    pub fn opening_offsets(&self, o: OpeningId) -> Option<(f64, f64, bool)> {
        let op = self.doc.opening(o)?;
        let host = self.opening_host(op.wall, op.seg)?;
        let (u0, u1) = op.span_on(host.seg.length());
        let (a, b) = drift_geom::walls::corner_spans(&self.doc, op.wall, op.seg)
            .into_iter()
            .find(|(a, b)| *a <= u0 + 1e-6 && *b >= u1 - 1e-6)?;
        Some((a, b, u0 - a <= b - u1))
    }

    /// The room an opening has in the stretch it is in (between corners and its neighbours'
    /// jambs, kept `CLEARANCE` clear of them): where it can grow or be put without passing
    /// another. None if it isn't in one (not cut: past a corner or onto another).
    fn opening_own_room(&self, o: OpeningId) -> Option<(f64, f64)> {
        let op = self.doc.opening(o)?;
        let (u0, u1) = self.opening_span(o)?;
        drift_geom::walls::free_spans(&self.doc, op.wall, op.seg, Some(o))
            .into_iter()
            .find(|(a, b)| *a <= u0 + 1e-6 && *b >= u1 - 1e-6)
            .map(|(a, b)| (a + CLEARANCE, b - CLEARANCE))
    }

    /// Set an opening's width from typed text (a length or an expression): the cut grows
    /// about its middle, the leaf with it.
    pub fn set_opening_width(&mut self, o: OpeningId, text: &str) -> Result<(), EditError> {
        let v = self.evaluate_text(text, Kind::Length)?;
        let width = v.value;
        if !(width > 0.0 && width.is_finite()) {
            return Err(EditError::Invalid(
                "An opening's width must be a length".into(),
            ));
        }
        let op = self
            .doc
            .opening(o)
            .cloned()
            .ok_or_else(|| EditError::Invalid("No such opening".into()))?;
        let host = self
            .opening_host(op.wall, op.seg)
            .ok_or_else(|| EditError::Invalid("The opening isn't in its wall".into()))?;
        let (u0, u1) = op.span_on(host.seg.length());
        let mid = (u0 + u1) / 2.0;
        let len = host.seg.length();
        let no_room = || {
            EditError::Invalid(format!(
                "No room for a {} opening there",
                self.doc.units().format_readout(width)
            ))
        };
        // In the stretch it is in: never past a neighbour or a corner to another one. (One
        // not cut, reaching past a corner or onto another, is in none: it goes where there
        // is room near its middle.)
        let own = self.opening_own_room(o);
        let start = match own {
            Some(room) if room.1 - room.0 >= width => first_jamb_in(mid - width / 2.0, room, width),
            Some(_) => return Err(no_room()),
            None => self
                .opening_start_near(op.wall, op.seg, mid, width, Some(o))
                .ok_or_else(no_room)?,
        };
        // A centred one stays centred while that fits its stretch; else it goes as near the
        // middle as its stretch lets it.
        let centred_fits = own.is_none_or(|(a, b)| {
            let c = (len - width) / 2.0;
            c >= a - 1e-6 && c + width <= b + 1e-6
        });
        let mut sized = op.clone();
        sized.leaf = (op.leaf - (op.width - width)).clamp(0.0, width);
        sized.width = width;
        sized.width_expr = (!v.references.is_empty()).then(|| v.text.clone());
        sized.at = match op.at {
            OpeningAt::Centred if centred_fits => OpeningAt::Centred,
            OpeningAt::From {
                end: SegEnd::End, ..
            } => OpeningAt::From {
                end: SegEnd::End,
                offset: len - start - width,
                expr: None,
            },
            _ => OpeningAt::from_start(start),
        };
        self.doc.begin();
        if self.doc.set_opening(o, sized).is_err() {
            self.doc.rollback();
            self.sync();
            return Err(EditError::Invalid("That width can't be".into()));
        }
        self.commit("Opening width");
        Ok(())
    }

    /// Centre an opening on its segment.
    pub fn centre_openings(&mut self, openings: &[OpeningId]) -> bool {
        self.edit_openings(openings, "Centre opening", |o| o.at = OpeningAt::Centred)
    }

    /// A door's jamb as drawn: (face width, depth), and whether each is set or the default.
    pub fn opening_jamb(&self, o: OpeningId) -> Option<((f64, bool), (f64, bool))> {
        let op = self.doc.opening(o)?;
        let frame = self.opening_frame(o)?;
        let (w, d) = op.jamb_on(frame.width, frame.thickness);
        Some((
            (w, op.jamb_width.is_some()),
            (d, op.jamb_depth.is_some_and(|d| d > 0.0)),
        ))
    }

    /// Set a door's jamb face width (`depth` false) or depth (true) from typed text: a
    /// length, or nothing for the default (the space beside the leaf; the wall's thickness).
    pub fn set_opening_jamb(
        &mut self,
        o: OpeningId,
        depth: bool,
        text: &str,
    ) -> Result<(), EditError> {
        let value = if text.trim().is_empty() {
            None
        } else {
            let v = self.evaluate_text(text, Kind::Length)?.value;
            let ok = v.is_finite() && if depth { v > 0.0 } else { v >= 0.0 };
            if !ok {
                return Err(EditError::Invalid(
                    if depth {
                        "A jamb's depth must be a length"
                    } else {
                        "A jamb's width must be a length, or 0 for none"
                    }
                    .into(),
                ));
            }
            Some(v)
        };
        if self.doc.opening(o).is_none() {
            return Err(EditError::Invalid("No such opening".into()));
        }
        self.edit_openings(&[o], "Jamb", |op| {
            if depth {
                op.jamb_depth = value;
            } else {
                op.jamb_width = value;
            }
        });
        Ok(())
    }

    /// Delete openings (and their symbols): their walls close up (one undo step).
    pub fn delete_openings(&mut self, openings: &[OpeningId]) -> bool {
        self.doc.begin();
        for o in openings {
            if let Some(op) = self.doc.opening(*o).cloned() {
                self.doc.remove_opening(*o);
                self.doc.delete(op.made.entities().collect::<Vec<_>>());
            }
        }
        let ok = self.commit("Delete opening");
        self.selection.clear();
        ok
    }

    /// Exploding walls: their openings' records go, their symbols staying as plain lines and
    /// arcs (inside the open transaction).
    pub(crate) fn explode_openings(&mut self, walls: &[WallId]) {
        let list: Vec<OpeningId> = self
            .doc
            .openings()
            .filter(|(_, o)| walls.contains(&o.wall))
            .map(|(id, _)| id)
            .collect();
        for o in list {
            self.doc.remove_opening(o);
        }
    }

    /// Copies of openings for copied walls (`copies`: each wall's copy), inside the open
    /// transaction: the copies make their own symbols.
    pub(crate) fn copy_openings_onto(&mut self, copies: &BTreeMap<WallId, WallId>) {
        let list: Vec<Opening> = self
            .doc
            .openings()
            .filter(|(_, o)| copies.contains_key(&o.wall))
            .map(|(_, o)| o.clone())
            .collect();
        for mut o in list {
            o.wall = copies[&o.wall];
            o.made = Default::default();
            let _ = self.doc.add_opening(o);
        }
    }

    // ----- On the canvas ------------------------------------------------------------------

    /// A picked opening's flip arrows: where each is, the way it points, and what it flips.
    pub fn opening_flip_arrows(&self, o: OpeningId) -> Vec<(DVec2, DVec2, Flip)> {
        let Some(f) = self.opening_frame(o) else {
            return Vec::new();
        };
        let reach = f.width.max(f.thickness) * 0.25 + f.thickness;
        // Facing: across the wall from its middle, pointing to the other face; hand: past
        // the hinge jamb, pointing along to the other jamb.
        let middle = f.point(DVec2::new(f.width / 2.0, f.thickness / 2.0));
        vec![
            (middle + f.y * reach, f.y, Flip::Facing),
            (
                f.point(DVec2::new(-reach * 0.6, f.thickness / 2.0)),
                f.x,
                Flip::Hand,
            ),
        ]
    }

    /// The flip arrow of a picked opening under `p` (within `tol`, a pick's reach).
    pub fn opening_arrow_at(&self, p: DVec2, tol: f64) -> Option<(OpeningId, Flip)> {
        let picked = self.selected_openings();
        if picked.len() != 1 {
            return None;
        }
        let o = *picked.iter().next()?;
        self.opening_flip_arrows(o)
            .into_iter()
            .filter(|(at, ..)| at.distance(p) <= 2.0 * tol)
            .min_by(|a, b| a.0.distance(p).total_cmp(&b.0.distance(p)))
            .map(|(.., f)| (o, f))
    }

    /// A picked opening's dimensions, as the dimension renderer draws them: its width
    /// between its jambs on the face it swings to, and its offset from the nearer corner of
    /// that face. Each says which it is, so typing into it sets that.
    pub fn opening_dimensions(&self, o: OpeningId) -> Vec<(Constraint, DVec2, OpeningDim)> {
        let mut out = Vec::new();
        let (Some(op), Some(frame)) = (self.doc.opening(o), self.opening_frame(o)) else {
            return out;
        };
        let Some(wall) = self.doc.wall(op.wall) else {
            return out;
        };
        // The jamb corners on that face (see `drift_geom::walls::openings`: at the first
        // jamb the wall leaves back along the segment, at the second forward).
        let end = |n: u8, dir| drift_core::EndKey {
            wall: op.wall,
            seg: op.seg,
            at: Station::Jamb(o, n),
            dir,
        };
        let (e0, e1) = (end(0, drift_core::Dir::Back), end(1, drift_core::Dir::Fwd));
        let (k0, k1) = match op.facing {
            WallFace::Left => (
                drift_core::CornerKey::Own(e0, false),
                drift_core::CornerKey::Own(e1, true),
            ),
            WallFace::Right => (
                drift_core::CornerKey::Own(e0, true),
                drift_core::CornerKey::Own(e1, false),
            ),
        };
        let (Some(&j0), Some(&j1)) = (wall.made.points.get(&k0), wall.made.points.get(&k1)) else {
            return out;
        };
        let part = match op.facing {
            WallFace::Left => Part::Left,
            WallFace::Right => Part::Right,
        };
        // The corners either side: the far ends of the face pieces that end at the jambs.
        let far_end = |j: EntityId| {
            wall.made
                .curves
                .iter()
                .filter(|(k, _)| k.seg == op.seg && k.part == part)
                .find_map(|(_, c)| {
                    let [a, b] = self.doc.get(*c)?.kind.ends()?;
                    if a == j {
                        Some(b)
                    } else if b == j {
                        Some(a)
                    } else {
                        None
                    }
                })
        };
        let at = |p: EntityId| self.doc.point(p).ok();
        let out_by = frame.thickness * 0.5 + 12.0 * drift_core::units::MM_PER_INCH;
        let mut push = |a: EntityId, b: EntityId, which: OpeningDim| {
            let (Some(pa), Some(pb)) = (at(a), at(b)) else {
                return;
            };
            let c = Constraint::Distance {
                a,
                b,
                value: pa.distance(pb),
            };
            if let Some(anchor) = crate::labels::dimension_anchor(&self.doc, &c) {
                out.push((c, (pa + pb) / 2.0 - frame.y * out_by - anchor, which));
            }
        };
        push(j0, j1, OpeningDim::Width);
        let sides: Vec<(f64, EntityId, EntityId)> = [(j0, far_end(j0)), (j1, far_end(j1))]
            .into_iter()
            .filter_map(|(j, c)| {
                let c = c?;
                Some((at(j)?.distance(at(c)?), c, j))
            })
            .collect();
        if let Some(&(_, c, j)) = sides.iter().min_by(|a, b| a.0.total_cmp(&b.0)) {
            push(c, j, OpeningDim::Offset);
        }
        out
    }

    /// The text an opening's width or offset is typed over with: its expression, else its
    /// length.
    pub fn opening_dim_text(&self, o: OpeningId, which: OpeningDim) -> Option<String> {
        let op = self.doc.opening(o)?;
        let units = self.doc.units();
        Some(match which {
            OpeningDim::Width => op
                .width_expr
                .clone()
                .unwrap_or_else(|| units.format_length(op.width)),
            OpeningDim::Offset => {
                let (a, b, start) = self.opening_offsets(o)?;
                let (u0, u1) = self.opening_span(o)?;
                units.format_length(if start { u0 - a } else { b - u1 })
            }
        })
    }

    /// Set an opening's width or offset from typed text.
    pub fn set_opening_dim(
        &mut self,
        o: OpeningId,
        which: OpeningDim,
        text: &str,
    ) -> Result<(), EditError> {
        match which {
            OpeningDim::Width => self.set_opening_width(o, text),
            OpeningDim::Offset => self.set_opening_offset(o, text),
        }
    }
}

#[cfg(test)]
mod jamb_tests {
    use super::first_jamb_in;

    #[test]
    fn a_first_jamb_stays_in_room_whose_bounds_cross_by_round_off() {
        // #297's bounds: the room is the width long, but `b - width` rounds below `a`.
        let (a, width) = (1.000_000_000_000_000_4, 300.0);
        let b = 301.0;
        assert!(b - width < a);
        for u0 in [0.0, a, 1.0, 2.0, 1e9] {
            assert_eq!(first_jamb_in(u0, (a, b), width), a);
        }
        // Room to spare: clamped into it as before.
        assert_eq!(first_jamb_in(-5.0, (10.0, 400.0), 300.0), 10.0);
        assert_eq!(first_jamb_in(50.0, (10.0, 400.0), 300.0), 50.0);
        assert_eq!(first_jamb_in(500.0, (10.0, 400.0), 300.0), 100.0);
    }
}
