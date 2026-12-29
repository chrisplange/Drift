//! Drawing a changed model's views again, and which curve is which: edits whose answer is known,
//! each match checked against it.

use std::f64::consts::TAU;

use drift_core::{DVec2, ModelSource};

use super::super::test_models::together;
use super::*;

const V: fn(f64, f64, f64) -> DVec3 = DVec3::new;

fn bracket() -> Mesh {
    part(include_bytes!("../testdata/bracket.stl"))
}

fn every_side() -> Options {
    let mut o = Options::new("m.stl");
    o.sides = Side::ALL.into();
    o
}

/// The record of a model's views, as importing it leaves it.
fn recorded(model: &Model, o: &Options) -> ModelSource {
    let set = model.views(o).unwrap();
    let mut doc = Document::new();
    doc.begin();
    let at = DVec2::new(300.0, -40.0);
    let added = add_to_document(&mut doc, &set, at, 1.0);
    let file = ModelFile::new("m.stl", b"one");
    let id = model
        .remember(&mut doc, &file, o, &set, (&added, at))
        .unwrap();
    doc.commit("Import");
    let source = doc.model(id).unwrap().clone();
    let curves = source.curves().count();
    assert_eq!(curves, set.curve_count(), "every curve is in one view");
    source
}

fn redrawn(old: &ModelSource, model: &Model) -> Redrawn {
    let file = ModelFile::new("m.stl", b"two");
    model.redraw(old, &file, old.unit_mm).unwrap()
}

fn now(v: &RedrawnView) -> &ViewNow {
    v.now.as_ref().unwrap_or_else(|e| panic!("{e}"))
}

/// Every curve is there and as it was, and nothing besides.
#[track_caller]
fn all_same(old: &ModelSource, new: &Redrawn, what: &str) {
    for (was, v) in old.views.iter().zip(&new.views) {
        let now = now(v);
        assert_eq!(was.curves.len(), now.view.curves.len(), "{what}");
        for (c, j) in was.curves.iter().zip(&now.of) {
            let j = j.unwrap_or_else(|| panic!("{what}: {} lost {c:?}", was.side));
            let (a, b) = (c.shape.bounds(), now.view.curves[j].shape.bounds());
            let off = a.min.distance(b.min).max(a.max.distance(b.max));
            assert!(off <= new.near * 2.0, "{what}: {} {c:?}", was.side);
            assert_eq!(c.ink, now.view.curves[j].ink, "{what}");
        }
    }
}

#[test]
fn the_same_file_is_the_same_views_whichever_way_round_it_is() {
    let model = Model::from(bracket());
    let turns = [Turn::NONE, Turn::Y_UP, Turn::NONE.facing(V(0.3, -0.8, 0.4))];
    for (turn, unit) in turns.into_iter().zip([1.0, 25.4, 1000.0]) {
        let o = Options {
            turn,
            unit_mm: unit,
            ..every_side()
        };
        let old = recorded(&model, &o);
        let new = redrawn(&old, &model);
        all_same(&old, &new, "again");
        assert_eq!((new.source.middle, new.source.off), (old.middle, old.off));
        for (v, now_) in old.views.iter().zip(&new.views) {
            assert_eq!((now(now_).view.at, now(now_).view.cut), (v.at, v.cut));
            assert_eq!(&now_.stays, v);
        }
    }
}

/// Models moved in their files draw as they did, whatever the way: along one axis many lines
/// still lie on themselves, which must not pass for a match.
#[test]
fn a_model_moved_in_its_file_matches_curve_for_curve() {
    let whole = bracket();
    let turned = Turn::NONE.facing(V(0.3, -0.8, 0.4));
    for (turn, unit) in [(Turn::Y_UP, 1.0), (turned, 25.4)] {
        let o = Options {
            turn,
            unit_mm: unit,
            ..every_side()
        };
        let old = recorded(&Model::from(whole.clone()), &o);
        for by in [2.0, 10.0, 30.0] {
            for way in [DVec3::X, DVec3::Y, DVec3::Z, V(0.6, -0.5, 0.4)] {
                let by = way * by / unit;
                let moved = whole.clone().mapped(|v| v + by);
                let new = redrawn(&old, &Model::from(moved));
                all_same(&old, &new, &format!("moved by {by}"));
                // The views stay where they are, their middle where the model's is.
                assert!((new.source.middle - old.middle - by).length() < 1e-6);
                let v = new.views.iter().zip(&old.views);
                assert!(v.clone().all(|(n, o)| now(n).view.at == o.at));
            }
        }
    }
}

#[test]
fn a_model_as_much_larger_every_way_is_followed() {
    let whole = bracket();
    let old = recorded(&Model::from(whole.clone()), &every_side());
    for by in [1.01, 1.1, 25.4] {
        let new = redrawn(&old, &Model::from(whole.clone().mapped(|v| v * by)));
        assert!((new.scale - by).abs() < 1e-6);
        for (was, v) in old.views.iter().zip(&new.views) {
            let now = now(v);
            for (c, j) in was.curves.iter().zip(&now.of) {
                let j = j.unwrap_or_else(|| panic!("{by}: {} lost {c:?}", was.side));
                let (a, b) = (c.shape.bounds(), now.view.curves[j].shape.bounds());
                let off = (a.min * by)
                    .distance(b.min)
                    .max((a.max * by).distance(b.max));
                assert!(off <= new.near * 2.0, "{by}: {} {c:?}", was.side);
            }
        }
    }
    // In the unit it is in now, it is as it was.
    let inch = Model::from(whole.mapped(|v| v / 25.4));
    let file = ModelFile::new("m.stl", b"two");
    let new = inch.redraw(&old, &file, 25.4).unwrap();
    assert_eq!(new.scale, 1.0);
    all_same(&old, &new, "in inches");
}

/// Whether what `a` was is where `b` is, as `to` moves places on the view: a line on one line
/// and over some of it, a round over some of it.
fn is_it(a: &Shape, b: &Shape, to: impl Fn(DVec2) -> DVec2, t: f64) -> bool {
    if let (Shape::Line { a: p, b: q }, Shape::Line { a: r, b: s }) = (a, b) {
        let (p, q) = (to(*p), to(*q));
        let way = (q - p).normalize_or_zero();
        let off = |x: DVec2| way.perp_dot(x - p).abs() <= t;
        let (from, till) = (way.dot(*r - p), way.dot(*s - p));
        let over = from.max(till).min(p.distance(q)) - from.min(till).max(0.0);
        return off(*r) && off(*s) && over > -t;
    }
    if [a, b].iter().any(|s| matches!(s, Shape::Line { .. })) {
        return false;
    }
    let along = b.flatten(t * 0.1);
    let on = |p: DVec2| {
        along.windows(2).any(|w| {
            let d = w[1] - w[0];
            let x = ((p - w[0]).dot(d) / d.length_squared()).clamp(0.0, 1.0);
            p.distance(w[0] + d * x) <= t
        })
    };
    let sweep = match a {
        Shape::Arc { sweep, .. } | Shape::Ellipse { sweep, .. } => *sweep,
        _ => TAU,
    };
    let there = (0..=200).filter(|k| on(to(a.point_at(sweep * f64::from(*k) / 200.0))));
    there.count() > 2
}

/// What became of the curves of a model that was stretched.
#[derive(Debug, Default, PartialEq)]
struct Told {
    all: usize,
    lost: usize,
    /// Those now said to be one that has come to lie just where they were: nothing on the view
    /// tells it from them.
    stood_in_for: usize,
}

/// Stretch the bracket past a plane across one of its axes: what each line of the views that
/// look along an axis is now is then known.
fn stretched(axis: usize, past: f64, by: f64) -> Told {
    let whole = bracket();
    let (lo, hi) = whole.bounds();
    let plane = lo + (hi - lo) * past;
    let to = move |v: DVec3| {
        let mut v = v;
        if v[axis] > plane[axis] {
            v[axis] += by;
        }
        v
    };
    let old = recorded(&Model::from(whole.clone()), &every_side());
    let new = redrawn(&old, &Model::from(whole.mapped(to)));
    let mut told = Told::default();
    for (was, v) in old.views.iter().zip(&new.views) {
        let side = Side::named(&was.side).unwrap();
        let camera = side.camera();
        // (On the isometric view a place says nothing of where it is in the model, and a cut
        // across the stretch goes through something else now.)
        let across = side.is_section() && camera.toward[axis] != 0.0;
        if side == Side::Isometric || across {
            continue;
        }
        let now = now(v);
        let middle = new.source.middle;
        let on = |p: DVec2| {
            // (Views look along an axis, so what they don't see of a place doesn't matter.)
            let was = camera.right * p.x + camera.up * p.y + old.middle;
            let far = if camera.toward[axis] == 0.0 {
                to(was) - was
            } else {
                DVec3::ZERO
            };
            camera.flat(was + far - middle)
        };
        for (c, j) in was.curves.iter().zip(&now.of) {
            told.all += 1;
            let Some(j) = j else {
                told.lost += 1;
                continue;
            };
            let is = now.view.curves[*j].shape;
            if is_it(&c.shape, &is, on, new.near * 4.0) {
                continue;
            }
            let (a, b) = (c.shape.bounds(), is.bounds());
            let off = a.min.distance(b.min) + a.max.distance(b.max);
            assert!(
                off < new.near,
                "axis {axis} past {past} by {by}: {}: {c:?} taken for {is:?}",
                was.side
            );
            told.stood_in_for += 1;
        }
    }
    told
}

#[test]
fn a_model_stretched_has_no_curve_taken_for_another() {
    for (axis, past) in [
        (0, 0.3),
        (0, 0.55),
        (0, 0.9),
        (1, 0.3),
        (1, 0.9),
        (2, 0.55),
        (2, 0.9),
    ] {
        for by in [2.0, 10.0, 20.0, 30.0] {
            let told = stretched(axis, past, by);
            // (The flange is 20 in front of the wall's face, and as wide: moved by just that, its
            // edge is where the other's was, in the views from the right and the left.)
            let same = if (axis, past, by) == (1, 0.3, 20.0) {
                2
            } else {
                0
            };
            assert_eq!(told.stood_in_for, same, "axis {axis} past {past} by {by}");
            let most = if (axis, past) == (1, 0.3) { 40 } else { 12 };
            assert!(
                told.lost <= most,
                "axis {axis} past {past} by {by}: {told:?}"
            );
        }
    }
}

/// The plate with its hole of radius `r` moved along by `by`.
fn plate_with(by: f64, r: f64) -> Mesh {
    plate().mapped(|v| {
        if v.truncate().length() < 15.1 {
            (v.truncate() * r / 15.0 + DVec2::new(by, 0.0)).extend(v.z)
        } else {
            v
        }
    })
}

#[test]
fn a_hole_moved_or_bored_larger_is_the_same_hole() {
    let mut o = Options::new("m.stl");
    o.sides = [Side::Front, Side::Top, Side::Back].into();
    let old = recorded(&Model::from(plate()), &o);
    for (by, r) in [
        (2.0, 15.0),
        (10.0, 15.0),
        (30.0, 15.0),
        (0.0, 18.0),
        (0.0, 5.0),
    ] {
        let new = redrawn(&old, &Model::from(plate_with(by, r)));
        for (was, v) in old.views.iter().zip(&new.views) {
            let now = now(v);
            for (c, j) in was.curves.iter().zip(&now.of) {
                let is = j.map(|j| now.view.curves[j].shape);
                let back = if was.side == "back" { -1.0 } else { 1.0 };
                let what = format!("by {by}, {r}: {} {c:?}: {is:?}", was.side);
                match (c.shape, is) {
                    (Shape::Circle { .. }, Some(Shape::Circle { center, radius })) => {
                        assert!(center.distance(DVec2::new(by, 0.0)) < 1e-3, "{what}");
                        assert!((radius - r).abs() < 1e-3, "{what}");
                    }
                    // The hole's side, seen through the plate: the left stays the left.
                    (Shape::Line { a, b }, Some(Shape::Line { a: p, .. }))
                        if (a.x - b.x).abs() < 1e-6 && a.x.abs() < 16.0 =>
                    {
                        let there = a.x.signum() * r + by * back;
                        assert!((p.x - there).abs() < 1e-3, "{what}");
                    }
                    // (A side of a hole of another size joins nothing that says which it is, and
                    // one that moved as far as the plate's edge is off may be anything.)
                    (Shape::Line { a, b }, None) => {
                        let far = by == 30.0 || r != 15.0;
                        assert!((a.x - b.x).abs() < 1e-6 && far, "{what}");
                    }
                    (Shape::Line { .. }, Some(_)) => {
                        let (a, b) = (c.shape.bounds(), is.unwrap().bounds());
                        assert!(
                            a.min.distance(b.min) + a.max.distance(b.max) < 1e-3,
                            "{what}"
                        );
                    }
                    _ => panic!("{what}"),
                }
            }
        }
    }
}

/// A number from 0 to 1, another each time.
fn chance(seed: &mut u64) -> f64 {
    *seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
    (*seed >> 33) as f64 / (1u64 << 31) as f64
}

/// Boxes in a heap, some of them moved, some made larger. Each has a name, so it is known which
/// line is of which: told only by where the lines are, none may pass for another box's.
#[test]
fn no_line_of_one_box_is_taken_for_anothers() {
    let mut seed = 7;
    let (mut all, mut lost) = (0, 0);
    for round in 0..40 {
        let mut at = |most: f64| (chance(&mut seed) * most * 8.0).round() / 8.0;
        let boxes: Vec<(DVec3, DVec3)> = (0..7)
            .map(|_| {
                let lo = V(at(80.0), at(60.0), at(30.0));
                (lo, lo + V(5.0 + at(30.0), 5.0 + at(30.0), 5.0 + at(20.0)))
            })
            .collect();
        let mut after = boxes.clone();
        after[1].0 += V(at(6.0), 0.0, 0.0);
        after[2].1 += V(at(6.0), at(6.0), at(6.0));
        let by = V(at(10.0) - 5.0, at(10.0) - 5.0, 0.0);
        after[3] = (after[3].0 + by, after[3].1 + by);
        after[4] = after[5];
        after[5] = (V(at(80.0), at(60.0), 40.0), V(100.0, 80.0, 50.0));
        let named = |boxes: &[(DVec3, DVec3)]| {
            let names: Vec<String> = (0..boxes.len()).map(|k| format!("Box {k}")).collect();
            let parts: Vec<(&str, &str, Mesh)> = boxes
                .iter()
                .zip(&names)
                .map(|((lo, hi), name)| (name.as_str(), "None", boxed(*lo, *hi)))
                .collect();
            super::super::test_models::obj(&parts)
        };
        let mut o = every_side();
        o.turn = Turn::NONE;
        o.sides.retain(|s| !s.is_section());
        let (was, is) = (named(&boxes), named(&after));
        let plain = |m: &Model| Model::from(m.mesh.clone());
        let old = recorded(&was, &o);
        let named_too = redrawn(&old, &is);
        let new = redrawn(&recorded(&plain(&was), &o), &plain(&is));
        for ((v, n), known) in old.views.iter().zip(&new.views).zip(&named_too.views) {
            let known = &now(known).view.curves;
            assert_eq!(known.len(), now(n).view.curves.len());
            for (c, j) in v.curves.iter().zip(&now(n).of) {
                all += 1;
                let Some(j) = j else {
                    lost += 1;
                    continue;
                };
                // (Box 4 is just where 5 was, and nothing else tells them apart.)
                let who = |parts: &[u32]| -> BTreeSet<u32> {
                    parts.iter().map(|p| if *p == 4 { 5 } else { *p }).collect()
                };
                let (a, b) = (who(&c.origin.parts), who(&known[*j].origin.parts));
                assert!(
                    !a.is_disjoint(&b),
                    "round {round}: {}: {c:?} taken for {:?}",
                    v.side,
                    known[*j]
                );
            }
        }
    }
    // (Most of what is lost is of the boxes that changed.)
    assert!(all > 10_000 && lost * 3 < all, "{lost} of {all} lost");
}

/// Told by their names too, a box that took another's place isn't taken for it.
#[test]
fn an_object_in_anothers_place_is_not_taken_for_it() {
    let block = |x: f64| boxed(V(x, 0.0, 0.0), V(x + 10.0, 10.0, 10.0));
    let row = |names: [&str; 3]| {
        let at = [0.0, 20.0, 40.0];
        let parts: Vec<_> = names
            .iter()
            .zip(at)
            .map(|(name, x)| (*name, "None", block(x)))
            .collect();
        super::super::test_models::obj(&parts)
    };
    let mut o = Options::new("m.stl");
    o.sides = [Side::Front].into();
    let old = recorded(&row(["A", "B", "C"]), &o);
    let on = |shape: &Shape| (shape.bounds().center().x + 25.0) / 20.0;
    // B is taken away and C put where it was; D is new, where C was.
    let new = redrawn(&old, &row(["A", "C", "D"]));
    let v = now(&new.views[0]);
    let mut kept = [0; 3];
    for (c, j) in old.views[0].curves.iter().zip(&v.of) {
        let own = c.origin.parts.clone();
        let Some(j) = j else {
            assert!(own != [0], "A is as it was");
            continue;
        };
        let is = &v.view.curves[*j];
        let names = |of: &ModelSource, parts: &[u32]| -> Vec<String> {
            parts
                .iter()
                .map(|p| of.parts[*p as usize].clone())
                .collect()
        };
        let (a, b) = (names(&old, &own), names(&new.source, &is.origin.parts));
        assert_eq!(a, b, "{} {}", on(&c.shape), on(&is.shape));
        kept[own[0] as usize] += 1;
    }
    assert_eq!((kept[0], kept[1]), (4, 0));
    // Given another name, one is still it: neither name is in the other file.
    let new = redrawn(&old, &row(["A", "Beam", "C"]));
    all_same(&old, &new, "renamed");
}

#[test]
fn a_view_cut_where_the_model_no_longer_is_stays_as_it_was() {
    let mut o = Options::new("m.stl");
    o.sides = [Side::Front, Side::SectionSide].into();
    o.cuts.insert(Side::SectionSide, 0.1);
    let wide = boxed(DVec3::ZERO, V(100.0, 20.0, 20.0));
    let old = recorded(&Model::from(wide), &o);
    // Cut 10 from the right, and now it ends 30 from there.
    let new = redrawn(&old, &Model::from(boxed(DVec3::ZERO, V(70.0, 20.0, 20.0))));
    assert_eq!(new.source.middle, old.middle);
    assert!(new.views[0].now.is_ok());
    let v = &new.views[1];
    assert!(v.now.as_ref().is_err_and(|e| e.contains("cut")));
    assert_eq!(v.stays, old.views[1]);
}

/// A view that stays is of the objects it was of, whatever places the file has them in now: when
/// the model is again as it was, so is every line.
#[test]
fn a_view_that_stays_keeps_to_its_own_objects() {
    let model = |long: f64, names: &[&str]| {
        let solid = |name: &str| match name {
            "Roof" => boxed(V(0.0, 0.0, 30.0), V(long, 40.0, 40.0)),
            "Wall" => boxed(V(0.0, 5.0, 0.0), V(long, 35.0, 30.0)),
            _ => boxed(V(0.0, 10.0, 10.0), V(20.0, 30.0, 20.0)),
        };
        let parts: Vec<_> = names.iter().map(|n| (*n, "None", solid(n))).collect();
        super::super::test_models::obj(&parts)
    };
    let mut o = Options::new("m.stl");
    o.turn = Turn::NONE;
    o.sides = [Side::Front, Side::SectionSide].into();
    o.cuts.insert(Side::SectionSide, 0.1);
    let of = |source: &ModelSource, v: &drift_core::ModelView| -> Vec<Vec<String>> {
        let names = |c: &drift_core::ModelCurve| {
            let parts = c.origin.parts.iter();
            let mut names: Vec<_> = parts.map(|p| source.parts[*p as usize].clone()).collect();
            names.sort();
            names
        };
        v.curves.iter().map(names).collect()
    };
    let whole = ["Roof", "Wall"];
    // One more, listed first; the other way round; and one of them gone.
    for (during, after) in [
        (
            &["Annex", "Roof", "Wall"][..],
            &["Annex", "Roof", "Wall"][..],
        ),
        (&["Wall", "Roof"], &whole),
        (&["Annex", "Wall"], &whole),
    ] {
        let old = recorded(&model(100.0, &whole), &o);
        let was = of(&old, &old.views[1]);
        assert!(was.iter().any(|n| *n == ["Roof"]) && was.iter().any(|n| *n == ["Wall"]));
        // Cut at 90, where it is 60 long now.
        let short = redrawn(&old, &model(60.0, during));
        let v = &short.views[1];
        assert!(v.now.is_err());
        let left = |names: &Vec<String>| -> Vec<String> {
            let there = names.iter().filter(|n| during.contains(&n.as_str()));
            there.cloned().collect()
        };
        let left: Vec<_> = was.iter().map(left).collect();
        assert_eq!(of(&short.source, &v.stays), left, "{during:?}");
        let mut record = short.source.clone();
        record.views = short.views.iter().map(|v| v.stays.clone()).collect();
        let again = redrawn(&record, &model(100.0, after));
        let v = now(&again.views[1]);
        assert!(v.of.iter().all(Option::is_some), "{during:?}: {:?}", v.of);
        assert_eq!(v.view.curves.len(), v.of.len(), "{during:?}");
    }
}

#[test]
fn a_section_stays_cut_where_it_was_when_the_model_grows() {
    let mut o = Options::new("m.stl");
    o.sides = [Side::SectionSide].into();
    let step = |long: f64| {
        together(&[
            boxed(DVec3::ZERO, V(60.0, 20.0, 20.0)),
            boxed(V(60.0, 0.0, 0.0), V(long, 20.0, 40.0)),
        ])
    };
    // Through the low part, 50 in; the middle of the longer one is in the high part.
    let old = recorded(&Model::from(step(100.0)), &o);
    let new = redrawn(&old, &Model::from(step(300.0)));
    let v = now(&new.views[0]);
    assert_eq!(v.view.cut, old.views[0].cut);
    assert!(v.of.iter().all(Option::is_some), "{:?}", v.of);
    assert!(v.view.hatches.len() == 1 && v.view.hatches[0].boundary.len() == 4);
}

/// A box by its number, its corners and how far it is turned about the lower one, seen from
/// above.
type Turned = (usize, DVec3, DVec3, f64);

fn turned_box((_, lo, _, turn): Turned, v: DVec3) -> DVec3 {
    let off = DVec2::from_angle(turn).rotate((v - lo).truncate());
    lo + off.extend(v.z - lo.z)
}

/// The edges of these boxes that a line of a view may be of: which box, which way the edge runs
/// and which of the four that do. (Those that lie along it on the view.)
fn edges_there(
    shape: &Shape,
    side: Side,
    middle: DVec3,
    boxes: &[Turned],
) -> BTreeSet<(usize, usize, u8)> {
    let Shape::Line { a: p, b: q } = *shape else {
        panic!("boxes have straight edges: {shape:?}");
    };
    let camera = side.camera();
    let mut there = BTreeSet::new();
    for of @ (k, lo, hi, _) in boxes {
        for axis in 0..3 {
            for corner in 0..4 {
                let mut from = *lo;
                for (bit, other) in [(axis + 1) % 3, (axis + 2) % 3].into_iter().enumerate() {
                    if corner & (1 << bit) != 0 {
                        from[other] = hi[other];
                    }
                }
                let mut to = from;
                to[axis] = hi[axis];
                let [r, s] = [from, to].map(|v| camera.flat(turned_box(*of, v) - middle));
                let (way, long) = ((s - r).normalize_or_zero(), r.distance(s));
                let on = [p, q].iter().all(|p| way.perp_dot(*p - r).abs() < 1e-2);
                let (p, q) = (way.dot(p - r), way.dot(q - r));
                if on && p.max(q).min(long) > p.min(q).max(0.0) {
                    there.insert((*k, axis, corner));
                }
            }
        }
    }
    there
}

/// A few boxes before and behind each other, one of them longer, moved or gone: many a line ends
/// where another box hides the rest of it. Each is still an edge it was, or lost.
#[test]
fn no_edge_of_a_box_is_taken_for_another_of_it() {
    let (mut all, mut lost, mut wrong) = (0, 0, 0);
    // (In the last two, two pieces of one edge moved alike, and were taken for another's.)
    for round in (0..600_u64).chain([2675, 11_068]) {
        let mut seed = round * 104_729 + 5;
        let mut at = |least: f64, most: f64| least + chance(&mut seed) * (most - least);
        let count = 2 + (round % 3) as usize;
        let turn = if round % 7 < 3 { 1.0 } else { 0.0 };
        let mut one = |k| {
            let lo = V(at(0.0, 60.0), at(0.0, 60.0), at(0.0, 60.0));
            let hi = lo + V(at(10.0, 50.0), at(10.0, 50.0), at(10.0, 50.0));
            (k, lo, hi, at(-1.5, 1.5) * turn)
        };
        let boxes: Vec<_> = (0..count).map(&mut one).collect();
        let mut after = boxes.clone();
        let another = one(count);
        let by = V(at(1.0, 10.0), at(-10.0, 10.0), at(-10.0, 10.0));
        match round % 5 {
            0 => after[0].2.x += by.x,
            1 => after[0].2.z += by.x,
            2 => (after[0].1, after[0].2) = (after[0].1 + by, after[0].2 + by),
            3 => after[0].1 -= by.abs(),
            _ => after[0] = another,
        }
        let model = |boxes: &[Turned]| {
            let named = boxes.iter().map(|(k, ..)| format!("Box {k}"));
            let named: Vec<String> = named.collect();
            let parts = boxes.iter().zip(&named);
            let parts: Vec<_> = parts
                .map(|(of, name)| {
                    let solid = boxed(of.1, of.2).mapped(|v| turned_box(*of, v));
                    (name.as_str(), "None", solid)
                })
                .collect();
            super::super::test_models::obj(&parts)
        };
        let mut o = every_side();
        o.turn = Turn::NONE;
        o.hidden = round % 2 == 0;
        o.sides = [Side::Front, Side::Top, Side::Right].into();
        let (mut was, mut is) = (model(&boxes), model(&after));
        if round % 4 < 2 {
            (was, is) = (Model::from(was.mesh), Model::from(is.mesh));
        }
        let old = recorded(&was, &o);
        let new = redrawn(&old, &is);
        for (v, n) in old.views.iter().zip(&new.views) {
            let side = Side::named(&v.side).unwrap();
            for (c, j) in v.curves.iter().zip(&now(n).of) {
                all += 1;
                let Some(j) = j else {
                    lost += 1;
                    continue;
                };
                let is = &now(n).view.curves[*j].shape;
                let own = edges_there(&c.shape, side, old.middle, &boxes);
                assert!(!own.is_empty(), "{c:?} is of nothing");
                if own.is_disjoint(&edges_there(is, side, new.source.middle, &after)) {
                    wrong += 1;
                    eprintln!("round {round}: {}: {:?} taken for {is:?}", v.side, c.shape);
                }
            }
        }
    }
    assert_eq!(wrong, 0);
    assert!(all > 20_000 && lost * 6 < all, "{lost} of {all} lost");
}

/// What is seen of an edge of the lower box ended where the upper one hid the rest. That is longer
/// by 8 now and hides it all: between where its ends went is another edge, across the one there was.
#[test]
fn an_edge_that_ends_behind_another_box_is_not_taken_for_one_across_it() {
    let model = |right: f64| {
        Model::from(together(&[
            boxed(V(13.0, 2.0, 50.0), V(right, 44.0, 99.0)),
            boxed(V(24.0, 35.0, 26.0), V(36.0, 76.0, 62.0)),
        ]))
    };
    let mut o = Options::new("m.stl");
    (o.turn, o.hidden) = (Turn::NONE, true);
    o.sides = [Side::Top].into();
    let old = recorded(&model(31.0), &o);
    let new = redrawn(&old, &model(39.0));
    let level = |s: &Shape| s.bounds().size().y < 1e-6;
    let v = now(&new.views[0]);
    let mut lost = 0;
    for (c, j) in old.views[0].curves.iter().zip(&v.of) {
        match j {
            Some(j) => assert_eq!(level(&c.shape), level(&v.view.curves[*j].shape), "{c:?}"),
            None => lost += 1,
        }
    }
    assert_eq!(lost, 1, "the edge that is all behind the other box now");
}

/// A solid cylinder of radius `r` from one height to another.
fn rod(r: f64, from: f64, to: f64) -> Mesh {
    super::super::test_models::shaft(&[(from, r)], to, 64)
}

/// A pipe `long`, from its inner radius to its outer.
fn pipe(inner: f64, outer: f64, long: f64) -> Mesh {
    let ring = |r: f64| -> Vec<DVec2> {
        let turn = |i: u32| DVec2::from_angle(TAU * f64::from(i) / 64.0);
        (0..64).map(|i| turn(i) * r).collect()
    };
    super::super::test_models::holed(&ring(outer), &ring(inner), long)
}

/// What the circles about the middle of the view from above are when `old` becomes `new`: each
/// radius there was, and which it is now.
fn circles_become(old: &Mesh, new: &Mesh) -> Vec<(i64, Option<i64>)> {
    let mut out = BTreeSet::new();
    for side in [Side::Top, Side::Bottom, Side::Isometric, Side::SectionPlan] {
        let mut o = Options::new("m.stl");
        o.turn = Turn::NONE;
        o.sides = [side].into();
        let old = recorded(&Model::from(old.clone()), &o);
        let new = redrawn(&old, &Model::from(new.clone()));
        let v = now(&new.views[0]);
        let radius = |s: &Shape| match *s {
            Shape::Circle { radius, .. } => Some(radius.round() as i64),
            _ => None,
        };
        for (c, j) in old.views[0].curves.iter().zip(&v.of) {
            if let Some(was) = radius(&c.shape) {
                out.insert((was, j.and_then(|j| radius(&v.view.curves[j].shape))));
            }
        }
    }
    out.into_iter().collect()
}

#[test]
fn a_hole_is_not_taken_for_a_boss_or_a_flange_about_the_same_middle() {
    let block = || boxed(V(-50.0, -30.0, 0.0), V(50.0, 30.0, 20.0));
    // The hole filled, and a boss put there, through the block: smaller, as large, larger.
    for r in [8.0, 15.0, 22.0] {
        let boss = together(&[block(), rod(r, 20.0, 35.0)]);
        assert_eq!(circles_become(&plate(), &boss), [(15, None)], "{r}");
        assert_eq!(circles_become(&boss, &plate()), [(r as i64, None)], "{r}");
    }
    // The bore of a pipe filled, and a flange put on it.
    let flanged = together(&[rod(10.0, 0.0, 20.0), rod(20.0, -5.0, 0.0)]);
    let was = circles_become(&pipe(5.0, 10.0, 20.0), &flanged);
    assert!(was.contains(&(5, None)), "{was:?}");
    assert!(!was.contains(&(5, Some(20))), "{was:?}");
    // One end of a shaft taken off and a flange put on: that is past the rest of the shaft.
    let shaft = together(&[rod(10.0, 0.0, 20.0), rod(5.0, 20.0, 30.0)]);
    let was = circles_become(&shaft, &flanged);
    assert!(!was.contains(&(5, Some(20))), "{was:?}");
    // A bore made wider is still the bore, and the pipe's outside its outside.
    let was = circles_become(&pipe(5.0, 10.0, 20.0), &pipe(7.0, 14.0, 20.0));
    assert_eq!(was, [(5, Some(7)), (10, Some(14))]);
}

/// Rods and pipes one on another, some of them gone, new or of another size: what was a hole is
/// one, what was an outside is one, and none has passed over another that is still there.
#[test]
fn no_hole_among_many_rounds_is_taken_for_an_outside() {
    let (mut all, mut lost, mut resized) = (0, 0, 0);
    for round in 0..300_u64 {
        let mut seed = round * 7919 + 13;
        let mut at = |least: f64, most: f64| least + chance(&mut seed) * (most - least);
        let mut one = |_| {
            let r = at(6.0, 40.0);
            let bore = at(-0.5, 0.9);
            (r, (bore > 0.1).then_some(r * bore))
        };
        let was: Vec<(f64, Option<f64>)> = (0..3).map(&mut one).collect();
        let mut is = was.clone();
        match round % 4 {
            0 => is[0] = one(0),
            1 => is[1].0 *= 1.1,
            2 => is[2].1 = is[2].1.xor(Some(is[2].0 * 0.6)),
            _ => (is[0], is[1].1) = (one(0), None),
        }
        // (On a plate that is always there, so the size of it all is.)
        let model = |all: &[(f64, Option<f64>)]| {
            let mut parts = vec![boxed(V(-50.0, -50.0, -5.0), V(50.0, 50.0, 0.0))];
            for ((r, bore), z) in all.iter().zip([0.0, 10.0, 20.0]) {
                parts.push(match bore {
                    Some(bore) => pipe(*bore, *r, 10.0).mapped(|v| v + V(0.0, 0.0, z)),
                    None => rod(*r, z, z + 10.0),
                });
            }
            parts.push(boxed(V(45.0, 45.0, 0.0), V(50.0, 50.0, 30.0)));
            Model::from(together(&parts))
        };
        let mut o = Options::new("m.stl");
        o.turn = Turn::NONE;
        o.sides = [Side::Top].into();
        let old = recorded(&model(&was), &o);
        let new = redrawn(&old, &model(&is));
        let radius = |s: &Shape| match *s {
            Shape::Circle { radius, .. } => Some(radius),
            _ => None,
        };
        let is_a = |all: &[(f64, Option<f64>)], r: f64| {
            let near = |x: f64| (x - r).abs() < 1e-2;
            let hole = all.iter().any(|(_, bore)| bore.is_some_and(near));
            (hole, all.iter().any(|(r, _)| near(*r)))
        };
        let v = now(&new.views[0]);
        for (c, j) in old.views[0].curves.iter().zip(&v.of) {
            let Some(r) = radius(&c.shape) else { continue };
            all += 1;
            let Some(to) = j.and_then(|j| radius(&v.view.curves[j].shape)) else {
                lost += 1;
                continue;
            };
            let (a, b) = (is_a(&was, r), is_a(&is, to));
            assert!((a.0 && b.0) || (a.1 && b.1), "round {round}: {r} is {to}");
            resized += usize::from((r - to).abs() > 1e-2);
        }
    }
    assert!(
        all > 1000 && lost * 4 < all && resized > 50,
        "{all} {lost} {resized}"
    );
}
