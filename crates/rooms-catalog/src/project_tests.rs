use glam::{DVec2, DVec3};

use super::*;
use crate::mesh::signed_area;
use crate::{Axis, Look, Shape, Solid};

const AXES: [Axis; 3] = [Axis::X, Axis::Y, Axis::Z];

/// A square-on view: for across, up and depth, the frame axis it reads and its sign, and
/// where the frame's origin lands.
#[derive(Clone, Copy, Debug)]
struct View {
    axes: [(usize, f64); 3],
    at: DVec3,
}

impl View {
    fn map(&self, p: DVec3) -> DVec3 {
        DVec3::new(
            self.axes[0].1 * p[self.axes[0].0],
            self.axes[1].1 * p[self.axes[1].0],
            self.axes[2].1 * p[self.axes[2].0],
        ) + self.at
    }
    /// The range a frame range `lo..hi` on axis `i` takes on its view axis: (view axis, lo, hi).
    fn range(&self, i: usize, lo: f64, hi: f64) -> (usize, f64, f64) {
        let k = (0..3).find(|&k| self.axes[k].0 == i).unwrap();
        let (a, b) = (
            self.axes[k].1 * lo + self.at[k],
            self.axes[k].1 * hi + self.at[k],
        );
        (k, a.min(b), a.max(b))
    }
    /// What a frame box is seen as: least and greatest (across, up, depth).
    fn bounds(&self, min: DVec3, max: DVec3) -> (DVec3, DVec3) {
        let (mut lo, mut hi) = (DVec3::ZERO, DVec3::ZERO);
        for i in 0..3 {
            let (k, a, b) = self.range(i, min[i], max[i]);
            lo[k] = a;
            hi[k] = b;
        }
        (lo, hi)
    }
}

/// The six ways to look square on: at a wall from the room and from behind it, from each
/// side, from above (a plan) and from below. Some mirror the frame, as real views do.
fn views() -> [View; 6] {
    let at = DVec3::new(100.0, 20.0, 7.0);
    [
        View {
            axes: [(0, 1.0), (2, 1.0), (1, -1.0)],
            at,
        }, // facing the wall: x right, y toward us
        View {
            axes: [(0, -1.0), (2, 1.0), (1, 1.0)],
            at,
        }, // from behind the wall
        View {
            axes: [(1, 1.0), (2, 1.0), (0, 1.0)],
            at,
        }, // looking along +x
        View {
            axes: [(1, -1.0), (2, 1.0), (0, -1.0)],
            at,
        }, // looking along -x
        View {
            axes: [(0, 1.0), (1, 1.0), (2, -1.0)],
            at,
        }, // from above
        View {
            axes: [(0, 1.0), (1, 1.0), (2, 1.0)],
            at,
        }, // from below, mirrored
    ]
}

fn solid(shape: Shape) -> Solid {
    Solid {
        shape,
        look: Look::Solid,
        part: "test",
    }
}

fn one(shape: Shape, v: &View) -> Outline {
    let out = outlines(&[solid(shape)], &|p| v.map(p));
    assert_eq!(out.len(), 1);
    out.into_iter().next().unwrap()
}

fn ring_bounds(ring: &[DVec2]) -> (DVec2, DVec2) {
    ring.iter()
        .fold((DVec2::INFINITY, DVec2::NEG_INFINITY), |(lo, hi), p| {
            (lo.min(*p), hi.max(*p))
        })
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

/// The outline is the rectangle and depths a frame box `min..max` shows in `v`.
fn assert_rect(o: &Outline, v: &View, min: DVec3, max: DVec3) {
    let (lo, hi) = v.bounds(min, max);
    assert_eq!(o.ring.len(), 4, "{v:?}");
    let want = [(lo.x, lo.y), (hi.x, lo.y), (hi.x, hi.y), (lo.x, hi.y)];
    for (p, w) in o.ring.iter().zip(want) {
        assert!(
            near(p.x, w.0) && near(p.y, w.1),
            "{v:?}: ring {:?}, wanted {want:?}",
            o.ring
        );
    }
    assert!(
        near(o.near, lo.z) && near(o.far, hi.z),
        "{v:?}: depth {}..{}, wanted {}..{}",
        o.near,
        o.far,
        lo.z,
        hi.z
    );
}

fn ell() -> Vec<DVec2> {
    [
        (0.0, 0.0),
        (4.0, 0.0),
        (4.0, 1.0),
        (1.0, 1.0),
        (1.0, 3.0),
        (0.0, 3.0),
    ]
    .map(|(x, y)| DVec2::new(x, y))
    .to_vec()
}

/// The frame axes an outline's two coordinates are on.
fn across(axis: Axis) -> [usize; 2] {
    match axis {
        Axis::X => [1, 2],
        Axis::Y => [0, 2],
        Axis::Z => [0, 1],
    }
}

fn along(axis: Axis) -> usize {
    match axis {
        Axis::X => 0,
        Axis::Y => 1,
        Axis::Z => 2,
    }
}

/// The frame box round a shape lying across `axis` from `lo` to `hi`, pushed `from` to `to`.
fn frame_box(axis: Axis, lo: DVec2, hi: DVec2, from: f64, to: f64) -> (DVec3, DVec3) {
    let [u, v] = across(axis);
    let (mut min, mut max) = (DVec3::ZERO, DVec3::ZERO);
    (min[u], max[u]) = (lo.x, hi.x);
    (min[v], max[v]) = (lo.y, hi.y);
    (min[along(axis)], max[along(axis)]) = (from.min(to), from.max(to));
    (min, max)
}

#[test]
fn a_box_is_a_rectangle_from_every_side() {
    let (min, max) = (DVec3::new(1.0, 2.0, 3.0), DVec3::new(4.0, 6.0, 11.0));
    for v in views() {
        for (a, b) in [(min, max), (max, min)] {
            let o = one(Shape::Box { min: a, max: b }, &v);
            assert_rect(&o, &v, min, max);
            assert!(o.inner.is_empty());
            assert!(signed_area(&o.ring) > 0.0);
        }
    }
    // By hand, facing the wall with the origin at (100, 20) and the wall face 7 away: the box
    // is 3 wide and 8 high, and comes 6 out of the wall toward us.
    let o = one(Shape::Box { min, max }, &views()[0]);
    assert_eq!(
        o.ring,
        [(101.0, 23.0), (104.0, 23.0), (104.0, 31.0), (101.0, 31.0)].map(|(x, y)| DVec2::new(x, y))
    );
    assert_eq!((o.near, o.far), (1.0, 5.0));
    // From above: 3 by 4, its top (z = 11) nearest.
    let o = one(Shape::Box { min, max }, &views()[4]);
    assert_eq!(
        ring_bounds(&o.ring),
        (DVec2::new(101.0, 22.0), DVec2::new(104.0, 26.0))
    );
    assert_eq!((o.near, o.far), (-4.0, 4.0));
}

#[test]
fn a_cylinder_is_a_circle_end_on_and_a_rectangle_from_the_side() {
    let (center, r) = (DVec2::new(3.0, -2.0), 1.5);
    for axis in AXES {
        for (from, to) in [(1.0, 5.0), (5.0, 1.0)] {
            let (min, max) = frame_box(axis, center - r, center + r, from, to);
            let mut circles = 0;
            for v in views() {
                let o = one(
                    Shape::Cylinder {
                        axis,
                        center,
                        radius: r,
                        from,
                        to,
                    },
                    &v,
                );
                assert!(o.inner.is_empty());
                assert!(signed_area(&o.ring) > 0.0);
                if v.axes[2].0 == along(axis) {
                    circles += 1;
                    assert_eq!(o.ring.len(), 48);
                    let (lo, hi) = v.bounds(min, max);
                    let mid = (lo.truncate() + hi.truncate()) / 2.0;
                    assert!(o.ring.iter().all(|p| near(p.distance(mid), r)), "{v:?}");
                    let (rlo, rhi) = ring_bounds(&o.ring);
                    assert!(
                        rlo.distance(lo.truncate()) < 1e-9 && rhi.distance(hi.truncate()) < 1e-9
                    );
                    assert!(near(o.near, lo.z) && near(o.far, hi.z));
                    // Evenly round: every side the same length.
                    let side = 2.0 * r * (std::f64::consts::PI / 48.0).sin();
                    assert!((0..48).all(|i| near(o.ring[i].distance(o.ring[(i + 1) % 48]), side)));
                } else {
                    assert_rect(&o, &v, min, max);
                }
            }
            assert_eq!(circles, 2);
        }
    }
}

#[test]
fn an_extrusion_is_its_outline_end_on() {
    for axis in AXES {
        let [u, w] = across(axis);
        let mut backwards = ell();
        backwards.reverse();
        for outline in [ell(), backwards] {
            for v in views().into_iter().filter(|v| v.axes[2].0 == along(axis)) {
                let o = one(
                    Shape::Extrude {
                        axis,
                        outline: outline.clone(),
                        from: 2.0,
                        to: 7.0,
                    },
                    &v,
                );
                assert_eq!(o.ring.len(), 6);
                assert!(o.inner.is_empty());
                // Counter-clockwise in the view even when the view mirrors it, and the same area.
                assert!(
                    near(signed_area(&o.ring), 6.0),
                    "{axis:?} {v:?}: area {}",
                    signed_area(&o.ring)
                );
                // Every outline point is where the view puts it.
                for q in ell() {
                    let mut p = DVec3::ZERO;
                    p[u] = q.x;
                    p[w] = q.y;
                    let seen = v.map(p).truncate();
                    assert!(
                        o.ring.iter().any(|r| r.distance(seen) < 1e-9),
                        "{axis:?} {v:?}: no {seen} in {:?}",
                        o.ring
                    );
                }
                let (_, lo, hi) = v.range(along(axis), 2.0, 7.0);
                assert!(near(o.near, lo) && near(o.far, hi));
            }
        }
    }
}

#[test]
fn an_extrusion_from_the_side_is_a_rectangle_with_its_seen_corners() {
    // The L: its inside corner (1, 1) is only seen by looking back along either coordinate
    // (toward the L's long sides it is hidden behind them), where the step shows as one line:
    // at the first coordinate 1 looking down the second, at the second 1 looking down the first.
    for axis in AXES {
        let uv = across(axis);
        let (min, max) = frame_box(axis, DVec2::ZERO, DVec2::new(4.0, 3.0), 2.0, 7.0);
        let mut sides = 0;
        for v in views().into_iter().filter(|v| v.axes[2].0 != along(axis)) {
            sides += 1;
            let o = one(
                Shape::Extrude {
                    axis,
                    outline: ell(),
                    from: 7.0,
                    to: 2.0,
                },
                &v,
            );
            assert_rect(&o, &v, min, max);
            // Which outline coordinate runs away from us, and which across the view.
            let d = (0..2).find(|&c| uv[c] == v.axes[2].0).unwrap();
            let s = 1 - d;
            if v.axes[2].1 > 0.0 {
                // Looking from the outline's origin side: a flat face, nothing on it.
                assert!(o.inner.is_empty(), "{axis:?} {v:?}: {:?}", o.inner);
                continue;
            }
            assert_eq!(o.inner.len(), 1, "{axis:?} {v:?}: {:?}", o.inner);
            let (ks, at, _) = v.range(uv[s], 1.0, 1.0);
            let (kl, lo, hi) = v.range(along(axis), 2.0, 7.0);
            let [a, b] = o.inner[0];
            assert!(
                near(a[ks], at) && near(b[ks], at),
                "{axis:?} {v:?}: {:?}",
                o.inner
            );
            assert!(
                near(a[kl].min(b[kl]), lo) && near(a[kl].max(b[kl]), hi),
                "{axis:?} {v:?}: {:?}",
                o.inner
            );
        }
        assert_eq!(sides, 4);
    }
}

#[test]
fn inner_edges_only_at_corners_sharper_than_30_degrees() {
    let (outline, soft, sharp) = crate::mesh::tests::soft_and_sharp();
    // Along z, seen facing the wall: across is x, the profile's top (+y) is toward us.
    let v = views()[0];
    let o = one(
        Shape::Extrude {
            axis: Axis::Z,
            outline: outline.clone(),
            from: 0.0,
            to: 30.0,
        },
        &v,
    );
    assert_eq!(o.inner.len(), 1, "{:?}", o.inner);
    let [a, b] = o.inner[0];
    assert!(near(a.x, 100.0 + sharp) && near(b.x, 100.0 + sharp));
    assert!(!near(a.x, 100.0 + soft));
    assert_eq!((a.y.min(b.y), a.y.max(b.y)), (20.0, 50.0));
    // From behind the wall its flat bottom is all there is to see.
    let o = one(
        Shape::Extrude {
            axis: Axis::Z,
            outline,
            from: 0.0,
            to: 30.0,
        },
        &views()[1],
    );
    assert!(o.inner.is_empty());
}

#[test]
fn hidden_corners_are_not_drawn() {
    // A block 10 by 10 with a slot 2 wide and 3 deep cut in the face toward the room (+y),
    // and a step on the wall side.
    let outline: Vec<DVec2> = [
        (0.0, 2.0),
        (7.0, 2.0),
        (7.0, 0.0),
        (10.0, 0.0),
        (10.0, 10.0),
        (6.0, 10.0),
        (6.0, 7.0),
        (4.0, 7.0),
        (4.0, 10.0),
        (0.0, 10.0),
    ]
    .map(|(x, y)| DVec2::new(x, y))
    .to_vec();
    let shape = Shape::Extrude {
        axis: Axis::Z,
        outline,
        from: 0.0,
        to: 5.0,
    };
    let xs = |v: &View| -> Vec<f64> {
        one(shape.clone(), v)
            .inner
            .iter()
            .map(|e| e[0].x - 100.0)
            .collect()
    };
    // From the room: the slot's two sides, once each (not the slot's back corners behind
    // them, nor the step behind the block).
    assert_eq!(xs(&views()[0]), vec![4.0, 6.0]);
    // From behind (across runs the other way): only the step.
    assert_eq!(xs(&views()[1]), vec![-7.0]);
    // Inner edges run the length of the extrusion, inside the outline.
    let o = one(shape.clone(), &views()[0]);
    let (lo, hi) = ring_bounds(&o.ring);
    for [a, b] in &o.inner {
        assert!(a.x > lo.x && a.x < hi.x);
        assert_eq!((a.y, b.y), (lo.y, hi.y));
    }
}

#[test]
fn outlines_keep_order_part_and_look_and_skip_what_has_no_volume() {
    let solids = [
        Solid {
            shape: Shape::Box {
                min: DVec3::ZERO,
                max: DVec3::ONE,
            },
            look: Look::Glass,
            part: "glass",
        },
        Solid {
            shape: Shape::Box {
                min: DVec3::ZERO,
                max: DVec3::new(1.0, 0.0, 1.0),
            },
            look: Look::Solid,
            part: "flat",
        },
        Solid {
            shape: Shape::Cylinder {
                axis: Axis::X,
                center: DVec2::ZERO,
                radius: f64::NAN,
                from: 0.0,
                to: 1.0,
            },
            look: Look::Solid,
            part: "nan",
        },
        Solid {
            shape: Shape::Extrude {
                axis: Axis::X,
                outline: vec![DVec2::ZERO],
                from: 0.0,
                to: 1.0,
            },
            look: Look::Solid,
            part: "dot",
        },
        Solid {
            shape: Shape::Cylinder {
                axis: Axis::X,
                center: DVec2::ZERO,
                radius: 1.0,
                from: 0.0,
                to: 1.0,
            },
            look: Look::Wire,
            part: "bar",
        },
    ];
    for v in views() {
        let out = outlines(&solids, &|p| v.map(p));
        assert_eq!(
            out.iter().map(|o| (o.part, o.look)).collect::<Vec<_>>(),
            [("glass", Look::Glass), ("bar", Look::Wire)]
        );
    }
    assert!(outlines(&[], &|p| p).is_empty());
}

#[test]
fn a_view_that_is_not_square_on_gives_hulls() {
    // Turned 30° about z: a 4 x 2 x 3 box is 4 cos 30 + 2 sin 30 wide, 3 high.
    let (sin, cos) = 30f64.to_radians().sin_cos();
    let turned = |p: DVec3| DVec3::new(cos * p.x + sin * p.y, p.z, -sin * p.x + cos * p.y);
    let solids = [
        solid(Shape::Box {
            min: DVec3::ZERO,
            max: DVec3::new(4.0, 2.0, 3.0),
        }),
        solid(Shape::Extrude {
            axis: Axis::Y,
            outline: ell(),
            from: 0.0,
            to: 2.0,
        }),
        solid(Shape::Cylinder {
            axis: Axis::Z,
            center: DVec2::ZERO,
            radius: 1.0,
            from: 0.0,
            to: 3.0,
        }),
    ];
    let out = outlines(&solids, &turned);
    assert_eq!(out.len(), 3);
    let (lo, hi) = ring_bounds(&out[0].ring);
    assert!(
        (hi.x - lo.x - (4.0 * cos + 2.0 * sin)).abs() < 1e-6 && (hi.y - lo.y - 3.0).abs() < 1e-6
    );
    assert_eq!(out[0].ring.len(), 4);
    for o in &out {
        assert!(signed_area(&o.ring) > 0.0);
        assert!(o.near < o.far);
    }
    // A view that isn't a view at all gives nothing, quietly.
    assert!(outlines(&solids, &|_| DVec3::NAN).is_empty());
    assert!(outlines(&solids, &|_| DVec3::ZERO).is_empty());
}
