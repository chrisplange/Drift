//! Reduce to outline: a finely drawn thing (a light fitting with every rib of its shade, a
//! chair with its mesh) as its silhouette and the few lines that part its large areas.
//!
//! A block for a plan or an elevation at scale wants the shape of the thing, not hundreds of
//! closed areas. This throws drawn detail away, on purpose, so it is only ever asked for:
//!
//! - the closed areas are found, and each smaller than a part of the whole
//!   ([`Editor::reduce_to_outline`]'s `detail`), or long and thin, is small;
//! - small areas beside each other are one (the ribs of a shade are the shade); what is
//!   still small goes into the neighbour it shares most of its boundary with;
//! - a curve stays where it has different areas on its two sides, or an area on one side
//!   only (the silhouette), and goes where both sides are now the same area;
//! - a curve that bounds nothing stays only if it is long (an outline left open), and a
//!   thing apart from the rest that is far smaller than a small area goes whole.

use std::collections::{BTreeSet, HashMap};
use std::f64::consts::TAU;

use drift_core::{Bounds, DVec2, EntityId, Shape};
use drift_geom::regions::{Edge, Loop};
use drift_geom::simplify::Options;

use crate::editor::Editor;
use crate::symmetry::part;

/// The part of the whole area below which a closed area is small, unless told.
pub const DETAIL: f64 = 0.02;
/// And an area is small, whatever its size, where it is this thin: its area over that of
/// a circle with its boundary's length (a square is 0.79, a strip ten times as long as
/// wide 0.26, one twenty times 0.14). The gaps between the ribs of a shade are long strips,
/// and no one of them is a part of the thing worth a line.
const THIN: f64 = 0.22;
/// A thing apart from the rest goes where it is smaller than this part of a small area.
const SPECK: f64 = 0.1;
/// A curve that bounds nothing stays where it is this part of the drawing's size long.
const LONG: f64 = 0.15;

/// What [`Editor::reduce_to_outline`] did.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Outlined {
    /// Closed areas there were, and the areas they were made into.
    pub areas: usize,
    pub kept_areas: usize,
    /// Curves that went whole, of them those that bounded nothing, and curves of which a
    /// part went.
    pub removed: usize,
    pub open_removed: usize,
    pub cut: usize,
}

/// An edge as both areas beside it have it: its curve, and its ends and middle to a grid.
type Key = (usize, [i64; 2], [i64; 2], [i64; 2]);

fn middle(e: &Edge) -> DVec2 {
    match *e {
        Edge::Line { a, b } => (a + b) / 2.0,
        Edge::Arc {
            center,
            radius,
            start,
            sweep,
        } => center + radius * DVec2::from_angle(start + sweep / 2.0),
    }
}

/// How far along `shape` (0 to 1) its point nearest `p` is.
fn along(shape: &Shape, p: DVec2) -> f64 {
    match *shape {
        Shape::Bezier { p: q } => drift_geom::nearest_on_bezier(&q, p).1,
        Shape::Arc { sweep, .. } if sweep > 0.0 => drift_geom::param_of(shape, p) / sweep,
        Shape::Circle { .. } => drift_geom::param_of(shape, p) / TAU,
        _ => drift_geom::param_of(shape, p),
    }
}

fn find(of: &mut [usize], mut i: usize) -> usize {
    while of[i] != i {
        of[i] = of[of[i]];
        i = of[i];
    }
    i
}

impl Editor {
    /// Reduce the curves of `only` (or every curve that may be changed) to their outline,
    /// as the module says, in one undo step. `detail` is the part of the whole area below
    /// which a closed area is small. Err where there is no closed area to go by.
    pub fn reduce_to_outline(
        &mut self,
        only: Option<&BTreeSet<EntityId>>,
        detail: f64,
    ) -> Result<Outlined, String> {
        let subject = self.symmetry_subject(only);
        let shapes: Vec<Shape> = subject.iter().map(|(_, s)| *s).collect();
        let regions = drift_geom::regions::regions(&shapes);
        if regions.is_empty() {
            return Err("nothing here is a closed area, so there is no outline to keep".into());
        }
        let mut all = Bounds::EMPTY;
        for s in &shapes {
            let b = s.bounds();
            all.include(b.min);
            all.include(b.max);
        }
        let size = (all.max - all.min).max_element().max(f64::MIN_POSITIVE);
        let grid = size * 1e-7;
        let cell = |p: DVec2| [(p.x / grid).round() as i64, (p.y / grid).round() as i64];
        let key = |e: &Edge, source: usize| -> Key {
            let (a, b) = (cell(e.start()), cell(e.end()));
            (source, a.min(b), a.max(b), cell(middle(e)))
        };
        // Every edge: the areas beside it (one or two), and itself.
        let mut edges: HashMap<Key, (Vec<usize>, Edge)> = HashMap::new();
        for (r, region) in regions.iter().enumerate() {
            let loops = std::iter::once(&region.outer).chain(&region.holes);
            for Loop { edges: es, sources } in loops {
                for (e, s) in es.iter().zip(sources) {
                    let entry = edges.entry(key(e, *s)).or_insert((Vec::new(), *e));
                    if !entry.0.contains(&r) {
                        entry.0.push(r);
                    }
                }
            }
        }
        let total: f64 = regions.iter().map(|r| r.area).sum();
        let small = total * detail.clamp(0.0, 0.5);
        let n = regions.len();
        let little: Vec<bool> = regions
            .iter()
            .map(|r| {
                let round = 4.0 * std::f64::consts::PI * r.area / (r.perimeter * r.perimeter);
                r.area < small || round < THIN
            })
            .collect();
        // Things apart from each other, by the areas that touch.
        let mut thing: Vec<usize> = (0..n).collect();
        // The areas as they are made one.
        let mut of: Vec<usize> = (0..n).collect();
        for (sides, _) in edges.values() {
            if let [a, b] = sides[..] {
                let (x, y) = (find(&mut thing, a), find(&mut thing, b));
                thing[x.max(y)] = x.min(y);
                if little[a] && little[b] {
                    let (x, y) = (find(&mut of, a), find(&mut of, b));
                    of[x.max(y)] = x.min(y);
                }
            }
        }
        // What is still small goes into the neighbour it shares most boundary with, the
        // smallest first.
        loop {
            let mut area = vec![0.0; n];
            for r in 0..n {
                area[find(&mut of, r)] += regions[r].area;
            }
            let mut shared: HashMap<(usize, usize), f64> = HashMap::new();
            for (sides, e) in edges.values() {
                if let [a, b] = sides[..] {
                    let (x, y) = (find(&mut of, a), find(&mut of, b));
                    if x != y {
                        *shared.entry((x, y)).or_default() += e.length();
                        *shared.entry((y, x)).or_default() += e.length();
                    }
                }
            }
            let least = (0..n)
                .filter(|r| of[*r] == *r && area[*r] < small)
                .filter(|r| shared.keys().any(|k| k.0 == *r))
                .min_by(|a, b| area[*a].total_cmp(&area[*b]).then(a.cmp(b)));
            let Some(least) = least else { break };
            let into = shared
                .iter()
                .filter(|(k, _)| k.0 == least)
                .max_by(|a, b| a.1.total_cmp(b.1).then(b.0.1.cmp(&a.0.1)))
                .map(|(k, _)| k.1);
            let Some(into) = into else { break };
            of[least.max(into)] = least.min(into);
        }
        // A thing apart from the rest and far smaller than a small area: a speck.
        let mut thing_area = vec![0.0; n];
        for r in 0..n {
            thing_area[find(&mut thing, r)] += regions[r].area;
        }
        let speck: Vec<bool> = (0..n)
            .map(|r| thing_area[find(&mut thing, r)] < small * SPECK)
            .collect();
        let kept_areas = {
            let groups: BTreeSet<usize> = (0..n)
                .filter(|r| !speck[*r])
                .map(|r| find(&mut of, r))
                .collect();
            groups.len()
        };
        // Each curve's edges, kept or not.
        let mut pieces: Vec<Vec<(Edge, bool)>> = vec![Vec::new(); shapes.len()];
        for ((source, ..), (sides, e)) in &edges {
            let stays = match sides[..] {
                [a] => !speck[a],
                [a, b] => !speck[a] && find(&mut of, a) != find(&mut of, b),
                _ => true,
            };
            pieces[*source].push((*e, stays));
        }
        let long = size * LONG;
        let mut gone: Vec<EntityId> = Vec::new();
        let mut parts: Vec<(EntityId, Shape)> = Vec::new();
        let (mut open_removed, mut cut) = (0, 0);
        for (k, (id, shape)) in subject.iter().enumerate() {
            let mine = &pieces[k];
            if mine.is_empty() {
                // It bounds nothing.
                if crate::simplify::shape_length(shape) < long {
                    gone.push(*id);
                    open_removed += 1;
                }
                continue;
            }
            if mine.iter().all(|(_, stays)| *stays) {
                continue;
            }
            gone.push(*id);
            if mine.iter().all(|(_, stays)| !*stays) {
                continue;
            }
            // The parts of it that stay, as runs along it.
            let whole = matches!(shape, Shape::Circle { .. });
            let mut runs: Vec<(f64, f64)> = mine
                .iter()
                .filter(|(_, stays)| *stays)
                .map(|(e, _)| {
                    let (a, b) = (along(shape, e.start()), along(shape, e.end()));
                    let (a, b) = (a.min(b), a.max(b));
                    // (Round a circle, the short way: across where it starts.)
                    match whole && (along(shape, middle(e)) < a || along(shape, middle(e)) > b) {
                        true => (b, a + 1.0),
                        false => (a, b),
                    }
                })
                .collect();
            runs.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut joined: Vec<(f64, f64)> = Vec::new();
            for run in runs {
                match joined.last_mut() {
                    Some(last) if run.0 <= last.1 + 1e-6 => last.1 = last.1.max(run.1),
                    _ => joined.push(run),
                }
            }
            let made: Vec<Shape> = joined
                .iter()
                .filter(|(a, b)| b - a > 1e-9)
                .filter_map(|(a, b)| part(shape, *a, *b))
                .collect();
            if made.is_empty() {
                // (An ellipse isn't cut: it stays whole.)
                gone.pop();
                continue;
            }
            cut += 1;
            parts.extend(made.into_iter().map(|s| (*id, s)));
        }
        let removed = gone.len() - cut;
        if gone.is_empty() {
            return Ok(Outlined {
                areas: n,
                kept_areas,
                removed: 0,
                open_removed: 0,
                cut: 0,
            });
        }
        let before = self.history.recorded();
        self.doc.begin();
        let mut now: BTreeSet<EntityId> = subject.iter().map(|(id, _)| *id).collect();
        for (like, shape) in &parts {
            now.extend(self.add_like(shape, *like));
        }
        let points: BTreeSet<EntityId> = gone
            .iter()
            .filter_map(|id| self.doc.get(*id))
            .flat_map(|e| e.kind.points().collect::<Vec<_>>())
            .collect();
        self.doc.delete(gone.iter().copied());
        let unused: Vec<EntityId> = points
            .into_iter()
            .filter(|p| self.doc.contains(*p) && self.doc.users_of(*p).next().is_none())
            .collect();
        self.doc.delete(unused);
        if !self.commit_import("Reduce to outline") {
            return Err(self
                .out
                .notice
                .take()
                .unwrap_or_else(|| "the drawing won't take it".into()));
        }
        // What is left is joined up again: lines that went on past a line now gone are one
        // line, and the parts' ends the points of what they meet.
        now.retain(|id| self.doc.contains(*id));
        let (curves, _) = self.simplify_curves(Some(&now));
        let tidy = Options::new(Editor::simplify_tolerance(&curves));
        let _ = match only {
            Some(_) => self.simplify_alone(&now, &tidy),
            None => self.simplify(None, &tidy),
        };
        let steps = (self.history.recorded() - before) as usize;
        self.history.squash_last(steps, "Reduce to outline");
        Ok(Outlined {
            areas: n,
            kept_areas,
            removed,
            open_removed,
            cut,
        })
    }
}

#[cfg(test)]
mod tests {
    use drift_core::Document;

    use super::*;

    fn v(x: f64, y: f64) -> DVec2 {
        DVec2::new(x, y)
    }

    fn line(doc: &mut Document, a: DVec2, b: DVec2) {
        let (a, b) = (doc.add_point(a), doc.add_point(b));
        doc.add_line(a, b).unwrap();
    }

    fn rect(doc: &mut Document, min: DVec2, max: DVec2) {
        let c = [min, v(max.x, min.y), max, v(min.x, max.y)];
        for k in 0..4 {
            line(doc, c[k], c[(k + 1) % 4]);
        }
    }

    fn areas(ed: &Editor) -> Vec<f64> {
        let shapes: Vec<Shape> = ed
            .doc
            .iter()
            .filter(|(_, e)| !e.kind.is_point())
            .filter_map(|(id, _)| ed.doc.shape(id))
            .collect();
        let mut a: Vec<f64> = drift_geom::regions::regions(&shapes)
            .iter()
            .map(|r| r.area.round())
            .collect();
        a.sort_by(f64::total_cmp);
        a
    }

    /// A shade of forty ribs on a body, with a screw head on it, a scratch beside it, a
    /// speck far off and a long open line: the shade and the body are left, and the line.
    #[test]
    fn a_ribbed_thing_is_left_as_its_large_parts() {
        let mut doc = Document::new();
        // The shade, 200 × 100, its ribs every 5; the body under it, 200 × 60.
        rect(&mut doc, v(0.0, 0.0), v(200.0, 100.0));
        for k in 1..40 {
            let x = f64::from(k) * 5.0;
            line(&mut doc, v(x, 0.0), v(x, 100.0));
        }
        rect(&mut doc, v(0.0, -60.0), v(200.0, 0.0));
        // A screw head in the body, a scratch that bounds nothing, a speck apart, and a
        // long line left open.
        rect(&mut doc, v(90.0, -35.0), v(100.0, -25.0));
        line(&mut doc, v(20.0, -30.0), v(24.0, -28.0));
        rect(&mut doc, v(400.0, 0.0), v(402.0, 2.0));
        line(&mut doc, v(-50.0, 120.0), v(250.0, 120.0));
        let mut ed = Editor::new(doc);
        let steps = ed.history.recorded();
        let done = ed.reduce_to_outline(None, DETAIL).unwrap();
        assert_eq!((done.areas, done.kept_areas), (43, 2), "{done:?}");
        assert_eq!(done.open_removed, 1);
        assert_eq!(areas(&ed), [12000.0, 20000.0]);
        // The outline (each side one line again), the line between the two, and the long
        // line: nothing else.
        let lines = ed.doc.iter().filter(|(_, e)| !e.kind.is_point()).count();
        assert_eq!(lines, 6, "{:?}", areas(&ed));
        assert_eq!(ed.history.recorded(), steps + 1);
        // Done again, nothing goes.
        let again = ed.reduce_to_outline(None, DETAIL).unwrap();
        assert_eq!((again.removed, again.cut), (0, 0), "{again:?}");
    }

    /// With less called small, more stays; and with no closed area there is nothing to go by.
    #[test]
    fn detail_says_how_much_stays() {
        let mut doc = Document::new();
        rect(&mut doc, v(0.0, 0.0), v(100.0, 100.0));
        rect(&mut doc, v(40.0, 40.0), v(60.0, 60.0));
        let mut ed = Editor::new(doc.clone());
        // The square in the middle is a twenty-fifth of the whole.
        ed.reduce_to_outline(None, 0.02).unwrap();
        assert_eq!(areas(&ed), [400.0, 9600.0]);
        let mut ed = Editor::new(doc);
        ed.reduce_to_outline(None, 0.1).unwrap();
        assert_eq!(areas(&ed), [10000.0]);
        let mut open = Document::new();
        line(&mut open, v(0.0, 0.0), v(10.0, 0.0));
        let mut ed = Editor::new(open);
        assert!(ed.reduce_to_outline(None, DETAIL).is_err());
    }
}
