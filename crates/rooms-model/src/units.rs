//! Lengths as the office writes them: read from what is typed, written as the drawings show them.
//!
//! Everything is inches. Fractions are printed reduced (`34 1/2"`), never as decimals.

/// "4' 6 1/2\"", "54", "54.5", "4'6", "4' - 6 1/2\"", "1/2", "3 5/8", "9 ft", "108 in", "2.5'" → inches.
/// A bare number is inches. None if it can't be read. Also simple sums: "48 + 3 1/2".
/// A hyphen with a space on both sides takes away ("48 - 3 1/2" is 44 1/2) wherever it cannot
/// be the hyphen of feet-and-inches ("4' - 6" stays 4'-6").
pub fn parse_length(text: &str) -> Option<f64> {
    parse_sum(text, Bare::Inches)
}

/// As [`parse_length`], but a bare number is feet: for room and wall lengths.
/// "8" is 8'-0", "8 6" is 8'-6", "8.5" is 8'-6"; anything with a unit mark is as written
/// ("102\"" is 102 inches). "8 - 6" is 8'-6" here, not a difference; "8' 6\" - 3\"" is 8'-3".
pub fn parse_feet_first(text: &str) -> Option<f64> {
    parse_sum(text, Bare::Feet)
}

/// A room size, feet first: "8 x 10", "8'6 x 10", "8\t10", "8 by 10" → (width, depth) in inches.
/// Both must be more than nothing.
pub fn parse_pair(text: &str) -> Option<(f64, f64)> {
    let lower = text.to_lowercase();
    let unified = lower
        .replace("by", "x")
        .replace(['\t', '×', '✕', '*', ','], "x");
    let mut parts = unified.split('x');
    let a = parse_feet_first(parts.next()?)?;
    let b = parse_feet_first(parts.next()?)?;
    if parts.next().is_some() || a <= 0.0 || b <= 0.0 {
        return None;
    }
    Some((a, b))
}

/// 34.5 → `34 1/2"`, 108.0 → `108"`: inches with a fraction, to the nearest 1/`fraction`.
pub fn inches(v: f64, fraction: u32) -> String {
    let Some(parts) = Parts::of(v, fraction) else {
        return UNREADABLE.to_string();
    };
    format!("{}{}\"", parts.sign(), mixed(parts.units, parts.den))
}

/// 54.5 → `4'-6 1/2"`. Under a foot it is inches alone (`6"`).
pub fn feet_inches(v: f64, fraction: u32) -> String {
    let Some(parts) = Parts::of(v, fraction) else {
        return UNREADABLE.to_string();
    };
    let per_foot = 12 * parts.den;
    let feet = parts.units / per_foot;
    let rest = parts.units % per_foot;
    if feet == 0 {
        return format!("{}{}\"", parts.sign(), mixed(rest, parts.den));
    }
    // Under an inch the drawings keep the nought: `1'-0 1/2"`.
    let lead = if rest > 0 && rest < parts.den {
        "0 "
    } else {
        ""
    };
    format!(
        "{}{}'-{}{}\"",
        parts.sign(),
        feet,
        lead,
        mixed(rest, parts.den)
    )
}

/// 24.0 → `1/2" = 1'-0"`; 32 → `3/8" = 1'-0"`; 1 → `FULL SIZE`; otherwise `1 : n`.
/// `scale` is how many real inches one inch of paper shows.
pub fn scale_name(scale: f64) -> String {
    if !scale.is_finite() || scale <= 0.0 {
        return NOT_TO_SCALE.to_string();
    }
    // Scales come out of arithmetic (12.0 / 0.375), so "the same" allows for its last digits.
    let same = |a: f64, b: f64| (a - b).abs() <= 1e-6 * b.abs().max(1.0);
    if same(scale, 1.0) {
        return "FULL SIZE".to_string();
    }
    if scale > 1.0 {
        // Paper inches to the foot, if that is a whole number of 32nds.
        let thirty_seconds = 12.0 * 32.0 / scale;
        let whole = thirty_seconds.round();
        if whole >= 1.0 && same(thirty_seconds, whole) {
            return format!("{}\" = 1'-0\"", mixed(whole as u64, 32));
        }
        return format!("1 : {}", plain(scale));
    }
    // Larger than life: `2 : 1`.
    let enlarged = 1.0 / scale;
    if same(enlarged, enlarged.round()) {
        return format!("{} : 1", plain(enlarged.round()));
    }
    format!("{} : 1", plain(enlarged))
}

/// What the office writes where a view has no scale.
const NOT_TO_SCALE: &str = "NTS";

/// What is printed for a length that is not a number.
const UNREADABLE: &str = "?";

/// A length rounded to whole `1/den`s.
struct Parts {
    negative: bool,
    units: u64,
    den: u64,
}

impl Parts {
    fn of(v: f64, fraction: u32) -> Option<Parts> {
        if !v.is_finite() {
            return None;
        }
        let den = u64::from(fraction.max(1));
        let scaled = (v.abs() * den as f64).round();
        // Past here a float no longer holds every whole number, and the digits would be invented.
        if scaled > 9.0e15 {
            return None;
        }
        let units = scaled as u64;
        Some(Parts {
            negative: v < 0.0 && units > 0,
            units,
            den,
        })
    }

    fn sign(&self) -> &'static str {
        if self.negative { "-" } else { "" }
    }
}

/// `units`/`den` as a whole number and a reduced fraction: `34 1/2`, `1/2`, `34`, `0`.
fn mixed(units: u64, den: u64) -> String {
    let den = den.max(1);
    let whole = units / den;
    let num = units % den;
    if num == 0 {
        return whole.to_string();
    }
    let g = gcd(num, den);
    if whole == 0 {
        format!("{}/{}", num / g, den / g)
    } else {
        format!("{} {}/{}", whole, num / g, den / g)
    }
}

fn gcd(a: u64, b: u64) -> u64 {
    let (mut a, mut b) = (a, b);
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a.max(1)
}

/// A number without a trailing ".0", to at most three places.
fn plain(v: f64) -> String {
    let s = format!("{v:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// What a number with no unit mark means.
#[derive(Clone, Copy, PartialEq)]
enum Bare {
    Inches,
    Feet,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Tok {
    /// A number; true if written whole ("6", not "6.0").
    Num(f64, bool),
    Frac(f64),
    Feet,
    Inch,
    /// A hyphen, and what stands either side of it.
    Hyphen(Gap),
}

/// The space round a hyphen.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Gap {
    /// None: "3-1/2". Joins a whole number to its fraction, or feet to inches.
    Tight,
    /// Space on both sides: "48 - 3". Feet to inches, or failing that a difference.
    Loose,
    /// Space on one side, or the hyphen is first or last: "-6", "4' -6".
    OneSided,
}

/// More differences than anyone types; past this the text is not a length.
const MOST_DIFFERENCES: usize = 16;

fn parse_sum(text: &str, bare: Bare) -> Option<f64> {
    let text = normalise(text);
    let mut total = 0.0;
    for term in text.split('+') {
        total += parse_difference(&lex(term)?, bare)?;
    }
    total.is_finite().then_some(total)
}

/// One length, or one with lengths taken away after spaced hyphens. The reading as a single
/// length always wins: "4' - 6 1/2\"" is 4'-6 1/2", and only what is left over is a difference.
fn parse_difference(toks: &[Tok], bare: Bare) -> Option<f64> {
    let mut end = toks.len();
    let mut taken = 0.0;
    for _ in 0..=MOST_DIFFERENCES {
        if let Some(v) = parse_term(&toks[..end], bare) {
            return Some(v - taken);
        }
        let split = (1..end)
            .rev()
            .find(|&k| toks[k] == Tok::Hyphen(Gap::Loose))?;
        taken += parse_term(&toks[split + 1..end], bare)?;
        end = split;
    }
    None
}

/// Lower case, with typographic marks turned into the plain ones.
fn normalise(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '′' | '’' | '‘' | '`' | '´' | 'ʹ' => out.push('\''),
            '″' | '”' | '“' | '〃' | 'ʺ' => out.push('"'),
            '−' | '–' | '—' | '‐' | '‑' => out.push('-'),
            '⁄' | '∕' => out.push('/'),
            '＋' => out.push('+'),
            '½' => out.push_str(" 1/2"),
            '¼' => out.push_str(" 1/4"),
            '¾' => out.push_str(" 3/4"),
            '⅛' => out.push_str(" 1/8"),
            '⅜' => out.push_str(" 3/8"),
            '⅝' => out.push_str(" 5/8"),
            '⅞' => out.push_str(" 7/8"),
            '\u{a0}' | '\u{2009}' | '\u{202f}' => out.push(' '),
            c => out.extend(c.to_lowercase()),
        }
    }
    out
}

fn lex(term: &str) -> Option<Vec<Tok>> {
    let s: Vec<char> = term.chars().collect();
    let mut toks = Vec::new();
    let mut i = 0;
    while i < s.len() {
        let c = s[i];
        if c.is_whitespace() {
            i += 1;
        } else if c.is_ascii_digit() || c == '.' {
            let start = i;
            while i < s.len() && s[i].is_ascii_digit() {
                i += 1;
            }
            let whole_digits = i - start;
            let mut whole = true;
            if i < s.len() && s[i] == '.' {
                whole = false;
                i += 1;
                let frac_start = i;
                while i < s.len() && s[i].is_ascii_digit() {
                    i += 1;
                }
                if whole_digits == 0 && i == frac_start {
                    return None; // a dot alone
                }
                if i < s.len() && s[i] == '.' {
                    return None; // "1.2.3"
                }
            }
            let digits: String = s[start..i].iter().collect();
            let value: f64 = digits.trim_end_matches('.').parse().ok()?;
            if i < s.len() && s[i] == '/' {
                if !whole {
                    return None;
                }
                i += 1;
                let den_start = i;
                while i < s.len() && s[i].is_ascii_digit() {
                    i += 1;
                }
                let den: f64 = s[den_start..i].iter().collect::<String>().parse().ok()?;
                if den == 0.0 || (i < s.len() && (s[i] == '/' || s[i] == '.')) {
                    return None;
                }
                toks.push(Tok::Frac(value / den));
            } else {
                toks.push(Tok::Num(value, whole));
            }
        } else if c == '\'' {
            if s.get(i + 1) == Some(&'\'') {
                toks.push(Tok::Inch);
                i += 2;
            } else {
                toks.push(Tok::Feet);
                i += 1;
            }
        } else if c == '"' {
            toks.push(Tok::Inch);
            i += 1;
        } else if c == '-' {
            let space_before = i > 0 && s[i - 1].is_whitespace();
            let space_after = s.get(i + 1).is_some_and(|n| n.is_whitespace());
            let first = s[..i].iter().all(|c| c.is_whitespace());
            let last = s[i + 1..].iter().all(|c| c.is_whitespace());
            toks.push(Tok::Hyphen(if first || last {
                Gap::OneSided
            } else if space_before && space_after {
                Gap::Loose
            } else if !space_before && !space_after {
                Gap::Tight
            } else {
                Gap::OneSided
            }));
            i += 1;
        } else if c.is_alphabetic() {
            let start = i;
            while i < s.len() && s[i].is_alphabetic() {
                i += 1;
            }
            let word: String = s[start..i].iter().collect();
            toks.push(match word.as_str() {
                "ft" | "foot" | "feet" => Tok::Feet,
                "in" | "inch" | "inches" => Tok::Inch,
                _ => return None,
            });
            if s.get(i) == Some(&'.') && !s.get(i + 1).is_some_and(char::is_ascii_digit) {
                i += 1; // "ft." "in."
            }
        } else {
            return None;
        }
    }
    Some(toks)
}

/// One length: `[-] value ['] [-] [value ["]]`, or `value "`, or a bare value (or two, feet first).
fn parse_term(toks: &[Tok], bare: Bare) -> Option<f64> {
    let (negative, toks) = match toks.first() {
        Some(Tok::Hyphen(_)) => (true, &toks[1..]),
        _ => (false, toks),
    };
    let mut at = 0;
    let first = value(toks, &mut at)?;
    let length = match toks.get(at) {
        None => match bare {
            Bare::Inches => first,
            Bare::Feet => first * 12.0,
        },
        Some(Tok::Inch) => {
            at += 1;
            first
        }
        Some(Tok::Feet) => {
            at += 1;
            first * 12.0 + rest_inches(toks, &mut at)?
        }
        // "8 6", "8-6", "8 6 1/2": feet then inches, only where a bare number is feet.
        Some(_) if bare == Bare::Feet => first * 12.0 + rest_inches(toks, &mut at)?,
        Some(_) => return None,
    };
    if at != toks.len() || !length.is_finite() {
        return None;
    }
    Some(if negative { -length } else { length })
}

/// The inches after the feet: nothing, or `[-] value ["]`.
fn rest_inches(toks: &[Tok], at: &mut usize) -> Option<f64> {
    if *at == toks.len() {
        return Some(0.0);
    }
    if let Some(Tok::Hyphen(_)) = toks.get(*at) {
        *at += 1;
    }
    let v = value(toks, at)?;
    if toks.get(*at) == Some(&Tok::Inch) {
        *at += 1;
    }
    Some(v)
}

/// A number, a fraction, or a whole number and a fraction ("3 5/8", "3-5/8").
fn value(toks: &[Tok], at: &mut usize) -> Option<f64> {
    match *toks.get(*at)? {
        Tok::Frac(f) => {
            *at += 1;
            Some(f)
        }
        Tok::Num(n, whole) => {
            *at += 1;
            if whole {
                match (toks.get(*at), toks.get(*at + 1)) {
                    (Some(&Tok::Frac(f)), _) => {
                        *at += 1;
                        return Some(n + f);
                    }
                    (Some(Tok::Hyphen(Gap::Tight)), Some(&Tok::Frac(f))) => {
                        *at += 2;
                        return Some(n + f);
                    }
                    _ => {}
                }
            }
            Some(n)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Option<f64>, b: Option<f64>) -> bool {
        match (a, b) {
            (Some(a), Some(b)) => (a - b).abs() < 1e-9,
            (None, None) => true,
            _ => false,
        }
    }

    /// (text, as a length where a bare number is inches, as one where it is feet)
    const CASES: &[(&str, Option<f64>, Option<f64>)] = &[
        // the SPEC's own examples
        ("4' 6 1/2\"", Some(54.5), Some(54.5)),
        ("54", Some(54.0), Some(648.0)),
        ("54.5", Some(54.5), Some(654.0)),
        ("4'6", Some(54.0), Some(54.0)),
        ("4' - 6 1/2\"", Some(54.5), Some(54.5)),
        ("1/2", Some(0.5), Some(6.0)),
        ("3 5/8", Some(3.625), Some(43.5)),
        ("9 ft", Some(108.0), Some(108.0)),
        ("108 in", Some(108.0), Some(108.0)),
        ("2.5'", Some(30.0), Some(30.0)),
        ("48 + 3 1/2", Some(51.5), Some(618.0)),
        // INTERACTION's examples
        ("8", Some(8.0), Some(96.0)),
        ("8 6", None, Some(102.0)),
        ("8.5", Some(8.5), Some(102.0)),
        ("8'6 1/2", Some(102.5), Some(102.5)),
        ("102\"", Some(102.0), Some(102.0)),
        // as the drawings write them
        ("34 1/2\"", Some(34.5), Some(34.5)),
        ("83 1/2\"", Some(83.5), Some(83.5)),
        ("14'-10 1/2\"", Some(178.5), Some(178.5)),
        ("1'-0\"", Some(12.0), Some(12.0)),
        ("7'-10\"", Some(94.0), Some(94.0)),
        ("0'-6\"", Some(6.0), Some(6.0)),
        ("4 7/8\"", Some(4.875), Some(4.875)),
        ("9'-0\"", Some(108.0), Some(108.0)),
        ("1/2\"", Some(0.5), Some(0.5)),
        // marks and spacing
        ("4'", Some(48.0), Some(48.0)),
        ("4' 6\"", Some(54.0), Some(54.0)),
        ("4'6\"", Some(54.0), Some(54.0)),
        ("  4'   6  ", Some(54.0), Some(54.0)),
        ("4'-6", Some(54.0), Some(54.0)),
        ("4' 1/2", Some(48.5), Some(48.5)),
        ("4'-1/2\"", Some(48.5), Some(48.5)),
        ("6''", Some(6.0), Some(6.0)),
        ("4' 6''", Some(54.0), Some(54.0)),
        ("3-1/2", Some(3.5), Some(42.0)),
        ("3-1/2\"", Some(3.5), Some(3.5)),
        ("1/2'", Some(6.0), Some(6.0)),
        ("1 1/2'", Some(18.0), Some(18.0)),
        ("6' 14\"", Some(86.0), Some(86.0)),
        ("2.5' 3\"", Some(33.0), Some(33.0)),
        (".5", Some(0.5), Some(6.0)),
        ("8.", Some(8.0), Some(96.0)),
        ("0", Some(0.0), Some(0.0)),
        ("0.125\"", Some(0.125), Some(0.125)),
        // words
        ("9ft", Some(108.0), Some(108.0)),
        ("9 FT", Some(108.0), Some(108.0)),
        ("9 feet", Some(108.0), Some(108.0)),
        ("1 foot", Some(12.0), Some(12.0)),
        ("9 ft 6 in", Some(114.0), Some(114.0)),
        ("9ft6in", Some(114.0), Some(114.0)),
        ("9 ft. 6 in.", Some(114.0), Some(114.0)),
        ("6 inches", Some(6.0), Some(6.0)),
        ("1 inch", Some(1.0), Some(1.0)),
        ("9 ft 6", Some(114.0), Some(114.0)),
        // unicode
        ("4′ 6″", Some(54.0), Some(54.0)),
        ("4′6 1/2″", Some(54.5), Some(54.5)),
        ("4′-6½″", Some(54.5), Some(54.5)),
        ("4’ 6”", Some(54.0), Some(54.0)),
        ("34½\"", Some(34.5), Some(34.5)),
        ("¾", Some(0.75), Some(9.0)),
        ("3⅝", Some(3.625), Some(43.5)),
        ("4′ – 6″", Some(54.0), Some(54.0)),
        ("8\u{a0}6", None, Some(102.0)),
        ("−6", Some(-6.0), Some(-72.0)),
        ("3 5⁄8″", Some(3.625), Some(3.625)),
        ("４", None, None),
        // negative
        ("-6", Some(-6.0), Some(-72.0)),
        ("-4'6", Some(-54.0), Some(-54.0)),
        ("-4'-6 1/2\"", Some(-54.5), Some(-54.5)),
        ("-1/2\"", Some(-0.5), Some(-0.5)),
        ("- 3", Some(-3.0), Some(-36.0)),
        ("48 + -3", Some(45.0), Some(540.0)),
        // feet first only
        ("8-6", None, Some(102.0)),
        ("8 6 1/2", None, Some(102.5)),
        ("8 6\"", None, Some(102.0)),
        ("8 - 6", Some(2.0), Some(102.0)),
        ("10 11", None, Some(131.0)),
        ("8 1/2", Some(8.5), Some(102.0)),
        // sums
        ("4' + 6", Some(54.0), Some(120.0)),
        ("4' + 6\"", Some(54.0), Some(54.0)),
        ("1 + 2 + 3", Some(6.0), Some(72.0)),
        ("36\"+1/2\"", Some(36.5), Some(36.5)),
        // nonsense
        ("", None, None),
        ("   ", None, None),
        ("abc", None, None),
        ("'", None, None),
        ("\"", None, None),
        ("-", None, None),
        ("--4", None, None),
        ("+", None, None),
        ("4 +", None, None),
        ("+ 4", None, None),
        (".", None, None),
        ("1.2.3", None, None),
        ("1/0", None, None),
        ("1/", None, None),
        ("/2", None, None),
        ("1/2/3", None, None),
        ("1.5/2", None, None),
        ("4''6'", None, None),
        ("6\" 4'", None, None),
        ("4' 6' 2", None, None),
        ("4\" 6\"", None, None),
        ("8 6 4", None, None),
        ("4 ' 6 \" 2", None, None),
        ("4 m", None, None),
        ("12 cm", None, None),
        ("ft", None, None),
        ("4 ft in", None, None),
        ("1e3", None, None),
        ("NaN", None, None),
        ("inf", None, None),
        ("4,5", None, None),
        ("4 x 5", None, None),
        ("$4", None, None),
        ("4'6\"x", None, None),
        ("😀", None, None),
        ("4' 1/2 6", None, None),
        ("48 - 1/2", Some(47.5), Some(576.5)),
        // differences: a spaced hyphen that cannot be the one in feet-and-inches
        ("48 - 3", Some(45.0), Some(579.0)),
        ("48 - 3 1/2", Some(44.5), Some(579.5)),
        ("48\" - 3\"", Some(45.0), Some(45.0)),
        ("4'6\" - 3\"", Some(51.0), Some(51.0)),
        ("4' - 6\" - 3\"", Some(51.0), Some(51.0)),
        ("8' 6\" - 3\"", Some(99.0), Some(99.0)),
        ("10' - 2'", Some(96.0), Some(96.0)),
        ("48 - 3 - 2", Some(43.0), Some(555.0)),
        ("48 - -3", Some(51.0), Some(612.0)),
        ("48 + 6 - 3", Some(51.0), Some(651.0)),
        ("48 − 3", Some(45.0), Some(579.0)),
        ("3 - 48", Some(-45.0), Some(84.0)),
        // not differences
        ("48-3", None, Some(579.0)),
        ("48 -3", None, Some(579.0)),
        ("48- 3", None, Some(579.0)),
        ("48 -", None, None),
        ("48 - ", None, None),
        ("48 - x", None, None),
        ("48 - - 3", None, None),
        ("4' - 6 1/2", Some(54.5), Some(54.5)),
        ("3-1/2 - 1/2", Some(3.0), Some(42.5)),
        // marks in odd places
        ("'4", None, None),
        ("\"4", None, None),
        ("4'\"", None, None),
        ("4\"'", None, None),
        ("4' 6' ", None, None),
        ("4 in 6 ft", None, None),
        ("4 ft 6 ft", None, None),
        ("½½", None, Some(6.5)),
        ("1 1/2 1/2", None, Some(18.5)),
        ("1/2 1", None, Some(7.0)),
        ("4′′", Some(4.0), Some(4.0)),
        ("0'", Some(0.0), Some(0.0)),
        ("0' 0\"", Some(0.0), Some(0.0)),
        ("00012", Some(12.0), Some(144.0)),
        ("12\n", Some(12.0), Some(144.0)),
        ("\t12\t", Some(12.0), Some(144.0)),
    ];

    #[test]
    fn parse_table() {
        assert!(CASES.len() >= 60);
        for &(text, as_inches, as_feet) in CASES {
            let got = parse_length(text);
            assert!(
                close(got, as_inches),
                "parse_length({text:?}) = {got:?}, want {as_inches:?}"
            );
            let got = parse_feet_first(text);
            assert!(
                close(got, as_feet),
                "parse_feet_first({text:?}) = {got:?}, want {as_feet:?}"
            );
        }
    }

    #[test]
    fn huge_numbers_do_not_panic_or_give_infinity() {
        let nines = "9".repeat(400);
        assert_eq!(parse_length(&nines), None);
        assert_eq!(parse_feet_first(&format!("{nines}'")), None);
        assert_eq!(parse_length(&format!("1/{nines}")), Some(0.0));
        assert!(parse_length(&"1+".repeat(5000)).is_none());
        // Many differences: refused past a sane count, quickly, without deep recursion.
        assert_eq!(parse_length(&"1 - ".repeat(50_000)), None);
        assert_eq!(parse_length(&format!("{}1", "1 - ".repeat(50_000))), None);
        assert_eq!(
            parse_length(&format!("100{}", " - 1".repeat(16))),
            Some(84.0)
        );
        assert_eq!(parse_length(&format!("100{}", " - 1".repeat(17))), None);
        // Lengths too large to print honestly.
        assert_eq!(inches(1e300, 16), "?");
        assert_eq!(feet_inches(-1e300, 16), "?");
        assert_eq!(inches(f64::MAX, u32::MAX), "?");
        assert_eq!(feet_inches(1e12, 16), "83333333333'-4\"");
        assert_eq!(inches(0.5, u32::MAX), "2147483648/4294967295\"");
    }

    #[test]
    fn pairs() {
        let cases: &[(&str, Option<(f64, f64)>)] = &[
            ("8 x 10", Some((96.0, 120.0))),
            ("8x10", Some((96.0, 120.0))),
            ("8 X 10", Some((96.0, 120.0))),
            ("8\t10", Some((96.0, 120.0))),
            ("8 × 10", Some((96.0, 120.0))),
            ("8 by 10", Some((96.0, 120.0))),
            ("8, 10", Some((96.0, 120.0))),
            ("8 6 x 10", Some((102.0, 120.0))),
            ("8'6 x 10'-11\"", Some((102.0, 131.0))),
            ("8.5 x 102\"", Some((102.0, 102.0))),
            ("8'-0\" x 10'-0\"", Some((96.0, 120.0))),
            ("8′6″ × 10′", Some((102.0, 120.0))),
            ("96 in x 10 ft", Some((96.0, 120.0))),
            ("8", None),
            ("8 x", None),
            ("x 10", None),
            ("8 x 10 x 12", None),
            ("8 x abc", None),
            ("0 x 10", None),
            ("-8 x 10", None),
            ("8 x -10", None),
            ("", None),
            ("x", None),
            ("8 BY 10", Some((96.0, 120.0))),
            ("8ft x 10ft", Some((96.0, 120.0))),
            ("8 feet by 10 feet", Some((96.0, 120.0))),
            ("8 inches x 10 inches", Some((8.0, 10.0))),
            ("8*10", Some((96.0, 120.0))),
            ("8,10", Some((96.0, 120.0))),
            ("  8 x 10  ", Some((96.0, 120.0))),
            ("8 6 x 10 6", Some((102.0, 126.0))),
            ("8-6 x 10-6", Some((102.0, 126.0))),
            ("1/2 x 10", Some((6.0, 120.0))),
            ("8 + 2 x 10", Some((120.0, 120.0))),
            ("8\t\t10", None),
            ("8 10", None),
            ("8 x 0", None),
            ("8 x 0'-0\"", None),
            ("NaN x 10", None),
            ("8 x x 10", None),
            ("by", None),
        ];
        for &(text, want) in cases {
            let got = parse_pair(text);
            let same = match (got, want) {
                (Some(g), Some(w)) => (g.0 - w.0).abs() < 1e-9 && (g.1 - w.1).abs() < 1e-9,
                (None, None) => true,
                _ => false,
            };
            assert!(same, "parse_pair({text:?}) = {got:?}, want {want:?}");
        }
    }

    #[test]
    fn inches_table() {
        let cases: &[(f64, u32, &str)] = &[
            (34.5, 16, "34 1/2\""),
            (108.0, 16, "108\""),
            (0.0, 16, "0\""),
            (0.5, 16, "1/2\""),
            (4.875, 16, "4 7/8\""),
            (3.625, 16, "3 5/8\""),
            (83.5, 2, "83 1/2\""),
            (0.0625, 16, "1/16\""),
            (0.03, 16, "0\""),
            (0.04, 16, "1/16\""),
            (11.99, 16, "12\""),
            (2.25, 16, "2 1/4\""),
            (2.75, 4, "2 3/4\""),
            (2.3, 1, "2\""),
            (2.3, 0, "2\""),
            (1.0 / 3.0, 3, "1/3\""),
            (5.2, 10, "5 1/5\""),
            (-34.5, 16, "-34 1/2\""),
            (-0.5, 16, "-1/2\""),
            (-0.01, 16, "0\""),
            (-0.0, 16, "0\""),
            (33.0 / 32.0, 32, "1 1/32\""),
            (f64::NAN, 16, "?"),
            (f64::INFINITY, 16, "?"),
        ];
        for &(v, fraction, want) in cases {
            assert_eq!(inches(v, fraction), want, "inches({v}, {fraction})");
        }
    }

    #[test]
    fn feet_inches_table() {
        let cases: &[(f64, u32, &str)] = &[
            (54.5, 16, "4'-6 1/2\""),
            (96.0, 16, "8'-0\""),
            (120.0, 16, "10'-0\""),
            (12.0, 16, "1'-0\""),
            (178.5, 16, "14'-10 1/2\""),
            (94.0, 16, "7'-10\""),
            (131.0, 16, "10'-11\""),
            (6.0, 16, "6\""),
            (0.5, 16, "1/2\""),
            (0.0, 16, "0\""),
            (12.5, 16, "1'-0 1/2\""),
            (11.99, 16, "1'-0\""),
            (48.0625, 16, "4'-0 1/16\""),
            (23.999, 16, "2'-0\""),
            (59.97, 16, "5'-0\""),
            (-54.5, 16, "-4'-6 1/2\""),
            (-6.0, 16, "-6\""),
            (-0.001, 16, "0\""),
            (54.5, 0, "4'-7\""),
            (f64::NAN, 16, "?"),
            (f64::NEG_INFINITY, 16, "?"),
        ];
        for &(v, fraction, want) in cases {
            assert_eq!(
                feet_inches(v, fraction),
                want,
                "feet_inches({v}, {fraction})"
            );
        }
    }

    #[test]
    fn never_a_decimal_and_always_reduced() {
        for i in -2000..2000 {
            let v = f64::from(i) * 0.0371;
            for fraction in [1, 2, 4, 8, 16, 32, 64] {
                for s in [inches(v, fraction), feet_inches(v, fraction)] {
                    assert!(!s.contains('.'), "{s}");
                    if let Some(slash) = s.find('/') {
                        let num: u64 = s[..slash]
                            .rsplit([' ', '-'])
                            .next()
                            .unwrap()
                            .parse()
                            .unwrap();
                        let den: u64 = s[slash + 1..].trim_end_matches('"').parse().unwrap();
                        assert_eq!(gcd(num, den), 1, "{s}");
                        assert!(num < den, "{s}");
                    }
                }
            }
        }
    }

    #[test]
    fn round_trips() {
        // Every sixteenth from -30' to 30', and some lengths off the sixteenth.
        let mut values: Vec<f64> = (-5760..=5760).map(|i| f64::from(i) / 16.0).collect();
        values.extend((0..500).map(|i| f64::from(i) * 0.7319 - 100.0));
        for v in values {
            let rounded = (v * 16.0).round() / 16.0;
            for text in [inches(v, 16), feet_inches(v, 16)] {
                for got in [parse_length(&text), parse_feet_first(&text)] {
                    assert!(close(got, Some(rounded)), "{v} → {text} → {got:?}");
                }
            }
            // What is printed, read and printed again, is the same text.
            let text = feet_inches(v, 16);
            assert_eq!(feet_inches(parse_length(&text).unwrap(), 16), text);
        }
    }

    #[test]
    fn pair_round_trips_through_the_pill() {
        for (w, d) in [(96.0, 120.0), (102.5, 131.0), (6.0, 0.5), (178.5, 94.0)] {
            let text = format!("{} x {}", feet_inches(w, 16), feet_inches(d, 16));
            assert_eq!(parse_pair(&text), Some((w, d)), "{text}");
        }
    }

    #[test]
    fn scales() {
        let cases: &[(f64, &str)] = &[
            (24.0, "1/2\" = 1'-0\""),
            (32.0, "3/8\" = 1'-0\""),
            (1.0, "FULL SIZE"),
            (48.0, "1/4\" = 1'-0\""),
            (96.0, "1/8\" = 1'-0\""),
            (192.0, "1/16\" = 1'-0\""),
            (64.0, "3/16\" = 1'-0\""),
            (16.0, "3/4\" = 1'-0\""),
            (12.0, "1\" = 1'-0\""),
            (8.0, "1 1/2\" = 1'-0\""),
            (4.0, "3\" = 1'-0\""),
            (2.0, "6\" = 1'-0\""),
            (10.0, "1 : 10"),
            (50.0, "1 : 50"),
            (100.0, "1 : 100"),
            (2.5, "1 : 2.5"),
            (0.5, "2 : 1"),
            (0.3, "3.333 : 1"),
            (0.0003, "3333.333 : 1"),
            (0.0, "NTS"),
            (-24.0, "NTS"),
            (f64::NAN, "NTS"),
            (f64::INFINITY, "NTS"),
            // out of arithmetic, not typed
            (12.0 / 0.375, "3/8\" = 1'-0\""),
            (12.0 / (3.0 / 16.0), "3/16\" = 1'-0\""),
            (12.0 / 1.5, "1 1/2\" = 1'-0\""),
            (24.0 * (1.0 + 1e-9), "1/2\" = 1'-0\""),
            (1.0 + 1e-9, "FULL SIZE"),
            (0.1 + 0.2 + 0.7, "FULL SIZE"),
            (24.01, "1 : 24.01"),
            (384.0, "1/32\" = 1'-0\""),
            (385.0, "1 : 385"),
            (1e12, "1 : 1000000000000"),
        ];
        for &(scale, want) in cases {
            assert_eq!(scale_name(scale), want, "scale_name({scale})");
        }
    }
}
