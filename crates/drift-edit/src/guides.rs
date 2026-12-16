//! Smart guides: what they start from, and which one wins.
//!
//! They start from the points the pointer rested on or clicked, marked with
//! a + on the canvas (docs/smart-guides-design.md, §3.1). Each remembers the entity it came
//! from, so it goes where the geometry goes, and goes away with it.

use drift_core::{DVec2, EntityId, Shape};
use drift_geom::{SNAP_HOLD, Snap, SnapKind, SnapOptions};

use crate::editor::{Editor, Guide, GuideKind, Pointer};
use crate::tools::Tool;

/// How long the pointer rests on a point to make it a source, in seconds: passing over it on
/// the way elsewhere is quicker.
pub const REST: f64 = 0.25;

/// How many sources there are at most: the one unused longest goes first.
pub const MOST: usize = 5;

/// How long it rests on a line to make that one: longer, as the pointer is on lines more often
/// than on points.
pub const REST_LINE: f64 = 0.4;

/// How many lines are sources at most.
pub const MOST_LINES: usize = 3;

/// A line guides extend past its ends, and go parallel to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LineSource {
    pub a: DVec2,
    pub b: DVec2,
    /// The line, unless it is a block copy's or an underlay's.
    pub entity: Option<EntityId>,
}

impl LineSource {
    /// The line extended through `at`: how far off it is, the place on it, and the end it
    /// comes from. None beside the line itself.
    fn extended(&self, at: DVec2) -> Option<(f64, DVec2, DVec2)> {
        let d = self.b - self.a;
        let u = d.try_normalize()?;
        let t = (at - self.a).dot(u);
        let end = if t < 0.0 {
            self.a
        } else if t > d.length() {
            self.b
        } else {
            return None;
        };
        let on = self.a + u * t;
        Some((on.distance(at), on, end))
    }
}

/// How far the pointer may drift and still be at rest, as a share of the capture radius.
const STILL: f64 = 0.4;

/// Whether guides start from snaps of this kind: fixed places, not ones that depend on where
/// the pointer or the line being drawn comes from.
fn is_source(kind: SnapKind) -> bool {
    match kind {
        SnapKind::Endpoint
        | SnapKind::Point
        | SnapKind::Center
        | SnapKind::Midpoint
        | SnapKind::Quadrant
        | SnapKind::Intersection
        | SnapKind::Origin => true,
        SnapKind::OnCurve | SnapKind::Grid | SnapKind::Perpendicular | SnapKind::Tangent => false,
    }
}

/// The place a pointer is on that could be a source (one an axis lock took the click off
/// counts too).
pub fn source_under(p: &Pointer) -> Option<Snap> {
    p.snap.or(p.overridden).filter(|s| is_source(s.kind))
}

/// The line a pointer is on that could be extended.
fn line_under(p: &Pointer, ed: &Editor) -> Option<LineSource> {
    let on = p.snap.or(p.overridden)?;
    if on.kind != SnapKind::OnCurve {
        return None;
    }
    match ed.curve_snapped(on)? {
        Shape::Line { a, b } if a != b => Some(LineSource {
            a,
            b,
            entity: on.entity,
        }),
        _ => None,
    }
}

/// What the pointer rests on.
#[derive(Clone, Copy, Debug, PartialEq)]
enum On {
    Point(Snap),
    Line(LineSource),
}

impl On {
    fn same(&self, other: &On) -> bool {
        match (self, other) {
            (On::Point(a), On::Point(b)) => a.at == b.at,
            (On::Line(a), On::Line(b)) => a == b,
            _ => false,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Resting {
    on: On,
    raw: DVec2,
    since: f64,
    /// It has been added or dropped: nothing more happens until the pointer leaves.
    done: bool,
}

/// The points smart guides start from, the one used last at the end.
#[derive(Debug, Default)]
pub struct GuideSources {
    list: Vec<Snap>,
    lines: Vec<LineSource>,
    /// Resting again on a line that is a source keeps it, as the latest.
    keep_lines: bool,
    resting: Option<Resting>,
    /// The drawing's lineage and revision the sources were last looked up in.
    seen: Option<(u64, u64)>,
    /// Whether the tool was in the middle of something last frame.
    busy: bool,
}

impl GuideSources {
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &Snap> {
        self.list.iter()
    }

    /// The lines guides extend.
    pub fn lines(&self) -> impl Iterator<Item = &LineSource> {
        self.lines.iter()
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty() && self.lines.is_empty()
    }

    pub fn clear(&mut self) {
        self.list.clear();
        self.lines.clear();
        self.resting = None;
    }

    /// Make `snap` a source (the latest, if it is one already).
    pub fn add(&mut self, snap: Snap) {
        if !is_source(snap.kind) {
            return;
        }
        self.list.retain(|s| s.at != snap.at);
        if self.list.len() >= MOST {
            self.list.remove(0);
        }
        self.list.push(snap);
        // Added by a click: resting there any longer doesn't drop it again.
        if let Some(r) = self
            .resting
            .as_mut()
            .filter(|r| r.on.same(&On::Point(snap)))
        {
            r.done = true;
        }
    }

    /// The line whose middle the point marked last is becomes a source too: someone after a
    /// line's direction aims at its middle as often as anywhere.
    pub fn add_line_of_middle(&mut self, ed: &Editor) {
        let Some(s) = self.list.last().filter(|s| s.kind == SnapKind::Midpoint) else {
            return;
        };
        let on = Snap {
            kind: SnapKind::OnCurve,
            ..*s
        };
        if let Some(Shape::Line { a, b }) = ed.curve_snapped(on)
            && a != b
        {
            let entity = s.entity;
            self.add_line(LineSource { a, b, entity });
        }
    }

    /// Whether resting again on a line that is a source keeps it, rather than drops it: while
    /// something moves, which is often along that very line.
    pub fn keep_lines(&mut self, keep: bool) {
        self.keep_lines = keep;
    }

    /// Make `line` a source, the latest.
    fn add_line(&mut self, line: LineSource) {
        self.lines.retain(|l| *l != line);
        if self.lines.len() >= MOST_LINES {
            self.lines.remove(0);
        }
        self.lines.push(line);
    }

    /// The sources at `from` are in use: they are the last to go.
    pub fn used(&mut self, from: [Option<DVec2>; 2]) {
        for at in from.into_iter().flatten() {
            if let Some(i) = self.list.iter().position(|s| s.at == at) {
                let s = self.list.remove(i);
                self.list.push(s);
            }
        }
    }

    /// What the tool was doing is finished or cancelled: its sources go.
    pub fn tool_busy(&mut self, busy: bool) {
        if self.busy && !busy {
            self.clear();
        }
        self.busy = busy;
    }

    /// The pointer is at `p` at time `now` (seconds): having rested on a point long enough,
    /// that becomes a source, or stops being one. Gives how long it still has to rest.
    pub fn rest(&mut self, p: Option<&Pointer>, ed: &Editor, now: f64) -> Option<f64> {
        let on = |p: &Pointer| {
            let point = source_under(p).map(On::Point);
            point.or_else(|| line_under(p, ed).map(On::Line))
        };
        let Some((p, on)) = p.and_then(|p| Some((p, on(p)?))) else {
            self.resting = None;
            return None;
        };
        let fresh = Resting {
            on,
            raw: p.raw,
            since: now,
            done: false,
        };
        let r = match &mut self.resting {
            Some(r) if r.on.same(&on) => r,
            other => other.insert(fresh),
        };
        if r.done {
            return None;
        }
        if r.raw.distance(p.raw) > STILL * p.tolerance {
            *r = fresh;
        }
        let wait = match on {
            On::Point(_) => REST,
            On::Line(_) => REST_LINE,
        };
        let left = r.since + wait - now;
        if left > 0.0 {
            return Some(left);
        }
        r.done = true;
        match on {
            On::Point(on) => match self.list.iter().position(|s| s.at == on.at) {
                Some(i) => {
                    self.list.remove(i);
                }
                None => self.add(on),
            },
            On::Line(line) => match self.lines.iter().position(|l| *l == line) {
                Some(i) if !self.keep_lines => {
                    self.lines.remove(i);
                }
                _ => self.add_line(line),
            },
        }
        None
    }

    /// After edits, undo included: each source goes where its geometry is now, and those whose
    /// geometry is gone or hidden go too.
    pub fn follow(&mut self, ed: &Editor) {
        let now = (ed.doc.lineage(), ed.doc.revision());
        if self.seen == Some(now) {
            return;
        }
        self.seen = Some(now);
        let drawing = ed.doc.in_transaction();
        self.lines.retain_mut(|l| match l.entity {
            Some(id) => match ed.index.shape(id) {
                Some(Shape::Line { a, b }) if a != b => {
                    (l.a, l.b) = (*a, *b);
                    true
                }
                _ => false,
            },
            // A block copy's or an underlay's: while it is still there.
            None => {
                drawing
                    || ed.curve_snapped(Snap {
                        at: (l.a + l.b) * 0.5,
                        kind: SnapKind::OnCurve,
                        entity: None,
                    }) == Some(Shape::Line { a: l.a, b: l.b })
            }
        });
        self.list.retain_mut(|s| {
            if let Some(at) = s.entity.and_then(|id| same_place(ed, id, s)) {
                s.at = at;
                return true;
            }
            // No entity (a block copy's or an underlay's point, the origin), or it is gone,
            // perhaps joined to another point there. (Looked for again once an edit under way
            // is done.)
            if s.entity.is_none() && drawing {
                return true;
            }
            let near = 1e3 * drift_core::tolerance::same(s.at.abs().max_element());
            let options = SnapOptions {
                tolerance: near,
                grid: None,
                from: None,
            };
            match ed.snap_excluding(s.at, options, |_| false, |_| false) {
                Some(found) if is_source(found.kind) => {
                    *s = found;
                    true
                }
                _ => false,
            }
        });
    }
}

/// Where the place `s` on the entity `id` is now: `None` if it is gone or hidden.
fn same_place(ed: &Editor, id: EntityId, s: &Snap) -> Option<DVec2> {
    let shape = ed.index.shape(id)?;
    if let Shape::Point(at) = *shape {
        return Some(at);
    }
    // A middle is one place; of a circle's quadrants, it is the one it was.
    let mut best: Option<DVec2> = None;
    drift_geom::fixed_snaps(shape, &mut |at, kind| {
        if kind == s.kind
            && best.is_none_or(|b| at.distance_squared(s.at) < b.distance_squared(s.at))
        {
            best = Some(at);
        }
    });
    best
}

/// How much lighter a guide alone is than a point: the share of the capture radius within
/// which it takes the pointer.
pub(crate) const ALONE: f64 = 5.0 / 8.0;

/// How far from the pointer, in capture radii, a guide and a curve both within its reach may
/// cross and still be where it goes.
const CROSSING: f64 = 2.0;

/// Where the pointer goes: the one place this is decided, for every tool and for moves (the
/// design note's §3.2). `p` has its snap, its sources and the last frame's guide. In order:
///
/// 1. a locked direction, which everything below only says how far to go along;
/// 2. points (and perpendicular and tangent feet): an exact snap other than along a curve;
/// 3. where a guide crosses a curve, another guide or an angle step;
/// 4. a guide alone, the grid (spacing `grid`) setting how far along it;
/// 5. along a curve;
/// 6. the grid.
pub fn decide(p: &mut Pointer, tool: &dyn Tool, ed: &Editor, grid: Option<f64>) {
    if let Some(at) = tool.own_centre()
        && !p.alt
        && ed.prefs.snap_kinds.has(SnapKind::Center)
        && at.distance(p.raw) <= p.tolerance
        && p.exact_snap().is_none_or(|s| {
            s.kind.priority() > SnapKind::Center.priority()
                || at.distance(p.raw) < s.at.distance(p.raw)
        })
    {
        p.snap = Some(Snap {
            at,
            kind: SnapKind::Center,
            entity: None,
        });
        p.guide = None;
        return;
    }
    place(p, tool, ed, grid);
    name_meeting(p, tool, ed);
}

/// Where guides meet, or one meets a curve, on a point the drawing has there (an end, a
/// middle), the pointer is on that point: one place has one name, however it is come to.
fn name_meeting(p: &mut Pointer, tool: &dyn Tool, ed: &Editor) {
    if p.on_crossing() || !p.at_intersection() {
        return;
    }
    let at = p.pos();
    let options = SnapOptions {
        tolerance: drift_core::tolerance::same(at.abs().max_element()),
        grid: None,
        from: None,
    };
    let Some(there) = ed
        .snap_excluding(
            at,
            options,
            |id| tool.snap_excludes(ed, id),
            |copy| tool.snap_excludes_copy(copy),
        )
        .filter(|s| !matches!(s.kind, SnapKind::OnCurve | SnapKind::Grid))
    else {
        return;
    };
    p.snap = Some(there);
    p.crosses_curve = false;
    p.objects = [None; 2];
    if tool.axis_lock().is_some() {
        // (The lock's own guide says which relation it gets.)
        if let Some(g) = &mut p.guide {
            g.at = there.at;
        }
    } else {
        p.guide = None;
        tool.refine_pointer(p);
    }
}

/// [`decide`], but for what a place where things meet is called.
fn place(p: &mut Pointer, tool: &dyn Tool, ed: &Editor, grid: Option<f64>) {
    if let Some(q) = held_meeting(p, tool, ed, grid) {
        *p = q;
        return;
    }
    if let Some(on) = p.snap.filter(|s| s.kind == SnapKind::OnCurve)
        && let Some(curve) = ed.curve_snapped(on)
        && let Some(q) = guided_over(p, on, &curve, tool, ed, grid)
    {
        *p = q;
        return;
    }
    if p.exact_snap().is_none() {
        // On the grid a move puts its base point where the pointer is.
        let at = if p.snap.is_some() {
            p.raw
        } else {
            tool.guided_point(p.raw)
        };
        p.guide = align(p, at, ALONE);
        line_up(p, tool, ed, at);
    }
    tool.refine_pointer(p);
    // (A guide the tool has no use for says nothing.)
    if p.guide.is_none() {
        p.objects = [None; 2];
    }
}

/// Put the pointer on the direction of one of `lines` (each its other end, and where the end
/// being dragged was), with that end at `at`: the nearest within a guide's reach. It stops
/// where that comes in line with a source or an object, or meets a line extended.
pub(crate) fn keep_direction(p: &mut Pointer, at: DVec2, lines: &[[DVec2; 2]]) {
    let mut best: Option<(f64, [DVec2; 2], DVec2)> = None;
    for &[from, was] in lines {
        let Some(u) = (was - from).try_normalize() else {
            continue;
        };
        let held = p
            .held
            .is_some_and(|h| h.kind == GuideKind::Direction && h.from[0] == Some(from));
        let off = u.perp_dot(at - from).abs() / if held { SNAP_HOLD } else { 1.0 };
        // (Past the other end the line would turn right round.)
        if (at - from).dot(u) > p.tolerance
            && off <= ALONE * p.tolerance
            && best.is_none_or(|(b, ..)| off < b)
        {
            best = Some((off, [from, was], u));
        }
    }
    let Some((_, [from, was], u)) = best else {
        return;
    };
    let near = (at - from).dot(u);
    let source = along_to_source(p, from, u, near);
    // An object it would line up with, where this direction comes in line with that.
    let mut object: Option<(f64, usize, DVec2, crate::objects::Alignment)> = None;
    for slot in [0, 1] {
        let with = p.objects[slot].take();
        if source.is_none()
            && let Some(mut with) = with
            && u[slot].abs() > 1e-6
        {
            let t = (with.at - from[slot]) / u[slot];
            let off = (t - near).abs();
            if t > p.tolerance
                && off <= p.tolerance
                && object.as_ref().is_none_or(|(b, ..)| off < *b)
            {
                let mut end = from + u * t;
                end[slot] = with.at;
                let side = 1 - slot;
                let [a, b] = with.line.map(|q| q[side]);
                with.line[0][side] = a.min(b).min(end[side]);
                with.line[1][side] = a.max(b).max(end[side]);
                object = Some((off, slot, end, with));
            }
        }
    }
    let free = p.snap.map_or(near, |grid| (grid.at - from).dot(u));
    let end = match (source, object) {
        (Some((end, _)), _) => end,
        (None, Some((_, slot, end, with))) => {
            p.objects[slot] = Some(with);
            end
        }
        (None, None) => from + u * free,
    };
    p.along = Some([from, was]);
    p.guide = Some(Guide {
        at: end,
        kind: GuideKind::Direction,
        from: [Some(from), source.map(|(_, q)| q)],
    });
}

/// The intersection the pointer was on last frame, if it still holds: until the pointer is
/// [`SNAP_HOLD`] times the capture radius away (past the mark drawn round it), or on something
/// stronger, or clearly nearer a perpendicular or tangent point. So the mark stays still while
/// the pointer moves about inside it.
fn held_meeting(p: &Pointer, tool: &dyn Tool, ed: &Editor, grid: Option<f64>) -> Option<Pointer> {
    let was = p.held_meeting?;
    let d = was.at.distance(p.raw);
    if d > SNAP_HOLD * p.tolerance || was.entity.is_some_and(|id| tool.snap_excludes(ed, id)) {
        return None;
    }
    let same = 1e-3 * p.tolerance;
    let mut q = *p;
    if was.kind == SnapKind::Intersection {
        if !drift_geom::snap_holds(was, p.snap, p.raw, p.tolerance) {
            return None;
        }
        // (Only while it is still there.)
        let options = SnapOptions {
            tolerance: same,
            grid: None,
            from: None,
        };
        let again = ed.snap_excluding(
            was.at,
            options,
            |id| tool.snap_excludes(ed, id),
            |copy| tool.snap_excludes_copy(copy),
        )?;
        if again.kind != SnapKind::Intersection {
            return None;
        }
        q.snap = Some(again);
        tool.refine_pointer(&mut q);
        return Some(q);
    }
    // Where a guide crossed a curve: the two are crossed again.
    match p.snap {
        Some(s) if matches!(s.kind, SnapKind::Perpendicular | SnapKind::Tangent) => {
            if s.at.distance(p.raw) < d / SNAP_HOLD {
                return None;
            }
        }
        Some(s) if s.kind.priority() < SnapKind::OnCurve.priority() => return None,
        _ => {}
    }
    let curve = ed.curve_snapped(was)?;
    let on = Snap {
        at: drift_geom::nearest_point(&curve, p.raw),
        ..was
    };
    q.snap = Some(on);
    guided_over(&q, on, &curve, tool, ed, grid)
        .filter(|q| q.crosses_curve && q.pos().distance(was.at) <= same)
}

/// Where no source says how far along an axis a move or a block being placed goes, the objects
/// near it do: what moves has its base point at `at`.
fn line_up(p: &mut Pointer, tool: &dyn Tool, ed: &Editor, at: DVec2) {
    // (On a line extended, there is nowhere to go for them.)
    if !p.line_up || p.guide.is_some_and(|g| g.kind != GuideKind::Aligned) {
        return;
    }
    let Some((around, own)) = tool.neighbours(p) else {
        return;
    };
    let found = around.line_up(ed, p, at, own, ALONE * p.tolerance);
    let free = p.snap.map_or(at, |grid| grid.at);
    let mut guide = p.guide.unwrap_or(Guide {
        at: free,
        kind: GuideKind::Aligned,
        from: [None, None],
    });
    for (slot, found) in found.into_iter().enumerate() {
        if guide.from[slot].is_none()
            && let Some((to, with)) = found
        {
            guide.at[slot] = to;
            p.objects[slot] = Some(with);
            p.guide = Some(guide);
        }
    }
}

/// The pointer `p`, on the curve `curve` by the snap `on`, where a guide says it goes instead:
/// where the two cross, else on the guide.
fn guided_over(
    p: &Pointer,
    on: Snap,
    curve: &Shape,
    tool: &dyn Tool,
    ed: &Editor,
    grid: Option<f64>,
) -> Option<Pointer> {
    let on_grid = grid
        .filter(|g| *g > 0.0 && ed.prefs.snap_kinds.has(SnapKind::Grid))
        .map(|g| Snap {
            at: (p.raw / g).round() * g,
            kind: SnapKind::Grid,
            entity: None,
        });
    // A point of the curve's own, just out of the pointer's reach: its guides could only cross
    // the curve at the point itself, and would widen its reach.
    let same = drift_core::tolerance::same(p.raw.abs().max_element());
    let own = |q: DVec2| {
        q.distance(p.raw) <= CROSSING * SNAP_HOLD * p.tolerance
            && drift_geom::nearest_point(curve, q).distance(q) <= same
    };
    let sources = p.sources.map(|q| q.filter(|q| !own(*q)));
    // As if the curve weren't there.
    let guided = |at: DVec2, reach: f64| {
        let mut q = *p;
        q.sources = sources;
        q.snap = on_grid;
        q.guide = align(&q, at, reach);
        tool.refine_pointer(&mut q);
        q
    };
    let locked = tool.axis_lock().is_some();
    if let Some(g) = guided(p.raw, 1.0).guide
        && !(locked && g.kind == GuideKind::Aligned)
        && let Some(there) = cross(&g, curve, p)
    {
        let mut q = *p;
        q.sources = sources;
        q.crosses_curve = there.at != g.at || !runs_along(&there, curve, p);
        let g = there;
        q.snap = Some(Snap { at: g.at, ..on });
        q.guide = Some(g);
        return Some(q);
    }
    if locked {
        return None;
    }
    let at = if on_grid.is_some() {
        p.raw
    } else {
        tool.guided_point(p.raw)
    };
    let q = guided(at, ALONE);
    // (Angle steps hold a line however far off the pointer is: near a curve, only close by.)
    q.guide
        .filter(|g| off(g, p.raw) <= p.tolerance * SNAP_HOLD)
        .map(|_| q)
}

/// Whether the guide runs along `curve` where it ends, rather than crossing it.
fn runs_along(g: &Guide, curve: &Shape, p: &Pointer) -> bool {
    let u = match (g.kind, g.from) {
        (GuideKind::Aligned, [Some(_), None]) => DVec2::Y,
        (GuideKind::Aligned, [None, Some(_)]) => DVec2::X,
        (GuideKind::Aligned, _) | (_, [None, _]) => return false,
        (_, [Some(from), _]) => (g.at - from).normalize_or_zero(),
    };
    let same = drift_core::tolerance::same(g.at.abs().max_element());
    [0.1, -0.1].into_iter().any(|t| {
        let beside = g.at + u * (t * p.tolerance);
        drift_geom::nearest_point(curve, beside).distance(beside) <= same
    })
}

/// How far `at` is from the direction `g` keeps to (none for an alignment).
fn off(g: &Guide, at: DVec2) -> f64 {
    match (g.kind, g.from[0]) {
        (GuideKind::Aligned, _) | (_, None) => 0.0,
        (_, Some(from)) => (g.at - from)
            .try_normalize()
            .map_or(0.0, |u| u.perp_dot(at - from).abs()),
    }
}

/// Where a guide crosses `curve`, near the pointer: the guide, ending there. Not if it has a
/// nearer crossing with another guide.
pub fn cross(g: &Guide, curve: &Shape, p: &Pointer) -> Option<Guide> {
    let same = drift_core::tolerance::same(p.raw.abs().max_element());
    let held = |at: DVec2| p.held.is_some_and(|h| h.at.distance(at) <= same);
    let near = |at: DVec2| at.distance(p.raw) / if held(at) { SNAP_HOLD } else { 1.0 };
    // Already on it, as when the curve runs along the guide.
    if drift_geom::nearest_point(curve, g.at).distance(g.at) <= same
        && near(g.at) <= CROSSING * p.tolerance
    {
        return Some(*g);
    }
    let lines = match g.kind {
        GuideKind::Aligned => [
            g.from[0].map(|q| (q, DVec2::Y, [Some(q), None])),
            g.from[1].map(|q| (q, DVec2::X, [None, Some(q)])),
        ],
        _ => {
            let from = g.from[0]?;
            let u = (g.at - from).try_normalize()?;
            [Some((from, u, [Some(from), None])), None]
        }
    };
    let best = lines
        .into_iter()
        .flatten()
        .flat_map(|(q, u, from)| {
            let foot = q + u * (p.raw - q).dot(u);
            let reach = u * (2.0 * CROSSING * SNAP_HOLD * p.tolerance);
            let along = Shape::Line {
                a: foot - reach,
                b: foot + reach,
            };
            drift_geom::intersect::intersect(curve, &along)
                .into_iter()
                .map(move |hit| {
                    // Exactly level or plumb with where the guide starts.
                    let at = if u.y == 0.0 {
                        DVec2::new(hit.at.x, q.y)
                    } else if u.x == 0.0 {
                        DVec2::new(q.x, hit.at.y)
                    } else {
                        hit.at
                    };
                    (q, u, Guide { at, from, ..*g })
                })
        })
        // (A segment goes on from its start, and somewhere.)
        .filter(|(q, u, c)| {
            c.kind == GuideKind::Aligned
                || ((c.at - *q).dot((g.at - *q).normalize_or_zero()) > p.tolerance && u.is_finite())
        })
        .map(|(_, _, c)| c)
        .filter(|c| near(c.at) <= CROSSING * p.tolerance)
        .min_by(|a, b| near(a.at).total_cmp(&near(b.at)))?;
    let guides_cross = g.from.iter().all(Option::is_some);
    (!guides_cross || near(best.at) <= near(g.at)).then_some(best)
}

/// The source nearest `along` one coordinate (`of` a point), within the capture radius, and
/// how far off it is; `slot` is where an alignment guide names it. One the last frame's
/// guide used holds a little further.
pub(crate) fn nearest(
    p: &Pointer,
    along: f64,
    slot: usize,
    of: impl Fn(DVec2) -> Option<f64>,
) -> Option<(f64, DVec2)> {
    let mut best: Option<(f64, DVec2)> = None;
    for q in p.sources.into_iter().flatten() {
        let Some(c) = of(q) else { continue };
        let held = p.held.is_some_and(|h| match h.kind {
            GuideKind::Aligned => h.from[slot] == Some(q),
            _ => h.from[1] == Some(q),
        });
        let d = (c - along).abs() / if held { SNAP_HOLD } else { 1.0 };
        // Of two as near, the later: the one used last, or what is being drawn.
        if d <= p.tolerance && best.is_none_or(|(b, _)| d <= b) {
            best = Some((d, q));
        }
    }
    best
}

/// `at` plumb and level with sources, or on a line extended: where two such guides cross, else
/// on one alone within `reach` of the capture radius.
fn align(p: &Pointer, at: DVec2, reach: f64) -> Option<Guide> {
    let away = |q: DVec2| at.distance(q) > p.tolerance;
    let x = nearest(p, at.x, 0, |q| away(q).then_some(q.x));
    let y = nearest(p, at.y, 1, |q| away(q).then_some(q.y));
    let (x, y) = match (x, y) {
        (Some(x), Some(y)) => (Some(x), Some(y)),
        (x, y) => {
            let close = |r: &(f64, DVec2)| r.0 <= reach * p.tolerance;
            (x.filter(close), y.filter(close))
        }
    };
    if let Some(g) = extend(p, at, reach, x.map(|r| r.0), y.map(|r| r.0)) {
        return Some(g);
    }
    if x.is_none() && y.is_none() {
        return None;
    }
    // Along a guide alone, the grid still counts.
    let free = p.snap.map_or(at, |grid| grid.at);
    Some(Guide {
        at: DVec2::new(x.map_or(free.x, |r| r.1.x), y.map_or(free.y, |r| r.1.y)),
        kind: GuideKind::Aligned,
        from: [x.map(|r| r.1), y.map(|r| r.1)],
    })
}

/// `at` on a line extended: where that crosses another, or a guide plumb or level with a
/// source, else on it alone, if it is nearer than the guides `x` and `y` off are (both: where
/// those cross comes first).
fn extend(p: &Pointer, at: DVec2, reach: f64, x: Option<f64>, y: Option<f64>) -> Option<Guide> {
    if x.is_some() && y.is_some() {
        return None;
    }
    let held = |end: DVec2| {
        p.held
            .is_some_and(|h| h.kind == GuideKind::Direction && h.from.contains(&Some(end)))
    };
    // The extensions near it: how far off, the place on it, its end, its direction.
    let mut near: Vec<(f64, DVec2, DVec2, DVec2)> = p
        .lines
        .iter()
        .flatten()
        .filter_map(|l| {
            let (d, on, end) = l.extended(at)?;
            let d = d / if held(end) { SNAP_HOLD } else { 1.0 };
            (d <= p.tolerance).then_some((d, on, end, (l.b - l.a).normalize()))
        })
        .collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    let &(off, on, end, u) = near.first()?;
    let guide = |at, other| Guide {
        at,
        kind: GuideKind::Direction,
        from: [Some(end), other],
    };
    let there = |c: DVec2| c.distance(at) <= CROSSING * p.tolerance;
    // With another line extended.
    let crossing = near[1..].iter().find_map(|&(_, _, other, w)| {
        let sine = u.perp_dot(w);
        if sine.abs() <= 1e-6 {
            return None;
        }
        let c = end + u * ((other - end).perp_dot(w) / sine);
        there(c).then(|| guide(c, Some(other)))
    });
    if crossing.is_some() {
        return crossing;
    }
    // With a source's guide.
    let along = (at - end).dot(u);
    if let Some((c, q)) = along_to_source(p, end, u * along.signum(), along.abs())
        && there(c)
    {
        return Some(guide(c, Some(q)));
    }
    let other = x.or(y).unwrap_or(f64::INFINITY);
    (off <= reach * p.tolerance && off <= other).then(|| guide(on, None))
}

/// How far along the direction `u` from `from` the pointer goes, where a guide from a source
/// crosses it near `along`: that distance, the place exactly level or plumb with the source,
/// and the source.
pub(crate) fn along_to_source(
    p: &Pointer,
    from: DVec2,
    u: DVec2,
    along: f64,
) -> Option<(DVec2, DVec2)> {
    // (A direction all but level meets no level guide anywhere in particular.)
    let meets = |c: f64, f: f64, u: f64| (u.abs() > 1e-6).then(|| (c - f) / u);
    let here = from + u * along;
    let away = |q: DVec2| here.distance(q) > p.tolerance;
    let ahead = |t: &f64| *t > p.tolerance;
    let x = nearest(p, along, 1, |q| {
        away(q).then(|| meets(q.x, from.x, u.x))?.filter(ahead)
    });
    let y = nearest(p, along, 1, |q| {
        away(q).then(|| meets(q.y, from.y, u.y))?.filter(ahead)
    });
    let plumb = |q: DVec2| DVec2::new(q.x, from.y + u.y * (q.x - from.x) / u.x);
    let level = |q: DVec2| DVec2::new(from.x + u.x * (q.y - from.y) / u.y, q.y);
    // And where a line extended crosses it.
    let line = p
        .lines
        .iter()
        .flatten()
        .filter_map(|l| {
            let w = (l.b - l.a).try_normalize()?;
            let sine = u.perp_dot(w);
            if sine.abs() <= 1e-6 {
                return None;
            }
            let t = (l.a - from).perp_dot(w) / sine;
            let at = from + u * t;
            let (_, _, end) = l.extended(at)?;
            let held = p.held.is_some_and(|h| h.from[1] == Some(end));
            let d = (t - along).abs() / if held { SNAP_HOLD } else { 1.0 };
            (ahead(&t) && d <= p.tolerance).then_some((d, at, end))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0));
    let source = match (x, y) {
        (Some((dx, q)), y) if y.is_none_or(|(dy, _)| dx <= dy) => Some((dx, plumb(q), q)),
        (_, Some((dy, q))) => Some((dy, level(q), q)),
        _ => None,
    };
    match (source, line) {
        (Some(s), Some(l)) if l.0 < s.0 => Some((l.1, l.2)),
        (Some((_, at, q)), _) | (None, Some((_, at, q))) => Some((at, q)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(x: f64, y: f64) -> DVec2 {
        DVec2::new(x, y)
    }

    fn on(ed: &Editor, at: DVec2) -> Pointer {
        let mut p = Pointer::new(at, 1.0);
        let options = SnapOptions {
            tolerance: 1.0,
            grid: None,
            from: None,
        };
        p.snap = ed.snap_excluding(at, options, |_| false, |_| false);
        p
    }

    /// A line from (10, 0) to (30, 0), and its ends.
    fn one_line() -> (Editor, EntityId, [EntityId; 2]) {
        let mut ed = Editor::default();
        ed.doc.begin();
        let a = ed.doc.add_point(v(10.0, 0.0));
        let b = ed.doc.add_point(v(30.0, 0.0));
        let line = ed.doc.add_line(a, b).unwrap();
        ed.commit("Line");
        ed.sync();
        (ed, line, [a, b])
    }

    fn places(s: &GuideSources) -> Vec<DVec2> {
        s.iter().map(|s| s.at).collect()
    }

    #[test]
    fn passing_over_a_point_adds_no_source() {
        let (ed, ..) = one_line();
        let mut s = GuideSources::default();
        for k in 0..20 {
            let t = f64::from(k);
            s.rest(Some(&on(&ed, v(9.0 + 0.1 * t, 0.2))), &ed, 0.05 * t);
        }
        assert!(s.is_empty(), "moving all the while: {s:?}");
        s.rest(Some(&on(&ed, v(10.0, 0.2))), &ed, 2.0);
        s.rest(Some(&on(&ed, v(10.0, 9.0))), &ed, 2.1);
        s.rest(Some(&on(&ed, v(10.0, 0.2))), &ed, 2.2);
        s.rest(Some(&on(&ed, v(10.0, 0.2))), &ed, 2.4);
        assert!(s.is_empty(), "leaving starts the wait again");
    }

    #[test]
    fn resting_adds_a_source_and_resting_again_drops_it() {
        let (ed, ..) = one_line();
        let mut s = GuideSources::default();
        let p = on(&ed, v(10.1, 0.1));
        assert_eq!(s.rest(Some(&p), &ed, 1.0), Some(REST));
        assert_eq!(s.rest(Some(&p), &ed, 1.3), None);
        assert_eq!(places(&s), [v(10.0, 0.0)]);
        s.rest(Some(&p), &ed, 9.0);
        assert_eq!(places(&s), [v(10.0, 0.0)], "staying on it changes nothing");
        s.rest(None, &ed, 9.1);
        s.rest(Some(&p), &ed, 9.2);
        s.rest(Some(&p), &ed, 9.5);
        assert!(s.is_empty());
        // A middle, and a place along the line.
        let middle = on(&ed, v(20.0, 0.1));
        s.rest(Some(&middle), &ed, 10.0);
        s.rest(Some(&middle), &ed, 10.5);
        assert_eq!(places(&s), [v(20.0, 0.0)]);
        let along = on(&ed, v(25.0, 0.1));
        assert!(along.snap.is_some());
        let left = s.rest(Some(&along), &ed, 11.0).expect("a line");
        assert!((left - REST_LINE).abs() < 1e-9, "longer than on a point");
    }

    #[test]
    fn the_source_unused_longest_goes_first() {
        let mut s = GuideSources::default();
        let at = |k: usize| Snap {
            at: v(k as f64, 0.0),
            kind: SnapKind::Endpoint,
            entity: None,
        };
        for k in 0..MOST {
            s.add(at(k));
        }
        s.used([Some(v(0.0, 0.0)), None]);
        s.add(at(MOST));
        assert_eq!(s.iter().count(), MOST);
        assert!(places(&s).contains(&v(0.0, 0.0)));
        assert!(!places(&s).contains(&v(1.0, 0.0)));
    }

    #[test]
    fn a_deleted_source_makes_no_guide() {
        let (mut ed, line, [a, _]) = one_line();
        let mut s = GuideSources::default();
        s.add(on(&ed, v(10.0, 0.0)).snap.unwrap());
        s.add(on(&ed, v(20.0, 0.0)).snap.unwrap());
        s.follow(&ed);
        assert_eq!(s.iter().count(), 2);
        ed.doc.begin();
        ed.doc.delete([line, a]);
        ed.commit("Delete");
        ed.sync();
        s.follow(&ed);
        assert!(s.is_empty(), "{s:?}");
    }

    #[test]
    fn a_hidden_source_makes_no_guide() {
        let (mut ed, line, _) = one_line();
        let mut s = GuideSources::default();
        s.add(on(&ed, v(10.0, 0.0)).snap.unwrap());
        ed.doc.begin();
        let off = drift_core::Layer {
            visible: false,
            ..ed.doc.layer_of(line).clone()
        };
        ed.doc.set_layer(drift_core::LayerId::DEFAULT, off);
        ed.commit("Hide");
        ed.sync();
        s.follow(&ed);
        assert!(s.is_empty(), "{s:?}");
    }

    #[test]
    fn undo_moves_a_source_back() {
        let (mut ed, _, [a, b]) = one_line();
        let mut s = GuideSources::default();
        s.add(on(&ed, v(10.0, 0.0)).snap.unwrap());
        s.add(on(&ed, v(20.0, 0.0)).snap.unwrap());
        ed.doc.begin();
        for id in [a, b] {
            let at = ed.doc.point(id).unwrap();
            ed.doc.set_point(id, at + v(0.0, 7.0)).unwrap();
        }
        ed.commit("Move");
        ed.sync();
        s.follow(&ed);
        assert_eq!(places(&s), [v(10.0, 7.0), v(20.0, 7.0)]);
        assert!(ed.undo());
        ed.sync();
        s.follow(&ed);
        assert_eq!(places(&s), [v(10.0, 0.0), v(20.0, 0.0)]);
    }

    #[test]
    fn finishing_clears_the_sources() {
        let (ed, ..) = one_line();
        let mut s = GuideSources::default();
        s.add(on(&ed, v(10.0, 0.0)).snap.unwrap());
        s.tool_busy(false);
        assert!(!s.is_empty(), "picked before starting: kept");
        s.tool_busy(true);
        s.tool_busy(false);
        assert!(s.is_empty());
    }

    #[test]
    fn resting_on_a_line_marks_it_and_it_follows() {
        let (mut ed, line, [a, _]) = one_line();
        let mut s = GuideSources::default();
        let p = on(&ed, v(25.0, 0.1));
        s.rest(Some(&p), &ed, 1.0);
        s.rest(Some(&p), &ed, 1.3);
        assert!(s.is_empty(), "longer than on a point");
        s.rest(Some(&p), &ed, 1.5);
        let marked = |s: &GuideSources| s.lines().copied().collect::<Vec<_>>();
        assert_eq!(marked(&s).len(), 1);
        assert_eq!(marked(&s)[0].entity, Some(line));
        ed.doc.begin();
        ed.doc.set_point(a, v(10.0, 5.0)).unwrap();
        ed.commit("Move");
        ed.sync();
        s.follow(&ed);
        assert_eq!(marked(&s)[0].a, v(10.0, 5.0));
        ed.doc.begin();
        ed.doc.delete([line]);
        ed.commit("Delete");
        ed.sync();
        s.follow(&ed);
        assert!(s.is_empty());
    }
}
