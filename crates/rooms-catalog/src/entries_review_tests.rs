//! A second look at the catalog: what the drawings and the app will lean on.

use std::collections::BTreeMap;

use glam::{DVec2, DVec3};

use super::*;

fn get(key: &str) -> &'static Entry {
    entry(key).unwrap_or_else(|| panic!("no entry {key}"))
}

fn with(e: &Entry, sizes: &[(&str, f64)]) -> Vec<Solid> {
    let own: BTreeMap<String, f64> = sizes.iter().map(|(k, v)| (k.to_string(), *v)).collect();
    (e.solids)(&sizes_of(e, &own))
}

fn defaults(e: &Entry) -> Vec<Solid> {
    with(e, &[])
}

/// A frame point from an axis, the two coordinates square to it and the one along it.
fn point(axis: Axis, uv: DVec2, w: f64) -> DVec3 {
    match axis {
        Axis::X => DVec3::new(w, uv.x, uv.y),
        Axis::Y => DVec3::new(uv.x, w, uv.y),
        Axis::Z => DVec3::new(uv.x, uv.y, w),
    }
}

fn bounds(s: &Solid) -> (DVec3, DVec3) {
    let (a, b) = match &s.shape {
        Shape::Box { min, max } => (*min, *max),
        Shape::Cylinder {
            axis,
            center,
            radius,
            from,
            to,
        } => (
            point(*axis, *center - DVec2::splat(*radius), *from),
            point(*axis, *center + DVec2::splat(*radius), *to),
        ),
        Shape::Extrude {
            axis,
            outline,
            from,
            to,
        } => {
            let lo = outline.iter().fold(DVec2::INFINITY, |a, q| a.min(*q));
            let hi = outline.iter().fold(DVec2::NEG_INFINITY, |a, q| a.max(*q));
            (point(*axis, lo, *from), point(*axis, hi, *to))
        }
    };
    (a.min(b), a.max(b))
}

fn bounds_of<'a>(solids: impl IntoIterator<Item = &'a Solid>) -> (DVec3, DVec3) {
    solids.into_iter().map(bounds).fold(
        (DVec3::INFINITY, DVec3::NEG_INFINITY),
        |(lo, hi), (a, b)| (lo.min(a), hi.max(b)),
    )
}

fn part<'a>(solids: &'a [Solid], name: &str) -> (DVec3, DVec3) {
    let found: Vec<&'a Solid> = solids.iter().filter(|s| s.part == name).collect();
    assert!(!found.is_empty(), "no part {name}");
    bounds_of(found)
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

#[test]
fn a_size_called_projection_or_depth_is_how_far_it_comes_off_the_wall() {
    // At the defaults and at both limits, nothing stands further out than the size says.
    for key in [
        "toilet",
        "lavatory",
        "urinal",
        "towel_bar",
        "soap_dispenser",
        "hand_dryer",
        "hook",
        "changing_station",
        "shelf",
        "sconce",
        "counter",
        "banquette",
        "table",
        "chair",
    ] {
        let e = get(key);
        let size = e.sizes.iter().find(|s| s.name == "depth").unwrap();
        for d in [size.min, size.default, size.max] {
            let (lo, hi) = bounds_of(&with(e, &[("depth", d)]));
            assert!(
                close(lo.y, 0.0) && close(hi.y, d),
                "{key} at depth {d}: y {} to {}",
                lo.y,
                hi.y
            );
        }
    }
}

#[test]
fn a_size_called_width_or_length_is_how_long_it_is_along_the_wall() {
    for (key, name) in [
        ("lavatory", "width"),
        ("urinal", "width"),
        ("grab_bar", "length"),
        ("mirror", "width"),
        ("vanity_light", "length"),
        ("towel_bar", "length"),
        ("paper_holder", "width"),
        ("soap_dispenser", "width"),
        ("hand_dryer", "width"),
        ("changing_station", "width"),
        ("shelf", "length"),
        ("base_cabinet", "width"),
        ("wall_cabinet", "width"),
        ("tall_cabinet", "width"),
        ("counter", "length"),
        ("banquette", "length"),
        ("table", "width"),
        ("chair", "width"),
    ] {
        let e = get(key);
        let size = e.sizes.iter().find(|s| s.name == name).unwrap();
        for v in [size.min, size.default, size.max] {
            let (lo, hi) = bounds_of(&with(e, &[(name, v)]));
            assert!(
                close(lo.x, -v / 2.0) && close(hi.x, v / 2.0),
                "{key} at {name} {v}: x {} to {}",
                lo.x,
                hi.x
            );
        }
    }
}

#[test]
fn accessible_heights_come_out_of_the_defaults() {
    // Toilet seat 17 to 19.
    let seat = part(&defaults(get("toilet")), "seat").1.z;
    assert!((17.0..=19.0).contains(&(seat - 0.05)), "seat at {seat}");
    // Lavatory rim 34 at most; grab bar 33 to 36 to its top... its centre is within that.
    assert!(get("lavatory").height <= 34.0);
    assert!((33.0..=36.0).contains(&get("grab_bar").height));
    // Urinal: the rim, not the underside, is what may be 17 at most.
    let u = get("urinal");
    let rim = u.height + part(&defaults(u), "bowl").1.z;
    assert!(close(rim, 17.0), "urinal rim at {rim}");
    // A grab bar is 1 1/4 to 2 across and exactly 1 1/2 clear of the wall, at any diameter.
    let g = get("grab_bar");
    for dia in [1.25, 1.5, 2.0] {
        let bar = part(&with(g, &[("diameter", dia)]), "bar");
        assert!(close(bar.0.y, 1.5), "{dia}: bar {} off the wall", bar.0.y);
        assert!(close(bar.1.y - bar.0.y, dia));
    }
    // A pendant's underside is 66 above the floor under the usual 108 ceiling.
    let p = get("pendant");
    let (lo, hi) = bounds_of(&defaults(p));
    assert!(close(hi.z, 0.0) && close(p.height + lo.z, 66.0), "{lo}");
    // A base cabinet's counter is at 34 1/2, 24 deep without its overhang.
    let b = defaults(get("base_cabinet"));
    assert!(close(part(&b, "counter").1.z, 34.5));
    assert!(close(part(&b, "door 1").1.y, 24.0));
}

#[test]
fn things_to_one_side_are_on_the_right_as_you_face_the_wall() {
    let t = defaults(get("toilet"));
    assert!(part(&t, "button").0.x > part(&t, "bowl").1.x);
    let l = defaults(get("lavatory"));
    assert!(part(&l, "control").0.x > part(&l, "faucet").1.x);
    // The flush valve is on the toilet's axis and reaches the wall.
    let v = part(&t, "flush valve");
    assert!(close(v.0.x + v.1.x, 0.0) && close(v.0.y, 0.0));
}

#[test]
fn every_pull_is_on_its_own_door() {
    for key in ["base_cabinet", "wall_cabinet", "tall_cabinet"] {
        let e = get(key);
        let width = e.sizes.iter().find(|s| s.name == "width").unwrap();
        let mut w = width.min;
        while w <= width.max {
            for doors in 0..=4 {
                let s = with(e, &[("width", w), ("doors", doors as f64)]);
                let n = s.iter().filter(|s| s.part.starts_with("door")).count();
                assert!((1..=4).contains(&n) && (doors == 0 || n == doors));
                for i in 1..=n {
                    let door = part(&s, DOORS[i - 1]);
                    let pull = part(&s, PULLS[i - 1]);
                    assert!(
                        pull.0.x >= door.0.x && pull.1.x <= door.1.x,
                        "{key} {w} wide, {n} doors: pull {i} x {} to {} off door {} to {}",
                        pull.0.x,
                        pull.1.x,
                        door.0.x,
                        door.1.x
                    );
                    assert!(pull.0.z >= door.0.z && pull.1.z <= door.1.z);
                    // On the face of the door, not floating off it or sunk in it.
                    assert!(close(pull.0.y, door.1.y));
                }
            }
            w += 1.5;
        }
    }
}

#[test]
fn a_seat_opening_is_an_egg_inside_the_seat() {
    for tank in [0.0, 1.0] {
        let t = with(get("toilet"), &[("tank", tank)]);
        let hole = t
            .iter()
            .find(|s| s.part == "seat" && s.look == Look::Wire)
            .unwrap();
        let seat = t
            .iter()
            .find(|s| s.part == "seat" && s.look == Look::Solid)
            .unwrap();
        let (h, s) = (bounds(hole), bounds(seat));
        assert!(h.0.x > s.0.x + 1.0 && h.1.x < s.1.x - 1.0);
        assert!(h.0.y > s.0.y + 1.0 && h.1.y < s.1.y - 1.0);
        let Shape::Extrude { outline, .. } = &hole.shape else {
            panic!("the opening is an outline")
        };
        // No straight run across its back: every edge is short beside its width.
        let n = outline.len();
        let longest = (0..n)
            .map(|i| outline[i].distance(outline[(i + 1) % n]))
            .fold(0.0, f64::max);
        assert!(longest < (h.1.x - h.0.x) * 0.3, "an edge {longest} long");
    }
}

#[test]
fn sizes_of_ignores_what_the_entry_does_not_have_and_keeps_no_borrow() {
    let e = get("mirror");
    let get_size = {
        let mut own = BTreeMap::new();
        own.insert("width".to_string(), 30.0);
        own.insert("no such size".to_string(), 5.0);
        own.insert("height".to_string(), f64::INFINITY);
        own.insert("frame".to_string(), -3.0);
        sizes_of(e, &own)
    };
    assert_eq!(get_size("width"), 30.0);
    assert_eq!(get_size("no such size"), 0.0);
    assert_eq!(get_size("height"), 36.0); // not a number to keep: the default
    assert_eq!(get_size("frame"), 0.0); // below the least: the least
    // And every default is within its own limits, so nothing moves when it is set as it is.
    for e in entries() {
        let none = sizes_of(e, &BTreeMap::new());
        for s in e.sizes {
            assert_eq!(none(s.name), s.default, "{} {}", e.key, s.name);
        }
    }
}

#[test]
fn no_two_parts_of_a_thing_that_are_picked_apart_share_a_name_by_accident() {
    // Numbered parts run 1..n without gaps, so "door 2" is always the second from the left.
    let b = with(get("base_cabinet"), &[("width", 96.0)]);
    let xs: Vec<f64> = DOORS.iter().map(|d| part(&b, d).0.x).collect();
    assert!(xs.windows(2).all(|w| w[1] > w[0]), "{xs:?}");
    let v = defaults(get("vanity_light"));
    let xs: Vec<f64> = LAMPS[..8].iter().map(|d| part(&v, d).0.x).collect();
    assert!(xs.windows(2).all(|w| w[1] > w[0]), "{xs:?}");
}
