//! What the Sweep tool draws with (#1013): its settings ([`SweepSettings`]), the drawing's
//! profiles to choose from, and the starters ([`Starter`]), one of each common trim for a
//! drawing that has no profile yet. A starter becomes a block of the drawing the first time it
//! is used, to edit as any other.

use drift_core::blocks::AS_DRAWN;
use drift_core::{Block, BlockId, BlockItem, DVec2, Shape, Side, SweepId};

use crate::editor::{EditError, Editor};
use crate::library::INCH;

/// The Sweep tool bar's settings, kept for the next drawing too.
#[derive(Clone, Debug, PartialEq)]
pub struct SweepSettings {
    /// How far from the path the trim starts (mm).
    pub reveal: f64,
    /// The profile turned round across its width.
    pub flip: bool,
    pub caps: [bool; 2],
    pub mitres: bool,
    /// Whether the next segment drawn is an arc.
    pub arc: bool,
}

impl Default for SweepSettings {
    fn default() -> Self {
        Self {
            reveal: 0.0,
            flip: false,
            caps: [true, true],
            mitres: true,
            arc: false,
        }
    }
}

/// A profile to start with, as it is common.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Starter {
    Casing,
    Baseboard,
    ChairRail,
    Crown,
}

impl Starter {
    pub const ALL: [Self; 4] = [Self::Casing, Self::Baseboard, Self::ChairRail, Self::Crown];

    /// Its name, and how wide it is across its face (mm): a common size in the drawing's units.
    fn size(self, metric: bool) -> (&'static str, f64) {
        match (self, metric) {
            (Self::Casing, false) => ("Casing 2-1/2\"", 2.5 * INCH),
            (Self::Baseboard, false) => ("Baseboard 5-1/4\"", 5.25 * INCH),
            (Self::ChairRail, false) => ("Chair rail 2-1/2\"", 2.5 * INCH),
            (Self::Crown, false) => ("Crown 3-5/8\"", 3.625 * INCH),
            (Self::Casing, true) => ("Casing 70", 70.0),
            (Self::Baseboard, true) => ("Baseboard 120", 120.0),
            (Self::ChairRail, true) => ("Chair rail 70", 70.0),
            (Self::Crown, true) => ("Crown 90", 90.0),
        }
    }

    /// The side of a path drawn left to right it is meant for: a crown hangs from the ceiling,
    /// and the rest stand on their path.
    pub fn side(self) -> Side {
        match self {
            Self::Crown => Side::Right,
            _ => Side::Left,
        }
    }

    /// Its face from its base point across: how far along its width, and how far it stands off
    /// the wall there (mm).
    fn face(self) -> &'static [(f64, f64)] {
        match self {
            // The thin edge at the opening, a bead, and the back band outside.
            Self::Casing => &[
                (0.0, 8.0),
                (0.12, 11.0),
                (0.12, 9.0),
                (0.65, 13.0),
                (0.65, 17.0),
                (1.0, 17.0),
            ],
            // Up from the floor.
            Self::Baseboard => &[
                (0.0, 14.0),
                (0.76, 14.0),
                (0.76, 11.0),
                (0.9, 7.0),
                (1.0, 6.0),
            ],
            Self::ChairRail => &[
                (0.0, 8.0),
                (0.2, 8.0),
                (0.2, 13.0),
                (0.4, 22.0),
                (0.7, 22.0),
                (0.7, 13.0),
                (1.0, 9.0),
            ],
            // Down from the ceiling.
            Self::Crown => &[
                (0.0, 70.0),
                (0.1, 70.0),
                (0.1, 62.0),
                (0.5, 28.0),
                (0.85, 14.0),
                (0.85, 10.0),
                (1.0, 10.0),
            ],
        }
    }

    /// It as a block: the outline of its section, its back on the wall.
    pub fn block(self, metric: bool) -> Block {
        let (name, width) = self.size(metric);
        let mut outline = vec![DVec2::ZERO];
        outline.extend((self.face().iter()).map(|&(x, y)| DVec2::new(x * width, y)));
        outline.push(DVec2::new(width, 0.0));
        let next = outline.iter().cycle().skip(1);
        let items = (outline.iter().zip(next))
            .map(|(&a, &b)| BlockItem {
                shape: Shape::Line { a, b },
                style: drift_core::LineKind::Solid,
                appearance: Default::default(),
                under: false,
                hidden: false,
            })
            .collect();
        Block {
            name: name.to_owned(),
            items,
            ..Block::default()
        }
    }
}

/// What a sweep is drawn with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrimProfile {
    /// A block of the drawing, and its type (or [`AS_DRAWN`]).
    Block(BlockId, u32),
    Starter(Starter),
}

impl Editor {
    /// The blocks to choose a profile from: those ticked as one, and those a sweep is of; by
    /// name.
    pub fn trim_blocks(&self) -> Vec<BlockId> {
        let swept: std::collections::BTreeSet<BlockId> =
            self.doc.sweeps().map(|(_, s)| s.profile).collect();
        let mut out: Vec<(String, BlockId)> = (self.doc.blocks())
            .filter(|(id, b)| b.profile || swept.contains(id))
            .map(|(id, b)| (b.name.to_lowercase(), id))
            .collect();
        out.sort();
        out.into_iter().map(|(_, id)| id).collect()
    }

    /// The profile the Sweep tool draws with now: the one chosen while it is there, else the
    /// first of the drawing's, else a casing.
    pub fn trim_profile_now(&self) -> TrimProfile {
        match self.trim_profile {
            Some(TrimProfile::Block(id, set)) if self.doc.block(id).is_some() => {
                let known = self
                    .doc
                    .block(id)
                    .is_some_and(|b| b.sets.contains_key(&set));
                TrimProfile::Block(id, if known { set } else { AS_DRAWN })
            }
            Some(TrimProfile::Starter(s)) => match self.starter_block(s) {
                Some(id) => TrimProfile::Block(id, AS_DRAWN),
                None => TrimProfile::Starter(s),
            },
            _ => match self.trim_blocks().first() {
                Some(id) => TrimProfile::Block(*id, AS_DRAWN),
                None => TrimProfile::Starter(Starter::Casing),
            },
        }
    }

    /// The drawing's block of a starter, once it has been used: whatever it is called now, or
    /// the one of its name.
    pub fn starter_block(&self, s: Starter) -> Option<BlockId> {
        let known = self.starter_blocks.iter().rev().find(|(of, _)| *of == s);
        if let Some((_, id)) = known.filter(|(_, id)| self.doc.block(*id).is_some()) {
            return Some(*id);
        }
        let id = self.doc.block_named(&self.starter_name(s))?;
        let lines = drift_geom::sweeps::block_lines(&self.doc.block(id)?.items);
        (lines.len() > 1).then_some(id)
    }

    pub fn starter_name(&self, s: Starter) -> String {
        s.size(self.doc.units().length.is_metric()).0.to_owned()
    }

    /// Where the lines of the Sweep tool's profile are, across it (mm).
    pub(crate) fn trim_lines_now(&self) -> Vec<f64> {
        let lines = |items: &[BlockItem]| drift_geom::sweeps::block_lines(items);
        match self.trim_profile_now() {
            TrimProfile::Block(id, set) => (self.doc.block(id))
                .map(|b| lines(b.drawn(set).0))
                .unwrap_or_default(),
            TrimProfile::Starter(s) => lines(&s.block(self.doc.units().length.is_metric()).items),
        }
    }

    /// The Sweep tool's profile as a block of the drawing, a starter made one now. Call inside a
    /// transaction.
    pub(crate) fn trim_block(&mut self) -> (BlockId, u32) {
        match self.trim_profile_now() {
            TrimProfile::Block(id, set) => (id, set),
            TrimProfile::Starter(s) => (self.add_starter(s), AS_DRAWN),
        }
    }

    /// A starter as a new block of the drawing. Call inside a transaction.
    fn add_starter(&mut self, s: Starter) -> BlockId {
        let mut block = s.block(self.doc.units().length.is_metric());
        block.name = self.free_block_name(&block.name);
        let id = self.doc.add_block(block);
        // (Rolled back or undone, it isn't there, and doesn't count.)
        self.starter_blocks.push((s, id));
        id
    }

    /// Choose what the Sweep tool draws with. One of the starters goes to the side of its path
    /// it is meant for; another profile stays on the side there is.
    pub fn choose_trim_profile(&mut self, p: TrimProfile) {
        self.trim_side = match self.starter_of(p) {
            Some(_) => None,
            None => Some(self.trim_side_now()),
        };
        self.trim_profile = Some(p);
    }

    /// The starter a profile is, or came from.
    fn starter_of(&self, p: TrimProfile) -> Option<Starter> {
        match p {
            TrimProfile::Starter(s) => Some(s),
            TrimProfile::Block(id, _) => {
                let known = self.starter_blocks.iter().find(|(_, b)| *b == id);
                known.map(|(s, _)| *s).or_else(|| {
                    let name = &self.doc.block(id)?.name;
                    let named = |s: &Starter| [true, false].iter().any(|m| s.size(*m).0 == name);
                    Starter::ALL.into_iter().find(named)
                })
            }
        }
    }

    /// The side of a drawn path the trim lies on, as it is drawn: the one chosen (Space), else
    /// the one its profile is meant for.
    pub fn trim_side_now(&self) -> Side {
        self.trim_side.unwrap_or_else(|| {
            let of = self.starter_of(self.trim_profile_now());
            of.map_or(Side::Left, Starter::side)
        })
    }

    /// Draw sweeps with a starter, made a block of the drawing if it isn't one yet (one undo
    /// step).
    pub fn set_sweep_starter(&mut self, sweeps: &[SweepId], s: Starter) -> Result<(), EditError> {
        if let Some(id) = self.starter_block(s) {
            return self.set_sweep_profile(sweeps, id);
        }
        self.doc.begin();
        let id = self.add_starter(s);
        if !self.commit("Profile") {
            return Ok(());
        }
        let done = self.set_sweep_profile(sweeps, id);
        // (Unless they are drawn with it, it isn't wanted.)
        if (self.doc.sweeps()).any(|(_, s)| s.profile == id) {
            self.history.squash_last(2, "Profile");
        } else {
            self.history.discard_last(1, &mut self.doc);
            self.sync();
        }
        done
    }

    /// Whether a sweep's path closes, so that it has no ends to cap.
    pub fn sweep_closes(&self, id: SweepId) -> bool {
        (self.doc.sweep(id)).is_some_and(|s| drift_geom::sweeps::path_closes(&self.doc, s))
    }
}
