//! Linked views' guides (docs/linked-views-design.md §3–§5): where a link's source is now,
//! what lasts to name a source by, and the guides made from them.
//!
//! A guide is current or it is broken: when its source can't be found, or could be more than
//! one thing, it stays where it was and [`regenerate_some`] says why. It never goes to
//! another source.

use std::collections::{BTreeSet, HashMap, HashSet};

use drift_core::{
    CornerAt, CornerKey, DVec2, Document, EndKey, EntityId, EntityKind, GuideMade, LastingEnd,
    LastingStation, LayerId, LineKind, Link, LinkId, LinkSource, LinkedView, Offset, OffsetId,
    OpeningId, PieceKey, PointKey, Station, WallFace, WallId, tolerance,
};

/// Why a guide doesn't follow its source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Broken {
    /// The source was deleted, or its name no longer gives one thing.
    Gone,
    /// Its arc is there, but its sweep no longer reaches the edge.
    OffCurve,
    /// No guide can be drawn where it would go (too far out for a line of its length).
    NoPlace,
    /// Geometry on a locked layer shares an end of the guide, and would be taken along.
    Locked,
    /// The source is a copy an array makes, which has no lasting name.
    Copied,
    /// Its view follows geometry that is drawn on the view's own guides, or on those of a view
    /// that follows them.
    Tied,
}

/// What a regeneration did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    /// The links whose guides were left where they were, and why.
    pub broken: Vec<(LinkId, Broken)>,
    /// The links whose guides were made or changed, by however little.
    pub written: Vec<LinkId>,
    /// Guides that had to move by more than a rounding error.
    pub moved: usize,
    pub created: usize,
    /// Links let go: they had no guide, and none could be made.
    pub dropped: usize,
    /// Anything at all was written.
    pub changed: bool,
}

/// Put every guide of `doc` where its source is.
pub fn regenerate(doc: &mut Document) -> Report {
    let ids: BTreeSet<LinkId> = doc.links().map(|(id, _)| id).collect();
    regenerate_some(doc, &ids)
}

/// Where the guide of `link` should start and end now, or why it can't follow.
pub fn wanted(doc: &Document, names: &Names, link: &Link) -> Result<[DVec2; 2], Broken> {
    let view = doc.linked_view(link.view).ok_or(Broken::Gone)?;
    if (link.source.entities().iter()).any(|e| names.copies.contains(e)) {
        return Err(Broken::Copied);
    }
    let since = link.made.map(|g| g.line);
    let p = source_place(doc, names, view, &link.source, since)?;
    let [a, b] = view.guide_ends(p);
    if a.is_finite() && b.is_finite() && a != b {
        Ok([a, b])
    } else {
        Err(Broken::NoPlace)
    }
}

/// Whether the guide `made` is at `ends`: to the bit (`exact`), or to a rounding error.
pub fn in_place(doc: &Document, made: GuideMade, ends: [DVec2; 2], exact: bool) -> bool {
    [made.a, made.b].into_iter().zip(ends).all(|(id, to)| {
        doc.point(id).is_ok_and(|at| {
            if exact {
                same_bits(at, to)
            } else {
                near(at, to)
            }
        })
    })
}

/// Whether an end of the guide `made` is held by geometry on a locked layer that shares it.
pub fn is_blocked(doc: &Document, made: GuideMade) -> bool {
    let locked = locked_points(doc);
    locked.contains(&made.a) || locked.contains(&made.b)
}

fn same_bits(a: DVec2, b: DVec2) -> bool {
    [a.x.to_bits(), a.y.to_bits()] == [b.x.to_bits(), b.y.to_bits()]
}

fn near(a: DVec2, b: DVec2) -> bool {
    tolerance::one_place(a.x, b.x) && tolerance::one_place(a.y, b.y)
}

/// The sketch entities `source`'s place comes from, as a solve moves them: a point, an edge's
/// curve and its points, and what [generated geometry](Makers) is made from. None for a wall's
/// corner or an opening's jamb: no guide can move a wall.
pub fn source_roots(doc: &Document, source: &LinkSource) -> BTreeSet<EntityId> {
    Makers::of(doc).roots(doc, source_starts(doc, source))
}

/// What `source` itself names, for [`Makers::roots`] to go on from.
pub fn source_starts(doc: &Document, source: &LinkSource) -> Vec<EntityId> {
    match *source {
        LinkSource::Point(id) => vec![id],
        LinkSource::Edge { curve, .. } => vec![curve],
        LinkSource::OffsetVertex { offset, at, .. } => {
            let chain = doc.offset(offset).map(|o| o.source.clone());
            chain.into_iter().flatten().chain([at]).collect()
        }
        LinkSource::Jamb { .. } | LinkSource::Corner(_) => Vec::new(),
    }
}

/// What offsets, arrays and sweeps made, each with what puts it where it is: an offset's source
/// chain; an array's source, the points it is tied to and the path it goes along; a sweep's path.
pub struct Makers {
    of: HashMap<EntityId, usize>,
    from: Vec<Vec<EntityId>>,
}

impl Makers {
    pub fn of(doc: &Document) -> Self {
        let mut out = Self {
            of: HashMap::new(),
            from: Vec::new(),
        };
        let mut add = |made: &mut dyn Iterator<Item = EntityId>, from: Vec<EntityId>| {
            out.of.extend(made.map(|id| (id, out.from.len())));
            out.from.push(from);
        };
        for (_, o) in doc.offsets() {
            add(&mut o.made.entities(), o.source.clone());
        }
        for (_, a) in doc.arrays() {
            let from = (a.source.iter().copied())
                .chain(a.ties.points())
                .chain(a.layout.path().iter().copied());
            add(&mut a.made.entities(), from.collect());
        }
        for (_, s) in doc.sweeps() {
            add(&mut s.made.entities(), s.source.clone());
        }
        out
    }

    /// `ids`, their points, and what they are made from, through offsets of offsets, copies of
    /// offsets and so on.
    pub fn roots(
        &self,
        doc: &Document,
        ids: impl IntoIterator<Item = EntityId>,
    ) -> BTreeSet<EntityId> {
        let mut roots = BTreeSet::new();
        let mut ask: Vec<EntityId> = ids.into_iter().collect();
        while let Some(id) = ask.pop() {
            if roots.insert(id) {
                ask.extend(doc.get(id).into_iter().flat_map(|e| e.kind.points()));
                let maker = self.of.get(&id).and_then(|k| self.from.get(*k));
                ask.extend(maker.into_iter().flatten());
            }
        }
        roots
    }
}

/// [`regenerate`] for the links in `ids` only. A guide already in place to the bit isn't
/// touched, so a commit journals only what an edit moved.
pub fn regenerate_some(doc: &mut Document, ids: &BTreeSet<LinkId>) -> Report {
    // (Guides are neither walls nor offsets: making them leaves the names as they are.)
    let named = ids.iter().filter_map(|id| Some(&doc.link(*id)?.source));
    let names = Names::for_sources(doc, named);
    regenerate_with(doc, ids, &names)
}

/// [`regenerate_some`] with the drawing's names, for a caller that has them.
pub fn regenerate_with(doc: &mut Document, ids: &BTreeSet<LinkId>, names: &Names) -> Report {
    let mut report = Report::default();
    let links: Vec<(LinkId, Link)> = ids
        .iter()
        .filter_map(|id| Some((*id, *doc.link(*id)?)))
        .collect();
    let locked = locked_points(doc);
    for (id, link) in links {
        match (wanted(doc, names, &link), link.made) {
            (Ok(ends), Some(made)) => {
                let changed = std::mem::take(&mut report.changed);
                if !place_guide(doc, made, ends, &locked, &mut report) {
                    report.broken.push((id, Broken::Locked));
                }
                if report.changed {
                    report.written.push(id);
                }
                report.changed |= changed;
            }
            (Ok(ends), None) => {
                if let Some(made) = make_guide(doc, ends)
                    && doc
                        .set_link(
                            id,
                            Link {
                                made: Some(made),
                                ..link
                            },
                        )
                        .is_ok()
                {
                    report.created += 1;
                    report.written.push(id);
                    report.changed = true;
                }
            }
            (Err(why), Some(_)) => report.broken.push((id, why)),
            (Err(_), None) => {
                doc.remove_link(id);
                report.dropped += 1;
                report.changed = true;
            }
        }
    }
    report
}

/// The points curves on locked layers use, other than the guides.
fn locked_points(doc: &Document) -> HashSet<EntityId> {
    if !doc.has_links() || !doc.layers().any(|(_, l)| l.locked) {
        return HashSet::new();
    }
    let locked = |e: &drift_core::Entity| doc.layer(e.layer).is_some_and(|l| l.locked);
    doc.iter()
        .filter(|(id, e)| locked(e) && doc.link_of_guide(*id).is_none())
        .flat_map(|(_, e)| e.kind.points())
        .collect()
}

/// Whether the guide is where `ends` says now: false, with nothing moved, where a point in
/// `locked` would have to.
fn place_guide(
    doc: &mut Document,
    made: GuideMade,
    ends: [DVec2; 2],
    locked: &HashSet<EntityId>,
    report: &mut Report,
) -> bool {
    let ends: Vec<(EntityId, DVec2, DVec2)> = [made.a, made.b]
        .into_iter()
        .zip(ends)
        .filter_map(|(id, to)| Some((id, doc.point(id).ok()?, to)))
        .filter(|(_, at, to)| !same_bits(*at, *to))
        .collect();
    if ends.iter().any(|(id, ..)| locked.contains(id)) {
        return ends.iter().all(|(_, at, to)| near(*at, *to));
    }
    if doc
        .get(made.line)
        .is_some_and(|e| e.style != LineKind::Construction)
    {
        doc.set_style(made.line, LineKind::Construction);
        report.changed = true;
    }
    let mut moved = false;
    for (id, at, to) in ends {
        if doc.set_point(id, to).is_ok() {
            report.changed = true;
            moved |= !near(at, to);
        }
    }
    report.moved += usize::from(moved);
    true
}

/// A guide is a construction line on the drawing's first layer, whatever layer is current.
fn make_guide(doc: &mut Document, [a, b]: [DVec2; 2]) -> Option<GuideMade> {
    let (a, b) = (doc.add_point(a), doc.add_point(b));
    let line = doc.add_line(a, b).ok()?;
    doc.set_style(line, LineKind::Construction);
    for id in [line, a, b] {
        let _ = doc.set_entity_layer(id, LayerId::DEFAULT);
    }
    Some(GuideMade { line, a, b })
}

/// Where `source` is now, as `view` sees it. `since` is something made when it was named (its
/// guide's line): curves made after that may be pieces of the ones its name has.
pub fn source_place(
    doc: &Document,
    names: &Names,
    view: &LinkedView,
    source: &LinkSource,
    since: Option<EntityId>,
) -> Result<DVec2, Broken> {
    if let LinkSource::Edge { curve, right } = *source {
        let u = view.from.along;
        return match doc.get(curve) {
            Some(e) if !e.kind.is_point() => {
                curve_extreme(doc, curve, if right { u } else { -u }).ok_or(Broken::OffCurve)
            }
            _ => Err(Broken::Gone),
        };
    }
    source_point(doc, names, source, since)
        .and_then(|id| doc.point(id).ok())
        .ok_or(Broken::Gone)
}

/// The point `source` names now: a sketch point, or the one a wall or an offset made there.
/// None for an [edge](LinkSource::Edge), which is no point of the drawing. `since` as
/// [`source_place`] has it.
pub fn source_point(
    doc: &Document,
    names: &Names,
    source: &LinkSource,
    since: Option<EntityId>,
) -> Option<EntityId> {
    match *source {
        LinkSource::Point(id) => doc.get(id)?.kind.is_point().then_some(id),
        LinkSource::Jamb { opening, n, face } => jamb_point(doc, opening, n, face),
        LinkSource::Corner(c) => names.resolve(&c, since),
        LinkSource::Edge { .. } => None,
        LinkSource::OffsetVertex {
            offset,
            at,
            leaving,
        } => offset_vertex(doc, offset, at, leaving),
    }
}

/// The source to follow point `id` by. None for a point no lasting name gives back: a point
/// along a fitted offset curve, a handle, an opening's symbol, a guide's end, a block copy's, an array's copy's.
pub fn point_source(doc: &Document, names: &Names, id: EntityId) -> Option<LinkSource> {
    if !doc.get(id)?.kind.is_point() || doc.is_constant(id) || doc.is_block_ref(id) {
        return None;
    }
    let source = if let Some(key) = names.key_of.get(&id) {
        match *key {
            CornerKey::Own(
                EndKey {
                    at: Station::Jamb(opening, n),
                    ..
                },
                ccw,
            ) => LinkSource::Jamb {
                opening,
                n,
                face: jamb_face(n, ccw),
            },
            // (An arc piece's centre is its centreline arc's.)
            CornerKey::Centre(wall, face) => {
                let curve = *names.curves.get(&wall)?.get(usize::from(face.seg))?;
                match doc.get(curve)?.kind {
                    EntityKind::Arc { center, .. } => return Some(LinkSource::Point(center)),
                    _ => return None,
                }
            }
            key => LinkSource::Corner(names.lasting_corner(&key)?),
        }
    } else if !doc.generated_entities().contains(&id) {
        return Some(LinkSource::Point(id));
    } else {
        offset_vertex_name(doc, id)?
    };
    (source_point(doc, names, &source, None) == Some(id)).then_some(source)
}

// ----- Openings ---------------------------------------------------------------------------------

/// The face a jamb's corner is on. Jamb 0's end leaves back along its segment, so its
/// counter-clockwise face is the right one; jamb 1's leaves forward, and it is the left one.
fn jamb_face(n: u8, ccw: bool) -> WallFace {
    if (n == 0) == ccw {
        WallFace::Right
    } else {
        WallFace::Left
    }
}

/// The point the wall made at an opening's jamb `n` on `face`.
fn jamb_point(doc: &Document, opening: OpeningId, n: u8, face: WallFace) -> Option<EntityId> {
    let wall = doc.wall(doc.opening(opening)?.wall)?;
    wall.made.points.iter().find_map(|(k, id)| match k {
        CornerKey::Own(e, ccw)
            if e.at == Station::Jamb(opening, n) && jamb_face(n, *ccw) == face =>
        {
            Some(*id)
        }
        _ => None,
    })
}

// ----- Wall corners -----------------------------------------------------------------------------

/// Every wall's centreline by curve and point, and every corner walls made: what turns
/// corner keys into lasting names and back. It reads no position, so it holds until the
/// drawing's make-up changes ([`Document::make_up`]).
#[derive(Default)]
pub struct Names {
    segs: HashMap<EntityId, Seg>,
    /// Each open wall's two end points.
    ends: HashMap<WallId, [EntityId; 2]>,
    /// Each wall's curves in order.
    curves: HashMap<WallId, Vec<EntityId>>,
    made: HashMap<CornerKey, EntityId>,
    key_of: HashMap<EntityId, CornerKey>,
    /// What arrays made: no source.
    copies: HashSet<EntityId>,
}

/// What a centreline curve is: its wall, its number there, and the points it runs between
/// in the wall's direction.
struct Seg {
    wall: WallId,
    n: u16,
    start: EntityId,
    end: EntityId,
}

/// What may have become of curves that were cut since they were named.
struct Cut {
    /// Curves with a higher id than this were made since (ids only go up).
    since: Option<EntityId>,
    /// Whether a crossing may have another number on its piece.
    renumbered: bool,
}

impl Names {
    pub fn of(doc: &Document) -> Self {
        let mut out = Self::without_corners(doc);
        for (w, wall) in doc.walls() {
            for (k, id) in &wall.made.points {
                out.made.insert(*k, *id);
                out.key_of.insert(*id, *k);
            }
            let (Some(path), Ok((_, points, closed))) = (
                doc.path(wall.centre),
                crate::walls::regen::centreline(doc, wall),
            ) else {
                continue;
            };
            for (k, c) in path.curves.iter().enumerate() {
                let end = points.get(k + 1).or(points.first());
                if let (Ok(n), Some(&start), Some(&end)) = (u16::try_from(k), points.get(k), end) {
                    out.segs.insert(
                        *c,
                        Seg {
                            wall: w,
                            n,
                            start,
                            end,
                        },
                    );
                }
            }
            if !closed && let [first, .., last] = points[..] {
                out.ends.insert(w, [first, last]);
            }
            out.curves.insert(w, path.curves.clone());
        }
        out
    }

    fn without_corners(doc: &Document) -> Self {
        Self {
            copies: doc.arrays().flat_map(|(_, a)| a.made.entities()).collect(),
            ..Self::default()
        }
    }

    /// The names `sources` need: corners' only if one is a wall's corner.
    fn for_sources<'a>(doc: &Document, mut sources: impl Iterator<Item = &'a LinkSource>) -> Self {
        if sources.any(|s| matches!(s, LinkSource::Corner(_))) {
            Self::of(doc)
        } else {
            Self::without_corners(doc)
        }
    }

    fn curve(&self, wall: WallId, seg: u16) -> Option<EntityId> {
        self.curves.get(&wall)?.get(usize::from(seg)).copied()
    }

    /// An end by what lasts. None at a jamb, which is named by its opening.
    fn lasting(&self, e: &EndKey) -> Option<LastingEnd> {
        let curve = self.curve(e.wall, e.seg)?;
        let seg = self.segs.get(&curve)?;
        let at = match e.at {
            Station::SegStart => LastingStation::Start(seg.start),
            Station::SegEnd => LastingStation::End(seg.end),
            Station::Tee(w, n) => LastingStation::Tee {
                point: *self.ends.get(&w)?.get(usize::from(n))?,
                n,
            },
            Station::Cross(w, k, n) => LastingStation::Cross {
                curve: self.curve(w, k)?,
                n,
            },
            Station::Jamb(..) => return None,
        };
        Some(LastingEnd {
            curve,
            at,
            dir: e.dir,
        })
    }

    fn lasting_corner(&self, key: &CornerKey) -> Option<CornerAt> {
        Some(match key {
            CornerKey::Pair(a, b) | CornerKey::PairB(a, b) => CornerAt::Pair {
                a: self.lasting(a)?,
                b: self.lasting(b)?,
                second: matches!(key, CornerKey::PairB(..)),
            },
            CornerKey::Own(e, ccw) => CornerAt::Own {
                end: self.lasting(e)?,
                ccw: *ccw,
            },
            CornerKey::Node(e) => CornerAt::Node(self.lasting(e)?),
            CornerKey::Centre(..) => return None,
        })
    }

    /// The end `l` names, strictly: on the segment its curve is now, at the station it names
    /// there (a start or end only while the curve still starts or ends at that point).
    fn end(&self, l: &LastingEnd) -> Option<EndKey> {
        let seg = self.segs.get(&l.curve)?;
        let at = match l.at {
            LastingStation::Start(p) => (seg.start == p).then_some(Station::SegStart)?,
            LastingStation::End(p) => (seg.end == p).then_some(Station::SegEnd)?,
            LastingStation::Tee { point, n } => {
                // (The same end of a wall if it is one still; else, the wall having been
                // turned round, its other end. The lowest wall, whatever order the map is in.)
                let ending = |i: usize| {
                    self.ends
                        .iter()
                        .filter(|(_, e)| e.get(i) == Some(&point))
                        .map(|(w, _)| *w)
                        .min()
                };
                let same = usize::from(n.min(1));
                let (w, i) = ending(same)
                    .map(|w| (w, same))
                    .or_else(|| ending(1 - same).map(|w| (w, 1 - same)))?;
                Station::Tee(w, u8::from(i == 1))
            }
            LastingStation::Cross { curve, n } => {
                let other = self.segs.get(&curve)?;
                Station::Cross(other.wall, other.n, n)
            }
        };
        Some(EndKey {
            wall: seg.wall,
            seg: seg.n,
            at,
            dir: l.dir,
        })
    }

    /// The key `c` names, strictly (see [`end`](Self::end)).
    fn key(&self, c: &CornerAt) -> Option<CornerKey> {
        Some(match c {
            CornerAt::Pair { a, b, second } => {
                let (a, b) = (self.end(a)?, self.end(b)?);
                if *second {
                    CornerKey::PairB(a, b)
                } else {
                    CornerKey::Pair(a, b)
                }
            }
            CornerAt::Own { end, ccw } => CornerKey::Own(self.end(end)?, *ccw),
            CornerAt::Node(e) => CornerKey::Node(self.end(e)?),
        })
    }

    /// Whether `e` is the end `l` names, on any segment of the wall `l`'s curve is in now (a
    /// cut of the curve moves a station onto a new piece): at the same station by its points
    /// and curves, leaving the same way. Never in another wall: a corner of a wall that
    /// happens to be at the point is another corner.
    ///
    /// A crossing has no point to know it by, only its number among those of two curves. One
    /// no longer on the two it was named by may be on a piece cut from either; `cut` says
    /// which curves can be such pieces, so that the same walls crossing elsewhere isn't it.
    fn loosely(&self, l: &LastingEnd, e: &EndKey, cut: &Cut) -> bool {
        if self.segs.get(&l.curve).map(|s| s.wall) != Some(e.wall) || e.dir != l.dir {
            return false;
        }
        let seg = self.curve(e.wall, e.seg).and_then(|c| self.segs.get(&c));
        match (l.at, e.at) {
            (LastingStation::Start(p), Station::SegStart) => seg.is_some_and(|s| s.start == p),
            (LastingStation::End(p), Station::SegEnd) => seg.is_some_and(|s| s.end == p),
            (LastingStation::Tee { point, .. }, Station::Tee(w, i)) => {
                self.ends.get(&w).and_then(|e| e.get(usize::from(i))) == Some(&point)
            }
            (LastingStation::Cross { curve, n }, Station::Cross(w, k, m)) => {
                let on = [
                    (l.curve, self.curve(e.wall, e.seg)),
                    (curve, self.curve(w, k)),
                ];
                let piece = |(was, now): (EntityId, Option<EntityId>)| {
                    now.is_some_and(|c| c == was || cut.since.is_some_and(|s| c > s))
                };
                (n == m || cut.renumbered)
                    && self.segs.get(&curve).is_some_and(|s| s.wall == w)
                    && on.into_iter().all(piece)
                    && on.into_iter().any(|(was, now)| now != Some(was))
            }
            _ => false,
        }
    }

    /// Whether `key` is corner `c`, its ends found [`loosely`](Self::loosely).
    fn same_corner(&self, c: &CornerAt, key: &CornerKey, cut: &Cut) -> bool {
        match (c, key) {
            (CornerAt::Pair { a, b, second }, CornerKey::Pair(x, y) | CornerKey::PairB(x, y)) => {
                *second == matches!(key, CornerKey::PairB(..))
                    && self.loosely(a, x, cut)
                    && self.loosely(b, y, cut)
            }
            (CornerAt::Own { end, ccw }, CornerKey::Own(e, k)) => {
                ccw == k && self.loosely(end, e, cut)
            }
            (CornerAt::Node(l), CornerKey::Node(e)) => self.loosely(l, e, cut),
            _ => false,
        }
    }

    /// Whether `key` stops the same face of the same wall end as `c`: when a join changes how
    /// a face stops (a free end's cap becomes a corner with the next wall, and back), where
    /// it stops now is the same corner. `Pair(a, b)` stops `a`'s counter-clockwise face and
    /// `b`'s clockwise one; `Own(e, ccw)` stops `e`'s face on that side.
    fn same_face_end(&self, c: &CornerAt, key: &CornerKey, cut: &Cut) -> bool {
        match (c, key) {
            (
                CornerAt::Pair {
                    a,
                    b,
                    second: false,
                },
                CornerKey::Own(e, ccw),
            ) => self.loosely(if *ccw { a } else { b }, e, cut),
            (CornerAt::Own { end, ccw }, CornerKey::Pair(x, y)) => {
                self.loosely(end, if *ccw { x } else { y }, cut)
            }
            _ => false,
        }
    }

    /// The one point `c` names now: by its key; else by its key found loosely; else where the
    /// same face of the same wall end stops. None when more than one could be it.
    fn resolve(&self, c: &CornerAt, since: Option<EntityId>) -> Option<EntityId> {
        if let Some(id) = self.key(c).and_then(|k| self.made.get(&k)) {
            return Some(*id);
        }
        let matching = |keep: &dyn Fn(&CornerKey) -> bool| -> BTreeSet<EntityId> {
            let kept = self.made.iter().filter(|(k, _)| keep(k));
            kept.map(|(_, id)| *id).collect()
        };
        let mut cut = Cut {
            since,
            renumbered: false,
        };
        let mut found = matching(&|k| self.same_corner(c, k, &cut));
        if found.is_empty() {
            // (Two crossings cut apart are each the first on their piece.)
            cut.renumbered = true;
            found = matching(&|k| self.same_corner(c, k, &cut));
        }
        if found.is_empty() {
            found = matching(&|k| self.same_face_end(c, k, &cut));
        }
        found.pop_first().filter(|_| found.is_empty())
    }
}

// ----- Edges of curves --------------------------------------------------------------------------

/// The point of a circle, arc, ellipse or elliptical arc furthest along unit `t`, if the
/// curve's sweep reaches it. None for other curves.
fn curve_extreme(doc: &Document, curve: EntityId, t: DVec2) -> Option<DVec2> {
    let at = |id: EntityId| doc.point(id).ok();
    let out = match doc.get(curve)?.kind {
        EntityKind::Circle { center, radius } => at(center)? + radius * t,
        EntityKind::Arc { center, start, end } => {
            let (c, s, e) = (at(center)?, at(start)?, at(end)?);
            let r = s.distance(c);
            if !(r > 0.0 && in_sweep(t.to_angle(), (s - c).to_angle(), (e - c).to_angle())) {
                return None;
            }
            c + r * t
        }
        EntityKind::Ellipse {
            center,
            major,
            minor,
        } => ellipse_extreme(at(center)?, at(major)?, at(minor)?, t)?.0,
        EntityKind::EllipseArc {
            center,
            major,
            minor,
            start,
            end,
        } => {
            let c = at(center)?;
            let (p, theta, [a, b]) = ellipse_extreme(c, at(major)?, at(minor)?, t)?;
            // (Each end's angle in the ellipse's own terms, counter-clockwise.)
            let param = |q: DVec2| {
                let d = q - c;
                (d.dot(b) / b.length_squared()).atan2(d.dot(a) / a.length_squared())
            };
            if !in_sweep(theta, param(at(start)?), param(at(end)?)) {
                return None;
            }
            p
        }
        _ => return None,
    };
    out.is_finite().then_some(out)
}

/// The point of the ellipse round `c` with semi-axis ends `m` and `n` furthest along unit
/// `t`, its angle in the ellipse's own counter-clockwise terms, and the semi-axes those terms
/// are in (the minor one turned to the major's left).
fn ellipse_extreme(c: DVec2, m: DVec2, n: DVec2, t: DVec2) -> Option<(DVec2, f64, [DVec2; 2])> {
    let a = m - c;
    let b = if a.perp_dot(n - c) < 0.0 {
        c - n
    } else {
        n - c
    };
    let (ta, tb) = (a.dot(t), b.dot(t));
    let len = ta.hypot(tb);
    (len > 0.0).then(|| (c + a * (ta / len) + b * (tb / len), tb.atan2(ta), [a, b]))
}

/// Whether angle `a` is on the counter-clockwise sweep from `from` to `to`, or a rounding
/// error off it.
fn in_sweep(a: f64, from: f64, to: f64) -> bool {
    const SLACK: f64 = 1e-9;
    let tau = std::f64::consts::TAU;
    let sweep = (to - from).rem_euclid(tau);
    let rel = (a - from).rem_euclid(tau);
    rel <= sweep + SLACK || rel >= tau - SLACK
}

// ----- Offsets ----------------------------------------------------------------------------------

/// A curve of an offset's source chain, and the points it runs between.
#[derive(Clone, Copy)]
struct Step {
    curve: EntityId,
    start: EntityId,
    end: EntityId,
}

/// An offset's source chain in travel order. None when a curve has no ends (a whole circle or
/// ellipse) or the chain doesn't run through shared points.
fn offset_travel(doc: &Document, o: &Offset) -> Option<Vec<Step>> {
    let ends = |c: EntityId| doc.get(c)?.kind.ends();
    let mut out: Vec<Step> = Vec::with_capacity(o.source.len());
    for (i, &curve) in o.source.iter().enumerate() {
        let [a, b] = ends(curve)?;
        let forward = match out.last() {
            Some(prev) if a == prev.end => true,
            Some(prev) if b == prev.end => false,
            Some(_) => return None,
            // The first ends where the next one starts; a lone curve runs as stored.
            None => match o.source.get(i + 1) {
                Some(next) => {
                    let next = ends(*next)?;
                    if next.contains(&b) {
                        true
                    } else if next.contains(&a) {
                        false
                    } else {
                        return None;
                    }
                }
                None => true,
            },
        };
        let (start, end) = if forward { (a, b) } else { (b, a) };
        out.push(Step { curve, start, end });
    }
    Some(out)
}

/// The point `offset` made opposite its source chain's point `at` (see
/// [`LinkSource::OffsetVertex`]); at an end of the chain, whichever piece there is.
fn offset_vertex(
    doc: &Document,
    offset: OffsetId,
    at: EntityId,
    leaving: bool,
) -> Option<EntityId> {
    let o = doc.offset(offset)?;
    let travel = offset_travel(doc, o)?;
    let point = |k: PointKey| o.made.points.get(&k).copied();
    let start_of = |of: EntityId| point(PointKey::Start(PieceKey::Of { of, n: 0 }));
    // Where the last piece of step `k`'s curve ends: at its own end, else where what follows
    // it starts (the bridge after it, or the next curve's first piece).
    let end_of = |k: usize| -> Option<EntityId> {
        let of = travel.get(k)?.curve;
        let pieces = o.made.curves.keys();
        let last = pieces
            .filter_map(|p| match p {
                PieceKey::Of { of: c, n } if *c == of => Some(*n),
                _ => None,
            })
            .max()?;
        point(PointKey::End(PieceKey::Of { of, n: last }))
            .or_else(|| point(PointKey::Start(PieceKey::Bridge { after: of })))
            .or_else(|| {
                // (Round to the first only on a closed chain: never an open one's other end.)
                let first = travel.first()?;
                let closed = travel.len() > 1 && travel.last()?.end == first.start;
                let next = travel.get(k + 1).or(closed.then_some(first))?;
                start_of(next.curve)
            })
    };
    let leave = || start_of(travel.iter().find(|s| s.start == at)?.curve);
    let arrive = || end_of(travel.iter().position(|s| s.end == at)?);
    let id = if leaving {
        leave().or_else(arrive)
    } else {
        arrive().or_else(leave)
    }?;
    doc.contains(id).then_some(id)
}

/// The name of a point an offset made, if it is opposite a point of the source chain.
fn offset_vertex_name(doc: &Document, id: EntityId) -> Option<LinkSource> {
    let (offset, o, key) = doc.offsets().find_map(|(x, o)| {
        let (key, _) = o.made.points.iter().find(|(_, p)| **p == id)?;
        Some((x, o, *key))
    })?;
    let travel = offset_travel(doc, o)?;
    let step = |c: EntityId| travel.iter().find(|s| s.curve == c);
    let (at, leaving) = match key {
        PointKey::Start(PieceKey::Of { of, n: 0 }) => (step(of)?.start, true),
        PointKey::End(PieceKey::Of { of, .. }) => (step(of)?.end, false),
        PointKey::Start(PieceKey::Bridge { after }) => (step(after)?.end, false),
        _ => return None,
    };
    Some(LinkSource::OffsetVertex {
        offset,
        at,
        leaving,
    })
}

#[cfg(test)]
mod tests;
