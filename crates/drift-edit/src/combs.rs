//! Curvature combs: quills along a curve's normal, as long as the curvature there, and the
//! smooth line through their tips. The geometry only; the app paints it.
//!
//! - **Length.** A quill is `curvature × scale` long, one scale for every picked curve so
//!   they can be read against each other across a join. The scale comes from the curves'
//!   lengths and how far they turn in all ([`comb_scale`]), not from the sharpest point: a
//!   tight spot grows a tall quill and leaves the rest readable. It is a length in the
//!   drawing, so the comb zooms with its curve.
//! - **Quills** stand evenly along the curve's length (not its parameter), about
//!   [`QUILL_PX`] apart on the screen, at a spacing that doubles or halves as the view
//!   zooms.
//! - **The line through the tips** is sampled as finely as the screen needs
//!   ([`FLAT_PX`]), wherever it bends, and passes through the curve exactly where the
//!   curvature changes sign.
//! - Only what is in the window is worked out, so zooming far in costs no more.

use drift_core::DVec2;
use drift_core::shape::{bezier_curvature, bezier_point, bezier_tangent};

/// How the comb is looked at.
#[derive(Clone, Copy, Debug)]
pub struct CombView {
    /// The user's own factor on the automatic length (1 = as [`comb_scale`] has it).
    pub gain: f64,
    /// Screen pixels to one drawing unit.
    pub px: f64,
    /// The part of the drawing that shows (two opposite corners); `None` for all of it.
    pub window: Option<[DVec2; 2]>,
}

impl CombView {
    /// The whole drawing at `px` pixels a unit.
    pub fn all(px: f64) -> Self {
        Self {
            gain: 1.0,
            px,
            window: None,
        }
    }
}

/// A comb: quills, and the strips between the curve and the line through the tips.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Comb {
    /// Each quill, from the curve to its tip.
    pub quills: Vec<[DVec2; 2]>,
    /// Runs of (point on the curve, tip) in order along a curve: the tips make the smooth
    /// line, the pairs the band under it. A curve has one, or several where parts of it are
    /// off the window.
    pub strips: Vec<Vec<[DVec2; 2]>>,
}

impl Comb {
    pub fn is_empty(&self) -> bool {
        self.quills.is_empty() && self.strips.is_empty()
    }
}

/// Quills stand at least this far apart on the screen (and under twice it).
pub const QUILL_PX: f64 = 5.0;
/// The line through the tips strays from the true one by no more than this on the screen.
pub const FLAT_PX: f64 = 0.1;
/// The mean quill, as a share of the mean curve's length.
const MEAN_HEIGHT: f64 = 0.16;
/// Curves turning less than this in all (radians) are combed as if they turned this much:
/// a line that is straight but for rounding grows no comb.
const LEAST_TURN: f64 = 0.02;
/// Spans a curve is cut into, for its length and for leaving out what is off the window.
const SPANS: usize = 64;
/// How many times a span's part of the tip line may be halved.
const MAX_DEPTH: u32 = 12;
/// The most quills on one curve with no window to bound them.
const MOST_QUILLS: f64 = 4096.0;

/// One curve, measured: its cumulative length at `SPANS + 1` even parameters.
struct Measured {
    p: [DVec2; 4],
    /// `along[i]` is the length from the start to `t = i / SPANS`.
    along: [f64; SPANS + 1],
    /// How far the curve's direction turns in all (radians, unsigned).
    turn: f64,
}

impl Measured {
    fn new(p: [DVec2; 4]) -> Self {
        let speed = |t: f64| bezier_tangent(&p, t).length();
        let mut along = [0.0; SPANS + 1];
        let h = 1.0 / SPANS as f64;
        let mut turn = 0.0;
        let mut before: Option<DVec2> = None;
        for i in 0..SPANS {
            let t = i as f64 * h;
            // Simpson's rule on the speed.
            along[i + 1] =
                along[i] + h / 6.0 * (speed(t) + 4.0 * speed(t + h / 2.0) + speed(t + h));
            // Turning from one span's middle to the next's (ends can have no direction).
            let d = bezier_tangent(&p, t + h / 2.0);
            if d.length_squared() > 0.0 {
                if let Some(b) = before {
                    turn += b.perp_dot(d).atan2(b.dot(d)).abs();
                }
                before = Some(d);
            }
        }
        Self { p, along, turn }
    }

    fn length(&self) -> f64 {
        self.along[SPANS]
    }

    /// The parameter `s` along the curve's length, from span `i` on (`s` within or after it).
    fn param_at(&self, s: f64, i: usize) -> f64 {
        let (a, b) = (self.along[i], self.along[i + 1]);
        let f = if b > a { (s - a) / (b - a) } else { 0.0 };
        (i as f64 + f.clamp(0.0, 1.0)) / SPANS as f64
    }
}

/// The length of a quill where the curvature is 1 (so an area, in drawing units): the mean
/// quill over all of `curves` comes out [`MEAN_HEIGHT`] of the mean curve's length. `None`
/// for curves with no length.
pub fn comb_scale(curves: &[[DVec2; 4]]) -> Option<f64> {
    scale_of(&curves.iter().map(|p| Measured::new(*p)).collect::<Vec<_>>())
}

fn scale_of(curves: &[Measured]) -> Option<f64> {
    let length: f64 = curves.iter().map(Measured::length).sum();
    let turn: f64 = curves.iter().map(|c| c.turn).sum();
    if curves.is_empty() || !positive(length) {
        return None;
    }
    // Mean curvature is turn / length; the mean quill is to be MEAN_HEIGHT × mean length.
    let mean = length / curves.len() as f64;
    Some(MEAN_HEIGHT * mean * length / turn.max(LEAST_TURN))
}

/// A size there is: over nothing, and not without end.
fn positive(x: f64) -> bool {
    x > 0.0 && x.is_finite()
}

/// A point of the comb: where on the curve, the tip of its quill, and the curvature.
#[derive(Clone, Copy)]
struct Sample {
    t: f64,
    base: DVec2,
    tip: DVec2,
    k: f64,
}

fn sample(p: &[DVec2; 4], t: f64, scale: f64) -> Sample {
    let base = bezier_point(p, t);
    let n = bezier_tangent(p, t).normalize_or_zero().perp();
    let k = bezier_curvature(p, t);
    // Quills point away from the centre of curvature, as in CAD combs.
    let tip = base - n * (k * scale);
    Sample {
        t,
        base,
        tip: if tip.is_finite() { tip } else { base },
        k,
    }
}

/// How far `q` is from the line through `a` and `b` (from `a`, where they are one point).
fn off_chord(q: DVec2, a: DVec2, b: DVec2) -> f64 {
    let ab = b - a;
    let len = ab.length();
    if len > 0.0 {
        ab.perp_dot(q - a).abs() / len
    } else {
        q.distance(a)
    }
}

struct Window {
    min: DVec2,
    max: DVec2,
}

impl Window {
    /// Whether the box around `pts`, grown by `margin`, reaches into the window.
    fn sees(&self, pts: &[DVec2], margin: f64) -> bool {
        let lo = pts.iter().copied().reduce(DVec2::min).unwrap_or_default();
        let hi = pts.iter().copied().reduce(DVec2::max).unwrap_or_default();
        lo.x - margin <= self.max.x
            && hi.x + margin >= self.min.x
            && lo.y - margin <= self.max.y
            && hi.y + margin >= self.min.y
    }
}

/// What the tip line of one curve is worked out with.
struct TipLine<'a> {
    p: &'a [DVec2; 4],
    scale: f64,
    /// [`FLAT_PX`] in drawing units.
    tol: f64,
    window: Option<&'a Window>,
}

impl TipLine<'_> {
    /// The tip line from `a` to `b`, appended to `out` (after `a`, up to and with `b`).
    fn refine(&self, a: Sample, b: Sample, depth: u32, out: &mut Vec<[DVec2; 2]>) {
        let (p, tol) = (self.p, self.tol);
        let m = sample(p, (a.t + b.t) / 2.0, self.scale);
        let flat =
            off_chord(m.tip, a.tip, b.tip) <= tol && off_chord(m.base, a.base, b.base) <= tol;
        // Too short on the screen to show a bend, or nowhere near it.
        let small = a.tip.distance(b.tip) <= 2.0 * tol && a.base.distance(b.base) <= 2.0 * tol;
        let unseen = self
            .window
            .is_some_and(|w| !w.sees(&[a.base, a.tip, m.base, m.tip, b.base, b.tip], tol));
        // Always halved once: a bend that happens to pass through the chord's middle shows
        // in the quarters.
        if depth < MAX_DEPTH && !small && !unseen && (depth == 0 || !flat) {
            self.refine(a, m, depth + 1, out);
            self.refine(m, b, depth + 1, out);
            return;
        }
        // Where the curvature changes sign the comb crosses the curve: through it exactly.
        if a.k * b.k < 0.0 {
            let t = a.t + (b.t - a.t) * (a.k / (a.k - b.k));
            let cross = bezier_point(p, t);
            out.push([cross, cross]);
        }
        out.push([b.base, b.tip]);
    }
}

/// The quills of one span of a curve, `step` apart along its length.
struct Quills<'a> {
    curve: &'a Measured,
    span: usize,
    step: f64,
    scale: f64,
    window: Option<&'a Window>,
}

impl Quills<'_> {
    fn at(&self, j: f64) -> Sample {
        let c = self.curve;
        sample(&c.p, c.param_at(j * self.step, self.span), self.scale)
    }

    /// Quills `first..=last` (whole numbers of steps), those the window can see: a long run
    /// is halved, and a half out of sight dropped, until few are left.
    fn stand(&self, first: f64, last: f64, out: &mut Vec<[DVec2; 2]>) {
        if last < first {
            return;
        }
        let Some(window) = self.window.filter(|_| last - first >= 16.0) else {
            let mut j = first;
            while j <= last {
                let q = self.at(j);
                if q.tip != q.base {
                    out.push([q.base, q.tip]);
                }
                j += 1.0;
            }
            return;
        };
        let mid = ((first + last) / 2.0).floor();
        for (a, b) in [(first, mid), (mid + 1.0, last)] {
            let (qa, qm, qb) = (self.at(a), self.at(((a + b) / 2.0).floor()), self.at(b));
            let margin = qa.base.distance(qb.base);
            if window.sees(&[qa.base, qa.tip, qm.base, qm.tip, qb.base, qb.tip], margin) {
                self.stand(a, b, out);
            }
        }
    }
}

/// The comb of `curves` (cubic Béziers by their control points) as `view` sees it. Empty
/// where there is nothing to show: no curves, no length, or no curvature at all.
pub fn comb(curves: &[[DVec2; 4]], view: &CombView) -> Comb {
    let mut out = Comb::default();
    let measured: Vec<Measured> = curves.iter().map(|p| Measured::new(*p)).collect();
    let Some(auto) = scale_of(&measured) else {
        return out;
    };
    let scale = auto * view.gain;
    if !positive(view.px) || !positive(scale) {
        return out;
    }
    let tol = FLAT_PX / view.px;
    let window = view.window.map(|[a, b]| Window {
        min: a.min(b),
        max: a.max(b),
    });
    // Quills a power of two apart, so zooming adds them between those already there.
    let gap = (QUILL_PX / view.px).log2().ceil().exp2();
    for c in &measured {
        let length = c.length();
        if !positive(length) {
            continue;
        }
        let p = &c.p;
        let ends: Vec<Sample> = (0..=SPANS)
            .map(|i| sample(p, i as f64 / SPANS as f64, scale))
            .collect();
        if ends.iter().all(|s| s.tip.distance(s.base) * view.px < 0.05) {
            // As good as straight: no comb to see.
            continue;
        }
        let mut count = (length / gap).round().max(2.0);
        if window.is_none() {
            count = count.min(MOST_QUILLS);
        }
        let step = length / count;
        let mut strip: Vec<[DVec2; 2]> = Vec::new();
        let tip_line = TipLine {
            p,
            scale,
            tol,
            window: window.as_ref(),
        };
        for i in 0..SPANS {
            let (a, b) = (ends[i], ends[i + 1]);
            let seen = window.as_ref().is_none_or(|w| {
                let mid = sample(p, (a.t + b.t) / 2.0, scale);
                let margin = a.base.distance(b.base) + gap;
                w.sees(&[a.base, a.tip, mid.base, mid.tip, b.base, b.tip], margin)
            });
            if !seen {
                if strip.len() > 1 {
                    out.strips.push(std::mem::take(&mut strip));
                }
                strip.clear();
                continue;
            }
            if strip.is_empty() {
                strip.push([a.base, a.tip]);
            }
            tip_line.refine(a, b, 0, &mut strip);
            // The quills standing in this span (the last span has the curve's end too).
            let first = (c.along[i] / step).ceil();
            let last = if i + 1 == SPANS {
                count
            } else {
                ((c.along[i + 1] / step).ceil() - 1.0).min(count)
            };
            let span = Quills {
                curve: c,
                span: i,
                step,
                scale,
                window: window.as_ref(),
            };
            span.stand(first, last, &mut out.quills);
        }
        if strip.len() > 1 {
            out.strips.push(strip);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(x: f64, y: f64) -> DVec2 {
        DVec2::new(x, y)
    }

    /// A curve with a tight bend, a gentle one, and an inflection between.
    fn wave() -> [DVec2; 4] {
        [v(0.0, 0.0), v(10.0, 60.0), v(70.0, -50.0), v(100.0, 10.0)]
    }

    /// A quarter circle of radius `r` about the origin, as nearly as a cubic makes one.
    fn quarter(r: f64) -> [DVec2; 4] {
        let h = 0.551_915_024_494 * r;
        [v(r, 0.0), v(r, h), v(h, r), v(0.0, r)]
    }

    fn tips(c: &Comb) -> Vec<DVec2> {
        c.strips.iter().flatten().map(|[_, tip]| *tip).collect()
    }

    fn heights(c: &Comb) -> Vec<f64> {
        c.quills.iter().map(|[a, b]| a.distance(*b)).collect()
    }

    #[test]
    fn the_line_through_the_tips_is_smooth_on_the_screen_at_any_zoom() {
        for px in [0.5, 4.0, 40.0, 400.0] {
            let c = comb(&[wave()], &CombView::all(px));
            assert_eq!(c.strips.len(), 1, "one curve, one strip");
            let line = tips(&c);
            assert!(line.len() > 128, "{px}: {} points", line.len());
            // No corner to see: each point lies within half a pixel of the chord (a
            // segment strays FLAT_PX at most, so two neighbours four times that)
            // between its neighbours, and the line turns only a little at it.
            for w in line.windows(3) {
                let sag = off_chord(w[1], w[0], w[2]) * px;
                assert!(sag < 0.5, "{px}: a corner {sag} px deep");
            }
        }
    }

    #[test]
    fn the_comb_is_a_size_in_the_drawing_whatever_the_zoom() {
        let tallest = |px: f64, gain: f64| {
            let view = CombView {
                gain,
                ..CombView::all(px)
            };
            comb(&[wave()], &view).strips[0]
                .iter()
                .map(|[base, tip]| base.distance(*tip))
                .fold(0.0, f64::max)
        };
        let (far, near) = (tallest(1.0, 1.0), tallest(64.0, 1.0));
        assert!(far > 5.0, "a comb worth seeing: {far}");
        // (the peak is found a little better with more points; no more than that)
        assert!((far - near).abs() < 0.01 * far, "{far} against {near}");
        // Closer in, more quills: about as far apart on the screen.
        for px in [1.0, 8.0, 64.0] {
            let c = comb(&[wave()], &CombView::all(px));
            let gap = c.quills[0][0].distance(c.quills[1][0]) * px;
            assert!(
                (QUILL_PX * 0.6..QUILL_PX * 2.2).contains(&gap),
                "{px}: {gap} px apart"
            );
        }
        // The user's factor is a plain factor.
        let doubled = tallest(1.0, 2.0);
        assert!((doubled - 2.0 * far).abs() < 0.01 * far, "{doubled}");
    }

    #[test]
    fn a_drawing_eight_times_the_size_has_the_same_comb_eight_times_the_size() {
        let big = wave().map(|q| q * 8.0);
        let (a, b) = (
            comb(&[wave()], &CombView::all(8.0)),
            comb(&[big], &CombView::all(1.0)),
        );
        assert_eq!(a.quills.len(), b.quills.len());
        for (q, r) in a.quills.iter().zip(&b.quills) {
            assert!((q[1] * 8.0).distance(r[1]) < 1e-6, "{q:?} against {r:?}");
        }
    }

    #[test]
    fn quills_stand_evenly_along_the_curve_and_away_from_its_centre() {
        // Handles of very different lengths: the parameter runs unevenly.
        let lop = [v(0.0, 0.0), v(2.0, 30.0), v(40.0, 90.0), v(200.0, 0.0)];
        let c = comb(&[lop], &CombView::all(4.0));
        let gaps: Vec<f64> = c
            .quills
            .windows(2)
            .map(|w| w[0][0].distance(w[1][0]))
            .collect();
        let (lo, hi) = gaps
            .iter()
            .fold((f64::MAX, 0.0f64), |(lo, hi), g| (lo.min(*g), hi.max(*g)));
        assert!(hi < lo * 1.15, "quills {lo} to {hi} apart");
        // Round a circle the quills are one length and point outwards.
        let c = comb(&[quarter(50.0)], &CombView::all(4.0));
        let h = heights(&c);
        let mean = h.iter().sum::<f64>() / h.len() as f64;
        // (the mean quill is MEAN_HEIGHT of the curve's length)
        let length = 50.0 * std::f64::consts::FRAC_PI_2;
        assert!(
            (mean - MEAN_HEIGHT * length).abs() < 0.01 * length,
            "{mean}"
        );
        for ([base, tip], h) in c.quills.iter().zip(&h) {
            assert!(
                (h - mean).abs() < 0.03 * mean,
                "a quill of {h} among {mean}"
            );
            assert!(tip.length() > base.length() + 0.9 * h, "outwards");
        }
    }

    #[test]
    fn one_sharp_spot_does_not_flatten_the_rest() {
        // Two quarter circles; then one of them with a handle pulled nearly onto its anchor.
        let round = quarter(50.0);
        let mut sharp = quarter(50.0).map(|q| q + v(200.0, 0.0));
        let calm = comb_scale(&[round, sharp]).unwrap();
        sharp[1] = sharp[0] + v(0.0, 0.05);
        let spiked = comb_scale(&[round, sharp]).unwrap();
        // The curvature there is thousands of times the circle's; the scale barely moves.
        assert!(bezier_curvature(&sharp, 0.0).abs() > 1000.0 / 50.0);
        assert!(
            spiked > 0.5 * calm && spiked < 1.5 * calm,
            "{calm} to {spiked}"
        );
    }

    #[test]
    fn the_comb_passes_through_the_curve_where_it_stops_turning_one_way() {
        let c = comb(&[wave()], &CombView::all(4.0));
        let crossings = c.strips[0].iter().filter(|[base, tip]| base == tip).count();
        assert_eq!(crossings, 1, "one inflection");
        // A straight curve has no comb; nor has nothing.
        let line = [v(0.0, 0.0), v(10.0, 0.0), v(20.0, 0.0), v(30.0, 0.0)];
        assert!(comb(&[line], &CombView::all(4.0)).is_empty());
        assert!(comb(&[], &CombView::all(4.0)).is_empty());
        let dot = [v(1.0, 1.0); 4];
        assert!(comb(&[dot], &CombView::all(4.0)).is_empty());
    }

    #[test]
    fn far_in_only_what_is_in_the_window_is_worked_out() {
        // A window 1000 px across on the curve's middle, at a zoom where the whole curve
        // would be a hundred million pixels long.
        let px = 1e6;
        let at = bezier_point(&wave(), 0.5);
        let half = DVec2::splat(500.0 / px);
        let view = CombView {
            gain: 1.0,
            px,
            window: Some([at - half, at + half]),
        };
        let c = comb(&[wave()], &view);
        assert!(!c.quills.is_empty() && !c.strips.is_empty());
        assert!(c.quills.len() < 2000, "{} quills", c.quills.len());
        assert!(tips(&c).len() < 2000, "{} tips", tips(&c).len());
        // And a window nowhere near has nothing in it.
        let away = CombView {
            window: Some([v(1e4, 1e4), v(1e4 + 1.0, 1e4 + 1.0)]),
            ..view
        };
        assert!(comb(&[wave()], &away).is_empty());
    }
}
