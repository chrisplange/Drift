//! Cabinets with doors (base, wall, tall and sink base): parametric blocks drawn in Drift, kept as its own
//! files (`cabinets/*.drift`) and read once. To change one, open its file in Drift, use Edit
//! block, and save.
//!
//! A cabinet has no list of sizes. A copy takes any `Width` and `Depth`; `Swing` is how far
//! its doors open, and `Open` and `Knob` are yes/no values (#820): doors that aren't open are
//! shut, without their swing, and doors without knobs show none. A sink base has one bowl or, with
//! `TwoBowls`, two.

use drift_core::{Block, Bounds, blocks::AS_DRAWN};

use super::{Category, Entry};

/// A cabinet's own outline (its countertop's, for a base cabinet or a sink base) is its block's first
/// curves; its doors come after.
const OUTLINE: usize = 4;

/// Each cabinet: its family, its type, its file, and its size as drawn (inches).
const CABINETS: [(&str, &str, &str, (f64, f64)); 8] = [
    (
        "Base Cabinet",
        "Single Door",
        include_str!("cabinets/base-single.drift"),
        (24.0, 24.0),
    ),
    (
        "Base Cabinet",
        "Double Door",
        include_str!("cabinets/base-double.drift"),
        (36.0, 24.0),
    ),
    (
        "Wall Cabinet",
        "Single Door",
        include_str!("cabinets/wall-single.drift"),
        (24.0, 12.0),
    ),
    (
        "Wall Cabinet",
        "Double Door",
        include_str!("cabinets/wall-double.drift"),
        (36.0, 12.0),
    ),
    (
        "Tall Cabinet",
        "Single Door",
        include_str!("cabinets/tall-single.drift"),
        (24.0, 24.0),
    ),
    (
        "Tall Cabinet",
        "Double Door",
        include_str!("cabinets/tall-double.drift"),
        (36.0, 24.0),
    ),
    (
        "Sink Base",
        "Single Door",
        include_str!("cabinets/sink-single.drift"),
        (24.0, 24.0),
    ),
    (
        "Sink Base",
        "Double Door",
        include_str!("cabinets/sink-double.drift"),
        (36.0, 24.0),
    ),
];

#[expect(
    clippy::expect_used,
    reason = "reads files compiled into the library, once; the library tests read every one"
)]
pub fn entries() -> Vec<Entry> {
    CABINETS
        .iter()
        .map(|(family, type_name, file, nominal)| {
            let (doc, _) = drift_io::load(file).expect("a library cabinet's file reads");
            let (_, block) = doc.blocks().next().expect("the file holds the cabinet");
            Entry::of_type(
                Category::Kitchen,
                family,
                *type_name,
                *nominal,
                block.clone(),
                AS_DRAWN,
                None,
            )
        })
        .collect()
}

/// The room `block` takes up with `set`'s values, in its own coordinates: for one of these
/// cabinets the cabinet itself, without the doors that swing out from it, so cabinets in a
/// run touch. For any other block, all it draws.
pub fn body(block: &Block, set: u32) -> Bounds {
    let cabinet = CABINETS.iter().any(|(family, type_name, ..)| {
        block
            .name
            .strip_prefix(family)
            .and_then(|rest| rest.strip_prefix(" – "))
            == Some(type_name)
    });
    let (items, _) = block.drawn(set);
    if !cabinet || items.len() <= OUTLINE {
        return block.bounds_of(set);
    }
    let mut b = Bounds::EMPTY;
    for item in &items[..OUTLINE] {
        let of = item.shape.bounds();
        b.include(of.min);
        b.include(of.max);
    }
    b
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use drift_core::{DVec2, FillKind};

    use super::super::INCH;
    use super::*;

    /// At any size, swing and setting, a cabinet's body is its width and depth from its base
    /// point, its lines don't lie on one another, and each fill still finds an area.
    #[test]
    fn cabinets_draw_right_at_any_size() {
        for e in entries() {
            let sketch = e.block.sketch.as_ref().expect("a sketch");
            let id = |name: &str| sketch.variable_named(name).expect(name);
            let sink = e.family == "Sink Base";
            let counter = sink || e.family == "Base Cabinet";
            let top = if counter { 1.5 } else { 0.0 };
            let doors = if e.type_name == "Double Door" { 2 } else { 1 };
            // (A sink needs a wider and deeper cabinet.)
            let widths = [if sink { 24.0 } else { 12.0 }, 18.25, 25.5, 33.0, 48.0];
            let shallow = if sink { 18.0 } else { 12.0 };
            for width in widths.into_iter().filter(|w| !sink || *w >= 24.0) {
                for (depth, swing) in [
                    (shallow, 0),
                    (24.0, 35),
                    (24.0, 90),
                    (shallow + 1.5, 110),
                    (24.0, 170),
                ] {
                    for (open, knob, two) in [(1, 1, 1), (0, 1, 0), (1, 0, 0), (0, 0, 1)] {
                        let what =
                            format!("{} {width} x {depth}, {swing}, {open}{knob}{two}", e.name);
                        let mut values = BTreeMap::from([
                            (id("Width"), format!("{width} in")),
                            (id("Depth"), format!("{depth} in")),
                            (id("Swing"), format!("{swing}°")),
                            (id("Open"), open.to_string()),
                            (id("Knob"), knob.to_string()),
                        ]);
                        if sink {
                            values.insert(id("TwoBowls"), two.to_string());
                        }
                        let mut valued = sketch.sketch_copy();
                        for (v, text) in &values {
                            valued.set_variable_expr(*v, text).unwrap();
                        }
                        let mut block = e.block.clone();
                        block.items = crate::parametric::draw_with(sketch, &values)
                            .unwrap_or_else(|e| panic!("{what}: {e:?}"));
                        assert_eq!(block.items.len(), e.block.items.len(), "{what}");
                        for (now, was) in block.items.iter_mut().zip(&e.block.items) {
                            now.under = was.under;
                        }
                        block.fills = crate::parametric::carry_fills(
                            &e.block.items,
                            &e.block.fills,
                            &block.items,
                        );
                        crate::parametric::hide(&valued, &mut block.items, &mut block.fills);
                        // Of each door, the swing goes with Open; the knob's six curves and
                        // two fills go with Knob. Of a sink, one bowl or the two (each its
                        // eight curves and a drain, and two fills).
                        let bowls = if sink { 2 - two } else { 0 };
                        let hidden = block.items.iter().filter(|i| i.hidden).count();
                        let of_doors = doors * ((1 - open) + 6 * (1 - knob));
                        assert_eq!(hidden, of_doors + 9 * bowls, "{what}");
                        let bare = block.fills.iter().filter(|f| f.hidden).count();
                        assert_eq!(bare, doors * 2 * (1 - knob) + 2 * bowls, "{what}");
                        let areas = crate::blocks::ItemAreas::of(&block.items);
                        for f in block.fills.iter().filter(|f| !f.hidden) {
                            assert!(areas.at(f).is_some(), "{what}: {:?} has no area", f.seed);
                        }
                        // What stands on the floor is opaque: each area has one paper fill.
                        for under in [false, true] {
                            for r in areas.for_fill(under) {
                                let papers = block.fills.iter().filter(|f| {
                                    !f.hidden
                                        && f.kind == FillKind::Paper
                                        && f.under == under
                                        && areas.at(f).is_some_and(|at| std::ptr::eq(at, r))
                                });
                                assert!(
                                    e.family == "Wall Cabinet" || papers.count() == 1,
                                    "{what}: the area at {:?}",
                                    r.centroid / INCH
                                );
                            }
                        }
                        // Shut (a door never quite closes: it stands at 0.1°), a cabinet
                        // has only its doors and knobs past its front.
                        if open == 0 {
                            let out = -block.bounds_of(AS_DRAWN).min.y / INCH - depth;
                            let tilt = width * 0.1f64.to_radians().sin();
                            let door = 0.75 + tilt + if knob == 1 { 1.125 } else { 0.0 };
                            assert!(out <= door.max(top) + 1e-6, "{what}: {out}");
                        }
                        let b = body(&block, AS_DRAWN);
                        // (To the solver's precision.)
                        let far = DVec2::new(width, -depth - top) * INCH;
                        assert!(
                            b.min.distance(DVec2::new(0.0, far.y)) < 1e-5
                                && b.max.distance(DVec2::new(far.x, 0.0)) < 1e-5,
                            "{what}: {b:?}"
                        );
                        block.sketch = None;
                        let mut ed = crate::editor::Editor::new(drift_core::Document::new());
                        ed.doc.begin();
                        let id = ed.doc.add_block(block);
                        ed.commit("Add block");
                        ed.place_copy(id, AS_DRAWN, DVec2::ZERO, 0.0, false);
                        ed.selected_instances = ed.doc.instances().map(|(id, _)| id).collect();
                        ed.explode_selected();
                        assert_eq!(ed.overlapping().len(), 0, "{what}: lines on one another");
                    }
                }
            }
        }
    }

    /// A wall cabinet is above the cut plane: only its knobs hide what is beneath.
    #[test]
    fn only_a_wall_cabinets_knobs_are_opaque() {
        for (e, knobs) in entries().iter().skip(2).take(2).zip([1, 2]) {
            let (items, fills) = e.drawn();
            // (A stem and a head each.)
            assert_eq!(fills.len(), 2 * knobs, "{}", e.name);
            let areas = crate::blocks::ItemAreas::of(items);
            for f in fills {
                assert_eq!(f.kind, FillKind::Paper);
                let size = areas.at(f).expect("a knob's area").bounds.size();
                assert!(size.max_element() < 2.0 * INCH, "{}: {size:?}", e.name);
            }
        }
    }
}
