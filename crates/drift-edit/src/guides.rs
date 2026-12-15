//! What smart guides start from: the points the pointer rested on or clicked, marked with
//! a + on the canvas (docs/smart-guides-design.md, §3.1). Each remembers the entity it came
//! from, so it goes where the geometry goes, and goes away with it.

use drift_core::{DVec2, EntityId};
use drift_geom::{Snap, SnapKind, SnapOptions};

use crate::editor::{Editor, Pointer};

/// How long the pointer rests on a point to make it a source, in seconds: passing over it on
/// the way elsewhere is quicker.
pub const REST: f64 = 0.25;

/// How many sources there are at most: the one unused longest goes first.
pub const MOST: usize = 5;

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
        | SnapKind::Origin => true,
        SnapKind::OnCurve | SnapKind::Grid | SnapKind::Perpendicular | SnapKind::Tangent => false,
    }
}

/// The place a pointer is on that could be a source (one an axis lock took the click off
/// counts too).
pub fn source_under(p: &Pointer) -> Option<Snap> {
    p.snap.or(p.overridden).filter(|s| is_source(s.kind))
}

#[derive(Clone, Copy, Debug)]
struct Resting {
    on: Snap,
    raw: DVec2,
    since: f64,
    /// It has been added or dropped: nothing more happens until the pointer leaves.
    done: bool,
}

/// The points smart guides start from, the one used last at the end.
#[derive(Debug, Default)]
pub struct GuideSources {
    list: Vec<Snap>,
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

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    pub fn clear(&mut self) {
        self.list.clear();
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
        if let Some(r) = self.resting.as_mut().filter(|r| r.on.at == snap.at) {
            r.done = true;
        }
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
    pub fn rest(&mut self, p: Option<&Pointer>, now: f64) -> Option<f64> {
        let Some((p, on)) = p.and_then(|p| Some((p, source_under(p)?))) else {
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
            Some(r) if r.on.at == on.at => r,
            other => other.insert(fresh),
        };
        if r.done {
            return None;
        }
        if r.raw.distance(p.raw) > STILL * p.tolerance {
            *r = fresh;
        }
        let left = r.since + REST - now;
        if left > 0.0 {
            return Some(left);
        }
        r.done = true;
        match self.list.iter().position(|s| s.at == on.at) {
            Some(i) => {
                self.list.remove(i);
            }
            None => self.add(on),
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
    if let drift_core::Shape::Point(at) = *shape {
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
            s.rest(Some(&on(&ed, v(9.0 + 0.1 * t, 0.2))), 0.05 * t);
        }
        assert!(s.is_empty(), "moving all the while: {s:?}");
        s.rest(Some(&on(&ed, v(10.0, 0.2))), 2.0);
        s.rest(Some(&on(&ed, v(10.0, 9.0))), 2.1);
        s.rest(Some(&on(&ed, v(10.0, 0.2))), 2.2);
        s.rest(Some(&on(&ed, v(10.0, 0.2))), 2.4);
        assert!(s.is_empty(), "leaving starts the wait again");
    }

    #[test]
    fn resting_adds_a_source_and_resting_again_drops_it() {
        let (ed, ..) = one_line();
        let mut s = GuideSources::default();
        let p = on(&ed, v(10.1, 0.1));
        assert_eq!(s.rest(Some(&p), 1.0), Some(REST));
        assert_eq!(s.rest(Some(&p), 1.3), None);
        assert_eq!(places(&s), [v(10.0, 0.0)]);
        s.rest(Some(&p), 9.0);
        assert_eq!(places(&s), [v(10.0, 0.0)], "staying on it changes nothing");
        s.rest(None, 9.1);
        s.rest(Some(&p), 9.2);
        s.rest(Some(&p), 9.5);
        assert!(s.is_empty());
        // A middle and a place on the curve.
        let middle = on(&ed, v(20.0, 0.1));
        s.rest(Some(&middle), 10.0);
        s.rest(Some(&middle), 10.5);
        assert_eq!(places(&s), [v(20.0, 0.0)]);
        let along = on(&ed, v(25.0, 0.1));
        assert!(along.snap.is_some());
        assert_eq!(s.rest(Some(&along), 11.0), None);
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
}
