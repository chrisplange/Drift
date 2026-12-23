//! A revision cloud's scallops: arcs along a ring, bulging out of it.

use drift_core::DVec2;

/// How far round each scallop goes: 120°.
const SWEEP: f64 = std::f64::consts::TAU / 3.0;
/// The most scallops the ring is cut into, beside one for each of its corners.
const MOST: f64 = 1_000.0;

/// One scallop: from angle `start`, `sweep` radians anticlockwise.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CloudArc {
    pub center: DVec2,
    pub radius: f64,
    pub start: f64,
    pub sweep: f64,
}

impl CloudArc {
    pub fn at(&self, t: f64) -> DVec2 {
        self.center + DVec2::from_angle(self.start + self.sweep * t) * self.radius
    }
}

/// The scallops of a cloud round `ring` (its corners, in either order), each about `arc` long
/// from end to end. None for a ring that shuts nothing in or isn't all finite.
pub fn cloud_arcs(ring: &[DVec2], arc: f64) -> Vec<CloudArc> {
    let Some(first) = ring.first() else {
        return Vec::new();
    };
    if !ring.iter().all(|p| p.is_finite()) || !(arc.is_finite() && arc > 0.0) {
        return Vec::new();
    }
    let edges = |ring: &[DVec2]| -> Vec<(DVec2, DVec2)> {
        let next = ring.iter().skip(1).chain(ring.first());
        ring.iter().copied().zip(next.copied()).collect()
    };
    // (From the first corner: far from the origin the sum loses nothing.)
    let twice: f64 = edges(ring)
        .iter()
        .map(|(a, b)| (*a - *first).perp_dot(*b - *first))
        .sum();
    // Each scallop bulges to the right of its way along the ring: outward, going round
    // anticlockwise.
    let mut ring = ring.to_vec();
    if twice < 0.0 {
        ring.reverse();
    }
    let edges = edges(&ring);
    let around: f64 = edges.iter().map(|(a, b)| a.distance(*b)).sum();
    let chord = arc.max(around / MOST);
    let mut out = Vec::new();
    for (a, b) in edges {
        let long = a.distance(b);
        let n = (long / chord).round().max(1.0);
        let step = (b - a) / n;
        let half = step.length() / 2.0;
        // (An edge of no length has none.)
        if half <= 0.0 || !half.is_finite() {
            continue;
        }
        let radius = half / (SWEEP / 2.0).sin();
        // The centre is on the inner side, to the left.
        let inward = step.perp().normalize() * (radius * (SWEEP / 2.0).cos());
        for k in 0..n as usize {
            let from = a + step * k as f64;
            let center = from + step / 2.0 + inward;
            out.push(CloudArc {
                center,
                radius,
                start: (from - center).to_angle(),
                sweep: SWEEP,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const V: fn(f64, f64) -> DVec2 = DVec2::new;

    #[test]
    fn a_cloud_round_a_rectangle_is_closed_arcs_of_the_set_size() {
        let ring = [V(0.0, 0.0), V(80.0, 0.0), V(80.0, 40.0), V(0.0, 40.0)];
        let mut back = ring;
        back.reverse();
        let mut twice = ring.to_vec();
        twice.insert(1, ring[1]);
        for ring in [ring.to_vec(), back.to_vec(), twice] {
            let arcs = cloud_arcs(&ring, 8.0);
            assert_eq!(arcs.len(), 30);
            for (k, a) in arcs.iter().enumerate() {
                let next = arcs[(k + 1) % arcs.len()];
                assert!(a.at(1.0).distance(next.at(0.0)) < 1e-9);
                assert!((a.at(0.0).distance(a.at(1.0)) - 8.0).abs() < 1e-9);
                let m = a.at(0.5);
                let inside = m.x > 0.0 && m.x < 80.0 && m.y > 0.0 && m.y < 40.0;
                assert!(!inside, "{m} bulges inward");
            }
        }
    }

    #[test]
    fn a_huge_ring_makes_no_more_than_the_most_arcs() {
        let m = 100_000.0;
        let square = vec![V(0.0, 0.0), V(m, 0.0), V(m, m), V(0.0, m)];
        let round: Vec<DVec2> = (0..1_000)
            .map(|k| DVec2::from_angle(f64::from(k) * std::f64::consts::TAU / 1_000.0) * m)
            .collect();
        for ring in [square.clone(), round] {
            let arcs = cloud_arcs(&ring, 1.0);
            assert!(!arcs.is_empty() && arcs.len() <= 2_000, "{}", arcs.len());
            assert!(
                arcs.iter()
                    .all(|a| a.center.is_finite() && a.radius.is_finite())
            );
        }
        let mut bad = square;
        bad[2].x = f64::INFINITY;
        assert!(cloud_arcs(&bad, 1.0).is_empty());
        assert!(cloud_arcs(&[], 1.0).is_empty());
        assert!(cloud_arcs(&[V(1.0, 1.0); 3], 1.0).is_empty());
    }
}
