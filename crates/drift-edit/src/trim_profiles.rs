//! What the Sweep tool draws with (#1013): its settings ([`SweepSettings`]), the drawing's
//! profiles to choose from, and the starters ([`Starter`]), one of each common trim for a
//! drawing that has no profile yet. A starter becomes a block of the drawing the first time it
//! is used, to edit as any other.

use drift_core::blocks::AS_DRAWN;
use drift_core::{
    Block, BlockId, BlockItem, Bounds, DVec2, EntityId, Instance, InstanceId, LineKind, Shape,
    Side, SweepId, tolerance,
};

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
    /// The size square stock was last given (none: a common one in the drawing's units).
    pub stock: Option<Stock>,
}

/// The least a stock's width or thickness is (mm): well over what makes two places one.
const LEAST: f64 = 0.01;

/// The most (mm): farther than any trim, and safely drawn.
const MOST: f64 = 100_000.0;

/// What the name of a block made for square stock begins with.
const STOCK: &str = "Stock ";

/// Square stock: a plain rectangle of a section.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stock {
    /// Across its face, as it looks from the front (mm).
    pub width: f64,
    /// How far it stands off the wall (mm).
    pub thickness: f64,
}

impl Stock {
    /// A common size: a one by four, or as near in millimetres.
    pub fn common(metric: bool) -> Self {
        match metric {
            true => Self {
                width: 90.0,
                thickness: 20.0,
            },
            false => Self {
                width: 3.5 * INCH,
                thickness: 0.75 * INCH,
            },
        }
    }

    /// It, if it can be made.
    pub fn checked(self) -> Result<Self, EditError> {
        let fits = |x: f64| (LEAST..=MOST).contains(&x);
        if fits(self.width) && fits(self.thickness) {
            return Ok(self);
        }
        Err(EditError::Invalid(
            "Stock needs a width and a thickness above zero".into(),
        ))
    }

    fn same(self, other: Self) -> bool {
        let near = |a: f64, b: f64| (a - b).abs() <= tolerance::NEAR;
        near(self.width, other.width) && near(self.thickness, other.thickness)
    }

    /// The size of a block that is square stock: a rectangle from its base point across and
    /// up, and nothing else.
    pub fn of(block: &Block) -> Option<Self> {
        if block.items.len() != 4 || !block.fills.is_empty() || !block.types().is_empty() {
            return None;
        }
        let mut size = DVec2::ZERO;
        for item in &block.items {
            let Shape::Line { a, b } = item.shape else {
                return None;
            };
            size = size.max(a).max(b);
        }
        let near = |p: DVec2, q: DVec2| p.distance(q) <= tolerance::NEAR;
        let corners = rectangle(size);
        let sides = corners.iter().zip(corners.iter().cycle().skip(1));
        let all = sides.into_iter().all(|(p, q)| {
            block.items.iter().any(|i| {
                i.style == LineKind::Solid
                    && !i.hidden
                    && matches!(i.shape, Shape::Line { a, b }
                        if near(a, *p) && near(b, *q) || near(a, *q) && near(b, *p))
            })
        });
        let stock = Self {
            width: size.x,
            thickness: size.y,
        };
        stock.checked().ok().filter(|_| all)
    }

    fn block(self, name: String) -> Block {
        outlined(name, &rectangle(DVec2::new(self.width, self.thickness)))
    }
}

fn rectangle(size: DVec2) -> [DVec2; 4] {
    [
        DVec2::ZERO,
        DVec2::new(0.0, size.y),
        size,
        DVec2::new(size.x, 0.0),
    ]
}

/// A block that is the closed outline through `corners`.
fn outlined(name: String, corners: &[DVec2]) -> Block {
    let next = corners.iter().cycle().skip(1);
    let items = (corners.iter().zip(next))
        .map(|(&a, &b)| solid(Shape::Line { a, b }))
        .collect();
    Block {
        name,
        items,
        ..Block::default()
    }
}

fn solid(shape: Shape) -> BlockItem {
    BlockItem {
        shape,
        style: LineKind::Solid,
        appearance: Default::default(),
        under: false,
        hidden: false,
    }
}

impl Default for SweepSettings {
    fn default() -> Self {
        Self {
            reveal: 0.0,
            flip: false,
            caps: [true, true],
            mitres: true,
            arc: false,
            stock: None,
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
        outlined(name.to_owned(), &outline)
    }
}

/// What a sweep is drawn with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TrimProfile {
    /// A block of the drawing, and its type (or [`AS_DRAWN`]).
    Block(BlockId, u32),
    Starter(Starter),
    /// Square stock of a size the drawing has no block of yet.
    Stock(Stock),
}

/// A profile being drawn or changed: its block is edited through a copy put in the drawing for
/// that, which goes again when the edit is finished.
#[derive(Clone, Debug, Default)]
pub(crate) struct ProfileCopies {
    picked: std::collections::BTreeMap<InstanceId, std::collections::BTreeSet<EntityId>>,
    /// Points standing for a section all of which was deleted, to draw another: an edit is over
    /// when nothing is in it.
    pub(crate) stand_ins: std::collections::BTreeSet<EntityId>,
}

impl ProfileCopies {
    /// What was picked before, if `copy` was put there for the edit.
    pub(crate) fn picked_before(
        &self,
        copy: InstanceId,
    ) -> Option<&std::collections::BTreeSet<EntityId>> {
        self.picked.get(&copy)
    }
}

impl Editor {
    /// The blocks to choose a profile from: those ticked as one, those a sweep is of, and those
    /// made for it since the drawing was opened; by
    /// name.
    pub fn trim_blocks(&self) -> Vec<BlockId> {
        let swept: std::collections::BTreeSet<BlockId> =
            self.doc.sweeps().map(|(_, s)| s.profile).collect();
        let mut out: Vec<(String, BlockId)> = (self.doc.blocks())
            .filter(|(id, b)| b.profile || swept.contains(id) || self.own_profiles.contains(id))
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
            Some(TrimProfile::Stock(size)) => match self.stock_block(size) {
                Some(id) => TrimProfile::Block(id, AS_DRAWN),
                None => TrimProfile::Stock(size),
            },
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
            TrimProfile::Stock(size) => vec![0.0, size.width],
        }
    }

    /// The Sweep tool's profile as a block of the drawing, a starter made one now. Call inside a
    /// transaction.
    pub(crate) fn trim_block(&mut self) -> (BlockId, u32) {
        match self.trim_profile_now() {
            TrimProfile::Block(id, set) => (id, set),
            TrimProfile::Starter(s) => (self.add_starter(s), AS_DRAWN),
            TrimProfile::Stock(size) => (self.add_stock(size), AS_DRAWN),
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
            TrimProfile::Stock(_) => None,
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

    // ----- Square stock --------------------------------------------------------------------

    /// The size stock starts at: the last one given, else a common one.
    pub fn stock_now(&self) -> Stock {
        let common = || Stock::common(self.doc.units().length.is_metric());
        self.prefs.sweep.stock.unwrap_or_else(common)
    }

    /// The size of a profile that is square stock.
    pub fn stock_of(&self, p: TrimProfile) -> Option<Stock> {
        match p {
            TrimProfile::Stock(size) => Some(size),
            TrimProfile::Block(id, _) => Stock::of(self.doc.block(id)?),
            TrimProfile::Starter(_) => None,
        }
    }

    /// The drawing's block of stock this size.
    fn stock_block(&self, size: Stock) -> Option<BlockId> {
        (self.doc.blocks())
            .find(|(_, b)| self.is_made_stock(b) && Stock::of(b).is_some_and(|s| s.same(size)))
            .map(|(id, _)| id)
    }

    pub fn stock_name(&self, size: Stock) -> String {
        let [w, t] = [size.width, size.thickness].map(|x| self.doc.units().format_length(x));
        format!("{STOCK}{w} × {t}")
    }

    /// Whether a block was made for square stock: a rectangle, called by its size (with a number
    /// after, where that name was taken). Not one drawn or named by anyone.
    fn is_made_stock(&self, block: &Block) -> bool {
        let Some(size) = Stock::of(block).filter(|_| !block.profile) else {
            return false;
        };
        (block.name.strip_prefix(&self.stock_name(size))).is_some_and(|more| {
            let number = more.strip_prefix(' ').unwrap_or_default();
            more.is_empty() || !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit())
        })
    }

    /// What to call the block `was` now that it has been drawn as `now`, if it was stock called
    /// by its size.
    pub(crate) fn stock_renamed(&self, was: &Block, now: &Block) -> Option<String> {
        if !self.is_made_stock(was) || self.is_made_stock(now) {
            return None;
        }
        Some(self.free_block_name(&match Stock::of(now) {
            Some(size) => self.stock_name(size),
            None => "Profile".to_owned(),
        }))
    }

    /// Stock as a new block. Call inside a transaction.
    fn add_stock(&mut self, size: Stock) -> BlockId {
        let name = self.free_block_name(&self.stock_name(size));
        self.doc.add_block(size.block(name))
    }

    /// Draw with the Sweep tool in stock of this size.
    pub fn choose_stock(&mut self, size: Stock) -> Result<(), EditError> {
        let size = size.checked()?;
        self.prefs.sweep.stock = Some(size);
        self.choose_trim_profile(TrimProfile::Stock(size));
        Ok(())
    }

    /// Take out those of `blocks` that were made for stock of a size nothing is of any more.
    /// Call inside a transaction.
    pub(crate) fn drop_unused_stock(&mut self, blocks: impl IntoIterator<Item = BlockId>) {
        let blocks: std::collections::BTreeSet<BlockId> = blocks.into_iter().collect();
        if blocks.is_empty() {
            return;
        }
        for id in self.unused_blocks() {
            if blocks.contains(&id) && self.doc.block(id).is_some_and(|b| self.is_made_stock(b)) {
                self.doc.remove_block(id);
            }
        }
    }

    /// Draw sweeps in square stock of this size (one undo step). Other sweeps in the stock they
    /// were of keep it.
    pub fn set_sweep_stock(&mut self, sweeps: &[SweepId], size: Stock) -> Result<(), EditError> {
        let size = size.checked()?;
        let was: Vec<BlockId> = (sweeps.iter())
            .filter_map(|id| Some(self.doc.sweep(*id)?.profile))
            .collect();
        let steps = self.history.recorded();
        let id = match self.stock_block(size) {
            Some(id) => id,
            None => {
                self.doc.begin();
                let id = self.add_stock(size);
                if !self.commit("Stock") {
                    return Ok(());
                }
                id
            }
        };
        let made = self.history.recorded() > steps;
        let done = self.set_sweep_profile(sweeps, id);
        if made && self.doc.sets_swept(id).is_empty() {
            self.history.discard_last(1, &mut self.doc);
            self.sync();
            return done;
        }
        if done.is_ok() {
            self.prefs.sweep.stock = Some(size);
            self.doc.begin();
            let blocks = self.doc.blocks().count();
            self.drop_unused_stock(was.into_iter().filter(|b| *b != id));
            if self.doc.blocks().count() == blocks {
                self.doc.rollback();
            } else {
                self.commit("Stock");
            }
        }
        let more = self.history.recorded().saturating_sub(steps);
        if more > 1 {
            self.history
                .squash_last(usize::try_from(more).unwrap_or(1), "Stock");
        }
        done
    }

    // ----- Profiles of one's own -------------------------------------------------------------

    /// The curves picked that a profile could be made of: not a sweep's own lines.
    fn section_picked(&mut self) -> Vec<EntityId> {
        let mut ids: Vec<EntityId> = self.selection.iter().copied().collect();
        if ids.is_empty()
            && let Some((outline, _)) = self.selected_fill_curves()
        {
            ids = outline;
        }
        let curve = |id: &EntityId| self.doc.get(*id).is_some_and(|e| !e.kind.is_point());
        ids.retain(|id| curve(id) && self.sweep_of(*id).is_none());
        let paths: Vec<EntityId> = (self.doc.sweeps())
            .filter(|(_, s)| s.own_path)
            .flat_map(|(_, s)| s.source.clone())
            .collect();
        ids.retain(|id| !paths.contains(id));
        ids
    }

    /// Whether something is picked that a profile could be made of.
    pub fn can_make_profile(&mut self) -> bool {
        !self.section_picked().is_empty()
    }

    /// The picked shape as a profile, to draw trim with (one undo step): the wall along its
    /// bottom, the path at its left. The shape stays.
    pub fn profile_from_picked(&mut self) -> Result<BlockId, EditError> {
        let ids = self.section_picked();
        let mut items: Vec<BlockItem> = (ids.iter())
            .filter_map(|id| {
                let e = self.doc.get(*id)?;
                Some(BlockItem {
                    style: e.style,
                    appearance: e.appearance,
                    ..solid(self.doc.shape(*id)?)
                })
            })
            .collect();
        let shown = items.iter().filter(|i| i.style == LineKind::Solid);
        let bounds = shown.fold(Bounds::EMPTY, |b, i| b.union(i.shape.bounds()));
        if bounds.is_empty() || drift_geom::sweeps::block_lines(&items).len() < 2 {
            return Err(EditError::Invalid(
                "No profile: pick the outline of a section, in solid lines, with some width".into(),
            ));
        }
        let place = Instance::new(BlockId(0), bounds.min);
        for i in &mut items {
            i.shape = place.invert_shape(&i.shape);
        }
        self.doc.begin();
        let block = Block {
            name: self.free_block_name("Profile"),
            items,
            ..Block::default()
        };
        let id = self.doc.add_block(block);
        self.commit("Make profile");
        self.own_profiles.push(id);
        self.choose_trim_profile(TrimProfile::Block(id, AS_DRAWN));
        Ok(id)
    }

    /// A new profile to draw, beginning as the stock there is now: the Sweep tool's, or that of
    /// `sweeps` (one undo step). [`edit_profile`](Self::edit_profile) opens it.
    pub fn new_profile(&mut self, sweeps: &[SweepId]) -> Result<BlockId, EditError> {
        self.no_drawing()?;
        let steps = self.history.recorded();
        let block = self.stock_now().block(self.free_block_name("Profile"));
        self.doc.begin();
        let id = self.doc.add_block(block);
        self.commit("New profile");
        self.own_profiles.push(id);
        if sweeps.is_empty() {
            self.choose_trim_profile(TrimProfile::Block(id, AS_DRAWN));
            return Ok(id);
        }
        let done = self.set_sweep_profile(sweeps, id);
        if self.doc.sets_swept(id).is_empty() {
            self.history.discard_last(1, &mut self.doc);
            self.sync();
            return done.map(|()| id);
        }
        if self.history.recorded() > steps + 1 {
            self.history.squash_last(2, "New profile");
        }
        Ok(id)
    }

    /// Before the picks are deleted, in the open transaction: a section being drawn stays open
    /// when all of it goes, to draw another.
    pub(crate) fn keep_profile_open(&mut self) {
        let Some(edit) = self.block_edit else {
            return;
        };
        if self.profile_copies.picked_before(edit.instance).is_none() {
            return;
        }
        let (Some(group), Some(at)) = (
            self.doc.group(edit.group),
            self.doc.instance(edit.instance).map(|i| i.at),
        ) else {
            return;
        };
        let left = |c: &EntityId| {
            !self.selection.contains(c) && !self.profile_copies.stand_ins.contains(c)
        };
        if group.members.iter().any(left) {
            return;
        }
        let point = self.doc.add_point(at);
        let _ = self.doc.add_group_members(edit.group, [point].to_vec());
        self.profile_copies.stand_ins.insert(point);
    }

    /// Where the profile being edited is, to look at.
    pub fn profile_place(&self) -> Option<Bounds> {
        let edit = self.block_edit?;
        self.profile_copies.picked_before(edit.instance)?;
        let at = self.doc.instance(edit.instance)?.at;
        let of = self.doc.block(edit.block)?.bounds_of(AS_DRAWN);
        Some(Bounds {
            min: at + of.min,
            max: at + of.max,
        })
    }

    /// Why a profile can't be drawn now, if it can't: what is drawn goes on the current layer.
    fn no_drawing(&self) -> Result<(), EditError> {
        let layer = self.doc.layer(self.doc.current_layer());
        let why = match layer {
            Some(l) if l.locked => "locked",
            Some(l) if !l.visible => "hidden",
            _ => return Ok(()),
        };
        let name = layer.map_or("", |l| &l.name);
        Err(EditError::Invalid(format!(
            "The current layer, {name}, is {why}: pick another to draw the profile on"
        )))
    }

    /// Open a profile to change it, through a copy put beside the drawing for that; finishing
    /// takes the copy away again. The section's place, or none where it can't be edited (with
    /// the reason as a notice).
    pub fn edit_profile(&mut self, block: BlockId) -> Option<Bounds> {
        if let Err(e) = self.no_drawing() {
            self.out.notice = Some(e.to_string());
            return None;
        }
        self.close_open_group();
        let of = self.doc.block(block)?.bounds_of(AS_DRAWN);
        // Clear of all there is, to the right.
        let mut all = Bounds::EMPTY;
        for (_, shape) in self
            .doc
            .iter()
            .filter_map(|(id, _)| Some((id, self.doc.shape(id)?)))
        {
            all = all.union(shape.bounds());
        }
        for (id, _) in self.doc.instances() {
            all = all.union(self.instance_bounds(id));
        }
        let size = of.max - of.min;
        let at = match all.is_empty() {
            true => DVec2::ZERO,
            false => DVec2::new(all.max.x + 4.0 * size.max_element() - of.min.x, all.min.y),
        };
        let picked = self.selection.clone();
        self.doc.begin();
        let copy = match self.doc.add_instance(Instance::new(block, at)) {
            Ok(copy) => copy,
            Err(e) => {
                self.doc.rollback();
                self.out.notice = Some(e.to_string());
                return None;
            }
        };
        if !self.commit("Edit profile") {
            return None;
        }
        self.edit_block(copy);
        if self.block_edit.is_none() {
            self.history.discard_last(1, &mut self.doc);
            self.sync();
            return None;
        }
        self.history.squash_last(2, "Edit profile");
        self.profile_copies.picked.insert(copy, picked);
        Some(Bounds {
            min: at + of.min,
            max: at + of.max,
        })
    }

    /// Whether a sweep's path closes, so that it has no ends to cap.
    pub fn sweep_closes(&self, id: SweepId) -> bool {
        (self.doc.sweep(id)).is_some_and(|s| drift_geom::sweeps::path_closes(&self.doc, s))
    }
}

#[cfg(test)]
#[path = "trim_profiles_tests.rs"]
mod tests;
