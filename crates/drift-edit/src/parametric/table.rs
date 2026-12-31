//! A block's types as a table (#607 slice 2, #610): a row a type, a column a value. What the
//! types table shows, the rows pasted into it from a spreadsheet, and the commands that work
//! on every copy of a type: pick them, or make them of another type.

use drift_core::SketchItem;

use super::*;

/// The most copies of a type outlined on the canvas.
const OUTLINED: usize = 2000;

/// A type, as a row of the table.
#[derive(Clone, Debug, PartialEq)]
pub struct TableRow {
    pub id: u32,
    pub name: String,
    /// Its value of each column, as written.
    pub cells: Vec<String>,
    /// Why it can't be drawn since the block was edited.
    pub failed: Option<String>,
    /// How many copies in the drawing are of it, and how many of those have values of their
    /// own on top.
    pub copies: usize,
    pub own: usize,
    /// How many sweeps are drawn with it.
    pub sweeps: usize,
}

/// A parametric block's types, as a table.
#[derive(Clone, Debug, PartialEq)]
pub struct TypeTable {
    pub block: String,
    /// The block's plain variables: a column each.
    pub columns: Vec<(VariableId, String)>,
    /// Those of the columns that are yes/no values (#820): a cell is `Yes` or `No`, a box
    /// to tick, and has no limits.
    pub yes_no: BTreeSet<VariableId>,
    pub rows: Vec<TableRow>,
    /// How many copies are of no type.
    pub untyped: usize,
}

/// What pasting rows into the table did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pasted {
    pub added: usize,
    pub updated: usize,
    /// Copies whose own values can't be drawn on top of their type any more.
    pub failed: usize,
}

/// The columns of a block's table: its sketch's plain variables.
fn columns(sketch: &Document) -> Vec<(VariableId, String)> {
    plain_variables(sketch)
        .keys()
        .filter_map(|v| Some((*v, sketch.variable(*v)?.name.clone())))
        .collect()
}

/// A named row and what it says for some of the columns.
type PastedRow = (String, Vec<(VariableId, String)>);

/// Rows copied from a spreadsheet (tabs between cells): a type's name, then its values. A
/// first row that names the block's values says which column is which; without one, the
/// values are in the table's own order. An empty cell says nothing.
fn pasted_rows(sketch: &Document, text: &str) -> Result<Vec<PastedRow>, EditError> {
    let invalid = |why: String| EditError::Invalid(why);
    let columns = columns(sketch);
    let named = |cell: &str| {
        columns
            .iter()
            .find(|(_, n)| n.eq_ignore_ascii_case(cell))
            .map(|(v, _)| *v)
    };
    let lines: Vec<Vec<&str>> = text
        .lines()
        .map(|l| l.split('\t').map(str::trim).collect::<Vec<_>>())
        .filter(|cells| cells.iter().any(|c| !c.is_empty()))
        .collect();
    let first = lines
        .first()
        .ok_or_else(|| invalid("nothing to paste: copy rows of a table first".into()))?;
    let heading = first[1..].iter().any(|c| named(c).is_some())
        || (first.len() == 1 && ["type", "name"].contains(&first[0].to_lowercase().as_str()));
    let order: Vec<Option<VariableId>> = if heading {
        first[1..]
            .iter()
            .map(|c| match named(c) {
                Some(v) => Ok(Some(v)),
                None if c.is_empty() => Ok(None),
                None => Err(invalid(format!("the block has no value called {c}"))),
            })
            .collect::<Result<_, _>>()?
    } else {
        columns.iter().map(|(v, _)| Some(*v)).collect()
    };
    let mut rows: Vec<PastedRow> = Vec::new();
    for cells in &lines[usize::from(heading)..] {
        let name = cells[0];
        if name.is_empty() {
            return Err(invalid("a row has no type name in its first cell".into()));
        }
        if rows.iter().any(|(n, _)| n == name) {
            return Err(invalid(format!("{name} is there twice")));
        }
        let mut says = Vec::new();
        for (k, cell) in cells[1..].iter().enumerate() {
            if cell.is_empty() {
                continue;
            }
            match order.get(k).copied().flatten() {
                Some(v) => says.push((v, (*cell).to_owned())),
                None => {
                    return Err(invalid(format!(
                        "{name}: more values than the table has columns"
                    )));
                }
            }
        }
        rows.push((name.to_owned(), says));
    }
    Ok(rows)
}

impl Editor {
    /// The copies of `block` that are of type `ty` (`None`: of no type).
    fn copies_of(&self, block: BlockId, ty: Option<u32>) -> Vec<(InstanceId, Instance)> {
        let Some(b) = self.doc.block(block) else {
            return Vec::new();
        };
        self.doc
            .instances()
            .filter(|(_, i)| i.block == block && b.type_of(i.set) == ty)
            .map(|(c, i)| (c, *i))
            .collect()
    }

    /// A parametric block's types as a table (`None`: not a parametric block).
    pub fn type_table(&self, block: BlockId) -> Option<TypeTable> {
        let b = self.doc.block(block)?;
        let sketch = b.sketch.as_ref()?;
        let plain = plain_variables(sketch);
        let columns = columns(sketch);
        let yes_no: BTreeSet<VariableId> = columns
            .iter()
            .map(|(v, _)| *v)
            .filter(|v| sketch.variable(*v).is_some_and(|x| x.kind == Kind::YesNo))
            .collect();
        let rows = b
            .types()
            .into_iter()
            .map(|(id, set)| {
                let of = self.copies_of(block, Some(id));
                TableRow {
                    id,
                    name: set.name.clone(),
                    cells: columns
                        .iter()
                        .map(|(v, _)| {
                            let kind = sketch.variable(*v).map_or(Kind::Length, |x| x.kind);
                            set.values
                                .get(v)
                                .or_else(|| plain.get(v))
                                .map(|e| shown_value(kind, e))
                                .unwrap_or_default()
                        })
                        .collect(),
                    failed: set.failed.clone(),
                    copies: of.len(),
                    own: of.iter().filter(|(_, i)| b.has_own_values(i.set)).count(),
                    sweeps: self.sweeps_of_type(block, id),
                }
            })
            .collect();
        Some(TypeTable {
            block: b.name.clone(),
            columns,
            yes_no,
            rows,
            untyped: self.copies_of(block, None).len(),
        })
    }

    /// A block's types as text a spreadsheet takes (tabs between cells, a heading row):
    /// what [`Editor::paste_types`] reads back.
    pub fn types_text(&self, block: BlockId) -> String {
        let Some(table) = self.type_table(block) else {
            return String::new();
        };
        let mut out = String::from("Type");
        for (_, name) in &table.columns {
            out.push('\t');
            out.push_str(name);
        }
        out.push('\n');
        for row in &table.rows {
            out.push_str(&row.name);
            for cell in &row.cells {
                out.push('\t');
                out.push_str(cell);
            }
            out.push('\n');
        }
        out
    }

    /// Rows pasted into a block's table (see [`pasted_rows`]): a row named like one of its
    /// types gives that type the row's values (its copies follow, their own values kept on
    /// top), any other row is a new type. One undo step; all or nothing, and the refusal
    /// names the row.
    pub fn paste_types(&mut self, block: BlockId, text: &str) -> Result<Pasted, EditError> {
        let (mut b, sketch) = self.parametric(block)?;
        self.not_linked(block)?;
        let rows = pasted_rows(&sketch, text)?;
        let mut out = Pasted::default();
        for (name, cells) in rows {
            let at = |e: EditError| EditError::Invalid(format!("{name}: {e}"));
            let mut says = BTreeMap::new();
            for (v, cell) in &cells {
                says.insert(*v, value_text(&sketch, *v, cell).map_err(at)?.1);
            }
            match b.type_named(&name) {
                Some(ty) => {
                    let mut all = b.sets[&ty].values.clone();
                    all.extend(says);
                    if all != b.sets[&ty].values {
                        keep_to_limits(&b, &sketch, &all, &b.sets[&ty].values).map_err(at)?;
                        out.failed += retype(&mut b, &sketch, ty, &all).map_err(at)?;
                        out.updated += 1;
                    }
                }
                None => {
                    let drawn = plain_variables(&sketch);
                    let mut all = drawn.clone();
                    all.extend(says);
                    keep_to_limits(&b, &sketch, &all, &drawn).map_err(at)?;
                    new_type(&mut b, &sketch, &name, all).map_err(at)?;
                    out.added += 1;
                }
            }
        }
        if out.added + out.updated > 0 {
            self.doc.begin();
            self.doc.set_block(block, b);
            self.commit("Paste types");
        }
        Ok(out)
    }

    /// Pick every copy of `block` that is of type `ty` (`None`: of no type), and nothing
    /// else. Returns how many.
    pub fn select_type(&mut self, block: BlockId, ty: Option<u32>) -> usize {
        if self.edit_scope().is_some() {
            self.out.notice = Some("Finish editing to pick the copies".into());
            return 0;
        }
        let of = self.copies_of(block, ty);
        self.selection.clear();
        self.selected_instances = of.iter().map(|(c, _)| *c).collect();
        of.len()
    }

    /// Every copy of `block` that is of type `from` becomes of type `to` (`None`, either
    /// side: of no type, the block as drawn). A copy's own values stay its own, on top of
    /// the new type (less any the new type says too); one that can't be drawn that way
    /// keeps the shape it had and says why. The sweeps drawn with it likewise. One undo step.
    /// Returns how many copies changed.
    pub fn replace_type(
        &mut self,
        block: BlockId,
        from: Option<u32>,
        to: Option<u32>,
    ) -> Result<usize, EditError> {
        let (mut b, sketch) = self.parametric(block)?;
        for ty in [from, to].into_iter().flatten() {
            is_type(&b, ty)?;
        }
        if from == to {
            return Err(EditError::Invalid("that is the type they are of".into()));
        }
        let copies = self.copies_of(block, from);
        let plain = plain_variables(&sketch);
        let under = to.map(|t| b.sets[&t].values.clone()).unwrap_or_default();
        // Each set a copy shows now, and the one it shows as the new type.
        let mut becomes: BTreeMap<u32, u32> = BTreeMap::new();
        for (_, i) in &copies {
            if becomes.contains_key(&i.set) {
                continue;
            }
            let own: BTreeMap<VariableId, String> = b
                .sets
                .get(&i.set)
                .filter(|s| !s.is_type())
                .map(|s| s.values.clone())
                .unwrap_or_default()
                .into_iter()
                .filter(|(v, e)| under.get(v).or_else(|| plain.get(v)) != Some(e))
                .collect();
            let set = match self.set_for(&mut b, &sketch, to, own.clone()) {
                Ok(set) => set,
                // It keeps its shape, as values that can't be drawn on the new type.
                Err(e) => {
                    let Some(old) = b.sets.get_mut(&i.set) else {
                        return Err(e);
                    };
                    old.base = to;
                    old.values = own;
                    old.failed = Some(e.to_string());
                    i.set
                }
            };
            becomes.insert(i.set, set);
        }
        let changed: Vec<(InstanceId, Instance)> = copies
            .into_iter()
            .map(|(c, i)| {
                let set = becomes.get(&i.set).copied().unwrap_or(i.set);
                (c, Instance { set, ..i })
            })
            .collect();
        let n = changed.len();
        let (was, now) = (from.unwrap_or(AS_DRAWN), to.unwrap_or(AS_DRAWN));
        if n + self.sweeps_of_type(block, was) > 0 {
            self.doc.begin();
            // (Before the copies' sets are written, which keeps those sweeps are drawn with.)
            self.doc.replace_swept_set(block, was, now);
            self.write_copy_sets(block, b, changed, "Replace type");
        }
        Ok(n)
    }

    /// How many sweeps are drawn with set `set` of `block` (a type's, or [`AS_DRAWN`]).
    pub fn sweeps_of_type(&self, block: BlockId, set: u32) -> usize {
        let of = self.doc.sweeps();
        of.filter(|(_, s)| s.profile == block && s.set == set)
            .count()
    }

    /// The copies of `block` that are of type `ty`, as a preview over them: what a change
    /// to the type applies to.
    pub fn type_outline(&self, block: BlockId, ty: Option<u32>) -> Vec<SketchItem> {
        let Some(b) = self.doc.block(block) else {
            return Vec::new();
        };
        self.copies_of(block, ty)
            .into_iter()
            .take(OUTLINED)
            .flat_map(|(_, i)| {
                b.drawn(i.set)
                    .0
                    .iter()
                    .filter(|item| !item.hidden && !matches!(item.shape, Shape::Point(_)))
                    .map(move |item| crate::tools::preview(i.apply_shape(&item.shape)))
            })
            .collect()
    }
}
