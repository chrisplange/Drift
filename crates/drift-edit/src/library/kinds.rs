//! What each piece of the library is, and how high: the reference the drawing's categories
//! start from (#1019, #1020).
//!
//! A piece's [`Kind`] is the category its block is given when it comes into a drawing. Its
//! height is real, in mm: where its bottom is above the floor, and its top, which is the
//! surface that hides what is under it (a chair's seat, not its back; the counter a sink is
//! set in, and the sink just over it). A kind says how high its pieces are, and a family
//! that is otherwise says so itself. The kinds' order here is their order in a drawing's
//! list, which settles two things of one height.

use std::collections::HashMap;
use std::sync::OnceLock;

use drift_core::{BlockId, Category as DocCategory, CategoryId, Document, Height};

use super::{Category, Entry};

/// What a piece of the library is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    FloorFinish,
    Casework,
    Appliance,
    Plumbing,
    Furniture,
    Lighting,
    Door,
    Window,
}

impl Kind {
    /// In the order of a drawing's list.
    pub const ALL: [Kind; 8] = [
        Kind::FloorFinish,
        Kind::Casework,
        Kind::Appliance,
        Kind::Plumbing,
        Kind::Furniture,
        Kind::Lighting,
        Kind::Door,
        Kind::Window,
    ];

    /// Its category's name in a drawing.
    pub fn name(self) -> &'static str {
        match self {
            Kind::FloorFinish => "Floor finishes",
            Kind::Casework => "Casework",
            Kind::Appliance => "Appliances",
            Kind::Plumbing => "Plumbing",
            Kind::Furniture => "Furniture",
            Kind::Lighting => "Lighting",
            Kind::Door => "Doors",
            Kind::Window => "Windows",
        }
    }

    /// How high its things are, where their family doesn't say (mm).
    pub fn height(self) -> Height {
        match self {
            Kind::FloorFinish => Height::to(10.0),
            Kind::Casework => Height::to(900.0),
            // (Under the counter.)
            Kind::Appliance => Height::to(870.0),
            // (Set into a counter, and seen over it.)
            Kind::Plumbing => Height::to(950.0),
            Kind::Furniture => Height::to(750.0),
            // (At the ceiling.)
            Kind::Lighting => Height::between(2400.0, 2400.0),
            Kind::Door => Height::to(2040.0),
            Kind::Window => Height::between(900.0, 2100.0),
        }
    }

    /// What a piece of the library is.
    pub fn of(e: &Entry) -> Kind {
        match (e.category, e.family) {
            (Category::Furniture, _) => Kind::Furniture,
            (Category::Lighting, _) => Kind::Lighting,
            (Category::Doors, _) => Kind::Door,
            (Category::Windows, _) => Kind::Window,
            (Category::Bath, _) | (_, "Utility Sink") => Kind::Plumbing,
            (Category::Kitchen, "Dishwasher" | "Range" | "Refrigerator") => Kind::Appliance,
            (Category::Kitchen, _) => Kind::Casework,
            (Category::Utility, _) => Kind::Appliance,
        }
    }
}

/// How high a family's pieces are, where that isn't their kind's (mm, bottom to top).
/// Every family of the library is here or is as its kind is ([`AS_KIND`]): a test goes
/// through them all.
const OWN: [(&str, f64, f64); 24] = [
    ("Tall Cabinet", 0.0, 2100.0),
    ("Wall Cabinet", 1400.0, 2100.0),
    ("Range", 0.0, 920.0),
    ("Refrigerator", 0.0, 1800.0),
    ("Washer", 0.0, 900.0),
    ("Dryer", 0.0, 900.0),
    ("Washer and Dryer – Stacked", 0.0, 1900.0),
    ("Water Heater", 0.0, 1500.0),
    ("Furnace", 0.0, 1500.0),
    ("Toilet", 0.0, 400.0),
    ("Tub", 0.0, 500.0),
    ("Tub – Freestanding", 0.0, 600.0),
    ("Shower", 0.0, 50.0),
    ("Grab Bar", 850.0, 900.0),
    ("Bed", 0.0, 600.0),
    ("Nightstand", 0.0, 600.0),
    ("Chair", 0.0, 450.0),
    ("Stool", 0.0, 450.0),
    ("Sofa", 0.0, 450.0),
    ("Loveseat", 0.0, 450.0),
    ("Bookcase", 0.0, 1800.0),
    ("Dresser", 0.0, 1100.0),
    ("Floor Lamp", 0.0, 1500.0),
    ("Table Lamp", 750.0, 1200.0),
];

/// One more, apart for its length.
const SCONCE: (&str, f64, f64) = ("Wall Sconce", 1700.0, 1900.0);

/// The families that are as high as their kind says.
#[cfg(test)]
const AS_KIND: [&str; 29] = [
    "Base Cabinet",
    "Sink Base",
    "Island",
    "Dishwasher",
    "Vanity",
    "Utility Sink",
    "Desk",
    "Table",
    "Dining Table",
    "Ceiling Fan with Light",
    "Ceiling Light",
    "Linear Light",
    "Pendant",
    "Recessed Downlight",
    "Track Light",
    "Cased Opening",
    "Door – Bifold",
    "Door – Bypass Closet",
    "Door – Double Swing",
    "Door – Exterior",
    "Door – Exterior with Sidelight",
    "Door – French",
    "Door – Pocket",
    "Door – Single Swing",
    "Window – Casement",
    "Window – Double Hung",
    "Window – Fixed",
    "Window – Single Hung",
    "Window – Slider",
];

/// How high a family's pieces are, where that isn't their kind's.
pub fn family_height(family: &str) -> Option<Height> {
    OWN.iter()
        .chain(std::iter::once(&SCONCE))
        .find(|(f, ..)| *f == family)
        .map(|(_, bottom, top)| Height::between(*bottom, *top))
}

/// What a block of the library is, by its name in a drawing: its kind, and its height if
/// that is its own.
pub fn of_block(name: &str) -> Option<(Kind, Option<Height>)> {
    static BY_NAME: OnceLock<HashMap<String, (Kind, Option<Height>)>> = OnceLock::new();
    let by_name = BY_NAME.get_or_init(|| {
        super::all()
            .iter()
            .map(|e| (e.block.name.clone(), (Kind::of(e), family_height(e.family))))
            .collect()
    });
    by_name.get(name).copied()
}

/// The drawing's category for a kind, added in its place in the list if it isn't there.
pub fn category(doc: &mut Document, kind: Kind) -> CategoryId {
    if let Some(id) = doc.category_called(kind.name()) {
        return id;
    }
    let id = doc.add_category(DocCategory::new(kind.name(), Some(kind.height())));
    // It goes before the first kind after it that the drawing has (its own categories
    // stay where they are among them).
    let later: Vec<CategoryId> = Kind::ALL
        .iter()
        .filter(|k| **k > kind)
        .filter_map(|k| doc.category_called(k.name()))
        .collect();
    let mut list: Vec<CategoryId> = doc.categories().map(|(c, _)| c).collect();
    if let Some(at) = list.iter().position(|c| later.contains(c)) {
        list.retain(|c| *c != id);
        list.insert(at, id);
        for (rank, c) in list.into_iter().enumerate() {
            if let Some(mut category) = doc.category(c).cloned() {
                category.order = i32::try_from(rank).unwrap_or(i32::MAX);
                doc.set_category(c, category);
            }
        }
    }
    id
}

/// Say what a block is, if it is one of the library's (by its name) and has no category:
/// its kind's category, and its family's height where that is its own.
pub fn classify(doc: &mut Document, block: BlockId) {
    let Some(b) = doc.block(block).filter(|b| b.category.is_none()) else {
        return;
    };
    let Some((kind, height)) = of_block(&b.name) else {
        return;
    };
    let mut b = b.clone();
    b.category = Some(category(doc, kind));
    b.height = b.height.or(height);
    doc.set_block(block, b);
}

/// [`classify`] every block of the drawing: after it is read (a drawing from before
/// categories, or with library blocks that came by another way).
pub fn classify_all(doc: &mut Document) {
    let blocks: Vec<BlockId> = doc
        .blocks()
        .filter(|(_, b)| b.category.is_none())
        .map(|(id, _)| id)
        .collect();
    for id in blocks {
        classify(doc, id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use drift_core::{DVec2, Document};

    /// Every family of the library is in the reference: with a height of its own, or named
    /// as one that is as high as its kind.
    #[test]
    fn every_family_has_a_height() {
        let own: Vec<&str> = OWN.iter().map(|(f, ..)| *f).chain([SCONCE.0]).collect();
        for e in crate::library::all() {
            let listed = own.contains(&e.family) || AS_KIND.contains(&e.family);
            assert!(listed, "{} is not in the reference", e.family);
            assert!(
                !(own.contains(&e.family) && AS_KIND.contains(&e.family)),
                "{} is there twice",
                e.family
            );
            let h = family_height(e.family).unwrap_or(Kind::of(e).height());
            assert!(h.is_valid(), "{}", e.family);
        }
        // And nothing in the reference that the library doesn't have.
        for family in own.iter().chain(AS_KIND.iter()) {
            let has = crate::library::all().iter().any(|e| e.family == *family);
            assert!(has, "{family} is not in the library");
        }
    }

    fn piece(name: &str) -> &'static Entry {
        let found = crate::library::all().iter().find(|e| e.family == name);
        found.unwrap_or_else(|| panic!("{name}"))
    }

    /// A piece placed from the library is of its kind's category, at its height.
    #[test]
    fn a_placed_piece_is_of_its_category_at_its_height() {
        let mut ed = crate::editor::Editor::new(Document::new());
        let cases = [
            ("Bed", "Furniture", 0.0, 600.0),
            ("Wall Cabinet", "Casework", 1400.0, 2100.0),
            ("Base Cabinet", "Casework", 0.0, 900.0),
            ("Pendant", "Lighting", 2400.0, 2400.0),
            ("Table Lamp", "Lighting", 750.0, 1200.0),
            ("Range", "Appliances", 0.0, 920.0),
            ("Utility Sink", "Plumbing", 0.0, 950.0),
            ("Chair", "Furniture", 0.0, 450.0),
        ];
        for (family, category, bottom, top) in cases {
            let block = ed.place_library(piece(family), DVec2::ZERO, 0.0, false);
            let copy = ed
                .doc
                .instances()
                .find(|(_, i)| i.block == block)
                .unwrap()
                .1;
            let of = ed.doc.category_of(copy).and_then(|c| ed.doc.category(c));
            assert_eq!(of.map(|c| c.name.as_str()), Some(category), "{family}");
            let h = ed.doc.copy_height(copy).unwrap();
            assert_eq!((h.bottom, h.top()), (bottom, top), "{family}");
        }
        // The list is in the reference's order, whatever was placed first.
        let names: Vec<&str> = ed.doc.categories().map(|(_, c)| c.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "Casework",
                "Appliances",
                "Plumbing",
                "Furniture",
                "Lighting"
            ]
        );
        // One undo step takes the piece, its block and its category away together.
        let (blocks, categories) = (ed.doc.blocks().count(), ed.doc.categories().count());
        ed.place_library(piece("Door – Single Swing"), DVec2::ZERO, 0.0, false);
        assert_eq!(ed.doc.categories().count(), categories + 1);
        ed.undo();
        ed.undo();
        assert_eq!(ed.doc.blocks().count(), blocks);
        assert_eq!(ed.doc.categories().count(), categories);
    }

    /// A drawing from before categories: its library blocks are given theirs when it is
    /// opened, which is no undo step, and a block of the user's own is left alone.
    #[test]
    fn an_old_drawings_library_blocks_get_their_categories() {
        let mut ed = crate::editor::Editor::new(Document::new());
        let bed = ed.place_library(piece("Bed"), DVec2::ZERO, 0.0, false);
        // As an older Drift left it: no categories.
        let mut doc = ed.doc.clone();
        let furniture = doc.category_called("Furniture").unwrap();
        doc.remove_category(furniture);
        let own = doc.add_block(drift_core::Block {
            name: "My thing".into(),
            ..Default::default()
        });
        assert!(doc.block(bed).unwrap().category.is_none());

        let opened = crate::editor::Editor::new(doc);
        let of = opened.doc.block(bed).unwrap().category;
        let name = of.and_then(|c| opened.doc.category(c)).map(|c| &c.name);
        assert_eq!(name.map(String::as_str), Some("Furniture"));
        assert!(opened.doc.block(own).unwrap().category.is_none());
        assert_eq!(opened.history.undo_depth(), 0);
    }
}
