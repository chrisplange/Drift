//! The built-in block library: doors, windows, kitchen, bath, furniture, lighting, and
//! laundry and utility items in US sizes.
//!
//! Every block is generated from its dimensions: one function per family takes that
//! family's sizes (`swing_door(width, wall, swing)`, `toilet(width, depth)`, …) and
//! each category lists its standard types as a table of those sizes. Nothing is entered per
//! size. Names are "Family – Type" (`Door – Single Swing – 36"`, `Washer – 27"`);
//! every type of a family shares its base point, so swapping one type for another keeps the
//! placement.
//!
//! Furniture and lighting families are parametric blocks (#610, [`par`]): one block for a
//! family, its sizes the block's types, and any other size a value typed on a copy. The
//! other categories are still one plain block for each size, but for the kitchen's:
//! parametric blocks with doors, drawn in Drift ([`cabinets`]).
//!
//! Conventions (block coordinates, in inches here, millimetres in the block):
//! - Plan view, the front facing down: a wall runs along the X axis and the room is below
//!   it (negative Y).
//! - Base points, the same for every type of a family:
//!   - Doors and openings: the hinge side (or left end) of the opening, on the room-side
//!     face of the wall. The opening runs along +X; the wall is above (0 to its thickness).
//!   - Windows: the left end of the opening on the room-side face of the wall.
//!   - Cabinets, appliances, counters, tubs, showers, washers and dryers: the back-left
//!     corner, on the wall.
//!   - Toilets, vanities, water heaters, beds, sofas, chairs, desks and dressers: the
//!     middle of the back, on the wall (a toilet or vanity stays on its plumbing line).
//!   - Tables and islands, free-standing: the centre.
//!   - Ceiling lights, fans, and floor and table lamps: the centre. Wall sconces: the
//!     middle of the back, on the wall.
//!   - Grab bars: the left end, on the wall.
//! - Swings are thin lines; things above the cut plane (wall cabinets, headers) are
//!   hidden lines; countertops have a light solid fill.
//! - What stands on the floor (kitchen, bath, furniture, laundry and utility, floor and
//!   table lamps) is opaque: a paper fill in every area its curves enclose hides a floor's
//!   hatch, the grid, or what is under it, as a dining table's top hides its chairs.
//!   Doors, windows, ceiling lights and what is drawn only in hidden lines are not (of a
//!   wall cabinet, only its knobs are).

mod bath;
pub mod cabinets;
mod doors;
mod furniture;
#[cfg(test)]
mod furniture_legacy;
pub mod hosted;
pub mod kinds;
mod kitchen;
mod lighting;
pub mod par;
pub mod sizes;
mod utility;
mod windows;

use std::sync::OnceLock;

use drift_core::blocks::AS_DRAWN;
use drift_core::{
    Appearance, Block, BlockId, BlockItem, Bounds, DVec2, Fill, FillKind, Instance, LineKind,
    LineType, LineWeight, Shape,
};

/// Millimetres in an inch.
pub const INCH: f64 = drift_core::units::MM_PER_INCH;

/// A category of the library, as the Blocks panel lists them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Category {
    Doors,
    Windows,
    Kitchen,
    Bath,
    Furniture,
    Lighting,
    Utility,
}

impl Category {
    pub const ALL: [Category; 7] = [
        Category::Doors,
        Category::Windows,
        Category::Kitchen,
        Category::Bath,
        Category::Furniture,
        Category::Lighting,
        Category::Utility,
    ];

    /// Whether its blocks stand on the floor, and so are opaque (see the module's notes).
    fn stands_on_floor(self) -> bool {
        matches!(
            self,
            Category::Kitchen | Category::Bath | Category::Furniture | Category::Utility
        )
    }

    pub fn label(self) -> &'static str {
        match self {
            Category::Doors => "Doors",
            Category::Windows => "Windows",
            Category::Kitchen => "Kitchen",
            Category::Bath => "Bath",
            Category::Furniture => "Furniture",
            Category::Lighting => "Lighting",
            Category::Utility => "Laundry and utility",
        }
    }
}

/// One type of a family in the library.
#[derive(Clone, Debug)]
pub struct Entry {
    pub category: Category,
    /// The family, e.g. "Door – Single Swing".
    pub family: &'static str,
    /// The type within the family, e.g. `36"`.
    pub type_name: String,
    /// What the library calls it: "Family – Type".
    pub name: String,
    /// The block a copy of it is a copy of. A plain block is named as the entry. A
    /// parametric family's block is shared by the family's types (`Bed – Two Pillows` for
    /// Full, Queen and King) and holds each as one of its sets.
    pub block: Block,
    /// The set of `block` a copy shows: one of its named types, or [`AS_DRAWN`].
    pub set: u32,
    /// The nominal size in inches (width along X, depth along Y), for checking the drawing.
    pub nominal: (f64, f64),
    /// For a family that comes in both: whether this is one of its metric sizes (a real
    /// metric size, not a US one converted) or one of its US sizes. `None`: the one size
    /// there is, for any drawing.
    pub metric: Option<bool>,
}

impl Entry {
    fn new(
        category: Category,
        family: &'static str,
        type_name: impl Into<String>,
        nominal: (f64, f64),
        sketch: Sketch,
    ) -> Self {
        let type_name = type_name.into();
        let name = format!("{family} – {type_name}");
        let mut sketch = sketch;
        if category.stands_on_floor()
            && sketch
                .items
                .iter()
                .any(|i| i.appearance.line_type != Some(LineType::Hidden))
        {
            sketch.opaque();
        }
        let block = sketch.block(name.clone());
        Self {
            category,
            family,
            type_name,
            name,
            block,
            set: AS_DRAWN,
            nominal,
            metric: None,
        }
    }

    /// A type of a parametric block: `set` of `block`.
    fn of_type(
        category: Category,
        family: &'static str,
        type_name: impl Into<String>,
        nominal: (f64, f64),
        block: Block,
        set: u32,
        metric: Option<bool>,
    ) -> Self {
        let type_name = type_name.into();
        Self {
            category,
            family,
            name: format!("{family} – {type_name}"),
            type_name,
            block,
            set,
            nominal,
            metric,
        }
    }

    /// The drawing the entry is a size of: its block when that has types, else its family
    /// (a door's, whose sizes are blocks of their own). Furniture that isn't parametric is
    /// a piece by itself: a dining chair and a task chair are of one family, not sizes of one
    /// chair.
    pub fn shape(&self) -> &str {
        if self.block.is_parametric() {
            &self.block.name
        } else if self.category == Category::Furniture {
            &self.name
        } else {
            self.family
        }
    }

    /// Which size of its [`Self::shape`] the entry is: its block's type (Queen), else the
    /// type within its family (`36"`).
    pub fn size(&self) -> &str {
        let ty = self.block.sets.get(&self.set);
        ty.map_or(&self.type_name, |t| &t.name)
    }

    /// The curves and fills a copy of the entry is drawn with.
    pub fn drawn(&self) -> (&[BlockItem], &[Fill]) {
        self.block.drawn(self.set)
    }

    /// The entry's extent, in block coordinates.
    pub fn bounds(&self) -> Bounds {
        self.block.bounds_of(self.set)
    }

    /// Whether the entry matches a search: every word is in its name, its block's name or
    /// its category.
    pub fn matches(&self, search: &str) -> bool {
        let hay = format!(
            "{} {} {}",
            self.name,
            self.block.name,
            self.category.label()
        )
        .to_lowercase();
        search
            .split_whitespace()
            .all(|w| hay.contains(&w.to_lowercase()))
    }
}

/// Every block in the library, by category and family.
pub fn all() -> &'static [Entry] {
    static LIBRARY: OnceLock<Vec<Entry>> = OnceLock::new();
    LIBRARY.get_or_init(|| {
        let mut v = doors::entries();
        v.extend(windows::entries());
        v.extend(kitchen::entries());
        v.extend(bath::entries());
        v.extend(furniture::entries());
        v.extend(lighting::entries());
        v.extend(utility::entries());
        v
    })
}

/// The blocks of each dining table that takes chairs at its ends, by [`end_index`]. The one
/// with none is in the library; the others are what a copy of it becomes when its end chairs
/// are ticked, and aren't listed.
pub fn end_chairs() -> &'static [[Block; 4]] {
    static TABLES: OnceLock<Vec<[Block; 4]>> = OnceLock::new();
    TABLES.get_or_init(furniture::end_chairs)
}

/// Which of a table's [`end_chairs`] blocks has a chair at its left and right `ends`.
pub fn end_index(ends: [bool; 2]) -> usize {
    usize::from(ends[0]) + 2 * usize::from(ends[1])
}

/// The library entry of a name ("Family – Type").
pub fn entry(name: &str) -> Option<&'static Entry> {
    all().iter().find(|e| e.name == name)
}

/// `entries` by [`Entry::shape`]: the sizes of each drawing together, in the order the first
/// of each comes.
pub fn by_shape<'a>(entries: &[&'a Entry]) -> Vec<Vec<&'a Entry>> {
    let mut at = std::collections::HashMap::new();
    let mut shapes: Vec<Vec<&'a Entry>> = Vec::new();
    for e in entries {
        let i = *at.entry(e.shape()).or_insert(shapes.len());
        if i == shapes.len() {
            shapes.push(Vec::new());
        }
        shapes[i].push(e);
    }
    shapes
}

/// The sizes a plain block comes in, each a block of its own: the entries of its family, or
/// none when it has no other size, or isn't in the library under this name. (A parametric
/// block has types instead.)
pub fn sizes_of(name: &str) -> Vec<&'static Entry> {
    let Some(this) = entry(name).filter(|e| !e.block.is_parametric()) else {
        return Vec::new();
    };
    let sizes: Vec<_> = all()
        .iter()
        .filter(|e| !e.block.is_parametric() && e.shape() == this.shape())
        .collect();
    if sizes.len() > 1 { sizes } else { Vec::new() }
}

/// A length in inches as it's named: `36"`, `17-1/2"`, `8'`.
/// A length in millimetres as a metric size is named: whole centimetres where it is (`160`),
/// else millimetres are said (`75 mm`). See [`metric`] and [`metric_by`].
fn metric_number(mm: f64) -> (String, bool) {
    let cm = mm / 10.0;
    if (cm - cm.round()).abs() < 1e-9 && cm >= 30.0 {
        (format!("{}", cm.round()), true)
    } else {
        (format!("{}", mm.round()), false)
    }
}

/// A metric size's name: `210 cm`, `150 mm`.
pub fn metric(mm: f64) -> String {
    let (n, cm) = metric_number(mm);
    format!("{n} {}", if cm { "cm" } else { "mm" })
}

/// A metric size's name, two ways: `160 × 200 cm`.
pub fn metric_by(w: f64, d: f64) -> String {
    match (metric_number(w), metric_number(d)) {
        ((a, true), (b, true)) => format!("{a} × {b} cm"),
        _ => format!("{} × {} mm", w.round(), d.round()),
    }
}

pub fn inches(v: f64) -> String {
    let whole = v.trunc();
    let frac = ((v - whole) * 8.0).round() as i64;
    let frac = match frac {
        0 => String::new(),
        8 => return inches(whole + 1.0),
        n => {
            let g = gcd(n, 8);
            format!("-{}/{}", n / g, 8 / g)
        }
    };
    format!("{}{frac}\"", whole as i64)
}

fn gcd(a: i64, b: i64) -> i64 {
    if b == 0 { a } else { gcd(b, a % b) }
}

/// How a curve is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pen {
    /// The layer's line.
    Normal,
    /// The thinnest line: swings, glass, bedding.
    Thin,
    /// Hidden: above the cut plane or under a counter.
    Hidden,
}

impl Pen {
    /// How a curve drawn with the pen looks.
    pub fn appearance(self) -> Appearance {
        match self {
            Pen::Normal => Appearance::default(),
            Pen::Thin => Appearance {
                weight: Some(LineWeight::HAIRLINE),
                ..Appearance::default()
            },
            Pen::Hidden => Appearance {
                line_type: Some(LineType::Hidden),
                weight: Some(LineWeight::HAIRLINE),
                ..Appearance::default()
            },
        }
    }
}

/// Curves drawn in inches, kept as a block's items in millimetres.
#[derive(Clone, Debug, Default)]
pub struct Sketch {
    items: Vec<BlockItem>,
    fills: Vec<Fill>,
    pen: Option<Pen>,
}

fn p(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y) * INCH
}

impl Sketch {
    pub fn new() -> Self {
        Self::default()
    }

    /// Draw what follows with `pen`.
    pub fn pen(&mut self, pen: Pen) -> &mut Self {
        self.pen = Some(pen);
        self
    }

    fn push(&mut self, shape: Shape) -> &mut Self {
        let appearance = self.pen.unwrap_or(Pen::Normal).appearance();
        self.items.push(BlockItem {
            hidden: false,
            shape,
            style: LineKind::Solid,
            appearance,
            under: false,
        });
        self
    }

    pub fn line(&mut self, a: (f64, f64), b: (f64, f64)) -> &mut Self {
        self.push(Shape::Line {
            a: p(a.0, a.1),
            b: p(b.0, b.1),
        })
    }

    /// Lines through `points`, in order.
    pub fn polyline(&mut self, points: &[(f64, f64)]) -> &mut Self {
        for w in points.windows(2) {
            self.line(w[0], w[1]);
        }
        self
    }

    /// A rectangle between two corners.
    pub fn rect(&mut self, x0: f64, y0: f64, x1: f64, y1: f64) -> &mut Self {
        self.polyline(&[(x0, y0), (x1, y0), (x1, y1), (x0, y1), (x0, y0)])
    }

    /// A rectangle with rounded corners of radius `r`.
    pub fn rounded(&mut self, x0: f64, y0: f64, x1: f64, y1: f64, r: f64) -> &mut Self {
        self.rounded_sides(x0, y0, x1, y1, r, true)
    }

    /// [`rounded`](Self::rounded) without the straight part of its top side: for a shape
    /// whose top lies on another's side, which draws it (a curve drawn twice counts as
    /// overlapping, #354).
    pub fn rounded_open_top(&mut self, x0: f64, y0: f64, x1: f64, y1: f64, r: f64) -> &mut Self {
        self.rounded_sides(x0, y0, x1, y1, r, false)
    }

    fn rounded_sides(
        &mut self,
        x0: f64,
        y0: f64,
        x1: f64,
        y1: f64,
        r: f64,
        top: bool,
    ) -> &mut Self {
        let (x0, x1) = (x0.min(x1), x0.max(x1));
        let (y0, y1) = (y0.min(y1), y0.max(y1));
        let r = r.min((x1 - x0) / 2.0).min((y1 - y0) / 2.0);
        if r <= 0.0 {
            if !top {
                return self.polyline(&[(x1, y1), (x1, y0), (x0, y0), (x0, y1)]);
            }
            return self.rect(x0, y0, x1, y1);
        }
        let straight = |s: &mut Self, a: (f64, f64), b: (f64, f64)| {
            if (a.0 - b.0).abs() + (a.1 - b.1).abs() > 1e-9 {
                s.line(a, b);
            }
        };
        straight(self, (x0 + r, y0), (x1 - r, y0));
        self.arc((x1 - r, y0 + r), r, -90.0, 90.0);
        straight(self, (x1, y0 + r), (x1, y1 - r));
        self.arc((x1 - r, y1 - r), r, 0.0, 90.0);
        if top {
            straight(self, (x1 - r, y1), (x0 + r, y1));
        }
        self.arc((x0 + r, y1 - r), r, 90.0, 90.0);
        straight(self, (x0, y1 - r), (x0, y0 + r));
        self.arc((x0 + r, y0 + r), r, 180.0, 90.0)
    }

    /// A counter-clockwise arc from `start` degrees over `sweep` degrees.
    pub fn arc(&mut self, c: (f64, f64), r: f64, start: f64, sweep: f64) -> &mut Self {
        self.push(Shape::Arc {
            center: p(c.0, c.1),
            radius: r * INCH,
            start: start.to_radians(),
            sweep: sweep.to_radians(),
        })
    }

    pub fn circle(&mut self, c: (f64, f64), r: f64) -> &mut Self {
        self.push(Shape::Circle {
            center: p(c.0, c.1),
            radius: r * INCH,
        })
    }

    /// An ellipse with half-widths `rx` across and `ry` up.
    pub fn ellipse(&mut self, c: (f64, f64), rx: f64, ry: f64) -> &mut Self {
        if (rx - ry).abs() < 1e-9 {
            return self.circle(c, rx);
        }
        let (major, minor) = if rx >= ry {
            (DVec2::X * rx * INCH, ry * INCH)
        } else {
            (DVec2::Y * ry * INCH, rx * INCH)
        };
        self.push(Shape::Ellipse {
            center: p(c.0, c.1),
            major,
            minor,
            start: 0.0,
            sweep: std::f64::consts::TAU,
        })
    }

    /// A light solid fill of the area around `seed`.
    pub fn fill(&mut self, seed: (f64, f64)) -> &mut Self {
        let mut f = Fill::new(Vec::new(), p(seed.0, seed.1), FillKind::Solid);
        f.opacity = 0.12;
        self.fills.push(f);
        self
    }

    /// A paper fill in every area the curves enclose, under the sketch's own fills: what is
    /// beneath a copy doesn't show through it.
    fn opaque(&mut self) {
        let shapes = BlockItem::outlines(&self.items, false);
        let regions = drift_geom::regions::regions(&shapes);
        let papers: Vec<Fill> = regions
            .iter()
            .filter_map(|r| inside(&regions, r))
            .map(|seed| Fill::new(Vec::new(), seed, FillKind::Paper))
            .collect();
        self.fills.splice(0..0, papers);
    }

    /// Another sketch's curves and fills, turned by `angle` degrees about its base point
    /// and moved to `at`.
    pub fn place(&mut self, other: &Sketch, at: (f64, f64), angle: f64) -> &mut Self {
        let mut i = Instance::new(BlockId(0), p(at.0, at.1));
        i.angle = angle;
        for item in &other.items {
            self.items.push(BlockItem {
                shape: i.apply_shape(&item.shape),
                ..*item
            });
        }
        for f in &other.fills {
            self.fills.push(i.apply_fill(f));
        }
        self
    }

    pub fn block(self, name: String) -> Block {
        Block {
            name,
            items: self.items,
            fills: self.fills,
            profile: false,
            ..Default::default()
        }
    }
}

/// A point well inside `region`, one of `regions`: of a grid over its box, the point that
/// finds it (as a fill's seed finds its area) farthest from its outline.
fn inside(
    regions: &[drift_geom::regions::Region],
    region: &drift_geom::regions::Region,
) -> Option<DVec2> {
    const STEPS: usize = 32;
    // (Coarser than a region's own outline: the point found is checked against that.)
    let rings: Vec<Vec<DVec2>> = std::iter::once(&region.outer)
        .chain(&region.holes)
        .map(|l| l.polygon(0.5))
        .collect();
    let clearance = |q: DVec2| {
        rings
            .iter()
            .flat_map(|ring| ring.iter().zip(ring.iter().cycle().skip(1)))
            .map(|(&a, &b)| {
                let ab = b - a;
                let t = ((q - a).dot(ab) / ab.length_squared().max(1e-12)).clamp(0.0, 1.0);
                q.distance(a + ab * t)
            })
            .fold(f64::INFINITY, f64::min)
    };
    let in_rings = |q: DVec2| {
        drift_core::polygon::winding(&rings[0], q) != 0
            && rings[1..]
                .iter()
                .all(|h| drift_core::polygon::winding(h, q) == 0)
    };
    let b = region.bounds;
    let size = b.max - b.min;
    let mut best: Option<(f64, DVec2)> = None;
    for i in 0..STEPS {
        for j in 0..STEPS {
            let f = DVec2::new(i as f64 + 0.5, j as f64 + 0.5) / STEPS as f64;
            let q = b.min + size * f;
            if !in_rings(q) {
                continue;
            }
            let c = clearance(q);
            if best.is_none_or(|(bc, _)| c > bc) {
                best = Some((c, q));
            }
        }
    }
    best.map(|(_, q)| q).filter(|&q| {
        drift_geom::regions::region_at(regions, q).is_some_and(|r| std::ptr::eq(r, region))
    })
}

#[cfg(test)]
mod overhang_tests;

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn inch_names() {
        assert_eq!(inches(36.0), "36\"");
        assert_eq!(inches(17.5), "17-1/2\"");
        assert_eq!(inches(4.75), "4-3/4\"");
        assert_eq!(inches(1.999), "2\"");
    }

    /// Each drawing's sizes are together, whatever is listed between them, and told apart.
    #[test]
    fn a_drawings_sizes_are_listed_together() {
        let lib: Vec<&Entry> = all().iter().collect();
        let shapes = by_shape(&lib);
        assert_eq!(shapes.iter().map(Vec::len).sum::<usize>(), lib.len());
        let names: BTreeSet<&str> = shapes.iter().map(|s| s[0].shape()).collect();
        assert_eq!(names.len(), shapes.len());
        for sizes in &shapes {
            assert!(sizes.iter().all(|e| e.shape() == sizes[0].shape()));
            assert!(sizes.iter().all(|e| e.category == sizes[0].category));
            let named: BTreeSet<&str> = sizes.iter().map(|e| e.size()).collect();
            assert_eq!(named.len(), sizes.len(), "{}", sizes[0].shape());
            // Two blocks with types are never one drawing.
            if sizes[0].block.is_parametric() {
                assert!(sizes.iter().all(|e| e.block.name == sizes[0].block.name));
            }
        }
        let doors: Vec<_> = shapes
            .iter()
            .filter(|s| s[0].category == Category::Doors)
            .collect();
        assert_eq!(doors.len(), 9);
        // A door's sizes are blocks of their own; a bed's are types of its block.
        assert!(sizes_of("Door – Single Swing – 36\"").len() > 3);
        assert!(sizes_of("Bed – Queen").is_empty());
        assert!(sizes_of("Shed").is_empty());
        // Chairs are of one family and drawn apart: none is a size of another.
        for chair in ["Dining", "Lounge", "Task", "Desk"] {
            let name = format!("Chair – {chair}");
            assert!(sizes_of(&name).is_empty());
            let sizes = shapes.iter().find(|s| s[0].name == name).expect(&name);
            assert_eq!(sizes.len(), 1, "{name}");
        }
    }

    #[test]
    fn library_blocks_are_named_sized_and_filled() {
        let lib = all();
        assert!(lib.len() > 100, "{}", lib.len());
        let names: BTreeSet<&str> = lib.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names.len(), lib.len(), "names are unique");
        for c in Category::ALL {
            assert!(lib.iter().any(|e| e.category == c), "{c:?}");
        }
        for e in lib {
            let (items, fills) = e.drawn();
            let name = &e.name;
            assert!(!items.is_empty(), "{name}");
            assert_eq!(*name, format!("{} – {}", e.family, e.type_name));
            assert_eq!(
                name.matches(" – ").count(),
                e.family.matches(" – ").count() + 1
            );
            // A plain block is named as its entry; a parametric one holds the entry's set.
            if e.block.is_parametric() {
                assert!(
                    e.set == AS_DRAWN || e.block.sets.contains_key(&e.set),
                    "{name}"
                );
            } else {
                assert_eq!(e.block.name, *name);
                assert_eq!(e.set, AS_DRAWN);
            }
            // The drawing covers its nominal size, and not much more (swings and chairs
            // reach out further, but not beyond twice the size).
            let bb = e.bounds();
            let size = (bb.max - bb.min) / INCH;
            let (w, d) = e.nominal;
            let (lo, hi) = (size.x.min(size.y), size.x.max(size.y));
            let (nlo, nhi) = (w.min(d), w.max(d));
            assert!(
                hi >= nhi - 0.01 && lo >= nlo - 0.01,
                "{name}: {size:?} smaller than {:?}",
                e.nominal
            );
            assert!(
                hi <= 2.0 * nhi + 30.0 && lo <= 2.0 * nhi + 30.0,
                "{name}: {size:?} much larger than {:?}",
                e.nominal
            );
            // The base point is on or in the drawing's box.
            assert!(
                bb.min.x <= 1e-6 && bb.min.y <= 1e-6 && bb.max.x >= -1e-6 && bb.max.y >= -1e-6,
                "{name}: base point outside {bb:?}"
            );
            // Every fill finds its area among the block's curves.
            if !fills.is_empty() {
                let areas = crate::blocks::ItemAreas::of(items);
                for f in fills.iter().filter(|f| !f.hidden) {
                    assert!(
                        areas.at(f).is_some(),
                        "{name}: fill at {:?} finds no area",
                        f.seed
                    );
                }
            }
        }
    }

    #[test]
    fn what_stands_on_the_floor_is_opaque() {
        // Every area of every size of what stands on the floor has a paper fill of its own,
        // and nothing else has one but a countertop's light fill. The chairs tucked under a
        // table's top too: each of their areas, among their own curves, has a paper fill
        // under the top's.
        let mut opaque = 0;
        let mut tucked = 0;
        for e in all() {
            let (items, fills) = e.drawn();
            let name = &e.name;
            let papers: Vec<&Fill> = fills
                .iter()
                .filter(|f| f.kind == FillKind::Paper && !f.hidden)
                .collect();
            let floor = (e.category.stands_on_floor()) || e.family.contains("Lamp");
            if e.family == "Wall Cabinet" {
                // (Its knobs are: see `cabinets`.)
                continue;
            }
            if !floor {
                assert!(papers.is_empty(), "{name}");
                continue;
            }
            opaque += 1;
            let areas = crate::blocks::ItemAreas::of(items);
            assert!(!areas.over.is_empty(), "{name}");
            for under in [false, true] {
                let regions = areas.for_fill(under);
                tucked += usize::from(under && !regions.is_empty());
                for (k, r) in regions.iter().enumerate() {
                    let filled = papers.iter().filter(|f| {
                        f.under == under && areas.at(f).is_some_and(|at| std::ptr::eq(at, r))
                    });
                    assert_eq!(
                        filled.count(),
                        1,
                        "{name}: area {k} (under: {under}) at {:?} has no paper fill, or                          more than one",
                        r.centroid / INCH
                    );
                }
            }
            // Those under come first, then the rest, under its other fills.
            let first_over = fills.iter().position(|f| !f.under);
            assert!(
                first_over.is_none_or(|i| fills[i..].iter().all(|f| !f.under)),
                "{name}"
            );
            let first_other = fills.iter().position(|f| f.kind != FillKind::Paper);
            assert!(
                first_other.is_none_or(|i| fills[i..].iter().all(|f| f.kind != FillKind::Paper)),
                "{name}"
            );
        }
        assert!(opaque > 80, "{opaque}");
        // (Every size of the dining and round tables.)
        assert!(tucked >= 10, "{tucked}");
    }

    #[test]
    fn families_share_their_base_point() {
        // Every type of a family sits the same way on its base point: either its back on
        // the same line (doors and windows on the wall face, beds against the head wall)
        // or centred on it (tables, islands).
        let mut by_family: std::collections::BTreeMap<&str, Vec<&Entry>> = Default::default();
        for e in all() {
            by_family.entry(e.family).or_default().push(e);
        }
        for (family, entries) in by_family {
            // Swings (thin lines) reach out by the size; leave them out.
            let top = |e: &Entry| {
                e.drawn()
                    .0
                    .iter()
                    .filter(|i| i.appearance.weight != Some(LineWeight::HAIRLINE))
                    .map(|i| i.shape.bounds().max.y)
                    .fold(f64::MIN, f64::max)
            };
            let tops: BTreeSet<i64> = entries
                .iter()
                .map(|e| (top(e) / INCH * 8.0).round() as i64)
                .collect();
            let centred = entries
                .iter()
                .all(|e| e.bounds().center().length() / INCH < 0.5);
            assert!(
                tops.len() == 1 || centred,
                "{family}: the back moves between types: {tops:?}"
            );
        }
    }

    /// Placed and exploded (as Edit block and Explode make them curves), no library block
    /// has a curve on top of another: the status bar's overlap warning would show for a
    /// drawing that only uses library blocks (#354).
    #[test]
    fn no_library_block_has_overlapping_curves() {
        let mut found = Vec::new();
        for e in all() {
            let mut ed = crate::editor::Editor::new(drift_core::Document::new());
            ed.place_library(e, drift_core::DVec2::ZERO, 0.0, false);
            ed.selected_instances = ed.doc.instances().map(|(id, _)| id).collect();
            ed.explode_selected();
            assert!(ed.doc.instances().next().is_none(), "{}", e.name);
            let n = ed.overlapping().len();
            if n > 0 {
                found.push(format!("{} ({n})", e.name));
            }
        }
        assert!(found.is_empty(), "overlapping curves in {found:?}");
    }

    /// Points along a library curve, on it: its ends and evenly between.
    fn samples(shape: &drift_core::Shape) -> Vec<drift_core::DVec2> {
        use drift_core::{DVec2, Shape};
        let n = 64;
        let t = (0..=n).map(move |k| k as f64 / n as f64);
        match *shape {
            Shape::Line { a, b } => t.map(|t| a.lerp(b, t)).collect(),
            Shape::Arc {
                center,
                radius,
                start,
                sweep,
            } => t
                .map(|t| center + DVec2::from_angle(start + sweep * t) * radius)
                .collect(),
            Shape::Circle { center, radius } => t
                .map(|t| center + DVec2::from_angle(std::f64::consts::TAU * t) * radius)
                .collect(),
            ref other => panic!("not in the redraw: {other:?}"),
        }
    }

    /// The blocks redrawn so that no side is drawn twice (#354) draw exactly what they drew
    /// before, pen by pen: every point along each curve they had (as `testdata/redraw-354.txt`
    /// keeps them, from before the redraw) lies on a curve they have now with the same style
    /// and look, and the reverse, within 1e-6 mm.
    #[test]
    fn blocks_redrawn_for_overlaps_draw_the_same() {
        use drift_core::{DVec2, Shape};
        const TOLERANCE: f64 = 1e-6;
        let text = include_str!("testdata/redraw-354.txt");
        let mut before: Vec<(String, Vec<(Shape, String)>)> = Vec::new();
        for line in text.lines() {
            if let Some(name) = line.strip_prefix("entry ") {
                before.push((name.to_owned(), Vec::new()));
                continue;
            }
            let (shape, pen) = line.split_once(" # ").expect("pen");
            let mut f = shape.split(' ');
            let kind = f.next().expect("kind");
            let v: Vec<f64> = f.map(|x| x.parse().expect("number")).collect();
            let shape = match kind {
                "L" => Shape::Line {
                    a: DVec2::new(v[0], v[1]),
                    b: DVec2::new(v[2], v[3]),
                },
                "A" => Shape::Arc {
                    center: DVec2::new(v[0], v[1]),
                    radius: v[2],
                    start: v[3],
                    sweep: v[4],
                },
                "C" => Shape::Circle {
                    center: DVec2::new(v[0], v[1]),
                    radius: v[2],
                },
                other => panic!("{other}"),
            };
            before
                .last_mut()
                .expect("entry")
                .1
                .push((shape, pen.to_owned()));
        }
        assert_eq!(before.len(), 23);
        let pen = |i: &drift_core::BlockItem| format!("{:?}|{:?}", i.style, i.appearance);
        // Every point of `from` lies on some curve of `onto` with its pen.
        let covered = |from: &[(Shape, String)], onto: &[(Shape, String)]| -> Option<String> {
            for (shape, p) in from {
                for at in samples(shape) {
                    let near = onto
                        .iter()
                        .filter(|(_, q)| q == p)
                        .map(|(s, _)| drift_geom::distance(s, at))
                        .fold(f64::INFINITY, f64::min);
                    if near > TOLERANCE {
                        return Some(format!("{shape:?} at {at} is {near} mm off ({p})"));
                    }
                }
            }
            None
        };
        for (name, old) in &before {
            let e = entry(name).unwrap_or_else(|| panic!("{name} is gone"));
            let now: Vec<(Shape, String)> = e.drawn().0.iter().map(|i| (i.shape, pen(i))).collect();
            if let Some(miss) = covered(old, &now) {
                panic!("{name}: a curve it drew is gone: {miss}");
            }
            if let Some(miss) = covered(&now, old) {
                panic!("{name}: draws something new: {miss}");
            }
        }
    }

    /// Why two drawings of a block differ, pen by pen: a point along a curve of one that is
    /// on no curve of the other with the same style and look, within `tolerance` mm.
    fn difference(a: &[BlockItem], b: &[BlockItem], tolerance: f64) -> Option<String> {
        let pen = |i: &BlockItem| format!("{:?}|{:?}", i.style, i.appearance);
        let covered = |from: &[BlockItem], onto: &[BlockItem]| -> Option<String> {
            for item in from {
                for at in samples(&item.shape) {
                    let near = onto
                        .iter()
                        .filter(|o| pen(o) == pen(item))
                        .map(|o| drift_geom::distance(&o.shape, at))
                        .fold(f64::INFINITY, f64::min);
                    if near > tolerance {
                        return Some(format!("{:?} at {at} is {near} mm off", item.shape));
                    }
                }
            }
            None
        };
        covered(a, b)
            .map(|m| format!("gone: {m}"))
            .or_else(|| covered(b, a).map(|m| format!("new: {m}")))
    }

    /// The furniture families as parametric blocks (#610) draw what the library drew when
    /// every size was a block of its own: each size, both as the family's block keeps it
    /// (worked out from the formulas) and as the block's sketch solves to it from the size
    /// the block is drawn in, has the curves the old generator drew for it, pen by pen,
    /// within 1e-6 mm. So no symbol changed shape, and a size typed on a copy lands where
    /// the formulas say.
    #[test]
    fn parametric_furniture_draws_what_each_size_drew() {
        const TOLERANCE: f64 = 1e-6;
        // (The dining chair and tables were drawn anew for restaurants since.)
        let redrawn = |name: &str| {
            name == "Chair – Dining"
                || name == "Chair – Task"
                || name.starts_with("Dining Table – ")
                || name.starts_with("Desk – ")
        };
        let mut old = furniture_legacy::entries();
        old.retain(|e| !redrawn(&e.name));
        let new = all()
            .iter()
            .filter(|e| e.category == Category::Furniture && e.metric != Some(true))
            .filter(|e| !redrawn(&e.name))
            .count();
        assert_eq!(old.len(), new, "a size for a size");
        for o in &old {
            let name = &o.name;
            let e = entry(name).unwrap_or_else(|| panic!("{name} is gone"));
            assert_eq!(e.family, o.family, "{name}");
            assert_eq!(e.nominal, o.nominal, "{name}");
            let sketch = e.block.sketch.as_ref().unwrap_or_else(|| panic!("{name}"));
            if let Some(d) = difference(&o.block.items, e.drawn().0, TOLERANCE) {
                panic!("{name}, as the block keeps it: {d}");
            }
            let values = e
                .block
                .sets
                .get(&e.set)
                .map(|s| s.values.clone())
                .unwrap_or_default();
            let solved = crate::parametric::draw_with(sketch, &values)
                .unwrap_or_else(|err| panic!("{name} can't be solved: {err}"));
            if let Some(d) = difference(&o.block.items, &solved, TOLERANCE) {
                panic!("{name}, solved from the sketch: {d}");
            }
            // Curve for curve with what the block keeps (a fill is carried by curve).
            assert_eq!(solved.len(), e.drawn().0.len(), "{name}");
            for (a, b) in solved.iter().zip(e.drawn().0) {
                let (a, b) = (a.shape.bounds(), b.shape.bounds());
                assert!(
                    (a.min - b.min).length() < TOLERANCE && (a.max - b.max).length() < TOLERANCE,
                    "{name}: its curves are in another order"
                );
            }
        }
    }

    /// Every parametric family's sketch is fully defined, with nothing redundant and
    /// nothing in conflict, and each of its types has a name of its own.
    #[test]
    fn parametric_families_are_fully_defined() {
        let mut seen = BTreeSet::new();
        for e in all().iter().filter(|e| e.block.is_parametric()) {
            if !seen.insert(e.block.name.as_str()) {
                continue;
            }
            let name = &e.block.name;
            let sketch = e.block.sketch.as_ref().expect("parametric");
            let report = drift_solver::analyze(sketch);
            assert!(report.converged && report.conflicts.is_empty(), "{name}");
            assert_eq!(report.dof, Some(0), "{name}");
            assert!(
                report.redundant.is_empty(),
                "{name}: {:?}",
                report.redundant
            );
            assert_eq!(report.dependent_equations, 0, "{name}");
            assert!(sketch.variables().next().is_some(), "{name} has no values");
            let types: BTreeSet<&str> = e.block.sets.values().map(|s| s.name.as_str()).collect();
            assert_eq!(types.len(), e.block.sets.len(), "{name}");
            assert!(!types.contains(""), "{name}");
            assert!(e.block.sets.values().all(|s| s.failed.is_none()), "{name}");
        }
        // Each type, solved from its block's sketch, is what the block keeps for it.
        for e in all().iter().filter(|e| e.block.is_parametric()) {
            let name = &e.name;
            let sketch = e.block.sketch.as_ref().expect("parametric");
            let values = e
                .block
                .sets
                .get(&e.set)
                .map(|s| s.values.clone())
                .unwrap_or_default();
            let solved = crate::parametric::draw_with(sketch, &values)
                .unwrap_or_else(|err| panic!("{name} can't be solved: {err}"));
            assert_eq!(solved.len(), e.drawn().0.len(), "{name}");
            if let Some(d) = difference(e.drawn().0, &solved, 1e-6) {
                panic!("{name}, solved from the sketch: {d}");
            }
        }
        // Furniture and lighting are all parametric, but for the dining and task chairs,
        // real chairs of one size; so are kitchen cabinets and appliances, and nothing else is yet.
        for e in all() {
            assert_eq!(
                e.block.is_parametric(),
                matches!(e.category, Category::Furniture | Category::Lighting)
                    && e.name != "Chair – Dining"
                    && e.name != "Chair – Task"
                    || (e.category == Category::Kitchen && e.family != "Island"),
                "{}",
                e.name
            );
        }
    }

    fn editor() -> crate::editor::Editor {
        crate::editor::Editor::new(drift_core::Document::new())
    }

    /// The type the editor's one picked copy shows, by name.
    fn shown_type(ed: &crate::editor::Editor) -> Option<String> {
        let t = ed.copy_type()?;
        (t.id.is_some() && !t.mixed).then_some(t.name)
    }

    /// Placing two sizes of a family places two copies of one block, each showing its
    /// type; a copy's type is switched in one undo step; a value typed on a copy makes it
    /// custom, and the type's own values typed back make it that type again.
    #[test]
    fn a_library_size_is_a_type_of_its_familys_block() {
        let mut ed = editor();
        let queen = entry("Bed – Queen").expect("queen");
        let king = entry("Bed – King").expect("king");
        let block = ed.place_library(queen, DVec2::ZERO, 0.0, false);
        assert_eq!(
            ed.place_library(king, DVec2::new(5000.0, 0.0), 0.0, false),
            block
        );
        assert_eq!(ed.doc.blocks().count(), 1);
        assert_eq!(ed.doc.block(block).unwrap().name, "Bed – Two Pillows");
        let copies: Vec<_> = ed.doc.instances().map(|(id, i)| (id, *i)).collect();
        assert_eq!(copies.len(), 2);
        assert_ne!(copies[0].1.set, copies[1].1.set);
        let width = |ed: &crate::editor::Editor, copy| {
            let b = ed.instance_bounds(copy);
            (b.max.x - b.min.x) / INCH
        };
        assert!((width(&ed, copies[0].0) - 60.0).abs() < 1e-6);
        assert!((width(&ed, copies[1].0) - 76.0).abs() < 1e-6);
        // The king (picked, as the one just placed) lists the block's types and shows its
        // own.
        let types: Vec<(u32, String)> = ed
            .doc
            .block(block)
            .unwrap()
            .types()
            .into_iter()
            .map(|(id, t)| (id, t.name.clone()))
            .collect();
        let names: Vec<&str> = types.iter().map(|(_, n)| n.as_str()).collect();
        // (A metric drawing: its metric sizes first, then the US ones.)
        assert_eq!(
            names,
            [
                "140 × 200 cm",
                "160 × 200 cm",
                "180 × 200 cm",
                "200 × 200 cm",
                "Full",
                "Queen",
                "King",
                "California King"
            ]
        );
        assert_eq!(shown_type(&ed).as_deref(), Some("King"));
        // Switched to another type: one step, and only this copy.
        let steps = ed.history.undo_label().map(str::to_owned);
        let cal = types[7].0;
        ed.set_copy_type(Some(cal)).unwrap();
        assert_eq!(shown_type(&ed).as_deref(), Some("California King"));
        assert!((width(&ed, copies[1].0) - 72.0).abs() < 1e-6);
        assert!((width(&ed, copies[0].0) - 60.0).abs() < 1e-6);
        ed.undo();
        assert_eq!(ed.history.undo_label().map(str::to_owned), steps);
        assert_eq!(shown_type(&ed).as_deref(), Some("King"));
        // A width of its own: still a king, changed, and the block's types are all there.
        let var = ed
            .copy_values()
            .into_iter()
            .find(|v| v.name == "Width")
            .expect("Width");
        ed.set_copy_value(var.variable, "70 in").unwrap();
        assert!((width(&ed, copies[1].0) - 70.0).abs() < 1e-6);
        let t = ed.copy_type().unwrap();
        assert!(t.own && !t.mixed);
        assert_eq!(t.name, "King");
        assert_eq!(ed.doc.block(block).unwrap().types().len(), 8);
        // The base point stays the middle of the back, whatever the width.
        let b = ed.instance_bounds(copies[1].0);
        assert!((b.center().x - 5000.0).abs() < 1e-6 && b.max.y.abs() < 1e-6);
        // The king's own width (as the block writes it, in the drawing's units) typed
        // back: the copy follows its type again.
        let kings =
            ed.doc.block(block).unwrap().sets[&copies[1].1.set].values[&var.variable].clone();
        ed.set_copy_value(var.variable, &kings).unwrap();
        let t = ed.copy_type().unwrap();
        assert!(!t.own && t.name == "King");
        assert_eq!(ed.doc.instance(copies[1].0).unwrap().set, copies[1].1.set);
        assert!((width(&ed, copies[1].0) - 76.0).abs() < 1e-6);
        // No type: the block as it is drawn (a full).
        ed.set_copy_type(None).unwrap();
        assert_eq!(shown_type(&ed), None);
        assert!((width(&ed, copies[1].0) - 54.0).abs() < 1e-6);
    }

    /// A library block edited in place and finished with nothing done is the block it was:
    /// its sketch (base point reference and all) still fully defined, every type as it
    /// was, and the reference never one of its curves.
    #[test]
    fn a_library_block_survives_edit_block() {
        for name in [
            "Bed – Queen",
            "Dining Table – 8 Seats Round 60\"",
            "Wall Sconce – 6\"",
        ] {
            let mut ed = editor();
            let e = entry(name).expect(name);
            let block = ed.place_library(e, DVec2::new(300.0, 200.0), 0.0, false);
            let copy = ed.doc.instances().next().map(|(id, _)| id).unwrap();
            let before = ed.doc.block(block).cloned().unwrap();
            ed.edit_block(copy);
            assert!(ed.block_edit.is_some(), "{name}: {:?}", ed.out.notice);
            ed.finish_block_edit();
            assert!(ed.block_edit.is_none(), "{name}");
            let after = ed.doc.block(block).cloned().unwrap();
            let sketch = after
                .sketch
                .as_ref()
                .unwrap_or_else(|| panic!("{name}: plain"));
            let report = drift_solver::analyze(sketch);
            assert_eq!(report.dof, Some(0), "{name}");
            assert!(report.conflicts.is_empty(), "{name}");
            assert_eq!(after.items.len(), before.items.len(), "{name}");
            assert!(
                after
                    .items
                    .iter()
                    .all(|i| !matches!(i.shape, Shape::Point(_))),
                "{name}: the base point reference is drawn"
            );
            assert!(
                difference(&before.items, &after.items, 1e-6).is_none(),
                "{name}"
            );
            assert_eq!(after.sets.len(), before.sets.len(), "{name}");
            for (id, set) in &after.sets {
                assert!(set.failed.is_none(), "{name}: {}", set.name);
                assert_eq!(set.name, before.sets[id].name);
                if let Some(d) = difference(&before.sets[id].items, &set.items, 1e-6) {
                    panic!("{name}, {}: {d}", set.name);
                }
            }
            // The copy still shows its type.
            ed.selected_instances = [copy].into();
            let was = e.block.sets.get(&e.set).map(|s| s.name.clone());
            assert_eq!(shown_type(&ed), was, "{name}");
        }
    }

    /// A drawing with library blocks saved and opened again has the same blocks: sketch,
    /// types and the copies' types.
    #[test]
    fn library_blocks_are_saved_with_their_types() {
        let mut ed = editor();
        ed.place_library(entry("Bed – King").unwrap(), DVec2::ZERO, 0.0, false);
        ed.place_library(
            entry("Table Lamp – 16\"").unwrap(),
            DVec2::new(3000.0, 0.0),
            0.0,
            false,
        );
        let text = drift_io::save(&ed.doc, &Default::default());
        let (loaded, _) = drift_io::load(&text).expect("loads");
        let blocks = |doc: &drift_core::Document| -> Vec<Block> {
            doc.blocks().map(|(_, b)| b.clone()).collect()
        };
        let (was, now) = (blocks(&ed.doc), blocks(&loaded));
        assert_eq!(was.len(), 2);
        assert_eq!(now.len(), 2);
        for (a, b) in was.iter().zip(&now) {
            assert_eq!(a.name, b.name);
            assert_eq!(a.items, b.items, "{}", a.name);
            assert_eq!(a.sets, b.sets, "{}", a.name);
            let sketch = b.sketch.as_ref().expect("the sketch is saved");
            assert_eq!(drift_solver::analyze(sketch).dof, Some(0), "{}", a.name);
            assert_eq!(
                crate::parametric::sketch_items(sketch).len(),
                b.items.len(),
                "{}",
                a.name
            );
        }
        let sets = |doc: &drift_core::Document| -> Vec<u32> {
            doc.instances().map(|(_, i)| i.set).collect()
        };
        assert_eq!(sets(&ed.doc), sets(&loaded));
    }

    /// A drawing from before the families were parametric keeps its blocks: a plain
    /// `Bed – Queen` stays as it is beside the family's block, and a plain block that has
    /// the name a family's block now has (`Chair – Desk`) is the one placed.
    #[test]
    fn a_drawings_old_plain_blocks_are_kept() {
        let old: Vec<Entry> = furniture_legacy::entries();
        let plain = |name: &str| -> Block {
            old.iter()
                .find(|e| e.name == name)
                .map(|e| e.block.clone())
                .unwrap_or_else(|| panic!("{name}"))
        };
        let mut ed = editor();
        ed.doc.begin();
        let queen = ed.doc.add_block(plain("Bed – Queen"));
        let chair = ed.doc.add_block(plain("Chair – Desk"));
        ed.commit("An old drawing's blocks");
        ed.place_instance(queen, DVec2::ZERO, 0.0, false);
        let kept = ed.doc.block(queen).cloned();
        // The library's queen is a type of the family's block, added beside the old one.
        let family = ed.place_library(entry("Bed – Queen").unwrap(), DVec2::X * 4000.0, 0.0, false);
        assert_ne!(family, queen);
        assert_eq!(ed.doc.block(queen).cloned(), kept);
        assert!(!ed.doc.block(queen).unwrap().is_parametric());
        // The library's desk chair has the old block's name: the drawing's own is placed.
        let (id, set) = ed.library_type(entry("Chair – Desk").unwrap());
        assert_eq!((id, set), (chair, AS_DRAWN));
        assert!(!ed.doc.block(chair).unwrap().is_parametric());
    }

    /// The Place block tool's copies show the type picked for it.
    #[test]
    fn the_place_tool_places_the_picked_type() {
        let mut ed = editor();
        let (block, set) = ed.library_type(entry("Linear Light – 96\"").unwrap());
        assert_ne!(set, AS_DRAWN);
        ed.place_block = Some(block);
        ed.place_set = set;
        ed.place_copy(block, ed.place_set, DVec2::ZERO, 0.0, false);
        let copy = ed.doc.instances().next().map(|(id, _)| id).unwrap();
        let b = ed.instance_bounds(copy);
        assert!(((b.max.x - b.min.x) / INCH - 96.0).abs() < 1e-6);
        // A set the block doesn't have: the block as drawn.
        ed.place_copy(block, 999, DVec2::new(0.0, 500.0), 0.0, false);
        assert!(ed.doc.instances().any(|(_, i)| i.set == AS_DRAWN));
    }

    /// How long the library takes to build (it is built once, when the Blocks panel first
    /// shows it): `cargo test --release -p drift-edit --lib perf_library -- --ignored
    /// --nocapture`.
    #[test]
    #[ignore]
    fn perf_library_build() {
        let t = std::time::Instant::now();
        let mut n = furniture::entries().len();
        let furniture = t.elapsed();
        let t = std::time::Instant::now();
        n += lighting::entries().len();
        eprintln!(
            "library build: furniture {furniture:?}, lighting {:?} ({n} types)",
            t.elapsed()
        );
    }

    /// Three queen beds, the last with a width of its own.
    fn three_queens() -> (crate::editor::Editor, BlockId, Vec<drift_core::InstanceId>) {
        let mut ed = editor();
        let queen = entry("Bed – Queen").expect("queen");
        let block = ed.place_library(queen, DVec2::ZERO, 0.0, false);
        ed.place_library(queen, DVec2::new(5000.0, 0.0), 0.0, false);
        ed.place_library(queen, DVec2::new(10000.0, 0.0), 0.0, false);
        let copies: Vec<_> = ed.doc.instances().map(|(id, _)| id).collect();
        ed.selection.clear();
        ed.selected_instances = [copies[2]].into();
        let width = ed
            .copy_values()
            .iter()
            .find(|v| v.name == "Width")
            .expect("a width")
            .variable;
        ed.set_copy_value(width, "1700 mm").unwrap();
        (ed, block, copies)
    }

    fn type_name_of(ed: &crate::editor::Editor, copy: drift_core::InstanceId) -> Option<String> {
        let i = ed.doc.instance(copy)?;
        let b = ed.doc.block(i.block)?;
        b.type_of(i.set).map(|t| b.sets[&t].name.clone())
    }

    /// Every copy of a type is picked, outlined, or made of another type in one undo step;
    /// a copy's own values stay its own on the new type.
    #[test]
    fn every_copy_of_a_type_is_picked_or_made_another_type() {
        let (mut ed, block, copies) = three_queens();
        let b = ed.doc.block(block).unwrap().clone();
        let (queen, king) = (b.type_named("Queen"), b.type_named("King"));
        assert_eq!(ed.select_type(block, queen), 3);
        assert_eq!(ed.selected_instances.len(), 3);
        assert_eq!(ed.select_type(block, king), 0);
        assert!(!ed.type_outline(block, queen).is_empty());
        assert!(ed.type_outline(block, king).is_empty());

        assert_eq!(ed.replace_type(block, queen, king).unwrap(), 3);
        for c in &copies {
            assert_eq!(type_name_of(&ed, *c).as_deref(), Some("King"));
        }
        // The copy with a width of its own keeps it, on top of King.
        let b = ed.doc.block(block).unwrap();
        assert!(b.has_own_values(ed.doc.instance(copies[2]).unwrap().set));
        assert!(!b.has_own_values(ed.doc.instance(copies[0]).unwrap().set));
        let w = ed.instance_bounds(copies[2]);
        assert!(((w.max.x - w.min.x) - 1700.0).abs() < 1e-6);
        assert!(ed.replace_type(block, king, king).is_err());
        // One undo step.
        ed.undo();
        for c in &copies {
            assert_eq!(type_name_of(&ed, *c).as_deref(), Some("Queen"));
        }
        // To no type and back.
        assert_eq!(ed.replace_type(block, queen, None).unwrap(), 3);
        assert_eq!(type_name_of(&ed, copies[0]), None);
        assert_eq!(ed.replace_type(block, None, king).unwrap(), 3);
        assert_eq!(type_name_of(&ed, copies[0]).as_deref(), Some("King"));
    }

    /// The types table: what it shows, what it copies out, and rows pasted in from a
    /// spreadsheet, which update the types they name and add the rest, all or nothing.
    #[test]
    fn rows_pasted_from_a_spreadsheet_add_and_update_types() {
        use crate::parametric::Pasted;
        let (mut ed, block, copies) = three_queens();
        let table = ed.type_table(block).unwrap();
        let queen = table.rows.iter().find(|r| r.name == "Queen").unwrap();
        assert_eq!((queen.copies, queen.own), (3, 1));
        assert_eq!(table.untyped, 0);
        let types = table.rows.len();
        let width = table
            .columns
            .iter()
            .position(|(_, n)| n == "Width")
            .unwrap();

        // What the table copies out comes back in as no change.
        let text = ed.types_text(block);
        assert!(text.starts_with("Type	"));
        assert_eq!(ed.paste_types(block, &text).unwrap(), Pasted::default());

        // A heading row says which column is which; a known name updates, a new one adds.
        let span = |ed: &crate::editor::Editor| {
            let b = ed.instance_bounds(copies[0]);
            b.max.x - b.min.x
        };
        let before = span(&ed);
        let pasted = ed
            .paste_types(
                block,
                "Type	width
Queen	1600 mm
Guest	1000 mm

",
            )
            .unwrap();
        assert_eq!((pasted.added, pasted.updated), (1, 1));
        let after = ed.type_table(block).unwrap();
        assert_eq!(after.rows.len(), types + 1);
        assert_eq!(after.rows.last().unwrap().name, "Guest");
        assert_eq!(after.rows.last().unwrap().cells[width], "1000 mm");
        assert!((span(&ed) - 1600.0).abs() < 1e-6, "its copies follow");
        // One undo step.
        ed.undo();
        assert_eq!(ed.type_table(block).unwrap().rows.len(), types);
        assert!((span(&ed) - before).abs() < 1e-6);
        ed.redo();

        // Without a heading the cells are in the table's order; a bad row refuses it all.
        let row = |name: &str, w: &str| {
            let mut cells = after.rows[0].cells.clone();
            cells[width] = w.to_owned();
            format!("{name}	{}", cells.join("	"))
        };
        let bad = format!(
            "{}
{}
",
            row("Narrow", "800 mm"),
            row("Broken", "nonsense +")
        );
        let err = ed.paste_types(block, &bad).unwrap_err().to_string();
        assert!(err.starts_with("Broken: "), "{err}");
        assert_eq!(ed.type_table(block).unwrap().rows.len(), types + 1);
        assert_eq!(
            ed.paste_types(block, &row("Narrow", "800 mm"))
                .unwrap()
                .added,
            1
        );
        assert!(
            ed.paste_types(
                block,
                "A	1 m
A	2 m"
            )
            .is_err(),
            "a name twice"
        );
        assert!(
            ed.paste_types(
                block,
                "Type	No such value
B	1 m"
            )
            .is_err()
        );
        assert!(
            ed.paste_types(
                block, " 
"
            )
            .is_err()
        );
    }

    /// What the type picker lists and does: a row for each type and one for no type, with
    /// what each would change on the copy; a ghost of the copy as another type; own values
    /// that are another type's offered, never taken; one value reverted; and the copy's
    /// type updated from the copy, which every copy of the type follows.
    #[test]
    fn the_type_picker_lists_previews_and_updates_types() {
        let mut ed = editor();
        let queen = entry("Bed – Queen").expect("queen");
        let block = ed.place_library(queen, DVec2::ZERO, 0.0, false);
        ed.place_library(queen, DVec2::new(5000.0, 0.0), 0.0, false);
        let copies: Vec<_> = ed.doc.instances().map(|(id, _)| id).collect();
        let width = |ed: &crate::editor::Editor, copy| {
            let b = ed.instance_bounds(copy);
            (b.max.x - b.min.x) / INCH
        };
        // (The second queen is picked, as the one just placed.)
        let rows = ed.type_rows();
        let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "140 × 200 cm",
                "160 × 200 cm",
                "180 × 200 cm",
                "200 × 200 cm",
                "Full",
                "Queen",
                "King",
                "California King",
                ""
            ]
        );
        assert!(rows[8].id.is_none());
        let current: Vec<&str> = rows
            .iter()
            .filter(|r| r.current)
            .map(|r| r.name.as_str())
            .collect();
        assert_eq!(current, ["Queen"]);
        let rows = &rows[4..];
        assert_eq!((rows[1].copies, rows[1].own), (2, 0));
        assert!(rows[1].values.iter().all(|v| !v.differs));
        // A king differs from a queen in width alone; a California king in both.
        let differs = |r: &crate::parametric::TypeRow| -> Vec<String> {
            r.values
                .iter()
                .filter(|v| v.differs)
                .map(|v| v.name.clone())
                .collect()
        };
        assert_eq!(differs(&rows[2]), ["Width"]);
        assert_eq!(differs(&rows[3]), ["Width", "Length"]);
        // The ghost: the picked copy's curves as a king, and nothing for its own type.
        let king = rows[2].id;
        let ghost = ed.type_preview(king);
        assert_eq!(ghost.len(), ed.doc.block(block).unwrap().items.len());
        assert!(ed.type_preview(rows[1].id).is_empty());
        assert_eq!(
            ed.history.undo_label(),
            Some("Place block"),
            "a ghost changes nothing"
        );
        // The king's width typed on the queen: still a queen, with the king offered.
        let var = ed
            .copy_values()
            .into_iter()
            .find(|v| v.name == "Width")
            .expect("Width");
        assert_eq!(ed.copy_matches_type(), None);
        ed.set_copy_value(var.variable, "76 in").unwrap();
        assert_eq!(ed.copy_type().unwrap().name, "Queen");
        assert_eq!(ed.copy_matches_type(), king);
        // One value reverted: the copy follows its type again.
        ed.revert_copy_value(var.variable).unwrap();
        assert!(!ed.copy_type().unwrap().own);
        assert!((width(&ed, copies[1]) - 60.0).abs() < 1e-6);
        // The type updated from the copy: one step, and the other queen follows.
        ed.set_copy_value(var.variable, "62 in").unwrap();
        assert!(ed.update_type_from_copy().is_ok());
        assert_eq!(ed.history.undo_label(), Some("Update type"));
        let t = ed.copy_type().unwrap();
        assert!(t.name == "Queen" && !t.own);
        assert!((width(&ed, copies[0]) - 62.0).abs() < 1e-6);
        assert!((width(&ed, copies[1]) - 62.0).abs() < 1e-6);
        ed.undo();
        assert!((width(&ed, copies[0]) - 60.0).abs() < 1e-6);
        assert!((width(&ed, copies[1]) - 62.0).abs() < 1e-6);
        assert!(ed.copy_type().unwrap().own);
        // A copy with no values of its own has nothing to update its type from.
        ed.reset_copy_values();
        assert!(ed.update_type_from_copy().is_err());
    }

    /// Every family with sizes to choose from has real metric sizes beside its US ones (a
    /// chair comes in one size, a type named in inches, and has none; restaurant tables are
    /// US sizes only): named in cm or
    /// mm, round in millimetres, placed at that size, and listed first in a metric drawing
    /// (last in an imperial one).
    #[test]
    fn families_have_metric_sizes_as_types() {
        let typed: Vec<&Entry> = all()
            .iter()
            .filter(|e| e.block.is_parametric() && e.set != AS_DRAWN)
            .collect();
        assert!(typed.iter().all(|e| e.metric.is_some()
            || e.name.starts_with("Chair – ")
            || e.name.starts_with("Dining Table – ")));
        for e in typed.iter().filter(|e| e.metric == Some(true)) {
            let set = &e.block.sets[&e.set];
            assert!(
                set.name.ends_with(" cm") || set.name.ends_with(" mm"),
                "{}",
                e.name
            );
            let mut ed = editor();
            let block = ed.place_library(e, DVec2::ZERO, 0.0, false);
            // Every value is a whole number of millimetres, written so.
            let copy = ed.doc.instances().next().map(|(_, i)| *i).unwrap();
            for text in ed.doc.block(block).unwrap().sets[&copy.set].values.values() {
                let mm: f64 = text
                    .strip_suffix(" mm")
                    .and_then(|n| n.parse().ok())
                    .unwrap_or_else(|| panic!("{}: {text}", e.name));
                assert!((mm - mm.round()).abs() < 1e-9, "{}: {text}", e.name);
            }
            // The first type listed in a metric drawing is a metric one.
            let first = ed.doc.block(block).unwrap().types()[0].1.name.clone();
            assert!(
                first.ends_with(" cm") || first.ends_with(" mm"),
                "{}",
                e.name
            );
        }
        // A 160 × 200 bed is 1600 mm wide; in an imperial drawing its US sizes come first.
        let e = entry("Bed – 160 × 200 cm").expect("the metric queen");
        let mut ed = editor();
        ed.place_library(e, DVec2::ZERO, 0.0, false);
        let copy = ed.doc.instances().next().map(|(id, _)| id).unwrap();
        let b = ed.instance_bounds(copy);
        assert!((b.max.x - b.min.x - 1600.0).abs() < 1e-6);
        let imperial = par::localized(&e.block, drift_core::Units::architectural());
        assert_eq!(imperial.types()[0].1.name, "Full");
        assert_eq!(imperial.types()[4].1.name, "140 × 200 cm");
    }
}
