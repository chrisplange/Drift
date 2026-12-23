//! The symbols a sheet can have on its paper: a north arrow, a graphic scale bar and a break
//! line, as what they put on the page, already in place (paper mm).

use drift_core::DVec2;
use drift_core::blocks::exact_rotor;
use drift_core::units::{LengthFormat, MM_PER_INCH, Units};

use crate::page::{Align, Pen, Prim, TextStyle, line_width_in};

/// The pen of the arrow's and the bar's outlines, and of a break line (mm).
const OUTLINE: f64 = 0.25;
const THIN: f64 = 0.18;
/// How high a scale bar's boxes are, and how far over them its labels stand (paper mm).
const BAR_HEIGHT: f64 = 1.5;
const LABEL_GAP: f64 = 1.0;
/// A break line's zigzag is this long at most (paper mm).
const ZIGZAG: f64 = 4.0;
const MM_PER_FOOT: f64 = 12.0 * MM_PER_INCH;
/// How near a whole number counts as one.
const SLACK: f64 = 1.0 + 1e-9;

/// A point of a symbol at `at`, turned by `angle` degrees.
fn place(at: DVec2, angle: f64) -> impl Fn(DVec2) -> DVec2 {
    let r = exact_rotor(angle);
    move |p| at + r.rotate(p)
}

/// A solid shape, convex, as the page has one.
fn solid(ring: Vec<DVec2>) -> (Pen, Prim) {
    let triangles = match ring.split_first() {
        Some((first, rest)) => rest.windows(2).map(|w| [*first, w[0], w[1]]).collect(),
        None => Vec::new(),
    };
    let fill = Prim::Fill {
        rings: vec![ring],
        triangles,
        mask: false,
    };
    (Pen::new(0.0), fill)
}

/// A north arrow `size` high centred on `at`, pointing up the paper turned by `angle`
/// degrees: a needle, one half of it solid, with an N over it, all inside its size.
pub fn north_arrow(at: DVec2, angle: f64, size: f64) -> Vec<(Pen, Prim)> {
    let to = place(at, angle);
    let p = |x: f64, y: f64| to(DVec2::new(x, y) * size);
    let (tip, notch) = (p(0.0, 0.24), p(0.0, -0.36));
    let (left, right) = (p(-0.18, -0.5), p(0.18, -0.5));
    vec![
        solid(vec![tip, right, notch]),
        (
            Pen::new(OUTLINE),
            Prim::Polyline {
                points: vec![tip, right, notch, left],
                closed: true,
            },
        ),
        (
            Pen::new(OUTLINE),
            Prim::Text {
                at: p(0.0, 0.3),
                height: 0.2 * size,
                angle: angle.to_radians(),
                align: Align::Center,
                text: "N".into(),
                style: TextStyle::REGULAR,
                font: None,
            },
        ),
    ]
}

/// A break line from `at`, `length` long along `angle` degrees: thin, with one zigzag at its
/// middle.
pub fn break_line(at: DVec2, angle: f64, length: f64) -> Vec<(Pen, Prim)> {
    let to = place(at, angle);
    let (mid, z) = (length / 2.0, ZIGZAG.min(length / 3.0));
    let points = [
        (0.0, 0.0),
        (mid - z / 2.0, 0.0),
        (mid - z / 4.0, z / 2.0),
        (mid + z / 4.0, -z / 2.0),
        (mid + z / 2.0, 0.0),
        (length, 0.0),
    ]
    .map(|(x, y)| to(DVec2::new(x, y)))
    .to_vec();
    let line = Prim::Polyline {
        points,
        closed: false,
    };
    vec![(Pen::new(THIN), line)]
}

/// How a scale bar is divided.
#[derive(Clone, Debug, PartialEq)]
pub struct BarSteps {
    /// How long a division is in the model (mm).
    pub step_mm: f64,
    pub count: u32,
    /// What its marks read, from nought: one more than there are divisions.
    pub labels: Vec<String>,
}

impl BarSteps {
    /// How long the bar is on the paper (mm), in a view at 1 : `view_scale`.
    pub fn length(&self, view_scale: f64) -> f64 {
        f64::from(self.count) * self.step_mm / view_scale
    }
}

/// The largest of 1, 2 or 5 × 10ⁿ `unit`s that is no more than `v`.
fn decade(v: f64, unit: f64) -> f64 {
    let v = v / unit * SLACK;
    let ten = 10f64.powf(v.log10().floor());
    // (The logarithm can round to the power above or below.)
    [10.0, 5.0, 2.0, 1.0, 0.5]
        .into_iter()
        .map(|m| m * ten)
        .find(|m| *m <= v)
        .unwrap_or(ten)
        * unit
}

/// The largest of `inches` that is no more than `v` mm.
fn inches(v: f64, inches: &[f64]) -> Option<f64> {
    let each = inches.iter().map(|i| i * MM_PER_INCH);
    each.into_iter().find(|i| *i <= v * SLACK)
}

/// A length to divide a bar by that reads as a round one in `format`, no more than `v` mm;
/// `None` if there is none so small.
fn round_step(v: f64, format: LengthFormat) -> Option<f64> {
    const HALVES: [f64; 4] = [0.5, 0.25, 0.125, 0.0625];
    match format {
        LengthFormat::Millimetre | LengthFormat::Centimetre | LengthFormat::Metre => {
            Some(decade(v, 1.0))
        }
        LengthFormat::Inch => Some(decade(v, MM_PER_INCH)),
        LengthFormat::Foot => Some(decade(v, MM_PER_FOOT)),
        LengthFormat::Architectural if v * SLACK >= MM_PER_FOOT => Some(decade(v, MM_PER_FOOT)),
        LengthFormat::Architectural => inches(v, &[6.0, 3.0, 1.0]).or_else(|| inches(v, &HALVES)),
        LengthFormat::FractionalInch if v * SLACK >= MM_PER_INCH => Some(decade(v, MM_PER_INCH)),
        LengthFormat::FractionalInch => inches(v, &HALVES),
    }
}

/// The divisions of a scale bar no longer than `length` paper mm in a view at 1 :
/// `view_scale`: round lengths in the drawing's `units`, three or more of them, their marks
/// written without rounding.
pub fn bar_steps(length: f64, view_scale: f64, units: &Units) -> BarSteps {
    let long = length * view_scale;
    let (step_mm, count) = match round_step(long / 3.0, units.length) {
        Some(step) => (step, (long / step * SLACK).floor().clamp(1.0, 20.0) as u32),
        // (Shorter than any round length: one division of what it is.)
        None => (long, 1),
    };
    let mut u = Units {
        fraction: 64,
        ..*units
    };
    let metric = u.length.is_metric();
    if metric && step_mm * SLACK >= 1000.0 {
        u.length = LengthFormat::Metre;
    } else if u.length == LengthFormat::Architectural && step_mm * SLACK >= MM_PER_FOOT {
        u.length = LengthFormat::Foot;
    } else if u.length.is_fractional() && !u.is_exact(step_mm) {
        u.length = LengthFormat::Inch;
    }
    while u.decimals < 9 && !u.is_exact(step_mm) {
        u.decimals += 1;
    }
    let mut labels: Vec<String> = (0..=count)
        .map(|k| u.format_length(f64::from(k) * step_mm))
        .collect();
    if metric && let Some(last) = labels.last_mut() {
        last.push(' ');
        last.push_str(u.length.symbol());
    }
    BarSteps {
        step_mm,
        count,
        labels,
    }
}

/// A graphic scale bar from `at` along `angle` degrees, no longer than `length` paper mm, for
/// a view at 1 : `view_scale`: boxes solid and open in turn, with their marks over them in
/// text `text_height` high.
pub fn scale_bar(
    at: DVec2,
    angle: f64,
    length: f64,
    view_scale: f64,
    units: &Units,
    text_height: f64,
) -> Vec<(Pen, Prim)> {
    let to = place(at, angle);
    let steps = bar_steps(length, view_scale, units);
    let step = steps.step_mm / view_scale;
    let mut out = Vec::new();
    for k in 0..steps.count {
        let (a, b) = (f64::from(k) * step, f64::from(k + 1) * step);
        let ring = [(a, 0.0), (b, 0.0), (b, BAR_HEIGHT), (a, BAR_HEIGHT)]
            .map(|(x, y)| to(DVec2::new(x, y)))
            .to_vec();
        if k % 2 == 0 {
            out.push(solid(ring.clone()));
        }
        let outline = Prim::Polyline {
            points: ring,
            closed: true,
        };
        out.push((Pen::new(OUTLINE), outline));
    }
    // One that would touch the one before is left off; but the last, which has the unit,
    // stays, and what it would touch goes.
    let style = TextStyle::REGULAR;
    let mut kept: Vec<(f64, f64, &String)> = Vec::new();
    let last = steps.labels.len().saturating_sub(1);
    for (k, text) in steps.labels.iter().enumerate() {
        let wide = |t: &str| line_width_in(t, text_height, style, None);
        let half = wide(text) / 2.0;
        // (The number is over its mark, and the unit after it.)
        let unit = match text.split_once(' ') {
            Some((number, _)) if k == last && units.length.is_metric() => half - wide(number) / 2.0,
            _ => 0.0,
        };
        let x = k as f64 * step + unit;
        let touches = |kept: &[(f64, f64, &String)]| {
            kept.last()
                .is_some_and(|(at, w, _)| x - half < at + w + 0.3 * text_height)
        };
        while k == last && touches(&kept) {
            kept.pop();
        }
        if !touches(&kept) {
            kept.push((x, half, text));
        }
    }
    for (x, _, text) in kept {
        out.push((
            Pen::new(THIN),
            Prim::Text {
                at: to(DVec2::new(x, BAR_HEIGHT + LABEL_GAP)),
                height: text_height,
                angle: angle.to_radians(),
                align: Align::Center,
                text: text.clone(),
                style,
                font: None,
            },
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const V: fn(f64, f64) -> DVec2 = DVec2::new;

    fn metric(length: LengthFormat) -> Units {
        Units {
            length,
            ..Units::default()
        }
    }

    #[test]
    fn a_scale_bar_at_1_to_50_marks_round_metres() {
        let mm = metric(LengthFormat::Millimetre);
        let s = bar_steps(60.0, 50.0, &mm);
        assert_eq!((s.step_mm, s.count), (1000.0, 3));
        assert_eq!(s.labels, ["0", "1", "2", "3 m"]);
        assert!((s.length(50.0) - 60.0).abs() < 1e-9);
        assert_eq!(bar_steps(60.0, 100.0, &mm).step_mm, 2000.0);
        // Its boxes run its length, and its marks are over them.
        let prims = scale_bar(V(10.0, 20.0), 0.0, 60.0, 50.0, &mm, 2.5);
        let mut reach: f64 = 0.0;
        let mut words = Vec::new();
        for (_, p) in &prims {
            match p {
                Prim::Polyline { points, .. } => {
                    reach = points.iter().map(|p| p.x).fold(reach, f64::max);
                }
                Prim::Text { text, at, .. } => {
                    assert!(at.y > 21.5);
                    words.push(text.as_str());
                }
                _ => {}
            }
        }
        assert!((reach - 70.0).abs() < 1e-9);
        assert_eq!(words, ["0", "1", "2", "3 m"]);
    }

    #[test]
    fn marks_of_a_short_bar_never_overlap() {
        let mm = metric(LengthFormat::Millimetre);
        for (length, text_height) in [(3.0, 2.5), (8.0, 2.5), (60.0, 20.0)] {
            let mut last: Option<f64> = None;
            let mut words = Vec::new();
            for (_, p) in scale_bar(V(0.0, 0.0), 0.0, length, 50.0, &mm, text_height) {
                if let Prim::Text {
                    at, text, style, ..
                } = p
                {
                    let half = line_width_in(&text, text_height, style, None) / 2.0;
                    assert!(
                        last.is_none_or(|end| at.x - half >= end),
                        "{length}: {text}"
                    );
                    last = Some(at.x + half);
                    words.push(text);
                }
            }
            assert!(
                words.last().unwrap().contains('m'),
                "the unit stays: {words:?}"
            );
        }
    }

    #[test]
    fn a_scale_bar_in_feet_marks_round_feet() {
        let s = bar_steps(60.0, 48.0, &Units::architectural());
        assert!((s.step_mm - 2.0 * MM_PER_FOOT).abs() < 1e-9);
        assert_eq!(s.count, 4);
        assert_eq!(s.labels, ["0'", "2'", "4'", "6'", "8'"]);
        assert!(s.length(48.0) <= 60.0);
    }

    #[test]
    fn a_scale_bars_marks_are_never_rounded() {
        let formats = LengthFormat::METRIC
            .into_iter()
            .chain(LengthFormat::IMPERIAL);
        for length in formats {
            let units = Units {
                length,
                decimals: 0,
                fraction: 2,
                ..Units::default()
            };
            for k in 0..240 {
                let scale = 0.02 * 1.06f64.powi(k);
                let s = bar_steps(60.0, scale, &units);
                let whole = s.labels.len() as u32 == s.count + 1;
                assert!(
                    whole && (s.count == 1 || (3..=8).contains(&s.count)),
                    "{s:?}"
                );
                assert!(s.length(scale) <= 60.0 * (1.0 + 1e-6), "{scale} {s:?}");
                let alike: std::collections::BTreeSet<&String> = s.labels.iter().collect();
                assert_eq!(alike.len(), s.labels.len(), "{length:?} 1:{scale}: {s:?}");
                // Decimal marks read back as what they are.
                if s.count == 1 || length.is_fractional() {
                    continue;
                }
                let unit = |label: &str| match label {
                    l if l.ends_with(" m") => 1000.0,
                    _ => length.mm_per_unit(),
                };
                let per = unit(s.labels.last().unwrap());
                for (k, label) in s.labels.iter().enumerate() {
                    let number = label.trim_end_matches(|c: char| !c.is_ascii_digit());
                    let mm = number.parse::<f64>().unwrap() * per;
                    let want = k as f64 * s.step_mm;
                    assert!((mm - want).abs() <= 1e-6 * s.step_mm, "{length:?}: {s:?}");
                }
            }
        }
    }

    #[test]
    fn a_north_arrow_fits_its_size() {
        for angle in [0.0, 30.0, 90.0, 200.0] {
            let (at, size) = (V(50.0, 40.0), 15.0);
            let back = |p: DVec2| exact_rotor(-angle).rotate(p - at);
            let mut points = Vec::new();
            for (_, p) in north_arrow(at, angle, size) {
                match p {
                    Prim::Polyline { points: p, .. } => points.extend(p),
                    Prim::Fill { rings, .. } => points.extend(rings.concat()),
                    Prim::Text {
                        at,
                        height,
                        text,
                        style,
                        ..
                    } => {
                        let half = line_width_in(&text, height, style, None) / 2.0;
                        let turn = exact_rotor(angle);
                        for (x, y) in [(-half, 0.0), (half, 0.0), (half, height), (-half, height)] {
                            points.push(at + turn.rotate(V(x, y)));
                        }
                    }
                    other => panic!("{other:?}"),
                }
            }
            assert!(points.len() > 8);
            for p in points {
                let p = back(p).abs();
                assert!(p.max_element() <= size / 2.0 + 1e-9, "{angle}: {p}");
            }
        }
    }

    #[test]
    fn a_break_line_runs_its_length_with_one_zigzag() {
        for length in [6.0, 80.0] {
            let prims = break_line(V(10.0, 10.0), 90.0, length);
            let [(_, Prim::Polyline { points, .. })] = &prims[..] else {
                panic!("{prims:?}");
            };
            assert_eq!(points.first(), Some(&V(10.0, 10.0)));
            assert!(points.last().unwrap().distance(V(10.0, 10.0 + length)) < 1e-9);
            // To one side, then the other.
            let off: Vec<f64> = points.iter().map(|p| p.x - 10.0).collect();
            assert_eq!(off.iter().filter(|x| **x > 1e-9).count(), 1);
            assert_eq!(off.iter().filter(|x| **x < -1e-9).count(), 1);
        }
    }
}
