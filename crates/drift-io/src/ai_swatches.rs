//! Hatches as Illustrator's pattern swatches, both ways: a hatch goes out as one path filled
//! with a swatch named after its pattern, and such a path comes back as that hatch.
//!
//! How Illustrator 2026 writes them, measured from files it saved (a tile of its own, scaled,
//! turned, moved with its object and without, with the rulers and the artboard moved), as
//! version 8 and as its current form alike:
//!
//! ```text
//! %AI3_BeginPattern: (ANSI31)
//! (ANSI31) llx lly urx ury [        the tile: its artwork is cut off at this box
//! %AI3_Tile
//! (0 O 0 R 0 0 0 XA) @              colours,
//! (0 0 m 9 9 L S) &                 and what is drawn in them, as often as needed
//! ] E
//! %AI3_EndPattern
//! %AI5_BeginPalette
//! 0 0 Pb                            its place in the Swatches panel
//! (ANSI31) 0 0 1 1 0 0 0 0 0 [1 0 0 1 0 0] p
//! (ANSI31)
//! Pc
//! PB
//! %AI5_EndPalette
//!
//! (ANSI31) 0 0 1 1 0 0 0 0 0 [a b c d tx ty] p
//! ```
//!
//! (The current form has the tile's artwork as `%_` comment lines instead of strings, after
//! the box and without its `[`.) A point of the tile is painted at `[a b c d] · (point −
//! (llx, lly)) + (tx, ty)`, in the file's own coordinates, and again a tile's width and height
//! on. Whatever is done to a pattern in Illustrator goes into the matrix: the numbers before it
//! (offset, scale, angle, reflection, shear) stay `0 0 1 1 0 0 0 0 0`. An offset may be some
//! tiles away from where it was. The matrix is all zeros only in a file made by a script that
//! left it so.
//!
//! A tile is written at the hatch's own size and weight, from (0, 0), so that the swatch is
//! right wherever else it is used; the matrix has the hatch's angle and origin. Two hatches of
//! one pattern at different sizes, weights or colours are two swatches (`ANSI31`, `ANSI31
//! (2)`). A hatch's size is read back from how large its tile is beside Drift's own of that
//! name; a swatch of another shape isn't Drift's, whatever it is called.

use std::fmt::Write as _;

use drift_core::{DVec2, Rgb};
use drift_draft::page::Pen;
use drift_draft::{Pattern, Placement, swatch};

use crate::ai::{FAR, arc_cubics, cmyk, gray, num, rgb, rgb_of, string, string_at, text_of};

/// The largest tile written, in points: half an artboard across.
const LARGEST: f64 = 4320.0;

/// How much of a definition is looked through for its first line.
const LOOKED_AT: usize = 1 << 16;

/// How far, as a part of it, a tile may be from the size it should be.
const ALIKE: f64 = 2e-3;

/// A hatch's origin is kept as the file has it up to this many tiles away.
const FAR_TILES: f64 = 100.0;

// ---------------------------------------------------------------------------------------
// Writing.

/// A swatch written into the file.
struct Made {
    pattern: Pattern,
    scale: f64,
    width: f64,
    color: Rgb,
    name: String,
    /// Its tile, in points.
    size: DVec2,
}

/// The swatches a file has so far.
#[derive(Default)]
pub(crate) struct Swatches {
    made: Vec<Made>,
    /// Their definitions.
    setup: String,
}

impl Swatches {
    /// The swatch of `pattern` at `scale` drawn with `pen`, `pt` points to a millimetre: its
    /// name and the size of its tile in points. `None` when it can't be one tile.
    pub(crate) fn of(
        &mut self,
        pattern: &Pattern,
        scale: f64,
        pen: &Pen,
        pt: f64,
    ) -> Option<(&str, DVec2)> {
        let width = pen.width.max(crate::ai::THINNEST);
        let made = self.made.iter().position(|m| {
            m.color == pen.color
                && m.width == width
                && (m.scale - scale).abs() <= 1e-9 * scale.abs()
                && m.pattern == *pattern
        });
        let k = match made {
            Some(k) => k,
            None => {
                self.make(pattern, scale, width, pen.color, pt)?;
                self.made.len() - 1
            }
        };
        self.made.get(k).map(|m| (m.name.as_str(), m.size))
    }

    /// What the file's setup says of them: what each is, and that they are in the Swatches
    /// panel (one that isn't listed fills all the same, but can't be found there).
    pub(crate) fn setup(&self) -> String {
        if self.made.is_empty() {
            return String::new();
        }
        let mut out = format!("{}%AI5_BeginPalette\n0 0 Pb\n", self.setup);
        for m in &self.made {
            let listed = painted(&m.name, m.size, 0.0, DVec2::ZERO);
            let _ = writeln!(out, "{listed}\n{}\nPc", string(&m.name));
        }
        out.push_str("PB\n%AI5_EndPalette\n");
        out
    }

    fn make(
        &mut self,
        pattern: &Pattern,
        scale: f64,
        width: f64,
        color: Rgb,
        pt: f64,
    ) -> Option<()> {
        if !(scale.is_finite() && scale > 0.0) {
            return None;
        }
        let k = scale * pt;
        let size = swatch::tile_size(pattern)? * k;
        if !(size.min_element() > 0.0 && size.max_element() <= LARGEST) {
            return None;
        }
        // (Past the edges by a line's width, so that lines cut there have no notch.)
        let (_, drawn) = swatch::tile(pattern, width / scale)?;
        // A pattern of Drift's own name that isn't as Drift draws it (mirrored in a copy of a
        // block, say) would come back wrong.
        let named = drift_draft::find(&pattern.name)
            .is_none_or(|own| own.lines == pattern.lines && own.tile == pattern.tile);
        let base = if named {
            pattern.name.clone()
        } else {
            format!("{} (other)", pattern.name)
        };
        let mut name = base.clone();
        let mut n = 2;
        while self.made.iter().any(|m| m.name == name) {
            name = format!("{base} ({n})");
            n += 1;
        }
        let mut art = String::new();
        let at = |p: DVec2| format!("{} {}", place(p.x * k), place(p.y * k));
        for [a, b] in &drawn.segments {
            let _ = writeln!(art, "{} m\n{} L\nS", at(*a), at(*b));
        }
        for arc in &drawn.arcs {
            let (u, v) = (DVec2::X * arc.radius, DVec2::Y * arc.radius);
            let start = arc.center + DVec2::from_angle(arc.start) * arc.radius;
            let _ = writeln!(art, "{} m", at(start));
            for [c1, c2, p] in arc_cubics(arc.center, u, v, arc.start, arc.sweep) {
                let _ = writeln!(art, "{} {} {} C", at(c1), at(c2), at(p));
            }
            art.push_str(if arc.is_circle() { "s\n" } else { "S\n" });
        }
        let id = string(&name);
        let _ = writeln!(
            self.setup,
            "%AI3_BeginPattern: {id}\n{id} 0 0 {} {} [\n%AI3_Tile\n(0 O 0 R {} XA) @\n(\n\
             1 J 1 j {} w 10 M []0 d\n{art}) &\n] E\n%AI3_EndPattern",
            place(size.x),
            place(size.y),
            rgb(color),
            num(width * pt),
        );
        self.made.push(Made {
            pattern: pattern.clone(),
            scale,
            width,
            color,
            name,
            size,
        });
        Some(())
    }
}

/// A number to a millionth of a point.
fn place(v: f64) -> String {
    let s = format!("{v:.6}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.to_owned() }
}

/// What fills a path with the swatch `name`, whose tile is `size` points, turned by `angle`
/// degrees about its corner at `origin` (points).
pub(crate) fn painted(name: &str, size: DVec2, angle: f64, origin: DVec2) -> String {
    let along = DVec2::from_angle(angle.to_radians());
    let up = along.perp();
    // One a long way off is brought within the canvas, by whole tiles.
    let origin = if origin.length() > 16383.0 {
        let tiles = DVec2::new(origin.dot(along) / size.x, origin.dot(up) / size.y).round();
        origin - along * (tiles.x * size.x) - up * (tiles.y * size.y)
    } else {
        origin
    };
    let turn = [along.x, along.y, up.x, up.y].map(|v| {
        let v = format!("{v:.12}");
        let v = v.trim_end_matches('0').trim_end_matches('.');
        if v == "-0" {
            "0".to_owned()
        } else {
            v.to_owned()
        }
    });
    format!(
        "{} 0 0 1 1 0 0 0 0 0 [{} {} {}] p",
        string(name),
        turn.join(" "),
        place(origin.x),
        place(origin.y)
    )
}

// ---------------------------------------------------------------------------------------
// Reading.

/// The pattern swatch an area is filled with.
#[derive(Clone, Debug, PartialEq)]
pub struct Swatch {
    pub name: String,
    /// Its tile's width and height, before `turn`.
    pub tile: DVec2,
    /// What scales and turns it: `x` goes to the first, `y` to the second.
    pub turn: [DVec2; 2],
    /// Where the tile's lower-left corner is.
    pub at: DVec2,
    /// The colour and the width (before `turn`) of the first line in it.
    pub ink: Option<Rgb>,
    pub width: Option<f64>,
}

impl Swatch {
    /// The swatch in a drawing `k` times the size (its lines as wide).
    pub(crate) fn scale_by(&mut self, k: f64) {
        self.tile *= k;
        self.at *= k;
        self.width = self.width.map(|w| w * k);
    }

    /// How much it is scaled by, if it is only scaled and turned: Drift's hatches aren't
    /// mirrored, sheared or stretched.
    fn scaled(&self) -> Option<f64> {
        let [x, y] = self.turn;
        let k = x.length();
        (k > 0.0 && k.is_finite() && (x.perp() - y).length() <= ALIKE * k).then_some(k)
    }

    /// How wide the lines it draws are.
    pub(crate) fn line_width(&self) -> Option<f64> {
        Some(self.width? * self.scaled()?)
    }

    /// The hatch it is about `near`: the pattern of its name among those `find` knows, and
    /// where that lies. `None` when there is none, or the swatch isn't that pattern's tile as
    /// [`swatch::tile`] has it.
    pub(crate) fn hatch<'a>(
        &self,
        near: DVec2,
        find: impl Fn(&str) -> Option<&'a Pattern>,
    ) -> Option<(&'a Pattern, Placement)> {
        let k = self.scaled()?;
        // (`ANSI31 (2)` is another swatch of ANSI31.)
        let numbered = || {
            let (base, n) = self.name.strip_suffix(')')?.rsplit_once(" (")?;
            n.bytes().all(|b| b.is_ascii_digit()).then(|| find(base))?
        };
        let pattern = find(&self.name).or_else(numbered)?;
        let own = swatch::tile_size(pattern)?;
        let (across, up) = (self.tile.x / own.x, self.tile.y / own.y);
        let scale = across * k;
        if !(across > 0.0 && (across - up).abs() <= ALIKE * across && scale.is_finite()) {
            return None;
        }
        // The file gives sizes to four places and turns to six: a scale of 1 isn't 0.999998.
        let digits = 10f64.powf(4.0 - scale.log10().floor());
        let [x, y] = self.turn;
        // Illustrator leaves a pattern it has turned or scaled any number of tiles away, and
        // what its tile is rounded by adds up over them: from the nearest, if it is far.
        let (across, up) = (x * self.tile.x, y * self.tile.y);
        let away = near - self.at;
        let tiles = DVec2::new(
            away.dot(across) / across.length_squared(),
            away.dot(up) / up.length_squared(),
        )
        .round();
        let at = if tiles.abs().max_element() > FAR_TILES {
            self.at + across * tiles.x + up * tiles.y
        } else {
            self.at
        };
        let angle = x.y.atan2(x.x).to_degrees();
        Some((
            pattern,
            Placement {
                scale: nearest(scale, digits, 1e-5 * scale),
                angle: nearest(angle, 1e3, 2e-4).rem_euclid(360.0),
                origin: DVec2::new(nearest(at.x, 1e3, 1e-4), nearest(at.y, 1e3, 1e-4)),
            },
        ))
    }
}

/// `v` rounded to one part in `parts` of a unit, if that is no further than `within`.
fn nearest(v: f64, parts: f64, within: f64) -> f64 {
    let r = (v * parts).round() / parts;
    if (r - v).abs() <= within { r + 0.0 } else { v }
}

/// What the file's setup says of a swatch: the box of its tile, and the colour and width of the
/// first line in it.
#[derive(Clone, Debug, Default)]
pub(crate) struct Definition {
    corner: DVec2,
    size: DVec2,
    ink: Option<Rgb>,
    width: Option<f64>,
}

/// The definition after a `%AI3_BeginPattern` line, and the name it is under.
pub(crate) fn definition(bytes: &[u8]) -> Option<(String, Definition)> {
    // (A name that never ends isn't followed through the file.)
    let bytes = bytes.get(..bytes.len().min(LOOKED_AT))?;
    let from = bytes.iter().position(|b| !b.is_ascii_whitespace())?;
    if bytes.get(from) != Some(&b'(') {
        return None;
    }
    let (name, end) = string_at(bytes, from + 1);
    let rest = String::from_utf8_lossy(bytes.get(end..)?);
    let mut words = rest.split_ascii_whitespace();
    let mut corner = [0.0; 4];
    for v in &mut corner {
        *v = words.next()?.parse().ok().filter(|v: &f64| v.is_finite())?;
    }
    let [x0, y0, x1, y1] = corner;
    let mut d = Definition {
        corner: DVec2::new(x0, y0),
        size: DVec2::new(x1 - x0, y1 - y0),
        ..Default::default()
    };
    let (mut ink, mut width) = (None, None);
    let mut nums: Vec<f64> = Vec::new();
    for word in words {
        if word.starts_with("%AI3_EndPattern") {
            break;
        }
        let word = word.strip_prefix("%_").unwrap_or(word);
        let word = word.trim_matches(|c| c == '(' || c == ')');
        if let Ok(n) = word.parse::<f64>() {
            nums.push(n);
            continue;
        }
        let last = |n: usize| nums.len().checked_sub(n).and_then(|k| nums.get(k..));
        match word {
            "XA" => ink = last(3).map(rgb_of).or(ink),
            "K" => ink = last(4).map(cmyk).or(ink),
            "G" => ink = last(1).and_then(|v| v.first()).map(|g| gray(*g)).or(ink),
            "w" => width = last(1).and_then(|v| v.first()).copied().or(width),
            "S" | "s" | "B" | "b" => {
                (d.ink, d.width) = (ink, width);
                break;
            }
            _ => {}
        }
        nums.clear();
    }
    Some((text_of(&name), d))
}

impl Definition {
    /// This swatch under `name`, as the matrix of a `p` puts it (all in points). `None` for one
    /// with nothing in its matrix, or its tile.
    pub(crate) fn placed(&self, name: String, matrix: &[f64]) -> Option<Swatch> {
        let &[a, b, c, d, tx, ty] = matrix else {
            return None;
        };
        let (x, y) = (DVec2::new(a, b), DVec2::new(c, d));
        let at = DVec2::new(tx, ty) - x * self.corner.x - y * self.corner.y;
        // (No tile is a thousandth of a point across, nor larger than anything can be drawn.)
        let real = |v: f64| (1e-3..=FAR).contains(&v);
        let sound = real(self.size.x)
            && real(self.size.y)
            && real(self.size.x * x.length())
            && real(self.size.y * y.length())
            && x.perp_dot(y).abs() > 1e-12
            && at.abs().max_element() <= FAR;
        sound.then_some(Swatch {
            name,
            tile: self.size,
            turn: [x, y],
            at,
            ink: self.ink,
            width: self.width,
        })
    }
}
