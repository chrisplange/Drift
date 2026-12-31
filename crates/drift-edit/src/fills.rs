//! Fills and hatches: finding each fill's region as the geometry changes, creating and editing
//! fills, and turning them into GPU meshes and hatch lines.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::rc::Rc;

use drift_core::FillMesh;
use drift_core::{
    Bounds, DVec2, EntityId, Fill, FillId, FillKind, InstanceId, LayerId, PathId, Rgb, Shape,
    SketchItem,
};
use drift_draft::{Pattern, Placement};
use drift_geom::regions::{Region, region_at};

use crate::editor::Editor;

/// Hatches denser than this on screen are drawn as a tint instead (no moiré).
const MIN_HATCH_SPACING_PX: f64 = 2.5;
/// Most hatch segments generated for one fill per frame.
const HATCH_SEGMENT_LIMIT: usize = 40_000;

/// A fill's current region. `lost` means its boundary curves no longer enclose an area, so the
/// region shown is the last one found (or the area around its seed).
#[derive(Clone, Debug)]
pub struct FillShape {
    pub region: Region,
    pub lost: bool,
    /// What moves with the fill: its outline curves and the curves around its holes. Not
    /// the curves of another shape whose edges run along its outline.
    pub curves: Vec<EntityId>,
    /// Kept whole across curves that cross it: it covers more than one area.
    pub crossed: bool,
    /// For a fill flagged as [`divided`](Fill::divided), how many areas it covers.
    pub parts: usize,
}

impl FillShape {
    /// A fill found on one area, `region`, with `curves` moving with it: not lost, crossed
    /// or divided.
    fn found(region: Region, curves: Vec<EntityId>) -> Self {
        Self {
            region,
            lost: false,
            curves,
            crossed: false,
            parts: 0,
        }
    }
}

/// What an edit did to a fill beyond following its outline, for a notice and the agent's
/// result.
#[derive(Clone, Debug, PartialEq)]
pub enum FillChange {
    /// The edit left it covering `parts` areas: it was kept whole and flagged.
    Divided { id: FillId, parts: usize },
    /// It took the area around its seed (`before` is its area before the edit, if known).
    Refound {
        id: FillId,
        before: Option<f64>,
        after: f64,
    },
    /// Curves of its outline were deleted and no area was left around it: it went.
    Dropped { id: FillId },
    /// The edit brought it onto the same area as `into` (drawn on top), which kept it: it
    /// went.
    Merged { id: FillId, into: FillId },
    /// The edit cut its shape's outline open and what is left bounds no area around it: it
    /// keeps its last shape until the outline closes again.
    Opened { id: FillId },
}

/// Which fills and shapes each curve is in: what [`Editor::shape_check`] looks things up
/// in, made once for many checks.
#[derive(Default)]
pub(crate) struct CurveUsers {
    /// The fills whose outline has the curve.
    fills: HashMap<EntityId, Vec<FillId>>,
    /// The shape (path) the curve is in.
    paths: HashMap<EntityId, PathId>,
    /// The drawing's size (its largest coordinate), as the regions' tolerance is set by.
    extent: f64,
}

impl CurveUsers {
    pub(crate) fn of(doc: &drift_core::Document) -> Self {
        let mut users = Self::default();
        for (f, fill) in doc.fills() {
            for c in &fill.boundary {
                users.fills.entry(*c).or_default().push(f);
            }
        }
        for (pid, path) in doc.paths() {
            for c in &path.curves {
                users.paths.insert(*c, pid);
            }
        }
        users.extent = doc
            .iter()
            .filter(|(_, e)| !e.kind.is_point())
            .filter_map(|(id, _)| doc.shape(id))
            .map(|s| {
                let b = s.bounds();
                b.min.abs().max(b.max.abs()).max_element()
            })
            .filter(|e| e.is_finite())
            .fold(0.0, f64::max);
        users
    }
}

/// Whether an area fill's outline makes a shape (see [`Editor::shape_check`]).
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum ShapeCheck {
    /// It is the outline of this closed shape.
    Path(PathId),
    /// It is this closed chain of free curves, in order round it.
    Chain(Vec<EntityId>),
    Not(NotAShape),
}

/// The last [`Editor::fill_kind`] found: the document revision, the fill, and its kind.
pub(crate) type FillKindFound = (u64, FillId, Result<(), NotAShape>);

/// Why a fill is an area fill and not a shape (#202).
#[derive(Clone, Debug, PartialEq)]
pub enum NotAShape {
    /// A wall's poché.
    Wall,
    /// Bounded by walls (a room's floor).
    Walls,
    /// Its shape's outline is cut open.
    Open,
    /// Curves of its outline are part of another shape.
    InAShape,
    /// This many curves of its outline also bound other fills (rooms sharing a wall).
    Shared(usize),
    /// Its outline's corners lie on each other but aren't joined: these end points.
    Corners(Vec<(EntityId, EntityId)>),
    /// Its outline runs along curves that cross it or go on past it.
    Crossing,
    /// It could be one, but hasn't been edited since it was opened or imported.
    NotEdited,
}

impl NotAShape {
    /// Why, in a few words, for the Inspector and the status line.
    pub fn reason(&self) -> String {
        match self {
            NotAShape::Wall => "a wall's fill".into(),
            NotAShape::Walls => "bounded by walls".into(),
            NotAShape::Open => "its shape's outline is cut open".into(),
            NotAShape::InAShape => "its lines are part of another shape".into(),
            NotAShape::Shared(1) => "1 line shared with other fills".into(),
            NotAShape::Shared(n) => format!("{n} lines shared with other fills"),
            NotAShape::Corners(p) if p.len() == 1 => "a corner not joined".into(),
            NotAShape::Corners(p) => format!("{} corners not joined", p.len()),
            NotAShape::Crossing => "lines run past it".into(),
            NotAShape::NotEdited => "opened or imported as an area: edit it to make a shape".into(),
        }
    }
}

/// The areas among `regions` that make up `whole` (a fill kept whole across curves that
/// divide it).
fn parts_of<'a>(whole: &Region, regions: &'a [Region]) -> Vec<&'a Region> {
    let b = whole.bounds;
    let pad = drift_core::tolerance::NEAR
        * drift_core::tolerance::scale(b.min.abs().max(b.max.abs()).max_element());
    regions
        .iter()
        .filter(|r| {
            r.area <= whole.area * (1.0 + drift_core::tolerance::SAME)
                && r.bounds.min.x >= b.min.x - pad
                && r.bounds.min.y >= b.min.y - pad
                && r.bounds.max.x <= b.max.x + pad
                && r.bounds.max.y <= b.max.y + pad
                && whole.contains(crate::editor::interior_point(r, r.centroid))
        })
        .collect()
}

/// The areas among an outline (`outline_ids`, sorted, with their `outline` shapes) and the
/// curves `near` it that don't cross it, with the entity of each of their curve indices.
fn regions_near(
    outline_ids: &[EntityId],
    outline: &[Shape],
    near: &[(EntityId, Shape)],
) -> (Vec<Region>, Vec<EntityId>) {
    let (ids, curves): (Vec<EntityId>, Vec<Shape>) = near
        .iter()
        .filter(|(id, shape)| {
            outline_ids.binary_search(id).is_ok()
                || outline
                    .iter()
                    .all(|o| drift_geom::intersect::intersect(o, shape).is_empty())
        })
        .copied()
        .unzip();
    (drift_geom::regions::regions(&curves), ids)
}

/// Solid curves near an outline, each with its entity (see [`Editor::regions_among`]).
type NearCurves = Vec<(EntityId, Shape)>;

/// A crossed fill's area as [`Editor::uncrossed_region`] last found it, and what from.
///
/// It keeps the areas among its outline and the curves near it that don't cross it
/// (`regions`, with the entity of each of their curve indices, and their lookup maps), as
/// found: when all those curves move as one, or only its seed does, its area is picked again
/// from these and moved along, not found again (#370). `offset` is how far everything has
/// moved since they were found; the rest is as of the last look.
pub(crate) struct UncrossedFound {
    boundary: Vec<EntityId>,
    seed: DVec2,
    outline: Vec<Shape>,
    near: NearCurves,
    shape: Option<FillShape>,
    regions: Vec<Region>,
    ids: Vec<EntityId>,
    maps: Rc<AreaMaps>,
    offset: DVec2,
}

impl UncrossedFound {
    /// How far its outline and the curves near it (`outline`, `near`: what they are now)
    /// have all moved as one since the last look (to rounding; zero if none did), the same
    /// curves near it, turned or reshaped in no way. None if anything else changed.
    fn shifted(&self, outline: &[Shape], near: &NearCurves) -> Option<DVec2> {
        if outline.len() != self.outline.len() || near.len() != self.near.len() {
            return None;
        }
        let d = anchor(outline.first()?) - anchor(self.outline.first()?);
        let same = self
            .outline
            .iter()
            .zip(outline)
            .all(|(was, now)| moved_by(was, now, d))
            && self
                .near
                .iter()
                .zip(near)
                .all(|((a, was), (b, now))| a == b && moved_by(was, now, d));
        same.then_some(d)
    }
}

/// A point a shape is placed by: where a move of it shows.
pub(crate) fn anchor(shape: &Shape) -> DVec2 {
    match *shape {
        Shape::Point(p) => p,
        Shape::Line { a, .. } => a,
        Shape::Circle { center, .. }
        | Shape::Arc { center, .. }
        | Shape::Ellipse { center, .. } => center,
        Shape::Bezier { p } => p[0],
    }
}

/// Whether `now` is `was` moved by `by` (to rounding), turned or reshaped in no way.
pub(crate) fn moved_by(was: &Shape, now: &Shape, by: DVec2) -> bool {
    let near = |a: DVec2, b: DVec2| {
        let e = a + by - b;
        e.x.abs().max(e.y.abs()) <= 1e-9 * (1.0 + a.x.abs().max(a.y.abs()) + by.length())
    };
    let same = |a: f64, b: f64| (a - b).abs() <= 1e-12 * (1.0 + a.abs());
    match (*was, *now) {
        (Shape::Point(a), Shape::Point(b)) => near(a, b),
        (Shape::Line { a, b }, Shape::Line { a: c, b: d }) => near(a, c) && near(b, d),
        (
            Shape::Circle { center, radius },
            Shape::Circle {
                center: c,
                radius: r,
            },
        ) => near(center, c) && same(radius, r),
        (
            Shape::Arc {
                center,
                radius,
                start,
                sweep,
            },
            Shape::Arc {
                center: c,
                radius: r,
                start: s,
                sweep: w,
            },
        ) => near(center, c) && same(radius, r) && same(start, s) && same(sweep, w),
        (
            Shape::Ellipse {
                center,
                major,
                minor,
                start,
                sweep,
            },
            Shape::Ellipse {
                center: c,
                major: m,
                minor: n,
                start: s,
                sweep: w,
            },
        ) => {
            near(center, c)
                && same(major.x, m.x)
                && same(major.y, m.y)
                && same(minor, n)
                && same(start, s)
                && same(sweep, w)
        }
        (Shape::Bezier { p }, Shape::Bezier { p: q }) => (0..4).all(|k| near(p[k], q[k])),
        _ => false,
    }
}

#[cfg(any(test, feature = "test-support"))]
impl UncrossedFound {
    /// Its size in bytes, heap included (for the perf probes).
    pub(crate) fn bytes(&self) -> usize {
        use std::mem::size_of;
        let lp = |l: &drift_geom::regions::Loop| {
            l.edges.capacity() * size_of::<drift_geom::regions::Edge>()
                + l.sources.capacity() * size_of::<usize>()
        };
        let region = |r: &Region| {
            lp(&r.outer)
                + r.holes.iter().map(lp).sum::<usize>()
                + r.holes.capacity() * size_of::<drift_geom::regions::Loop>()
        };
        size_of::<Self>()
            + self.boundary.capacity() * size_of::<EntityId>()
            + self.outline.capacity() * size_of::<Shape>()
            + self.near.capacity() * size_of::<(EntityId, Shape)>()
            + self.shape.as_ref().map_or(0, |s| {
                region(&s.region) + s.curves.capacity() * size_of::<EntityId>()
            })
            + self.regions.capacity() * size_of::<Region>()
            + self.regions.iter().map(region).sum::<usize>()
            + self.ids.capacity() * size_of::<EntityId>()
    }
}

/// A fill's outline curves and the curves of its region's holes, sorted. `ids` is the entity
/// of each curve index of the curves `region` was found from.
fn curves_of(fill: &Fill, region: &Region, ids: &[EntityId]) -> Vec<EntityId> {
    let mut c: Vec<EntityId> = region
        .holes
        .iter()
        .flat_map(|lp| lp.sources.iter().filter_map(|&i| ids.get(i).copied()))
        .chain(fill.boundary.iter().copied())
        .collect();
    c.sort_unstable();
    c.dedup();
    c
}

/// A fill of a copy of a block, in the world: the block's `index`th fill, placed with the copy.
#[derive(Clone, Debug)]
pub struct CopyFill {
    pub instance: InstanceId,
    pub index: usize,
    pub fill: Fill,
    pub region: Region,
}

/// How new fills look (the Fill tool's settings), and the editable part of a fill: in
/// drift-core, where walls keep their poché in it too.
pub use drift_core::FillStyle;

/// The hatch patterns available: the built-in library plus the document's imported ones.
#[derive(Default)]
pub struct PatternLibrary {
    source: String,
    custom: Vec<Pattern>,
    whole: bool,
}

impl PatternLibrary {
    /// The same patterns, for a page whose hatches are kept whole where their pattern is one
    /// tile repeated (Illustrator's pattern swatches), not drawn as lines.
    pub fn kept_whole(&self) -> Self {
        Self {
            source: self.source.clone(),
            custom: self.custom.clone(),
            whole: true,
        }
    }

    /// Whether hatches are to be [kept whole](Self::kept_whole).
    pub fn keeps_whole(&self) -> bool {
        self.whole
    }

    /// Refresh from the document's imported patterns (cheap when unchanged).
    pub fn update(&mut self, custom: &str) {
        if self.source != custom {
            self.source = custom.to_owned();
            self.custom = drift_draft::parse_pat(custom).unwrap_or_default();
        }
    }

    pub fn get(&self, name: &str) -> Option<&Pattern> {
        self.custom
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case(name))
            .or_else(|| drift_draft::find(name))
    }

    /// Imported patterns first, then the built-in ones.
    pub fn all(&self) -> impl Iterator<Item = &Pattern> {
        self.custom
            .iter()
            .chain(drift_draft::builtin().iter().filter(|b| {
                !self
                    .custom
                    .iter()
                    .any(|c| c.name.eq_ignore_ascii_case(&b.name))
            }))
    }

    pub fn custom(&self) -> &[Pattern] {
        &self.custom
    }
}

/// Regions with lookups by their outlines, so finding many fills' regions doesn't scan
/// every region for each fill. `ids` is the entity of each curve index of the curves the
/// regions were found from.
struct Areas<'a> {
    regions: &'a [Region],
    ids: &'a [EntityId],
    maps: Rc<AreaMaps>,
}

/// What [`Areas`] looks regions up by: made from the regions and their curves alone, so the
/// same regions give the same maps (see [`Editor::areas_of`]).
pub(crate) struct AreaMaps {
    /// Regions (indices, in order) by their sorted outer curves.
    by_outline: HashMap<Vec<EntityId>, Vec<usize>>,
    /// Regions (indices, in order) by each curve of their outer boundary.
    by_curve: HashMap<EntityId, Vec<usize>>,
    /// Every curve the regions were found from.
    curves: HashSet<EntityId>,
    /// The regions' bounds, to find the one around a point.
    index: drift_geom::regions::RegionIndex,
}

impl std::ops::Deref for Areas<'_> {
    type Target = AreaMaps;

    fn deref(&self) -> &AreaMaps {
        &self.maps
    }
}

impl Editor {
    /// [`Areas`] of the drawing's `regions` and their curves `ids` (as
    /// [`regions`](Editor::regions) and [`region_ids`](Editor::region_ids) give them), their
    /// maps made once for those values: kept while both are the same `Rc`s (held, so never
    /// mistaken for others made at the same address).
    fn areas_of<'a>(
        &self,
        regions: &'a crate::editor::Regions,
        ids: &'a Rc<Vec<EntityId>>,
    ) -> Areas<'a> {
        let mut kept = self.area_maps.borrow_mut();
        let maps = match &*kept {
            Some((r, i, maps)) if std::sync::Arc::ptr_eq(r, regions) && Rc::ptr_eq(i, ids) => {
                maps.clone()
            }
            _ => {
                let maps = Rc::new(AreaMaps::new(regions, ids));
                *kept = Some((regions.clone(), ids.clone(), maps.clone()));
                maps
            }
        };
        Areas { regions, ids, maps }
    }
}

impl<'a> Areas<'a> {
    fn new(regions: &'a [Region], ids: &'a [EntityId]) -> Self {
        Self {
            regions,
            ids,
            maps: Rc::new(AreaMaps::new(regions, ids)),
        }
    }
}

impl AreaMaps {
    fn new(regions: &[Region], ids: &[EntityId]) -> Self {
        let mut by_outline: HashMap<Vec<EntityId>, Vec<usize>> = HashMap::new();
        let mut by_curve: HashMap<EntityId, Vec<usize>> = HashMap::new();
        for (i, r) in regions.iter().enumerate() {
            let mut c: Vec<EntityId> = r.outer.curves().into_iter().map(|k| ids[k]).collect();
            c.sort_unstable();
            let mut distinct = c.clone();
            distinct.dedup();
            for id in distinct {
                by_curve.entry(id).or_default().push(i);
            }
            by_outline.entry(c).or_default().push(i);
        }
        Self {
            by_outline,
            by_curve,
            curves: ids.iter().copied().collect(),
            index: drift_geom::regions::RegionIndex::new(regions),
        }
    }
}

impl<'a> Areas<'a> {
    /// [`region_at`] among these regions.
    fn at(&self, p: DVec2) -> Option<&'a Region> {
        self.index.at(self.regions, p)
    }

    /// Of `candidates`, the one around `seed`, else the one whose centre is nearest it.
    fn nearest(&self, candidates: &[usize], seed: DVec2) -> Option<&'a Region> {
        let regions = self.regions;
        candidates
            .iter()
            .map(|&i| &regions[i])
            .find(|r| r.contains(seed))
            .or_else(|| {
                candidates.iter().map(|&i| &regions[i]).min_by(|a, b| {
                    a.centroid
                        .distance(seed)
                        .total_cmp(&b.centroid.distance(seed))
                })
            })
    }

    /// The region bounded by exactly a fill's curves: the one around its seed if several;
    /// else, when an edit cut a curve out of the fill's area (a shape trimmed against the
    /// one it overlapped), the area around the seed if its outline is part of the fill's
    /// curves; else the nearest.
    fn exact(&self, fill: &Fill) -> Option<&'a Region> {
        let candidates = self.by_outline.get(&fill.boundary)?;
        let (regions, ids) = (self.regions, self.ids);
        candidates
            .iter()
            .map(|&i| &regions[i])
            .find(|r| r.contains(fill.seed))
            .or_else(|| {
                self.at(fill.seed).filter(|r| {
                    outline_of(r, ids)
                        .iter()
                        .all(|e| fill.boundary.binary_search(e).is_ok())
                })
            })
            .or_else(|| self.nearest(candidates, fill.seed))
    }

    /// The region a fill's outline became when an edit replaced or split some of its curves
    /// (a fillet or a chamfer cut into a corner, a side split in two): one whose outline
    /// still has every curve of the fill's outline that bounds areas, and more. The one
    /// around the seed if several, else the nearest.
    fn successor(&self, fill: &Fill) -> Option<&'a Region> {
        let kept: Vec<EntityId> = fill
            .boundary
            .iter()
            .copied()
            .filter(|e| self.curves.contains(e))
            .collect();
        let first = kept.first()?;
        let candidates: Vec<usize> = self
            .by_curve
            .get(first)
            .into_iter()
            .flatten()
            .copied()
            .filter(|&i| {
                let outline = outline_of(&self.regions[i], self.ids);
                kept.iter().all(|e| outline.binary_search(e).is_ok())
            })
            .collect();
        self.nearest(&candidates, fill.seed)
    }

    /// Pick the region a fill belongs to: the one bounded by exactly its curves (nearest its
    /// seed if several), else the one its outline became, else the one around `near` (a
    /// point inside its last shape, so it follows a shape moving off the area it was in),
    /// else the one around its seed; the last two only if they share a boundary curve with
    /// it.
    /// (`near` is found only if it's needed: #286, it can take a grid of point tests.)
    fn find(&self, fill: &Fill, near: impl FnOnce() -> Option<DVec2>) -> Option<&'a Region> {
        self.exact(fill)
            .or_else(|| self.successor(fill))
            .or_else(|| near().and_then(|p| self.sharing_at(p, fill)))
            .or_else(|| self.sharing_at(fill.seed, fill))
    }

    /// The region around `p`, if its outline shares a curve with the fill's.
    fn sharing_at(&self, p: DVec2, fill: &Fill) -> Option<&'a Region> {
        self.at(p).filter(|r| {
            r.outer
                .curves()
                .into_iter()
                .any(|i| fill.boundary.binary_search(&self.ids[i]).is_ok())
        })
    }
}

/// The end points of a curve (none for a circle or a whole ellipse).
fn curve_ends(doc: &drift_core::Document, c: EntityId) -> Option<[EntityId; 2]> {
    doc.get(c).and_then(|e| e.kind.ends())
}

/// Whether fill `id` is a wall cluster's poché (`walls`: the drawing's, if it has walls).
fn is_poche(walls: Option<&drift_core::walls::Owners>, id: FillId) -> bool {
    walls.is_some_and(|w| w.fills.contains_key(&id))
}

/// A sorted, distinct copy of a path's curves: a fill's boundary.
fn sorted(curves: &[EntityId]) -> Vec<EntityId> {
    let mut c = curves.to_vec();
    c.sort_unstable();
    c.dedup();
    c
}

/// The sorted, distinct entities of a region's outer boundary.
fn outline_of(region: &Region, ids: &[EntityId]) -> Vec<EntityId> {
    let mut c: Vec<EntityId> = region.outer.curves().into_iter().map(|i| ids[i]).collect();
    c.sort_unstable();
    c.dedup();
    c
}

/// Whether offsets `a` and `b` are the same, for something of `size`.
fn same_offset(a: DVec2, b: DVec2, size: f64) -> bool {
    a.distance(b) <= drift_core::tolerance::same(size.max(a.abs().max_element()))
}

/// What the open transaction moved and how far, for [`Editor::moved_fill_shapes`].
struct TransactionMoves<'a> {
    ed: &'a Editor,
    /// Everything the transaction touched.
    touched: Vec<EntityId>,
    /// How far each touched point moved (None: new), in id order: a list, as it is made each
    /// frame of a drag, of every point of a big drawing, for a few of them (#253).
    points: Vec<(EntityId, Option<DVec2>)>,
    /// How far everything touched moved, if it all moved as one (and not by nothing): then
    /// nothing touched moved otherwise.
    common: Option<DVec2>,
    /// ...and every point of the drawing was touched: everything in it moved so.
    all: bool,
    /// ...and moved every point a curve the index has uses: everything a fill's look round
    /// it finds moved with any fill (points on no such curve are passed by).
    everything: bool,
}

impl<'a> TransactionMoves<'a> {
    fn of(ed: &'a Editor) -> Self {
        // (In id order, and so the points.)
        let before = ed.doc.entities_before_in_transaction();
        let mut points: Vec<(EntityId, Option<DVec2>)> = Vec::with_capacity(before.len());
        // Whether everything touched moved as one (`common`, to well within rounding): every
        // touched point by it, every touched curve unchanged with all its points touched.
        // Then nothing touched moved otherwise.
        let mut common: Option<DVec2> = None;
        let mut as_one = true;
        for &(e, was) in &before {
            if let Ok(now) = ed.doc.point(e) {
                let was = match was.map(|e| e.kind) {
                    Some(drift_core::EntityKind::Point(p)) => Some(p),
                    _ => None,
                };
                let d = was.map(|was| now - was);
                points.push((e, d));
                match (d, common) {
                    (None, _) => as_one = false,
                    (Some(d), None) => common = Some(d),
                    (Some(d), Some(c)) => {
                        as_one &= d.distance(c)
                            <= 0.25 * drift_core::tolerance::same(c.abs().max_element())
                    }
                }
            } else if as_one {
                as_one = ed.doc.get(e).is_some_and(|entity| {
                    was.map(|b| b.kind) == Some(entity.kind)
                        && entity
                            .kind
                            .points()
                            .all(|p| ed.doc.touched_in_transaction(p))
                });
            }
        }
        let common = common.filter(|c| as_one && *c != DVec2::ZERO);
        #[cfg(test)]
        let common = common.filter(|_| !tests::GENERAL_ONLY.get());
        // ...and moved every point a curve the index has uses: everything a fill's look round
        // it ([`carried`](Self::carried)) finds moved with any fill. (It passes by points on
        // no such curve: a loose point, or the end of a curve on a hidden layer, which a move
        // of all that shows leaves where it was.)
        let all = common.is_some()
            && points.len() == ed.doc.iter().filter(|(_, e)| e.kind.is_point()).count();
        let everything = common.is_some()
            && (all
                || ed.doc.iter().all(|(id, e)| {
                    e.kind.is_point()
                        || ed.index.shape(id).is_none()
                        || e.kind.points().all(|p| ed.doc.touched_in_transaction(p))
                }));
        Self {
            ed,
            touched: before.into_iter().map(|(e, _)| e).collect(),
            points,
            common,
            all,
            everything,
        }
    }

    /// How far point `p` moved (None: new). None: the transaction didn't touch it.
    fn point_moved(&self, p: EntityId) -> Option<Option<DVec2>> {
        let at = self.points.binary_search_by_key(&p, |(id, _)| *id).ok()?;
        Some(self.points[at].1)
    }

    /// How far an entity moved as one: its points all by the same offset, nothing else of
    /// it changed (None: reshaped or new).
    fn offset_of(&self, e: EntityId, size: f64) -> Option<DVec2> {
        let doc = &self.ed.doc;
        let entity = doc.get(e)?;
        if entity.kind.is_point() {
            return self.point_moved(e).unwrap_or(Some(DVec2::ZERO));
        }
        if doc.touched_in_transaction(e)
            && doc.entity_before_transaction(e).map(|b| b.kind) != Some(entity.kind)
        {
            return None;
        }
        let mut offset = None;
        for p in entity.kind.points() {
            let d = self.point_moved(p).unwrap_or(Some(DVec2::ZERO))?;
            match offset {
                None => offset = Some(d),
                Some(o) if same_offset(o, d, size) => {}
                Some(_) => return None,
            }
        }
        offset
    }

    /// Whether an entity moved as one by `offset`.
    fn moved_as(&self, e: EntityId, offset: DVec2, size: f64) -> bool {
        self.offset_of(e, size)
            .is_some_and(|d| same_offset(d, offset, size))
    }

    /// Where the touched geometry that didn't move by `offset` is and was (the box of all
    /// its points then and now, grown by its size so a curve's bulge is in).
    fn others_for(&self, offset: DVec2) -> drift_geom::BoxIndex {
        let doc = &self.ed.doc;
        let size = offset.abs().max_element();
        let boxes: Vec<Bounds> = self
            .touched
            .iter()
            .filter(|&&e| !self.moved_as(e, offset, size))
            .filter_map(|&e| {
                let entity = doc.get(e)?;
                let before = doc.entity_before_transaction(e);
                let mut at: Vec<DVec2> = Vec::new();
                for p in entity
                    .kind
                    .points()
                    .chain(entity.kind.is_point().then_some(e))
                {
                    at.extend(doc.point(p).ok());
                    if let Some(drift_core::EntityKind::Point(was)) =
                        doc.entity_before_transaction(p).map(|e| e.kind)
                    {
                        at.push(was);
                    }
                }
                let mut b = Bounds::from_point(*at.first()?);
                for &p in &at {
                    b.include(p);
                }
                let mut grow = (b.max - b.min).max_element();
                for kind in [Some(entity.kind), before.map(|b| b.kind)]
                    .into_iter()
                    .flatten()
                {
                    if let drift_core::EntityKind::Circle { radius, .. } = kind {
                        grow = grow.max(radius);
                    }
                }
                b.min -= DVec2::splat(grow);
                b.max += DVec2::splat(grow);
                Some(b)
            })
            .collect();
        drift_geom::BoxIndex::new(boxes.into_iter())
    }

    /// How far the transaction carried a fill's `shape` (as it was when the transaction
    /// began) along with everything round it: its curves and all else as far as its
    /// outline's box reaches, where it was and where it is, by one offset. None if it didn't
    /// move, or anything near was left behind, reshaped or moved otherwise.
    ///
    /// `others` is [`others_for`](Self::others_for) as last found, kept from fill to fill:
    /// found once for the offset most fills share.
    fn carried(
        &self,
        shape: &FillShape,
        others: &mut Option<(DVec2, drift_geom::BoxIndex)>,
    ) -> Option<DVec2> {
        let ed = self.ed;
        let b = &shape.region.bounds;
        let size = b.min.abs().max(b.max.abs()).max_element();
        let offset = shape
            .curves
            .first()
            .and_then(|&c| self.offset_of(c, size))?;
        // (Everything in the drawing moved so: its other curves needn't be asked.)
        let moved = |c| self.all || self.moved_as(c, offset, size);
        if offset == DVec2::ZERO || !shape.curves.iter().all(|&c| moved(c)) {
            return None;
        }
        let pad = drift_core::tolerance::same(size + offset.abs().max_element());
        let grown = |b: Bounds| Bounds {
            min: b.min - DVec2::splat(pad),
            max: b.max + DVec2::splat(pad),
        };
        let was = grown(shape.region.bounds);
        let now = grown(Bounds {
            min: was.min + offset,
            max: was.max + offset,
        });
        // Everything there now moved with it (but points on no curve, which bound no
        // area)...
        let looked = |b: Bounds| {
            ed.index.query(b).all(|e| {
                self.moved_as(e, offset, size)
                    || (ed.doc.get(e).is_some_and(|e| e.kind.is_point())
                        && ed.index.users_of(e).next().is_none())
            })
        };
        let with_it = |b: Bounds| {
            #[cfg(debug_assertions)]
            if self.everything {
                assert!(
                    looked(b),
                    "everything moved with the fill, but not round it"
                );
            }
            self.everything || looked(b)
        };
        if !with_it(was) || !with_it(now) {
            return None;
        }
        // ...and nothing that moved otherwise was there before (nothing did, if all moved
        // as one by its offset).
        let clear = self.common.is_some_and(|c| same_offset(c, offset, size)) || {
            let (_, index) = match others.take() {
                Some(kept) if same_offset(kept.0, offset, size) => others.insert(kept),
                _ => others.insert((offset, self.others_for(offset))),
            };
            index.near(&was).is_empty() && index.near(&now).is_empty()
        };
        clear.then_some(offset)
    }

    /// How far the whole drawing moved as one: every point of a curve by the same offset.
    /// None if any didn't.
    fn whole_drawing_offset(&self) -> Option<DVec2> {
        // (Points on no curve bound no area.)
        let mut shared: Option<DVec2> = None;
        for id in self.ed.doc.referenced_points() {
            let d = self.point_moved(id)??;
            match shared {
                None => shared = Some(d),
                Some(o) if same_offset(o, d, d.abs().max_element()) => {}
                Some(_) => return None,
            }
        }
        shared
    }
}

/// The inside of a closed shape's outline, the curves round its holes, and whether the edit
/// cut one of those open (see [`Editor::shape_insides`]).
type ShapeInside = (Region, Vec<EntityId>, bool);

/// What an edit did to an area fill's outline, and what was known of the fill before it
/// (see [`Editor::fill_edit`]).
struct FillEdit {
    /// The edit reshaped curves of its outline.
    reshaped: bool,
    /// The edit deleted curves of its outline.
    deleted: bool,
    /// Or its curves were moved: a point of theirs was.
    shifted: bool,
    /// Its area before the edit, if known.
    before: Option<f64>,
    /// A point inside its last shape: what it follows when its outline is gone.
    near: Option<DVec2>,
    /// Whether it was kept whole across curves before this edit (unknown for a fill not
    /// looked at since it was made or opened).
    was_crossed: Option<bool>,
    /// The curves round its holes before this edit.
    holes_before: Vec<EntityId>,
}

impl FillEdit {
    /// Whether the edit cut one of the fill's holes open and the area `curves` bounds took
    /// that hole in: the hole's area was never the fill's (#201).
    fn floods_hole(&self, doc: &drift_core::Document, curves: &[EntityId]) -> bool {
        self.holes_before.iter().any(|c| {
            doc.reshaped_in_transaction(*c) && doc.contains(*c) && curves.binary_search(c).is_err()
        })
    }
}

/// What an edit made of an area fill (see [`Editor::area_fill_followed`]).
/// (Made and matched at once, never kept: its size is no cost, a box would be.)
#[allow(clippy::large_enum_variant)]
enum AreaFollowed {
    /// It is on `region`: `fill` is the fill as it is now, but for its seed. `crossed`: kept
    /// whole across curves. `change`: what to tell of it.
    Onto {
        fill: Fill,
        region: Region,
        crossed: bool,
        change: Option<FillChange>,
    },
    /// Curves of its outline were deleted and no area is left around it: it goes.
    Gone,
    /// No area was found for it: it is left as it is.
    Left,
}

/// [`Editor::fill_shapes`] as last found, and what it was found for.
pub(crate) struct FillShapesCache {
    revision: u64,
    structure: u64,
    /// The transaction it was found in, if any.
    serial: Option<u64>,
    shapes: Rc<BTreeMap<FillId, FillShape>>,
    /// The fills it was found for (in id order), those without a shape included.
    fills: Rc<Vec<FillId>>,
}

impl FillShapesCache {
    /// The shapes as last found.
    pub(crate) fn shapes(&self) -> &BTreeMap<FillId, FillShape> {
        &self.shapes
    }

    /// The revision of the drawing they were found at.
    pub(crate) fn revision(&self) -> u64 {
        self.revision
    }
}

/// The sketch's solid curves with their bounds, in document order: what
/// [`Editor::uncrossed_region`] finds a crossed fill's area among. With a tree of their
/// boxes: a big drawing has many crossed fills, each looking for the curves near it.
pub(crate) struct SolidCurves {
    curves: Vec<(EntityId, Shape, Bounds)>,
    /// Their boxes in a tree, made once enough searches would pay for it (a drag frame makes
    /// these afresh for one search or two), or the one of the same curves before they all
    /// moved as one ([`carrying`](Self::carrying)).
    boxes: std::cell::OnceCell<SolidBoxes>,
    searches: std::cell::Cell<usize>,
}

/// The tree of the boxes of [`SolidCurves`].
#[derive(Clone)]
struct SolidBoxes {
    tree: Rc<drift_geom::BoxIndex>,
    /// How far the curves have moved since the tree was made.
    shift: DVec2,
    /// The most any of their boxes is off its box in the tree moved by `shift` (rounding).
    slack: f64,
}

impl SolidCurves {
    /// Searches made by looking at every curve before the tree is made.
    const UNTREED: usize = 8;

    fn new(curves: Vec<(EntityId, Shape, Bounds)>) -> Self {
        Self {
            curves,
            boxes: Default::default(),
            searches: Default::default(),
        }
    }

    /// These with the tree `last` has, if they are the same curves all moved by one offset
    /// since (to rounding), or not moved: a move of everything doesn't make it again (#370).
    fn carrying(self, last: &Self) -> Self {
        if let Some(boxes) = last.boxes.get().and_then(|b| b.moved_with(last, &self)) {
            // (Just made: it has none.)
            let _ = self.boxes.set(boxes);
        }
        self
    }

    /// The curves whose box meets `near`, in document order.
    fn near(&self, near: &Bounds) -> Vec<&(EntityId, Shape, Bounds)> {
        self.searches.set(self.searches.get() + 1);
        if self.boxes.get().is_none() && self.searches.get() <= Self::UNTREED {
            return self
                .curves
                .iter()
                .filter(|(_, _, b)| b.intersects(near))
                .collect();
        }
        self.boxes
            .get_or_init(|| SolidBoxes {
                tree: Rc::new(drift_geom::BoxIndex::new(
                    self.curves.iter().map(|(_, _, b)| *b),
                )),
                shift: DVec2::ZERO,
                slack: 0.0,
            })
            .near(near)
            .into_iter()
            .map(|i| &self.curves[i])
            .filter(|(_, _, b)| b.intersects(near))
            .collect()
    }
}

impl SolidBoxes {
    /// The curves (by their place) whose box may meet `near`: every one that does, a few
    /// more, in order. Looked for where they were when the tree was made.
    fn near(&self, near: &Bounds) -> Vec<usize> {
        if self.shift == DVec2::ZERO && self.slack == 0.0 {
            return self.tree.near(near);
        }
        let size = (near.min.abs().max(near.max.abs()))
            .max(self.shift.abs())
            .max_element();
        let pad = DVec2::splat(self.slack + 1e-9 * size.max(1.0));
        self.tree.near(&Bounds {
            min: near.min - self.shift - pad,
            max: near.max - self.shift + pad,
        })
    }

    /// The same tree for `now`, if its curves are those of `last` (whose tree this is) all
    /// moved by one offset, to rounding (all the moves since the tree was made together: it
    /// is made again before searches look much wider than they need).
    fn moved_with(&self, last: &SolidCurves, now: &SolidCurves) -> Option<Self> {
        if last.curves.len() != now.curves.len() {
            return None;
        }
        let by = now.curves.first()?.2.min - last.curves.first()?.2.min;
        let mut slack: f64 = self.slack;
        for ((a, _, was), (b, _, is)) in last.curves.iter().zip(&now.curves) {
            let off = (is.min - (was.min + by))
                .abs()
                .max((is.max - (was.max + by)).abs());
            let size = (is.min.abs().max(is.max.abs())).max(by.abs()).max_element();
            let most = 1e-9 * size.max(1.0) - self.slack;
            // (Each side on its own: a NaN is more than any rounding.)
            if a != b || !(off.x <= most && off.y <= most) {
                return None;
            }
            slack = slack.max(self.slack + off.max_element());
        }
        // (`by` and the sum are rounded too: a move far out and back leaves a small `shift`
        // that is off by the rounding out there.)
        let far = self.shift.abs().max(by.abs()).max_element();
        Some(Self {
            tree: self.tree.clone(),
            shift: self.shift + by,
            slack: slack + 2.0 * f64::EPSILON * far,
        })
    }
}

/// What the file keeps of a lost fill's last shape (#464).
fn last_shape_of(shape: &FillShape) -> drift_core::LastShape {
    use drift_core::OutlineEdge;
    use drift_geom::regions::Edge;
    let edges = |l: &drift_geom::regions::Loop| {
        l.edges
            .iter()
            .map(|e| match *e {
                Edge::Line { a, b } => OutlineEdge::Line { a, b },
                Edge::Arc {
                    center,
                    radius,
                    start,
                    sweep,
                } => OutlineEdge::Arc {
                    center,
                    radius,
                    start,
                    sweep,
                },
            })
            .collect()
    };
    drift_core::LastShape {
        outer: edges(&shape.region.outer),
        holes: shape.region.holes.iter().map(edges).collect(),
        curves: shape.curves.clone(),
        crossed: shape.crossed,
        parts: shape.parts,
    }
}

/// A lost fill's last shape as the file kept it, as last found.
fn fill_shape_of(last: &drift_core::LastShape) -> FillShape {
    use drift_core::OutlineEdge;
    use drift_geom::regions::{Edge, Loop};
    let lp = |l: &[OutlineEdge]| Loop {
        edges: l
            .iter()
            .map(|e| match *e {
                OutlineEdge::Line { a, b } => Edge::Line { a, b },
                OutlineEdge::Arc {
                    center,
                    radius,
                    start,
                    sweep,
                } => Edge::Arc {
                    center,
                    radius,
                    start,
                    sweep,
                },
            })
            .collect(),
        // (Found among no curves: an index that names none.)
        sources: vec![usize::MAX; l.len()],
    };
    FillShape {
        region: Region::from_loops(lp(&last.outer), last.holes.iter().map(|h| lp(h)).collect()),
        lost: false,
        curves: last.curves.clone(),
        crossed: last.crossed,
        parts: last.parts,
    }
}

impl Editor {
    /// The last shapes of the drawing's lost fills, as its file kept them (#464): they show
    /// as they did before it was saved. Taken out of the drawing (kept here alone, and
    /// written again by [`doc_as_saved`](Self::doc_as_saved)).
    pub(crate) fn seed_last_fill_shapes(&mut self) {
        for (id, last) in self.doc.take_last_shapes() {
            self.last_fill_shapes.insert(id, fill_shape_of(&last));
        }
    }

    /// The fills whose [`last`](Fill::last) shape isn't what saving now should write: a lost
    /// fill's last shape (the one it shows, or for a shape's fill closed across a gap, the one
    /// it had when last found), and nothing for any other (#464).
    pub(crate) fn last_shapes_to_save(
        &mut self,
    ) -> Vec<(FillId, Option<std::sync::Arc<drift_core::LastShape>>)> {
        // (No fill shows a last shape when none has one.)
        if self.last_fill_shapes.is_empty() && self.doc.fills().all(|(_, f)| f.last.is_none()) {
            return Vec::new();
        }
        let shapes = self.fill_shapes();
        self.doc
            .fills()
            .filter_map(|(id, f)| {
                let want = shapes
                    .get(&id)
                    .filter(|s| s.lost)
                    .and_then(|_| self.last_fill_shapes.get(&id))
                    .map(last_shape_of);
                (f.last.as_deref() != want.as_ref()).then(|| (id, want.map(std::sync::Arc::new)))
            })
            .collect()
    }
}

impl Editor {
    /// Wall poché `id`'s shape: its cluster's outline and holes, or its last shape marked
    /// lost when the outline can't be found. None if it never had one.
    fn poche_shape(&mut self, id: FillId) -> Option<FillShape> {
        let Some(region) = self.wall_fill_region(id) else {
            return self.last_shape_lost(id);
        };
        let mut curves: Vec<EntityId> = region_curves_of(&self.doc, id);
        curves.sort_unstable();
        let shape = FillShape::found(region, curves);
        self.last_fill_shapes.insert(id, shape.clone());
        Some(shape)
    }

    /// Fill `id`'s last shape, marked lost. None if it never had one.
    fn last_shape_lost(&self, id: FillId) -> Option<FillShape> {
        self.last_fill_shapes.get(&id).map(|last| FillShape {
            lost: true,
            ..last.clone()
        })
    }

    /// The drawing's areas and the entity of each of their curve indices, found only if
    /// `needed`: none otherwise.
    fn regions_if(&mut self, needed: bool) -> (crate::editor::Regions, Rc<Vec<EntityId>>) {
        if needed {
            (self.regions(), self.region_ids())
        } else {
            (Default::default(), Rc::new(Vec::new()))
        }
    }

    /// [`Areas`] of what [`regions_if`](Self::regions_if) gave: the drawing's kept maps if
    /// they were `needed`, else maps of none.
    fn areas_if<'a>(
        &self,
        needed: bool,
        regions: &'a crate::editor::Regions,
        ids: &'a Rc<Vec<EntityId>>,
    ) -> Areas<'a> {
        if needed {
            self.areas_of(regions, ids)
        } else {
            Areas::new(regions, ids)
        }
    }

    /// Tell of what an edit did to fills: a notice, unless the edit already has one, and
    /// the changes for the agent's result.
    fn note_fill_changes(&mut self, changes: Vec<FillChange>) {
        if changes.is_empty() {
            return;
        }
        if !self.out.has_message() {
            let text = self.describe_fill_changes(&changes);
            self.out.inform(text);
        }
        self.out.fill_changes.extend(changes);
    }

    /// The fills' regions as they were last found, if they have been.
    pub(crate) fn fill_shapes_last(&self) -> Option<&BTreeMap<FillId, FillShape>> {
        Some(&self.fill_shapes.as_ref()?.shapes)
    }

    /// Every fill's region, as of the current document revision.
    pub fn fill_shapes(&mut self) -> Rc<BTreeMap<FillId, FillShape>> {
        let revision = self.doc.revision();
        if let Some(cache) = &self.fill_shapes
            && cache.revision == revision
        {
            return cache.shapes.clone();
        }
        // The shapes as an edit found them, for a drag to move along.
        if let Some(cache) = &self.fill_shapes
            && self.doc.in_transaction()
            && cache.serial.is_none()
            && cache.revision == self.doc.revision_at_begin()
            && self
                .fill_shapes_at_begin
                .as_ref()
                .is_none_or(|(serial, _)| *serial != self.doc.transaction_serial())
        {
            self.fill_shapes_at_begin = Some((self.doc.transaction_serial(), cache.shapes.clone()));
        }
        // The last edit's fills follow it once its areas are found (on a thread): until
        // then they show as they were before it, unless one is new to the drawing. (A fill
        // that had no shape then has none now: it isn't new.)
        if self.areas.pending.is_some() {
            let stale = (!self.doc.in_transaction())
                .then_some(self.fill_shapes.as_ref())
                .flatten()
                .filter(|cache| {
                    self.doc
                        .fills()
                        .all(|(id, _)| cache.fills.binary_search(&id).is_ok())
                })
                .map(|cache| {
                    let shapes = cache
                        .shapes
                        .iter()
                        .filter(|(id, _)| self.doc.fill(**id).is_some())
                        .map(|(id, s)| (*id, s.clone()))
                        .collect::<BTreeMap<_, _>>();
                    (shapes, cache.fills.clone())
                });
            if let Some((mut shapes, fills)) = stale {
                // A wall cluster's poché knows its own outline, found at once: shown as it
                // was before the edit, it would sit askew on the walls' new faces for the
                // frames until the areas are in.
                if self.doc.has_walls() {
                    let walls = self.wall_owners();
                    let pochés: Vec<FillId> = shapes
                        .keys()
                        .copied()
                        .filter(|id| walls.fills.contains_key(id))
                        .collect();
                    for id in pochés {
                        match self.poche_shape(id) {
                            Some(shape) => shapes.insert(id, shape),
                            None => shapes.remove(&id),
                        };
                    }
                }
                let shapes = Rc::new(shapes);
                self.fill_shapes = Some(FillShapesCache {
                    revision,
                    structure: self.doc.structure(),
                    serial: None,
                    shapes: shapes.clone(),
                    fills,
                });
                return shapes;
            }
            self.settle_areas();
        }
        // (Settling changes the fills.)
        let revision = self.doc.revision();
        let fills: Vec<(FillId, Fill)> = self.doc.fills().map(|(id, f)| (id, f.clone())).collect();
        let fill_ids = Rc::new(fills.iter().map(|(id, _)| *id).collect());
        let walls = self.doc.has_walls().then(|| self.wall_owners());
        // During a drag the revision changes every frame. A click-fill none of whose curves
        // moved keeps the area found before (finding the drawing's areas takes far longer
        // than a frame); every area is found again once the transaction ends.
        let mut kept = self.kept_fill_shapes();
        let none = self.moved_fill_shapes(&fills, &mut kept);
        // The drawing's areas are found only when a fill needs them (not for shapes' fills
        // and walls' pochés, which know their own).
        let needs_areas = fills.iter().any(|(id, f)| {
            f.path.is_none()
                && !is_poche(walls.as_deref(), *id)
                && !kept.contains_key(id)
                && !none.contains(id)
        });
        let (regions, ids) = self.regions_if(needs_areas);
        let areas = self.areas_if(needs_areas, &regions, &ids);
        let mut solid = None;
        let mut out = BTreeMap::new();
        for (id, fill) in fills {
            // A wall cluster's poché: its outline and holes, known exactly (nothing else in
            // the drawing is looked at).
            if is_poche(walls.as_deref(), id) {
                if let Some(shape) = self.poche_shape(id) {
                    out.insert(id, shape);
                }
                continue;
            }
            // A shape's fill (of a path) is the area inside that path alone.
            if let Some(pid) = fill.path
                && let Some(curves) = self.doc.path(pid).map(|p| sorted(&p.curves))
            {
                let solid = solid.get_or_insert_with(|| self.solid_curves());
                let shape = self
                    .path_region_and_holes(pid, solid)
                    .map(|(region, holes)| {
                        // (Its holes as of the last edit, not part-way through one.)
                        if !self.doc.in_transaction() {
                            self.shape_holes.insert(id, holes);
                        }
                        FillShape::found(region, curves)
                    });
                if let Some(shape) = shape {
                    self.fill_crossed.insert(id, false);
                    self.last_fill_shapes.insert(id, shape.clone());
                    out.insert(id, shape);
                } else if let Some(region) = self.open_path_region(pid) {
                    // Its path is open with nothing closed round it: it shows its outline
                    // closed straight across the gap, found from the drawing alone (so the
                    // same once saved and opened again) until the ends meet.
                    let curves =
                        sorted(&self.doc.path(pid).map_or(Vec::new(), |p| p.curves.clone()));
                    out.insert(
                        id,
                        FillShape {
                            region,
                            lost: true,
                            curves,
                            crossed: false,
                            parts: 0,
                        },
                    );
                } else if let Some(last) = self.last_shape_lost(id) {
                    // (An outline open in more than one place: its last shape.)
                    out.insert(id, last);
                }
                continue;
            }
            if let Some(shape) = kept.remove(&id) {
                out.insert(id, shape);
                continue;
            }
            if none.contains(&id) {
                continue;
            }
            // A curve drawn across a fill cuts its outline into pieces: the fill keeps its
            // whole area, found again without the curves that cross it.
            let uncrossed = if areas.exact(&fill).is_none() {
                let solid = solid.get_or_insert_with(|| self.solid_curves());
                self.uncrossed_region(id, &fill, solid)
            } else {
                None
            };
            let near = || {
                self.fill_near_points.set(self.fill_near_points.get() + 1);
                self.last_fill_shapes
                    .get(&id)
                    .map(|s| crate::editor::interior_point(&s.region, s.region.centroid))
            };
            let found = uncrossed.or_else(|| {
                areas
                    .find(&fill, near)
                    .map(|r| FillShape::found(r.clone(), curves_of(&fill, r, &ids)))
            });
            if let Some(mut shape) = found {
                if fill.divided {
                    shape.parts = parts_of(&shape.region, &regions).len();
                }
                self.fill_crossed.insert(id, shape.crossed);
                self.last_fill_shapes.insert(id, shape.clone());
                out.insert(id, shape);
            } else if let Some(last) = self.last_shape_lost(id) {
                out.insert(id, last);
            } else if let Some(r) = areas.at(fill.seed) {
                out.insert(
                    id,
                    FillShape {
                        curves: curves_of(&fill, r, &ids),
                        region: r.clone(),
                        lost: true,
                        crossed: false,
                        parts: 0,
                    },
                );
            }
        }
        let out = Rc::new(out);
        // (Fills gone since are let go: the memo would otherwise grow for as long as the
        // window is open.)
        self.uncrossed_memo
            .get_mut()
            .retain(|id, _| self.doc.fill(*id).is_some());
        self.fill_shapes = Some(FillShapesCache {
            revision,
            structure: self.doc.structure(),
            serial: self
                .doc
                .in_transaction()
                .then(|| self.doc.transaction_serial()),
            shapes: out.clone(),
            fills: fill_ids,
        });
        out
    }

    /// The click-fills' shapes from the last [`fill_shapes`](Self::fill_shapes) that still
    /// hold inside the open transaction: found in it or just before it began, with nothing
    /// added, removed or restyled since and none of the fill's curves moved.
    fn kept_fill_shapes(&self) -> BTreeMap<FillId, FillShape> {
        let Some(cache) = &self.fill_shapes else {
            return BTreeMap::new();
        };
        let current = self.doc.in_transaction()
            && cache.structure == self.doc.structure()
            && (cache.serial == Some(self.doc.transaction_serial())
                || (cache.serial.is_none() && cache.revision == self.doc.revision_at_begin()));
        if !current {
            return BTreeMap::new();
        }
        let moved = |curves: &[EntityId]| {
            curves.iter().any(|c| self.doc.touched_in_transaction(*c))
                || self
                    .doc
                    .defining_points(curves.iter().copied())
                    .iter()
                    .any(|p| self.doc.touched_in_transaction(*p))
        };
        // (A shape's area also changes with what is drawn or moved inside it: kept only when
        // nothing near it changed.)
        // (Found only if a shape's own curves are untouched: a drag of everything touches
        // every curve.)
        let boxes = std::cell::OnceCell::new();
        cache
            .shapes
            .iter()
            .filter(|(id, s)| {
                self.doc.fill(**id).is_some_and(|f| {
                    f.path.is_none()
                        || (!s.lost && self.shape_untouched(&s.curves, &s.region.bounds, &boxes))
                })
            })
            .filter(|(_, s)| !moved(&s.curves))
            .map(|(id, s)| (*id, s.clone()))
            .collect()
    }

    /// During a drag: the area fills (`fills`, not in `kept`) whose outline the drag moved
    /// along with everything round it (as far as the outline's box reaches, where it was and
    /// where it is), all by the same offset, take the shape they had when it began moved by
    /// that offset: the area found among the moved curves, without finding the drawing's
    /// areas again every frame (#253). Anything else near (a curve left behind, reshaped or
    /// moved otherwise) and the fill's area is found again.
    ///
    /// Returns the area fills that had no area when the drag began and have none now: the
    /// drag moved the whole drawing as one, which changes no area.
    fn moved_fill_shapes(
        &self,
        fills: &[(FillId, Fill)],
        kept: &mut BTreeMap<FillId, FillShape>,
    ) -> BTreeSet<FillId> {
        let Some((serial, base)) = &self.fill_shapes_at_begin else {
            return BTreeSet::new();
        };
        if !self.doc.in_transaction() || *serial != self.doc.transaction_serial() {
            return BTreeSet::new();
        }
        let moves = TransactionMoves::of(self);
        self.keep_fills_carried(fills, base, &moves, kept);
        self.keep_fills_until_areas_are_found(fills, base, kept);
        self.keep_fills_without_area(fills, base, &moves, kept)
    }

    /// Whether the open transaction left a fill's outline, seed and shape as they were.
    /// (A fill whose outline, seed or shape the edit changed is found again; a hatch
    /// carried along with its outline only moved its pattern.)
    fn fill_as_it_was(&self, id: FillId, fill: &Fill) -> bool {
        self.doc.fill_before_transaction(id).is_some_and(|was| {
            was.boundary == fill.boundary && was.seed == fill.seed && was.path == fill.path
        })
    }

    /// [`moved_fill_shapes`](Self::moved_fill_shapes), first: the area fills the drag
    /// [carried](TransactionMoves::carried) along with everything round them take the shape
    /// they had when it began (`base`), moved as far.
    fn keep_fills_carried(
        &self,
        fills: &[(FillId, Fill)],
        base: &BTreeMap<FillId, FillShape>,
        moves: &TransactionMoves<'_>,
        kept: &mut BTreeMap<FillId, FillShape>,
    ) {
        let mut others: Option<(DVec2, drift_geom::BoxIndex)> = None;
        for (id, fill) in fills {
            if fill.path.is_some() || kept.contains_key(id) || !self.fill_as_it_was(*id, fill) {
                continue;
            }
            let Some(shape) = base.get(id).filter(|s| !s.lost) else {
                continue;
            };
            let Some(offset) = moves.carried(shape, &mut others) else {
                continue;
            };
            kept.insert(
                *id,
                FillShape {
                    region: shape.region.moved(offset),
                    ..shape.clone()
                },
            );
        }
    }

    /// [`moved_fill_shapes`](Self::moved_fill_shapes), second: on a big drawing, whose areas
    /// are found off the edit path, a fill the drag reshapes round keeps the shape it had
    /// when the drag began until the drag ends: finding the drawing's areas takes far longer
    /// than a frame, and they are found (on a thread) once it is let go, as for any edit.
    fn keep_fills_until_areas_are_found(
        &self,
        fills: &[(FillId, Fill)],
        base: &BTreeMap<FillId, FillShape>,
        kept: &mut BTreeMap<FillId, FillShape>,
    ) {
        if !self.areas_off_the_edit_path() {
            return;
        }
        for (id, fill) in fills {
            if fill.path.is_none()
                && !kept.contains_key(id)
                && self.fill_as_it_was(*id, fill)
                && let Some(shape) = base.get(id).filter(|s| !s.lost)
            {
                kept.insert(*id, shape.clone());
            }
        }
    }

    /// [`moved_fill_shapes`](Self::moved_fill_shapes), last: the rest (with no area when the
    /// drag began, or keeping a lost one's last shape) stay so if the whole drawing moved as
    /// one: every point of a curve by the same offset. On a big drawing, whose areas are
    /// found off the edit path, they stay so until the drag ends whatever moved: they are
    /// looked for again then. Returns those with no area.
    fn keep_fills_without_area(
        &self,
        fills: &[(FillId, Fill)],
        base: &BTreeMap<FillId, FillShape>,
        moves: &TransactionMoves<'_>,
        kept: &mut BTreeMap<FillId, FillShape>,
    ) -> BTreeSet<FillId> {
        let mut none = BTreeSet::new();
        let rest: Vec<FillId> = fills
            .iter()
            .filter(|(id, f)| {
                f.path.is_none() && !kept.contains_key(id) && self.fill_as_it_was(*id, f)
            })
            .filter(|(id, _)| base.get(id).is_none_or(|s| s.lost))
            .map(|(id, _)| *id)
            .collect();
        if rest.is_empty() {
            return none;
        }
        let offset = moves.whole_drawing_offset();
        if offset.is_none() && !self.areas_off_the_edit_path() {
            return none;
        }
        for id in rest {
            match base.get(&id) {
                Some(shape) => {
                    kept.insert(
                        id,
                        FillShape {
                            region: offset.map_or_else(
                                || shape.region.clone(),
                                |offset| shape.region.moved(offset),
                            ),
                            ..shape.clone()
                        },
                    );
                }
                None => {
                    none.insert(id);
                }
            }
        }
        none
    }

    /// Keep each fill on its area as an edit changes it, inside the edit's open transaction
    /// (so undo takes it back with the edit): when the edit replaced or split curves of a
    /// fill's outline, the area's new outline becomes the fill's, and a seed the edit left
    /// outside the area (a moved corner, a fillet over it) moves back in.
    ///
    /// A fill the edit left covering several areas (a curve drawn across it, a split that
    /// made a junction) is kept whole and flagged as [`divided`](Fill::divided), or, with
    /// [`follow_divided_fills`](drift_core::DrawingRules::follow_divided_fills), takes the area around its
    /// seed. One that was already kept whole across curves stays so. When the edit deleted
    /// or reshaped curves of its outline and no area has what is left of it, the fill takes
    /// the area around its seed (#120, #101), or goes if there is none. A shape's fill whose
    /// outline, or a hole's, the edit cut open takes the area around it that what is left of
    /// its outline still bounds (#201), or keeps its last shape. What happened beyond
    /// following an outline is noted in [`fill_changes`](Editor::fill_changes) and the
    /// notice.
    pub(crate) fn follow_fills(&mut self) {
        self.follow_rooms();
        if self.doc.fills().next().is_none() {
            return;
        }
        let fills: Vec<(FillId, Fill)> = self.doc.fills().map(|(id, f)| (id, f.clone())).collect();
        let walls = self.doc.has_walls().then(|| self.wall_owners());
        let insides = self.shape_insides(&fills, walls.as_deref());
        // (Closed shapes' fills, unless the edit cut a hole of theirs open, and walls'
        // pochés don't need the drawing's areas.)
        let needs_areas = fills.iter().any(|(id, _)| {
            !is_poche(walls.as_deref(), *id) && insides.get(id).is_none_or(|(_, _, opened)| *opened)
        });
        let (regions, ids) = self.regions_if(needs_areas);
        let areas = self.areas_if(needs_areas, &regions, &ids);
        let mut solid = None;
        let mut created: Option<Vec<EntityId>> = None;
        let mut changes = Vec::new();
        // Fills whose outline this edit changed.
        let mut moved: HashSet<FillId> = HashSet::new();
        // Area fills the edit made or touched: they become shapes where their outline makes
        // one (#202).
        let mut touched: Vec<FillId> = Vec::new();
        for (id, fill) in fills {
            // (Walls keep their pochés themselves.)
            if is_poche(walls.as_deref(), id) {
                continue;
            }
            if let Some(pid) = fill.path
                && let Some(curves) = self.doc.path(pid).map(|p| sorted(&p.curves))
            {
                let inside = insides.get(&id);
                if self.follow_shape_fill(id, &fill, curves, inside, &areas, &mut changes) {
                    moved.insert(id);
                    touched.push(id);
                }
                continue;
            }
            let edit = self.fill_edit(id, &fill);
            let followed =
                self.area_fill_followed(id, &fill, &edit, &areas, &mut solid, &mut created);
            let (mut followed, region, crossed) = match followed {
                AreaFollowed::Onto {
                    fill,
                    region,
                    crossed,
                    change,
                } => {
                    changes.extend(change);
                    (fill, region, crossed)
                }
                AreaFollowed::Gone => {
                    self.doc.remove_fill(id);
                    changes.push(FillChange::Dropped { id });
                    continue;
                }
                AreaFollowed::Left => continue,
            };
            followed.seed = crate::editor::interior_point(&region, fill.seed);
            if followed.boundary != fill.boundary {
                moved.insert(id);
            }
            if edit.shifted
                || edit.deleted
                || followed.boundary != fill.boundary
                || self.doc.fill_created_in_transaction(id)
            {
                touched.push(id);
            }
            self.doc.set_fill(id, followed);
            self.fill_crossed.insert(id, crossed);
        }
        self.merge_fills_on_one_outline(&moved, &mut changes);
        self.make_shapes(&touched, walls.as_deref(), &mut changes);
        self.note_fill_changes(changes);
    }

    /// The inside of each closed shape's outline, with its holes, and whether the edit cut
    /// one of them open, by the shape's fill (of `fills`; not `walls`' pochés).
    /// (A shape the edit left alone, with nothing changed near it, is as last found:
    /// only the others are found again, among the drawing's solid curves found once.)
    fn shape_insides(
        &self,
        fills: &[(FillId, Fill)],
        walls: Option<&drift_core::walls::Owners>,
    ) -> HashMap<FillId, ShapeInside> {
        // (Found only if a shape's own curves are untouched: a drag of everything touches
        // every curve.)
        let boxes = std::cell::OnceCell::new();
        let mut shape_solid: Option<Rc<SolidCurves>> = None;
        let mut insides: HashMap<FillId, ShapeInside> = HashMap::new();
        for (id, f) in fills {
            if is_poche(walls, *id) {
                continue;
            }
            let Some((pid, path)) = f
                .path
                .and_then(|pid| Some((pid, self.doc.path(pid)?)))
                .filter(|(_, p)| p.closed)
            else {
                continue;
            };
            let curves = sorted(&path.curves);
            if let (Some(last), Some(holes)) =
                (self.last_fill_shapes.get(id), self.shape_holes.get(id))
                && !last.lost
                && last.curves == curves
                && self.shape_untouched(&curves, &last.region.bounds, &boxes)
            {
                insides.insert(*id, (last.region.clone(), holes.clone(), false));
                continue;
            }
            let solid = shape_solid.get_or_insert_with(|| self.solid_curves());
            if let Some((region, holes)) = self.path_region_and_holes(pid, solid) {
                let opened = self.shape_hole_opened(*id, &region, &holes);
                insides.insert(*id, (region, holes, opened));
            }
        }
        insides
    }

    /// [`follow_fills`](Self::follow_fills) for a shape's fill (`curves`: its path's,
    /// sorted; `inside`: its [`shape_insides`](Self::shape_insides), if its path is closed).
    /// A shape's fill keeps to its path: its outline is the path's curves, it is never
    /// divided, and its seed stays inside.
    ///
    /// Returns whether it became an area fill: its outline, or a hole's, was cut open.
    fn follow_shape_fill(
        &mut self,
        id: FillId,
        fill: &Fill,
        curves: Vec<EntityId>,
        inside: Option<&ShapeInside>,
        areas: &Areas<'_>,
        changes: &mut Vec<FillChange>,
    ) -> bool {
        if let Some((_, holes, _)) = inside {
            self.shape_holes.insert(id, holes.clone());
        }
        let mut followed = fill.clone();
        followed.divided = false;
        let opened = inside.is_none_or(|(_, _, opened)| *opened);
        // Its outline, or a hole's, cut open (a ring trimmed through, #201): no
        // longer a shape, it is the area fill of the area that what is left still
        // closes around it.
        if opened && let Some(r) = self.open_shape_area(id, fill, &curves, areas.regions, areas.ids)
        {
            followed.path = None;
            followed.boundary = outline_of(r, areas.ids);
            followed.seed = crate::editor::interior_point(r, fill.seed);
            changes.push(FillChange::Refound {
                id,
                before: self.last_fill_shapes.get(&id).map(|s| s.region.area),
                after: r.area,
            });
            self.last_fill_shapes.insert(
                id,
                FillShape::found(r.clone(), curves_of(&followed, r, areas.ids)),
            );
            self.doc.set_fill(id, followed);
            self.fill_crossed.insert(id, false);
            return true;
        }
        followed.boundary = curves.clone();
        if let Some((region, _, _)) = inside {
            followed.seed = crate::editor::interior_point(region, fill.seed);
            // Kept for the next edit whether or not a frame is drawn in between
            // (the assistant's edits).
            self.last_fill_shapes
                .insert(id, FillShape::found(region.clone(), curves));
        } else if fill
            .path
            .and_then(|pid| self.doc.path_before_transaction(pid))
            .is_some_and(|p| p.closed)
        {
            // Cut open with nothing closed around it: it keeps its last shape until
            // the ends meet again, and says so.
            changes.push(FillChange::Opened { id });
        }
        self.doc.set_fill(id, followed);
        self.fill_crossed.insert(id, false);
        false
    }

    /// What the open edit did to area fill `id`'s outline, and what was known of the fill
    /// before it.
    fn fill_edit(&self, id: FillId, fill: &Fill) -> FillEdit {
        let reshaped = fill
            .boundary
            .iter()
            .any(|e| self.doc.reshaped_in_transaction(*e));
        let deleted = fill.boundary.iter().any(|e| !self.doc.contains(*e));
        let shifted = reshaped
            || self
                .doc
                .defining_points(fill.boundary.iter().copied())
                .iter()
                .any(|p| self.doc.reshaped_in_transaction(*p));
        let last = self.last_fill_shapes.get(&id);
        FillEdit {
            reshaped,
            deleted,
            shifted,
            before: last.map(|s| s.region.area),
            near: last.map(|s| crate::editor::interior_point(&s.region, s.region.centroid)),
            was_crossed: self.fill_crossed.get(&id).copied(),
            holes_before: last
                .map(|s| {
                    s.curves
                        .iter()
                        .copied()
                        .filter(|c| fill.boundary.binary_search(c).is_err())
                        .collect()
                })
                .unwrap_or_default(),
        }
    }

    /// The area an edit left area fill `id` on, and the fill as it is then: the one bounded
    /// by exactly its curves; else its whole area across the curves that cross it, or the
    /// part of that around its seed; else the one its outline became; else, its outline
    /// gone, the one its last shape was in; else, its outline reshaped, the one around its
    /// seed. Changes nothing: [`follow_fills`](Self::follow_fills) does, by what this gives.
    fn area_fill_followed(
        &self,
        id: FillId,
        fill: &Fill,
        edit: &FillEdit,
        areas: &Areas<'_>,
        solid: &mut Option<Rc<SolidCurves>>,
        created: &mut Option<Vec<EntityId>>,
    ) -> AreaFollowed {
        // It takes one area's outline: no longer divided.
        let onto = |r: &Region, change: Option<FillChange>| AreaFollowed::Onto {
            fill: Fill {
                boundary: outline_of(r, areas.ids),
                divided: false,
                ..fill.clone()
            },
            region: r.clone(),
            crossed: false,
            change,
        };
        let refound = |r: &Region| FillChange::Refound {
            id,
            before: edit.before,
            after: r.area,
        };
        if let Some(r) = areas.exact(fill) {
            return onto(r, None);
        }
        if let Some((whole, outline)) = self.whole_across_curves(id, fill, edit, solid, created) {
            return self.whole_or_part(id, fill, edit, areas, whole, outline);
        }
        if let Some(r) = areas
            .successor(fill)
            // What is left of an outline the edit deleted curves of may bound another
            // area (a shape in its corner): not one the fill's seed isn't in (#135).
            .filter(|r| !edit.deleted || r.contains(fill.seed))
        {
            return onto(r, None);
        }
        if edit.shifted
            && let Some(r) = edit.near.and_then(|p| areas.sharing_at(p, fill))
        {
            // Its outline is gone (a shape it was bounded by moved off the area, or it
            // moved off another): it follows the shape it was in.
            return onto(r, edit.deleted.then(|| refound(r)));
        }
        if edit.reshaped
            && let Some(r) = region_at(areas.regions, fill.seed)
        {
            return onto(r, Some(refound(r)));
        }
        if edit.reshaped && edit.deleted {
            AreaFollowed::Gone
        } else {
            AreaFollowed::Left
        }
    }

    /// Area fill `id`'s whole area when curves cross it: found without them, unless that
    /// takes in a hole the edit cut open; else, its outline reshaped, found among what is
    /// left of it and the curves the edit made (then with its new outline).
    /// `solid` and `created` are the drawing's solid curves and the curves the edit made,
    /// found when first needed.
    fn whole_across_curves(
        &self,
        id: FillId,
        fill: &Fill,
        edit: &FillEdit,
        solid: &mut Option<Rc<SolidCurves>>,
        created: &mut Option<Vec<EntityId>>,
    ) -> Option<(Region, Option<Vec<EntityId>>)> {
        self.uncrossed_region(id, fill, solid.get_or_insert_with(|| self.solid_curves()))
            .filter(|s| !edit.floods_hole(&self.doc, &s.curves))
            .map(|s| (s.region, None))
            .or_else(|| {
                if !edit.reshaped {
                    return None;
                }
                let created = created.get_or_insert_with(|| {
                    self.doc
                        .created_in_transaction()
                        .into_iter()
                        .filter(|e| self.doc.get(*e).is_some_and(|e| !e.kind.is_point()))
                        .collect()
                });
                let solid = solid.get_or_insert_with(|| self.solid_curves());
                self.reshaped_whole(fill, solid, created)
                    .map(|(r, o)| (r, Some(o)))
            })
    }

    /// What becomes of area fill `id` when curves cross its `whole` area (`outline`: its
    /// new outline, if the edit reshaped it): it keeps the whole, flagged as divided if the
    /// edit is what divided it, or takes the part around its seed.
    fn whole_or_part(
        &self,
        id: FillId,
        fill: &Fill,
        edit: &FillEdit,
        areas: &Areas<'_>,
        whole: Region,
        outline: Option<Vec<EntityId>>,
    ) -> AreaFollowed {
        let at_seed = region_at(areas.regions, fill.seed)
            .filter(|r| r.area < whole.area * (1.0 - drift_core::tolerance::SAME));
        let newly = at_seed.is_some()
            && edit.was_crossed == Some(false)
            && !fill.divided
            && !self.doc.fill_created_in_transaction(id);
        let mut followed = fill.clone();
        // A curve drawn across an intact outline never shrinks its fill: it keeps
        // its whole area, marked as covering several. The preference to follow the
        // seed applies only when the edit cut the outline itself (`reshaped`).
        if newly
            && self.doc.rules().follow_divided_fills
            && edit.reshaped
            && let Some(part) = at_seed
        {
            followed.boundary = outline_of(part, areas.ids);
            return AreaFollowed::Onto {
                fill: followed,
                region: part.clone(),
                crossed: false,
                change: Some(FillChange::Refound {
                    id,
                    before: edit.before,
                    after: part.area,
                }),
            };
        }
        if let Some(outline) = outline {
            followed.boundary = outline;
        }
        let crossed = at_seed.is_some();
        let change = if !crossed {
            followed.divided = false;
            edit.deleted.then_some(FillChange::Refound {
                id,
                before: edit.before,
                after: whole.area,
            })
        } else if newly {
            followed.divided = true;
            Some(FillChange::Divided {
                id,
                parts: parts_of(&whole, areas.regions).len(),
            })
        } else {
            None
        };
        AreaFollowed::Onto {
            fill: followed,
            region: whole,
            crossed,
            change,
        }
    }

    /// Fills the edit brought onto one area (two filled shapes trimmed into one outline,
    /// the wall between two filled rooms deleted): the one drawn on top keeps it, the
    /// others go. Only where the edit changed the outline of one of them (`moved`).
    fn merge_fills_on_one_outline(
        &mut self,
        moved: &HashSet<FillId>,
        changes: &mut Vec<FillChange>,
    ) {
        let mut by_outline: BTreeMap<Vec<EntityId>, Vec<FillId>> = BTreeMap::new();
        for id in self.fills_in_order() {
            if let Some(f) = self.doc.fill(id)
                && f.path.is_none()
            {
                by_outline.entry(f.boundary.clone()).or_default().push(id);
            }
        }
        for ids in by_outline.into_values() {
            let Some((&into, below)) = ids.split_last() else {
                continue;
            };
            if below.is_empty() || !ids.iter().any(|id| moved.contains(id)) {
                continue;
            }
            for &id in below {
                self.doc.remove_fill(id);
                changes.push(FillChange::Merged { id, into });
            }
        }
    }

    /// Delete entities inside an open transaction, as [`Document::delete`] does. A fill or
    /// hatch whose whole outline goes with them stays when the same outline is drawn again
    /// (a shape drawn twice, #134): it takes the copy that is left. Otherwise it goes with
    /// them.
    ///
    /// [`Document::delete`]: drift_core::Document::delete
    pub fn delete_curves(&mut self, ids: impl IntoIterator<Item = EntityId>) {
        // (Shapes' fills keep to their paths, which a delete takes apart: not those.)
        let shapes = self.fill_shapes();
        let areas: Vec<(FillId, Region)> = self
            .doc
            .fills()
            .filter(|(_, f)| f.path.is_none())
            .filter_map(|(id, _)| Some((id, shapes.get(&id)?.region.clone())))
            .collect();
        let fills: Vec<(FillId, Fill)> = areas
            .iter()
            .filter_map(|(id, _)| Some((*id, self.doc.fill(*id)?.clone())))
            .collect();
        self.doc.delete(ids);
        let gone: Vec<(FillId, Fill, Region)> = fills
            .into_iter()
            .zip(areas)
            .filter(|((id, _), _)| self.doc.fill(*id).is_none())
            .map(|((id, fill), (_, region))| (id, fill, region))
            .collect();
        if gone.is_empty() {
            return;
        }
        let regions = self.regions();
        let ids = self.region_ids();
        for (id, mut fill, was) in gone {
            let Some(twin) = region_at(&regions, fill.seed) else {
                continue;
            };
            let size = was.area.abs().sqrt().max(1.0);
            let same = (twin.area - was.area).abs() <= drift_core::tolerance::SAME * size * size
                && twin.centroid.distance(was.centroid) <= drift_core::tolerance::same(size);
            if same {
                fill.boundary = outline_of(twin, &ids);
                let _ = self.doc.insert_fill(id, fill);
            }
        }
    }

    /// A notice for what edits did to fills.
    fn describe_fill_changes(&self, changes: &[FillChange]) -> String {
        let units = self.doc.units();
        let what = |id: FillId| match self.doc.fill(id).map(|f| &f.kind) {
            Some(FillKind::Hatch(_)) => "A hatch",
            _ => "A fill",
        };
        let first = match &changes[0] {
            FillChange::Divided { id, parts } => format!(
                "{} now covers {parts} areas: it was kept whole. Pick it to fit it to one area \
                 or split it",
                what(*id)
            ),
            FillChange::Refound { id, before, after } => match before {
                Some(b) if (b - after).abs() > drift_core::tolerance::same(*after) => format!(
                    "{} now fills the area around its seed ({} → {})",
                    what(*id),
                    units.format_area(*b),
                    units.format_area(*after)
                ),
                _ => format!("{} now fills the area around its seed", what(*id)),
            },
            FillChange::Dropped { .. } => {
                "A fill or hatch was removed: no area is left around it".to_owned()
            }
            FillChange::Merged { id, into } => format!(
                "{} was removed: it came to cover the same area as {into}",
                what(*id)
            ),
            FillChange::Opened { id } => format!(
                "{} keeps its shape, closed straight across the gap: its outline was cut open \
                 and bounds no area",
                what(*id)
            ),
        };
        match changes.len() {
            1 => first,
            n => format!("{first} (and {} more fill changes)", n - 1),
        }
    }

    /// Find each closed shape's fill's area and holes again from the drawing, as after undo
    /// or redo: what the next edit tells a hole cut open by, and a shape left alone by, is
    /// then the drawing as it is, whether or not a frame is drawn in between.
    pub(crate) fn refresh_shape_fills(&mut self) {
        self.note_rooms();
        self.shape_holes.clear();
        let solid = self.solid_curves();
        let shapes: Vec<(FillId, PathId, Vec<EntityId>)> = self
            .doc
            .fills()
            .filter_map(|(id, f)| {
                let pid = f.path?;
                let path = self.doc.path(pid).filter(|p| p.closed)?;
                Some((id, pid, sorted(&path.curves)))
            })
            .collect();
        for (id, pid, curves) in shapes {
            match self.path_region_and_holes(pid, &solid) {
                Some((region, holes)) => {
                    self.shape_holes.insert(id, holes);
                    self.last_fill_shapes
                        .insert(id, FillShape::found(region, curves));
                }
                None => {
                    self.last_fill_shapes.remove(&id);
                }
            }
        }
    }

    /// Whether an area fill's outline (`boundary`, sorted) makes a shape (#202): it is one
    /// closed shape's outline, or a closed chain of free curves (each meeting the next at a
    /// shared end point; none a wall's, in another shape or round another fill). Else why
    /// not.
    pub(crate) fn shape_check(
        &self,
        index: &CurveUsers,
        id: FillId,
        boundary: &[EntityId],
    ) -> ShapeCheck {
        let Some(&first) = boundary.first() else {
            return ShapeCheck::Not(NotAShape::Crossing);
        };
        if self.doc.has_walls() && boundary.iter().any(|c| self.wall_of(*c).is_some()) {
            return ShapeCheck::Not(NotAShape::Walls);
        }
        if let Some(&pid) = index.paths.get(&first)
            && let Some(path) = self.doc.path(pid)
        {
            return if path.closed && sorted(&path.curves) == boundary {
                ShapeCheck::Path(pid)
            } else {
                ShapeCheck::Not(NotAShape::InAShape)
            };
        }
        if boundary.iter().any(|c| index.paths.contains_key(c)) {
            return ShapeCheck::Not(NotAShape::InAShape);
        }
        let shared = boundary
            .iter()
            .filter(|c| {
                index
                    .fills
                    .get(c)
                    .is_some_and(|fs| fs.iter().any(|f| *f != id))
            })
            .count();
        if shared > 0 {
            return ShapeCheck::Not(NotAShape::Shared(shared));
        }
        if let Some(chain) = self.closed_chain(boundary) {
            return ShapeCheck::Chain(chain);
        }
        // Ends that lie on each other but aren't one point: corners drawn up to each other
        // and not joined.
        let mut ends: Vec<EntityId> = boundary
            .iter()
            .filter_map(|c| curve_ends(&self.doc, *c))
            .flatten()
            .collect();
        ends.sort_unstable();
        let mut open: Vec<EntityId> = Vec::new();
        for chunk in ends.chunk_by(|a, b| a == b) {
            if chunk.len() == 1 {
                open.push(chunk[0]);
            }
        }
        let at = |p: EntityId| self.doc.point(p).ok();
        // (The regions' snap, for the whole drawing: a gap they close is a corner here.)
        let tol = drift_geom::regions::RegionTolerance::for_extent(index.extent).snap;
        let mut pairs = Vec::new();
        let mut left = open.clone();
        while let Some(a) = left.pop() {
            let Some(pa) = at(a) else { break };
            let Some(k) = left
                .iter()
                .position(|b| at(*b).is_some_and(|pb| pb.distance(pa) <= tol))
            else {
                return ShapeCheck::Not(NotAShape::Crossing);
            };
            pairs.push((a, left.swap_remove(k)));
        }
        if pairs.is_empty() || !left.is_empty() {
            ShapeCheck::Not(NotAShape::Crossing)
        } else {
            ShapeCheck::Not(NotAShape::Corners(pairs))
        }
    }

    /// Area fills that become shapes' fills after an edit, inside its open transaction
    /// (#202): of `touched` (made or changed by the edit), those whose outline is one closed
    /// shape, or a closed chain of free curves ([`shape_check`](Self::shape_check)), which
    /// becomes a shape; and any whose shape's outline the edit closed round it again (two
    /// shapes trimmed into one, #201). A shape keeps one fill: the one drawn on top. Only
    /// edits make shapes, never opening a drawing.
    fn make_shapes(
        &mut self,
        touched: &[FillId],
        walls: Option<&drift_core::walls::Owners>,
        changes: &mut Vec<FillChange>,
    ) {
        if self.importing {
            return;
        }
        let wall_fill = |f: FillId| walls.is_some_and(|w| w.fills.contains_key(&f));
        // Shapes the edit closed (again): their inside.
        let closed: Vec<(PathId, Vec<EntityId>, Region)> = self
            .doc
            .paths()
            .filter(|(pid, p)| {
                p.closed
                    && !walls
                        .is_some_and(|w| w.paths.contains_key(pid) || w.centres.contains_key(pid))
                    && (self.doc.path_created_in_transaction(*pid)
                        || self
                            .doc
                            .path_before_transaction(*pid)
                            .is_some_and(|b| !b.closed))
            })
            .map(|(pid, p)| (pid, sorted(&p.curves)))
            .collect::<Vec<_>>()
            .into_iter()
            .filter_map(|(pid, curves)| Some((pid, curves, self.path_region(pid)?)))
            .collect();
        // (Only shapes with no fill of their own take one: a shape cut open keeps its fill,
        // and an area fill inside it stays its own when it closes again.)
        let filled: HashSet<PathId> = self.doc.fills().filter_map(|(_, f)| f.path).collect();
        let closed: Vec<(PathId, Vec<EntityId>, Region)> = closed
            .into_iter()
            .filter(|(pid, _, _)| !filled.contains(pid))
            .collect();
        let mut candidates: Vec<FillId> = touched.to_vec();
        if !closed.is_empty() {
            candidates.extend(self.doc.fills().filter_map(|(f, fill)| {
                (fill.path.is_none()
                    && closed.iter().any(|(_, curves, _)| {
                        fill.boundary
                            .iter()
                            .any(|c| curves.binary_search(c).is_ok())
                    }))
                .then_some(f)
            }));
        }
        candidates.sort_unstable();
        candidates.dedup();
        if candidates.is_empty() {
            return;
        }
        let mut index = CurveUsers::of(&self.doc);
        for id in candidates {
            let Some(fill) = self.doc.fill(id).cloned().filter(|f| f.path.is_none()) else {
                continue;
            };
            if wall_fill(id) {
                continue;
            }
            let reclosed = closed
                .iter()
                .find(|(_, curves, inside)| {
                    inside.contains(fill.seed)
                        && fill
                            .boundary
                            .iter()
                            .any(|c| curves.binary_search(c).is_ok())
                })
                .map(|(pid, _, _)| *pid);
            let path = match reclosed {
                Some(pid) => pid,
                None => match self.shape_check(&index, id, &fill.boundary) {
                    ShapeCheck::Path(pid) => pid,
                    ShapeCheck::Chain(chain) => {
                        let Ok(pid) = self.doc.add_path(drift_core::Path {
                            curves: chain.clone(),
                            closed: true,
                        }) else {
                            continue;
                        };
                        for c in chain {
                            index.paths.insert(c, pid);
                        }
                        pid
                    }
                    ShapeCheck::Not(_) => continue,
                },
            };
            self.bind_to_shape(id, fill, path, changes);
        }
    }

    /// `curves` (sorted) in order round a closed chain, each meeting the next at a shared end
    /// point and every end shared by exactly two of them; or one whole circle or ellipse.
    fn closed_chain(&self, curves: &[EntityId]) -> Option<Vec<EntityId>> {
        let ends: Vec<(EntityId, Option<[EntityId; 2]>)> = curves
            .iter()
            .map(|c| (*c, curve_ends(&self.doc, *c)))
            .collect();
        if let [(c, None)] = ends[..] {
            return Some(vec![c]);
        }
        let mut at: HashMap<EntityId, Vec<EntityId>> = HashMap::new();
        for (c, e) in &ends {
            for p in (*e)? {
                at.entry(p).or_default().push(*c);
            }
        }
        if at.values().any(|cs| cs.len() != 2) {
            return None;
        }
        let ends: HashMap<EntityId, [EntityId; 2]> = ends
            .into_iter()
            .filter_map(|(c, e)| Some((c, e?)))
            .collect();
        let first = curves[0];
        let [start, mut point] = ends[&first];
        let mut chain = vec![first];
        let mut prev = first;
        while point != start {
            let next = *at[&point].iter().find(|c| **c != prev)?;
            if chain.len() > curves.len() {
                return None;
            }
            chain.push(next);
            let [a, b] = ends[&next];
            point = if a == point { b } else { a };
            prev = next;
        }
        (chain.len() == curves.len()).then_some(chain)
    }

    /// Make area fill `id` the fill of closed shape `path`, inside the open transaction. A
    /// shape keeps one fill: if it has one, the one drawn on top stays and the other goes.
    fn bind_to_shape(
        &mut self,
        id: FillId,
        mut fill: Fill,
        path: PathId,
        changes: &mut Vec<FillChange>,
    ) {
        let other = self
            .doc
            .fills()
            .find(|(f, o)| *f != id && o.path == Some(path))
            .map(|(f, _)| f);
        if let Some(other) = other {
            let order = self.fills_in_order();
            let pos = |f: FillId| order.iter().position(|o| *o == f);
            if pos(other) > pos(id) {
                self.doc.remove_fill(id);
                changes.push(FillChange::Merged { id, into: other });
                return;
            }
            self.doc.remove_fill(other);
            changes.push(FillChange::Merged {
                id: other,
                into: id,
            });
        }
        let Some(curves) = self.doc.path(path).map(|p| sorted(&p.curves)) else {
            return;
        };
        fill.path = Some(path);
        fill.boundary = curves;
        fill.divided = false;
        // (Its seed is already inside: its area is the shape's inside.)
        self.doc.set_fill(id, fill);
        self.fill_crossed.insert(id, false);
    }

    /// What kind of filled thing fill `id` is, for the Inspector and the status line: a
    /// shape, or an area fill and why it isn't a shape.
    pub fn fill_kind(&self, id: FillId) -> Result<(), NotAShape> {
        // (Asked every frame by the status line and the Inspector: kept per revision.)
        let revision = self.doc.revision();
        if let Some((r, f, kind)) = &*self.fill_kind_cache.borrow()
            && *r == revision
            && *f == id
        {
            return kind.clone();
        }
        let kind = self.find_fill_kind(id);
        *self.fill_kind_cache.borrow_mut() = Some((revision, id, kind.clone()));
        kind
    }

    fn find_fill_kind(&self, id: FillId) -> Result<(), NotAShape> {
        let fill = self.doc.fill(id).ok_or(NotAShape::Crossing)?;
        if self.doc.has_walls() && self.wall_owners().fills.contains_key(&id) {
            return Err(NotAShape::Wall);
        }
        if let Some(pid) = fill.path {
            return match self.doc.path(pid) {
                Some(p) if p.closed => Ok(()),
                _ => Err(NotAShape::Open),
            };
        }
        match self.shape_check(&CurveUsers::of(&self.doc), id, &fill.boundary) {
            ShapeCheck::Not(why) => Err(why),
            // (Found that way before shapes were made of outlines, and not edited since.)
            ShapeCheck::Path(_) | ShapeCheck::Chain(_) => Err(NotAShape::NotEdited),
        }
    }

    /// The picked fill, if it is the one fill picked and an area fill whose corners touch but
    /// aren't joined ([`join_corners`](Self::join_corners) applies).
    pub fn joinable_fill(&self) -> Option<FillId> {
        let [f] = self.selected_fills.iter().copied().collect::<Vec<_>>()[..] else {
            return None;
        };
        let Err(NotAShape::Corners(pairs)) = self.fill_kind(f) else {
            return None;
        };
        (!self.corners_to_join(pairs).is_empty()).then_some(f)
    }

    /// The corners among `pairs` that can be joined: not one a wall, an offset or an array
    /// made, which would be put back on a point of its own.
    fn corners_to_join(&self, mut pairs: Vec<(EntityId, EntityId)>) -> Vec<(EntityId, EntityId)> {
        pairs.retain(|(a, b)| !self.is_made(*a) && !self.is_made(*b));
        pairs
    }

    /// Join the corners of fill `id`'s outline that lie on each other but aren't one point
    /// (one undo step): its outline then makes a shape. Returns how many it joined.
    pub fn join_corners(&mut self, id: FillId) -> Result<usize, String> {
        let Err(NotAShape::Corners(pairs)) = self.fill_kind(id) else {
            return Err("Its outline has no corners to join".into());
        };
        let pairs = self.corners_to_join(pairs);
        if pairs.is_empty() {
            return Err(
                "Its corners are of copies or offsets, which follow their source: Detach to join \
                 them"
                    .into(),
            );
        }
        self.doc.begin();
        for (a, b) in &pairs {
            if let Err(e) = self.doc.join_points(*a, *b) {
                self.doc.rollback();
                return Err(e.to_string());
            }
        }
        if !self.commit("Join corners") {
            return Err(self
                .out
                .notice
                .take()
                .unwrap_or_else(|| "Joining its corners failed".into()));
        }
        Ok(pairs.len())
    }

    /// Whether the open edit cut open the outline of a hole in shape fill `id`: a curve that
    /// was round one of its holes when last found ([`shape_holes`](Editor::shape_holes)) was
    /// reshaped (trimmed, split) and is round none of `holes` now, the holes of the inside of
    /// its outline, `inside`. A hole moved, even across the outline, isn't cut open. With
    /// none found yet (a drawing just opened, no frame drawn), a whole circle or ellipse
    /// inside it that the edit made an arc of.
    fn shape_hole_opened(&self, id: FillId, inside: &Region, holes: &[EntityId]) -> bool {
        let opened = |c: &EntityId| {
            self.doc.reshaped_in_transaction(*c)
                && self.doc.contains(*c)
                && holes.binary_search(c).is_err()
        };
        if let Some(before) = self.shape_holes.get(&id) {
            return before.iter().any(opened);
        }
        let b = inside.bounds;
        self.doc
            .entities_touched_in_transaction()
            .into_iter()
            .filter(opened)
            .filter(|e| {
                self.doc
                    .entity_before_transaction(*e)
                    .is_some_and(|was| !was.kind.is_point() && was.kind.ends().is_none())
            })
            .filter_map(|e| self.doc.shape(e))
            .map(|s| s.bounds())
            .any(|s| b.contains(&s))
    }

    /// The area a shape's fill takes when an edit cut the shape's outline (`curves`, sorted)
    /// or a hole's open: the one around its seed, else around a point inside its last shape,
    /// if that area's outline still has some of the shape's curves.
    fn open_shape_area<'r>(
        &self,
        id: FillId,
        fill: &Fill,
        curves: &[EntityId],
        regions: &'r [Region],
        ids: &[EntityId],
    ) -> Option<&'r Region> {
        let near = self
            .last_fill_shapes
            .get(&id)
            .map(|s| crate::editor::interior_point(&s.region, s.region.centroid));
        let bounded_by_it = |r: &&Region| {
            r.outer
                .curves()
                .into_iter()
                .any(|i| curves.binary_search(&ids[i]).is_ok())
        };
        region_at(regions, fill.seed)
            .filter(bounded_by_it)
            .or_else(|| {
                near.and_then(|p| region_at(regions, p))
                    .filter(bounded_by_it)
            })
    }

    /// Fit a fill flagged as covering several areas to the one around its seed (one undo
    /// step).
    pub fn fit_fill_to_seed(&mut self, id: FillId) -> Result<(), String> {
        let fill = self
            .doc
            .fill(id)
            .cloned()
            .ok_or("That fill no longer exists")?;
        let regions = self.regions();
        let ids = self.region_ids();
        let r = region_at(&regions, fill.seed).ok_or("There is no closed area at its seed")?;
        let mut fitted = fill;
        fitted.boundary = outline_of(r, &ids);
        fitted.seed = crate::editor::interior_point(r, fitted.seed);
        fitted.divided = false;
        self.doc.begin();
        self.doc.set_fill(id, fitted);
        self.commit("Fit fill to its area");
        Ok(())
    }

    /// Split a fill covering several areas into one fill per area, in its style (one undo
    /// step). The area around its seed keeps the fill; the new fills and it are selected.
    pub fn split_fill(&mut self, id: FillId) -> Result<Vec<FillId>, String> {
        let fill = self
            .doc
            .fill(id)
            .cloned()
            .ok_or("That fill no longer exists")?;
        let shapes = self.fill_shapes();
        let whole = &shapes.get(&id).ok_or("That fill has no area")?.region;
        let regions = self.regions();
        let ids = self.region_ids();
        let parts = parts_of(whole, &regions);
        if parts.len() < 2 {
            return Err("It covers only one area".into());
        }
        let home = parts
            .iter()
            .position(|r| r.contains(fill.seed))
            .unwrap_or(0);
        self.doc.begin();
        let mut out = vec![id];
        for (k, part) in parts.iter().enumerate() {
            let mut piece = fill.clone();
            piece.boundary = outline_of(part, &ids);
            piece.seed = crate::editor::interior_point(part, part.centroid);
            piece.divided = false;
            if k == home {
                piece.seed = crate::editor::interior_point(part, fill.seed);
                self.doc.set_fill(id, piece);
            } else {
                let new = self.doc.add_fill(piece.clone());
                // (Its layer and look as the original's; `add_fill` put it on top.)
                piece.order = self.doc.fill(new).map_or(piece.order, |f| f.order);
                self.doc.set_fill(new, piece);
                let of = drift_core::ViewThing::Fill;
                self.doc.carry_thing(of(id), &[of(new)]);
                out.push(new);
            }
        }
        self.commit("Split fill");
        self.selection.clear();
        self.selected_region = None;
        self.selected_fills = out.iter().copied().collect();
        Ok(out)
    }

    /// Keep a fill flagged as covering several areas whole, and clear the flag (one undo
    /// step).
    pub fn keep_fill_whole(&mut self, id: FillId) {
        if let Some(mut fill) = self.doc.fill(id).cloned() {
            fill.divided = false;
            self.update_fill(id, fill);
        }
    }

    /// Before curve `id` is deleted while the area it bounds stays closed (a fillet or a
    /// chamfer taken off a corner, a curve of no length): take it out of fills' outlines so
    /// they stay, inside the open transaction.
    pub(crate) fn release_from_fills(&mut self, id: EntityId) {
        let holding: Vec<(FillId, Fill)> = self
            .doc
            .fills()
            .filter(|(_, f)| f.boundary.contains(&id))
            .map(|(fid, f)| (fid, f.clone()))
            .collect();
        for (fid, mut fill) in holding {
            fill.boundary.retain(|e| *e != id);
            if !fill.boundary.is_empty() {
                self.doc.set_fill(fid, fill);
            }
        }
    }

    /// Hatches whose whole outline was moved or turned as one in the open transaction move
    /// and turn with it, so the pattern stays where it was on the shape (a stretched or
    /// mirrored outline leaves its hatch alone). Worked out from the fills and outlines as
    /// the transaction found them, so it can run after every step of a drag.
    pub(crate) fn carry_hatches(&mut self) {
        if !self.doc.in_transaction() {
            return;
        }
        // (An array's copies have the source's hatch, turned as they are: they are given it
        // after. Told by its outline, a copy of a circle doesn't show how it is turned.)
        let owners = self.doc.has_arrays().then(|| self.wall_owners());
        let copied = |id: &FillId| {
            let of = owners.as_ref();
            of.is_some_and(|o| o.array_fills.contains_key(id))
        };
        let hatches: Vec<(FillId, Fill)> = self
            .doc
            .fills()
            .filter(|(id, _)| !copied(id))
            .filter(|(_, f)| matches!(f.kind, FillKind::Hatch(_)) && !f.boundary.is_empty())
            .map(|(id, f)| (id, f.clone()))
            .collect();
        let mut carried = BTreeSet::new();
        for (id, mut fill) in hatches {
            let Some(FillKind::Hatch(was)) = self.doc.fill_before_transaction(id).map(|f| f.kind)
            else {
                continue;
            };
            let Some((pivot, turn, shift)) = self.outline_motion(&fill.boundary) else {
                continue;
            };
            let rotor = drift_core::blocks::exact_rotor(turn.to_degrees());
            let FillKind::Hatch(h) = &mut fill.kind else {
                continue;
            };
            let origin = pivot + rotor.rotate(was.origin - pivot) + shift;
            let mut angle = was.angle + turn.to_degrees();
            if turn != 0.0 {
                // Kept in (-180, 180], rounded off the last bit a turn leaves.
                angle = (angle + 180.0).rem_euclid(360.0) - 180.0;
                if angle <= -180.0 {
                    angle += 360.0;
                }
                angle = (angle * 1e9).round() / 1e9;
            }
            if h.origin != origin || h.angle != angle {
                h.origin = origin;
                h.angle = angle;
                self.doc.set_fill(id, fill);
                carried.insert(id);
            }
        }
        let which = (self.doc.arrays())
            .filter(|(_, a)| a.made.fills.keys().any(|(_, f)| carried.contains(f)))
            .map(|(id, _)| id)
            .collect();
        drift_geom::arrays::regenerate_some(&mut self.doc, &which);
    }

    /// Set a hatch's pattern origin and angle (those given), as one undo step. False if
    /// `fill` isn't a hatch or nothing changed.
    pub fn align_hatch(&mut self, fill: FillId, origin: Option<DVec2>, angle: Option<f64>) -> bool {
        let Some(mut f) = self.doc.fill(fill).cloned() else {
            return false;
        };
        let FillKind::Hatch(h) = &mut f.kind else {
            return false;
        };
        let was = (h.origin, h.angle);
        if let Some(o) = origin {
            h.origin = o;
        }
        if let Some(a) = angle {
            let a = (a + 180.0).rem_euclid(360.0) - 180.0;
            h.angle = (if a <= -180.0 { a + 360.0 } else { a } * 1e9).round() / 1e9;
        }
        if (h.origin, h.angle) == was {
            return false;
        }
        self.doc.begin();
        self.doc.set_fill(fill, f);
        self.commit("Align hatch pattern")
    }

    /// Align a hatch to one of its outline's curves: the pattern runs along it, its origin
    /// on the curve's start (as a brick or tile course is set out along a wall). False if
    /// `curve` isn't one of the hatch's outline curves.
    pub fn align_hatch_to_edge(&mut self, fill: FillId, curve: EntityId) -> bool {
        let on_outline = self
            .doc
            .fill(fill)
            .is_some_and(|f| f.boundary.contains(&curve));
        let Some(shape) = self.doc.shape(curve).filter(|_| on_outline) else {
            return false;
        };
        let (start, along) = match shape {
            Shape::Line { a, b } => (a, b - a),
            other => match other.cubics(std::f64::consts::FRAC_PI_2).first() {
                Some(c) => (c[0], drift_core::shape::bezier_tangent(c, 0.0)),
                None => return false,
            },
        };
        if along.length_squared() <= 0.0 {
            return false;
        }
        let angle = along.y.atan2(along.x).to_degrees();
        self.align_hatch(fill, Some(start), Some(angle))
    }

    /// How `curves` were moved as one in the open transaction: turned by an angle (radians)
    /// about a pivot, then shifted. None if they didn't move, or didn't move rigidly (or
    /// were reshaped or made in it).
    fn outline_motion(&self, curves: &[EntityId]) -> Option<(DVec2, f64, DVec2)> {
        let position = |e: Option<drift_core::Entity>| match e?.kind {
            drift_core::EntityKind::Point(p) => Some(p),
            _ => None,
        };
        let mut pairs: Vec<(DVec2, DVec2)> = Vec::new();
        for c in curves {
            let before = self.doc.entity_before_transaction(*c)?;
            let now = self.doc.get(*c)?;
            if std::mem::discriminant(&before.kind) != std::mem::discriminant(&now.kind) {
                return None;
            }
            for (p, q) in before.kind.points().zip(now.kind.points()) {
                let from = position(self.doc.entity_before_transaction(p))?;
                pairs.push((from, self.doc.point(q).ok()?));
            }
        }
        let n = pairs.len() as f64;
        if n == 0.0 {
            return None;
        }
        let extent = pairs
            .iter()
            .map(|(a, _)| a.abs().max_element())
            .fold(1.0, f64::max);
        let tol = 1e-7 * extent;
        if pairs.iter().all(|(a, b)| a.distance(*b) <= tol * 1e-3) {
            return None;
        }
        let ca = pairs.iter().map(|(a, _)| *a).sum::<DVec2>() / n;
        let cb = pairs.iter().map(|(_, b)| *b).sum::<DVec2>() / n;
        let (mut dot, mut cross) = (0.0, 0.0);
        for (a, b) in &pairs {
            let (u, v) = (*a - ca, *b - cb);
            dot += u.dot(v);
            cross += u.perp_dot(v);
        }
        let turn = if dot.abs() + cross.abs() > tol * tol {
            cross.atan2(dot)
        } else {
            0.0
        };
        // A turn too small to tell from rounding is a plain move.
        let turn = if turn.abs() < drift_core::tolerance::NONE {
            0.0
        } else {
            turn
        };
        let rotor = DVec2::from_angle(turn);
        let rigid = pairs
            .iter()
            .all(|(a, b)| (ca + rotor.rotate(*a - ca) + (cb - ca)).distance(*b) <= tol);
        rigid.then_some((ca, turn, cb - ca))
    }

    /// The fills a selection box takes: a window those wholly inside it, a crossing box those
    /// too and the ones whose outline it touches (not one it merely lies inside). Only fills
    /// on shown, unlocked layers.
    pub fn fills_in(&mut self, rect: &Bounds, crossing: bool) -> Vec<FillId> {
        self.fills_in_area(&drift_geom::SelectArea::Rect(*rect), crossing)
    }

    /// The fills a selection box or lasso takes, as [`Self::fills_in`].
    pub fn fills_in_area(&mut self, area: &drift_geom::SelectArea, crossing: bool) -> Vec<FillId> {
        let shapes = self.fill_shapes();
        // (A wall's poché is picked with its walls.)
        let walls = self.wall_owners();
        let touched: HashSet<EntityId> = if crossing {
            self.index.select_in(area, true).into_iter().collect()
        } else {
            HashSet::new()
        };
        self.doc
            .fills()
            .filter(|(id, f)| {
                !walls.fills.contains_key(id)
                    && self
                        .doc
                        .layer(f.layer)
                        .is_some_and(|l| l.visible && !l.locked)
            })
            .filter(|(id, f)| {
                let inside = shapes.get(id).is_some_and(|s| match area {
                    // (A lasso round an L-shaped room holds it though not its box.)
                    drift_geom::SelectArea::Lasso(l) => {
                        l.bounds().contains(&s.region.bounds) && {
                            let mut ring =
                                s.region.outer.polygon(drift_core::tolerance::FLATTEN_MM);
                            ring.extend(ring.first().copied());
                            l.holds_polyline(&ring)
                        }
                    }
                    drift_geom::SelectArea::Rect(_) => area.takes_bounds(&s.region.bounds, false),
                });
                inside || f.boundary.iter().any(|c| touched.contains(c))
            })
            .map(|(id, _)| id)
            .collect()
    }

    /// The curves of a shape's outline, if `fill` is a shape's own (a closed path's): a
    /// shape is picked, moved and copied as one with its fill.
    pub fn shape_outline(&self, fill: FillId) -> Option<Vec<EntityId>> {
        let path = self.doc.fill(fill)?.path?;
        // (A wall's poché spans its cluster: picking, moving and copying act on the walls.)
        if self.doc.has_walls() && self.wall_owners().fills.contains_key(&fill) {
            return None;
        }
        let path = self.doc.path(path).filter(|p| p.closed)?;
        Some(path.curves.clone())
    }

    /// Copy the fills whose whole outline was copied onto the copies, inside the open
    /// transaction: `curves` gives each copied curve's copy, `place` moves a point as the
    /// copy was moved (turned or mirrored), and hatches turn with it.
    pub(crate) fn copy_fills_onto(
        &mut self,
        curves: impl Fn(EntityId) -> Option<EntityId>,
        place: impl Fn(DVec2) -> DVec2,
    ) {
        // Paths whose curves were all copied are paths of the copies too.
        let paths: Vec<(PathId, drift_core::Path)> = self
            .doc
            .paths()
            .filter(|(_, p)| p.curves.iter().all(|c| curves(*c).is_some()))
            // (A curve on a mirror's axis is its own image: a copy would take it from the
            // path it is in, such as a wall's centreline.)
            .filter(|(_, p)| !p.curves.iter().any(|c| curves(*c) == Some(*c)))
            .map(|(id, p)| (id, p.clone()))
            .collect();
        let mut copied_paths: HashMap<PathId, PathId> = HashMap::new();
        for (id, p) in paths {
            let copy = drift_core::Path {
                curves: p.curves.iter().filter_map(|c| curves(*c)).collect(),
                closed: p.closed,
            };
            if let Ok(new) = self.doc.add_path(copy) {
                copied_paths.insert(id, new);
            }
        }
        let fills: Vec<Fill> = self
            .doc
            .fills()
            .filter(|(_, f)| {
                !f.boundary.is_empty() && f.boundary.iter().all(|e| curves(*e).is_some())
            })
            .map(|(_, f)| f.clone())
            .collect();
        for fill in fills {
            let mut fill = placed_fill(fill, &place);
            fill.boundary = fill.boundary.iter().filter_map(|e| curves(*e)).collect();
            fill.boundary.sort_unstable();
            fill.boundary.dedup();
            fill.path = fill.path.and_then(|p| copied_paths.get(&p).copied());
            // On the original's layer, just above it.
            let copy = self.doc.add_fill(fill.clone());
            self.doc.set_fill(copy, fill);
        }
    }

    /// The fills of every copy of a block (but the one being edited), in the world, as of
    /// the current document revision. A fill whose area the block's curves no longer
    /// enclose is left out.
    pub fn copy_fills(&mut self) -> Rc<Vec<CopyFill>> {
        let revision = self.doc.revision();
        if let Some((r, fills)) = &self.copy_fills
            && *r == revision
        {
            return fills.clone();
        }
        let editing = self.block_edit.map(|e| e.instance);
        let mut out = Vec::new();
        // Each block's areas are found among its own curves, once until they change, and
        // placed for each copy (a drawing from CAD can have hundreds of copies of blocks with
        // thousands of curves and hatches in them).
        let areas = &mut self.block_areas;
        areas.retain(|(id, set), _| {
            self.doc
                .block(*id)
                .is_some_and(|b| *set == drift_core::blocks::AS_DRAWN || b.sets.contains_key(set))
        });
        for (id, copy) in self.doc.instances() {
            // (With the values the copy shows: a parametric block's curves and fills.)
            let Some((items, fills)) = self.doc.drawn_block(copy) else {
                continue;
            };
            if Some(id) == editing || fills.is_empty() {
                continue;
            }
            let key = (copy.block, copy.set);
            let known = areas
                .get(&key)
                .filter(|(known, _)| known == items)
                .map(|(_, regions)| regions.clone());
            let regions = match known {
                Some(regions) => regions,
                None => {
                    let regions = Rc::new(crate::blocks::ItemAreas::of(items));
                    areas.insert(key, (items.to_vec(), regions.clone()));
                    regions
                }
            };
            // (Less what the copy's values hide.)
            for (index, f) in fills.iter().enumerate().filter(|(_, f)| !f.hidden) {
                if let Some(region) = regions.at(f) {
                    out.push(CopyFill {
                        instance: id,
                        index,
                        region: region.placed(copy),
                        fill: copy.apply_fill(f),
                    });
                }
            }
        }
        let out = Rc::new(out);
        self.copy_fills = Some((revision, out.clone()));
        out
    }

    /// The style of the topmost visible fill of a copy of a block under `p`.
    pub fn instance_fill_style_at(&mut self, p: DVec2) -> Option<FillStyle> {
        let fills = self.copy_fills();
        fills
            .iter()
            .rev()
            .find(|c| {
                self.doc.layer(c.fill.layer).is_none_or(|l| l.visible) && c.region.contains(p)
            })
            .map(|c| FillStyle::of(&c.fill))
    }

    /// The sketch's solid curves with their bounds, in document order.
    fn solid_curves(&self) -> Rc<SolidCurves> {
        let geometry = self.doc.geometry();
        if let Some((g, solid)) = &*self.solid_cache.borrow()
            && *g == geometry
        {
            return solid.clone();
        }
        let solid = SolidCurves::new(
            self.doc
                .iter()
                .filter(|(_, e)| !e.kind.is_point() && e.style == drift_core::LineKind::Solid)
                .filter_map(|(id, _)| {
                    let shape = self.doc.shape(id)?;
                    Some((id, shape, shape.bounds()))
                })
                .collect(),
        );
        let solid = Rc::new(match &*self.solid_cache.borrow() {
            Some((_, last)) => solid.carrying(last),
            None => solid,
        });
        *self.solid_cache.borrow_mut() = Some((geometry, solid.clone()));
        solid
    }

    /// A fill's area among its own outline curves and the curves that don't cross them (so
    /// holes inside it stay), when curves crossing it have cut its outline.
    /// `solid` is [`solid_curves`](Self::solid_curves).
    fn uncrossed_region(&self, id: FillId, fill: &Fill, solid: &SolidCurves) -> Option<FillShape> {
        if fill.boundary.iter().any(|e| !self.doc.contains(*e)) {
            return None;
        }
        let (outline, near) = self.near_outline(&fill.boundary, solid)?;
        let mut memo = self.uncrossed_memo.borrow_mut();
        if let Some(found) = memo.get_mut(&id)
            && found.boundary == fill.boundary
        {
            if found.seed == fill.seed && found.outline == outline && found.near == near {
                return found.shape.clone();
            }
            // Its outline and everything near it moved as one (a move of the whole drawing),
            // or none of it moved and only its seed did: its area is the one picked among
            // the areas found before for its seed moved back as far as everything moved
            // since, moved along (#370: finding them again took 0.5 ms a fill on a big
            // drawing).
            if let Some(d) = found.shifted(&outline, &near) {
                let offset = found.offset + d;
                let back = Fill {
                    seed: fill.seed - offset,
                    ..fill.clone()
                };
                let areas = Areas {
                    regions: &found.regions,
                    ids: &found.ids,
                    maps: found.maps.clone(),
                };
                let shape = areas.exact(&back).map(|r| FillShape {
                    curves: curves_of(fill, r, &found.ids),
                    region: if offset == DVec2::ZERO {
                        r.clone()
                    } else {
                        r.moved(offset)
                    },
                    lost: false,
                    crossed: true,
                    parts: 0,
                });
                found.seed = fill.seed;
                found.outline = outline;
                found.near = near;
                found.shape = shape.clone();
                found.offset = offset;
                return shape;
            }
        }
        self.uncrossed_found.set(self.uncrossed_found.get() + 1);
        let (regions, ids) = regions_near(&fill.boundary, &outline, &near);
        // (Its curve indices are into these curves, not the sketch's regions'.)
        let areas = Areas::new(&regions, &ids);
        let maps = areas.maps.clone();
        let shape = areas.exact(fill).map(|r| FillShape {
            curves: curves_of(fill, r, &ids),
            region: r.clone(),
            lost: false,
            crossed: true,
            parts: 0,
        });
        memo.insert(
            id,
            UncrossedFound {
                boundary: fill.boundary.clone(),
                seed: fill.seed,
                outline,
                near,
                shape: shape.clone(),
                regions,
                ids,
                maps,
                offset: DVec2::ZERO,
            },
        );
        shape
    }

    /// A fill's whole area after an edit reshaped its outline (split a side where a curve
    /// crosses it, cut a fillet into it): the area around its seed among what is left of its
    /// outline, the curves the edit made (`created`) and the curves that don't cross them,
    /// if that area's outline is all of the fill's curves left plus new ones. Returns the
    /// area and its outline.
    fn reshaped_whole(
        &self,
        fill: &Fill,
        solid: &SolidCurves,
        created: &[EntityId],
    ) -> Option<(Region, Vec<EntityId>)> {
        let kept: Vec<EntityId> = fill
            .boundary
            .iter()
            .copied()
            .filter(|e| self.doc.contains(*e))
            .collect();
        let near: Bounds = kept
            .iter()
            .filter_map(|e| self.doc.shape(*e))
            .map(|s| s.bounds())
            .collect();
        let mut outline: Vec<EntityId> = kept.clone();
        outline.extend(created.iter().copied().filter(|e| {
            self.doc
                .shape(*e)
                .is_some_and(|s| s.bounds().intersects(&near))
        }));
        outline.sort_unstable();
        outline.dedup();
        let (regions, ids) = self.regions_among(&outline, solid)?;
        let r = region_at(&regions, fill.seed)?;
        let found = outline_of(r, &ids);
        (kept.iter().all(|e| found.binary_search(e).is_ok())
            && found.iter().all(|e| outline.binary_search(e).is_ok()))
        .then(|| (r.clone(), found))
    }

    /// The areas among `outline_ids` (sorted curves) and the solid curves near them that
    /// don't cross them, with the entity of each of their curve indices.
    fn regions_among(
        &self,
        outline_ids: &[EntityId],
        solid: &SolidCurves,
    ) -> Option<(Vec<Region>, Vec<EntityId>)> {
        let (outline, near) = self.near_outline(outline_ids, solid)?;
        Some(regions_near(outline_ids, &outline, &near))
    }

    /// The shapes of `outline_ids` (sorted curves), and the solid curves near them (in
    /// `solid`'s order): what [`regions_among`](Self::regions_among) finds areas among.
    fn near_outline(
        &self,
        outline_ids: &[EntityId],
        solid: &SolidCurves,
    ) -> Option<(Vec<Shape>, NearCurves)> {
        let outline: Vec<Shape> = outline_ids
            .iter()
            .filter_map(|id| self.doc.shape(*id))
            .collect();
        if outline.is_empty() {
            return None;
        }
        // Curves clear of the outline's box can't be inside its area or change it: only the
        // ones near it are looked at.
        let mut near: Bounds = outline.iter().map(Shape::bounds).collect();
        let pad = drift_core::tolerance::NEAR
            * drift_core::tolerance::scale(near.min.abs().max(near.max.abs()).max_element());
        near.min -= DVec2::splat(pad);
        near.max += DVec2::splat(pad);
        let near = solid
            .near(&near)
            .into_iter()
            .map(|(id, shape, _)| (*id, *shape))
            .collect();
        Some((outline, near))
    }

    /// Fills in draw order (bottom first): by layer, then each fill's order.
    pub fn fills_in_order(&self) -> Vec<FillId> {
        let layer_pos: HashMap<_, usize> = self
            .doc
            .layers()
            .enumerate()
            .map(|(i, (id, _))| (id, i))
            .collect();
        let mut fills: Vec<(FillId, &Fill)> = self.doc.fills().collect();
        fills.sort_by_key(|(id, f)| (layer_pos.get(&f.layer).copied().unwrap_or(0), f.order, *id));
        fills.into_iter().map(|(id, _)| id).collect()
    }

    /// The curves that make up the picked fills' areas (outlines and holes), and the centre
    /// of the first one: what moves or rotates when a fill is moved. Only the curves the
    /// areas were found from: another shape's edge lying along an outline stays put.
    pub fn selected_fill_curves(&mut self) -> Option<(Vec<EntityId>, DVec2)> {
        let shapes = self.fill_shapes();
        let mut ids = std::collections::BTreeSet::new();
        let mut centre = None;
        for f in self.selected_fills.clone() {
            if let Some(shape) = shapes.get(&f) {
                // (A lost fill's last curves may have been deleted since.)
                ids.extend(
                    shape
                        .curves
                        .iter()
                        .filter(|id| self.doc.get(**id).is_some()),
                );
                centre.get_or_insert(shape.region.centroid);
            }
        }
        (!ids.is_empty()).then(|| (ids.into_iter().collect(), centre.unwrap_or_default()))
    }

    /// The topmost visible fill under `p` (of the group or block open for editing, if one
    /// is).
    pub fn fill_at(&mut self, p: DVec2) -> Option<FillId> {
        self.fills_under(p, true).first().copied()
    }

    /// Every visible fill under `p`, topmost first (of the group or block open for editing,
    /// if one is).
    pub fn fills_at(&mut self, p: DVec2) -> Vec<FillId> {
        self.fills_under(p, false)
    }

    /// The visible fills under `p`, topmost first: only the first with `first`.
    fn fills_under(&mut self, p: DVec2, first: bool) -> Vec<FillId> {
        let shapes = self.fill_shapes();
        let mut found = Vec::new();
        for id in self.fills_in_order().into_iter().rev() {
            if !self.fill_in_scope(id) {
                continue;
            }
            let visible = self
                .doc
                .fill(id)
                .and_then(|f| self.doc.layer(f.layer))
                .is_none_or(|l| l.visible);
            if visible && shapes.get(&id).is_some_and(|s| s.region.contains(p)) {
                found.push(id);
                if first {
                    break;
                }
            }
        }
        found
    }

    /// The eyedropper: make the style of the fill under `p` the Fill tool's style.
    pub fn pick_up_fill_style(&mut self, p: DVec2) -> Result<(), String> {
        let style = self
            .fill_at(p)
            .and_then(|id| self.doc.fill(id))
            .map(FillStyle::of)
            .or_else(|| self.instance_fill_style_at(p))
            .ok_or("No fill or hatch here to pick up")?;
        self.prefs.fill_style = style;
        self.fill_eyedropper = false;
        Ok(())
    }

    /// The outer boundary curves of the region at `p` (among the curves of the group or block
    /// open for editing, if one is).
    fn boundary_at(&mut self, p: DVec2) -> Option<Vec<EntityId>> {
        let (regions, ids) = self.scoped_areas();
        let r = region_at(&regions, p)?;
        Some(r.outer.curves().into_iter().map(|i| ids[i]).collect())
    }

    /// The layers whose curves together close an area round `p`, in a drawing that finds each
    /// layer's areas on their own (where none is closed round `p`).
    fn layers_round(&self, p: DVec2) -> Option<Vec<String>> {
        if !self.doc.rules().regions_by_layer {
            return None;
        }
        let (regions, ids) = self.areas_of_all_layers();
        let r = region_at(&regions, p)?;
        let layers: BTreeSet<LayerId> = (r.outer.curves().into_iter())
            .filter_map(|i| Some(self.doc.get(*ids.get(i)?)?.layer))
            .collect();
        let name = |l: &LayerId| self.doc.layer(*l).map(|x| x.name.clone());
        Some(layers.iter().filter_map(name).collect())
    }

    /// The layer the fill of a shape drawn as one (a rectangle, a circle, a closed polyline)
    /// goes on: the shape's, so the two are shown, hidden and exported together. The current
    /// layer where the shape is on more layers than one, or its layer is locked.
    fn shape_fill_layer(&self, shape: &[EntityId]) -> LayerId {
        let mut layers = shape
            .iter()
            .filter_map(|id| self.doc.get(*id))
            .map(|e| e.layer);
        match layers.next() {
            Some(first)
                if layers.all(|l| l == first)
                    && self.doc.layer(first).is_some_and(|l| !l.locked) =>
            {
                first
            }
            _ => self.doc.current_layer(),
        }
    }

    /// Fill the closed area around `p` with the current fill style, and select the fill.
    pub fn add_fill_at(&mut self, p: DVec2) -> Result<FillId, String> {
        let Some(boundary) = self.boundary_at(p) else {
            return Err(match self.layers_round(p) {
                Some(layers) => format!(
                    "The area here is closed by lines on different layers ({}), and this drawing \
                     finds closed areas on each layer separately: turn that off in Drawing \
                     settings, or put its outline on one layer",
                    layers.join(", ")
                ),
                None => "Click inside a closed area to fill it".into(),
            });
        };
        let mut fill = Fill::new(boundary, p, FillKind::Solid);
        self.prefs.fill_style.apply(&mut fill);
        // Inside a shape drawn as one (the area is its inside): the fill is the shape's.
        let walls = self.wall_owners();
        fill.path = self
            .doc
            .paths()
            .filter(|(id, _)| !walls.paths.contains_key(id) && !walls.centres.contains_key(id))
            .find(|(_, path)| path.closed && sorted(&path.curves) == fill.boundary)
            .map(|(id, _)| id);
        // The shape's fill is on the shape's layer; an area that curves happen to close (a
        // room between walls) is filled on the current layer.
        let layer = match fill.path {
            Some(_) => self.shape_fill_layer(&fill.boundary),
            None => self.doc.current_layer(),
        };
        // An area that is already filled isn't filled twice: its fill takes the current style
        // (so clicking again with another pattern swaps it) and is selected.
        let shapes = self.fill_shapes();
        let existing = self.fills_in_order().into_iter().rev().find(|id| {
            shapes
                .get(id)
                .is_some_and(|s| !s.lost && s.region.contains(p))
                && self
                    .doc
                    .fill(*id)
                    .is_some_and(|f| f.boundary == fill.boundary)
        });
        let id = if let Some(id) = existing {
            if let Some(mut current) = self.doc.fill(id).cloned()
                && FillStyle::of(&current) != self.prefs.fill_style
            {
                self.prefs.fill_style.apply(&mut current);
                self.update_fill(id, current);
            }
            id
        } else {
            self.doc.begin();
            let id = self.doc.add_fill_on(fill, layer);
            let label = match self.prefs.fill_style.kind {
                FillKind::Solid | FillKind::Paper => "Fill",
                FillKind::Hatch(_) => "Hatch",
            };
            self.commit(label);
            id
        };
        self.selection.clear();
        self.selected_region = None;
        self.selected_fills = [id].into();
        Ok(id)
    }

    /// Record a closed shape a drawing tool has just made as a path (its `curves` in order
    /// round it), inside the open transaction, and fill it when new shapes are to be filled:
    /// one undo step with the shape. Returns the path.
    pub fn add_shape(&mut self, curves: &[EntityId]) -> Option<PathId> {
        let path = self
            .doc
            .add_path(drift_core::Path {
                curves: curves.to_vec(),
                closed: true,
            })
            .ok()?;
        if self.prefs.fill_new_shapes
            && let Some(region) = self.path_region(path)
        {
            let seed = crate::editor::interior_point(&region, region.centroid);
            let mut fill = Fill::new(curves.to_vec(), seed, FillKind::Solid);
            fill.path = Some(path);
            self.prefs.fill_style.apply(&mut fill);
            let layer = self.shape_fill_layer(curves);
            self.doc.add_fill_on(fill, layer);
        }
        Some(path)
    }

    /// [`add_shape`](Self::add_shape), returning the fill it made.
    #[cfg(any(test, feature = "test-support"))]
    pub fn fill_new_shape(&mut self, curves: &[EntityId]) -> Option<FillId> {
        let path = self.add_shape(curves)?;
        self.doc
            .fills()
            .find(|(_, f)| f.path == Some(path))
            .map(|(id, _)| id)
    }

    /// The area inside a closed path: bounded by its curves alone (whatever crosses them
    /// is ignored), with the shapes lying inside it left out as holes, as an area's are.
    /// A path that crosses itself bounds several areas: the biggest. None for an open path.
    pub(crate) fn path_region(&self, id: PathId) -> Option<Region> {
        self.path_region_and_holes(id, &self.solid_curves())
            .map(|(r, _)| r)
    }

    /// Where the open edit changed the drawing: the boxes of the points it moved (where
    /// they were and are), and of the curves it touched or drew. A shape whose area is clear
    /// of them, and whose own curves and points it didn't touch, is as it was.
    fn touched_boxes(&self) -> Vec<Bounds> {
        let mut boxes = Vec::new();
        for e in self.doc.entities_touched_in_transaction() {
            if let Ok(p) = self.doc.point(e) {
                boxes.push(Bounds { min: p, max: p });
            } else if let Some(shape) = self.doc.shape(e) {
                boxes.push(shape.bounds());
            }
            if let Some(drift_core::Entity {
                kind: drift_core::EntityKind::Point(p),
                ..
            }) = self.doc.entity_before_transaction(e)
            {
                boxes.push(Bounds { min: p, max: p });
            }
        }
        boxes
    }

    /// Whether the open edit left shape `curves` (sorted) and the area `bounds` round them as
    /// they were (see [`touched_boxes`](Self::touched_boxes)).
    fn shape_untouched(
        &self,
        curves: &[EntityId],
        bounds: &Bounds,
        boxes: &std::cell::OnceCell<Vec<Bounds>>,
    ) -> bool {
        let pad = drift_core::tolerance::NEAR
            * drift_core::tolerance::scale(bounds.min.abs().max(bounds.max.abs()).max_element());
        let near = Bounds {
            min: bounds.min - DVec2::splat(pad),
            max: bounds.max + DVec2::splat(pad),
        };
        !curves.iter().any(|c| self.doc.touched_in_transaction(*c))
            && !self
                .doc
                .defining_points(curves.iter().copied())
                .iter()
                .any(|p| self.doc.touched_in_transaction(*p))
            && !boxes
                .get_or_init(|| self.touched_boxes())
                .iter()
                .any(|b| b.intersects(&near))
    }

    /// The area an open shape's outline bounds closed straight across its two open ends:
    /// what its fill shows while nothing closes round it. None if the path is closed, or
    /// open in more than one place.
    pub(crate) fn open_path_region(&self, id: PathId) -> Option<Region> {
        let path = self.doc.path(id).filter(|p| !p.closed)?;
        let mut shapes: Vec<Shape> = Vec::new();
        let mut ends: HashMap<EntityId, usize> = HashMap::new();
        for c in &path.curves {
            shapes.push(self.doc.shape(*c)?);
            for p in curve_ends(&self.doc, *c).into_iter().flatten() {
                *ends.entry(p).or_default() += 1;
            }
        }
        let open: Vec<DVec2> = ends
            .into_iter()
            .filter(|(_, n)| *n == 1)
            .filter_map(|(p, _)| self.doc.point(p).ok())
            .collect();
        let [a, b] = open[..] else {
            return None;
        };
        shapes.push(Shape::Line { a, b });
        drift_geom::regions::regions(&shapes)
            .into_iter()
            .max_by(|x, y| x.area.total_cmp(&y.area))
    }

    /// [`path_region`](Self::path_region), with the curves round its holes (sorted).
    /// `solid` is [`solid_curves`](Self::solid_curves), found once for many paths.
    fn path_region_and_holes(
        &self,
        id: PathId,
        solid: &SolidCurves,
    ) -> Option<(Region, Vec<EntityId>)> {
        let path = self.doc.path(id)?;
        if !path.closed {
            return None;
        }
        let outline = sorted(&path.curves);
        // Its curves with the ones inside that don't cross them: the islands are holes.
        if let Some((regions, ids)) = self.regions_among(&outline, solid)
            && let Some(candidates) = Areas::new(&regions, &ids).by_outline.get(&outline)
            && let Some(r) = candidates
                .iter()
                .map(|&i| &regions[i])
                .max_by(|a, b| a.area.total_cmp(&b.area))
        {
            let holes = sorted(
                &r.holes
                    .iter()
                    .flat_map(|lp| lp.sources.iter().filter_map(|&i| ids.get(i).copied()))
                    .collect::<Vec<_>>(),
            );
            return Some((r.clone(), holes));
        }
        // Crossing itself (no area has all its curves as outline): the biggest it bounds.
        let shapes: Vec<Shape> = path
            .curves
            .iter()
            .map(|c| self.doc.shape(*c))
            .collect::<Option<_>>()?;
        drift_geom::regions::regions(&shapes)
            .into_iter()
            .max_by(|a, b| a.area.total_cmp(&b.area))
            .map(|r| (r, Vec::new()))
    }

    /// Follow curves end to end from `first` (through the end points they share): the
    /// chain through the curves `rank` allows, the lowest rank first at a junction, and
    /// whether it closes. A lone circle or whole ellipse is a closed chain of one.
    pub(crate) fn chain_from(
        &self,
        first: EntityId,
        rank: &dyn Fn(EntityId) -> Option<u8>,
    ) -> (Vec<EntityId>, bool) {
        let ends = |c: EntityId| self.doc.get(c).and_then(|e| e.kind.ends());
        let Some([start, mut at]) = ends(first) else {
            return (vec![first], true);
        };
        let mut chain = vec![first];
        let mut used: HashSet<EntityId> = HashSet::from([first]);
        // Forward from the first curve's end; if that doesn't close, back from its start.
        for forward in [true, false] {
            if !forward {
                at = start;
            }
            loop {
                if forward && at == start {
                    return (chain, true);
                }
                let next = self
                    .doc
                    .users_of(at)
                    .filter(|c| !used.contains(c))
                    .filter(|c| ends(*c).is_some_and(|e| e.contains(&at)))
                    .filter_map(|c| rank(c).map(|r| (r, c)))
                    .min();
                let Some((_, c)) = next else {
                    break;
                };
                let Some([s, e]) = ends(c) else {
                    break;
                };
                used.insert(c);
                if forward {
                    chain.push(c);
                } else {
                    chain.insert(0, c);
                }
                at = if s == at { e } else { s };
            }
        }
        (chain, false)
    }

    /// Keep each path a shape as an edit changes its curves, inside the edit's open
    /// transaction: a side split, filleted or chamfered takes the new curves into the path
    /// in order; a path cut open (a side deleted or trimmed) stays open until its ends meet
    /// again; and open paths whose ends meet (two shapes trimmed into one outline) join
    /// into one closed path, whose fill is the topmost of theirs (the others go, as
    /// [`FillChange::Merged`]).
    pub(crate) fn follow_paths(&mut self) {
        if self.doc.paths().next().is_none() {
            return;
        }
        let created: HashSet<EntityId> = self
            .doc
            .created_in_transaction()
            .into_iter()
            .filter(|e| self.doc.get(*e).is_some_and(|en| !en.kind.is_point()))
            .collect();
        // (Walls keep their centrelines and outlines themselves.)
        let walls = self.wall_owners();
        let paths: Vec<(PathId, drift_core::Path)> = self
            .doc
            .paths()
            .filter(|(id, _)| !walls.paths.contains_key(id) && !walls.centres.contains_key(id))
            .map(|(id, p)| (id, p.clone()))
            .collect();
        let mut joined: HashSet<PathId> = HashSet::new();
        let mut changes = Vec::new();
        for (id, path) in &paths {
            if joined.contains(id) || self.doc.path_created_in_transaction(*id) {
                continue;
            }
            let own: Vec<EntityId> = path
                .curves
                .iter()
                .copied()
                .filter(|c| self.doc.contains(*c))
                .collect();
            let Some(&first) = own.first() else {
                continue;
            };
            // Only a path the edit touched: cut open, a curve reshaped, or a new curve
            // meeting one of its ends.
            let own_ends: HashSet<EntityId> = own
                .iter()
                .filter_map(|c| curve_ends(&self.doc, *c))
                .flat_map(|e| e.into_iter())
                .collect();
            let touched = !path.closed
                || own.iter().any(|c| self.doc.reshaped_in_transaction(*c))
                || created.iter().any(|c| {
                    curve_ends(&self.doc, *c)
                        .is_some_and(|e| e.iter().any(|p| own_ends.contains(p)))
                });
            if !touched {
                continue;
            }
            let others: HashMap<EntityId, PathId> = paths
                .iter()
                .filter(|(o, p)| o != id && !p.closed && !joined.contains(o))
                .flat_map(|(o, p)| p.curves.iter().map(move |c| (*c, *o)))
                .collect();
            let rank = |c: EntityId| {
                if own.contains(&c) {
                    Some(0)
                } else if created.contains(&c) {
                    Some(1)
                } else if others.contains_key(&c) {
                    Some(2)
                } else {
                    None
                }
            };
            let (chain, closed) = self.chain_from(first, &rank);
            let followed = if closed {
                // Open paths it closed through join it: their fills become one (the
                // topmost's), as fills brought onto one area do.
                let absorbed: BTreeSet<PathId> = chain
                    .iter()
                    .filter_map(|c| others.get(c).copied())
                    .collect();
                if !absorbed.is_empty() {
                    let mut fills: Vec<FillId> = self
                        .fills_in_order()
                        .into_iter()
                        .filter(|f| {
                            self.doc.fill(*f).is_some_and(|fill| {
                                fill.path == Some(*id)
                                    || fill.path.is_some_and(|p| absorbed.contains(&p))
                            })
                        })
                        .collect();
                    if let Some(keep) = fills.pop() {
                        if let Some(mut fill) = self.doc.fill(keep).cloned() {
                            fill.path = Some(*id);
                            self.doc.set_fill(keep, fill);
                        }
                        for f in fills {
                            self.doc.remove_fill(f);
                            changes.push(FillChange::Merged { id: f, into: keep });
                        }
                    }
                    for a in absorbed {
                        joined.insert(a);
                        self.doc.remove_path(a);
                    }
                }
                drift_core::Path {
                    curves: chain,
                    closed: true,
                }
            } else {
                // Open: its chain through its own curves and new ones only. Another open
                // path's curves join it only when they close it, so a shape trimmed open
                // never takes a neighbour's outline (and its fill) before the two meet.
                let (chain, _) = self.chain_from(first, &|c| rank(c).filter(|r| *r < 2));
                // Then any of its curves the chain doesn't reach.
                let mut curves = chain;
                let rest: Vec<EntityId> = own
                    .iter()
                    .copied()
                    .filter(|c| !curves.contains(c))
                    .collect();
                curves.extend(rest);
                drift_core::Path {
                    curves,
                    closed: false,
                }
            };
            let _ = self.doc.set_path(*id, followed);
        }
        self.note_fill_changes(changes);
    }

    /// Give a fill the boundary of the area around `p` (after its own boundary was lost).
    pub fn repick_fill_at(&mut self, id: FillId, p: DVec2) -> Result<(), String> {
        let boundary = self
            .boundary_at(p)
            .ok_or("Click inside a closed area for the fill's new boundary")?;
        let Some(mut fill) = self.doc.fill(id).cloned() else {
            return Err("That fill no longer exists".into());
        };
        fill.boundary = sorted(&boundary);
        fill.seed = p;
        fill.path = None;
        self.doc.begin();
        self.doc.set_fill(id, fill);
        self.commit("Re-pick fill boundary");
        self.last_fill_shapes.remove(&id);
        self.selected_fills = [id].into();
        Ok(())
    }

    /// Replace a fill's settings (one undo step).
    pub fn update_fill(&mut self, id: FillId, fill: Fill) {
        if self.doc.fill(id) == Some(&fill) {
            return;
        }
        self.doc.begin();
        self.doc.set_fill(id, fill);
        self.commit("Edit fill");
    }
}

/// `fill` placed as a copy moved by `place` (turned or mirrored): its seed, and a hatch's
/// origin and angle.
pub(crate) fn placed_fill(mut fill: Fill, place: impl Fn(DVec2) -> DVec2) -> Fill {
    fill.seed = place(fill.seed);
    if let FillKind::Hatch(h) = &mut fill.kind {
        let along = DVec2::from_angle(h.angle.to_radians());
        let o = place(h.origin);
        let turned = place(h.origin + along) - o;
        h.origin = o;
        h.angle = turned.to_angle().to_degrees().rem_euclid(360.0);
    }
    fill
}

/// The curves of a wall poché's region: its outline and its holes' outlines.
fn region_curves_of(doc: &drift_core::Document, fill: FillId) -> Vec<EntityId> {
    let Some(f) = doc.fill(fill) else {
        return Vec::new();
    };
    let mut out = f.boundary.clone();
    for (_, w) in doc.walls() {
        let Some(key) = w
            .made
            .fills
            .iter()
            .find(|(_, x)| **x == fill)
            .map(|(k, _)| *k)
        else {
            continue;
        };
        for (k, p) in &w.made.outlines {
            if k.outer == key.outer
                && k.hole != 0
                && let Some(path) = doc.path(*p)
            {
                out.extend(path.curves.iter().copied());
            }
        }
    }
    out
}

pub use drift_draft::tessellate;

/// A tessellated fill: world vertices and triangle indices.
type Mesh = Rc<(Vec<DVec2>, Vec<u32>)>;

/// Which fill a tessellation is of: a fill, or a copy's fill.
use crate::stack::FillRef as MeshKey;

/// Tessellations by fill, each kept with the area it was made from: a fill whose area is
/// the same reuses it (tessellating is the same work on the same area), however the
/// document changed round it.
#[derive(Default)]
pub struct MeshCache {
    meshes: HashMap<MeshKey, KeptMesh>,
    /// Bumped once a frame: meshes of fills gone from the drawing are dropped.
    frame: u64,
    /// How many tessellations were made (tests).
    made: usize,
    /// How many of the meshes a move carried may still be made afresh this frame.
    afresh: usize,
}

/// Meshes a move carried that are made afresh a frame once it has landed: a move of thousands
/// of fills made them all in the frame it was let go in, the longest wait of the move (#253).
const AFRESH_A_FRAME: usize = 64;

struct KeptMesh {
    region: Region,
    mesh: Mesh,
    /// The area where a move left it, and `mesh` moved there, until it is made afresh: always
    /// from the one that was tessellated, so rounding doesn't add up from move to move.
    moved: Option<(Region, Mesh)>,
    frame: u64,
}

impl MeshCache {
    /// `id`'s mesh for `region`. An area that is the one it was made from moved by one offset
    /// takes that mesh moved by the offset (#253), the same as tessellating it again to
    /// rounding, while `moving` (a move in progress). Once the move has landed it is tessellated
    /// afresh, so many a frame ([`AFRESH_A_FRAME`]); the others stay moved until their turn.
    fn get(&mut self, id: MeshKey, region: &Region, moving: bool) -> Mesh {
        let frame = self.frame;
        if let Some(kept) = self.meshes.get_mut(&id) {
            kept.frame = frame;
            if kept.region == *region {
                return kept.mesh.clone();
            }
            let moved = moving || self.afresh == 0;
            if moved
                && let Some((at, mesh)) = &kept.moved
                && *at == *region
            {
                return mesh.clone();
            }
            // (Landed, it may stay a while: held closer than a move that is over in a moment.)
            let most = if moving { f64::INFINITY } else { MESH_OFF };
            if moved && let Some(d) = translation_of(&kept.region, region, most) {
                let (vertices, indices) = &*kept.mesh;
                let mesh: Mesh =
                    Rc::new((vertices.iter().map(|p| *p + d).collect(), indices.clone()));
                if !moving {
                    kept.moved = Some((region.clone(), mesh.clone()));
                }
                return mesh;
            }
        }
        let mesh = tessellate_fill(region);
        self.made += 1;
        self.afresh = self.afresh.saturating_sub(1);
        self.meshes.insert(
            id,
            KeptMesh {
                region: region.clone(),
                mesh: mesh.clone(),
                moved: None,
                frame,
            },
        );
        mesh
    }

    /// How many tessellations were made.
    pub fn made(&self) -> usize {
        self.made
    }

    /// Begin a frame's lookups.
    fn begin(&mut self) {
        self.frame += 1;
        self.afresh = AFRESH_A_FRAME;
    }

    /// `id` is still in the drawing (drawn this frame or not: hidden or out of view).
    fn keep(&mut self, id: MeshKey) {
        if let Some(kept) = self.meshes.get_mut(&id) {
            kept.frame = self.frame;
        }
    }

    /// End a frame's lookups: meshes of fills no longer in the drawing go.
    fn end(&mut self) {
        let frame = self.frame;
        self.meshes.retain(|_, kept| kept.frame == frame);
    }
}

thread_local! {
    /// Fill areas this thread has tessellated for the canvas, kept or not.
    static TESSELLATED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How many fill areas this thread has tessellated for the canvas, kept or not (tests).
pub fn tessellations() -> usize {
    TESSELLATED.get()
}

/// A fill area's triangles for the canvas.
fn tessellate_fill(region: &Region) -> Mesh {
    TESSELLATED.set(TESSELLATED.get() + 1);
    Rc::new(tessellate(region, drift_core::tolerance::FLATTEN_MM).unwrap_or_default())
}

/// How far a point of a landed area may be off the mesh moved to it: a thousandth of what a
/// tessellation is off its curves.
const MESH_OFF: f64 = drift_core::tolerance::FLATTEN_MM * 1e-3;

/// The offset `now` is `was` moved by, if it is exactly that: the same edges (lines, and
/// arcs of the same radius and angles) with every point moved by one offset, to rounding
/// and to `most`.
fn translation_of(was: &Region, now: &Region, most: f64) -> Option<DVec2> {
    use drift_geom::regions::{Edge, Loop};
    fn start(e: &Edge) -> DVec2 {
        match *e {
            Edge::Line { a, .. } => a,
            Edge::Arc { center, .. } => center,
        }
    }
    let d = start(was.outer.edges.first()?) - start(now.outer.edges.first()?);
    let d = -d;
    let near = |a: DVec2, b: DVec2| {
        let size = a.abs().max_element().max(b.abs().max_element()).max(1.0);
        a.distance(b) <= (1e-9 * size).min(most)
    };
    let same = |a: &Loop, b: &Loop| {
        a.edges.len() == b.edges.len()
            && a.edges.iter().zip(&b.edges).all(|(x, y)| match (*x, *y) {
                (Edge::Line { a: a0, b: b0 }, Edge::Line { a: a1, b: b1 }) => {
                    near(a0 + d, a1) && near(b0 + d, b1)
                }
                (
                    Edge::Arc {
                        center: c0,
                        radius: r0,
                        start: s0,
                        sweep: w0,
                    },
                    Edge::Arc {
                        center: c1,
                        radius: r1,
                        start: s1,
                        sweep: w1,
                    },
                ) => near(c0 + d, c1) && r0 == r1 && s0 == s1 && w0 == w1,
                _ => false,
            })
    };
    (d.is_finite()
        && was.holes.len() == now.holes.len()
        && same(&was.outer, &now.outer)
        && was.holes.iter().zip(&now.holes).all(|(a, b)| same(a, b)))
    .then_some(d)
}

/// What the canvas draws for one fill: its triangles (a solid fill, a hatch's background,
/// or a tint standing in for too dense a hatch) and its hatch lines.
#[derive(Clone, Debug)]
pub struct FillGroup {
    pub layer: LayerId,
    /// The fill this is: the sketch's, or a copy's.
    pub fill: crate::stack::FillRef,
    pub meshes: Vec<FillMesh>,
    pub lines: Vec<SketchItem>,
}

/// What the canvas draws for fills, in draw order (bottom first).
#[derive(Default)]
pub struct FillGraphics {
    pub groups: Vec<FillGroup>,
}

#[cfg(test)]
impl FillGraphics {
    /// Every fill's triangles, in draw order.
    pub fn meshes(&self) -> Vec<FillMesh> {
        self.groups.iter().flat_map(|g| g.meshes.clone()).collect()
    }

    /// Every hatch's lines, in draw order.
    pub fn lines(&self) -> Vec<SketchItem> {
        self.groups.iter().flat_map(|g| g.lines.clone()).collect()
    }
}

/// The default colour of solid fills without a colour of their own or their layer's.
pub(crate) fn default_fill_color(dark: bool) -> Rgb {
    if dark {
        Rgb([0x9a, 0xa6, 0xb8])
    } else {
        Rgb([0x5a, 0x66, 0x78])
    }
}

/// What a paper fill is drawn in on the canvas: its background (the app checks these
/// against the renderer's).
pub fn paper_color(dark: bool) -> Rgb {
    if dark {
        Rgb([0x18, 0x18, 0x1a])
    } else {
        Rgb([0xfb, 0xfb, 0xfa])
    }
}

/// The default hatch line colour (the theme's line colour).
fn default_line_color(dark: bool) -> Rgb {
    if dark {
        Rgb([0xd8, 0xdc, 0xe2])
    } else {
        Rgb([0x30, 0x34, 0x3a])
    }
}

/// Build the canvas graphics for every visible fill. `view` is the visible world area and
/// `px_per_mm` the zoom, so hatches are only generated where they show, and too-dense ones
/// become tints.
pub fn fill_graphics(
    ed: &mut Editor,
    cache: &mut MeshCache,
    patterns: &PatternLibrary,
    view: Bounds,
    px_per_mm: f64,
    dark: bool,
) -> FillGraphics {
    let mut out = FillGraphics::default();
    let shapes = ed.fill_shapes();
    let copies = ed.copy_fills();
    let order = ed.fills_in_order();
    let ed = &*ed;
    let moving = ed.doc.in_transaction();
    cache.begin();
    let draft_scale = ed.doc.draft_style().scale;
    // The sketch's fills, then copies' fills over them.
    let fills = order
        .iter()
        .filter_map(|id| {
            Some((
                MeshKey::Fill(*id),
                ed.doc.fill(*id)?,
                &shapes.get(id)?.region,
            ))
        })
        .chain(
            copies
                .iter()
                .map(|c| (MeshKey::Copy(c.instance, c.index), &c.fill, &c.region)),
        );
    for (id, fill, region) in fills {
        cache.keep(id);
        let group = fill_group(
            ed,
            &mut |r| cache.get(id, r, moving),
            patterns,
            id,
            fill,
            region,
            view,
            px_per_mm,
            dark,
            draft_scale,
        );
        out.groups.extend(group);
    }
    cache.end();
    out
}

/// The graphics of one fill over `region`, as [`fill_graphics`] draws it, its triangles
/// found afresh (not kept): for a frame drawn from a changed copy of the drawing, such as a
/// solve easing into place. None if it doesn't show (a hidden layer, or out of `view`).
#[allow(clippy::too_many_arguments)]
pub fn fill_graphics_over(
    ed: &Editor,
    patterns: &PatternLibrary,
    id: FillId,
    region: &Region,
    view: Bounds,
    px_per_mm: f64,
    dark: bool,
) -> Option<FillGroup> {
    let fill = ed.doc.fill(id)?;
    fill_group(
        ed,
        &mut tessellate_fill,
        patterns,
        MeshKey::Fill(id),
        fill,
        region,
        view,
        px_per_mm,
        dark,
        ed.doc.draft_style().scale,
    )
}

/// The graphics of fill `id` over the area [`fill_graphics`] draws it over, cut to `view`,
/// its triangles from `cache` (the ones kept, or made once and kept): for a frame that
/// moves the fill's graphics by a map, such as a solve easing into place, where the view
/// the fill is drawn for is not the canvas's. `region` must be the area `fill_graphics`
/// keeps the fill's triangles for (its shape in [`Editor::fill_shapes`]): another one would
/// take that place in the cache. None if it doesn't show (a hidden layer, or out of `view`).
#[allow(clippy::too_many_arguments)]
pub fn fill_graphics_kept(
    ed: &Editor,
    cache: &mut MeshCache,
    patterns: &PatternLibrary,
    id: FillId,
    region: &Region,
    view: Bounds,
    px_per_mm: f64,
    dark: bool,
) -> Option<FillGroup> {
    let fill = ed.doc.fill(id)?;
    let key = MeshKey::Fill(id);
    fill_group(
        ed,
        &mut |r| cache.get(key, r, false),
        patterns,
        key,
        fill,
        region,
        view,
        px_per_mm,
        dark,
        ed.doc.draft_style().scale,
    )
}

/// One fill's graphics over `region`, its triangles from `mesh`. None if it doesn't show.
#[allow(clippy::too_many_arguments)]
fn fill_group(
    ed: &Editor,
    mesh: &mut dyn FnMut(&Region) -> Mesh,
    patterns: &PatternLibrary,
    id: MeshKey,
    fill: &Fill,
    region: &Region,
    view: Bounds,
    px_per_mm: f64,
    dark: bool,
    draft_scale: f64,
) -> Option<FillGroup> {
    let layer = ed.doc.layer(fill.layer);
    if layer.is_some_and(|l| !l.visible) {
        return None;
    }
    let bounds = region_bounds(region);
    if !bounds.intersects(&view) {
        return None;
    }
    let mut group = FillGroup {
        layer: fill.layer,
        fill: id,
        meshes: Vec::new(),
        lines: Vec::new(),
    };
    let own = fill.color.or(layer.and_then(|l| l.fill_colour()));
    let mut tint = |color: Rgb, alpha: f64, group: &mut FillGroup| {
        let mesh = mesh(region);
        let [r, g, b] = color.0;
        group.meshes.push(FillMesh {
            vertices: mesh.0.clone(),
            indices: mesh.1.clone(),
            color: [r, g, b, (alpha.clamp(0.0, 1.0) * 255.0).round() as u8],
        });
    };
    match &fill.kind {
        FillKind::Paper => tint(paper_color(dark), 1.0, &mut group),
        FillKind::Solid => {
            tint(
                own.unwrap_or(default_fill_color(dark)),
                fill.opacity,
                &mut group,
            );
        }
        FillKind::Hatch(h) => {
            if let Some(bg) = h.background {
                tint(bg, 1.0, &mut group);
            }
            let line = own.unwrap_or(default_line_color(dark));
            let scale = h.scale * if h.model { 1.0 } else { draft_scale };
            let placement = Placement {
                scale,
                angle: h.angle,
                origin: h.origin,
            };
            let hatching = patterns
                .get(&h.pattern)
                .filter(|p| p.min_spacing() * scale * px_per_mm >= MIN_HATCH_SPACING_PX)
                .map(|pattern| {
                    drift_draft::hatch(region, pattern, &placement, Some(view), HATCH_SEGMENT_LIMIT)
                })
                .filter(|hatching| !hatching.truncated);
            match hatching {
                // No pattern, too dense to see, or too much of it: a tint instead.
                None => tint(line, 0.25, &mut group),
                Some(hatching) => {
                    let weight = fill.weight.unwrap_or_default().0;
                    let arcs = hatching.arcs.into_iter().map(|a| {
                        if a.is_circle() {
                            Shape::Circle {
                                center: a.center,
                                radius: a.radius,
                            }
                        } else {
                            Shape::Arc {
                                center: a.center,
                                radius: a.radius,
                                start: a.start,
                                sweep: a.sweep,
                            }
                        }
                    });
                    let lines = hatching
                        .segments
                        .into_iter()
                        .map(|[a, b]| Shape::Line { a, b });
                    group.lines.extend(lines.chain(arcs).map(|shape| {
                        let mut item = SketchItem::new(shape);
                        item.color = own.map(|c| c.0);
                        item.weight = weight;
                        item
                    }));
                }
            }
        }
    }
    Some(group)
}

pub fn region_bounds(region: &Region) -> Bounds {
    let mut b = Bounds::EMPTY;
    for p in region.outer.polygon(drift_core::tolerance::FLATTEN_MM) {
        b.include(p);
    }
    // Flattening can cut inside an arc: pad a little.
    let pad = b.size().max_element() * 0.02;
    b.min -= DVec2::splat(pad);
    b.max += DVec2::splat(pad);
    b
}

#[cfg(test)]
mod tests {
    use super::*;
    use drift_core::Document;

    thread_local! {
        /// Moved fills found the general way only (the drawing never taken as moving as one).
        pub(super) static GENERAL_ONLY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    /// The moved fills' shapes and the fills with none, as `moved_fill_shapes` finds them.
    fn moved_shapes(ed: &Editor, general: bool) -> (String, BTreeSet<FillId>) {
        GENERAL_ONLY.set(general);
        let fills: Vec<(FillId, Fill)> = ed.doc.fills().map(|(id, f)| (id, f.clone())).collect();
        let mut kept = ed.kept_fill_shapes();
        let none = ed.moved_fill_shapes(&fills, &mut kept);
        GENERAL_ONLY.set(false);
        (format!("{kept:?}"), none)
    }

    /// The solid curves of a drawing that moved as one are searched in the tree they had, and
    /// answer as looking at every one does (#370); one that went its own way, or is gone, and
    /// the tree is made again.
    #[test]
    fn solid_curves_moved_as_one_are_searched_in_the_tree_they_had() {
        let mut seed = 7u64;
        let mut rnd = move || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 11) as f64 / (1u64 << 53) as f64
        };
        // Far from the origin, where rounding is bigger.
        let origin = DVec2::new(7.3e8, -1.1e9);
        let mut shapes: Vec<(EntityId, Shape)> = Vec::new();
        let mut doc = Document::new();
        for k in 0..400 {
            let id = doc.add_point(DVec2::ZERO);
            let a = origin + DVec2::new(rnd(), rnd()) * 1000.0;
            let shape = if k % 3 == 0 {
                Shape::Circle {
                    center: a,
                    radius: 1.0 + rnd() * 20.0,
                }
            } else {
                Shape::Line {
                    a,
                    b: a + DVec2::new(rnd() - 0.5, rnd() - 0.5) * 80.0,
                }
            };
            shapes.push((id, shape));
        }
        let made = |shapes: &[(EntityId, Shape)]| {
            SolidCurves::new(shapes.iter().map(|(id, s)| (*id, *s, s.bounds())).collect())
        };
        let mut check = |solid: &SolidCurves, at: DVec2| {
            for _ in 0..200 {
                let min = at + DVec2::new(rnd(), rnd()) * 1000.0;
                let near = Bounds {
                    min,
                    max: min + DVec2::new(rnd(), rnd()) * 60.0,
                };
                let found: Vec<EntityId> = solid.near(&near).iter().map(|c| c.0).collect();
                let looked: Vec<EntityId> = (solid.curves.iter())
                    .filter(|(_, _, b)| b.intersects(&near))
                    .map(|c| c.0)
                    .collect();
                assert_eq!(found, looked);
            }
            // Boxes that only just touch a curve's, on either side.
            for (id, _, b) in &solid.curves {
                for near in [
                    Bounds {
                        min: b.max,
                        max: b.max + 1.0,
                    },
                    Bounds {
                        min: b.min - 1.0,
                        max: b.min,
                    },
                ] {
                    let found = solid.near(&near);
                    assert!(found.iter().any(|c| c.0 == *id), "{id:?} missed");
                }
            }
        };
        let mut solid = made(&shapes);
        check(&solid, origin);
        let tree = solid
            .boxes
            .get()
            .expect("a tree, searched often")
            .tree
            .clone();
        let mut at = origin;
        for d in [
            DVec2::new(0.1, -0.3),
            DVec2::new(-1234.567, 1e-7),
            DVec2::ZERO,
            DVec2::new(3.3e5, -7.7e6),
        ] {
            at += d;
            for (_, s) in &mut shapes {
                match s {
                    Shape::Line { a, b } => (*a, *b) = (*a + d, *b + d),
                    Shape::Circle { center, .. } => *center += d,
                    _ => {}
                }
            }
            solid = made(&shapes).carrying(&solid);
            let kept = solid.boxes.get().expect("carried");
            assert!(Rc::ptr_eq(&kept.tree, &tree), "the tree made again");
            check(&solid, at);
        }
        // One of them longer by no more than rounding may be out here (1e-9 of 1e9): found by
        // looking that much wider, until those add up.
        let mut kept = 0;
        for _ in 0..5 {
            if let Shape::Line { b, .. } = &mut shapes[1].1 {
                b.x += 0.4;
            }
            solid = made(&shapes).carrying(&solid);
            kept += usize::from(solid.boxes.get().is_some());
            check(&solid, at);
        }
        assert!((1..5).contains(&kept), "kept {kept} times");
        // One of them longer by more.
        if let Shape::Line { b, .. } = &mut shapes[1].1 {
            b.x += 5.0;
        }
        let other = made(&shapes).carrying(&solid);
        assert!(other.boxes.get().is_none(), "one went its own way");
        check(&other, at);
        // One gone, and another in its place.
        let last = shapes.len() - 1;
        let gone = made(&shapes[..last]).carrying(&other);
        assert!(gone.boxes.get().is_none(), "one is gone");
        shapes[last].0 = doc.add_point(DVec2::ZERO);
        let swapped = made(&shapes).carrying(&other);
        assert!(swapped.boxes.get().is_none(), "one is another");
    }

    /// A drawing moved far out and back is still found by a box that only just touches it:
    /// how far it went is off by the rounding out there.
    #[test]
    fn a_curve_moved_far_out_and_back_is_found_in_the_tree_it_had() {
        let mut seed = 5u64;
        let mut rnd = move || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 11) as f64 / (1u64 << 53) as f64 - 0.5
        };
        let id = Document::new().add_point(DVec2::ZERO);
        let mut kept = 0;
        for _ in 0..4000 {
            let mut a = DVec2::new(rnd(), rnd()) * 100.0;
            let mut b = a + DVec2::new(rnd(), rnd()) * 50.0;
            let made = |a: DVec2, b: DVec2| {
                let shape = Shape::Line { a, b };
                SolidCurves::new(vec![(id, shape, shape.bounds())])
            };
            let mut solid = made(a, b);
            for _ in 0..=SolidCurves::UNTREED {
                solid.near(&solid.curves[0].2);
            }
            let far = DVec2::new(rnd(), rnd()) * 2e10;
            let near = DVec2::new(rnd(), rnd());
            for d in [near, far, -far, near] {
                (a, b) = (a + d, b + d);
                solid = made(a, b).carrying(&solid);
                if solid.boxes.get().is_none() {
                    break;
                }
                kept += 1;
                let on = solid.curves[0].2;
                for near in [
                    Bounds {
                        min: on.max,
                        max: on.max + 1.0,
                    },
                    Bounds {
                        min: on.min - 1.0,
                        max: on.min,
                    },
                ] {
                    assert_eq!(solid.near(&near).len(), 1, "missed after {d}");
                }
            }
        }
        assert!(kept > 8000, "kept {kept} times");
    }

    #[test]
    fn fills_moved_as_one_are_found_as_the_general_way_finds_them() {
        // A grid of filled squares (some sharing sides), loose points on no curve, a far
        // line, and a line on a hidden layer from a square's corner. Each round, inside one
        // move: everything moved as one, all that shows moved as one (the loose points and
        // the hidden line's far end left, as a move of every curve shown leaves them), some
        // squares moved and the rest left, one part stopping while the others go on, a
        // curve reshaped, and a point added. Every frame, the shapes kept are the general
        // way's.
        let mut seed: u64 = 0x2545_f491_4f6c_dd1d;
        let mut rnd = move |n: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed % n
        };
        let (mut as_one, mut shown_as_one) = (0, 0);
        for round in 0..28 {
            let mut doc = Document::new();
            let mut squares: Vec<Vec<EntityId>> = Vec::new();
            for i in 0..4 {
                for j in 0..3 {
                    // (Columns of squares side by side, touching or apart.)
                    let (x, y) = (i as f64 * (20.0 + rnd(2) as f64 * 10.0), j as f64 * 20.0);
                    let p = [(0.0, 0.0), (20.0, 0.0), (20.0, 20.0), (0.0, 20.0)]
                        .map(|(a, b)| doc.add_point(DVec2::new(x + a, y + b)));
                    let mut ids: Vec<EntityId> = p.to_vec();
                    for k in 0..4 {
                        ids.push(doc.add_line(p[k], p[(k + 1) % 4]).unwrap());
                    }
                    squares.push(ids);
                }
            }
            for k in 0..3 {
                doc.add_point(DVec2::new(-50.0 + k as f64, 90.0));
            }
            let (a, b) = (
                doc.add_point(DVec2::new(400.0, 0.0)),
                doc.add_point(DVec2::new(420.0, 0.0)),
            );
            doc.add_line(a, b).unwrap();
            let mut hidden = drift_core::Layer::new("Hidden");
            hidden.visible = false;
            let hidden = doc.add_layer(hidden);
            let far = doc.add_point(DVec2::new(-30.0, -30.0));
            let line = doc.add_line(squares[0][0], far).unwrap();
            doc.set_entity_layer(line, hidden).unwrap();
            let mut ed = Editor::new(doc);
            ed.sync();
            // Area fills (as imports bring them), not shapes' fills.
            let regions = ed.regions();
            let region_ids = ed.region_ids();
            ed.doc.begin();
            for (k, sq) in squares.iter().enumerate() {
                if k % 3 != 2 {
                    let at = ed.doc.point(sq[0]).unwrap() + DVec2::splat(5.0);
                    let r = region_at(&regions, at).expect("an area");
                    let mut boundary: Vec<EntityId> = r
                        .outer
                        .curves()
                        .into_iter()
                        .map(|i| region_ids[i])
                        .collect();
                    boundary.sort_unstable();
                    boundary.dedup();
                    ed.doc.add_fill(Fill::new(boundary, at, FillKind::Solid));
                }
            }
            assert!(ed.commit_import("Fills"));
            ed.settle_areas();
            ed.fill_shapes();
            let start: Vec<(EntityId, DVec2)> = ed
                .doc
                .iter()
                .filter_map(|(id, e)| match e.kind {
                    drift_core::EntityKind::Point(p) => Some((id, p)),
                    _ => None,
                })
                .collect();
            let part: BTreeSet<EntityId> = squares
                .iter()
                .enumerate()
                .filter(|(k, _)| (round + k) % 4 != 0)
                .flat_map(|(_, s)| s.iter().copied())
                .collect();
            ed.doc.begin();
            ed.fill_shapes();
            let kind = round % 7;
            let step = DVec2::new(1.5 + rnd(5) as f64 * 0.7, -0.4 * rnd(4) as f64);
            for frame in 1..=6 {
                let to = step * frame as f64;
                for &(id, p) in &start {
                    let d = match kind {
                        // Everything as one (an all-curves move).
                        0 | 1 => to,
                        // Some squares; the rest stay.
                        2 => {
                            if part.contains(&id) {
                                to
                            } else {
                                DVec2::ZERO
                            }
                        }
                        // All that shows: every point a shown curve uses.
                        6 => {
                            if ed.index.users_of(id).next().is_some() {
                                to
                            } else {
                                DVec2::ZERO
                            }
                        }
                        // One part stops after frame 3 (the stop rule).
                        3 => {
                            if part.contains(&id) {
                                to
                            } else {
                                step * frame.min(3) as f64
                            }
                        }
                        // Everything, but one point a little off (not as one).
                        _ => {
                            to + if id == start[5].0 {
                                DVec2::new(0.0, 1e-3)
                            } else {
                                DVec2::ZERO
                            }
                        }
                    };
                    // (Points left where they were aren't touched.)
                    if d != DVec2::ZERO {
                        ed.doc.set_point(id, p + d).unwrap();
                    }
                }
                if kind == 5 && frame == 4 {
                    ed.doc.add_point(DVec2::new(-80.0, -80.0));
                }
                ed.sync();
                // (The first frame's keeps the shapes as the move found them.)
                ed.fill_shapes();
                assert!(ed.fill_shapes_at_begin.is_some());
                let general = moved_shapes(&ed, true);
                let fast = moved_shapes(&ed, false);
                assert_eq!(fast, general, "round {round} (kind {kind}), frame {frame}");
                if kind <= 1 || kind == 6 {
                    assert!(general.0.matches("FillShape").count() >= 8, "{}", general.0);
                    as_one += 1;
                }
                if kind == 6 {
                    // (Found by the short cut: everything round any fill moved with it.)
                    assert!(TransactionMoves::of(&ed).everything, "round {round}");
                    shown_as_one += 1;
                }
            }
            ed.doc.rollback();
        }
        assert!(as_one > 0 && shown_as_one > 0);
    }

    fn plate() -> (Editor, Vec<EntityId>) {
        let mut doc = Document::new();
        let p = [(0.0, 0.0), (40.0, 0.0), (40.0, 20.0), (0.0, 20.0)]
            .map(|(x, y)| doc.add_point(DVec2::new(x, y)));
        let lines = (0..4)
            .map(|i| doc.add_line(p[i], p[(i + 1) % 4]).unwrap())
            .collect();
        let c = doc.add_point(DVec2::new(20.0, 10.0));
        doc.add_circle(c, 5.0).unwrap();
        (Editor::new(doc), lines)
    }

    #[test]
    fn fills_find_and_follow_their_region() {
        let (mut ed, lines) = plate();
        let id = ed.add_fill_at(DVec2::new(5.0, 5.0)).unwrap();
        let fill = ed.doc.fill(id).unwrap().clone();
        let mut expected = lines.clone();
        expected.sort();
        assert_eq!(fill.boundary, expected);
        let shape = ed.fill_shapes()[&id].clone();
        assert!(!shape.lost);
        assert_eq!(shape.region.holes.len(), 1, "the hole is excluded");
        assert_eq!(ed.fill_at(DVec2::new(5.0, 5.0)), Some(id));
        assert_eq!(ed.fill_at(DVec2::new(20.0, 10.0)), None, "inside the hole");

        // Move the whole plate: the fill follows.
        ed.doc.begin();
        let all: Vec<EntityId> = ed.doc.iter().map(|(e, _)| e).collect();
        ed.doc.translate(all, DVec2::new(100.0, 0.0));
        ed.commit("Move");
        let shape = ed.fill_shapes()[&id].clone();
        assert!(!shape.lost);
        assert!((shape.region.centroid.x - 120.0).abs() < 1e-6);

        // Delete an edge: a shape (#202) with nothing closed round it, the fill keeps its
        // last shape until undone.
        assert!(ed.shape_outline(id).is_some());
        ed.doc.begin();
        ed.doc.delete([lines[1]]);
        ed.commit("Delete");
        assert!(ed.fill_shapes()[&id].lost);
        ed.undo();
        assert!(!ed.fill_shapes()[&id].lost);
    }

    /// The fill of a shape drawn as one is on the shape's layer, whatever the current one is.
    /// An area that isn't such a shape is filled on the current layer, and so is a shape on a
    /// locked layer or on two layers.
    #[test]
    fn a_shapes_fill_goes_on_the_shapes_layer() {
        let (mut ed, lines) = plate();
        let walls = ed.add_layer("Walls");
        let notes = ed.add_layer("Notes");
        ed.doc.begin();
        for id in &lines {
            ed.doc.set_entity_layer(*id, walls).unwrap();
        }
        ed.doc
            .add_path(drift_core::Path {
                curves: lines.clone(),
                closed: true,
            })
            .unwrap();
        ed.commit("A shape on Walls");
        ed.set_current_layer(notes);
        let layer_of = |ed: &Editor, id| ed.doc.fill(id).unwrap().layer;
        let fill = ed.add_fill_at(DVec2::new(5.0, 5.0)).unwrap();
        assert_eq!(layer_of(&ed, fill), walls);
        // The disc's circle isn't a shape drawn as one: the current layer.
        let disc = ed.add_fill_at(DVec2::new(20.0, 11.0)).unwrap();
        assert_eq!(layer_of(&ed, disc), notes);
        ed.undo();
        ed.undo();
        // The shape's layer locked: the current layer.
        ed.set_layers_flag(crate::editor::LayerFlag::Locked, &[(walls, true)], "Lock");
        let locked = ed.add_fill_at(DVec2::new(5.0, 5.0)).unwrap();
        assert_eq!(layer_of(&ed, locked), notes);
        ed.undo();
        ed.undo();
        // The shape on two layers: the current layer.
        ed.doc.begin();
        ed.doc.set_entity_layer(lines[0], LayerId::DEFAULT).unwrap();
        ed.commit("Move to layer");
        let mixed = ed.add_fill_at(DVec2::new(5.0, 5.0)).unwrap();
        assert_eq!(layer_of(&ed, mixed), notes);
    }

    #[test]
    fn filling_a_filled_area_again_restyles_instead_of_stacking() {
        let (mut ed, _) = plate();
        let first = ed.add_fill_at(DVec2::new(5.0, 5.0)).unwrap();
        // Same style again: nothing new, nothing to undo.
        let steps = ed.history.can_undo();
        assert_eq!(ed.add_fill_at(DVec2::new(30.0, 15.0)).unwrap(), first);
        assert_eq!(ed.doc.fills().count(), 1);
        assert_eq!(ed.history.can_undo(), steps);
        // Another pattern: the existing hatch changes to it.
        ed.prefs.fill_style.kind = FillKind::Hatch(drift_core::Hatch::new("ANSI37"));
        assert_eq!(ed.add_fill_at(DVec2::new(5.0, 5.0)).unwrap(), first);
        assert_eq!(ed.doc.fills().count(), 1);
        assert!(matches!(
            &ed.doc.fill(first).unwrap().kind,
            FillKind::Hatch(h) if h.pattern == "ANSI37"
        ));
        assert_eq!(ed.selected_fills, [first].into());
        // A different area (the disc inside the hole) still gets its own fill.
        ed.add_fill_at(DVec2::new(20.0, 11.0)).unwrap();
        assert_eq!(ed.doc.fills().count(), 2);
    }

    #[test]
    fn a_picked_fill_brings_its_boundary_and_holes() {
        let (mut ed, lines) = plate();
        let id = ed.add_fill_at(DVec2::new(5.0, 5.0)).unwrap();
        // As an import brings it: an area fill (a shape's fill brings its outline alone).
        let mut fill = ed.doc.fill(id).unwrap().clone();
        let path = fill.path.take();
        ed.doc.begin();
        ed.doc.set_fill(id, fill);
        if let Some(p) = path {
            ed.doc.remove_path(p);
        }
        assert!(ed.commit_import("Area fill"));
        assert_eq!(ed.selected_fills, [id].into());
        let (curves, centre) = ed.selected_fill_curves().expect("curves");
        // The four edges and the hole's circle.
        assert_eq!(curves.len(), 5);
        assert!(lines.iter().all(|l| curves.contains(l)));
        assert!((centre - DVec2::new(20.0, 10.0)).length() < 1e-6);
    }

    #[test]
    fn nothing_to_fill_outside_closed_areas() {
        let (mut ed, _) = plate();
        assert!(ed.add_fill_at(DVec2::new(-10.0, -10.0)).is_err());
        assert_eq!(ed.doc.fills().count(), 0);
        // The disc inside the plate is its own area.
        let disc = ed.add_fill_at(DVec2::new(20.0, 11.0)).unwrap();
        assert_eq!(ed.doc.fill(disc).unwrap().boundary.len(), 1);
    }

    /// A fill drawn over a region of its own (a frame easing into place) is drawn as the
    /// canvas draws it over its shape: the same triangles and hatch lines, solid or hatched,
    /// zoomed in or out; nothing out of view.
    #[test]
    fn fill_graphics_over_its_own_shape_matches_fill_graphics() {
        let (mut ed, _) = plate();
        let id = ed.add_fill_at(DVec2::new(5.0, 5.0)).unwrap();
        let mut cache = MeshCache::default();
        let mut patterns = PatternLibrary::default();
        patterns.update(ed.doc.custom_patterns());
        let view = Bounds {
            min: DVec2::splat(-10.0),
            max: DVec2::splat(60.0),
        };
        for solid in [false, true] {
            if solid {
                let mut fill = ed.doc.fill(id).unwrap().clone();
                fill.kind = FillKind::Solid;
                ed.update_fill(id, fill);
            }
            for zoom in [10.0, 0.1] {
                let all = fill_graphics(&mut ed, &mut cache, &patterns, view, zoom, true);
                let drawn = &all.groups[0];
                let region = ed.fill_shapes()[&id].region.clone();
                let over = fill_graphics_over(&ed, &patterns, id, &region, view, zoom, true)
                    .expect("in view");
                assert!(!drawn.meshes.is_empty() || !drawn.lines.is_empty());
                assert_eq!(over.meshes, drawn.meshes, "solid {solid}, zoom {zoom}");
                assert_eq!(over.lines, drawn.lines, "solid {solid}, zoom {zoom}");
                assert_eq!((over.layer, over.fill), (drawn.layer, drawn.fill));
            }
        }
        let away = Bounds {
            min: DVec2::splat(500.0),
            max: DVec2::splat(600.0),
        };
        let region = ed.fill_shapes()[&id].region.clone();
        assert!(fill_graphics_over(&ed, &patterns, id, &region, away, 10.0, true).is_none());
    }

    /// A fill drawn over its shape for another view (a frame easing into place) takes the
    /// triangles the canvas keeps: drawn as `fill_graphics_over` draws it, with nothing
    /// tessellated again. One the canvas didn't draw (out of its view) is tessellated once
    /// and kept from then on.
    #[test]
    fn fill_graphics_kept_draws_from_the_kept_triangles() {
        let (mut ed, _) = plate();
        let id = ed.add_fill_at(DVec2::new(5.0, 5.0)).unwrap();
        // Hatched over a background (triangles and lines).
        let mut hatch = ed.doc.fill(id).unwrap().clone();
        hatch.kind = FillKind::Hatch(drift_core::Hatch {
            background: Some(Rgb([0x20, 0x40, 0x60])),
            ..drift_core::Hatch::new("ANSI31")
        });
        ed.update_fill(id, hatch);
        let mut cache = MeshCache::default();
        let mut patterns = PatternLibrary::default();
        patterns.update(ed.doc.custom_patterns());
        let view = Bounds {
            min: DVec2::splat(-10.0),
            max: DVec2::splat(60.0),
        };
        // Half of it, as a map carries part of the canvas onto it.
        let part = Bounds {
            min: DVec2::splat(-10.0),
            max: DVec2::new(20.0, 60.0),
        };
        for solid in [false, true] {
            if solid {
                let mut fill = ed.doc.fill(id).unwrap().clone();
                fill.kind = FillKind::Solid;
                ed.update_fill(id, fill);
            }
            fill_graphics(&mut ed, &mut cache, &patterns, view, 10.0, true);
            let region = ed.fill_shapes()[&id].region.clone();
            let made = tessellations();
            let kept =
                fill_graphics_kept(&ed, &mut cache, &patterns, id, &region, part, 10.0, true)
                    .expect("in view");
            assert_eq!(tessellations(), made, "solid {solid}: nothing tessellated");
            let over = fill_graphics_over(&ed, &patterns, id, &region, part, 10.0, true).unwrap();
            assert!(!kept.meshes.is_empty(), "solid {solid}");
            assert_eq!(kept.meshes, over.meshes, "solid {solid}");
            assert_eq!(kept.lines, over.lines, "solid {solid}");
            assert_eq!(!solid, !kept.lines.is_empty(), "hatched: its lines");
            assert_eq!((kept.layer, kept.fill), (over.layer, over.fill));
        }
        // Not drawn by the canvas (out of its view), then drawn for where it is shown.
        let away = Bounds {
            min: DVec2::splat(500.0),
            max: DVec2::splat(600.0),
        };
        let mut fresh = MeshCache::default();
        assert!(
            fill_graphics(&mut ed, &mut fresh, &patterns, away, 10.0, true)
                .groups
                .is_empty()
        );
        let region = ed.fill_shapes()[&id].region.clone();
        let made = tessellations();
        for _ in 0..3 {
            fill_graphics(&mut ed, &mut fresh, &patterns, away, 10.0, true);
            fill_graphics_kept(&ed, &mut fresh, &patterns, id, &region, view, 10.0, true)
                .expect("in view");
        }
        assert_eq!(tessellations(), made + 1, "tessellated once, then kept");
        assert!(
            fill_graphics_kept(&ed, &mut fresh, &patterns, id, &region, away, 10.0, true).is_none()
        );
    }

    #[test]
    fn hatch_graphics_and_density_fallback() {
        let (mut ed, _) = plate();
        ed.add_fill_at(DVec2::new(5.0, 5.0)).unwrap();
        let mut cache = MeshCache::default();
        let mut patterns = PatternLibrary::default();
        patterns.update(ed.doc.custom_patterns());
        let view = Bounds {
            min: DVec2::splat(-10.0),
            max: DVec2::splat(60.0),
        };
        // Zoomed in: real hatch lines.
        let g = fill_graphics(&mut ed, &mut cache, &patterns, view, 10.0, true);
        assert_eq!(g.groups.len(), 1);
        assert!(g.meshes().is_empty());
        assert!(g.lines().len() > 10);
        // Zoomed far out: a tint instead.
        let g = fill_graphics(&mut ed, &mut cache, &patterns, view, 0.1, true);
        let meshes = g.meshes();
        assert_eq!(meshes.len(), 1);
        assert!(g.lines().is_empty());
        let (vertices, indices) = (&meshes[0].vertices, &meshes[0].indices);
        // The tessellation covers the plate minus the hole.
        let area: f64 = indices
            .as_chunks::<3>()
            .0
            .iter()
            .map(|t| {
                let [a, b, c] = [0, 1, 2].map(|k| vertices[t[k] as usize]);
                (b - a).perp_dot(c - a).abs() / 2.0
            })
            .sum();
        let expected = 800.0 - std::f64::consts::PI * 25.0;
        assert!((area - expected).abs() < 0.5, "{area}");
    }

    #[test]
    fn imported_patterns_override_and_list() {
        let mut lib = PatternLibrary::default();
        lib.update("*ANSI31, Mine\n0, 0,0, 0,5\n*ZIG, Zig\n45, 0,0, 0,1\n");
        assert_eq!(lib.get("ansi31").unwrap().description, "Mine");
        assert!(lib.get("ZIG").is_some());
        assert_eq!(lib.all().filter(|p| p.name == "ANSI31").count(), 1);
    }

    #[test]
    fn overlapping_and_coincident_outlines_find_tessellate_and_hatch() {
        // Two arrows of lines, the second shifted along the first: edges along each other,
        // corners on each other's edges, right on top, or a hair off. Finding the areas,
        // tessellating and hatching them must not panic.
        use drift_core::Shape;
        let mut seed: u64 = 99;
        let mut rnd = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % 1_000_000) as f64 / 1_000_000.0
        };
        let patterns = PatternLibrary::default();
        let pattern = patterns.get("ANSI31").unwrap().clone();
        let tiny = [0.0, 1e-5, -1.6e-5, 1e-7, 1e-9, 1e-12, 3e-4, -2e-6];
        for _ in 0..3000 {
            let s = 0.5 + rnd() * 400.0;
            let o = DVec2::new(rnd() * 400.0 - 200.0, rnd() * 400.0 - 200.0);
            let a = [(0.0, 0.0), (0.6, 0.2), (1.0, 0.2), (1.0, -0.2), (0.6, -0.2)]
                .map(|(x, y)| o + DVec2::new(x, y) * s);
            let along = match (rnd() * 5.0) as u32 {
                0 => 0.15 * s,
                1 => rnd() * s,
                2 => 0.4 * s,
                3 => 0.0,
                _ => (rnd() * 20.0).round() * 0.05 * s,
            };
            let across = match (rnd() * 4.0) as u32 {
                0 => 0.4 * s,
                1 => 0.2 * s,
                _ => 0.0,
            };
            let d = DVec2::new(
                along + tiny[(rnd() * 8.0) as usize],
                across + tiny[(rnd() * 8.0) as usize],
            );
            let b = a.map(|p| p + d);
            let curves: Vec<Shape> = [a, b]
                .iter()
                .flat_map(|p| {
                    (0..5).map(|i| Shape::Line {
                        a: p[i],
                        b: p[(i + 1) % 5],
                    })
                })
                .collect();
            let placement = Placement {
                scale: 1.0,
                angle: 0.0,
                origin: DVec2::ZERO,
            };
            for region in &drift_geom::regions::regions(&curves) {
                let _ = tessellate(region, drift_core::tolerance::FLATTEN_MM);
                let _ = drift_draft::hatch(region, &pattern, &placement, None, HATCH_SEGMENT_LIMIT);
            }
        }
    }
}
