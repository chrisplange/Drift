//! The status bar's scale bar: a round length of the drawing and how long it is on screen at
//! this zoom, as on a map. It says how big what is on screen is, in the drawing's own units,
//! where a percentage of life size says little about a floor plan at 0.8%.

use drift_core::units::{LengthFormat, MM_PER_INCH};

/// A round length that fits the bar.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ScaleBar {
    /// The length it stands for, in mm.
    pub mm: f64,
    /// That length as the bar says it (`500 mm`, `2 m`, `1/4"`, `10'`).
    pub label: String,
}

/// The longest round length no more than `most` mm, said in the drawing's units: 1, 2 or 5 of
/// a power of ten for metric and decimal lengths; halvings of an inch, 1, 2, 3 and 6 inches,
/// then 1, 2 and 5 of a power of ten feet for the others.
pub(crate) fn scale_bar(most: f64, format: LengthFormat) -> Option<ScaleBar> {
    if !(most.is_finite() && most > 0.0) {
        return None;
    }
    let bar = |mm: f64, label: String| Some(ScaleBar { mm, label });
    match format {
        LengthFormat::Millimetre | LengthFormat::Centimetre | LengthFormat::Metre => {
            let (m, e) = round_125(most);
            let mm = m * 10f64.powi(e);
            // Metres from one up, kilometres from a thousand of those; below, millimetres
            // (centimetres from one up in a drawing that is in them).
            let (unit, shift) = match e {
                6.. => ("km", 6),
                3.. => ("m", 3),
                1.. if format == LengthFormat::Centimetre => ("cm", 1),
                _ => ("mm", 0),
            };
            bar(mm, format!("{} {unit}", decimal(m, e - shift)))
        }
        LengthFormat::Foot => {
            let (m, e) = round_125(most / (12.0 * MM_PER_INCH));
            bar(
                m * 10f64.powi(e) * 12.0 * MM_PER_INCH,
                format!("{}'", decimal(m, e)),
            )
        }
        LengthFormat::Inch | LengthFormat::Architectural | LengthFormat::FractionalInch => {
            // (A hair over, so a whole number of inches that came by way of mm counts.)
            let inches = most / MM_PER_INCH * (1.0 + 1e-12);
            if inches >= 12.0 {
                let (m, e) = round_125(inches / 12.0);
                return bar(
                    m * 10f64.powi(e) * 12.0 * MM_PER_INCH,
                    format!("{}'", decimal(m, e)),
                );
            }
            if let Some(n) = [6.0, 3.0, 2.0, 1.0].into_iter().find(|n| *n <= inches) {
                return bar(n * MM_PER_INCH, format!("{n}\""));
            }
            if format.is_fractional()
                && let Some(d) = [2u32, 4, 8, 16, 32, 64]
                    .into_iter()
                    .find(|d| 1.0 / f64::from(*d) <= inches)
            {
                return bar(MM_PER_INCH / f64::from(d), format!("1/{d}\""));
            }
            let (m, e) = round_125(inches);
            bar(
                m * 10f64.powi(e) * MM_PER_INCH,
                format!("{}\"", decimal(m, e)),
            )
        }
    }
}

/// The largest of 1, 2 and 5 times a power of ten that is no more than `x` (positive), as
/// that digit and the power.
fn round_125(x: f64) -> (f64, i32) {
    let mut e = x.log10().floor() as i32;
    // (The log of a power of ten can land a hair under it.)
    if 10f64.powi(e + 1) <= x {
        e += 1;
    }
    let rest = x / 10f64.powi(e);
    let m = [5.0, 2.0, 1.0]
        .into_iter()
        .find(|m| *m <= rest * (1.0 + 1e-12))
        .unwrap_or(1.0);
    (m, e)
}

/// `m` times ten to the `e`, with no digits it doesn't need (`500`, `0.02`).
fn decimal(m: f64, e: i32) -> String {
    let places = usize::try_from(-e).unwrap_or(0);
    format!("{:.places$}", m * 10f64.powi(e))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(most: f64, format: LengthFormat) -> String {
        scale_bar(most, format).expect("a bar").label
    }

    #[test]
    fn metric_bars_are_1_2_or_5_in_the_unit_that_reads() {
        use LengthFormat::{Centimetre, Metre, Millimetre};
        assert_eq!(said(7.0, Millimetre), "5 mm");
        assert_eq!(said(10.0, Millimetre), "10 mm");
        assert_eq!(said(999.0, Millimetre), "500 mm");
        assert_eq!(said(1000.0, Millimetre), "1 m");
        assert_eq!(said(2600.0, Metre), "2 m");
        assert_eq!(said(450.0, Metre), "200 mm");
        assert_eq!(said(450.0, Centimetre), "20 cm");
        assert_eq!(said(7.0, Centimetre), "5 mm");
        assert_eq!(said(0.03, Millimetre), "0.02 mm");
        assert_eq!(said(3.0e6, Millimetre), "2 km");
        assert_eq!(said(6.0e4, Millimetre), "50 m");
    }

    #[test]
    fn imperial_bars_go_by_fractions_inches_and_feet() {
        use LengthFormat::{Architectural, Foot, FractionalInch, Inch};
        let inch = MM_PER_INCH;
        assert_eq!(said(0.3 * inch, Architectural), "1/4\"");
        assert_eq!(said(0.02 * inch, FractionalInch), "1/64\"");
        assert_eq!(said(0.3 * inch, Inch), "0.2\"");
        assert_eq!(said(0.01 * inch, Architectural), "0.01\"");
        assert_eq!(said(1.5 * inch, Inch), "1\"");
        assert_eq!(said(7.0 * inch, Architectural), "6\"");
        assert_eq!(said(12.0 * inch, Architectural), "1'");
        assert_eq!(said(70.0 * inch, FractionalInch), "5'");
        assert_eq!(said(300.0 * 12.0 * inch, Inch), "200'");
        assert_eq!(said(7.0 * inch, Foot), "0.5'");
        assert_eq!(said(30.0 * 12.0 * inch, Foot), "20'");
    }

    /// The bar is never longer than its room, and never under two fifths of it (a third,
    /// between 6 inches and a foot, and less only between a 64th and the decimals under it).
    #[test]
    fn the_bar_fills_its_room() {
        for format in LengthFormat::METRIC
            .into_iter()
            .chain(LengthFormat::IMPERIAL)
        {
            let mut most = 0.05;
            while most < 1e7 {
                let bar = scale_bar(most, format).expect("a bar");
                assert!(bar.mm <= most * (1.0 + 1e-9), "{bar:?} in {most}");
                assert!(bar.mm >= most / 3.0, "{bar:?} in {most} ({format:?})");
                most *= 1.07;
            }
        }
        assert_eq!(scale_bar(0.0, LengthFormat::Millimetre), None);
        assert_eq!(scale_bar(f64::NAN, LengthFormat::Inch), None);
    }
}
