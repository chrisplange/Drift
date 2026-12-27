//! Grid lines: centre lines with a name in a bubble ([`Annotation::Grid`]). What the next one
//! is called, making lines into grid lines, and a whole grid at once from its spacings.

use std::collections::BTreeSet;

use drift_core::{
    Annotation, AnnotationId, Constraint, DVec2, Document, EntityId, EntityKind, LineKind,
};

use crate::editor::{EditError, Editor};
use crate::labels::line_ends;

/// The most lines a grid made at once has each way.
pub const MOST: usize = 200;
/// How far a grid made at once runs past its outer lines (paper mm).
const OVERRUN_MM: f64 = 10.0;

/// Whether two lines run the same way, near enough to be of one lettered or numbered set.
fn same_way(a: DVec2, b: DVec2) -> bool {
    a.dot(b).abs() >= a.perp_dot(b).abs()
}

/// The name after `name`: a number one up (`9` → `10`, `A.9` → `A.10`), else a letter one on
/// (`A` → `B`, `Z` → `AA`), passing over I and O, which read as 1 and 0.
pub fn name_after(name: &str) -> String {
    let name = name.trim();
    let split = |of: fn(&char) -> bool| {
        let n: usize = name.chars().rev().take_while(of).map(char::len_utf8).sum();
        name.split_at(name.len() - n)
    };
    let (head, digits) = split(char::is_ascii_digit);
    if let Ok(n) = digits.parse::<u64>()
        && let Some(n) = n.checked_add(1)
    {
        return format!("{head}{n:0width$}", width = digits.len());
    }
    let (head, letters) = split(char::is_ascii_alphabetic);
    // (A word isn't a letter of a set.)
    if (1..=2).contains(&letters.len()) {
        return format!("{head}{}", letters_after(letters));
    }
    format!("{name} 2").trim_start().to_owned()
}

fn letters_after(letters: &str) -> String {
    let mut out: Vec<u8> = letters.bytes().collect();
    for i in (0..out.len()).rev() {
        let (first, last) = if out[i].is_ascii_lowercase() {
            (b'a', b'z')
        } else {
            (b'A', b'Z')
        };
        if out[i] != last {
            out[i] += 1;
            if matches!(out[i].to_ascii_uppercase(), b'I' | b'O') {
                out[i] += 1;
            }
            return out.into_iter().map(char::from).collect();
        }
        out[i] = first;
    }
    // Past the last letter: one more of them.
    out.insert(0, out[0]);
    out.into_iter().map(char::from).collect()
}

/// The name and the bubbles a new grid line along `dir` gets: the name after the last one
/// that runs its way, its bubbles where that one has them. The first line across a set of
/// letters starts numbers, and across numbers, letters.
pub fn next_grid(doc: &Document, dir: DVec2) -> (String, [bool; 2]) {
    let grids: Vec<(&str, [bool; 2], DVec2)> = doc
        .annotations()
        .filter_map(|(_, a)| match a {
            Annotation::Grid {
                line, name, heads, ..
            } => {
                let (a, b) = line_ends(doc, *line)?;
                Some((name.trim(), *heads, b - a))
            }
            _ => None,
        })
        .collect();
    // (Drawn the other way, its ends are the other way round.)
    let along = |heads: [bool; 2], d: DVec2| {
        if d.dot(dir) < 0.0 {
            [heads[1], heads[0]]
        } else {
            heads
        }
    };
    let last = grids.iter().rev().find(|(_, _, d)| same_way(*d, dir));
    let heads = last.map_or([false, true], |(_, h, d)| along(*h, *d));
    let name = match (last, grids.last()) {
        (Some((name, ..)), _) if !name.is_empty() => name_after(name),
        (None, Some((other, ..))) if !other.ends_with(|c: char| c.is_ascii_digit()) => "1".into(),
        _ => "A".into(),
    };
    (name, heads)
}

/// Whether what is picked (`curves`, with the annotations `notes`) is grid lines and nothing
/// else.
pub(crate) fn only_grids<'a>(
    doc: &Document,
    curves: &BTreeSet<EntityId>,
    notes: impl Iterator<Item = &'a Annotation>,
) -> bool {
    let mut lines = BTreeSet::new();
    for a in notes {
        let Annotation::Grid { line, .. } = a else {
            return false;
        };
        lines.insert(*line);
    }
    let point = |c: &EntityId| doc.get(*c).is_some_and(|e| e.kind.is_point());
    !lines.is_empty() && curves.iter().all(|c| lines.contains(c) || point(c))
}

/// A grid to make at once.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GridSystem {
    /// Where its first two lines cross.
    pub at: DVec2,
    /// The spaces between the lines standing side by side, left to right.
    pub across: Vec<f64>,
    /// The spaces between the lines one over another, going up.
    pub up: Vec<f64>,
    /// What the leftmost and the lowest line are called.
    pub first: [String; 2],
}

/// The spaces in `text`: lengths with commas between them, one repeated as `3 @ 6000`. Each
/// length is worked out by `length`; the error says what is wrong with the first that isn't one.
pub fn parse_spaces(
    text: &str,
    length: impl Fn(&str) -> Result<f64, String>,
) -> Result<Vec<f64>, String> {
    let mut out: Vec<f64> = Vec::new();
    for part in text.split([',', ';']).map(str::trim) {
        if part.is_empty() {
            continue;
        }
        let (times, each) = match part.split_once('@') {
            Some((n, each)) => {
                let n = n.trim().parse::<usize>().ok().filter(|n| *n > 0);
                (n.ok_or(format!("\"{part}\": how many?"))?, each.trim())
            }
            None => (1, part),
        };
        let mm = length(each)?;
        if !(mm.is_finite() && mm > 0.0) {
            return Err(format!("\"{each}\" isn't a space"));
        }
        // (One line more than there are spaces.)
        if times >= MOST || out.len() + times >= MOST {
            return Err(format!("More than {MOST} lines"));
        }
        out.extend(std::iter::repeat_n(mm, times));
    }
    if out.is_empty() {
        return Err("Type at least one space".into());
    }
    Ok(out)
}

impl Editor {
    /// The line of a grid line's name (none for other annotations).
    pub fn grid_line(&self, id: AnnotationId) -> Option<EntityId> {
        match self.doc.annotation(id)? {
            Annotation::Grid { line, .. } => Some(*line),
            _ => None,
        }
    }

    /// Name copies of grid lines on from the last of their set, in the order given (inside
    /// the open transaction).
    pub(crate) fn name_grids_on(&mut self, copies: &[AnnotationId]) {
        // Unnamed first, so none of them counts as the last.
        let copies: Vec<(AnnotationId, Annotation)> = copies
            .iter()
            .filter_map(|id| Some((*id, self.doc.annotation(*id)?.clone())))
            .filter(|(_, a)| matches!(a, Annotation::Grid { .. }))
            .collect();
        for (id, _) in &copies {
            self.doc.remove_annotation(*id);
        }
        for (id, mut a) in copies {
            if let Annotation::Grid { line, name, .. } = &mut a
                && let Some((p, q)) = line_ends(&self.doc, *line)
            {
                *name = next_grid(&self.doc, q - p).0;
            }
            let _ = self.doc.insert_annotation(id, a);
        }
    }

    /// Pick the line of the grid line whose name `id` is along with it, or let go of it: the
    /// two are moved, copied and turned as one. (Not a line that can't be picked.)
    pub fn pick_grid_line(&mut self, id: AnnotationId, on: bool) {
        let Some(line) = self.grid_line(id) else {
            return;
        };
        if !on {
            self.selection.remove(&line);
        } else if self.can_stay_picked(line) {
            let was = self.selection.clone();
            self.selection.insert(line);
            // (By its name: the line itself wasn't clicked.)
            self.note_several(&was);
        }
    }

    /// A grid line cut in two, `rest` its far piece: each keeps the bubble at its own outer
    /// end, and there is none at the cut (inside the open transaction).
    pub(crate) fn share_grid(&mut self, line: EntityId, rest: EntityId) {
        let Some((
            id,
            Annotation::Grid {
                name, heads, shift, ..
            },
        )) = self
            .doc
            .grid_of(line)
            .and_then(|id| Some((id, self.doc.annotation(id)?.clone())))
        else {
            return;
        };
        let piece = |line, heads: [bool; 2]| Annotation::Grid {
            line,
            name: name.clone(),
            heads,
            shift: [0, 1].map(|k| if heads[k] { shift[k] } else { 0.0 }),
        };
        let r = drift_core::AnnotationRef::Annotation;
        if heads[1]
            && let Ok(far) = self.doc.add_annotation(piece(rest, [false, true]))
        {
            self.doc.set_shown(r(far), self.doc.shown(r(id)));
            self.doc
                .set_style_override(r(far), self.doc.style_override(r(id)));
            let of = drift_core::ViewThing::Mark;
            self.doc.carry_thing(of(r(id)), &[of(r(far))]);
        }
        if heads[0] || !heads[1] {
            let _ = self.doc.set_annotation(id, piece(line, [heads[0], false]));
        } else {
            self.doc.remove_annotation(id);
        }
    }

    /// The lines picked that could be made grid lines: not walls', and not grid lines yet.
    /// None when more are picked than a grid has.
    pub fn lines_for_grid(&self) -> Vec<EntityId> {
        if self.selection.is_empty() || self.selection.len() > MOST {
            return Vec::new();
        }
        let walls = self.doc.wall_owners();
        self.selection
            .iter()
            .copied()
            .filter(|id| {
                self.doc
                    .get(*id)
                    .is_some_and(|e| matches!(e.kind, EntityKind::Line { .. }))
                    && walls.get(*id).is_none()
                    && self.doc.grid_of(*id).is_none()
            })
            .collect()
    }

    /// Make `lines` grid lines, as one undo step: centre lines, named on from the last of
    /// their set, left to right and going up. Returns their names' annotations.
    pub fn make_grid_lines(&mut self, lines: &[EntityId]) -> Vec<AnnotationId> {
        let mut lines: Vec<(EntityId, DVec2, DVec2)> = lines
            .iter()
            .filter_map(|id| line_ends(&self.doc, *id).map(|(a, b)| (*id, a, b)))
            .collect();
        // Those standing side by side, then those one over another.
        let upright = |a: DVec2, b: DVec2| (b - a).y.abs() > (b - a).x.abs();
        lines.sort_by(|(_, a, b), (_, c, d)| {
            let (p, q) = ((*a + *b) * 0.5, (*c + *d) * 0.5);
            let (u, w) = (upright(*a, *b), upright(*c, *d));
            w.cmp(&u).then(if u && w {
                p.x.total_cmp(&q.x)
            } else {
                p.y.total_cmp(&q.y)
            })
        });
        if lines.is_empty() {
            return Vec::new();
        }
        self.doc.begin();
        let mut made = Vec::new();
        for (line, a, b) in &lines {
            let (name, heads) = next_grid(&self.doc, *b - *a);
            self.doc.set_style(*line, LineKind::Center);
            made.extend(self.doc.add_annotation(Annotation::Grid {
                line: *line,
                name,
                heads,
                shift: [0.0; 2],
            }));
        }
        self.commit(if lines.len() == 1 {
            "Make grid line"
        } else {
            "Make grid lines"
        });
        made
    }

    /// Draw a grid line from `a` to `b` inside the open transaction, level or upright by a
    /// relation if it is exactly (and relations are made by themselves).
    fn add_grid_line(&mut self, a: DVec2, b: DVec2) -> Option<EntityId> {
        let (p, q) = (self.doc.add_point(a), self.doc.add_point(b));
        let line = self.doc.add_line(p, q).ok()?;
        self.doc.set_style(line, LineKind::Center);
        if self.prefs.auto_relations {
            let relation = if a.y == b.y {
                Some(Constraint::Horizontal { line })
            } else if a.x == b.x {
                Some(Constraint::Vertical { line })
            } else {
                None
            };
            if let Some(c) = relation {
                let _ = self.doc.add_constraint(c);
            }
        }
        Some(line)
    }

    /// Draw a grid line from `a` to `b`, named on from the last of its set, as one undo step.
    pub fn draw_grid_line(&mut self, a: DVec2, b: DVec2) -> Option<AnnotationId> {
        if a == b {
            return None;
        }
        let (name, heads) = next_grid(&self.doc, b - a);
        self.doc.begin();
        let grid = self.add_grid_line(a, b).and_then(|line| {
            self.doc
                .add_annotation(Annotation::Grid {
                    line,
                    name,
                    heads,
                    shift: [0.0; 2],
                })
                .ok()
        });
        if grid.is_none() {
            self.doc.rollback();
            self.sync();
            return None;
        }
        self.commit("Grid line").then_some(grid).flatten()
    }

    /// Draw a whole grid as one undo step: its upright lines with a bubble at the top, its
    /// level ones with a bubble at the left.
    pub fn draw_grid_system(&mut self, g: &GridSystem) -> Result<Vec<AnnotationId>, EditError> {
        let fits = |s: &[f64]| {
            !s.is_empty() && s.len() < MOST && s.iter().all(|d| d.is_finite() && *d > 0.0)
        };
        if !(fits(&g.across) && fits(&g.up) && g.at.is_finite()) {
            return Err(EditError::Invalid(
                "type at least one space each way".into(),
            ));
        }
        let stations = |spaces: &[f64], from: f64| {
            let mut at = from;
            let mut out = vec![at];
            out.extend(spaces.iter().map(|d| {
                at += d;
                at
            }));
            out
        };
        let (xs, ys) = (stations(&g.across, g.at.x), stations(&g.up, g.at.y));
        let over = OVERRUN_MM * self.doc.draft_style().scale;
        let (left, right) = (xs[0] - over, xs[xs.len() - 1] + over);
        let (low, high) = (ys[0] - over, ys[ys.len() - 1] + over);
        let upright = xs
            .iter()
            .map(|x| (DVec2::new(*x, low), DVec2::new(*x, high), [false, true], 0));
        let level = ys.iter().map(|y| {
            (
                DVec2::new(left, *y),
                DVec2::new(right, *y),
                [true, false],
                1,
            )
        });
        // (Spaces that are each a number can still add up to none.)
        if [left, right, low, high]
            .iter()
            .any(|v| v.is_nan() || v.abs() > drift_core::bounds::FAR_MM)
        {
            return Err(EditError::Invalid("the grid can't be drawn there".into()));
        }
        let mut names = g.first.clone();
        self.doc.begin();
        let mut made = Vec::new();
        for (a, b, heads, set) in upright.chain(level) {
            let name = names[set].trim().to_owned();
            names[set] = name_after(&name);
            let grid = self.add_grid_line(a, b).and_then(|line| {
                self.doc
                    .add_annotation(Annotation::Grid {
                        line,
                        name,
                        heads,
                        shift: [0.0; 2],
                    })
                    .ok()
            });
            made.extend(grid);
        }
        if made.len() != xs.len() + ys.len() {
            self.doc.rollback();
            self.sync();
            return Err(EditError::Invalid("the grid can't be drawn there".into()));
        }
        if self.commit("Grid system") {
            Ok(made)
        } else {
            Err(EditError::Conflict)
        }
    }
}

#[cfg(test)]
mod tests {
    use drift_core::AnnotationRef;

    use super::*;

    const V: fn(f64, f64) -> DVec2 = DVec2::new;

    fn names(ed: &Editor) -> Vec<String> {
        ed.doc
            .annotations()
            .filter_map(|(_, a)| match a {
                Annotation::Grid { name, .. } => Some(name.clone()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn names_go_on_and_pass_over_i_and_o() {
        for (from, to) in [
            ("A", "B"),
            ("H", "J"),
            ("N", "P"),
            ("Z", "AA"),
            ("AZ", "BA"),
            ("ZZ", "AAA"),
            ("a", "b"),
            ("1", "2"),
            ("9", "10"),
            ("09", "10"),
            ("A.9", "A.10"),
            ("X-B", "X-C"),
            ("Core", "Core 2"),
            ("Ä", "Ä 2"),
        ] {
            assert_eq!(name_after(from), to, "after {from}");
        }
        // A number too big to count on isn't one.
        assert_eq!(name_after("99999999999999999999"), "99999999999999999999 2");
    }

    #[test]
    fn a_line_across_a_set_starts_the_other_one() {
        let mut ed = Editor::default();
        ed.draw_grid_line(V(0.0, 0.0), V(0.0, 100.0)).unwrap();
        ed.draw_grid_line(V(50.0, 0.0), V(50.0, 100.0)).unwrap();
        ed.draw_grid_line(V(-10.0, 10.0), V(90.0, 10.0)).unwrap();
        ed.draw_grid_line(V(-10.0, 60.0), V(90.0, 60.0)).unwrap();
        ed.draw_grid_line(V(90.0, 0.0), V(90.0, 100.0)).unwrap();
        assert_eq!(names(&ed), ["A", "B", "1", "2", "C"]);
        // Drawn downwards, its bubble is still at the top.
        let id = ed.draw_grid_line(V(95.0, 100.0), V(95.0, 0.0)).unwrap();
        assert!(matches!(
            ed.doc.annotation(id),
            Some(Annotation::Grid {
                heads: [true, false],
                ..
            })
        ));
    }

    #[test]
    fn deleting_either_part_of_a_grid_line_deletes_it() {
        let mut ed = Editor::default();
        let grid = ed.draw_grid_line(V(0.0, 0.0), V(0.0, 100.0)).unwrap();
        let line = ed.grid_line(grid).unwrap();
        // By its line.
        ed.selection = [line].into();
        ed.delete_selection();
        assert_eq!((names(&ed).len(), ed.doc.iter().count()), (0, 0));
        ed.undo();
        assert_eq!(names(&ed), ["A"]);
        // By its bubble.
        ed.selection.clear();
        ed.selected_annotation = Some(grid);
        ed.delete_selection();
        assert_eq!((names(&ed).len(), ed.doc.iter().count()), (0, 0));
        ed.undo();
        assert_eq!((names(&ed).len(), ed.doc.iter().count()), (1, 3));
    }

    #[test]
    fn copies_of_grid_lines_alone_are_named_on() {
        let mut ed = Editor::default();
        let a = ed.draw_grid_line(V(0.0, 0.0), V(0.0, 100.0)).unwrap();
        let line = ed.grid_line(a).unwrap();
        ed.selection = [line].into();
        ed.selected_annotation = None;
        let riders = ed.riders();
        ed.linear_array_with(&[line], &[], &riders, 3, V(60.0, 0.0))
            .unwrap();
        assert_eq!(names(&ed), ["A", "B", "C"]);
        // Duplicated by its bubble alone: a line of its own.
        ed.selection.clear();
        ed.selected_annotation = Some(a);
        let lines = |ed: &Editor| {
            let line =
                |(_, e): &(_, &drift_core::Entity)| matches!(e.kind, EntityKind::Line { .. });
            ed.doc.iter().filter(line).count()
        };
        assert!(ed.duplicate_selection() > 0);
        assert_eq!(names(&ed), ["A", "B", "C", "D"]);
        assert_eq!(lines(&ed), 4);
        // With something else, it is a copy of the plan: the same names.
        ed.doc.begin();
        let (p, q) = (
            ed.doc.add_point(V(5.0, 5.0)),
            ed.doc.add_point(V(30.0, 5.0)),
        );
        let wall = ed.doc.add_line(p, q).unwrap();
        ed.commit("Line");
        ed.annotation_picks.clear();
        ed.selected_annotation = None;
        ed.selection = [line, wall].into();
        ed.duplicate_selection();
        assert_eq!(names(&ed), ["A", "B", "C", "D", "A"]);
    }

    #[test]
    fn a_mirrored_grid_line_keeps_its_elbow_on_the_same_side_of_the_drawing() {
        let mut ed = Editor::default();
        let id = ed.draw_grid_line(V(10.0, 0.0), V(10.0, 100.0)).unwrap();
        let line = ed.grid_line(id).unwrap();
        let Some(Annotation::Grid { name, heads, .. }) = ed.doc.annotation(id).cloned() else {
            panic!("a grid line");
        };
        ed.doc.begin();
        ed.doc
            .set_annotation(
                id,
                Annotation::Grid {
                    line,
                    name,
                    heads,
                    shift: [0.0, 4.0],
                },
            )
            .unwrap();
        ed.commit("Shift");
        ed.selection = [line].into();
        ed.selected_annotation = None;
        let riders = ed.riders();
        let mirror = |p: DVec2| V(-p.x, p.y);
        let mapped = riders.notes[0].1.mapped(&mirror);
        assert!(
            matches!(mapped, Annotation::Grid { shift, .. } if shift == [0.0, -4.0]),
            "{mapped:?}"
        );
    }

    #[test]
    fn drawn_lines_become_grid_lines_left_to_right() {
        let mut ed = Editor::default();
        ed.doc.begin();
        let mut lines = Vec::new();
        for x in [80.0, 0.0, 40.0] {
            let (p, q) = (ed.doc.add_point(V(x, 0.0)), ed.doc.add_point(V(x, 100.0)));
            lines.push(ed.doc.add_line(p, q).unwrap());
        }
        ed.commit("Lines");
        ed.selection = lines.iter().copied().collect();
        assert_eq!(ed.lines_for_grid().len(), 3);
        ed.make_grid_lines(&lines);
        assert!(ed.lines_for_grid().is_empty());
        let name = |line| match ed.doc.annotation(ed.doc.grid_of(line).unwrap()) {
            Some(Annotation::Grid { name, .. }) => name.clone(),
            _ => panic!("a grid line"),
        };
        assert_eq!([lines[0], lines[1], lines[2]].map(name), ["C", "A", "B"]);
        assert!(
            lines
                .iter()
                .all(|l| ed.doc.get(*l).unwrap().style == LineKind::Center)
        );
        ed.undo();
        assert!(names(&ed).is_empty(), "one undo step");
    }

    #[test]
    fn a_grid_system_is_one_undo_step() {
        let mut ed = Editor::default();
        let plain = |t: &str| t.parse::<f64>().map_err(|e| e.to_string());
        let g = GridSystem {
            at: V(100.0, 50.0),
            across: parse_spaces("2 @ 6000, 4500", plain).unwrap(),
            up: parse_spaces("5000", plain).unwrap(),
            first: ["1".into(), "A".into()],
        };
        assert_eq!(g.across, [6000.0, 6000.0, 4500.0]);
        let made = ed.draw_grid_system(&g).unwrap();
        assert_eq!(names(&ed), ["1", "2", "3", "4", "A", "B"]);
        let ends = |id| line_ends(&ed.doc, ed.grid_line(id).unwrap()).unwrap();
        let over = OVERRUN_MM * ed.doc.draft_style().scale;
        assert_eq!(
            ends(made[3]),
            (V(16600.0, 50.0 - over), V(16600.0, 5050.0 + over))
        );
        assert_eq!(
            ends(made[5]),
            (V(100.0 - over, 5050.0), V(16600.0 + over, 5050.0))
        );
        ed.undo();
        assert!(ed.doc.is_empty() && names(&ed).is_empty());
        let far = GridSystem {
            across: vec![1e308, 1e308],
            ..g
        };
        assert!(ed.draw_grid_system(&far).is_err() && ed.doc.is_empty());
        for bad in ["", "0", "-5", "0 @ 6000", "x @ 6000", "200 @ 10", "abc"] {
            assert!(parse_spaces(bad, plain).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn a_cut_grid_line_keeps_its_bubbles_at_its_outer_ends() {
        let mut ed = Editor::default();
        let id = ed.draw_grid_line(V(0.0, 0.0), V(0.0, 100.0)).unwrap();
        let line = ed.grid_line(id).unwrap();
        ed.split_at(line, V(0.0, 40.0)).unwrap();
        let grids: Vec<_> = ed
            .doc
            .annotations()
            .filter_map(|(_, a)| match a {
                Annotation::Grid {
                    line, name, heads, ..
                } => Some((line_ends(&ed.doc, *line)?.1, name.as_str(), *heads)),
                _ => None,
            })
            .collect();
        assert_eq!(grids, [(V(0.0, 100.0), "A", [false, true])]);
        ed.undo();
        assert_eq!(ed.grid_line(id), Some(line));
    }

    #[test]
    fn a_grid_line_on_a_locked_layer_stays() {
        let mut ed = Editor::default();
        let id = ed.draw_grid_line(V(0.0, 0.0), V(0.0, 100.0)).unwrap();
        let line = ed.grid_line(id).unwrap();
        let layer = ed.doc.get(line).unwrap().layer;
        let mut locked = ed.doc.layer(layer).unwrap().clone();
        locked.locked = true;
        ed.update_layers(&[(layer, locked)], "Lock");
        ed.selected_annotation = Some(id);
        ed.pick_grid_line(id, true);
        assert!(ed.selection.is_empty(), "it can't be picked");
        assert!(ed.picked_locked_layer().is_some());
        ed.delete_selection();
        assert!(ed.doc.contains(line) && ed.doc.annotation(id).is_some());
        assert!(ed.out.notice.is_some());
    }

    #[test]
    fn a_line_that_becomes_an_arc_is_no_grid_line() {
        let mut ed = Editor::default();
        let id = ed.draw_grid_line(V(0.0, 0.0), V(0.0, 100.0)).unwrap();
        let line = ed.grid_line(id).unwrap();
        let Some(EntityKind::Line { a, b }) = ed.doc.get(line).map(|e| e.kind) else {
            panic!("a line");
        };
        ed.doc.begin();
        let center = ed.doc.add_point(V(50.0, 50.0));
        let arc = EntityKind::Arc {
            center,
            start: a,
            end: b,
        };
        ed.doc.set_entity_kind(line, arc).unwrap();
        ed.doc.commit("Arc");
        assert!(ed.doc.annotation(id).is_none());
        assert!(!ed.doc.annotation_ref_exists(AnnotationRef::Annotation(id)));
    }
}
