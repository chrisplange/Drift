//! A newer version of a block, from a file, in the place of the one a drawing has (#872).
//! The block stays the block it was, under its name: every copy keeps its place, turn, scale
//! and layer, and shows the new version. Types and the values copies have of their own are
//! matched by name, and what is measured on a copy's curves stays on those the new version
//! still has.
//!
//! It is worked out first and applied as it was worked out, so what is lost can be said
//! before anything changes.

use std::collections::BTreeMap;

use drift_core::{InstanceId, SheetAnnotation, VariableId};

use super::*;
use crate::parametric::{keep_to_limits, value_text};

/// What putting a file's block in a block's place comes to: see
/// [`Editor::plan_block_replacement`].
#[derive(Clone, Debug)]
pub struct BlockReplacement {
    pub id: BlockId,
    block: Block,
    patterns: Option<String>,
    /// The set each copy shows, for those that show another than they did.
    sets: BTreeMap<InstanceId, u32>,
    /// The drawing it was worked out on, as it then was.
    revision: u64,
    pub copies: usize,
    /// None of its curves is where the old version has one, so nothing says that its base
    /// point is the same: the copies may show it in another place.
    pub may_move: bool,
    /// What the drawing loses by it, in words.
    pub lost: Vec<String>,
}

fn shape_kind(s: &Shape) -> std::mem::Discriminant<Shape> {
    std::mem::discriminant(s)
}

/// Whether two curves are plainly one that was changed: a line made longer or shorter, or
/// turned about nothing but its length; a circle or arc about the same centre.
fn same_but_for_size(a: &Shape, b: &Shape) -> bool {
    let p = |a: DVec2, b: DVec2| a.distance(b) <= SAME;
    match (*a, *b) {
        (Shape::Line { a, b }, Shape::Line { a: c, b: d }) => {
            let along = |x: DVec2, y: DVec2| {
                let (x, y) = (x.normalize_or_zero(), y.normalize_or_zero());
                x.dot(y) > 0.0 && x.perp_dot(y).abs() <= SAME
            };
            (p(a, c) || p(b, d)) && along(b - a, d - c)
        }
        (Shape::Circle { center, .. }, Shape::Circle { center: c, .. })
        | (Shape::Arc { center, .. }, Shape::Arc { center: c, .. }) => p(center, c),
        _ => false,
    }
}

/// Which of `old`'s curves each of `new`'s is, by its lasting id: the same curve in the same
/// place, else (`lasting`: the file's block has ids of its own, and plainly descends from this
/// one) the one of the same id, else the only one it can be with another size. The rest are
/// new. A guess would leave a dimension measuring something else, so there is none. And
/// whether any curve is where `old` has it, by where it lies alone.
fn matched(old: &Block, new: &Block, lasting: bool) -> (Vec<Option<u32>>, bool) {
    // Curves by where they are, near enough: the same shape is in the same cell or the next.
    let cell = |s: &Shape| {
        let c = s.bounds().center();
        ((c.x * 1e3).round() as i64, (c.y * 1e3).round() as i64)
    };
    let mut at: BTreeMap<(i64, i64), Vec<usize>> = BTreeMap::new();
    for (k, item) in old.items.iter().enumerate() {
        at.entry(cell(&item.shape)).or_default().push(k);
    }
    let mut taken = vec![false; old.items.len()];
    let mut ids: Vec<Option<usize>> = vec![None; new.items.len()];
    for (k, item) in new.items.iter().enumerate() {
        let (x, y) = cell(&item.shape);
        let near = (-1..=1)
            .flat_map(|dx| (-1..=1).map(move |dy| (x + dx, y + dy)))
            .filter_map(|c| at.get(&c))
            .flatten();
        let mut same = near
            .copied()
            .filter(|o| !taken[*o] && same_shape(&old.items[*o].shape, &item.shape))
            .collect::<Vec<_>>();
        // (Of two on top of each other, the one of its own id.)
        same.sort_by_key(|o| (old.curve_id(*o) != new.curve_id(k), *o));
        if let Some(o) = same.first() {
            taken[*o] = true;
            ids[k] = Some(*o);
        }
    }
    let kept: Vec<(usize, usize)> = ids
        .iter()
        .enumerate()
        .filter_map(|(k, o)| Some((k, (*o)?)))
        .collect();
    let mut placed = !kept.is_empty();
    let descends = lasting
        && placed
        && old.is_parametric() == new.is_parametric()
        && kept
            .iter()
            .all(|(k, o)| new.curve_id(*k) == old.curve_id(*o));
    if descends {
        for (k, id) in ids.iter_mut().enumerate().filter(|(_, id)| id.is_none()) {
            if let Some(o) = old.curve_index(new.curve_id(k))
                && !taken[o]
                && shape_kind(&old.items[o].shape) == shape_kind(&new.items[k].shape)
            {
                taken[o] = true;
                *id = Some(o);
            }
        }
    }
    // (What is left over, one against the other: seldom many.)
    const MOST: usize = 2_000;
    let left: Vec<usize> = (0..new.items.len()).filter(|k| ids[*k].is_none()).collect();
    let free: Vec<usize> = (0..old.items.len()).filter(|o| !taken[*o]).collect();
    if left.len() <= MOST && free.len() <= MOST {
        let like = |k: usize, o: usize| same_but_for_size(&old.items[o].shape, &new.items[k].shape);
        for k in &left {
            let mut of = free.iter().filter(|o| like(*k, **o));
            if let (Some(o), None) = (of.next(), of.next())
                && left.iter().filter(|j| like(**j, *o)).count() == 1
            {
                ids[*k] = Some(*o);
                placed = true;
            }
        }
    }
    let ids = ids.into_iter().map(|o| o.map(|o| old.curve_id(o)));
    (ids.collect(), placed)
}

/// Turn `new`'s lines that are lines of `old` drawn the other way to run as those do, so what
/// is measured from an end of one stays there. (Not a parametric block's: its curves are its
/// sketch's.)
fn run_alike(old: &Block, new: &mut Block) {
    if new.is_parametric() {
        return;
    }
    let cell = |p: DVec2| ((p.x * 1e3).round() as i64, (p.y * 1e3).round() as i64);
    let mut starts: BTreeMap<(i64, i64), Vec<Shape>> = BTreeMap::new();
    for item in &old.items {
        if let Shape::Line { a, .. } = item.shape {
            starts.entry(cell(a)).or_default().push(item.shape);
        }
    }
    let has = |line: &Shape, a: DVec2| {
        let (x, y) = cell(a);
        (-1..=1)
            .flat_map(|dx| (-1..=1).map(move |dy| (x + dx, y + dy)))
            .filter_map(|c| starts.get(&c))
            .flatten()
            .any(|l| same_shape(l, line))
    };
    for item in &mut new.items {
        if let Shape::Line { a, b } = item.shape {
            let back = Shape::Line { a: b, b: a };
            if !has(&item.shape, a) && has(&back, b) {
                item.shape = back;
            }
        }
    }
}

/// How far `new`'s curves are to move to lie on `old`'s, where the base point was moved in one
/// of them (Set base point, or the drawing's origin in a DWG): most of the curves are the same
/// but all as far off, and none says otherwise by being where it was. Else nothing: curves
/// moved inside an outline that stays aren't the block moved.
fn off_by(old: &Block, new: &Block) -> DVec2 {
    /// Curves looked at, the fewest that must agree, and how many ways are counted in full.
    const SAMPLE: usize = 64;
    const FEWEST: usize = 3;
    const WAYS: usize = 8;
    let every = new.items.len().div_ceil(SAMPLE).max(1);
    let looked: Vec<Shape> = new.items.iter().step_by(every).map(|i| i.shape).collect();
    let mut votes: BTreeMap<(i64, i64), (usize, DVec2)> = BTreeMap::new();
    for shape in &looked {
        let (kind, b) = (shape_kind(shape), shape.bounds());
        let mut said = BTreeSet::new();
        for was in old.items.iter().filter(|i| shape_kind(&i.shape) == kind) {
            let to = was.shape.bounds().min - b.min;
            let key = ((to.x * 1e3).round() as i64, (to.y * 1e3).round() as i64);
            let moved = Instance::new(BlockId(0), to).apply_shape(shape);
            if same_shape(&moved, &was.shape) && said.insert(key) {
                votes.entry(key).or_insert((0, to)).0 += 1;
            }
        }
    }
    let lands = |to: DVec2| -> Vec<bool> {
        looked
            .iter()
            .map(|shape| {
                let moved = Instance::new(BlockId(0), to).apply_shape(shape);
                old.items.iter().any(|i| same_shape(&moved, &i.shape))
            })
            .collect()
    };
    let here = lands(DVec2::ZERO);
    if here.iter().all(|h| *h) {
        return DVec2::ZERO;
    }
    // (Counted again without the cells: noise can split one way between two of them.)
    let mut ways: Vec<(usize, DVec2)> = votes.into_values().collect();
    ways.sort_by_key(|w| std::cmp::Reverse(w.0));
    let mut best: Option<(usize, DVec2)> = None;
    let mut tied = false;
    for (_, to) in ways.into_iter().take(WAYS) {
        let there = lands(to);
        let n = there.iter().filter(|t| **t).count();
        // (What is where it was must be there too, as in a grid moved by a step of it.)
        if here.iter().zip(&there).any(|(here, there)| *here && !there) {
            continue;
        }
        match best {
            Some((_, b)) if b.distance(to) <= 2.0 * SAME => {}
            Some((m, _)) if n < m => {}
            Some((m, _)) if n == m => tied = true,
            _ => (best, tied) = (Some((n, to)), false),
        }
    }
    let still = here.iter().filter(|h| **h).count();
    match best {
        Some((n, to)) if !tied && n > still && n >= FEWEST && 2 * n >= looked.len() => to,
        _ => DVec2::ZERO,
    }
}

/// The variables of `old`'s sketch that `new`'s has under the same name and of the same kind.
fn same_variables(old: &Document, new: &Document) -> BTreeMap<VariableId, VariableId> {
    old.variables()
        .filter_map(|(id, v)| {
            let (there, _) = new
                .variables()
                .find(|(_, w)| w.name == v.name && w.kind == v.kind)?;
            Some((id, there))
        })
        .collect()
}

/// Those of a copy's own values (`asked`, each with its name) that `block` allows on top of
/// its type's (`under`), and the names of the rest. All together, for one may say what another
/// is worked out from; else as many as can be, one after another.
fn allowed(
    block: &Block,
    sketch: &Document,
    under: &BTreeMap<VariableId, String>,
    mut asked: Vec<(String, VariableId, String)>,
) -> (BTreeMap<VariableId, String>, Vec<String>) {
    let fits = |own: &BTreeMap<VariableId, String>| {
        let mut all = under.clone();
        all.extend(own.iter().map(|(v, e)| (*v, e.clone())));
        keep_to_limits(block, sketch, &all, under).is_ok()
    };
    let every = asked.iter().map(|(_, v, e)| (*v, e.clone())).collect();
    if fits(&every) {
        return (every, Vec::new());
    }
    let mut kept = BTreeMap::new();
    loop {
        let before = asked.len();
        asked.retain(|(_, v, e)| {
            let mut with = kept.clone();
            with.insert(*v, e.clone());
            let fits = fits(&with);
            if fits {
                kept = with;
            }
            !fits
        });
        if asked.len() == before {
            return (kept, asked.into_iter().map(|(name, ..)| name).collect());
        }
    }
}

/// "a", "b" and "c".
fn quoted(names: &BTreeSet<String>) -> String {
    let names: Vec<String> = names
        .iter()
        .map(|n| format!("\u{201c}{n}\u{201d}"))
        .collect();
    match names.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => names.concat(),
    }
}

/// Give `block`'s sets the ids `old` has for what they are now: a type the one of its name, a
/// copy's own values the set they were (`now`: the set each of `old`'s became). The rest get
/// ids `old` has nothing under, so an id never means one thing before and another after.
/// Returns `now` in the ids given.
fn keep_set_ids(old: &Block, block: &mut Block, mut now: BTreeMap<u32, u32>) -> BTreeMap<u32, u32> {
    let mut ids: BTreeMap<u32, u32> = block
        .types()
        .into_iter()
        .filter_map(|(id, t)| Some((id, old.type_named(&t.name)?)))
        .collect();
    let mut given: BTreeSet<u32> = ids.values().copied().collect();
    for (was, to) in &now {
        let own = *was != AS_DRAWN && *to != AS_DRAWN;
        if own && !ids.contains_key(to) && given.insert(*was) {
            ids.insert(*to, *was);
        }
    }
    let mut next = old.free_set_id().max(block.free_set_id());
    for id in block.sets.keys() {
        ids.entry(*id).or_insert_with(|| {
            next += 1;
            next - 1
        });
    }
    let sets = std::mem::take(&mut block.sets);
    block.sets = sets
        .into_iter()
        .map(|(id, mut s)| {
            s.base = s.base.and_then(|b| ids.get(&b).copied());
            (ids[&id], s)
        })
        .collect();
    for to in now.values_mut() {
        *to = ids.get(to).copied().unwrap_or(AS_DRAWN);
    }
    now
}

/// What is measured in a drawing: its dimensions and measurements, and those on its sheets.
fn measured(doc: &Document) -> usize {
    let on_sheets = doc
        .sheets()
        .flat_map(|(_, s)| s.annotations.values())
        .filter(|a| matches!(a, SheetAnnotation::Dimension { .. }))
        .count();
    doc.constraint_count() + doc.measurements().count() + on_sheets
}

impl BlockFile {
    /// Which of the file's blocks is a newer version of `block`: the one of its name (what
    /// the drawing added to it, `Name (2)`, apart), else the first (the file's only block, or
    /// the whole drawing).
    pub fn version_of(&self, block: &Block) -> usize {
        let name = block.name.trim();
        let plain = name
            .rsplit_once(" (")
            .filter(|(_, n)| {
                n.strip_suffix(')')
                    .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
            })
            .map_or(name, |(plain, _)| plain);
        // (The whole drawing goes by the file's name, which says nothing of what it is.)
        let held = usize::from(self.whole);
        let of = |name: &str| {
            self.blocks
                .iter()
                .skip(held)
                .position(|b| b.block.name.trim().eq_ignore_ascii_case(name))
                .map(|k| k + held)
        };
        of(name).or_else(|| of(plain)).unwrap_or(0)
    }
}

impl Editor {
    /// Work out what putting `file` in the place of block `id` does, changing nothing. An
    /// error says why it can't be.
    pub fn plan_block_replacement(
        &self,
        id: BlockId,
        file: &FileBlock,
    ) -> Result<BlockReplacement, String> {
        if self.block_edit.is_some() {
            return Err("finish editing the block first".into());
        }
        let old = self.doc.block(id).ok_or("that block is gone")?;
        let mut block = in_units(&file.block, self.doc.units());
        let patterns = self.bring_patterns(&mut block, &file.patterns);
        block.name.clone_from(&old.name);
        block.profile = old.profile;
        let by = off_by(old, &block);
        if by != DVec2::ZERO {
            crate::blocks::shift_block(&mut block, by);
        }
        run_alike(old, &mut block);
        let (ids, placed) = matched(old, &block, file.lasting_ids);
        block.set_curve_ids(old, &ids);
        let shown = if block.sets.contains_key(&file.set) {
            file.set
        } else {
            AS_DRAWN
        };
        let copies: Vec<(InstanceId, u32)> = self
            .doc
            .instances()
            .filter(|(_, i)| i.block == id)
            .map(|(c, i)| (c, i.set))
            .collect();

        let mut lost = Vec::new();
        let sets = self.carry_sets(old, &mut block, &copies, shown, &mut lost);

        // What is measured on curves that are gone goes with them, as the drawing has it.
        let mut plan = BlockReplacement {
            id,
            block,
            patterns,
            sets,
            revision: self.doc.revision(),
            copies: copies.len(),
            may_move: !placed && !copies.is_empty(),
            lost: Vec::new(),
        };
        if !self.doc.block_refs_in_use().is_empty() {
            let mut after = self.doc.clone();
            let before = measured(&after);
            after.begin();
            plan.write(&mut after);
            let gone = before.saturating_sub(measured(&after));
            after.rollback();
            if gone > 0 {
                lost.push(format!(
                    "{gone} dimension{} on curves it doesn't have",
                    if gone == 1 { "" } else { "s" }
                ));
            }
        }
        plan.lost = lost;
        Ok(plan)
    }

    /// Give `block` (the new version) the sets the copies of `old` show: a type by its name;
    /// values by their variables' names, where they can still be. What can't be is `lost`.
    /// Returns the set each copy shows now, where that is another.
    fn carry_sets(
        &self,
        old: &Block,
        block: &mut Block,
        copies: &[(InstanceId, u32)],
        shown: u32,
        lost: &mut Vec<String>,
    ) -> BTreeMap<InstanceId, u32> {
        let types: BTreeSet<String> = old
            .types()
            .into_iter()
            .filter(|(_, t)| block.type_named(&t.name).is_none())
            .map(|(_, t)| t.name.clone())
            .collect();
        if !types.is_empty() {
            let s = if types.len() == 1 { "" } else { "s" };
            lost.push(format!("Type{s} {}", quoted(&types)));
        }
        let mut now: BTreeMap<u32, u32> = BTreeMap::new();
        let mut values: BTreeSet<String> = BTreeSet::new();
        let mut undrawn = 0;
        let shows: BTreeSet<u32> = copies.iter().map(|(_, s)| *s).collect();
        for set in shows {
            let ty = old.type_of(set);
            let same = ty.and_then(|t| block.type_named(&old.sets[&t].name));
            // A copy of a type that is gone keeps that type's values as its own.
            let own = match same {
                Some(_) if ty == Some(set) => BTreeMap::new(),
                Some(_) => old
                    .sets
                    .get(&set)
                    .map(|s| s.values.clone())
                    .unwrap_or_default(),
                None => old.values_of(set),
            };
            // (As drawn stays as drawn, but for a block that was plain and now has types.)
            let base = same.or_else(|| {
                (!old.is_parametric())
                    .then_some(shown)
                    .filter(|s| *s != AS_DRAWN)
            });
            let to = match (&old.sketch, &block.sketch.clone()) {
                (Some(was), Some(is)) => {
                    let vars = same_variables(was, is);
                    let under = base
                        .map(|b| block.sets[&b].values.clone())
                        .unwrap_or_default();
                    let name = |v| was.variable(v).map_or_else(String::new, |x| x.name.clone());
                    let mut asked: Vec<(String, VariableId, String)> = Vec::new();
                    for (v, text) in own {
                        let there = vars.get(&v).copied();
                        match there.and_then(|t| Some((t, value_text(is, t, &text).ok()?))) {
                            // (What it has anyway is no value of its own.)
                            Some((t, (var, text)))
                                if *under.get(&t).unwrap_or(&var.expr) == text => {}
                            Some((t, (_, text))) => asked.push((name(v), t, text)),
                            None => {
                                values.insert(name(v));
                            }
                        }
                    }
                    let (kept, refused) = allowed(block, is, &under, asked);
                    values.extend(refused);
                    match self.set_for(block, is, base, kept) {
                        Ok(set) => set,
                        Err(_) => {
                            undrawn += copies.iter().filter(|(_, s)| *s == set).count();
                            base.unwrap_or(AS_DRAWN)
                        }
                    }
                }
                (Some(was), None) => {
                    values.extend(
                        own.keys()
                            .filter_map(|v| was.variable(*v))
                            .map(|v| v.name.clone()),
                    );
                    AS_DRAWN
                }
                _ => base.unwrap_or(AS_DRAWN),
            };
            now.insert(set, to);
        }
        if !values.is_empty() {
            lost.push(format!(
                "Copies' own values for {}: the new version has no such value, or doesn't \
                 allow it",
                quoted(&values)
            ));
        }
        if undrawn > 0 {
            let s = if undrawn == 1 { "y" } else { "ies" };
            lost.push(format!(
                "The values of {undrawn} cop{s}, which it can't be drawn with"
            ));
        }
        if old.is_parametric() && !block.is_parametric() {
            lost.push("Its relations, dimensions and variables: the new version is plain".into());
        }
        // (The file's block brings no set but its types, and what its own copy showed.)
        let used: BTreeSet<u32> = now.values().copied().collect();
        block
            .sets
            .retain(|set, s| s.is_type() || used.contains(set));
        let now = keep_set_ids(old, block, now);
        copies
            .iter()
            .filter_map(|(c, was)| Some((*c, *now.get(was)?)).filter(|(_, to)| to != was))
            .collect()
    }

    /// Put a file's block in a block's place, as `plan` has it (one undo step). Refused when
    /// the drawing has changed since. Returns whether anything did change.
    pub fn replace_block_from_file(&mut self, plan: &BlockReplacement) -> Result<bool, String> {
        if self.doc.revision() != plan.revision || self.block_edit.is_some() {
            return Err("the drawing has changed since the file was read".into());
        }
        let same = plan.patterns.is_none()
            && plan.sets.is_empty()
            && self.doc.block(plan.id) == Some(&plan.block);
        if same {
            return Ok(false);
        }
        self.doc.begin();
        plan.write(&mut self.doc);
        if !self.commit("Replace block from file") {
            let why = self.out.notice.take();
            return Err(why.unwrap_or_else(|| "the block could not be replaced".into()));
        }
        Ok(true)
    }
}

impl BlockReplacement {
    /// Make the change in `doc` (inside the caller's transaction).
    fn write(&self, doc: &mut Document) {
        if let Some(patterns) = &self.patterns {
            doc.set_custom_patterns(patterns.clone());
        }
        // Dimensions on a copy are let go as soon as it doesn't show their curve. So until each
        // copy has its new set, the block shows that under the old one too.
        let old_sets: BTreeSet<(u32, u32)> = self
            .sets
            .iter()
            .filter_map(|(c, to)| Some((doc.instance(*c)?.set, *to)))
            .collect();
        let mut between = self.block.clone();
        for (was, to) in old_sets {
            let (items, fills) = self.block.drawn(to);
            let (items, fills) = (items.to_vec(), fills.to_vec());
            if was == AS_DRAWN {
                (between.items, between.fills) = (items, fills);
            } else {
                let set = between.sets.entry(was).or_default();
                (set.items, set.fills) = (items, fills);
            }
        }
        doc.set_block(self.id, between);
        for (copy, set) in &self.sets {
            if let Some(i) = doc.instance(*copy).copied() {
                let _ = doc.set_instance(*copy, Instance { set: *set, ..i });
            }
        }
        doc.set_block(self.id, self.block.clone());
    }
}
