//! Legends on a sheet: tables whose rows are what the views there draw (hatch patterns, line
//! types, layers, types of block), each beside a sample of it.
//!
//! What a row is of is a [`LegendKey`], and what a legend keeps goes by it: the words typed for
//! it, which are the drawing's (every legend says them), and a table's own order and the rows it
//! leaves out ([`LegendSet`]). The rows themselves are found where the drawing's areas are, in
//! `drift-edit`.

use crate::{BlockId, FillStyle, Layer, LayerId, LineType, LineWeight, Rgb, SheetColours};
use crate::{Document, TableSource};

/// What a legend's row is of.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum LegendKey {
    /// `pattern` in lower case: names match whatever their case.
    Hatch {
        pattern: String,
        background: Option<Rgb>,
        ink: LegendInk,
    },
    /// `opacity` in percent.
    Solid {
        opacity: u8,
        ink: LegendInk,
    },
    LineType(LineType),
    Layer(LayerId),
    /// `of`: its type; `None` for the block as it is drawn.
    Block {
        block: BlockId,
        of: Option<u32>,
    },
}

/// Where a fill's colour comes from: its own (or how a view has it look), or its layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LegendInk {
    Own(Rgb),
    Layer(LayerId),
}

impl LegendKey {
    /// Which legend it is a row of.
    pub fn source(&self) -> TableSource {
        match self {
            LegendKey::Hatch { .. } | LegendKey::Solid { .. } => TableSource::Patterns,
            LegendKey::LineType(_) => TableSource::LineTypes,
            LegendKey::Layer(_) => TableSource::Layers,
            LegendKey::Block { .. } => TableSource::BlockTypes,
        }
    }

    /// Whether the layer, block or type it names is in `doc`.
    pub fn is_in(&self, doc: &Document) -> bool {
        match self {
            LegendKey::Hatch { ink, .. } | LegendKey::Solid { ink, .. } => match ink {
                LegendInk::Own(_) => true,
                LegendInk::Layer(l) => doc.layer(*l).is_some(),
            },
            LegendKey::LineType(_) => true,
            LegendKey::Layer(l) => doc.layer(*l).is_some(),
            LegendKey::Block { block, of } => doc.block(*block).is_some_and(|b| {
                of.is_none_or(|t| b.sets.get(&t).is_some_and(crate::ValueSet::is_type))
            }),
        }
    }
}

/// How the view a row was first met in prints.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Printed {
    pub colours: Option<SheetColours>,
    pub halftone: bool,
    /// How far it is turned: a hatch leans as it does there.
    pub turn: crate::QuarterTurn,
}

/// What is drawn beside a legend's row.
#[derive(Clone, Debug, PartialEq)]
pub enum Swatch {
    /// A fill, its colour worked out, in a view at 1:`scale`.
    Fill { style: FillStyle, scale: f64 },
    /// A line; in ink if it has no colour.
    Line {
        color: Option<Rgb>,
        weight: LineWeight,
        line_type: LineType,
    },
    /// A block drawn with `set`, `scale` paper mm to a mm of it, on layer `on` as the view has it.
    Block {
        block: BlockId,
        set: u32,
        scale: f64,
        on: Box<Layer>,
    },
}

/// A row a legend can have.
#[derive(Clone, Debug, PartialEq)]
pub struct LegendRow {
    /// What it is of: more than one where they look alike (two layers' hatches in one colour).
    pub keys: Vec<LegendKey>,
    pub swatch: Swatch,
    pub printed: Printed,
    /// What it is called: a pattern's name, a layer's, a block's (and its type's).
    pub name: String,
    pub type_name: String,
    /// What it reads until words are typed for it.
    pub says: String,
}

/// What a legend sets of its own.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LegendSet {
    /// These first, in this order; the rest after them in the usual one.
    pub order: Vec<LegendKey>,
    pub hidden: Vec<LegendKey>,
}

impl LegendSet {
    pub fn is_empty(&self) -> bool {
        self.order.is_empty() && self.hidden.is_empty()
    }

    /// Whether it leaves `row` out: all it is of, that is (one that looks like a hidden one from
    /// now on isn't hidden with it).
    pub fn hides(&self, row: &LegendRow) -> bool {
        !self.hidden.is_empty() && row.keys.iter().all(|k| self.hidden.contains(k))
    }

    /// `rows` in its order, those it leaves out too.
    pub fn in_order<'a>(&self, rows: &'a [LegendRow]) -> Vec<&'a LegendRow> {
        let mut out: Vec<&LegendRow> = rows.iter().collect();
        if !self.order.is_empty() {
            let place = |k: &LegendKey| self.order.iter().position(|o| o == k);
            out.sort_by_cached_key(|r| {
                let first = r.keys.iter().filter_map(place).min();
                first.unwrap_or(usize::MAX)
            });
        }
        out
    }

    /// The rows it shows, in its order.
    pub fn arranged<'a>(&self, rows: &'a [LegendRow]) -> Vec<&'a LegendRow> {
        let mut out = self.in_order(rows);
        out.retain(|r| !self.hides(r));
        out
    }

    /// Show `row`, or leave it out.
    pub fn show(&mut self, row: &LegendRow, shown: bool) {
        self.hidden.retain(|k| !row.keys.contains(k));
        if !shown {
            self.hidden.extend(row.keys.iter().cloned());
        }
    }

    /// Move the row at `from` of `rows`, which are in its order, to place `to`. The whole order is
    /// kept from then on; what isn't there now stays in it, after them.
    pub fn move_row(&mut self, rows: &[&LegendRow], from: usize, to: usize) {
        if from >= rows.len() || to >= rows.len() || from == to {
            return;
        }
        let mut rows = rows.to_vec();
        let row = rows.remove(from);
        rows.insert(to, row);
        let mut order: Vec<LegendKey> = rows.iter().flat_map(|r| r.keys.clone()).collect();
        let gone = self.order.iter().filter(|k| !order.contains(k)).cloned();
        order.extend(gone.collect::<Vec<_>>());
        self.order = order;
    }

    /// Take out what isn't true of `keep`. Whether anything was.
    pub(crate) fn retain(&mut self, keep: impl Fn(&LegendKey) -> bool) -> bool {
        let n = self.order.len() + self.hidden.len();
        self.order.retain(&keep);
        self.hidden.retain(&keep);
        self.order.len() + self.hidden.len() != n
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(layers: &[u32]) -> LegendRow {
        LegendRow {
            keys: layers
                .iter()
                .map(|l| LegendKey::Layer(LayerId(*l)))
                .collect(),
            swatch: Swatch::Line {
                color: None,
                weight: LineWeight(25),
                line_type: LineType::Continuous,
            },
            printed: Printed::default(),
            name: String::new(),
            type_name: String::new(),
            says: String::new(),
        }
    }

    fn firsts(rows: &[&LegendRow]) -> Vec<LegendKey> {
        rows.iter().map(|r| r.keys[0].clone()).collect()
    }

    #[test]
    fn a_new_row_goes_after_the_set_order_and_a_hidden_one_stays_hidden() {
        let [a, b, c, d] = [&[1][..], &[2], &[3], &[4]].map(row);
        let key = |n| LegendKey::Layer(LayerId(n));
        let mut set = LegendSet::default();
        let rows = [a.clone(), b.clone(), c.clone()];
        set.move_row(&set.in_order(&rows), 2, 0);
        set.show(&b, false);
        assert_eq!(firsts(&set.arranged(&rows)), [key(3), key(1)]);
        // One new, one gone for now: it keeps its place in the order.
        let rows = [a.clone(), b.clone(), d.clone()];
        assert_eq!(firsts(&set.in_order(&rows)), [key(1), key(2), key(4)]);
        set.move_row(&set.in_order(&rows), 2, 1);
        assert_eq!(set.order, [key(1), key(4), key(2), key(3)]);
        let rows = [a, b.clone(), c, d];
        assert_eq!(firsts(&set.arranged(&rows)), [key(1), key(4), key(3)]);
        set.show(&b, true);
        assert_eq!(set.arranged(&rows).len(), 4);
        // One that has come to look like the hidden one isn't hidden with it.
        set.show(&b, false);
        assert!(!set.hides(&row(&[2, 5])) && set.hides(&row(&[2])));
        set.show(&row(&[2, 5]), false);
        assert!(set.hides(&row(&[2, 5])));
    }
}
