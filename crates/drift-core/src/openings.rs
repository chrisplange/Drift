//! Openings: doors, windows and cased openings hosted in a wall (`docs/walls-design.md` §6).
//!
//! An opening sits on one segment of its wall's centreline: where along it ([`OpeningAt`]),
//! how wide its cut is, and what is drawn in it ([`Symbol`]). The wall's faces stop at its two
//! jambs (the cut is made by the walls' generator, keyed `Station::Jamb`), so the poché goes
//! round it; the symbol (leaf and swing, sashes, sill) is generated at the wall's thickness as
//! the opening's own entities, recorded by key in [`OpeningMade`] so regenerating updates
//! them in place.
//!
//! A file stores the opening's actual sizes, never a reference to a size table's row: size
//! sets (US imperial, generic metric, …) only offer sizes when placing.

use std::collections::BTreeMap;

use crate::arrays::Amount;
use crate::document::EntityId;
use crate::layers::LayerId;
use crate::walls::WallId;

/// Stable identifier of an opening, "o2".
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OpeningId(pub u32);

impl std::fmt::Display for OpeningId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "o{}", self.0)
    }
}

/// Which end of its segment an opening's offset is measured from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SegEnd {
    #[default]
    Start,
    End,
}

/// Where an opening sits along its segment.
#[derive(Clone, Debug, PartialEq)]
pub enum OpeningAt {
    /// In the middle of the segment.
    Centred,
    /// Its near jamb `offset` along the centreline from that end of the segment (the
    /// expression it comes from, if any).
    From {
        end: SegEnd,
        offset: f64,
        expr: Option<String>,
    },
}

impl OpeningAt {
    /// From the segment's start.
    pub fn from_start(offset: f64) -> Self {
        OpeningAt::From {
            end: SegEnd::Start,
            offset,
            expr: None,
        }
    }

    /// Where its first jamb is along a segment `len` long, for an opening `width` wide.
    pub fn start_on(&self, len: f64, width: f64) -> f64 {
        match self {
            OpeningAt::Centred => (len - width) / 2.0,
            OpeningAt::From {
                end: SegEnd::Start,
                offset,
                ..
            } => *offset,
            OpeningAt::From {
                end: SegEnd::End,
                offset,
                ..
            } => len - offset - width,
        }
    }
}

/// The hinge side, standing on the face it swings to and looking at the wall.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Hand {
    #[default]
    Left,
    Right,
}

impl Hand {
    pub fn flipped(self) -> Self {
        match self {
            Hand::Left => Hand::Right,
            Hand::Right => Hand::Left,
        }
    }
}

/// A face of a wall, looking along its centreline.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum WallFace {
    #[default]
    Left,
    Right,
}

impl WallFace {
    pub fn flipped(self) -> Self {
        match self {
            WallFace::Left => WallFace::Right,
            WallFace::Right => WallFace::Left,
        }
    }
}

/// What is drawn in an opening.
#[derive(Clone, Debug, PartialEq)]
pub enum Symbol {
    /// A library family's symbol, generated at the wall's thickness: the family's id
    /// (`door.single`, `window.casement`, …) and the type it was placed as
    /// (`3′0″ × 6′8″`), kept for schedules and the Inspector.
    Library { family: String, type_name: String },
    /// Nothing: the wall's jambs alone (a plain cut, as for a pass-through).
    Void,
}

/// What a family is, for the tool bar's lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FamilyKind {
    Door,
    Window,
    /// An opening with no leaf (a cased opening).
    Opening,
}

impl FamilyKind {
    /// What the marks of its kind begin with.
    pub fn letter(self) -> char {
        match self {
            FamilyKind::Door => 'D',
            FamilyKind::Window => 'W',
            FamilyKind::Opening => 'O',
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            FamilyKind::Door => "Door",
            FamilyKind::Window => "Window",
            FamilyKind::Opening => "Opening",
        }
    }
}

/// A family of hosted symbols.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Family {
    /// Its id, stored in drawings: `door.single`.
    pub id: &'static str,
    /// Named as the library names its blocks: `Door – Single Swing`.
    pub name: &'static str,
    pub kind: FamilyKind,
}

/// Every hosted family, in the order the tool bar lists them.
pub const FAMILIES: &[Family] = &[
    Family {
        id: "door.single",
        name: "Door – Single Swing",
        kind: FamilyKind::Door,
    },
    Family {
        id: "door.double",
        name: "Door – Double Swing",
        kind: FamilyKind::Door,
    },
    Family {
        id: "door.french",
        name: "Door – French",
        kind: FamilyKind::Door,
    },
    Family {
        id: "door.pocket",
        name: "Door – Pocket",
        kind: FamilyKind::Door,
    },
    Family {
        id: "door.bypass",
        name: "Door – Bypass Closet",
        kind: FamilyKind::Door,
    },
    Family {
        id: "door.bifold",
        name: "Door – Bifold",
        kind: FamilyKind::Door,
    },
    Family {
        id: "door.exterior",
        name: "Door – Exterior",
        kind: FamilyKind::Door,
    },
    Family {
        id: "opening.cased",
        name: "Cased Opening",
        kind: FamilyKind::Opening,
    },
    Family {
        id: "window.double-hung",
        name: "Window – Double Hung",
        kind: FamilyKind::Window,
    },
    Family {
        id: "window.single-hung",
        name: "Window – Single Hung",
        kind: FamilyKind::Window,
    },
    Family {
        id: "window.casement",
        name: "Window – Casement",
        kind: FamilyKind::Window,
    },
    Family {
        id: "window.casement-pair",
        name: "Window – Casement Pair",
        kind: FamilyKind::Window,
    },
    Family {
        id: "window.slider",
        name: "Window – Slider",
        kind: FamilyKind::Window,
    },
    Family {
        id: "window.fixed",
        name: "Window – Fixed",
        kind: FamilyKind::Window,
    },
];

/// The family of an id.
pub fn family(id: &str) -> Option<&'static Family> {
    FAMILIES.iter().find(|f| f.id == id)
}

/// The most characters a mark has.
pub const MARK_LENGTH: usize = 16;

/// `text` as a mark: trimmed, without control characters. `None` if there is nothing of it, or
/// it is longer than [`MARK_LENGTH`].
pub fn checked_mark(text: &str) -> Option<String> {
    let text: String = text.chars().filter(|c| !c.is_control()).collect();
    let text = text.trim();
    (!text.is_empty() && text.chars().count() <= MARK_LENGTH).then(|| text.to_owned())
}

/// A mark's digits at its end, and what is before them: `D`, `07` of `D07`.
fn mark_parts(mark: &str) -> (&str, &str) {
    let before = mark.trim_end_matches(|c: char| c.is_ascii_digit());
    (before, &mark[before.len()..])
}

/// How marks sort: by what is before their number, then by the number, so D2 comes before D10.
pub(crate) fn mark_order(mark: &str) -> (String, u64, &str) {
    let (before, digits) = mark_parts(mark);
    (before.to_uppercase(), digits.parse().unwrap_or(0), mark)
}

/// Marks as a list reads: in order, each once, three or more on end as a run (`D01–D04, D07`).
pub fn marks_text<'a>(marks: impl IntoIterator<Item = &'a str>) -> String {
    let mut marks: Vec<&str> = marks.into_iter().collect();
    marks.sort_by_cached_key(|m| mark_order(m));
    marks.dedup();
    let next = |a: &str, b: &str| {
        let ((x, m), (y, n)) = (mark_parts(a), mark_parts(b));
        let number = |d: &str| d.parse::<u64>().ok();
        x == y && number(m).and_then(|m| m.checked_add(1)) == number(n) && !n.is_empty()
    };
    let mut out: Vec<String> = Vec::new();
    let mut rest = marks.as_slice();
    while let Some(first) = rest.first() {
        let run = 1 + rest.windows(2).take_while(|w| next(w[0], w[1])).count();
        let (these, after) = rest.split_at(run);
        match these.last() {
            Some(last) if run > 2 => out.push(format!("{first}\u{2013}{last}")),
            _ => out.extend(these.iter().map(|m| (*m).to_owned())),
        }
        rest = after;
    }
    out.join(", ")
}

/// What an opening's symbol made, by key: its curves in the order the family draws them,
/// and their points (`curve × 3 + n`: a line's two ends, an arc's centre, start and end).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OpeningMade {
    pub curves: BTreeMap<u32, EntityId>,
    pub points: BTreeMap<u32, EntityId>,
}

impl OpeningMade {
    /// Every entity it holds: curves, then points.
    pub fn entities(&self) -> impl Iterator<Item = EntityId> + '_ {
        self.curves.values().chain(self.points.values()).copied()
    }

    pub fn is_empty(&self) -> bool {
        self.curves.is_empty() && self.points.is_empty()
    }
}

/// A door, window or cased opening in a wall.
#[derive(Clone, Debug, PartialEq)]
pub struct Opening {
    /// The wall it is in, and which segment of its centreline.
    pub wall: WallId,
    pub seg: u16,
    pub at: OpeningAt,
    /// The structural opening: the cut in the wall (a door's rough opening), and the
    /// expression it comes from, if any.
    pub width: f64,
    pub width_expr: Option<String>,
    /// What the symbol draws: a door's leaf, a window's nominal width (at most `width`).
    pub leaf: f64,
    /// The opening's height (0 when not known): not drawn in plan, kept for schedules.
    pub height: f64,
    /// How far over the floor it starts (mm), where that is set: see
    /// [`sill_height`](Self::sill_height).
    pub sill: Option<Amount>,
    pub symbol: Symbol,
    pub hand: Hand,
    /// The face it swings to (a door), or the room side (a window's stool).
    pub facing: WallFace,
    /// A door's jamb (its frame at each side of the cut): its face width along the wall and
    /// its depth across it (mm). None: the defaults ([`Opening::jamb_on`]).
    pub jamb_width: Option<f64>,
    pub jamb_depth: Option<f64>,
    /// None: the wall's layer.
    pub layer: Option<LayerId>,
    /// What it is called on the drawings and in schedules: `D01`. None: one placed before
    /// there were marks, until it is given one.
    pub mark: Option<String>,
    pub made: OpeningMade,
}

impl Opening {
    /// A void opening `width` wide, centred on segment `seg` of `wall`.
    pub fn new(wall: WallId, seg: u16, width: f64) -> Self {
        Self {
            wall,
            seg,
            at: OpeningAt::Centred,
            width,
            width_expr: None,
            leaf: width,
            height: 0.0,
            sill: None,
            symbol: Symbol::Void,
            hand: Hand::Left,
            facing: WallFace::Left,
            jamb_width: None,
            jamb_depth: None,
            layer: None,
            mark: None,
            made: OpeningMade::default(),
        }
    }

    /// Its family, if it is one this build knows.
    pub fn family(&self) -> Option<&'static Family> {
        match &self.symbol {
            Symbol::Library { family: id, .. } => family(id),
            Symbol::Void => None,
        }
    }

    /// What type it is, in a schedule: `Single Swing – 3′0″ × 6′8″` (what kind it is, its mark
    /// says).
    pub fn type_text(&self) -> String {
        let Symbol::Library {
            family: id,
            type_name,
        } = &self.symbol
        else {
            return "Opening".to_owned();
        };
        let name = self.family().map_or(id.as_str(), |f| {
            let kind = f.name.split_once(" \u{2013} ");
            kind.map_or(f.name, |(_, name)| name)
        });
        match type_name.trim() {
            "" => name.to_owned(),
            t => format!("{name} \u{2013} {t}"),
        }
    }

    /// Whether it is a door, a window or neither (one of a family this build doesn't know, by
    /// how its id begins).
    pub fn kind(&self) -> FamilyKind {
        match &self.symbol {
            Symbol::Void => FamilyKind::Opening,
            Symbol::Library { family: id, .. } => match family(id) {
                Some(f) => f.kind,
                None if id.starts_with("door.") => FamilyKind::Door,
                None if id.starts_with("window.") => FamilyKind::Window,
                None => FamilyKind::Opening,
            },
        }
    }

    /// A door's jamb in a cut `width` wide (as drawn: a curved wall's chord) in a wall
    /// `thickness` thick: (face width, depth). By default the frame fills the space between
    /// the cut and the leaf, across the whole wall; a width set is kept to half the cut, a
    /// depth to more than nothing.
    pub fn jamb_on(&self, width: f64, thickness: f64) -> (f64, f64) {
        let half = (width / 2.0).max(0.0);
        let face = self
            .jamb_width
            .unwrap_or((width - self.leaf.clamp(0.0, width)) / 2.0)
            .clamp(0.0, half);
        let depth = self.jamb_depth.filter(|d| *d > 0.0).unwrap_or(thickness);
        (face, depth)
    }

    /// How far over the floor it starts (mm). One with none set stands on the floor, but for a
    /// window: where that starts isn't known until it is said.
    pub fn sill_height(&self) -> Option<f64> {
        match &self.sill {
            Some(s) => Some(s.value),
            None => (self.kind() != FamilyKind::Window).then_some(0.0),
        }
    }

    /// How far over the floor its top is (mm), when its sill and its height are known.
    pub fn head_height(&self) -> Option<f64> {
        (self.height > 0.0).then_some(self.sill_height()? + self.height)
    }

    /// Where its two jambs are along a segment `len` long.
    pub fn span_on(&self, len: f64) -> (f64, f64) {
        let u0 = self.at.start_on(len, self.width);
        (u0, u0 + self.width)
    }

    /// The four ways it can open, in the order Space steps through them: (hand, facing).
    pub const SWINGS: [(Hand, WallFace); 4] = [
        (Hand::Right, WallFace::Right),
        (Hand::Left, WallFace::Right),
        (Hand::Left, WallFace::Left),
        (Hand::Right, WallFace::Left),
    ];

    /// The next way round (Space while placing).
    pub fn next_swing(hand: Hand, facing: WallFace) -> (Hand, WallFace) {
        let i = Self::SWINGS
            .iter()
            .position(|s| *s == (hand, facing))
            .unwrap_or(0);
        Self::SWINGS[(i + 1) % Self::SWINGS.len()]
    }
}

/// The id of a size set (`us`, `metric`, `din-18101`): a short ASCII name, kept inline so
/// the drawing's rules stay `Copy`.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct SizeSetId {
    len: u8,
    bytes: [u8; SizeSetId::MAX],
}

impl SizeSetId {
    /// The longest id there can be.
    pub const MAX: usize = 23;

    /// None if `id` is empty, too long or not plain ASCII.
    pub fn new(id: &str) -> Option<Self> {
        if id.is_empty() || id.len() > Self::MAX || !id.bytes().all(|b| b.is_ascii_graphic()) {
            return None;
        }
        let mut bytes = [0; Self::MAX];
        bytes[..id.len()].copy_from_slice(id.as_bytes());
        Some(Self {
            len: id.len() as u8,
            bytes,
        })
    }

    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.bytes[..usize::from(self.len)]).unwrap_or("")
    }
}

impl std::fmt::Debug for SizeSetId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SizeSetId({:?})", self.as_str())
    }
}

impl std::fmt::Display for SizeSetId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn where_an_opening_sits() {
        let mut o = Opening::new(WallId(1), 0, 900.0);
        assert_eq!(o.span_on(3000.0), (1050.0, 1950.0));
        o.at = OpeningAt::from_start(100.0);
        assert_eq!(o.span_on(3000.0), (100.0, 1000.0));
        o.at = OpeningAt::From {
            end: SegEnd::End,
            offset: 100.0,
            expr: None,
        };
        assert_eq!(o.span_on(3000.0), (2000.0, 2900.0));
    }

    #[test]
    fn a_jamb_fills_the_space_beside_the_leaf_unless_set() {
        let mut o = Opening::new(WallId(1), 0, 970.0);
        o.leaf = 900.0;
        assert_eq!(o.jamb_on(970.0, 100.0), (35.0, 100.0));
        o.jamb_width = Some(20.0);
        o.jamb_depth = Some(140.0);
        assert_eq!(o.jamb_on(970.0, 100.0), (20.0, 140.0));
        // Never more than half the cut; a depth of nothing is the wall's.
        o.jamb_width = Some(600.0);
        o.jamb_depth = Some(0.0);
        assert_eq!(o.jamb_on(970.0, 100.0), (485.0, 100.0));
    }

    #[test]
    fn swings_cycle_through_all_four() {
        let mut s = Opening::SWINGS[0];
        let mut seen = vec![s];
        for _ in 0..3 {
            s = Opening::next_swing(s.0, s.1);
            seen.push(s);
        }
        assert_eq!(seen, Opening::SWINGS);
        assert_eq!(Opening::next_swing(s.0, s.1), Opening::SWINGS[0]);
    }

    #[test]
    fn size_set_ids_are_short_names() {
        assert_eq!(SizeSetId::new("din-18101").unwrap().as_str(), "din-18101");
        assert!(SizeSetId::new("").is_none());
        assert!(SizeSetId::new("a very long name for a set").is_none());
        assert!(SizeSetId::new("us ").is_none());
    }
}
