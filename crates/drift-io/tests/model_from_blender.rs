//! The model the Blender add-on sends back (#968): a plan with a gable roof put on it in Blender,
//! as the add-on's own tests have it written (`integrations/blender/tests`, `DRIFT_BLESS=1`).

use std::collections::BTreeSet;

use drift_core::DVec3;
use drift_io::model::{Model, Options, Side, Turn};

const NAME: &str = "Plan.drift-model.obj";
const BYTES: &[u8] =
    include_bytes!("../../../integrations/blender/tests/fixtures/Plan.drift-model.obj");
/// What its third line says: meters.
const UNIT_MM: f64 = 1000.0;

/// The box round one of its objects, in millimeters.
fn box_of(model: &Model, part: &str) -> (DVec3, DVec3) {
    let others: BTreeSet<_> = model.parts.iter().filter(|p| *p != part).cloned().collect();
    assert_eq!(others.len() + 1, model.parts.len(), "{part}");
    let (lo, hi) = model.without(&others).mesh.bounds();
    (lo * UNIT_MM, hi * UNIT_MM)
}

#[test]
fn it_reads_at_its_size_the_right_way_up_and_with_its_names() {
    let text = std::str::from_utf8(BYTES).unwrap().replace("\r\n", "\n");
    let head = "# Drift model 1\n# source: Plan.drift\n# unit: m\n# up: Z\n";
    assert!(text.starts_with(head));
    let model = Model::read(NAME, BYTES).unwrap();
    for part in ["Walls", "Roof", "D01", "W01", "101 Kitchen", "D01 floor"] {
        assert!(model.parts.iter().any(|p| p == part), "{part}");
    }
    assert_eq!(model.parts.len(), text.matches("\no ").count());
    assert_eq!(model.materials, ["Layer 1", "Tiles", "Wall fill"]);

    // In the drawing's own coordinates: 5.2 × 4.2 m of walls, 2.4 m high, and the roof on them.
    let near = |got: (DVec3, DVec3), lo: [f64; 3], hi: [f64; 3]| {
        let off = (got.0 - DVec3::from(lo)).abs().max_element();
        let off = off.max((got.1 - DVec3::from(hi)).abs().max_element());
        assert!(off < 0.01, "{got:?}");
    };
    let walls = box_of(&model, "Walls");
    near(walls, [-100.0, -100.0, 0.0], [5100.0, 4100.0, 2400.0]);
    let roof = box_of(&model, "Roof");
    near(roof, [-500.0, -400.0, 2175.0], [5500.0, 4400.0, 4175.0]);
    let (lo, hi) = box_of(&model, "101 Kitchen");
    assert!(lo.z == 0.0 && hi.z == 0.0);
}

#[test]
fn its_views_are_drawn_and_cut() {
    let model = Model::read(NAME, BYTES).unwrap();
    let mut o = Options::new(NAME);
    (o.unit_mm, o.turn) = (UNIT_MM, Turn::NONE);
    o.sides = [Side::Front, Side::Top, Side::SectionFront].into();
    // Cut 2 m up the plan, under the ridge.
    let (lo, hi) = model.mesh.bounds();
    o.cuts
        .insert(Side::SectionFront, (2.0 - lo.y) / (hi.y - lo.y));
    let set = model.views(&o).unwrap();
    assert!((set.size.z - 4175.0).abs() < 0.01, "{}", set.size);
    let section = set.views.iter().find(|v| v.side == Side::SectionFront);
    // The house's walls either side and the one between its rooms, the roof over them, and the
    // curved wall beside the house.
    assert_eq!(section.unwrap().cut.len(), 5);
}
