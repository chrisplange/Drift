use std::collections::BTreeMap;

use glam::{DVec2, DVec3};
use rooms_model::{Host, Item};

use super::*;

const EPS: f64 = 1e-9;

fn defaults(e: &Entry) -> Vec<Solid> {
    (e.solids)(&sizes_of(e, &BTreeMap::new()))
}

fn with(e: &Entry, sizes: &[(&str, f64)]) -> Vec<Solid> {
    let m: BTreeMap<String, f64> = sizes.iter().map(|(k, v)| (k.to_string(), *v)).collect();
    (e.solids)(&sizes_of(e, &m))
}

fn get(key: &str) -> &'static Entry {
    entry(key).unwrap()
}

/// A point of an axis-and-plane pair in the frame: `uv` in the order x, y, z without the axis.
fn point(axis: Axis, uv: DVec2, w: f64) -> DVec3 {
    match axis {
        Axis::X => DVec3::new(w, uv.x, uv.y),
        Axis::Y => DVec3::new(uv.x, w, uv.y),
        Axis::Z => DVec3::new(uv.x, uv.y, w),
    }
}

fn bounds(s: &Solid) -> (DVec3, DVec3) {
    match &s.shape {
        Shape::Box { min, max } => (*min, *max),
        Shape::Cylinder {
            axis,
            center,
            radius,
            from,
            to,
        } => {
            let r = DVec2::splat(*radius);
            (
                point(*axis, *center - r, *from),
                point(*axis, *center + r, *to),
            )
        }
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
    }
}

fn bounds_of(solids: &[Solid]) -> (DVec3, DVec3) {
    solids.iter().map(bounds).fold(
        (DVec3::INFINITY, DVec3::NEG_INFINITY),
        |(lo, hi), (a, b)| (lo.min(a), hi.max(b)),
    )
}

/// Everything that must be true of an entry's solids, whatever its sizes.
fn check(e: &Entry, solids: &[Solid], what: &str) {
    let ctx = format!("{} ({what})", e.key);
    assert!(!solids.is_empty(), "{ctx}: no solids");
    assert!(
        solids.len() <= 20,
        "{ctx}: {} solids is too many",
        solids.len()
    );
    for s in solids {
        assert!(!s.part.is_empty(), "{ctx}: a part with no name");
        match &s.shape {
            Shape::Box { min, max } => {
                assert!(
                    min.is_finite() && max.is_finite(),
                    "{ctx}: {} not finite",
                    s.part
                );
                assert!(
                    (*max - *min).min_element() > 1e-3,
                    "{ctx}: {} is a flat box",
                    s.part
                );
            }
            Shape::Cylinder {
                center,
                radius,
                from,
                to,
                ..
            } => {
                assert!(
                    center.is_finite() && radius.is_finite() && from.is_finite() && to.is_finite(),
                    "{ctx}"
                );
                assert!(
                    *radius > 1e-3 && to - from > 1e-3,
                    "{ctx}: {} is no cylinder",
                    s.part
                );
            }
            Shape::Extrude {
                outline, from, to, ..
            } => {
                assert!(
                    outline.iter().all(|q| q.is_finite()) && from.is_finite() && to.is_finite(),
                    "{ctx}"
                );
                assert!(
                    outline.len() >= 3 && to - from > 1e-3,
                    "{ctx}: {} is no extrusion",
                    s.part
                );
                assert!(
                    area(outline) > 1e-3,
                    "{ctx}: {} is not counter-clockwise",
                    s.part
                );
                let n = outline.len();
                for i in 0..n {
                    assert!(
                        outline[i].distance(outline[(i + 1) % n]) > 1e-6,
                        "{ctx}: {} repeats a point",
                        s.part
                    );
                }
                assert!(!crosses_itself(outline), "{ctx}: {} crosses itself", s.part);
            }
        }
    }
    let (lo, hi) = bounds_of(solids);
    assert!(lo.is_finite() && hi.is_finite(), "{ctx}: bounds not finite");
    assert!(
        lo.min_element() > -200.0 && hi.max_element() < 400.0,
        "{ctx}: bounds {lo} to {hi}"
    );
    // Centred along the wall, give or take a control or a button to one side.
    assert!(
        (lo.x + hi.x).abs() <= 8.0,
        "{ctx}: off centre, x {} to {}",
        lo.x,
        hi.x
    );

    if e.key == "pendant" {
        // Hung from its origin, centred on it.
        assert!(
            hi.z.abs() < EPS && (lo.y + hi.y).abs() < EPS,
            "{ctx}: bounds {lo} to {hi}"
        );
        return;
    }
    // Nothing is inside the wall, and it touches the wall.
    assert!(lo.y.abs() < EPS, "{ctx}: its back is at y = {}", lo.y);
    match e.reference {
        Reference::Floor => assert!(lo.z.abs() < EPS, "{ctx}: its foot is at z = {}", lo.z),
        Reference::Bottom => assert!(lo.z.abs() < EPS, "{ctx}: its underside is at z = {}", lo.z),
        Reference::Center => assert!((lo.z + hi.z).abs() < EPS, "{ctx}: z {} to {}", lo.z, hi.z),
        Reference::Top => {
            // Its top surface is at 0 (a faucet or a backsplash may stand above it).
            let tops = solids.iter().filter(|s| bounds(s).1.z.abs() < EPS).count();
            assert!(
                tops > 0 && lo.z < -0.2,
                "{ctx}: nothing has its top at z = 0"
            );
        }
    }
}

fn crosses_itself(o: &[DVec2]) -> bool {
    let n = o.len();
    let cross = |a: DVec2, b: DVec2, c: DVec2| (b - a).perp_dot(c - a);
    for i in 0..n {
        for j in (i + 2)..n {
            if i == 0 && j == n - 1 {
                continue;
            }
            let (a, b, c, d) = (o[i], o[(i + 1) % n], o[j], o[(j + 1) % n]);
            if cross(a, b, c) * cross(a, b, d) < -1e-12 && cross(c, d, a) * cross(c, d, b) < -1e-12
            {
                return true;
            }
        }
    }
    false
}

#[test]
fn the_catalog_has_every_entry_once() {
    let want = [
        "toilet",
        "lavatory",
        "urinal",
        "grab_bar",
        "mirror",
        "vanity_light",
        "sconce",
        "pendant",
        "towel_bar",
        "paper_holder",
        "soap_dispenser",
        "hand_dryer",
        "hook",
        "changing_station",
        "shelf",
        "base_cabinet",
        "wall_cabinet",
        "tall_cabinet",
        "counter",
        "banquette",
        "table",
        "chair",
    ];
    let have: Vec<&str> = entries().iter().map(|e| e.key).collect();
    assert_eq!(have, want);
    for k in want {
        assert_eq!(entry(k).map(|e| e.key), Some(k));
    }
    assert!(entry("no such thing").is_none());
    assert!(entry("").is_none());
}

#[test]
fn entries_are_well_formed() {
    for e in entries() {
        assert!(!e.name.is_empty(), "{}", e.key);
        assert!(!e.sizes.is_empty(), "{}: nothing to set", e.key);
        let mut names: Vec<&str> = e.sizes.iter().map(|s| s.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), e.sizes.len(), "{}: a size named twice", e.key);
        for s in e.sizes {
            assert!(!s.label.is_empty(), "{}.{}", e.key, s.name);
            assert!(
                s.min <= s.default && s.default <= s.max && s.min < s.max,
                "{}.{}",
                e.key,
                s.name
            );
        }
        match e.reference {
            Reference::Floor => assert_eq!(e.height, 0.0, "{}", e.key),
            _ => assert!(e.height > 0.0 && e.height <= 120.0, "{}", e.key),
        }
        assert_eq!(
            e.reference == Reference::Top && e.key == "pendant",
            e.group == Group::Lighting && e.dim_note.is_empty()
        );
    }
}

#[test]
fn default_solids_are_sound() {
    for e in entries() {
        let s = defaults(e);
        check(e, &s, "defaults");
        assert!(
            s.len() >= 2 && s.len() <= 13,
            "{}: {} solids",
            e.key,
            s.len()
        );
    }
}

#[test]
fn solids_are_sound_at_every_limit() {
    for e in entries() {
        // Everything at its least, everything at its most, and each size alone at each end.
        let all = |f: fn(&Size) -> f64| e.sizes.iter().map(|s| (s.name, f(s))).collect::<Vec<_>>();
        check(e, &with(e, &all(|s| s.min)), "all least");
        check(e, &with(e, &all(|s| s.max)), "all most");
        for s in e.sizes {
            check(
                e,
                &with(e, &[(s.name, s.min)]),
                &format!("{} least", s.name),
            );
            check(e, &with(e, &[(s.name, s.max)]), &format!("{} most", s.name));
            for other in e.sizes {
                check(
                    e,
                    &with(e, &[(s.name, s.min), (other.name, other.max)]),
                    "one least, one most",
                );
            }
        }
    }
}

#[test]
fn sizes_are_defaults_with_the_items_own_over_them_clamped() {
    let e = get("grab_bar");
    let none = sizes_of(e, &BTreeMap::new());
    assert_eq!(none("length"), 42.0);
    assert_eq!(none("vertical"), 0.0);
    assert_eq!(none("no such size"), 0.0);

    let mut m = BTreeMap::new();
    m.insert("length".to_string(), 36.0);
    m.insert("stray".to_string(), 5.0);
    let f = sizes_of(e, &m);
    assert_eq!(f("length"), 36.0);
    assert_eq!(f("diameter"), 1.25);
    assert_eq!(f("stray"), 0.0);

    m.insert("length".to_string(), 1.0e9);
    assert_eq!(sizes_of(e, &m)("length"), 60.0);
    m.insert("length".to_string(), -3.0);
    assert_eq!(sizes_of(e, &m)("length"), 12.0);
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        m.insert("length".to_string(), bad);
        assert_eq!(sizes_of(e, &m)("length"), 42.0);
    }
}

#[test]
fn solids_functions_survive_any_sizes() {
    // Called directly with nonsense, not through `sizes_of`.
    for e in entries() {
        for v in [f64::NAN, f64::INFINITY, -1.0e12, 1.0e12, 0.0] {
            let s = (e.solids)(&|_| v);
            check(e, &s, &format!("all {v}"));
        }
    }
}

fn item(kind: &str, sizes: &[(&str, f64)]) -> Item {
    Item {
        kind: kind.into(),
        host: Host::Floor {
            at: DVec2::ZERO,
            angle: 0.0,
            z: 0.0,
        },
        sizes: sizes.iter().map(|(k, v)| (k.to_string(), *v)).collect(),
        code: String::new(),
        finish: None,
    }
}

#[test]
fn solids_of_an_item() {
    assert!(solids_of(&item("no such thing", &[])).is_empty());
    assert_eq!(solids_of(&item("toilet", &[])), defaults(get("toilet")));
    let (lo, hi) = bounds_of(&solids_of(&item(
        "mirror",
        &[("width", 30.0), ("height", 60.0)],
    )));
    assert_eq!((hi.x - lo.x, hi.z - lo.z), (30.0, 60.0));
    // Clamped on the way: a mirror can't be a mile wide.
    let (lo, hi) = bounds_of(&solids_of(&item("mirror", &[("width", 63360.0)])));
    assert_eq!(hi.x - lo.x, 120.0);
}

fn extent(solids: &[Solid]) -> DVec3 {
    let (lo, hi) = bounds_of(solids);
    hi - lo
}

#[test]
fn the_office_numbers() {
    // Toilet: about 28" out and 14 1/2" wide, seat at 17 1/2", flush valve to 34".
    let t = defaults(get("toilet"));
    let (lo, hi) = bounds_of(&t);
    assert_eq!((lo.y, hi.y), (0.0, 28.0));
    assert_eq!(hi.z, 34.0);
    let seat = t
        .iter()
        .filter(|s| s.part == "seat" && s.look == Look::Solid)
        .map(|s| bounds(s).1.z)
        .fold(0.0, f64::max);
    assert_eq!(seat, 17.5);
    let bowl = t
        .iter()
        .filter(|s| s.part == "bowl")
        .map(bounds)
        .fold((DVec3::INFINITY, DVec3::NEG_INFINITY), |a, b| {
            (a.0.min(b.0), a.1.max(b.1))
        });
    assert!((bowl.1.x - bowl.0.x - 14.5).abs() < 1e-9);

    // Lavatory: 20 x 5 and 14 1/2" out, the rim at the reference, the faucet 7 1/2" over it.
    let l = defaults(get("lavatory"));
    let basin: Vec<&Solid> = l
        .iter()
        .filter(|s| s.part == "basin" && s.look == Look::Solid)
        .collect();
    let (lo, hi) = basin
        .iter()
        .map(|s| bounds(s))
        .fold((DVec3::INFINITY, DVec3::NEG_INFINITY), |a, b| {
            (a.0.min(b.0), a.1.max(b.1))
        });
    assert_eq!(
        (lo, hi),
        (DVec3::new(-10.0, 0.0, -5.0), DVec3::new(10.0, 14.5, 0.0))
    );
    let spout = l.iter().find(|s| s.part == "faucet").unwrap();
    assert!(
        matches!(&spout.shape, Shape::Cylinder { axis: Axis::Y, center, .. } if *center == DVec2::new(0.0, 7.5))
    );
    assert_eq!(get("lavatory").height, 34.0);
    assert!(
        with(get("lavatory"), &[("faucet", 0.0)])
            .iter()
            .all(|s| s.part == "basin")
    );

    assert_eq!(get("grab_bar").height, 34.5);
    assert_eq!(get("vanity_light").height, 90.0);
    assert_eq!(get("vanity_light").dim_note, "J. BOX O.C.");
    assert_eq!(get("sconce").height, 74.0);
    assert_eq!(get("paper_holder").height, 18.0);
    assert_eq!(get("hand_dryer").height, 36.0);
    assert_eq!(get("changing_station").height, 28.0);
    assert_eq!(extent(&defaults(get("hand_dryer"))).x, 9.5);
    assert_eq!(extent(&defaults(get("hand_dryer"))).z, 15.5);
    assert_eq!(extent(&defaults(get("paper_holder"))).x, 11.0);
}

#[test]
fn a_grab_bar_is_a_bar_on_two_flanges_either_way_up() {
    let e = get("grab_bar");
    for len in [42.0, 36.0, 18.0] {
        let h = with(e, &[("length", len)]);
        assert_eq!(h.len(), 5);
        let x = extent(&h);
        assert!((x.x - len).abs() < EPS && (x.z - 3.0).abs() < EPS, "{x}");
        // 1 1/2" between the bar and the wall.
        let bar = h.iter().find(|s| s.part == "bar").unwrap();
        assert!((bounds(bar).0.y - 1.5).abs() < EPS);
        assert!(matches!(bar.shape, Shape::Cylinder { axis: Axis::X, .. }));

        let v = with(e, &[("length", len), ("vertical", 1.0)]);
        let x = extent(&v);
        assert!((x.z - len).abs() < EPS && (x.x - 3.0).abs() < EPS, "{x}");
        let bar = v.iter().find(|s| s.part == "bar").unwrap();
        assert!(matches!(bar.shape, Shape::Cylinder { axis: Axis::Z, .. }));
        assert_eq!(
            v.iter()
                .filter(|s| matches!(s.shape, Shape::Cylinder { axis: Axis::Y, .. }))
                .count(),
            4
        );
    }
}

#[test]
fn a_mirror_is_glass_in_a_frame() {
    let m = defaults(get("mirror"));
    let glass: Vec<&Solid> = m.iter().filter(|s| s.look == Look::Glass).collect();
    assert_eq!(glass.len(), 1);
    assert_eq!(m.iter().filter(|s| s.part == "frame").count(), 4);
    // The glass is 1 1/2" in from each edge and behind the frame's face.
    let (lo, hi) = bounds(glass[0]);
    assert_eq!((lo.x, hi.x, lo.z, hi.z), (-10.5, 10.5, 1.5, 34.5));
    assert!(hi.y < bounds_of(&m).1.y);
    // No frame: a sheet of glass, the full size.
    let bare = with(get("mirror"), &[("frame", 0.0)]);
    assert_eq!(bare.len(), 1);
    assert_eq!(bare[0].look, Look::Glass);
    assert_eq!(extent(&bare).x, 24.0);
}

#[test]
fn a_vanity_light_has_a_lamp_to_six_inches_or_as_many_as_asked() {
    let e = get("vanity_light");
    let lamps = |s: &[Solid]| s.iter().filter(|s| s.part.starts_with("lamp")).count();
    assert_eq!(lamps(&defaults(e)), 8);
    assert_eq!(lamps(&with(e, &[("length", 36.0)])), 6);
    assert_eq!(lamps(&with(e, &[("lamps", 3.0)])), 3);
    assert_eq!(lamps(&with(e, &[("length", 6.0), ("lamps", 12.0)])), 12);
    // Lamps point out of the wall, evenly spaced, clear of each other, each its own part.
    let d = defaults(e);
    let xs: Vec<f64> = d
        .iter()
        .filter_map(|s| match &s.shape {
            Shape::Cylinder {
                axis: Axis::Y,
                center,
                radius,
                ..
            } => {
                assert_eq!(*radius, 1.625);
                Some(center.x)
            }
            _ => None,
        })
        .collect();
    assert_eq!(xs.len(), 8);
    assert!(xs.windows(2).all(|w| (w[1] - w[0] - 6.0).abs() < EPS));
    assert!((xs[0] + xs[7]).abs() < EPS);
    let mut parts: Vec<&str> = d.iter().map(|s| s.part).collect();
    parts.sort_unstable();
    parts.dedup();
    assert_eq!(parts.len(), 9);
    assert_eq!(extent(&d), DVec3::new(48.0, 4.25, 4.25));
}

#[test]
fn cabinets_have_doors_a_kick_and_a_counter() {
    let doors = |s: &[Solid]| s.iter().filter(|s| s.part.starts_with("door")).count();
    let b = get("base_cabinet");
    let d = defaults(b);
    assert_eq!(doors(&d), 2);
    assert_eq!(doors(&with(b, &[("width", 18.0)])), 1);
    assert_eq!(doors(&with(b, &[("width", 96.0)])), 4);
    assert_eq!(doors(&with(b, &[("width", 96.0), ("doors", 3.0)])), 3);
    assert_eq!(bounds_of(&d).1.z, 38.5); // the backsplash, 4" over a 34 1/2" counter
    let counter = d.iter().find(|s| s.part == "counter").unwrap();
    assert_eq!(bounds(counter).1.z, 34.5);
    assert_eq!(bounds(counter).1.y, 25.0);
    // The kick is set back under the doors.
    let kick = bounds(d.iter().find(|s| s.part == "toe kick").unwrap());
    let door = bounds(d.iter().find(|s| s.part == "door 1").unwrap());
    assert_eq!((kick.0.z, kick.1.z, door.0.z > kick.1.z), (0.0, 4.0, true));
    assert_eq!(door.1.y - kick.1.y, 3.0);
    // Doors fill the width without overlapping.
    let d4 = with(b, &[("width", 96.0)]);
    let mut spans: Vec<(f64, f64)> = d4
        .iter()
        .filter(|s| s.part.starts_with("door"))
        .map(|s| (bounds(s).0.x, bounds(s).1.x))
        .collect();
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert!(spans.windows(2).all(|w| w[1].0 > w[0].1));
    assert!(spans[0].0 > -48.0 && spans[3].1 < 48.0);

    assert_eq!(extent(&defaults(get("tall_cabinet"))).z, 84.0);
    let w = defaults(get("wall_cabinet"));
    assert_eq!(doors(&w), 2);
    assert_eq!((extent(&w).x, extent(&w).z), (30.0, 30.0));
}

#[test]
fn switches_change_the_thing() {
    let t = get("toilet");
    let tank = with(t, &[("tank", 1.0)]);
    assert!(tank.iter().any(|s| s.part == "tank") && !tank.iter().any(|s| s.part == "flush valve"));
    assert!(defaults(t).iter().any(|s| s.part == "flush valve"));
    assert_eq!(bounds_of(&tank).1.y, 28.0);

    let c = get("changing_station");
    assert!(extent(&with(c, &[("open", 1.0)])).y > 20.0);
    assert!(extent(&defaults(c)).y <= 4.0);

    let round = with(get("table"), &[("round", 1.0)]);
    assert!(
        round
            .iter()
            .all(|s| matches!(s.shape, Shape::Cylinder { axis: Axis::Z, .. }))
    );
    assert_eq!(extent(&round), DVec3::new(48.0, 48.0, 30.0));
    assert_eq!(
        extent(&defaults(get("table"))),
        DVec3::new(48.0, 30.0, 30.0)
    );

    let p = get("paper_holder");
    assert!(defaults(p).iter().any(|s| s.part == "shelf"));
    assert!(!with(p, &[("shelf", 0.0)]).iter().any(|s| s.part == "shelf"));
}

#[test]
fn furniture_sits_at_seat_height() {
    let top = |s: &[Solid], part: &str| {
        s.iter()
            .filter(|s| s.part == part)
            .map(|s| bounds(s).1.z)
            .fold(f64::MIN, f64::max)
    };
    assert_eq!(top(&defaults(get("chair")), "seat"), 18.0);
    assert_eq!(top(&defaults(get("banquette")), "seat"), 18.0);
    assert_eq!(
        extent(&defaults(get("chair"))),
        DVec3::new(18.0, 20.0, 34.0)
    );
    assert_eq!(
        extent(&defaults(get("banquette"))),
        DVec3::new(60.0, 24.0, 42.0)
    );
    assert_eq!(
        extent(&defaults(get("pendant"))),
        DVec3::new(14.0, 14.0, 42.0)
    );
}

#[test]
fn nothing_public_juts_too_far_between_knee_and_head() {
    // Things on a wall between 27" and 80" above the floor project 4" at most by default.
    for key in [
        "sconce",
        "hand_dryer",
        "soap_dispenser",
        "towel_bar",
        "hook",
        "changing_station",
        "grab_bar",
    ] {
        let d = extent(&defaults(get(key))).y;
        assert!(d <= 4.0 + 1e-9, "{key} projects {d}");
    }
}

// ---------------------------------------------------------------------------------------
// Looking at them: `ROOMS_DUMP=<dir> cargo test -p rooms-catalog dump_views` writes one SVG
// for each entry with its front, side and top views, to check by eye.
// ---------------------------------------------------------------------------------------

/// The three ways a thing is looked at: (across, up, depth from the viewer) of a frame point.
type View = (&'static str, fn(DVec3) -> DVec3);

fn views() -> [View; 3] {
    [
        ("front", |q| DVec3::new(q.x, q.z, -q.y)),
        ("side", |q| DVec3::new(q.y, q.z, -q.x)),
        ("top", |q| DVec3::new(q.x, -q.y, -q.z)),
    ]
}

#[test]
fn every_solid_draws_and_meshes() {
    // Through the crate's own outliner and mesher: each solid has an outline in each view
    // that fits its bounds, and a mesh that encloses its volume (so it is wound the way the
    // mesher expects).
    for e in entries() {
        let solids = defaults(e);
        for (name, view) in views() {
            let seen = crate::project::outlines(&solids, &|q| view(q));
            assert_eq!(seen.len(), solids.len(), "{} from the {name}", e.key);
            let (lo, hi) = bounds_of(&solids);
            let (a, b) = (view(lo), view(hi));
            let (lo, hi) = (a.min(b), a.max(b));
            for o in &seen {
                assert!(o.ring.len() >= 3, "{} from the {name}", e.key);
                for q in &o.ring {
                    assert!(
                        q.x >= lo.x - 1e-6
                            && q.x <= hi.x + 1e-6
                            && q.y >= lo.y - 1e-6
                            && q.y <= hi.y + 1e-6,
                        "{} {} from the {name}: {q}",
                        e.key,
                        o.part
                    );
                }
            }
        }
        for s in &solids {
            let m = crate::mesh::mesh_of(s);
            assert!(
                !m.indices.is_empty() && m.indices.len().is_multiple_of(3),
                "{} {}",
                e.key,
                s.part
            );
            let (lo, hi) = bounds(s);
            let boxed = (hi - lo).x * (hi - lo).y * (hi - lo).z;
            let v = m.volume();
            assert!(
                v > 0.0 && v <= boxed * 1.0001,
                "{} {}: volume {v} in a box of {boxed}",
                e.key,
                s.part
            );
        }
    }
}

fn svg_of(e: &Entry, solids: &[Solid]) -> String {
    let (lo, hi) = bounds_of(solids);
    let pad = 4.0;
    let views = views();
    let mut body = String::new();
    let mut x_at = pad;
    let mut tallest: f64 = 0.0;
    for (name, view) in &views {
        let (a, b) = (view(lo), view(hi));
        let (vlo, vhi) = (a.min(b), a.max(b));
        let (w, h) = (vhi.x - vlo.x, vhi.y - vlo.y);
        tallest = tallest.max(h);
        // Drawing coordinates: x right, y down.
        let place = |q: DVec2| (x_at + q.x - vlo.x, pad + vhi.y - q.y);
        let mut seen = crate::project::outlines(solids, &|q| view(q));
        seen.sort_by(|a, b| b.near.total_cmp(&a.near));
        // The wall or floor behind it.
        let datum = match *name {
            "top" => Some((
                place(DVec2::new(vlo.x - 2.0, 0.0)),
                place(DVec2::new(vhi.x + 2.0, 0.0)),
            )),
            "side" => Some((
                place(DVec2::new(0.0, vlo.y - 2.0)),
                place(DVec2::new(0.0, vhi.y + 2.0)),
            )),
            _ => None,
        };
        if let Some((a, b)) = datum {
            body += &format!(
                "<line x1='{:.3}' y1='{:.3}' x2='{:.3}' y2='{:.3}' stroke='#c33' stroke-width='0.15'/>\n",
                a.0, a.1, b.0, b.1
            );
        }
        for s in &seen {
            let (fill, stroke) = match s.look {
                Look::Solid => ("white", "black"),
                Look::Glass => ("#cfe6f5", "black"),
                Look::Wire => ("none", "#06c"),
            };
            let pts: Vec<String> = s
                .ring
                .iter()
                .map(|q| place(*q))
                .map(|(x, y)| format!("{x:.3},{y:.3}"))
                .collect();
            body += &format!(
                "<polygon points='{}' fill='{fill}' stroke='{stroke}' stroke-width='0.12'/>\n",
                pts.join(" ")
            );
            for [a, b] in &s.inner {
                let (a, b) = (place(*a), place(*b));
                body += &format!(
                    "<line x1='{:.3}' y1='{:.3}' x2='{:.3}' y2='{:.3}' stroke='#777' stroke-width='0.08'/>\n",
                    a.0, a.1, b.0, b.1
                );
            }
        }
        body += &format!(
            "<text x='{:.3}' y='{:.3}' font-size='2.2' font-family='sans-serif'>{name}</text>\n",
            x_at,
            pad - 1.0
        );
        x_at += w + pad * 2.0;
    }
    let (w, h) = (x_at, tallest + pad * 2.0 + 3.0);
    format!(
        "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 {w:.3} {h:.3}' width='{:.0}' height='{:.0}'>\n<rect width='100%' height='100%' fill='#f4f1ea'/>\n{body}<text x='{pad}' y='{:.3}' font-size='2.4' font-family='sans-serif'>{} ({} solids)</text>\n</svg>\n",
        w * 12.0,
        h * 12.0,
        h - 1.0,
        e.key,
        solids.len()
    )
}

#[test]
fn dump_views() {
    let Ok(dir) = std::env::var("ROOMS_DUMP") else {
        return;
    };
    std::fs::create_dir_all(&dir).unwrap();
    type Variant = (&'static str, &'static str, &'static [(&'static str, f64)]);
    let variants: [Variant; 6] = [
        ("toilet", "toilet_tank", &[("tank", 1.0)]),
        (
            "grab_bar",
            "grab_bar_vertical",
            &[("vertical", 1.0), ("length", 18.0)],
        ),
        (
            "changing_station",
            "changing_station_open",
            &[("open", 1.0)],
        ),
        ("table", "table_round", &[("round", 1.0)]),
        (
            "mirror",
            "mirror_tall",
            &[("width", 30.0), ("height", 60.0)],
        ),
        ("base_cabinet", "base_cabinet_wide", &[("width", 72.0)]),
    ];
    for e in entries() {
        std::fs::write(format!("{dir}/{}.svg", e.key), svg_of(e, &defaults(e))).unwrap();
    }
    for (key, file, sizes) in variants {
        let e = get(key);
        std::fs::write(format!("{dir}/{file}.svg"), svg_of(e, &with(e, sizes))).unwrap();
    }
}
