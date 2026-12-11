//! A linked view's range and its automatic guides (prototype on the slice 0 links, never
//! merged; docs/linked-views-proof.md, "View range and automatic guides").
//!
//! A [`ProofView`] is what a placed linked view keeps: its frame (as its links have it), the
//! mark it came from, and its **range**, as Revit's view range is in plan: the near plane
//! (through the mark, square to the look; a section's cut line), the far plane `depth` on
//! along the look, and the crop, `[lo, hi]` along `u`. With **Automatic guides** on, the view
//! keeps one guide for every feature it sees first inside its range, in step with the plan on
//! every commit ([`Editor::update_auto_views`]): wall corners and jambs whose point no nearer
//! wall face hides, and line ends, circle and arc edges, offset corners and sketch points not
//! hidden behind a wall. Only walls hide; an opening is a gap in its wall, so what is behind
//! it shows through.
//!
//! The views are kept in the document, not the editor: written into the locked guides
//! layer's name (which no panel shows), so every change to them is journalled with the edit
//! that made it and undo and redo give them back exactly (slice 2 gives them a record of
//! their own). Links stay in the editor as before; an automatic link is marked `auto` and
//! its view's id, and which of them their views no longer see (`unseen`) is found again from
//! the drawing after undo and redo.

use std::collections::HashSet;
use std::fmt::Write as _;
use std::rc::Rc;

use drift_core::{Annotation, AnnotationId, CornerKey, Layer, Station, WallFace};

use super::links::{
    GUIDES_LAYER, LinkFrame, LinkSource, curve_extreme, in_sweep, offset_vertex_name,
};
use super::*;

/// What follows the guides layer's own name in it: the views.
const PAYLOAD: char = '\u{1}';

/// How close (mm) a point is to the range's edge to be in it, or to a face's end not to be
/// hidden by it.
const EPS: f64 = 1e-6;

/// How close (mm) two places along `u` are for the range to count them as one: sources
/// there give one guide, and a guide there already has it. (Far below what a drawing shows:
/// an imported or hand-drawn line end a hair off a wall's corner gives no second guide.)
pub const SAME_PLACE: f64 = 0.1;

/// The view range (in the view's frame: `s` along `u`, `d` along the look from `S`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewRange {
    /// The near plane, along the look from `S` (0: through the mark, or on the cut line).
    pub near: f64,
    /// How far the far plane is beyond the near one.
    pub depth: f64,
    /// The crop along `u`, from `S`: `[lo, hi]`.
    pub crop: [f64; 2],
}

impl ViewRange {
    /// The smallest depth or crop width a range may have (mm).
    pub const MIN: f64 = 1.0;

    /// The far plane, along the look from `S`.
    pub fn far(&self) -> f64 {
        self.near + self.depth
    }

    /// Whether it is a range a view can have: finite, deep and wide enough.
    pub fn is_valid(&self) -> bool {
        [self.near, self.depth, self.crop[0], self.crop[1]]
            .iter()
            .all(|x| x.is_finite())
            && self.depth >= Self::MIN - EPS
            && self.crop[1] - self.crop[0] >= Self::MIN - EPS
    }
}

/// A linked view: its frame, the mark it came from, its range, and whether its range makes
/// its guides.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProofView {
    pub id: u32,
    pub frame: LinkFrame,
    pub mark: Option<AnnotationId>,
    pub range: ViewRange,
    /// Automatic guides: the range keeps the view's guides in step with the plan.
    pub auto: bool,
}

/// Why an automatic guide's view no longer sees its source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unseen {
    /// A nearer wall face hides it.
    Hidden,
    /// It is outside the range (before the near plane, past the far plane, or cropped).
    OutOfRange,
    /// Its layer (or its wall's) is hidden.
    LayerHidden,
    /// It was made construction geometry.
    Construction,
    /// It is drawn on this view's own guides (decision 11: it would feed them).
    OnViewGuides,
    /// The view no longer counts it for another reason (it became a wall's, or a guide's).
    NotCounted,
}

impl Unseen {
    /// The words for it, after "Broken: " (`wall`: a wall's corner or a jamb).
    pub fn why(self, wall: bool) -> &'static str {
        match (self, wall) {
            (Unseen::Hidden, true) => "its face is hidden from this view",
            (Unseen::Hidden, false) => "it is hidden behind a wall in this view",
            (Unseen::OutOfRange, _) => "it is outside the view range",
            (Unseen::LayerHidden, _) => "its layer is hidden",
            (Unseen::Construction, _) => "it is construction geometry now",
            (Unseen::OnViewGuides, _) => "it is drawn on this view's guides",
            (Unseen::NotCounted, _) => "the view range no longer counts it",
        }
    }
}

/// A handle on a view's range.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RangeHandle {
    /// The far plane's middle: the depth.
    Depth,
    /// A crop end (`hi`: the end along `u`), on the far plane or the near one.
    Crop { hi: bool, far: bool },
}

impl ProofView {
    /// Where `p` is in the view's terms: `(s, d)`, along `u` and along the look from `S`.
    pub fn local(&self, p: DVec2) -> DVec2 {
        let r = p - self.frame.s_origin;
        DVec2::new(r.dot(self.frame.u), r.dot(self.frame.look()))
    }

    /// The plan point at `(s, d)` in the view's terms.
    pub fn world(&self, s: f64, d: f64) -> DVec2 {
        self.frame.s_origin + s * self.frame.u + d * self.frame.look()
    }

    /// Whether `p` lies in the range (its edges included).
    pub fn in_range(&self, p: DVec2) -> bool {
        in_range(&self.range, self.local(p))
    }

    /// The range's corners: near at its crop's start and end, far at its end and start.
    pub fn outline(&self) -> [DVec2; 4] {
        outline(self, &self.range)
    }

    /// The handles on `range` drawn for this view, and where each is.
    pub fn handles(&self, range: &ViewRange) -> Vec<(RangeHandle, DVec2)> {
        let r = range;
        let mid = (r.crop[0] + r.crop[1]) * 0.5;
        vec![
            (RangeHandle::Depth, self.world(mid, r.far())),
            (
                RangeHandle::Crop {
                    hi: false,
                    far: true,
                },
                self.world(r.crop[0], r.far()),
            ),
            (
                RangeHandle::Crop {
                    hi: true,
                    far: true,
                },
                self.world(r.crop[1], r.far()),
            ),
            (
                RangeHandle::Crop {
                    hi: false,
                    far: false,
                },
                self.world(r.crop[0], r.near),
            ),
            (
                RangeHandle::Crop {
                    hi: true,
                    far: false,
                },
                self.world(r.crop[1], r.near),
            ),
        ]
    }

    /// The range with handle `h` dragged to `q`: the depth, or a crop end, follows it (never
    /// past the other end, nor shallower than [`ViewRange::MIN`]).
    pub fn dragged(&self, h: RangeHandle, q: DVec2) -> ViewRange {
        let at = self.local(q);
        let mut r = self.range;
        match h {
            RangeHandle::Depth => r.depth = (at.y - r.near).max(ViewRange::MIN),
            RangeHandle::Crop { hi: false, .. } => {
                r.crop[0] = at.x.min(r.crop[1] - ViewRange::MIN);
            }
            RangeHandle::Crop { hi: true, .. } => {
                r.crop[1] = at.x.max(r.crop[0] + ViewRange::MIN);
            }
        }
        r
    }
}

fn in_range(r: &ViewRange, at: DVec2) -> bool {
    at.y >= r.near - EPS
        && at.y <= r.far() + EPS
        && at.x >= r.crop[0] - EPS
        && at.x <= r.crop[1] + EPS
}

fn outline(v: &ProofView, r: &ViewRange) -> [DVec2; 4] {
    [
        v.world(r.crop[0], r.near),
        v.world(r.crop[1], r.near),
        v.world(r.crop[1], r.far()),
        v.world(r.crop[0], r.far()),
    ]
}

/// The views written after the guides layer's name, to the bit.
fn encode(views: &[ProofView]) -> String {
    let mut out = String::from(GUIDES_LAYER);
    if views.is_empty() {
        return out;
    }
    out.push(PAYLOAD);
    for (k, v) in views.iter().enumerate() {
        if k > 0 {
            out.push(';');
        }
        let _ = write!(
            out,
            "{},{},{}",
            v.id,
            v.mark.map_or("-".to_owned(), |m| m.0.to_string()),
            u8::from(v.auto)
        );
        let f = &v.frame;
        for x in [
            f.s_origin.x,
            f.s_origin.y,
            f.u.x,
            f.u.y,
            f.t_origin.x,
            f.t_origin.y,
            f.v.x,
            f.v.y,
            f.reach[0],
            f.reach[1],
            v.range.near,
            v.range.depth,
            v.range.crop[0],
            v.range.crop[1],
        ] {
            let _ = write!(out, ",{:016x}", x.to_bits());
        }
    }
    out
}

/// The views a guides layer's name holds (none if it holds none, or can't be read).
fn decode(name: &str) -> Vec<ProofView> {
    let Some((_, payload)) = name.split_once(PAYLOAD) else {
        return Vec::new();
    };
    payload
        .split(';')
        .filter_map(|v| {
            let parts: Vec<&str> = v.split(',').collect();
            if parts.len() != 17 {
                return None;
            }
            let id = parts[0].parse().ok()?;
            let mark = match parts[1] {
                "-" => None,
                m => Some(AnnotationId(m.parse().ok()?)),
            };
            let auto = parts[2] == "1";
            let x: Vec<f64> = parts[3..]
                .iter()
                .map(|p| u64::from_str_radix(p, 16).ok().map(f64::from_bits))
                .collect::<Option<_>>()?;
            Some(ProofView {
                id,
                frame: LinkFrame {
                    s_origin: DVec2::new(x[0], x[1]),
                    u: DVec2::new(x[2], x[3]),
                    t_origin: DVec2::new(x[4], x[5]),
                    v: DVec2::new(x[6], x[7]),
                    reach: [x[8], x[9]],
                },
                mark,
                range: ViewRange {
                    near: x[10],
                    depth: x[11],
                    crop: [x[12], x[13]],
                },
                auto,
            })
        })
        .collect()
}

/// A wall's face (or end, or seam) as the range sees it, in the view's terms.
enum Occluder {
    Segment {
        a: DVec2,
        b: DVec2,
    },
    /// Counter-clockwise from angle `from` to `to` round `c` (the view's terms keep turns:
    /// `u` and the look are a right-handed pair).
    Arc {
        c: DVec2,
        r: f64,
        from: f64,
        to: f64,
        ends: [DVec2; 2],
    },
}

impl Occluder {
    /// The `s` span it covers (an arc's whole circle: a cheap bound).
    fn span(&self) -> (f64, f64) {
        match self {
            Occluder::Segment { a, b } => (a.x.min(b.x), a.x.max(b.x)),
            Occluder::Arc { c, r, .. } => (c.x - r, c.x + r),
        }
    }

    /// Whether it hides the point at `(s, d)` from a looker on the near plane `near`: it
    /// crosses the line of sight at `s` strictly between the near plane and the point.
    /// Never at its own ends (where the next face carries on, or a corner the line of sight
    /// grazes), and never seen end on (it is a line along the look, no wider than a hair).
    fn hides(&self, at: DVec2, near: f64) -> bool {
        let between = |d: f64| d >= near - EPS && d < at.y - EPS;
        match self {
            Occluder::Segment { a, b } => {
                let (lo, hi) = (a.x.min(b.x), a.x.max(b.x));
                if hi - lo <= EPS || at.x <= lo + EPS || at.x >= hi - EPS {
                    return false;
                }
                let t = (at.x - a.x) / (b.x - a.x);
                between(a.y + t * (b.y - a.y))
            }
            Occluder::Arc {
                c,
                r,
                from,
                to,
                ends,
            } => {
                let dx = at.x - c.x;
                if dx.abs() >= r - EPS {
                    return false;
                }
                let h = (r * r - dx * dx).sqrt();
                [c.y - h, c.y + h].into_iter().any(|d| {
                    let hit = DVec2::new(at.x, d);
                    between(d)
                        && in_sweep((d - c.y).atan2(dx), *from, *to)
                        && ends.iter().all(|e| e.distance(hit) > EPS)
                })
            }
        }
    }
}

/// The wall faces in a view's range, bucketed along `s` so a line of sight looks at only the
/// few it may cross.
struct Occluders {
    all: Vec<Occluder>,
    lo: f64,
    width: f64,
    buckets: Vec<Vec<usize>>,
}

impl Occluders {
    fn new(all: Vec<Occluder>, lo: f64, hi: f64) -> Self {
        let n = (all.len() / 4).clamp(1, 512);
        let width = ((hi - lo) / n as f64).max(EPS);
        let mut buckets = vec![Vec::new(); n];
        for (k, o) in all.iter().enumerate() {
            let (a, b) = o.span();
            let from = (((a - lo) / width).floor().max(0.0) as usize).min(n - 1);
            let to = (((b - lo) / width).floor().max(0.0) as usize).min(n - 1);
            for bucket in &mut buckets[from..=to] {
                bucket.push(k);
            }
        }
        Self {
            all,
            lo,
            width,
            buckets,
        }
    }

    fn hides(&self, at: DVec2, near: f64) -> bool {
        let n = self.buckets.len();
        let k = (((at.x - self.lo) / self.width).floor().max(0.0) as usize).min(n - 1);
        self.buckets[k].iter().any(|i| self.all[*i].hides(at, near))
    }
}

/// How far a ray from `from` along unit `dir` (in a view's terms) goes before it meets one of
/// `all` (None: it meets none).
fn first_hit(all: &[Occluder], from: DVec2, dir: DVec2) -> Option<f64> {
    let mut best: Option<f64> = None;
    let mut meet = |t: f64| {
        if t > EPS && best.is_none_or(|b| t < b) {
            best = Some(t);
        }
    };
    for o in all {
        match o {
            Occluder::Segment { a, b } => {
                let e = *b - *a;
                let den = dir.perp_dot(e);
                if den.abs() < 1e-12 {
                    continue;
                }
                let w = *a - from;
                let along = w.perp_dot(dir) / den;
                if (-1e-9..=1.0 + 1e-9).contains(&along) {
                    meet(w.perp_dot(e) / den);
                }
            }
            Occluder::Arc {
                c, r, from: f, to, ..
            } => {
                let w = from - *c;
                let half = w.dot(dir);
                let disc = half * half - (w.length_squared() - r * r);
                if disc < 0.0 {
                    continue;
                }
                for t in [-half - disc.sqrt(), -half + disc.sqrt()] {
                    let p = from + dir * t - *c;
                    if in_sweep(p.y.atan2(p.x), *f, *to) {
                        meet(t);
                    }
                }
            }
        }
    }
    best
}

/// What an automatic update did, to tell once the commit's links have followed.
#[derive(Default)]
pub(crate) struct AutoTold {
    added: usize,
    removed: usize,
    /// Guides newly kept broken, by why.
    kept: Vec<(&'static str, usize)>,
    /// Views taken out with their marks.
    views_gone: usize,
}

impl AutoTold {
    fn kept(&mut self, why: &'static str) {
        match self.kept.iter_mut().find(|(w, _)| *w == why) {
            Some((_, k)) => *k += 1,
            None => self.kept.push((why, 1)),
        }
    }
}

/// Whether a source is a wall's corner or jamb (its unseen reason speaks of its face).
fn is_wall_source(s: LinkSource) -> bool {
    matches!(s, LinkSource::Corner(_) | LinkSource::Jamb { .. })
}

/// What a view sees in its range ([`Editor::view_sight`]).
pub struct Sight {
    /// One source per place along `u`, with where each is: what the view's automatic guides
    /// are made from.
    pub wanted: Vec<(LinkSource, DVec2)>,
    /// Every source the range looked at inside it, by place along `u` (sorted), and whether
    /// it is seen (None) or why not.
    looked: Vec<(f64, LinkSource, Option<Unseen>)>,
}

impl Sight {
    /// What the range found for `source` at `s` along `u`: `Some(None)` seen, `Some(why)`
    /// not; None if it wasn't looked at (outside the range, or never a candidate).
    fn status(&self, source: LinkSource, s: f64) -> Option<Option<Unseen>> {
        let from = self.looked.partition_point(|(x, ..)| *x < s - SAME_PLACE);
        self.looked[from..]
            .iter()
            .take_while(|(x, ..)| *x <= s + SAME_PLACE)
            .filter(|(_, src, _)| *src == source)
            .map(|(_, _, st)| *st)
            .min_by_key(|st| match st {
                None => 0,
                Some(Unseen::Hidden) => 1,
                Some(_) => 2,
            })
    }
}

impl Editor {
    /// The linked views the drawing holds (read from the guides layer, once per make-up).
    pub fn proof_views(&self) -> Rc<Vec<ProofView>> {
        let at = self.doc.make_up();
        if let Some((k, views)) = &*self.views_cache.borrow()
            && *k == at
        {
            return views.clone();
        }
        let views = Rc::new(
            self.guides_layer()
                .and_then(|id| self.doc.layer(id))
                .map(|l| decode(&l.name))
                .unwrap_or_default(),
        );
        *self.views_cache.borrow_mut() = Some((at, views.clone()));
        views
    }

    /// The view with id `id`.
    pub fn proof_view(&self, id: u32) -> Option<ProofView> {
        self.proof_views().iter().find(|v| v.id == id).copied()
    }

    /// The view a mark's Draw linked view recorded.
    pub fn view_of_mark(&self, mark: AnnotationId) -> Option<ProofView> {
        self.doc.annotation(mark)?;
        self.proof_views()
            .iter()
            .find(|v| v.mark == Some(mark))
            .copied()
    }

    /// The view link `i` belongs to: the one it was made in, else the one with its frame.
    pub fn view_of_link(&self, i: usize) -> Option<ProofView> {
        let l = self.links.get(i)?;
        let views = self.proof_views();
        l.view
            .and_then(|id| views.iter().find(|v| v.id == id))
            .or_else(|| views.iter().find(|v| v.frame.same(&l.frame())))
            .copied()
    }

    /// The view whose range shows with handles: the one whose mark is picked, else the one a
    /// picked guide belongs to.
    pub fn active_view(&self) -> Option<ProofView> {
        self.selected_annotation
            .and_then(|a| self.view_of_mark(a))
            .or_else(|| self.view_pick.and_then(|id| self.proof_view(id)))
    }

    /// Write `views` into the guides layer (made if there is none), inside the open
    /// transaction.
    fn write_views(&mut self, views: &[ProofView]) {
        let id = self.guides_layer_for_new();
        let Some(layer) = self.doc.layer(id).cloned() else {
            return;
        };
        self.last_view_id = views.iter().map(|v| v.id).fold(self.last_view_id, u32::max);
        self.doc.set_layer(
            id,
            Layer {
                name: encode(views),
                ..layer
            },
        );
    }

    /// The id of the view with frame `f`, recorded (inside the open transaction, its
    /// automatic guides off and its range the default) if there is none: what guides picked
    /// by hand in a frame belong to.
    pub(crate) fn view_for_frame(&mut self, f: &LinkFrame) -> u32 {
        if let Some(v) = self.proof_views().iter().find(|v| v.frame.same(f)) {
            return v.id;
        }
        let view = ProofView {
            id: self.next_view_id(),
            frame: *f,
            mark: None,
            range: self.default_range(f, None),
            auto: false,
        };
        let mut views = self.proof_views().to_vec();
        views.push(view);
        self.write_views(&views);
        view.id
    }

    fn next_view_id(&self) -> u32 {
        self.proof_views()
            .iter()
            .map(|v| v.id)
            .fold(self.last_view_id, u32::max)
            + 1
    }

    /// The range a view placed with frame `f` starts with, the near plane through `S` (the
    /// mark, the cut line, the first point aimed at). An elevation mark inside a room (walls
    /// on all four sides of it): the room's, as Revit crops an interior elevation (see
    /// [`Self::room_range`]). Otherwise the crop is the plan's span along `u` ahead of the near
    /// plane (a section's: its cut line), and the depth the plan's reach ahead, each a little
    /// more and rounded out to a round length (in display units, a hundredth of the plan's
    /// size). Guides are left out.
    pub fn default_range(&self, f: &LinkFrame, mark: Option<&Annotation>) -> ViewRange {
        let probe = ProofView {
            id: 0,
            frame: *f,
            mark: None,
            range: ViewRange {
                near: 0.0,
                depth: 1.0,
                crop: [0.0, 1.0],
            },
            auto: false,
        };
        if matches!(mark, Some(Annotation::Elevation { .. }))
            && let Some(r) = self.room_range(&probe)
        {
            return r;
        }
        let guides = self.guide_ids();
        let (u, look) = (f.u, f.look());
        let mut ahead: Option<(f64, f64, f64)> = None;
        for (id, e) in self.doc.iter() {
            if guides.contains(&id) {
                continue;
            }
            let at: Vec<DVec2> = match e.kind {
                EntityKind::Point(p) => vec![p],
                EntityKind::Circle { .. }
                | EntityKind::Arc { .. }
                | EntityKind::Ellipse { .. }
                | EntityKind::EllipseArc { .. } => [u, -u, look, -look]
                    .into_iter()
                    .filter_map(|t| curve_extreme(&self.doc, id, t))
                    .collect(),
                _ => Vec::new(),
            };
            for p in at {
                let q = probe.local(p);
                if q.y < -EPS {
                    continue;
                }
                ahead = Some(match ahead {
                    None => (q.x, q.x, q.y),
                    Some((lo, hi, far)) => (lo.min(q.x), hi.max(q.x), far.max(q.y)),
                });
            }
        }
        let (lo, hi, far) = ahead.unwrap_or((-1000.0, 1000.0, 1000.0));
        let pad = 0.02 * (hi - lo).max(far).max(ViewRange::MIN * 50.0);
        // (Round in display units, to a hundredth of the plan's size: 100 mm on a 12 m
        // plan, 1 in on a 40 ft one.)
        let unit = self.doc.units().length.mm_per_unit();
        let size = (hi - lo).max(far).max(ViewRange::MIN) / unit;
        let step = 10f64.powf(size.log10().floor() - 2.0) * unit;
        let down = |x: f64| (x / step).floor() * step;
        let up = |x: f64| (x / step).ceil() * step;
        let crop = match mark {
            Some(Annotation::Section { a, b, .. }) => {
                let (sa, sb) = (probe.local(*a).x, probe.local(*b).x);
                [sa.min(sb), sa.max(sb)]
            }
            _ => [down(lo - pad), up(hi + pad)],
        };
        let crop = if crop[1] - crop[0] < ViewRange::MIN {
            [crop[0], crop[0] + ViewRange::MIN]
        } else {
            crop
        };
        ViewRange {
            near: 0.0,
            depth: up(far + pad).max(ViewRange::MIN),
            crop,
        }
    }

    /// An interior elevation's range, if `probe`'s mark stands inside a room: walls (on shown
    /// layers) met straight ahead of it, behind it, and to either side. The crop runs between
    /// the faces met either side; the depth reaches the deepest face met straight ahead
    /// across that crop (and 1 mm on, behind that face). None outside, or with no walls.
    fn room_range(&self, probe: &ProofView) -> Option<ViewRange> {
        if !self.doc.has_walls() {
            return None;
        }
        let mut all = Vec::new();
        for (_, w) in self.doc.walls() {
            if self.doc.layer(w.layer).is_none_or(|l| l.visible) {
                all.extend(
                    w.made
                        .curves
                        .values()
                        .filter_map(|c| self.occluder(probe, *c)),
                );
            }
        }
        let o = DVec2::ZERO;
        let ahead = first_hit(&all, o, DVec2::Y)?;
        first_hit(&all, o, -DVec2::Y)?;
        let left = first_hit(&all, o, -DVec2::X)?;
        let right = first_hit(&all, o, DVec2::X)?;
        let n = 32;
        let depth = (1..n)
            .filter_map(|k| {
                let s = -left + (left + right) * f64::from(k) / f64::from(n);
                first_hit(&all, DVec2::new(s, 0.0), DVec2::Y)
            })
            .fold(ahead, f64::max);
        Some(ViewRange {
            near: 0.0,
            depth: (depth + 1.0).max(ViewRange::MIN),
            crop: [-left, right],
        })
    }

    /// Record a linked view with frame `f`, from mark `mark`, its range the default, its
    /// automatic guides `auto` (made now), as one undo step ("Draw linked view"). Returns its
    /// id.
    pub fn add_view(
        &mut self,
        f: LinkFrame,
        mark: Option<AnnotationId>,
        auto: bool,
    ) -> Result<u32, EditError> {
        if f.u.length() < 0.5 || f.v.length() < 0.5 {
            return Err(EditError::Invalid("A view needs two directions".into()));
        }
        if self.proof_views().iter().any(|v| v.frame.same(&f)) {
            return Err(EditError::Invalid("That view is there already".into()));
        }
        if let Some(m) = mark
            && self.view_of_mark(m).is_some()
        {
            return Err(EditError::Invalid(
                "this mark has a linked view already: pick the mark to change its range".into(),
            ));
        }
        let a = mark.and_then(|m| self.doc.annotation(m).cloned());
        let view = ProofView {
            id: self.next_view_id(),
            frame: f,
            mark,
            range: self.default_range(&f, a.as_ref()),
            auto,
        };
        self.doc.begin();
        let mut views = self.proof_views().to_vec();
        views.push(view);
        self.write_views(&views);
        if !self.commit("Draw linked view") {
            return Err(EditError::Conflict);
        }
        Ok(view.id)
    }

    /// Give view `id` range `range` as one undo step ("Change view range"); its automatic
    /// guides follow in the same step. False if nothing changed or it can't be.
    pub fn set_view_range(&mut self, id: u32, range: ViewRange) -> bool {
        if !range.is_valid() {
            return false;
        }
        let mut views = self.proof_views().to_vec();
        let Some(v) = views.iter_mut().find(|v| v.id == id) else {
            return false;
        };
        if v.range == range {
            return false;
        }
        v.range = range;
        self.doc.begin();
        self.write_views(&views);
        self.commit("Change view range")
    }

    /// Turn view `id`'s automatic guides on (made now) or off, as one undo step. Off, its
    /// automatic guides nothing is drawn on go; those relations hold geometry on stay, and
    /// follow their sources as hand-picked guides do. False if nothing changed.
    pub fn set_view_auto(&mut self, id: u32, on: bool) -> bool {
        let mut views = self.proof_views().to_vec();
        let Some(v) = views.iter_mut().find(|v| v.id == id) else {
            return false;
        };
        if v.auto == on {
            return false;
        }
        v.auto = on;
        let view = *v;
        self.doc.begin();
        self.write_views(&views);
        if !on {
            let tied = self.tied_entities();
            let mut gone = Vec::new();
            for i in self.view_members(&view) {
                if !self.links[i].auto {
                    continue;
                }
                self.links[i].unseen = None;
                if !self.links[i].guide.ids().iter().any(|e| tied.contains(e)) {
                    gone.extend(self.links[i].guide.ids());
                }
            }
            self.doc.delete(gone);
        }
        self.commit(if on {
            "Automatic guides on"
        } else {
            "Automatic guides off"
        })
    }

    /// The live links of view `v` (made in it, or with its frame).
    pub fn view_members(&self, v: &ProofView) -> Vec<usize> {
        self.live_links()
            .filter(|(_, l)| l.view == Some(v.id) || l.frame().same(&v.frame))
            .map(|(i, _)| i)
            .collect()
    }

    /// How many automatic and hand-picked guides view `v` has.
    pub fn view_guide_counts(&self, v: &ProofView) -> (usize, usize) {
        let members = self.view_members(v);
        let auto = members.iter().filter(|i| self.links[**i].auto).count();
        (auto, members.len() - auto)
    }

    /// Whether link `i` is an automatic guide its view still makes (its view's automatic
    /// guides on, and it sees the source): removing it by hand would be undone by the next
    /// edit.
    pub fn auto_guide_wanted(&self, i: usize) -> bool {
        let Some(l) = self.links.get(i) else {
            return false;
        };
        l.auto && l.unseen.is_none() && !l.broken && self.view_of_link(i).is_some_and(|v| v.auto)
    }

    /// Every entity something holds: named by a relation or dimension, or a defining point of
    /// a curve. A guide among them is tied: work hangs on it.
    fn tied_entities(&self) -> HashSet<EntityId> {
        let mut out: HashSet<EntityId> = self
            .doc
            .constraints()
            .flat_map(|(_, c)| c.entities().collect::<Vec<_>>())
            .collect();
        let guides = self.guide_ids();
        for (id, e) in self.doc.iter() {
            if !e.kind.is_point() && !guides.contains(&id) {
                out.extend(e.kind.points());
            }
        }
        out
    }

    /// The sources view `v` sees first in its range, one per place along `u`, with where
    /// each is: what its automatic guides are made from (see [`Self::view_sight`]).
    pub fn view_wanted(&self, v: &ProofView) -> Vec<(LinkSource, DVec2)> {
        self.view_sight(v).wanted
    }

    /// What view `v` sees in its range: the sources its automatic guides are made from, and
    /// for every source it looked at, whether it is seen or why not.
    ///
    /// Only walls on shown layers hide (their made curves: faces, ends and seams). A source
    /// is seen when no wall curve crosses its line of sight between the near plane and it; a
    /// wall's own corner is never hidden by the faces that meet there, and a face seen end on
    /// hides nothing. Where what is seen passes from one face to another, the nearer face's
    /// corner is seen, so its guide marks the change. Sources within [`SAME_PLACE`] along `u`
    /// give one guide: a wall corner or jamb first, then a point, then a silhouette edge; the
    /// nearer of two alike. Not counted: anything on a hidden layer (walls too), construction
    /// geometry, and anything drawn on the view's own guides.
    pub fn view_sight(&self, v: &ProofView) -> Sight {
        let r = v.range;
        let mut cands: Vec<(LinkSource, DVec2, u8)> = Vec::new();
        let mut looked: Vec<(f64, LinkSource, Option<Unseen>)> = Vec::new();
        let generated = self.doc.generated_entities();
        let offset_made: HashSet<EntityId> = self
            .doc
            .offsets()
            .flat_map(|(_, o)| o.made.entities())
            .collect();
        // Wall corners and jambs.
        let mut occluders = Vec::new();
        for (_, w) in self.doc.walls() {
            let shown = self.doc.layer(w.layer).is_none_or(|l| l.visible);
            for (k, id) in &w.made.points {
                let Ok(at) = self.doc.point(*id) else {
                    continue;
                };
                let q = v.local(at);
                if !in_range(&r, q) {
                    continue;
                }
                let jamb = match k {
                    CornerKey::Centre(..) => continue,
                    CornerKey::Own(e, ccw) => match e.at {
                        Station::Jamb(opening, n) => Some(LinkSource::Jamb {
                            opening,
                            n,
                            face: if (n == 0) == *ccw {
                                WallFace::Right
                            } else {
                                WallFace::Left
                            },
                        }),
                        _ => None,
                    },
                    _ => None,
                };
                let source = jamb
                    .filter(|s| self.source_pos(*s).is_some_and(|p| p.distance(at) <= EPS))
                    .or_else(|| self.wall_corner_source(*id));
                match source {
                    Some(s) if shown => cands.push((s, at, 0)),
                    Some(s) => looked.push((q.x, s, Some(Unseen::LayerHidden))),
                    None => {}
                }
            }
            if shown {
                for c in w.made.curves.values() {
                    if let Some(o) = self.occluder(v, *c) {
                        occluders.push(o);
                    }
                }
            }
        }
        // The user's own drawing: line and pen-curve ends, circles' and arcs' edges, offset
        // corners, lone points. Never wall centrelines or guides; on a hidden layer or
        // construction, looked at but not counted.
        let guides = self.guide_ids();
        let mut centre: HashSet<EntityId> = HashSet::new();
        for (_, w) in self.doc.walls() {
            if let Some(path) = self.doc.path(w.centre) {
                centre.extend(path.curves.iter().copied());
                centre.extend(self.doc.defining_points(path.curves.iter().copied()));
            }
        }
        let name = |id: EntityId| -> Option<LinkSource> {
            if !generated.contains(&id) {
                Some(LinkSource::Point(id))
            } else if offset_made.contains(&id) {
                offset_vertex_name(&self.doc, id)
            } else {
                None
            }
        };
        let mut on_curve: HashSet<EntityId> = HashSet::new();
        let mut drawn: Vec<(LinkSource, DVec2, u8, Option<Unseen>)> = Vec::new();
        for (id, e) in self.doc.iter() {
            if e.kind.is_point() {
                continue;
            }
            on_curve.extend(e.kind.points());
            if guides.contains(&id)
                || centre.contains(&id)
                || (generated.contains(&id) && !offset_made.contains(&id))
            {
                continue;
            }
            let why = if !self.doc.layer_of(id).visible {
                Some(Unseen::LayerHidden)
            } else if e.style == LineKind::Construction {
                Some(Unseen::Construction)
            } else {
                None
            };
            match e.kind {
                EntityKind::Line { a, b } | EntityKind::Bezier { a, b, .. } => {
                    for p in [a, b] {
                        if let (Some(s), Ok(at)) = (name(p), self.doc.point(p)) {
                            drawn.push((s, at, 1, why));
                        }
                    }
                }
                EntityKind::Circle { .. } | EntityKind::Ellipse { .. } => {
                    for toward in [-v.frame.u, v.frame.u] {
                        let s = LinkSource::Edge { curve: id, toward };
                        if let Some(at) = self.source_pos(s) {
                            drawn.push((s, at, 2, why));
                        }
                    }
                }
                EntityKind::Arc { .. } | EntityKind::EllipseArc { .. } => {
                    for (s, at) in self.curve_sources(id, &v.frame) {
                        let rank = if matches!(s, LinkSource::Edge { .. }) {
                            2
                        } else {
                            1
                        };
                        drawn.push((s, at, rank, why));
                    }
                }
                EntityKind::Point(_) => {}
            }
        }
        for (id, e) in self.doc.iter() {
            if let EntityKind::Point(at) = e.kind
                && !on_curve.contains(&id)
                && !generated.contains(&id)
                && !guides.contains(&id)
                && !centre.contains(&id)
            {
                let why = (!self.doc.layer_of(id).visible).then_some(Unseen::LayerHidden);
                drawn.push((LinkSource::Point(id), at, 1, why));
            }
        }
        // (What is drawn on the view's own guides would feed them: decision 11. Found once
        // for the view, not per source.)
        let fed = self.view_fed(&v.frame);
        for (s, at, rank, why) in drawn {
            let q = v.local(at);
            if !in_range(&r, q) {
                continue;
            }
            let why = why.or_else(|| {
                (!fed.is_empty() && self.source_roots(s).iter().any(|e| fed.contains(e)))
                    .then_some(Unseen::OnViewGuides)
            });
            match why {
                None => cands.push((s, at, rank)),
                Some(w) => looked.push((q.x, s, Some(w))),
            }
        }
        // Seen: no wall curve between the near plane and it.
        let occluders = Occluders::new(occluders, r.crop[0], r.crop[1]);
        let mut seen: Vec<(LinkSource, DVec2, u8, DVec2)> = Vec::new();
        for (s, at, rank) in cands {
            let q = v.local(at);
            if occluders.hides(q, r.near) {
                looked.push((q.x, s, Some(Unseen::Hidden)));
            } else {
                looked.push((q.x, s, None));
                seen.push((s, at, rank, q));
            }
        }
        // One per place along u: by rank, then nearest.
        seen.sort_by(|a, b| a.3.x.total_cmp(&b.3.x));
        let mut wanted: Vec<(LinkSource, DVec2)> = Vec::new();
        let mut k = 0;
        while k < seen.len() {
            let mut best = k;
            let mut j = k + 1;
            while j < seen.len() && seen[j].3.x - seen[k].3.x <= SAME_PLACE {
                let (b, c) = (&seen[best], &seen[j]);
                if (c.2, c.3.y) < (b.2, b.3.y) {
                    best = j;
                }
                j += 1;
            }
            wanted.push((seen[best].0, seen[best].1));
            k = j;
        }
        looked.sort_by(|a, b| a.0.total_cmp(&b.0));
        Sight { wanted, looked }
    }

    /// A wall curve as the range of `v` sees it (None for anything else).
    fn occluder(&self, v: &ProofView, curve: EntityId) -> Option<Occluder> {
        let pt = |id: EntityId| self.doc.point(id).ok().map(|p| v.local(p));
        match self.doc.get(curve)?.kind {
            EntityKind::Line { a, b } => Some(Occluder::Segment {
                a: pt(a)?,
                b: pt(b)?,
            }),
            EntityKind::Arc { center, start, end } => {
                let (c, s, e) = (pt(center)?, pt(start)?, pt(end)?);
                let r = s.distance(c);
                let ang = |p: DVec2| (p - c).y.atan2((p - c).x);
                (r > EPS).then(|| Occluder::Arc {
                    c,
                    r,
                    from: ang(s),
                    to: ang(e),
                    ends: [s, e],
                })
            }
            _ => None,
        }
    }

    /// Whether a live automatic guide of frame `f` that still follows its source stands at
    /// `p`'s place along `u`: a guide picked by hand there would sit on it.
    pub(crate) fn auto_guide_at(&self, f: &LinkFrame, p: DVec2) -> bool {
        let s = (p - f.s_origin).dot(f.u);
        self.live_links().any(|(i, l)| {
            l.auto
                && l.unseen.is_none()
                && !l.broken
                && l.frame().same(f)
                && self
                    .link_source_pos(i)
                    .is_some_and(|q| ((q - f.s_origin).dot(f.u) - s).abs() <= SAME_PLACE)
        })
    }

    /// Inside a commit's open transaction, after walls and offsets have followed: a view
    /// whose mark is gone goes with it (its automatic guides nothing is drawn on with it);
    /// each view with automatic guides on makes guides for the sources it now sees and has
    /// none for, and lets go of the automatic guides it no longer sees (a guide nothing is
    /// drawn on goes; one relations hold geometry on stays, broken where it was, with why).
    /// Nothing runs for a drawing with no views.
    pub(crate) fn update_auto_views(&mut self) -> AutoTold {
        let mut told = AutoTold::default();
        let views = self.proof_views();
        if views.is_empty() {
            return told;
        }
        let views = self.drop_orphan_views(&views, &mut told);
        for v in &views {
            if v.auto {
                let sight = self.view_sight(v);
                self.apply_wanted(v, &sight, false, &mut told);
            } else {
                for i in self.view_members(v) {
                    self.links[i].unseen = None;
                }
            }
        }
        told
    }

    /// The views whose mark is still there; the others are taken out, inside the open
    /// transaction, with their automatic guides nothing is drawn on (tied ones stay, and
    /// follow their sources as guides picked by hand do).
    fn drop_orphan_views(&mut self, views: &[ProofView], told: &mut AutoTold) -> Vec<ProofView> {
        let (orphans, keep): (Vec<ProofView>, Vec<ProofView>) = views
            .iter()
            .partition(|v| v.mark.is_some_and(|m| self.doc.annotation(m).is_none()));
        if orphans.is_empty() {
            return keep;
        }
        let tied = self.tied_entities();
        let mut gone = Vec::new();
        for v in &orphans {
            for i in self.view_members(v) {
                if !self.links[i].auto {
                    continue;
                }
                self.links[i].unseen = None;
                if !self.links[i].guide.ids().iter().any(|e| tied.contains(e)) {
                    gone.extend(self.links[i].guide.ids());
                }
            }
        }
        if !gone.is_empty() {
            self.doc.delete(gone);
        }
        self.write_views(&keep);
        told.views_gone += orphans.len();
        keep
    }

    /// After undo and redo: which automatic guides their views no longer see, found again
    /// from the drawing (nothing is made or removed).
    pub(super) fn refresh_unseen(&mut self) {
        let views = self.proof_views();
        let mut told = AutoTold::default();
        for l in &mut self.links {
            l.unseen = None;
        }
        for v in views.iter().filter(|v| v.auto) {
            let sight = self.view_sight(v);
            self.apply_wanted(v, &sight, true, &mut told);
        }
    }

    /// Bring view `v`'s automatic guides to what it sees (`dry`: only mark which aren't
    /// seen). Each wanted source keeps its own guide; one without makes a guide unless a
    /// guide that follows is at its place already (picked by hand, or an automatic guide of
    /// another source seen there). An automatic guide whose source isn't wanted: still seen
    /// (another source stands for its place), it follows on if drawn on or alone at its
    /// place, else goes; not seen, it goes, or, drawn on, stays broken saying why.
    fn apply_wanted(&mut self, v: &ProofView, sight: &Sight, dry: bool, told: &mut AutoTold) {
        let members = self.view_members(v);
        let s_of = |ed: &Editor, i: usize| ed.link_source_pos(i).map(|p| v.local(p).x);
        // Places a guide that follows stands at (sorted once they are all in).
        let mut taken: Vec<f64> = members
            .iter()
            .filter(|i| !self.links[**i].auto)
            .filter_map(|i| s_of(self, *i))
            .collect();
        let auto: Vec<(usize, Option<f64>)> = members
            .iter()
            .filter(|i| self.links[**i].auto)
            .map(|i| (*i, s_of(self, *i)))
            .collect();
        let mut by_s: Vec<(f64, usize)> = auto
            .iter()
            .filter_map(|(i, s)| s.map(|s| (s, *i)))
            .collect();
        by_s.sort_by(|a, b| a.0.total_cmp(&b.0));
        // Each wanted source's own guide (its source is where it is, so at the same place).
        let mut matched: HashSet<usize> = HashSet::new();
        let mut unhad: Vec<(LinkSource, DVec2, f64)> = Vec::new();
        for (source, at) in &sight.wanted {
            let s = v.local(*at).x;
            let from = by_s.partition_point(|(x, _)| *x < s - SAME_PLACE);
            let own = by_s[from..]
                .iter()
                .take_while(|(x, _)| *x <= s + SAME_PLACE)
                .find(|(_, i)| !matched.contains(i) && self.links[*i].source == *source)
                .map(|(_, i)| *i);
            match own {
                Some(i) => {
                    matched.insert(i);
                    self.links[i].unseen = None;
                    taken.push(s);
                }
                None => unhad.push((*source, *at, s)),
            }
        }
        let rest: Vec<(usize, Option<f64>)> = auto
            .iter()
            .filter(|(i, _)| !matched.contains(i))
            .copied()
            .collect();
        let tied = if rest.is_empty() {
            HashSet::new()
        } else {
            self.tied_entities()
        };
        let mut gone: Vec<EntityId> = Vec::new();
        let mut spare: Vec<(usize, f64)> = Vec::new();
        for (i, s) in rest {
            let source = self.links[i].source;
            let status = s.and_then(|s| sight.status(source, s));
            let is_tied = self.links[i].guide.ids().iter().any(|e| tied.contains(e));
            if let (Some(None), Some(s)) = (status, s) {
                // Seen, with another source standing for its place.
                if is_tied || dry {
                    self.links[i].unseen = None;
                    taken.push(s);
                } else {
                    spare.push((i, s));
                }
                continue;
            }
            let why = match (status, s) {
                (_, None) => None,
                (Some(Some(u)), _) => Some(u),
                _ => Some(if self.link_source_pos(i).is_some_and(|p| v.in_range(p)) {
                    Unseen::NotCounted
                } else {
                    Unseen::OutOfRange
                }),
            };
            if dry || is_tied {
                if let Some(u) = why
                    && !dry
                    && self.links[i].unseen != why
                {
                    told.kept(u.why(is_wall_source(source)));
                }
                self.links[i].unseen = why;
            } else {
                gone.extend(self.links[i].guide.ids());
                told.removed += 1;
            }
        }
        taken.sort_by(f64::total_cmp);
        let at_place = |taken: &[f64], s: f64| {
            let k = taken.partition_point(|x| *x < s - SAME_PLACE);
            taken.get(k).is_some_and(|x| *x <= s + SAME_PLACE)
        };
        let put = |taken: &mut Vec<f64>, s: f64| {
            let k = taken.partition_point(|x| *x < s);
            taken.insert(k, s);
        };
        // A spare guide (seen, untied, not wanted) stands for its place unless another does.
        for (i, s) in spare {
            if at_place(&taken, s) {
                gone.extend(self.links[i].guide.ids());
                told.removed += 1;
            } else {
                self.links[i].unseen = None;
                put(&mut taken, s);
            }
        }
        if dry {
            return;
        }
        if !gone.is_empty() {
            self.doc.delete(gone);
        }
        for (source, at, s) in unhad {
            if at_place(&taken, s) {
                continue;
            }
            let ends = v.frame.guide_ends(at);
            if ends.0.is_finite()
                && ends.1.is_finite()
                && ends.0 != ends.1
                && self
                    .push_guide(source, &v.frame, ends, None, true, Some(v.id))
                    .is_ok()
            {
                told.added += 1;
                put(&mut taken, s);
            }
        }
    }

    /// Tell what the automatic updates kept broken, and views gone with their marks (made
    /// and removed guides are seen).
    pub(super) fn tell_auto_views(&mut self, t: AutoTold) {
        let mut told = Vec::new();
        for (why, k) in &t.kept {
            told.push(if *k == 1 {
                format!("1 automatic guide with geometry drawn on it was kept, broken: {why}")
            } else {
                format!("{k} automatic guides with geometry drawn on them were kept, broken: {why}")
            });
        }
        if !told.is_empty() {
            let text = told.join(". ");
            self.out.notice = Some(match self.out.notice.take() {
                Some(was) => format!("{was}. {text}"),
                None => text,
            });
        }
        if t.views_gone > 0 {
            self.out.inform(if t.views_gone == 1 {
                "The linked view went with its mark".to_owned()
            } else {
                format!("{} linked views went with their marks", t.views_gone)
            });
        }
        let _ = (t.added, t.removed);
    }

    /// The range of view `id` as lines to draw (`range`: as it would be mid-drag): the near
    /// plane, the far plane and the crop's two edges.
    pub fn view_range_lines(&self, v: &ProofView, range: &ViewRange) -> [(DVec2, DVec2); 4] {
        let c = outline(v, range);
        [(c[0], c[1]), (c[3], c[2]), (c[0], c[3]), (c[1], c[2])]
    }
}
