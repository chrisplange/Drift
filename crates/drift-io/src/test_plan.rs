//! The plan the Blender link's tests go by, which `integrations/blender/tests/fixtures/` has as the
//! add-on is given it (`Plan.drift-link.json`) and gives it back (a model). Kept in one place: a
//! section of that model is to show what this drawing has.

use drift_core::{
    Annotation, Appearance, Block, BlockItem, DVec2, Document, FillStyle, Hand, Instance, Layer,
    LayerId, LineKind, MarkSet, Opening, OpeningAt, OpeningId, Rgb, Room, Shape, Sheet, Symbol,
    ValueSet, View, Viewport, Wall, WallFace, WallId, blocks::AS_DRAWN,
};
use drift_geom::walls;

pub fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

pub fn rectangle(w: f64, h: f64) -> Vec<BlockItem> {
    let c = [v(0.0, 0.0), v(w, 0.0), v(w, h), v(0.0, h)];
    (0..4)
        .map(|k| BlockItem {
            shape: Shape::Line {
                a: c[k],
                b: c[(k + 1) % 4],
            },
            style: LineKind::Solid,
            appearance: Appearance::default(),
            under: false,
            hidden: false,
        })
        .collect()
}

/// A run of wall along `points`, `t` thick; `arc` makes its one segment an arc about that
/// centre.
pub fn wall(
    doc: &mut Document,
    points: &[DVec2],
    shut: bool,
    arc: Option<DVec2>,
    t: f64,
    layer: LayerId,
) -> WallId {
    let ids: Vec<_> = points.iter().map(|p| doc.add_point(*p)).collect();
    let n = if shut { ids.len() } else { ids.len() - 1 };
    let curves: Vec<_> = (0..n)
        .map(|k| {
            let (a, b) = (ids[k], ids[(k + 1) % ids.len()]);
            match arc {
                Some(c) => {
                    let c = doc.add_point(c);
                    doc.add_arc(c, a, b).unwrap()
                }
                None => doc.add_line(a, b).unwrap(),
            }
        })
        .collect();
    let path = doc
        .add_path(drift_core::Path {
            curves,
            closed: shut,
        })
        .unwrap();
    doc.add_wall(Wall::new(path, t, layer)).unwrap()
}

pub fn opening(
    doc: &mut Document,
    wall: WallId,
    seg: u16,
    family: &str,
    (from, width, height): (f64, f64, f64),
) -> OpeningId {
    doc.add_opening(Opening {
        at: OpeningAt::from_start(from),
        height,
        symbol: Symbol::Library {
            family: family.into(),
            type_name: String::new(),
        },
        ..Opening::new(wall, seg, width)
    })
    .unwrap()
}

pub fn change(doc: &mut Document, id: OpeningId, by: impl FnOnce(&mut Opening)) {
    let mut o = doc.opening(id).unwrap().clone();
    by(&mut o);
    doc.set_opening(id, o).unwrap();
}

/// The model of [`plan`] that comes back from Blender, with a roof on it: what the add-on's own
/// tests write.
pub const MODEL: &[u8] =
    include_bytes!("../../../integrations/blender/tests/fixtures/Plan.drift-model.obj");

/// A 5 × 4 m room with a door and a window, a wall across it, a curved wall apart with a
/// window of no known height, a rug, a step outside, and three beds. And a studio apart, a
/// column in it, divided by a drawn line. Each part of either is a room.
pub fn plan() -> Document {
    let mut doc = Document::new();
    let furniture = doc.add_layer(Layer {
        color: Some(Rgb([200, 80, 20])),
        ..Layer::new("Furniture")
    });
    let c = [
        v(0.0, 0.0),
        v(5000.0, 0.0),
        v(5000.0, 4000.0),
        v(0.0, 4000.0),
    ];
    let room = wall(&mut doc, &c, true, None, 200.0, LayerId::DEFAULT);
    let across = [v(3000.0, 0.0), v(3000.0, 4000.0)];
    let across = wall(&mut doc, &across, false, None, 100.0, LayerId::DEFAULT);
    let bow = [v(9000.0, 0.0), v(7000.0, 2000.0)];
    let bow = wall(
        &mut doc,
        &bow,
        false,
        Some(v(7000.0, 0.0)),
        150.0,
        LayerId::DEFAULT,
    );
    let front = opening(&mut doc, room, 0, "door.single", (800.0, 900.0, 2100.0));
    change(&mut doc, front, |o| o.leaf = 840.0);
    let inner = opening(&mut doc, across, 0, "door.single", (500.0, 800.0, 2100.0));
    opening(&mut doc, room, 2, "window.fixed", (600.0, 1200.0, 1200.0));
    opening(&mut doc, bow, 0, "window.fixed", (1000.0, 1000.0, 0.0));
    change(&mut doc, inner, |o| {
        o.hand = Hand::Right;
        o.facing = WallFace::Right;
        o.leaf = 760.0;
        o.symbol = Symbol::Library {
            family: "door.single".into(),
            type_name: "760 × 2080".into(),
        };
    });
    walls::regenerate(&mut doc);

    let middle = doc.add_point(v(1500.0, 2000.0));
    let rug = doc.add_circle(middle, 600.0).unwrap();
    doc.set_entity_layer(rug, furniture).unwrap();

    let ends = [v(0.0, -500.0), v(2000.0, -500.0)].map(|p| doc.add_point(p));
    doc.add_line(ends[0], ends[1]).unwrap();

    let mut bed = Block {
        name: "Bed".into(),
        items: rectangle(1000.0, 2000.0),
        ..Default::default()
    };
    let set = |name: &str, base, w| ValueSet {
        name: name.into(),
        base,
        items: rectangle(w, 2000.0),
        ..Default::default()
    };
    bed.sets.insert(1, set("Queen", None, 1500.0));
    bed.sets.insert(2, set("", Some(1), 1550.0));
    bed.sets.insert(3, set("King", None, 1900.0));
    let bed = doc.add_block(bed);
    for (at, angle, mirror, set) in [
        (v(200.0, 1000.0), 0.0, false, 1),
        (v(4500.0, 500.0), 90.0, false, 2),
        (v(4800.0, 3500.0), 180.0, true, AS_DRAWN),
    ] {
        doc.add_instance(Instance {
            angle,
            mirror,
            set,
            ..Instance::new(bed, at)
        })
        .unwrap();
    }

    let c = [
        v(0.0, -9000.0),
        v(8000.0, -9000.0),
        v(8000.0, -4000.0),
        v(0.0, -4000.0),
    ];
    // (Its faces are where Blender's single precision has them exactly.)
    let studio = wall(&mut doc, &c, true, None, 250.0, LayerId::DEFAULT);
    let mut filled = doc.wall(studio).unwrap().clone();
    filled.poche = Some(FillStyle {
        color: Some(Rgb([90, 90, 90])),
        ..FillStyle::solid()
    });
    doc.set_wall(studio, filled).unwrap();
    let column = [v(2000.0, -7000.0), v(2500.0, -7000.0)];
    wall(&mut doc, &column, false, None, 250.0, LayerId::DEFAULT);
    let double = opening(&mut doc, studio, 0, "door.double", (1000.0, 1600.0, 2100.0));
    change(&mut doc, double, |o| {
        o.leaf = 1500.0;
        o.jamb_depth = Some(150.0);
    });
    doc.add_opening(Opening {
        at: OpeningAt::from_start(1000.0),
        height: 2100.0,
        ..Opening::new(studio, 1, 1200.0)
    })
    .unwrap();
    walls::regenerate(&mut doc);
    let ends = [v(5000.0, -8875.0), v(5000.0, -4125.0)].map(|p| doc.add_point(p));
    doc.add_line(ends[0], ends[1]).unwrap();
    for (number, name, at, lines) in [
        ("101", "Kitchen", v(1500.0, 2000.0), false),
        ("102", "Bedroom", v(4000.0, 2000.0), false),
        ("103", "Studio", v(1000.0, -5000.0), true),
        ("", "Store", v(6000.0, -6000.0), false),
    ] {
        doc.add_room(Room {
            name: name.into(),
            number: number.into(),
            at,
            lines,
        });
    }
    marked(&mut doc);
    doc
}

/// Walls of other heights joined to a 5 × 4 m house 2.7 m high: one across it as high as a
/// counter, a garden wall that goes on lower round a corner, and a curved one. And two that
/// cross, one of them low. A door has a step, and a window its sill.
pub fn heights() -> Document {
    let mut doc = Document::new();
    doc.set_wall_height(Some(2700.0.into())).unwrap();
    let c = [
        v(0.0, 0.0),
        v(5000.0, 0.0),
        v(5000.0, 4000.0),
        v(0.0, 4000.0),
    ];
    let house = wall(&mut doc, &c, true, None, 200.0, LayerId::DEFAULT);
    let low = |doc: &mut Document, a, b, arc, t, height: f64| {
        let id = wall(doc, &[a, b], false, arc, t, LayerId::DEFAULT);
        let own = Wall {
            height: Some(height.into()),
            ..doc.wall(id).unwrap().clone()
        };
        doc.set_wall(id, own).unwrap();
        id
    };
    let (a, b) = (v(3000.0, 0.0), v(3000.0, 4000.0));
    let counter = low(&mut doc, a, b, None, 100.0, 1100.0);
    let corner = v(8000.0, 2000.0);
    low(&mut doc, v(5000.0, 2000.0), corner, None, 150.0, 1800.0);
    low(&mut doc, corner, v(8000.0, -1000.0), None, 150.0, 900.0);
    let (a, b) = (v(-2000.0, 4000.0), v(0.0, 2000.0));
    low(&mut doc, a, b, Some(v(0.0, 4000.0)), 120.0, 600.0);
    let c = [v(10_000.0, 0.0), v(14_000.0, 0.0)];
    wall(&mut doc, &c, false, None, 200.0, LayerId::DEFAULT);
    let (a, b) = (v(12_000.0, -2000.0), v(12_000.0, 2000.0));
    low(&mut doc, a, b, None, 100.0, 1000.0);

    let door = opening(&mut doc, house, 0, "door.single", (800.0, 900.0, 2100.0));
    change(&mut doc, door, |o| o.sill = Some(150.0.into()));
    opening(&mut doc, counter, 0, "door.single", (1500.0, 800.0, 2100.0));
    let window = opening(&mut doc, house, 2, "window.fixed", (600.0, 1200.0, 1200.0));
    change(&mut doc, window, |o| o.sill = Some(1000.0.into()));
    walls::regenerate(&mut doc);
    for (name, x) in [("Hall", 1500.0), ("Kitchen", 4000.0)] {
        doc.add_room(Room {
            name: name.into(),
            number: String::new(),
            at: v(x, 1000.0),
            lines: false,
        });
    }
    doc
}

/// A section straight through the house, one jogged through house and studio that points at
/// a view on a sheet, and an elevation mark looking two ways.
fn marked(doc: &mut Document) {
    let crop = drift_core::Bounds {
        min: v(20_000.0, 0.0),
        max: v(30_000.0, 4000.0),
    };
    let view = doc.add_view(View::new("Section B", crop, 50.0));
    let mut sheet = Sheet::new("Sections");
    sheet.fields.number = "A-301".into();
    sheet.viewports.push(Viewport::new(view, v(150.0, 100.0)));
    doc.add_sheet(sheet);
    let section = |a, b, via, label: &str, flip, view| Annotation::Section {
        a,
        b,
        via,
        label: label.into(),
        sheet: String::new(),
        flip,
        view,
        set: MarkSet::default(),
    };
    let (a, b) = (v(-1000.0, 1000.0), v(6000.0, 1000.0));
    doc.add_annotation(section(a, b, vec![], "A", false, None))
        .unwrap();
    let (a, b) = (v(1500.0, 5000.0), v(3500.0, -10_000.0));
    let via = vec![v(1500.0, -2000.0), v(3500.0, -2000.0)];
    doc.add_annotation(section(a, b, via, "", true, Some(view)))
        .unwrap();
    doc.add_annotation(Annotation::Elevation {
        at: v(2500.0, -2000.0),
        angle: 90.0,
        label: "1".into(),
        sheet: "A-201".into(),
        view: None,
        more: vec![drift_core::Arm {
            angle: -90.0,
            label: "2".into(),
            sheet: String::new(),
            view: Some(view),
            port: None,
            range: None,
        }],
        set: MarkSet::default(),
    })
    .unwrap();
}
