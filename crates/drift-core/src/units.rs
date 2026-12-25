//! Quantities with units, and how lengths and angles are displayed.
//!
//! Internally lengths are millimetres and angles degrees (so typed angles stay exact).
//! The display format is a document setting; it never changes stored values.

/// Millimetres per inch (exact by definition).
pub const MM_PER_INCH: f64 = 25.4;

/// The physical dimension of a quantity: powers of length and angle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Dim {
    pub length: i8,
    pub angle: i8,
}

impl Dim {
    pub const NONE: Dim = Dim {
        length: 0,
        angle: 0,
    };
    pub const LENGTH: Dim = Dim {
        length: 1,
        angle: 0,
    };
    pub const ANGLE: Dim = Dim {
        length: 0,
        angle: 1,
    };

    pub fn is_none(self) -> bool {
        self == Dim::NONE
    }

    pub fn name(self) -> String {
        match (self.length, self.angle) {
            (0, 0) => "a number".into(),
            (1, 0) => "a length".into(),
            (2, 0) => "an area".into(),
            (0, 1) => "an angle".into(),
            (l, a) => format!("length^{l}·angle^{a}"),
        }
    }
}

/// A value in base units (mm, degrees) with its dimension.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quantity {
    pub value: f64,
    pub dim: Dim,
}

impl Quantity {
    pub fn number(value: f64) -> Self {
        Self {
            value,
            dim: Dim::NONE,
        }
    }

    pub fn length(mm: f64) -> Self {
        Self {
            value: mm,
            dim: Dim::LENGTH,
        }
    }

    pub fn angle(degrees: f64) -> Self {
        Self {
            value: degrees,
            dim: Dim::ANGLE,
        }
    }
}

/// What a value represents: lengths (mm), angles (stored in degrees by dimensions) or plain
/// numbers (counts, ratios).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    Length,
    Angle,
    Number,
    /// Yes or no (1 or 0): what shows or hides part of a parametric block (#820).
    YesNo,
}

/// Whether a [yes/no](Kind::YesNo) value says yes: anything but zero.
pub fn is_yes(value: f64) -> bool {
    value.abs() > 1e-9
}

/// A typed yes or no (`yes`, `no`, `true`, `false`, `on`, `off`, any case), if `text` is one.
pub fn yes_no_word(text: &str) -> Option<bool> {
    match text.trim().to_ascii_lowercase().as_str() {
        "yes" | "true" | "on" => Some(true),
        "no" | "false" | "off" => Some(false),
        _ => None,
    }
}

impl Kind {
    pub const ALL: [Kind; 4] = [Kind::Length, Kind::Angle, Kind::Number, Kind::YesNo];

    pub fn dim(self) -> Dim {
        match self {
            Kind::Length => Dim::LENGTH,
            Kind::Angle => Dim::ANGLE,
            Kind::Number | Kind::YesNo => Dim::NONE,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Kind::Length => "Length",
            Kind::Angle => "Angle",
            Kind::Number => "Number",
            Kind::YesNo => "Yes/no",
        }
    }
}

/// A unit of length a document can display in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LengthFormat {
    #[default]
    Millimetre,
    Centimetre,
    Metre,
    /// Decimal inches (engineering).
    Inch,
    /// Decimal feet (engineering).
    Foot,
    /// Feet and inches with fractions (architectural).
    Architectural,
    /// Inches with fractions, however long (`35 1/2"`, `108"`): millwork and shop drawings.
    FractionalInch,
}

impl LengthFormat {
    pub const METRIC: [LengthFormat; 3] = [
        LengthFormat::Millimetre,
        LengthFormat::Centimetre,
        LengthFormat::Metre,
    ];
    pub const IMPERIAL: [LengthFormat; 4] = [
        LengthFormat::Inch,
        LengthFormat::FractionalInch,
        LengthFormat::Foot,
        LengthFormat::Architectural,
    ];

    /// Shown in fractions of an inch (rounded to [`Units::fraction`]).
    pub fn is_fractional(self) -> bool {
        matches!(
            self,
            LengthFormat::Architectural | LengthFormat::FractionalInch
        )
    }

    pub fn is_metric(self) -> bool {
        Self::METRIC.contains(&self)
    }

    /// Millimetres per display unit (architectural values are entered in inches).
    pub fn mm_per_unit(self) -> f64 {
        match self {
            LengthFormat::Millimetre => 1.0,
            LengthFormat::Centimetre => 10.0,
            LengthFormat::Metre => 1000.0,
            LengthFormat::Inch | LengthFormat::Architectural | LengthFormat::FractionalInch => {
                MM_PER_INCH
            }
            LengthFormat::Foot => 12.0 * MM_PER_INCH,
        }
    }

    /// The unit name used in expressions (bare numbers are read in this unit).
    pub fn symbol(self) -> &'static str {
        match self {
            LengthFormat::Millimetre => "mm",
            LengthFormat::Centimetre => "cm",
            LengthFormat::Metre => "m",
            LengthFormat::Inch | LengthFormat::Architectural | LengthFormat::FractionalInch => "in",
            LengthFormat::Foot => "ft",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            LengthFormat::Millimetre => "Millimetres",
            LengthFormat::Centimetre => "Centimetres",
            LengthFormat::Metre => "Metres",
            LengthFormat::Inch => "Decimal inches",
            LengthFormat::Foot => "Decimal feet",
            LengthFormat::Architectural => "Feet-inches (fractions)",
            LengthFormat::FractionalInch => "Inches (fractions)",
        }
    }
}

/// How a document displays lengths and angles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Units {
    pub length: LengthFormat,
    /// Decimal places for decimal formats (trailing zeros are trimmed on dimensions).
    pub decimals: u8,
    /// Fractions of an inch are rounded to 1/`fraction` (a power of two, 2–64).
    pub fraction: u16,
    /// Architectural: show `0'-6"` rather than `6"`.
    pub zero_feet: bool,
    /// Decimal places for angles.
    pub angle_decimals: u8,
    /// The unit paper text sizes are shown in; `None` follows [`length`](Self::length) (see
    /// [`Units::text_size_unit`]).
    pub text_size: Option<TextSizeUnit>,
}

impl Default for Units {
    fn default() -> Self {
        Self {
            length: LengthFormat::Millimetre,
            decimals: 3,
            fraction: 16,
            zero_feet: false,
            angle_decimals: 2,
            text_size: None,
        }
    }
}

/// Millimetres per typographic point (1/72 inch).
pub const MM_PER_POINT: f64 = MM_PER_INCH / 72.0;

/// The unit paper text sizes (cap heights on the sheet) are shown and typed in. They are
/// stored in paper mm whatever this is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextSizeUnit {
    Inch,
    Millimetre,
    Point,
}

impl TextSizeUnit {
    pub const ALL: [TextSizeUnit; 3] = [
        TextSizeUnit::Inch,
        TextSizeUnit::Millimetre,
        TextSizeUnit::Point,
    ];

    pub fn mm_per_unit(self) -> f64 {
        match self {
            TextSizeUnit::Inch => MM_PER_INCH,
            TextSizeUnit::Millimetre => 1.0,
            TextSizeUnit::Point => MM_PER_POINT,
        }
    }

    /// Its short name, as typed after a number and as saved (`in`, `mm`, `pt`).
    pub fn symbol(self) -> &'static str {
        match self {
            TextSizeUnit::Inch => "in",
            TextSizeUnit::Millimetre => "mm",
            TextSizeUnit::Point => "pt",
        }
    }

    pub fn from_symbol(symbol: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|u| u.symbol() == symbol)
    }

    pub fn label(self) -> &'static str {
        match self {
            TextSizeUnit::Inch => "Inches",
            TextSizeUnit::Millimetre => "Millimetres",
            TextSizeUnit::Point => "Points",
        }
    }

    /// A paper size (mm) as shown in this unit: inches as a fraction where one of 1/64 is
    /// exact (`1/8"`), else decimals (`0.1"`); `2.5 mm`; `10 pt`.
    pub fn format(self, mm: f64) -> String {
        let trim = |v: f64, places: usize| {
            let s = format!("{v:.places$}");
            let s = if s.contains('.') {
                s.trim_end_matches('0').trim_end_matches('.').to_owned()
            } else {
                s
            };
            if s == "-0" { "0".to_owned() } else { s }
        };
        let v = mm / self.mm_per_unit();
        match self {
            TextSizeUnit::Inch => {
                let sixty_fourths = v * 64.0;
                let n = sixty_fourths.round();
                if n > 0.0 && (sixty_fourths - n).abs() < 1e-6 {
                    let whole = (n / 64.0).floor();
                    let mut num = n as i64 - whole as i64 * 64;
                    let mut den = 64;
                    while num > 0 && num % 2 == 0 {
                        num /= 2;
                        den /= 2;
                    }
                    match (whole as i64, num) {
                        (w, 0) => format!("{w}\""),
                        (0, n) => format!("{n}/{den}\""),
                        (w, n) => format!("{w} {n}/{den}\""),
                    }
                } else {
                    format!("{}\"", trim(v, 3))
                }
            }
            TextSizeUnit::Millimetre => format!("{} mm", trim(v, 2)),
            TextSizeUnit::Point => format!("{} pt", trim(v, 1)),
        }
    }

    /// A typed paper size, in paper mm: a length in any unit the expressions know (`3mm`,
    /// `1/8"`, `0.125 in`), a number of points (`10pt`), or a bare number or expression in this
    /// unit. Must come out above zero.
    pub fn parse(self, text: &str) -> Result<f64, String> {
        let text = text.trim();
        // (Points are read here, not by the expressions: there `pt` would be a reserved name,
        // and a drawing's variable called `pt` would stop working.)
        let lower = text.to_ascii_lowercase();
        let (text, points) = match lower.strip_suffix("pt") {
            Some(rest) => (&text[..rest.len()], true),
            None => (text, false),
        };
        let unit = if points { TextSizeUnit::Point } else { self };
        let expr = crate::expr::parse(text).map_err(|e| e.to_string())?;
        let none = |_: &str| None;
        let default = match unit {
            TextSizeUnit::Inch => LengthFormat::Inch,
            _ => LengthFormat::Millimetre,
        };
        let q = expr.eval(&none, default).map_err(|e| e.to_string())?;
        let mm = if q.dim.is_none() {
            q.value * unit.mm_per_unit()
        } else if q.dim == Dim::LENGTH && !points {
            q.value
        } else {
            return Err(format!("A text size is a length, not {}", q.dim.name()));
        };
        if !(mm.is_finite() && mm > 0.0) {
            return Err("A text size must be above zero".into());
        }
        Ok(mm)
    }
}

impl Units {
    /// The unit paper text sizes are shown in: the drawing's choice, else inches for an
    /// imperial drawing and millimetres for a metric one.
    pub fn text_size_unit(&self) -> TextSizeUnit {
        self.text_size.unwrap_or(if self.length.is_metric() {
            TextSizeUnit::Millimetre
        } else {
            TextSizeUnit::Inch
        })
    }
}

/// Fraction denominators offered for architectural display.
pub const FRACTIONS: [u16; 6] = [2, 4, 8, 16, 32, 64];

impl Units {
    pub fn metric() -> Self {
        Self::default()
    }

    pub fn architectural() -> Self {
        Self {
            length: LengthFormat::Architectural,
            ..Self::default()
        }
    }

    /// A length as a dimension label shows it: decimal formats trim trailing zeros; imperial
    /// formats carry their marks (`"`, `'`).
    pub fn format_length(&self, mm: f64) -> String {
        match self.length {
            LengthFormat::Architectural => self.feet_inches(mm),
            LengthFormat::FractionalInch => self.fraction_inches(mm, false),
            f => {
                let v = trim(&format!(
                    "{:.*}",
                    usize::from(self.decimals),
                    mm / f.mm_per_unit()
                ));
                match f {
                    LengthFormat::Inch => format!("{v}\""),
                    LengthFormat::Foot => format!("{v}'"),
                    _ => v,
                }
            }
        }
    }

    /// A length for readouts (properties, cursor, status bar): the document's decimals (at
    /// least one), always shown, with the unit. A value that rounds to zero is "0", never
    /// "-0".
    pub fn format_readout(&self, mm: f64) -> String {
        match self.length {
            LengthFormat::Architectural => self.feet_inches(mm),
            LengthFormat::FractionalInch => self.fraction_inches(mm, false),
            f => {
                let d = usize::from(self.decimals.max(1));
                let scale = 10f64.powi(d as i32);
                let rounded = (mm / f.mm_per_unit() * scale).round() / scale + 0.0;
                let v = format!("{rounded:.d$}");
                match f {
                    LengthFormat::Inch => format!("{v}\""),
                    LengthFormat::Foot => format!("{v}'"),
                    _ => format!("{v} {}", f.symbol()),
                }
            }
        }
    }

    /// True if [`format_length`](Self::format_length) shows `mm` without rounding, up to
    /// the noise a solve leaves (see [`shows_exactly`]).
    pub fn is_exact(&self, mm: f64) -> bool {
        shows_exactly(mm, self.length_step())
    }

    /// The smallest length shown (mm): one of the last decimal place, or of the fraction.
    pub(crate) fn length_step(&self) -> f64 {
        match self.length {
            LengthFormat::Architectural | LengthFormat::FractionalInch => {
                MM_PER_INCH / f64::from(self.fraction)
            }
            f => 10f64.powi(-i32::from(self.decimals)) * f.mm_per_unit(),
        }
    }

    /// True if [`format_angle`](Self::format_angle) shows `degrees` without rounding, up to
    /// the noise a solve leaves (see [`shows_exactly`]).
    pub fn is_exact_angle(&self, degrees: f64) -> bool {
        shows_exactly(degrees, 10f64.powi(-i32::from(self.angle_decimals)))
    }

    /// The same of [`format_dms`](Self::format_dms).
    pub fn is_exact_dms(degrees: f64, decimals: u8) -> bool {
        let step = 10f64.powi(-i32::from(decimals.min(6)));
        shows_exactly(degrees * 3600.0, step)
    }

    /// Whether `shown` is `mm` as far as these units tell, up to the noise a solve leaves.
    pub(crate) fn is_same_length(&self, shown: f64, mm: f64) -> bool {
        (shown - mm).abs() <= noise(mm, self.length_step())
    }

    /// An area (given in mm²) in the display unit squared.
    pub fn format_area(&self, mm2: f64) -> String {
        let (per, name) = match self.length {
            LengthFormat::Millimetre => (1.0, "mm²"),
            LengthFormat::Centimetre => (100.0, "cm²"),
            LengthFormat::Metre => (1e6, "m²"),
            LengthFormat::Inch | LengthFormat::FractionalInch => (MM_PER_INCH * MM_PER_INCH, "in²"),
            LengthFormat::Foot => (144.0 * MM_PER_INCH * MM_PER_INCH, "ft²"),
            LengthFormat::Architectural => {
                let ft2 = 144.0 * MM_PER_INCH * MM_PER_INCH;
                if mm2.abs() >= ft2 {
                    (ft2, "ft²")
                } else {
                    (MM_PER_INCH * MM_PER_INCH, "in²")
                }
            }
        };
        let d = usize::from(self.decimals.max(2));
        format!("{} {name}", trim(&format!("{:.*}", d, mm2 / per)))
    }

    /// An area (given in mm²) as a tag on a plan says it: in a metric drawing, square metres
    /// from a tenth of one up; else as [`Self::format_area`] does.
    pub fn format_tag_area(&self, mm2: f64) -> String {
        match self.length {
            LengthFormat::Millimetre | LengthFormat::Centimetre if mm2 >= 1e5 => {
                format!("{} m²", trim(&format!("{:.2}", mm2 / 1e6)))
            }
            _ => self.format_area(mm2),
        }
    }

    /// An angle in degrees, trailing zeros trimmed, with a degree sign.
    pub fn format_angle(&self, degrees: f64) -> String {
        format!(
            "{}°",
            trim(&format!("{:.*}", usize::from(self.angle_decimals), degrees))
        )
    }

    /// An angle in degrees, minutes and seconds: `45°30'0"`, the seconds to `decimals`
    /// places. What rounds up carries over, so there are never 60 of anything.
    pub fn format_dms(degrees: f64, decimals: u8) -> String {
        let places = usize::from(decimals.min(6));
        let scale = 10f64.powi(places as i32);
        // (In the last place shown, as whole ones.)
        let all = (degrees.abs() * 3600.0 * scale).round();
        let per_minute = 60.0 * scale;
        let minutes = (all / per_minute).floor();
        let seconds = (all - minutes * per_minute) / scale;
        let (whole, minutes) = ((minutes / 60.0).floor(), minutes % 60.0);
        let sign = if degrees < 0.0 && all > 0.0 { "-" } else { "" };
        format!("{sign}{whole:.0}°{minutes:.0}'{seconds:.places$}\"")
    }

    /// A value of `kind` in its stored unit (mm, degrees, plain).
    pub fn format(&self, kind: Kind, value: f64) -> String {
        match kind {
            Kind::Length => self.format_length(value),
            Kind::Angle => self.format_angle(value),
            Kind::Number => trim(&format!("{value:.6}")),
            Kind::YesNo => if is_yes(value) { "Yes" } else { "No" }.to_owned(),
        }
    }

    /// The expression text for a stored value: in the display unit when it is a short number
    /// there, else in mm (e.g. a metric value in an imperial document). Arithmetic noise is
    /// left out ([`without_noise`]: 46 in is `46 in`, not `46.00000000000001 in`); any other
    /// value is reproduced exactly.
    pub fn literal(&self, kind: Kind, value: f64) -> String {
        match kind {
            Kind::Length => {
                let unit = self.length;
                let v = value / unit.mm_per_unit();
                if let Some(v) = without_noise(v) {
                    format!("{} {}", shortest(v), unit.symbol())
                } else if let Some(mm) = without_noise(value) {
                    format!("{} mm", shortest(mm))
                } else if v * unit.mm_per_unit() == value {
                    format!("{} {}", shortest(v), unit.symbol())
                } else {
                    format!("{} mm", shortest(value))
                }
            }
            Kind::Angle => {
                format!("{} deg", shortest(without_noise(value).unwrap_or(value)))
            }
            Kind::Number | Kind::YesNo => shortest(without_noise(value).unwrap_or(value)),
        }
    }

    fn feet_inches(&self, mm: f64) -> String {
        self.fraction_inches(mm, true)
    }

    /// Inches and a fraction (`35 1/2"`), with whole feet split off (`2'-11 1/2"`) when
    /// `feet`.
    fn fraction_inches(&self, mm: f64, feet: bool) -> String {
        let den = i64::from(self.fraction.max(1));
        let n = (mm / MM_PER_INCH * den as f64).round() as i64;
        let sign = if n < 0 { "-" } else { "" };
        let n = n.abs();
        let (whole_feet, rest) = if feet {
            (n / (12 * den), n % (12 * den))
        } else {
            (0, n)
        };
        let inches = rest / den;
        let mut num = rest % den;
        let mut d = den;
        let g = gcd(num, d);
        if g > 0 {
            num /= g;
            d /= g;
        }
        let inch_part = match (inches, num) {
            (i, 0) => format!("{i}\""),
            (0, f) if whole_feet == 0 => format!("{f}/{d}\""),
            (i, f) => format!("{i} {f}/{d}\""),
        };
        if feet && (whole_feet > 0 || self.zero_feet) {
            format!("{sign}{whole_feet}'-{inch_part}")
        } else {
            format!("{sign}{inch_part}")
        }
    }
}

fn gcd(a: i64, b: i64) -> i64 {
    if b == 0 { a } else { gcd(b, a % b) }
}

/// Whether `value`, shown rounded to a multiple of `step`, is shown as it is. A value that
/// follows from a solve, or is measured off solved geometry, lands a hair off the number it
/// stands for (99.9999999 for 100): it counts as exact within [`NEAR`](crate::tolerance::NEAR)
/// of its size, the tolerance for numbers measured off drawn geometry, but never within more
/// than a hundredth of the label's step, so a value genuinely rounded to the label (a third
/// of 100, at any precision) still shows that it is (#486).
fn shows_exactly(value: f64, step: f64) -> bool {
    let shown = (value / step).round() * step;
    (shown - value).abs() <= noise(value, step)
}

/// How far off a value may be and still be the one shown in steps of `step` (see
/// [`shows_exactly`]).
fn noise(value: f64, step: f64) -> f64 {
    let size = value.abs().max(1.0);
    (crate::tolerance::NEAR * size)
        .min(0.01 * step)
        .max(1e-9 * size)
}

/// The number of at most six decimals that `v` stands for, when it is only arithmetic noise
/// off one (46 for 46.00000000000001); none when `v` really has more decimals.
pub(crate) fn without_noise(v: f64) -> Option<f64> {
    let short = (v * 1e6).round() / 1e6;
    let noise = (1e-8 * v.abs().max(1.0)).min(1e-7);
    // (A tiny value is itself, not noise about zero.)
    ((short - v).abs() <= noise && (short != 0.0 || v == 0.0)).then_some(short)
}

/// Expression text as a field shows it: numbers written with arithmetic noise (as drawings
/// saved before [`Units::literal`] left it out have them) without it. The rest is as written.
pub fn tidy_expression(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        let start = i;
        let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
        if chars[i].is_ascii_digit() || chars[i] == '.' {
            while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                i += 1;
            }
            let number: String = chars[start..i].iter().collect();
            let decimals = number.split_once('.').map_or(0, |(_, d)| d.len());
            // (A number with an exponent is left as written.)
            let exponent = matches!(chars.get(i), Some('e' | 'E'))
                && matches!(chars.get(i + 1), Some(c) if c.is_ascii_digit() || "+-".contains(*c));
            match number.parse().ok().and_then(without_noise) {
                Some(v) if decimals > 6 && !exponent => out.push_str(&shortest(v)),
                _ => out.push_str(&number),
            }
        } else if word(chars[i]) {
            while i < chars.len() && word(chars[i]) {
                i += 1;
            }
            out.extend(&chars[start..i]);
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

/// Trim trailing zeros (and a trailing point) from a fixed-point number; `-0` becomes `0`.
fn trim(s: &str) -> String {
    let t = if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.')
    } else {
        s
    };
    if t == "-0" { "0".into() } else { t.into() }
}

/// Shortest text that parses back to exactly `v`.
fn shortest(v: f64) -> String {
    let s = format!("{v}");
    if s == "-0" { "0".into() } else { s }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decimal_formats() {
        let u = Units::default();
        assert_eq!(u.format_length(12.5), "12.5");
        assert_eq!(u.format_length(10.0), "10");
        assert_eq!(u.format_readout(12.5), "12.500 mm");
        assert_eq!(u.format_readout(-0.00001), "0.000 mm");
        let inch = Units {
            length: LengthFormat::Inch,
            ..u
        };
        assert_eq!(inch.format_length(12.375 * MM_PER_INCH), "12.375\"");
        let foot = Units {
            length: LengthFormat::Foot,
            ..u
        };
        assert_eq!(foot.format_length(12.375 * MM_PER_INCH), "1.031'");
        assert!(!foot.is_exact(12.375 * MM_PER_INCH));
        assert!(inch.is_exact(12.375 * MM_PER_INCH));
        assert_eq!(u.format_angle(30.0), "30°");
        assert_eq!(u.format_angle(33.69006), "33.69°");
    }

    #[test]
    fn architectural_formats() {
        let u = Units::architectural();
        let inches = |i: f64| i * MM_PER_INCH;
        assert_eq!(u.format_length(inches(12.375)), "1'-0 3/8\"");
        assert_eq!(u.format_length(inches(18.0)), "1'-6\"");
        assert_eq!(u.format_length(inches(6.5)), "6 1/2\"");
        assert_eq!(u.format_length(inches(0.375)), "3/8\"");
        assert_eq!(u.format_length(inches(24.0)), "2'-0\"");
        assert_eq!(u.format_length(inches(-6.5)), "-6 1/2\"");
        // 4/8 reduces; rounding to 1/16.
        assert_eq!(u.format_length(inches(6.5001)), "6 1/2\"");
        let zero = Units {
            zero_feet: true,
            ..u
        };
        assert_eq!(zero.format_length(inches(6.0)), "0'-6\"");
        // A metric value shown in fractions is rounded.
        assert!(!u.is_exact(10.0));
        assert!(u.is_exact(inches(6.5)));
    }

    #[test]
    fn fractional_inch_formats() {
        let u = Units {
            length: LengthFormat::FractionalInch,
            ..Units::default()
        };
        let inches = |i: f64| i * MM_PER_INCH;
        // However long, in inches: no feet.
        assert_eq!(u.format_length(inches(35.5)), "35 1/2\"");
        assert_eq!(u.format_length(inches(108.0)), "108\"");
        assert_eq!(u.format_length(inches(0.375)), "3/8\"");
        assert_eq!(u.format_length(inches(-6.5)), "-6 1/2\"");
        assert_eq!(u.format_readout(inches(12.0625)), "12 1/16\"");
        // Rounded to the chosen fraction, and said to be when it isn't exact.
        let eighths = Units { fraction: 8, ..u };
        assert_eq!(eighths.format_length(inches(35.53)), "35 1/2\"");
        assert!(!eighths.is_exact(inches(35.53)) && eighths.is_exact(inches(35.5)));
        assert_eq!(u.format_area(inches(10.0) * inches(12.0)), "120 in²");
        assert!(LengthFormat::FractionalInch.is_fractional() && !u.length.is_metric());
        assert_eq!(u.length.mm_per_unit(), MM_PER_INCH);
    }

    #[test]
    fn literals_round_trip() {
        let u = Units {
            length: LengthFormat::Inch,
            ..Units::default()
        };
        assert_eq!(u.literal(Kind::Length, 2.0 * MM_PER_INCH), "2 in");
        assert_eq!(Units::default().literal(Kind::Length, 12.5), "12.5 mm");
        assert_eq!(u.literal(Kind::Angle, 30.0), "30 deg");
    }

    #[test]
    fn literals_carry_no_arithmetic_noise() {
        let u = Units {
            length: LengthFormat::Inch,
            ..Units::default()
        };
        // Every eighth, however it was come by.
        for k in 1..4000 {
            let inches = f64::from(k) / 8.0;
            let want = format!("{inches} in");
            let mm = inches * MM_PER_INCH;
            assert_eq!(u.literal(Kind::Length, mm), want);
            assert_eq!(u.literal(Kind::Length, (mm * 1e6).round() / 1e6), want);
            assert_eq!(u.literal(Kind::Length, mm + 2e-9), want);
        }
        assert_eq!(u.literal(Kind::Length, 100.0), "100 mm");
        assert_eq!(u.literal(Kind::Angle, 30.000000000000004), "30 deg");
        assert_eq!(u.literal(Kind::Number, 3e-9), "0.000000003");
        // A value that really has the decimals keeps them.
        let third = 100.0 / 3.0;
        let text = Units::default().literal(Kind::Length, third);
        assert_eq!(text, format!("{third} mm"));
    }

    #[test]
    fn shown_expressions_carry_no_arithmetic_noise() {
        assert_eq!(tidy_expression("46.00000000000001 in"), "46 in");
        assert_eq!(tidy_expression("46.00000001"), "46");
        assert_eq!(
            tidy_expression("w2 + 0.37500000000000006in"),
            "w2 + 0.375in"
        );
        for same in [
            "1 1/2\"",
            "a_1.5",
            "33.333333333333336 mm",
            "1.0000000000001e3",
            "12.50",
            "×",
        ] {
            assert_eq!(tidy_expression(same), same);
        }
    }
}

#[cfg(test)]
mod text_size_tests {
    use super::*;

    #[test]
    fn text_sizes_show_in_their_unit() {
        assert_eq!(TextSizeUnit::Inch.format(MM_PER_INCH / 8.0), "1/8\"");
        assert_eq!(
            TextSizeUnit::Inch.format(MM_PER_INCH * 3.0 / 32.0),
            "3/32\""
        );
        assert_eq!(TextSizeUnit::Inch.format(MM_PER_INCH * 1.25), "1 1/4\"");
        assert_eq!(TextSizeUnit::Inch.format(2.5), "0.098\"");
        assert_eq!(TextSizeUnit::Millimetre.format(2.5), "2.5 mm");
        assert_eq!(TextSizeUnit::Millimetre.format(3.176), "3.18 mm");
        assert_eq!(TextSizeUnit::Point.format(MM_PER_POINT * 10.0), "10 pt");
    }

    #[test]
    fn text_sizes_are_typed_in_any_unit() {
        let close = |a: f64, b: f64| (a - b).abs() < 1e-9;
        for unit in TextSizeUnit::ALL {
            assert!(close(unit.parse("3mm").unwrap(), 3.0), "{unit:?}");
            assert!(close(unit.parse("1/8\"").unwrap(), 3.175), "{unit:?}");
            assert!(close(unit.parse("0.125 in").unwrap(), 3.175), "{unit:?}");
            assert!(
                close(unit.parse("9pt").unwrap(), 9.0 * MM_PER_POINT),
                "{unit:?}"
            );
            assert!(
                close(unit.parse("9 PT").unwrap(), 9.0 * MM_PER_POINT),
                "{unit:?}"
            );
        }
        // A bare number, or a bare fraction, is in the unit shown.
        assert!(close(TextSizeUnit::Inch.parse("3/32").unwrap(), 2.38125));
        assert!(close(TextSizeUnit::Millimetre.parse("2.5").unwrap(), 2.5));
        assert!(close(
            TextSizeUnit::Point.parse("12").unwrap(),
            12.0 * MM_PER_POINT
        ));
        assert!(TextSizeUnit::Millimetre.parse("0").is_err());
        assert!(TextSizeUnit::Millimetre.parse("-2").is_err());
        assert!(TextSizeUnit::Millimetre.parse("30deg").is_err());
        assert!(TextSizeUnit::Millimetre.parse("3mm pt").is_err());
    }

    #[test]
    fn text_sizes_follow_the_drawing_until_chosen() {
        let mut u = Units::default();
        assert_eq!(u.text_size_unit(), TextSizeUnit::Millimetre);
        u.length = LengthFormat::Architectural;
        assert_eq!(u.text_size_unit(), TextSizeUnit::Inch);
        u.text_size = Some(TextSizeUnit::Point);
        assert_eq!(u.text_size_unit(), TextSizeUnit::Point);
    }
}
