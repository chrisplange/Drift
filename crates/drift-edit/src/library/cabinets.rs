//! Kitchen cabinets and appliances with doors: parametric blocks drawn in Drift, kept as its own
//! files (`cabinets/*.drift`) and read once. To change one, open its file in Drift, use Edit
//! block, and save.
//!
//! A cabinet has no list of sizes. A copy takes any `Width` and `Depth`; `Swing` is how far
//! its doors open, and `Open` and `Knob` are yes/no values (#820): doors that aren't open are
//! shut, without their swing, and doors without knobs show none. A sink base has one bowl or, with
//! `TwoBowls`, two.
//!
//! A refrigerator's doors are as a cabinet's, 2" thick within its `Depth`, with a `Handle`. A
//! dishwasher's and a range's drop down: shut as drawn, and `Open` shows the door on the
//! floor in front, over its handle.

use drift_core::{Block, Bounds, blocks::AS_DRAWN};

use super::{Category, Entry};

/// A cabinet's own outline (its countertop's, for one under a counter) is its block's first
/// curves; its doors come after.
const OUTLINE: usize = 4;

/// How thick a refrigerator's doors are (inches): in front of its outline, within its depth.
const FRIDGE_DOOR: f64 = 2.0;

/// Each cabinet: its family, its type, its file, and its size as drawn (inches).
const CABINETS: [(&str, &str, &str, (f64, f64)); 13] = [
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
    (
        "Dishwasher",
        "Built-In",
        include_str!("cabinets/dishwasher.drift"),
        (24.0, 24.0),
    ),
    (
        "Range",
        "4 Burners",
        include_str!("cabinets/range-4.drift"),
        (30.0, 26.0),
    ),
    (
        "Range",
        "6 Burners",
        include_str!("cabinets/range-6.drift"),
        (36.0, 26.0),
    ),
    (
        "Refrigerator",
        "Single Door",
        include_str!("cabinets/fridge-single.drift"),
        (30.0, 30.0),
    ),
    (
        "Refrigerator",
        "French Door",
        include_str!("cabinets/fridge-double.drift"),
        (36.0, 30.0),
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
/// run touch (a refrigerator's doors, shut, are part of it). For any other block, all it draws.
pub fn body(block: &Block, set: u32) -> Bounds {
    let cabinet = CABINETS.iter().find(|(family, type_name, ..)| {
        block
            .name
            .strip_prefix(family)
            .and_then(|rest| rest.strip_prefix(" – "))
            == Some(type_name)
    });
    let (items, _) = block.drawn(set);
    let Some((family, ..)) = cabinet.filter(|_| items.len() > OUTLINE) else {
        return block.bounds_of(set);
    };
    let mut b = Bounds::EMPTY;
    for item in &items[..OUTLINE] {
        let of = item.shape.bounds();
        b.include(of.min);
        b.include(of.max);
    }
    if *family == "Refrigerator" {
        b.min.y -= FRIDGE_DOOR * super::INCH;
    }
    b
}

#[cfg(test)]
mod tests {
    use drift_core::{DVec2, FillKind};

    use super::super::INCH;
    use super::*;

    /// `e`'s block as a copy with `values` draws it.
    fn with(e: &Entry, values: &[(&str, String)], what: &str) -> Block {
        let sketch = e.block.sketch.as_ref().expect("a sketch");
        let mut valued = sketch.sketch_copy();
        let mut of = std::collections::BTreeMap::new();
        for (name, text) in values {
            let id = sketch.variable_named(name).expect(name);
            valued.set_variable_expr(id, text).unwrap();
            of.insert(id, text.clone());
        }
        let mut block = e.block.clone();
        block.items =
            crate::parametric::draw_with(sketch, &of).unwrap_or_else(|e| panic!("{what}: {e:?}"));
        assert_eq!(block.items.len(), e.block.items.len(), "{what}");
        for (now, was) in block.items.iter_mut().zip(&e.block.items) {
            now.under = was.under;
        }
        block.fills = crate::parametric::carry_fills(&e.block.items, &e.block.fills, &block.items);
        crate::parametric::hide(&valued, &mut block.items, &mut block.fills);
        block
    }

    /// How many of a block's curves, and of its fills, are hidden.
    fn hidden(block: &Block) -> (usize, usize) {
        (
            block.items.iter().filter(|i| i.hidden).count(),
            block.fills.iter().filter(|f| f.hidden).count(),
        )
    }

    /// A block's body is `width` by `depth` from its base point, each of its fills finds an
    /// area and (but a wall cabinet's) each area has one paper fill, and exploded its lines
    /// don't lie on one another.
    fn draws_right(mut block: Block, width: f64, depth: f64, what: &str) {
        let areas = crate::blocks::ItemAreas::of(&block.items);
        for f in block.fills.iter().filter(|f| !f.hidden) {
            assert!(areas.at(f).is_some(), "{what}: {:?} has no area", f.seed);
        }
        for under in [false, true] {
            for r in areas.for_fill(under) {
                let papers = block.fills.iter().filter(|f| {
                    !f.hidden
                        && f.kind == FillKind::Paper
                        && f.under == under
                        && areas.at(f).is_some_and(|at| std::ptr::eq(at, r))
                });
                assert!(
                    what.starts_with("Wall Cabinet") || papers.count() == 1,
                    "{what}: the area at {:?}",
                    r.centroid / INCH
                );
            }
        }
        let b = body(&block, AS_DRAWN);
        // (To the solver's precision.)
        let far = DVec2::new(width, -depth) * INCH;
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

    /// Cabinets and refrigerators, at any size and swing and with their boxes ticked or not.
    #[test]
    fn doors_that_swing_draw_right_at_any_size() {
        for e in entries() {
            let fridge = e.family == "Refrigerator";
            let sink = e.family == "Sink Base";
            if matches!(e.family, "Dishwasher" | "Range") {
                continue;
            }
            let counter = sink || e.family == "Base Cabinet";
            let top = if counter { 1.5 } else { 0.0 };
            let doors = if e.type_name == "Single Door" { 1 } else { 2 };
            // (A sink needs a wider and deeper cabinet.)
            let (widths, shallow) = match e.family {
                "Refrigerator" => (vec![28.0, 30.0, 35.75, 48.0], 20.0),
                "Sink Base" => (vec![24.0, 25.5, 33.0, 48.0], 18.0),
                _ => (vec![12.0, 18.25, 25.5, 33.0, 48.0], 12.0),
            };
            for width in widths {
                for (depth, swing) in [
                    (shallow, 0),
                    (24.0, 35),
                    (30.0, 90),
                    (shallow + 1.5, 110),
                    (24.0, 170),
                ] {
                    for (open, knob, two) in [(1, 1, 1), (0, 1, 0), (1, 0, 0), (0, 0, 1)] {
                        let what =
                            format!("{} {width} x {depth}, {swing}, {open}{knob}{two}", e.name);
                        let mut values = vec![
                            ("Width", format!("{width} in")),
                            ("Depth", format!("{depth} in")),
                            ("Swing", format!("{swing}°")),
                            ("Open", open.to_string()),
                            (if fridge { "Handle" } else { "Knob" }, knob.to_string()),
                        ];
                        if sink {
                            values.push(("TwoBowls", two.to_string()));
                        }
                        let block = with(&e, &values, &what);
                        // Of each door, the swing goes with Open; the knob's six curves and
                        // two fills go with Knob. Of a sink, one bowl or the two (each its
                        // eight curves and a drain, and two fills).
                        let bowls = if sink { 2 - two } else { 0 };
                        let of_doors = doors * ((1 - open) + 6 * (1 - knob));
                        let fills = doors * 2 * (1 - knob) + 2 * bowls;
                        assert_eq!(hidden(&block), (of_doors + 9 * bowls, fills), "{what}");
                        // Shut (a door never quite closes: it stands at 0.1°), it has only
                        // its doors and knobs past its front.
                        if open == 0 {
                            let out = -block.bounds_of(AS_DRAWN).min.y / INCH - depth;
                            let tilt = width * 0.1f64.to_radians().sin();
                            let (thick, proud) = if fridge { (0.0, 2.125) } else { (0.75, 1.125) };
                            let door = thick + tilt + if knob == 1 { proud } else { 0.0 };
                            assert!(out <= door.max(top) + 1e-6, "{what}: {out}");
                        }
                        draws_right(block, width, depth + top, &what);
                    }
                }
            }
        }
    }

    /// A dishwasher and the ranges: the door dropped down covers its handle.
    #[test]
    fn doors_that_drop_draw_right_at_any_size() {
        for e in entries() {
            let (top, drop, widths) = match (e.family, e.type_name.as_str()) {
                ("Dishwasher", _) => (1.5, 24.0, [18.0, 24.0, 35.5]),
                ("Range", "4 Burners") => (0.0, 18.0, [24.0, 30.0, 47.5]),
                ("Range", _) => (0.0, 18.0, [30.0, 36.0, 59.5]),
                _ => continue,
            };
            // (Shut, with a handle, to start with.)
            assert_eq!(hidden(&e.block), (3, 1), "{}", e.name);
            for width in widths {
                for depth in [24.0, 26.75, 36.0] {
                    for (open, handle) in [(1, 1), (0, 1), (1, 0), (0, 0)] {
                        let what = format!("{} {width} x {depth}, {open}{handle}", e.name);
                        let values = [
                            ("Width", format!("{width} in")),
                            ("Depth", format!("{depth} in")),
                            ("Open", open.to_string()),
                            ("Handle", handle.to_string()),
                        ];
                        let block = with(&e, &values, &what);
                        let (shut, bare) = (1 - open, 1 - handle);
                        assert_eq!(hidden(&block), (3 * shut + 8 * bare, shut + bare), "{what}");
                        let out = -block.bounds_of(AS_DRAWN).min.y / INCH - depth - top;
                        let past = match (open, handle) {
                            (1, _) => drop,
                            (_, 1) => 1.5,
                            _ => 0.0,
                        };
                        assert!((out - past).abs() < 1e-6, "{what}: {out}");
                        draws_right(block, width, depth + top, &what);
                    }
                }
            }
        }
    }

    /// A wall cabinet is above the cut plane: only its knobs hide what is beneath.
    #[test]
    fn only_a_wall_cabinets_knobs_are_opaque() {
        for (e, knobs) in entries().iter().skip(2).take(2).zip([1, 2]) {
            assert_eq!(e.family, "Wall Cabinet");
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
