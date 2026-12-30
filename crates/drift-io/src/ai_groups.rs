//! Which of a layer's items are written together, so that a block copy or a group of the
//! drawing is one group in an Illustrator file.
//!
//! A drawing draws all its fills before its curves, or a copy's curves at the top of their
//! layer, so what belongs together is seldom drawn in one go. Here it is brought together,
//! but only past things it neither covers nor is covered by: the page looks as it did. What
//! can't be moved without changing that is a group of its own, of the same name.

use std::collections::HashMap;

use drift_core::{Bounds, DVec2};
use drift_draft::page::{Group, Item, Prim, prim_points_within};

use crate::svg::seen_bounds;

/// Items written one after the other: those of a group, or loose ones.
pub(crate) type Run<'a> = (Option<&'a Group>, Vec<&'a Item>);

/// How far two things must reach into each other to count (page mm): cupboards side by side
/// share an edge, and their fills don't cover each other.
const OVERLAP: f64 = 1e-5;

/// How finely curves are followed to tell whether a fill covers them (page mm).
const FOLLOWED: f64 = 0.05;

/// How many things are compared before the rest are taken to be in each other's way. They stay
/// in the order they are drawn in, so this only bounds the time.
const COMPARED: usize = 20_000_000;

/// The most cells a thing is listed in: a larger one is looked at every time.
const CELLS: usize = 64;

/// A layer's `items` (first drawn first) as runs, each group's in as few as the drawing's look
/// allows. Items keep their order within a run.
pub(crate) fn runs<'a>(items: &[&'a Item]) -> Vec<Run<'a>> {
    if items.iter().all(|i| i.group.is_none()) {
        return vec![(None, items.to_vec())];
    }
    let mut pile = Pile::over(items);
    // The last run of each group, and of what is in none.
    let mut last: HashMap<Option<usize>, usize> = HashMap::new();
    for k in 0..items.len() {
        pile.place(k, &mut last);
    }
    let mut runs = pile.runs;
    runs.sort_by_key(|r| r.rank);
    let of = |r: Placed| {
        let its: Vec<&Item> = r.items.iter().map(|k| items[*k]).collect();
        (its.first().and_then(|i| i.group.as_ref()), its)
    };
    runs.into_iter().map(of).collect()
}

/// A run so far: where it is among the others (higher is later), and its items.
struct Placed {
    rank: usize,
    items: Vec<usize>,
}

/// An item as it is compared.
struct Thing {
    bounds: Bounds,
    /// It hides what is under it.
    covers: bool,
}

struct Pile<'i, 'a> {
    items: &'i [&'a Item],
    things: Vec<Thing>,
    runs: Vec<Placed>,
    run_of: Vec<usize>,
    /// What is where: in each cell of a grid over them all, and what is in too many cells.
    /// Things that cover are listed apart from the rest.
    grid: Grid,
    cells: Vec<[Vec<usize>; 2]>,
    large: [Vec<usize>; 2],
    top: usize,
    compared: usize,
}

impl<'i, 'a> Pile<'i, 'a> {
    fn over(items: &'i [&'a Item]) -> Self {
        let things: Vec<Thing> = items
            .iter()
            .map(|i| Thing {
                bounds: seen_bounds(i),
                covers: matches!(&i.prim, Prim::Fill { .. })
                    || matches!(&i.prim, Prim::Hatch(h) if h.pattern.is_none()),
            })
            .collect();
        let grid = Grid::over(things.iter().map(|t| &t.bounds), items.len());
        Self {
            items,
            things,
            runs: Vec::new(),
            run_of: Vec::new(),
            cells: (0..grid.across * grid.across)
                .map(|_| Default::default())
                .collect(),
            grid,
            large: Default::default(),
            top: 0,
            compared: 0,
        }
    }

    /// Put item `k` with the rest of its group, or in a run of its own on top.
    fn place(&mut self, k: usize, last: &mut HashMap<Option<usize>, usize>) {
        let item = self.items[k];
        let key = item.group.as_ref().map(Group::id);
        let with = last.get(&key).copied().filter(|r| {
            // (A group is seen through one window; loose things through any.)
            let same = |i: &usize| self.items[*i].clip == item.clip;
            key.is_none() || self.runs[*r].items.first().is_none_or(same)
        });
        let run = match with {
            // Under what was drawn since…
            Some(r) if !self.in_the_way(k, self.runs[r].rank) => r,
            // …or the group so far over it.
            Some(r) if key.is_some() && self.lift(r) => r,
            _ => {
                self.top += 1;
                self.runs.push(Placed {
                    rank: self.top,
                    items: Vec::new(),
                });
                last.insert(key, self.runs.len() - 1);
                self.runs.len() - 1
            }
        };
        self.runs[run].items.push(k);
        self.run_of.push(run);
        let t = &self.things[k];
        let list = usize::from(!t.covers);
        match self.grid.cells(&t.bounds, CELLS) {
            Some(cells) => cells.for_each(|c| self.cells[c][list].push(k)),
            None => self.large[list].push(k),
        }
    }

    /// Put run `r` on top of the others, if nothing over it is in the way.
    fn lift(&mut self, r: usize) -> bool {
        let rank = self.runs[r].rank;
        for n in 0..self.runs[r].items.len() {
            if self.in_the_way(self.runs[r].items[n], rank) {
                return false;
            }
        }
        self.top += 1;
        self.runs[r].rank = self.top;
        true
    }

    /// Whether anything in a run over `rank` covers item `k` or is covered by it.
    fn in_the_way(&mut self, k: usize, rank: usize) -> bool {
        if rank == self.top {
            return false;
        }
        let me = &self.things[k];
        // (Lines don't cover lines.)
        let lists = if me.covers { 0..2 } else { 0..1 };
        let whole = self.grid.across * self.grid.across;
        let cells = self.grid.cells(&me.bounds, whole);
        let mut mine = None;
        for list in lists {
            let near = cells.clone().into_iter().flatten();
            let near = near.flat_map(|c| &self.cells[c][list]);
            for &other in near.chain(&self.large[list]) {
                self.compared += 1;
                if self.compared > COMPARED {
                    return true;
                }
                if self.runs[self.run_of[other]].rank <= rank
                    || !overlap(&me.bounds, &self.things[other].bounds)
                {
                    continue;
                }
                let a = mine.get_or_insert_with(|| pieces(self.items[k]));
                let b = pieces(self.items[other]);
                self.compared += a.len().saturating_mul(b.len());
                if a.iter().any(|a| b.iter().any(|b| meet(a, b))) {
                    return true;
                }
            }
        }
        false
    }
}

/// A square grid of cells over everything.
struct Grid {
    from: DVec2,
    /// Cells to a mm, each way.
    per: DVec2,
    across: usize,
}

impl Grid {
    fn over<'b>(all: impl Iterator<Item = &'b Bounds>, count: usize) -> Self {
        let mut b = Bounds::EMPTY;
        for of in all.filter(|b| !b.is_empty()) {
            b.include(of.min);
            b.include(of.max);
        }
        let across = (count as f64).sqrt().ceil().clamp(1.0, 128.0);
        let size = if b.is_empty() { DVec2::ONE } else { b.size() };
        Self {
            from: if b.is_empty() { DVec2::ZERO } else { b.min },
            per: DVec2::splat(across) / size.max(DVec2::splat(1e-6)),
            across: across as usize,
        }
    }

    /// The cells `b` is in; `None` if they are more than `most`.
    fn cells(
        &self,
        b: &Bounds,
        most: usize,
    ) -> Option<impl Iterator<Item = usize> + Clone + use<>> {
        let across = self.across;
        // (A cast keeps what is off the grid at its edge.)
        let cell = |v: f64| (v as usize).min(across - 1);
        let (lo, hi) = (
            (b.min - self.from) * self.per,
            (b.max - self.from) * self.per,
        );
        let (x0, y0, x1, y1) = (cell(lo.x), cell(lo.y), cell(hi.x), cell(hi.y));
        let count = (x1.saturating_sub(x0) + 1) * (y1.saturating_sub(y0) + 1);
        (count <= most).then(|| (y0..=y1).flat_map(move |y| (x0..=x1).map(move |x| y * across + x)))
    }
}

/// Whether `a` and `b` share more than an edge. (A line, a box of no height, does when it
/// runs through the other.)
fn overlap(a: &Bounds, b: &Bounds) -> bool {
    a.min.x < b.max.x - OVERLAP
        && a.max.x > b.min.x + OVERLAP
        && a.min.y < b.max.y - OVERLAP
        && a.max.y > b.min.y + OVERLAP
}

/// What an item draws, in convex pieces: a fill's triangles, a curve's lines, else its box.
fn pieces(item: &Item) -> Vec<Vec<DVec2>> {
    let along = |p: &[DVec2]| p.windows(2).map(<[DVec2]>::to_vec).collect::<Vec<_>>();
    match &item.prim {
        Prim::Fill { triangles, .. } if !triangles.is_empty() => {
            triangles.iter().map(|t| t.to_vec()).collect()
        }
        Prim::Line(a, b) => vec![vec![*a, *b]],
        Prim::Polyline { points, closed } => {
            let mut lines = along(points);
            if let (true, Some(a), Some(b)) = (*closed, points.last(), points.first()) {
                lines.push(vec![*a, *b]);
            }
            lines
        }
        Prim::Circle { center, radius } => along(&prim_points_within(
            &Prim::Arc {
                center: *center,
                radius: *radius,
                start: 0.0,
                sweep: std::f64::consts::TAU,
            },
            FOLLOWED,
        )),
        Prim::Arc { .. } | Prim::Ellipse { .. } | Prim::Bezier { .. } => {
            along(&prim_points_within(&item.prim, FOLLOWED))
        }
        _ => {
            let b = seen_bounds(item);
            let corners = [
                b.min,
                DVec2::new(b.max.x, b.min.y),
                b.max,
                DVec2::new(b.min.x, b.max.y),
            ];
            vec![corners.to_vec()]
        }
    }
}

/// Whether two convex shapes (or lines) reach into each other: no side of either has them
/// apart.
fn meet(a: &[DVec2], b: &[DVec2]) -> bool {
    let sides = |p: &[DVec2]| -> Vec<DVec2> {
        p.iter()
            .zip(p.iter().cycle().skip(1))
            .map(|(p, q)| (*q - *p).perp().normalize_or_zero())
            .filter(|n| *n != DVec2::ZERO)
            .collect()
    };
    let reach = |p: &[DVec2], n: DVec2| {
        p.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |r, p| {
            (r.0.min(p.dot(n)), r.1.max(p.dot(n)))
        })
    };
    let apart = |n: DVec2| {
        let ((a0, a1), (b0, b1)) = (reach(a, n), reach(b, n));
        a1 <= b0 + OVERLAP || b1 <= a0 + OVERLAP
    };
    !sides(a).into_iter().chain(sides(b)).any(apart)
}

#[cfg(test)]
mod tests {
    use super::*;
    use drift_draft::page::Pen;

    fn item(prim: Prim, group: Option<&Group>) -> Item {
        Item {
            layer: "0".into(),
            pen: Pen::new(0.25),
            prim,
            clip: None,
            hatch: false,
            group: group.cloned(),
        }
    }

    fn line(a: (f64, f64), b: (f64, f64), group: Option<&Group>) -> Item {
        item(Prim::Line(a.into(), b.into()), group)
    }

    /// A filled square from `at`, `size` across.
    fn square(at: (f64, f64), size: f64, group: Option<&Group>) -> Item {
        let a = DVec2::from(at);
        let c = [(0.0, 0.0), (size, 0.0), (size, size), (0.0, size)].map(|p| a + DVec2::from(p));
        let fill = Prim::Fill {
            rings: vec![c.to_vec()],
            triangles: vec![[c[0], c[1], c[2]], [c[0], c[2], c[3]]],
            mask: false,
        };
        item(fill, group)
    }

    /// The runs, as names and places in `items`.
    fn named(items: &[Item]) -> Vec<(&str, Vec<usize>)> {
        let refs: Vec<&Item> = items.iter().collect();
        let place = |i: &Item| items.iter().position(|o| std::ptr::eq(o, i)).unwrap();
        runs(&refs)
            .into_iter()
            .map(|(g, its)| {
                let name = g.map_or("", Group::name);
                (name, its.into_iter().map(place).collect())
            })
            .collect()
    }

    #[test]
    fn a_drawing_without_groups_stays_as_it_is() {
        let items = [
            square((0.0, 0.0), 10.0, None),
            line((0.0, 0.0), (10.0, 0.0), None),
        ];
        assert_eq!(named(&items), [("", vec![0, 1])]);
    }

    /// Fills are drawn before curves: each desk's come together again, though the desks stand
    /// edge to edge, and loose lines stay one run.
    #[test]
    fn what_is_drawn_apart_comes_together() {
        let (a, b) = (Group::new("Desk"), Group::new("Desk"));
        let items = [
            square((0.0, 0.0), 10.0, Some(&a)),
            square((10.0, 0.0), 10.0, Some(&b)),
            line((50.0, 0.0), (60.0, 0.0), None),
            line((0.0, 0.0), (10.0, 0.0), Some(&a)),
            line((60.0, 0.0), (60.0, 10.0), None),
            line((10.0, 0.0), (10.0, 10.0), Some(&b)),
        ];
        assert_eq!(
            named(&items),
            [("Desk", vec![0, 3]), ("Desk", vec![1, 5]), ("", vec![2, 4])]
        );
    }

    /// A chair's lines are drawn over the table's top: they stay over it, and only those that
    /// are there leave the chair's group.
    #[test]
    fn what_would_be_hidden_stays_on_top() {
        let (chair, table) = (Group::new("Chair"), Group::new("Table"));
        let items = [
            square((-5.0, 0.0), 10.0, Some(&chair)),
            square((0.0, 0.0), 20.0, Some(&table)),
            line((-5.0, 0.0), (-5.0, 10.0), Some(&chair)),
            line((-5.0, 5.0), (5.0, 5.0), Some(&chair)),
            line((20.0, 0.0), (20.0, 20.0), Some(&table)),
        ];
        assert_eq!(
            named(&items),
            [
                ("Chair", vec![0, 2]),
                ("Table", vec![1, 4]),
                ("Chair", vec![3]),
            ]
        );
    }

    /// A group is lifted over what is drawn since when its next part can't go down to it.
    #[test]
    fn a_group_goes_up_when_the_rest_cannot_go_down() {
        let g = Group::new("G");
        let items = [
            line((0.0, 0.0), (1.0, 0.0), Some(&g)),
            square((10.0, 0.0), 10.0, None),
            line((12.0, 5.0), (15.0, 5.0), Some(&g)),
        ];
        assert_eq!(named(&items), [("", vec![1]), ("G", vec![0, 2])]);
    }

    /// Only what a fill is really over counts, not its box's corners.
    #[test]
    fn a_line_past_a_corner_is_not_under_the_fill() {
        let c = [(0.0, 0.0), (10.0, 0.0), (0.0, 10.0)].map(DVec2::from);
        let triangle = pieces(&item(
            Prim::Fill {
                rings: vec![c.to_vec()],
                triangles: vec![c],
                mask: false,
            },
            None,
        ));
        let meets = |a, b| meet(&triangle[0], &pieces(&line(a, b, None))[0]);
        assert!(!meets((8.0, 8.0), (9.0, 9.0)));
        assert!(meets((1.0, 1.0), (9.0, 9.0)));
        // Along its side, or inside it.
        assert!(!meets((0.0, 0.0), (10.0, 0.0)));
        assert!(meets((1.0, 1.0), (2.0, 1.0)));
    }

    /// Whatever is drawn, each thing is there once, and two of which one covers the other are
    /// in the order they were drawn in.
    #[test]
    fn nothing_changes_places_with_what_covers_it() {
        let mut seed = 7u64;
        let mut next = |n: u64| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            (seed >> 33) % n
        };
        for _ in 0..200 {
            let groups: Vec<Group> = (0..4).map(|k| Group::new(&format!("{k}"))).collect();
            let items: Vec<Item> = (0..40)
                .map(|_| {
                    let g = groups.get(next(5) as usize);
                    let at = (next(40) as f64, next(40) as f64);
                    if next(3) == 0 {
                        square(at, 1.0 + next(12) as f64, g)
                    } else {
                        let to = (at.0 + next(9) as f64, at.1 + 1.0 + next(9) as f64);
                        line(at, to, g)
                    }
                })
                .collect();
            let order: Vec<usize> = named(&items).into_iter().flat_map(|(_, its)| its).collect();
            let mut each = order.clone();
            each.sort_unstable();
            assert!(each.iter().copied().eq(0..items.len()));
            let is_fill = |k: usize| matches!(items[k].prim, Prim::Fill { .. });
            for (n, &later) in order.iter().enumerate() {
                for &earlier in &order[..n] {
                    if earlier > later && (is_fill(earlier) || is_fill(later)) {
                        let (a, b) = (pieces(&items[earlier]), pieces(&items[later]));
                        assert!(!a.iter().any(|a| b.iter().any(|b| meet(a, b))));
                    }
                }
            }
        }
    }

    /// A thousand and more filled copies on a big filled floor, all their fills first: each is
    /// one group.
    #[test]
    fn many_copies_are_a_group_each() {
        let groups: Vec<Group> = (0..1600).map(|_| Group::new("Chair")).collect();
        let at = |k: usize| ((k % 40) as f64 * 10.0, (k / 40) as f64 * 10.0);
        let mut items = vec![square((0.0, 0.0), 400.0, None)];
        items.extend((0..groups.len()).map(|k| square(at(k), 8.0, Some(&groups[k]))));
        for (k, g) in groups.iter().enumerate() {
            let (x, y) = at(k);
            items.push(line((x, y), (x + 8.0, y), Some(g)));
            items.push(line((x, y), (x + 8.0, y + 8.0), Some(g)));
        }
        let runs = named(&items);
        assert_eq!(runs.len(), 1601);
        assert!(runs[1..].iter().all(|(_, its)| its.len() == 3));
    }
}
