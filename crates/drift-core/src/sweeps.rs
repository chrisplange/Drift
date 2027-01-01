//! Sweeps: a trim profile run along a chain of curves, drawn as it looks from the front, with
//! its mitres (#1013). A block is the profile; the lines, mitres and caps are ordinary curves
//! the sweep owns, recorded by key ([`SweepMade`]) so regenerating updates the same entities,
//! as offsets' are ([`crate::offsets`]). The generator is `drift_geom::sweeps`.

use std::collections::BTreeMap;

use crate::document::EntityId;
use crate::{Amount, BlockId, Side};

/// Stable identifier of a sweep, "S3".
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SweepId(pub u32);

impl std::fmt::Display for SweepId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "S{}", self.0)
    }
}

/// A profile run along a path.
#[derive(Clone, Debug, PartialEq)]
pub struct Sweep {
    /// The path: a chain's curves in travel order, as an offset's
    /// ([`Offset::source`](crate::Offset::source)).
    pub source: Vec<EntityId>,
    /// The side of the path the profile's x goes to (as an offset's side).
    pub side: Side,
    /// The block whose section it is: across it (x) is the trim's face, up is how far it stands
    /// off the wall, and its base point is on the path.
    pub profile: BlockId,
    /// Which of the block's sets of values it is drawn with (a type's), or
    /// [`AS_DRAWN`](crate::blocks::AS_DRAWN).
    pub set: u32,
    /// How far from the path the profile's base point is (mm).
    pub reveal: Amount,
    /// The profile turned round across its width, on the same strip.
    pub flip: bool,
    /// Whether the start and the end of an open path are closed by a line.
    pub caps: [bool; 2],
    /// Whether mitres are drawn.
    pub mitres: bool,
    /// The path was drawn for the sweep, and goes when it is deleted.
    pub own_path: bool,
    /// The profile's lines as last made: each one's lasting number, and how far across the
    /// profile it was (mm). The number names what the line made, so a line put into the profile
    /// doesn't rename those beside it.
    pub lines: BTreeMap<u16, f64>,
    /// What the sweep made, by key.
    pub made: SweepMade,
}

impl Sweep {
    /// `profile` along `source` on `side`, as drawn, with nothing made yet.
    pub fn new(source: Vec<EntityId>, side: Side, profile: BlockId) -> Self {
        Self {
            source,
            side,
            profile,
            set: crate::blocks::AS_DRAWN,
            reveal: Amount::new(0.0),
            flip: false,
            caps: [true, true],
            mitres: true,
            own_path: false,
            lines: BTreeMap::new(),
            made: SweepMade::default(),
        }
    }
}

/// What a sweep generated, by key: its curves and the points between them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SweepMade {
    pub curves: BTreeMap<SweepPart, EntityId>,
    pub points: BTreeMap<SweepPoint, EntityId>,
}

impl SweepMade {
    /// Every entity it holds: curves, then points.
    pub fn entities(&self) -> impl Iterator<Item = EntityId> + '_ {
        self.curves.values().chain(self.points.values()).copied()
    }

    pub fn is_empty(&self) -> bool {
        self.curves.is_empty() && self.points.is_empty()
    }
}

/// A generated curve of a sweep, named by the profile's line ([`Sweep::lines`]) and the curve
/// of the path it is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SweepPart {
    /// The `n`-th curve of `line` along path curve `of`.
    Along { line: u16, of: EntityId, n: u16 },
    /// `line` carried straight on past the end of path curve `of` to the mitre (`last`), or
    /// from the mitre to its start.
    CarriedOn { line: u16, of: EntityId, last: bool },
    /// The `n`-th curve of the mitre between path curve `after` and the next.
    Mitre { after: EntityId, n: u16 },
    /// Across the start of an open path, or (`last`) its end.
    Cap { last: bool },
}

impl SweepPart {
    /// The same part of a sweep along copies of the path's curves, which `curves` gives.
    pub fn along(self, curves: impl Fn(EntityId) -> Option<EntityId>) -> Option<Self> {
        Some(match self {
            SweepPart::Along { line, of, n } => SweepPart::Along {
                line,
                of: curves(of)?,
                n,
            },
            SweepPart::CarriedOn { line, of, last } => SweepPart::CarriedOn {
                line,
                of: curves(of)?,
                last,
            },
            SweepPart::Mitre { after, n } => SweepPart::Mitre {
                after: curves(after)?,
                n,
            },
            SweepPart::Cap { last } => SweepPart::Cap { last },
        })
    }
}

/// A generated point of a sweep.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SweepPoint {
    /// Where the curve starts, unless a curve made before it has a point there.
    Start(SweepPart),
    /// Where it ends, likewise.
    End(SweepPart),
    /// A pen curve's handle: 0 leaving its start, 1 arriving at its end. Of an arc or a circle,
    /// 0 is its centre, unless a curve made before it is round the same one.
    Handle(SweepPart, u8),
}
