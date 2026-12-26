//! Hatch patterns in AutoCAD `.pat` format, and the built-in library.
//!
//! A pattern is a set of line families. Each family line reads
//! `angle, x-origin, y-origin, delta-x, delta-y [, dash, ...]`: lines at `angle` (degrees)
//! through the origin, each next line shifted by `delta-x` along the line and `delta-y`
//! across it (counter-clockwise of the line's direction). Dashes are lengths along the line:
//! positive draws, negative skips, zero is a dot. Sizes are millimetres unless the file says
//! `;%UNITS=INCH`. A `;%TYPE=MODEL` line marks a model pattern (real-world size), as Revit
//! writes them.
//!
//! Drift adds a second kind, for what straight lines can't draw (round tile, scallops): a
//! *tile*, a cell of lines, arcs and circles repeated along two vectors. It is written in
//! comment lines, so other programs still read the file (and see only the line families):
//!
//! ```text
//! *PENNY, Penny round tile
//! ;%TYPE=MODEL
//! ;%TILE=21,0, 10.5,18.1865
//! ;%CIRCLE=0,0, 9.5
//! ;%ARC=0,0, 9.5, 0,180
//! ;%LINE=0,0, 21,0
//! ```
//!
//! `TILE` is the two repeat vectors, `CIRCLE` a centre and radius, `ARC` a centre, radius,
//! start and sweep (degrees counter-clockwise), `LINE` its two ends.

use std::sync::OnceLock;

use drift_core::{Bounds, DVec2};

#[derive(Clone, Debug, PartialEq)]
pub struct PatLine {
    /// Degrees counter-clockwise.
    pub angle: f64,
    pub origin: DVec2,
    /// Shift from one line to the next: `x` along the line, `y` across it.
    pub delta: DVec2,
    pub dashes: Vec<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pattern {
    pub name: String,
    pub description: String,
    /// The section of the library it is listed under (ANSI, Finishes, ...). None for a
    /// pattern of the drawing's own.
    pub group: String,
    /// A model pattern has real-world size; otherwise it keeps its size on paper.
    pub model: bool,
    pub lines: Vec<PatLine>,
    /// Shapes repeated cell by cell, drawn with the line families (if any).
    pub tile: Option<Tile>,
}

/// One piece of a [`Tile`], in the tile's own coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TileShape {
    Line {
        a: DVec2,
        b: DVec2,
    },
    /// From `start` over `sweep`, in degrees counter-clockwise (negative: clockwise). A sweep
    /// of 360 is a whole circle.
    Arc {
        center: DVec2,
        radius: f64,
        start: f64,
        sweep: f64,
    },
}

/// A cell of shapes repeated at every `i·a + j·b`.
#[derive(Clone, Debug, PartialEq)]
pub struct Tile {
    pub a: DVec2,
    pub b: DVec2,
    pub shapes: Vec<TileShape>,
}

impl Tile {
    /// The distance between neighbouring rows of cells, along the shorter way.
    fn pitch(&self) -> f64 {
        let longest = self.a.length().max(self.b.length());
        if longest > 0.0 {
            self.a.perp_dot(self.b).abs() / longest
        } else {
            f64::INFINITY
        }
    }

    /// Mirrored across the x axis.
    pub fn mirror_y(&mut self) {
        let flip = |p: &mut DVec2| p.y = -p.y;
        flip(&mut self.a);
        flip(&mut self.b);
        for s in &mut self.shapes {
            match s {
                TileShape::Line { a, b } => {
                    flip(a);
                    flip(b);
                }
                TileShape::Arc {
                    center,
                    start,
                    sweep,
                    ..
                } => {
                    flip(center);
                    *start = -*start;
                    *sweep = -*sweep;
                }
            }
        }
    }
}

impl Pattern {
    /// The closest spacing between lines of any family or rows of tiles, at scale 1 (the
    /// density limit).
    pub fn min_spacing(&self) -> f64 {
        self.lines
            .iter()
            .map(|l| l.delta.y.abs())
            .chain(self.tile.iter().map(Tile::pitch))
            .filter(|d| *d > 0.0)
            .fold(f64::INFINITY, f64::min)
    }

    /// The widest spacing between lines of a family or cells of tiles, at scale 1: how big a piece
    /// shows what it is.
    pub fn max_spacing(&self) -> f64 {
        let tile = self.tile.iter().flat_map(|t| [t.a.length(), t.b.length()]);
        let lines = self.lines.iter().map(|l| l.delta.y.abs());
        lines.chain(tile).fold(0.0, f64::max)
    }

    /// The section of the library it is in (`Finishes` of `Finishes/Tile`).
    pub fn section(&self) -> &str {
        self.group.split('/').next().unwrap_or("")
    }

    /// The part of its section it is in (`Tile` of `Finishes/Tile`), if the section has parts.
    pub fn subsection(&self) -> &str {
        self.group.split_once('/').map_or("", |(_, part)| part)
    }

    fn is_empty(&self) -> bool {
        self.lines.is_empty() && self.tile.as_ref().is_none_or(|t| t.shapes.is_empty())
    }
}

/// A `;%TILE=`, `;%LINE=`, `;%ARC=` or `;%CIRCLE=` line (`c` is upper case, without spaces)
/// read into `pattern`. Ok(false): not one of them.
fn parse_tile_line(c: &str, units: f64, pattern: Option<&mut Pattern>) -> Result<bool, String> {
    let Some((key, rest)) = c.split_once('=') else {
        return Ok(false);
    };
    let count = match key {
        "%TILE" | "%LINE" => 4,
        "%ARC" => 5,
        "%CIRCLE" => 3,
        _ => return Ok(false),
    };
    // (After a second `;` is a note.)
    let values: Vec<f64> = rest
        .split(';')
        .next()
        .unwrap_or("")
        .split(',')
        .map(|v| v.parse::<f64>().map_err(|e| format!("{key}: {e}")))
        .collect::<Result<_, _>>()?;
    if values.len() != count || values.iter().any(|v| !v.is_finite()) {
        return Err(format!("{key}: expected {count} numbers"));
    }
    let Some(pattern) = pattern else {
        return Err(format!("{key} before a *NAME header"));
    };
    let at = |i: usize| DVec2::new(values[i], values[i + 1]) * units;
    if key == "%TILE" {
        let (a, b) = (at(0), at(2));
        if a.perp_dot(b).abs() <= drift_core::tolerance::NONE {
            return Err("%TILE: the two repeat vectors must not be parallel".into());
        }
        pattern.tile = Some(Tile {
            a,
            b,
            shapes: Vec::new(),
        });
        return Ok(true);
    }
    let Some(tile) = &mut pattern.tile else {
        return Err(format!("{key} needs a ;%TILE line first"));
    };
    tile.shapes.push(if key == "%LINE" {
        TileShape::Line { a: at(0), b: at(2) }
    } else {
        let radius = values[2] * units;
        if radius <= 0.0 {
            return Err(format!("{key}: the radius must be more than 0"));
        }
        let (start, sweep) = if key == "%ARC" {
            (values[3], values[4].clamp(-360.0, 360.0))
        } else {
            (0.0, 360.0)
        };
        TileShape::Arc {
            center: at(0),
            radius,
            start,
            sweep,
        }
    });
    Ok(true)
}

/// Parse the patterns in a `.pat` file.
pub fn parse_pat(text: &str) -> Result<Vec<Pattern>, String> {
    let mut patterns: Vec<Pattern> = Vec::new();
    let mut units = 1.0;
    // What the next pattern is, if a line before its header said; and whether each
    // pattern's file said what it is.
    let mut model: Option<bool> = None;
    let mut said: Vec<bool> = Vec::new();
    let mut group = String::new();
    for (n, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(comment) = line.strip_prefix(';') {
            let c = comment.trim().to_ascii_uppercase().replace(' ', "");
            if c.starts_with("%GROUP=") {
                // (As written, not in capitals.)
                group = comment
                    .split_once('=')
                    .map_or("", |(_, g)| g.trim())
                    .to_owned();
            } else if c.starts_with("%UNITS=INCH") {
                units = drift_core::units::MM_PER_INCH;
            } else if c.starts_with("%UNITS=MM") {
                units = 1.0;
            } else if c.starts_with("%TYPE=MODEL") {
                // After a header (as Revit writes it) it applies to that pattern; before
                // one, to the next.
                match patterns.last_mut().filter(|p| p.is_empty()) {
                    Some(p) => {
                        p.model = true;
                        said.pop();
                        said.push(true);
                    }
                    None => model = Some(true),
                }
            } else if c.starts_with("%TYPE=DRAFTING") {
                match patterns.last_mut().filter(|p| p.is_empty()) {
                    Some(p) => {
                        p.model = false;
                        said.pop();
                        said.push(true);
                    }
                    None => model = Some(false),
                }
            } else {
                parse_tile_line(&c, units, patterns.last_mut())
                    .map_err(|e| format!("line {}: {e}", n + 1))?;
            }
            continue;
        }
        if let Some(header) = line.strip_prefix('*') {
            let (name, description) = match header.split_once(',') {
                Some((n, d)) => (n.trim(), d.trim()),
                None => (header.trim(), ""),
            };
            if name.is_empty() {
                return Err(format!("line {}: a pattern needs a name", n + 1));
            }
            patterns.push(Pattern {
                name: name.to_owned(),
                description: description.to_owned(),
                group: group.clone(),
                model: model == Some(true),
                lines: Vec::new(),
                tile: None,
            });
            said.push(model.take().is_some());
            continue;
        }
        let Some(pattern) = patterns.last_mut() else {
            return Err(format!(
                "line {}: pattern lines before a *NAME header",
                n + 1
            ));
        };
        // Trailing comments after the numbers.
        let numbers = line.split(';').next().unwrap_or("");
        let values: Result<Vec<f64>, _> = numbers
            .split(',')
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(str::parse::<f64>)
            .collect();
        let values = values.map_err(|e| format!("line {}: {e}", n + 1))?;
        if values.len() < 5 {
            return Err(format!(
                "line {}: expected angle, x, y, delta-x, delta-y",
                n + 1
            ));
        }
        if values.iter().any(|v| !v.is_finite()) {
            return Err(format!("line {}: not a number", n + 1));
        }
        pattern.lines.push(PatLine {
            angle: values[0],
            origin: DVec2::new(values[1], values[2]) * units,
            delta: DVec2::new(values[3], values[4]) * units,
            dashes: values[5..].iter().map(|d| d * units).collect(),
        });
    }
    // Tiles are things with a size (tile, shingles): real size unless the file says paper.
    for (p, said) in patterns.iter_mut().zip(said) {
        if !said && p.tile.is_some() {
            p.model = true;
        }
    }
    patterns.retain(|p| !p.is_empty());
    Ok(patterns)
}

/// The built-in drafting patterns written out by hand (millimetres on paper): ANSI31–38, the
/// ISO line patterns and materials in section.
const DRAFTING: &str = "\
;%GROUP=ANSI
*ANSI31, Iron, brick, stone masonry
45, 0,0, 0,3.175
*ANSI32, Steel
45, 0,0, 0,9.525
45, 4.49013,0, 0,9.525
*ANSI33, Bronze, brass, copper
45, 0,0, 0,6.35
45, 4.49013,0, 0,6.35, 3.175,-1.5875
*ANSI34, Plastic, rubber
45, 0,0, 0,19.05
45, 4.49013,0, 0,19.05
45, 8.98026,0, 0,19.05
45, 13.4704,0, 0,19.05
*ANSI35, Fire brick, refractory
45, 0,0, 0,6.35
45, 4.49013,0, 0,6.35, 7.9375,-1.5875,0,-1.5875
*ANSI36, Marble, slate, glass
45, 0,0, 5.55625,3.175, 7.9375,-1.5875,0,-1.5875
*ANSI37, Lead, zinc, magnesium, insulation
45, 0,0, 0,3.175
135, 0,0, 0,3.175
*ANSI38, Aluminium
45, 0,0, 0,3.175
135, 0,0, 6.35,3.175, 7.9375,-4.7625
;%GROUP=ISO
*ISO-SECTION, General section lining (45°, 3 mm)
45, 0,0, 0,3
*ISO02W100, Dashed line
0, 0,0, 0,5, 12,-3
*ISO03W100, Dashed spaced line
0, 0,0, 0,5, 12,-18
*ISO04W100, Long-dashed dotted line
0, 0,0, 0,5, 24,-3,0.5,-3
*ISO05W100, Long-dashed double-dotted line
0, 0,0, 0,5, 24,-3,0.5,-3,0.5,-3
*ISO06W100, Long-dashed triple-dotted line
0, 0,0, 0,5, 24,-3,0.5,-3,0.5,-3,0.5,-3
*ISO07W100, Dotted line
0, 0,0, 0,5, 0.5,-3
*ISO08W100, Long-dashed short-dashed line
0, 0,0, 0,5, 24,-3,6,-3
*ISO09W100, Long-dashed double-short-dashed line
0, 0,0, 0,5, 24,-3,6,-3,6,-3
*ISO10W100, Dashed dotted line
0, 0,0, 0,5, 12,-3,0.5,-3
*ISO11W100, Double-dashed dotted line
0, 0,0, 0,5, 12,-3,12,-3,0.5,-3
*ISO12W100, Dashed double-dotted line
0, 0,0, 0,5, 12,-3,0.5,-3,0.5,-3
*ISO13W100, Double-dashed double-dotted line
0, 0,0, 0,5, 12,-3,12,-3,0.5,-3,0.5,-3
*ISO14W100, Dashed triple-dotted line
0, 0,0, 0,5, 12,-3,0.5,-3,0.5,-3,0.5,-3
*ISO15W100, Double-dashed triple-dotted line
0, 0,0, 0,5, 12,-3,12,-3,0.5,-3,0.5,-3,0.5,-3
;%GROUP=Materials
*CONCRETE, Concrete
50, 0,0, 4.12,-5.89, 0.76,-7.63
355, 0,0, -2.28,5.5, 0.6,-6.5
100.45, 0.6,-0.04, 4.27,-6.3, 0.63,-8.48
46.18, 0,2, 6.2,-8.9, 0,-12
96.64, 0.88,1.33, 2.0,-5.2, 0,-9
*CONCRETE-LT, Lightweight concrete
;%TYPE=DRAFTING
0, 0,0, 2.1,2.9, 0,-4.6
0, 1.3,1.1, 1.7,3.3, 0,-5.3
;%TILE=17,0, 6,13
;%CIRCLE=3,3, 1.1
;%CIRCLE=10,7.5, 0.8
;%CIRCLE=14,2, 0.6
*EARTH, Earth, soil
0, 0,0, 6.35,6.35, 6.35,-6.35
0, 0,2.38125, 6.35,6.35, 6.35,-6.35
0, 0,4.7625, 6.35,6.35, 6.35,-6.35
90, 0.79375,5.55625, 6.35,6.35, 6.35,-6.35
90, 3.175,5.55625, 6.35,6.35, 6.35,-6.35
90, 5.55625,5.55625, 6.35,6.35, 6.35,-6.35
*SAND, Sand
0, 0,0, 2.1,2.9, 0,-4.6
0, 1.3,1.1, 1.7,3.3, 0,-5.3
0, 0.6,2.2, 2.8,2.5, 0,-3.9
*GRAVEL, Gravel, crushed stone
;%TYPE=DRAFTING
;%TILE=14,0, 0,12
;%CIRCLE=2.2,2.5, 1.6
;%CIRCLE=7.1,1.7, 1.1
;%CIRCLE=11.3,3.4, 1.9
;%CIRCLE=4.6,6.4, 1.3
;%CIRCLE=8.6,7.2, 2.1
;%CIRCLE=1.6,9.6, 1.5
;%CIRCLE=12.6,9.3, 1.2
;%CIRCLE=5.4,10.4, 0.9
*STONE, Cut stone
45, 0,0, 4.2,5.2, 9,-4,2.5,-4
45, 2.6,0, 7.1,5.2, 5,-9,1.5,-4
*INSULATION, Batt insulation
63.4349, 0,0, 2.23607,-4.47214, 5.59017,-5.59017
116.5651, 0,0, -2.23607,-4.47214, 5.59017,-5.59017
*INSUL-RIGID, Rigid insulation
45, 0,0, 0,6.35
135, 0,0, 0,6.35
*WOOD, Wood grain
0, 0,0, 7,1.5, 14,-2,5,-3
0, 3,0.75, 11,1.5, 9,-4,3,-4
*WOOD-END, Wood, end grain
;%TYPE=DRAFTING
;%TILE=26,0, 0,26
;%ARC=0,0, 5, 0,90
;%ARC=0,0, 9, 0,90
;%ARC=0,0, 13, 0,90
;%ARC=0,0, 17, 0,90
;%ARC=0,0, 21, 0,90
;%ARC=0,0, 25, 0,90
*PLYWOOD, Plywood
0, 0,0, 0,1.6
45, 0,0, -1.2,1.2, 2.262742,-2.262742
*PLASTER, Plaster, gypsum board
0, 0,0, 1.1,1.7, 0,-2.9
0, 0.7,0.9, 1.9,1.3, 0,-3.7
*STEEL, Steel section
45, 0,0, 0,9.525
45, 4.49013,0, 0,9.525
*GLASS, Glass
45, 0,0, 3.53553,7.07107, 4,-10.142
45, 1.4,0, 3.53553,7.07107, 2.5,-11.642
";

/// The built-in site and decorative patterns (millimetres on paper).
const SITE_AND_DECORATIVE: &str = "\
;%UNITS=MM
;%GROUP=Site
*GRASS, Grass
;%TYPE=DRAFTING
;%TILE=11,0, 5.5,7
;%LINE=0,0, -0.9,1.8
;%LINE=0,0, 0,2.3
;%LINE=0,0, 0.9,1.8
;%LINE=4.2,2.6, 3.6,3.9
;%LINE=4.2,2.6, 4.7,4.2
*WATER, Water
0, 0,0, 5,3.2, 11,-3,3,-3
*MULCH, Mulch, bark
20, 0,0, 4.1,5.3, 2.4,-7.5
75, 1,2, 3.3,4.7, 1.9,-8.2
140, 3,1, 5.2,4.4, 2.2,-6.9
100, 2,4, 2.7,6.1, 1.6,-9.4
*PEBBLES, Pebbles, gravel surface
;%TYPE=DRAFTING
;%TILE=9,0, 4.5,7.5
;%CIRCLE=0,0, 1.4
;%CIRCLE=4.4,1.9, 1
;%CIRCLE=7.3,5.1, 0.8
;%GROUP=Decorative
*LINES, Parallel lines
0, 0,0, 0,3.175
*CROSSHATCH, Diagonal crosshatch
45, 0,0, 0,4
135, 0,0, 0,4
*GRID, Square grid
0, 0,0, 0,3.175
90, 0,0, 0,3.175
*DOTS, Dots
0, 0,0, 1.5875,1.5875, 0,-3.175
*HONEYCOMB, Honeycomb
0, 0,0, 4.5,2.598076, 3,-6
120, 0,0, 4.5,2.598076, 3,-6
60, 0,0, 4.5,2.598076, -6,3
*CHECKER, Checkerboard
0, 0,0, 6,6, 6,-6
0, 0,1, 6,6, 6,-6
0, 0,2, 6,6, 6,-6
0, 0,3, 6,6, 6,-6
0, 0,4, 6,6, 6,-6
0, 0,5, 6,6, 6,-6
*WEAVE, Woven strips
0, 0,0, 0,6
90, 0,0, 0,6
0, 0,2, 6,6, 6,-6
90, 2,6, 6,6, 6,-6
0, 0,4, 6,6, 6,-6
90, 4,6, 6,6, 6,-6
*ZIGZAG, Zigzag
45, 0,0, 4.242641,4.242641, 4.242641,-4.242641
135, 6,0, 4.242641,4.242641, 4.242641,-4.242641
*CIRCLES, Circles
;%TYPE=DRAFTING
;%TILE=6,0, 0,6
;%CIRCLE=3,3, 2
*CIRCLES-OVERLAP, Overlapping circles
;%TYPE=DRAFTING
;%TILE=5,0, 0,5
;%CIRCLE=0,0, 5
";

/// The finishes as `.pat` text: real sizes in inches (US nominal sizes, joints as single
/// lines), every one a model pattern. Those that follow a rule (a bond of courses, a
/// herringbone) are worked out from their sizes; the rest are written out.
struct Finishes(String);

impl Finishes {
    fn pattern(&mut self, name: &str, description: &str) {
        self.0
            .push_str(&format!("*{name}, {description}\n;%TYPE=MODEL\n"));
    }

    fn raw(&mut self, text: &str) {
        self.0.push_str(text);
    }

    /// One line family. (Dashes with no gap between them are a whole line.)
    fn family(&mut self, angle: f64, origin: (f64, f64), delta: (f64, f64), dashes: &[f64]) {
        let mut fields = vec![angle, origin.0, origin.1, delta.0, delta.1];
        if dashes.iter().all(|d| d.abs() > 0.0) {
            fields.extend(dashes);
        }
        let text: Vec<String> = fields.iter().map(|v| format!("{v}")).collect();
        self.0.push_str(&text.join(", "));
        self.0.push('\n');
    }

    /// Lines `step` apart at `angle`.
    fn lines(&mut self, name: &str, description: &str, angle: f64, step: f64) {
        self.pattern(name, description);
        self.family(angle, (0.0, 0.0), (0.0, step), &[]);
    }

    /// Courses `h` high of units `w` long, each course `w / offset` along from the one below
    /// (2: running bond, 3: third offset; 0: stacked).
    fn bond(&mut self, name: &str, description: &str, w: f64, h: f64, offset: u32) {
        self.pattern(name, description);
        self.family(0.0, (0.0, 0.0), (0.0, h), &[]);
        if offset == 0 {
            self.family(90.0, (0.0, 0.0), (0.0, w), &[]);
        } else {
            let n = f64::from(offset);
            self.family(90.0, (0.0, 0.0), (h, w / n), &[h, -(n - 1.0) * h]);
        }
    }

    /// A bond of courses with joints `j` wide: each unit drawn with its own four edges, in
    /// a module `w` by `h`. (No joint width: one line for a joint.)
    fn jointed_bond(&mut self, name: &str, description: &str, w: f64, h: f64, offset: u32, j: f64) {
        if j <= 0.0 {
            return self.bond(name, description, w, h, offset);
        }
        let n = f64::from(offset);
        let shift = if offset == 0 { 0.0 } else { w / n };
        let (fw, fh) = (w - j, h - j);
        self.pattern(name, description);
        for y in [0.0, fh] {
            self.family(0.0, (0.0, y), (-shift, h), &[fw, -j]);
        }
        for x in [0.0, fw] {
            if offset == 0 {
                self.family(90.0, (x, 0.0), (0.0, w), &[fh, -j]);
            } else {
                self.family(90.0, (x, 0.0), (h, w / n), &[fh, -(n * h - fh)]);
            }
        }
    }

    /// Rows of planks `wide` across and `long`, their ends scattered from row to row, with
    /// joints `j` wide (none: one line for a joint).
    fn planks(&mut self, name: &str, description: &str, wide: f64, long: f64, j: f64) {
        let starts = PLANK_STARTS.map(|s| s / 48.0 * long);
        if j <= 0.0 {
            return self.courses(name, description, &starts.map(|s| (wide, long, s)));
        }
        let total = wide * starts.len() as f64;
        self.pattern(name, description);
        let mut y = 0.0;
        for start in starts {
            for at in [y, y + wide - j] {
                self.family(0.0, (start, at), (0.0, total), &[long - j, -j]);
            }
            for x in [start, start + long - j] {
                self.family(
                    90.0,
                    (x, y),
                    (0.0, long),
                    &[wide - j, -(total - (wide - j))],
                );
            }
            y += wide;
        }
    }

    /// Regular hexagons `flat` across their flat sides.
    fn hexagons(&mut self, name: &str, description: &str, flat: f64) {
        let side = flat / 3f64.sqrt();
        let delta = (1.5 * side, flat / 2.0);
        self.pattern(name, description);
        self.family(0.0, (0.0, 0.0), delta, &[side, -2.0 * side]);
        self.family(120.0, (0.0, 0.0), delta, &[side, -2.0 * side]);
        self.family(60.0, (0.0, 0.0), delta, &[-2.0 * side, side]);
    }

    /// Squares `size` across, each of `strips` strips, turned the other way from square to
    /// square (parquet; with two strips, basketweave).
    fn woven(&mut self, name: &str, description: &str, size: f64, strips: u32) {
        self.pattern(name, description);
        self.family(0.0, (0.0, 0.0), (0.0, size), &[]);
        self.family(90.0, (0.0, 0.0), (0.0, size), &[]);
        for k in 1..strips {
            let t = size * f64::from(k) / f64::from(strips);
            self.family(0.0, (0.0, t), (size, size), &[size, -size]);
            self.family(90.0, (t, size), (size, size), &[size, -size]);
        }
    }

    /// Blocks `w` by `l` laid at right angles to each other, the zigzag running along x.
    fn herringbone(&mut self, name: &str, description: &str, w: f64, l: f64) {
        let r = std::f64::consts::FRAC_1_SQRT_2;
        self.pattern(name, description);
        self.family(45.0, (-w * r, -w * r), (w, w), &[l + w, -(l - w)]);
        self.family(135.0, (0.0, 0.0), (-w, w), &[l + w, -(l - w)]);
    }

    /// Boards `w` wide and `l` long, cut at 45° and laid in columns that point up.
    fn chevron(&mut self, name: &str, description: &str, w: f64, l: f64) {
        let column = l * std::f64::consts::FRAC_1_SQRT_2;
        self.pattern(name, description);
        self.family(90.0, (0.0, 0.0), (0.0, column), &[]);
        self.family(45.0, (0.0, 0.0), (w, w), &[l, -l]);
        self.family(135.0, (2.0 * column, 0.0), (-w, w), &[l, -l]);
    }

    /// Courses of the given heights, the units of each course a length long and starting an
    /// offset along, so the end joints look scattered (planks, coursed stone).
    fn courses(&mut self, name: &str, description: &str, courses: &[(f64, f64, f64)]) {
        let total: f64 = courses.iter().map(|c| c.0).sum();
        self.pattern(name, description);
        // (Courses all one height are lines that far apart.)
        let even = courses.iter().all(|c| (c.0 - courses[0].0).abs() < 1e-9);
        if even {
            self.family(0.0, (0.0, 0.0), (0.0, courses[0].0), &[]);
        }
        let mut y = 0.0;
        for &(height, length, offset) in courses {
            if !even {
                self.family(0.0, (0.0, y), (0.0, total), &[]);
            }
            self.family(
                90.0,
                (offset, y),
                (0.0, length),
                &[height, -(total - height)],
            );
            y += height;
        }
    }

    /// Long hexagons with 45° points, `w` wide with sides `l` long (`l` a whole number of
    /// widths).
    fn pickets(&mut self, name: &str, description: &str, w: f64, l: f64) {
        let r = std::f64::consts::FRAC_1_SQRT_2;
        self.pattern(name, description);
        self.family(
            0.0,
            (w / 2.0, w / 2.0),
            (l + w / 2.0, w / 2.0),
            &[l, -(l + w)],
        );
        self.family(45.0, (0.0, 0.0), (w * r, w * r), &[w * r, -2.0 * l * r]);
        self.family(315.0, (0.0, 0.0), (-w * r, w * r), &[w * r, -2.0 * l * r]);
    }

    /// Rectangles (x, y, width, height, in `unit`s) that fill a cell `cell` units square,
    /// each row of cells a third of a cell along from the one below.
    fn stones(
        &mut self,
        name: &str,
        description: &str,
        unit: f64,
        cell: f64,
        stones: &[(f64, f64, f64, f64)],
    ) {
        let (side, shift) = (cell * unit, cell * unit / 3.0);
        self.pattern(name, description);
        // (Written tall; laid long, as stone is.)
        for &(y, x, h, w) in stones {
            let (at, w, h) = ((x * unit, y * unit), w * unit, h * unit);
            self.family(0.0, at, (shift, side), &[w, -(side - w)]);
            self.family(90.0, at, (-side, shift), &[h, -(3.0 * side - h)]);
        }
    }
}

/// The finishes: tile, mosaic, wood, brick, block and stone, ceilings, walls and roofs.
fn finishes() -> String {
    let mut f = Finishes(String::from(";%UNITS=INCH\n;%GROUP=Finishes\n"));
    // Tile.
    f.raw(";%GROUP=Finishes/Tile\n");
    for (name, size, w, h) in [
        ("SUBWAY-3X6", "3 × 6 in", 6.0, 3.0),
        ("TILE-4X12", "4 × 12 in", 12.0, 4.0),
        ("TILE-12X24", "12 × 24 in", 24.0, 12.0),
    ] {
        f.bond(name, &format!("Tile {size}, running bond"), w, h, 2);
        f.bond(
            &format!("{name}-THIRD"),
            &format!("Tile {size}, third offset"),
            w,
            h,
            3,
        );
        f.bond(
            &format!("{name}-STACK"),
            &format!("Tile {size}, stacked"),
            w,
            h,
            0,
        );
    }
    f.bond("TILE-4X4", "Tile 4 × 4 in", 4.0, 4.0, 0);
    f.bond("TILE-12X12", "Tile 12 × 12 in", 12.0, 12.0, 0);
    f.bond("TILE-24X24", "Tile 24 × 24 in", 24.0, 24.0, 0);
    f.raw(
        "*SOFTSQUARE, Tile 4 in with rounded corners, 1/8 in joints\n\
         ;%TYPE=MODEL\n\
         ;%TILE=4.125,0, 0,4.125\n\
         ;%LINE=0.375,0, 3.625,0\n\
         ;%LINE=4,0.375, 4,3.625\n\
         ;%LINE=3.625,4, 0.375,4\n\
         ;%LINE=0,3.625, 0,0.375\n\
         ;%ARC=0.375,0.375, 0.375, 180,90\n\
         ;%ARC=3.625,0.375, 0.375, 270,90\n\
         ;%ARC=3.625,3.625, 0.375, 0,90\n\
         ;%ARC=0.375,3.625, 0.375, 90,90\n",
    );
    // Mosaic.
    f.raw(";%GROUP=Finishes/Mosaic\n");
    f.raw(
        "*PENNY, Penny round mosaic (3/4 in rounds, 1/16 in joints)\n\
         ;%TYPE=MODEL\n\
         ;%TILE=0.8125,0, 0.40625,0.70364588\n\
         ;%CIRCLE=0,0, 0.375\n",
    );
    f.hexagons("HEX-1", "Hexagon mosaic, 1 in", 1.0);
    f.hexagons("HEX-2", "Hexagon mosaic, 2 in", 2.0);
    f.bond("MOSAIC-2X2", "Mosaic 2 × 2 in", 2.0, 2.0, 0);
    f.woven("BASKETWEAVE", "Basketweave mosaic, 1 × 2 in", 2.0, 2);
    f.pattern("PINWHEEL", "Pinwheel, 12 in and 6 in squares");
    f.family(0.0, (0.0, 0.0), (12.0, 6.0), &[18.0, -12.0]);
    f.family(90.0, (12.0, 0.0), (12.0, 6.0), &[18.0, -12.0]);
    // Shaped tile.
    f.raw(";%GROUP=Finishes/Shaped tile\n");
    f.raw(
        "*FISHSCALE, Fish scale tile (3 in scallops)\n\
         ;%TYPE=MODEL\n\
         ;%TILE=3,0, 1.5,1.5\n\
         ;%ARC=0,0, 1.5, 0,180\n\
         *ARABESQUE, Arabesque (ogee) tile, 5 in\n\
         ;%TYPE=MODEL\n\
         ;%TILE=5,0, 2.5,2.5\n\
         ;%ARC=1.25,0, 1.25, 90,90\n\
         ;%ARC=1.25,2.5, 1.25, 270,90\n\
         ;%ARC=-1.25,0, 1.25, 0,90\n\
         ;%ARC=-1.25,2.5, 1.25, 180,90\n",
    );
    f.pickets("PICKET-3X12", "Picket tile, 3 × 12 in", 3.0, 9.0);
    // Wood floors.
    f.raw(";%GROUP=Finishes/Wood floors\n");
    for (name, size, w) in [
        ("PLANK-3", "3 1/4 in", 3.25),
        ("PLANK-5", "5 in", 5.0),
        ("PLANK-7", "7 in", 7.0),
    ] {
        f.planks(
            name,
            &format!("Wood plank, {size} wide, 48 in lengths"),
            w,
            48.0,
            0.0,
        );
    }
    f.herringbone("HERRINGBONE-3X18", "Wood herringbone, 3 × 18 in", 3.0, 18.0);
    f.chevron("CHEVRON-3X18", "Wood chevron, 3 × 18 in", 3.0, 18.0);
    f.woven("PARQUET", "Parquet, 6 in squares of four strips", 6.0, 4);
    // Brick: the metric brick Drift has always had, then US modular (8 × 2 2/3 in courses).
    f.raw(";%GROUP=Finishes/Brick\n");
    f.raw(
        ";%UNITS=MM\n\
         *BRICK, Brick, running bond (225 × 75 mm courses)\n\
         ;%TYPE=MODEL\n\
         0, 0,0, 0,75\n\
         90, 0,0, 75,112.5, 75,-75\n\
         ;%UNITS=INCH\n",
    );
    let course = 8.0 / 3.0;
    f.bond(
        "BRICK-RUNNING",
        "Modular brick, running bond",
        8.0,
        course,
        2,
    );
    f.bond("BRICK-STACK", "Modular brick, stack bond", 8.0, course, 0);
    f.pattern("BRICK-FLEMISH", "Modular brick, Flemish bond");
    f.family(0.0, (0.0, 0.0), (0.0, course), &[]);
    for (x, row) in [(0.0, 0.0), (8.0, 0.0), (2.0, 1.0), (6.0, 1.0)] {
        f.family(90.0, (x, row * course), (0.0, 12.0), &[course, -course]);
    }
    f.pattern("BRICK-ENGLISH", "Modular brick, English bond");
    f.family(0.0, (0.0, 0.0), (0.0, course), &[]);
    f.family(90.0, (0.0, 0.0), (0.0, 8.0), &[course, -course]);
    f.family(90.0, (2.0, course), (0.0, 4.0), &[course, -course]);
    f.herringbone(
        "PAVER-HERRINGBONE",
        "Brick paving, herringbone (4 × 8 in)",
        4.0,
        8.0,
    );
    f.woven(
        "PAVER-BASKET",
        "Brick paving, basketweave (4 × 8 in)",
        8.0,
        2,
    );
    // Block and stone.
    f.raw(";%GROUP=Finishes/Block and stone\n");
    f.raw(
        ";%UNITS=MM\n\
         *BLOCK, Concrete block (400 × 200 mm courses)\n\
         ;%TYPE=MODEL\n\
         0, 0,0, 0,200\n\
         90, 0,0, 200,200, 200,-200\n\
         ;%UNITS=INCH\n",
    );
    f.bond(
        "CMU-RUNNING",
        "Concrete block 8 × 16 in, running bond",
        16.0,
        8.0,
        2,
    );
    f.bond(
        "CMU-STACK",
        "Concrete block 8 × 16 in, stack bond",
        16.0,
        8.0,
        0,
    );
    f.courses(
        "ASHLAR-COURSED",
        "Coursed ashlar stone, 4, 8 and 12 in courses",
        &[
            (8.0, 20.0, 0.0),
            (4.0, 12.0, 7.0),
            (12.0, 28.0, 3.0),
            (4.0, 14.0, 10.0),
            (8.0, 24.0, 15.0),
            (12.0, 32.0, 6.0),
        ],
    );
    f.stones(
        "ASHLAR-RANDOM",
        "Random ashlar stone, 4 to 12 in",
        4.0,
        6.0,
        &[
            (0.0, 0.0, 3.0, 2.0),
            (3.0, 0.0, 2.0, 3.0),
            (5.0, 0.0, 1.0, 2.0),
            (0.0, 2.0, 1.0, 2.0),
            (1.0, 2.0, 2.0, 2.0),
            (5.0, 2.0, 1.0, 3.0),
            (3.0, 3.0, 2.0, 2.0),
            (0.0, 4.0, 2.0, 2.0),
            (2.0, 4.0, 1.0, 2.0),
            (3.0, 5.0, 3.0, 1.0),
        ],
    );
    f.raw(
        "*COBBLE-FAN, Cobblestone fans, 36 in\n\
         ;%TYPE=MODEL\n\
         ;%TILE=36,0, 18,18\n\
         ;%ARC=0,0, 18, 0,180\n\
         ;%ARC=0,-18, 7.2, 78.46304,23.07392\n\
         ;%ARC=0,-18, 14.4, 66.42182,47.15636\n\
         ;%ARC=0,-18, 21.6, 53.1301,73.7398\n",
    );
    // Ceilings.
    f.raw(";%GROUP=Finishes/Ceilings\n");
    f.bond("CEILING-2X2", "Ceiling grid, 2 × 2 ft", 24.0, 24.0, 0);
    f.bond("CEILING-2X4", "Ceiling grid, 2 × 4 ft", 48.0, 24.0, 0);
    f.lines("CEILING-PLANK", "Linear plank ceiling, 6 in", 0.0, 6.0);
    // Walls and roofs.
    f.raw(";%GROUP=Finishes/Walls and roofs\n");
    f.lines("SIDING-LAP-4", "Lap siding, 4 in exposure", 0.0, 4.0);
    f.lines("SIDING-LAP-6", "Lap siding, 6 in exposure", 0.0, 6.0);
    f.pattern("BOARD-BATTEN", "Board and batten, 12 in boards");
    f.family(90.0, (0.0, 0.0), (0.0, 12.0), &[]);
    f.family(90.0, (2.5, 0.0), (0.0, 12.0), &[]);
    f.lines(
        "STANDING-SEAM",
        "Standing seam metal, 16 in seams",
        90.0,
        16.0,
    );
    f.bond("SHINGLE", "Shingles, 5 in exposure", 12.0, 5.0, 2);
    f.raw(
        "*SHINGLE-SCALLOP, Scalloped shingles, 5 in\n\
         ;%TYPE=MODEL\n\
         ;%TILE=5,0, 2.5,2.5\n\
         ;%ARC=0,0, 2.5, 180,180\n\
         *BARREL-TILE, Barrel roof tile, 8 in wide, 13 in exposure\n\
         ;%TYPE=MODEL\n\
         ;%TILE=8,0, 0,13\n\
         ;%ARC=4,0, 4, 180,180\n\
         ;%LINE=0,0, 0,13\n",
    );
    f.0
}

/// The built-in pattern library.
#[expect(
    clippy::expect_used,
    reason = "the library is a fixed string compiled in, and the tests parse it"
)]
pub fn builtin() -> &'static [Pattern] {
    static PATTERNS: OnceLock<Vec<Pattern>> = OnceLock::new();
    PATTERNS.get_or_init(|| {
        let text = [DRAFTING, &finishes(), SITE_AND_DECORATIVE].concat();
        parse_pat(&text).expect("built-in patterns parse")
    })
}

/// What a finish made to size is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SizedKind {
    Tile,
    Brick,
    Plank,
}

impl SizedKind {
    pub const ALL: [SizedKind; 3] = [SizedKind::Tile, SizedKind::Plank, SizedKind::Brick];

    pub fn word(self) -> &'static str {
        match self {
            SizedKind::Tile => "Tile",
            SizedKind::Brick => "Brick",
            SizedKind::Plank => "Plank",
        }
    }
}

/// A finish made to size: tile or brick in courses, or planks with scattered ends. It is a
/// pattern like any other, named for its sizes (`TILE:609.6x304.8:3:3.175`, millimetres:
/// the unit along the course by the course's height, the offset, the joint), so a drawing
/// that uses one needs nothing more than the name.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SizedFinish {
    pub kind: SizedKind,
    /// Along the course, joint included (a plank's length).
    pub width: f64,
    /// A course's height, joint included (a plank's width).
    pub height: f64,
    /// Each course this part of a unit along from the one below (2: half, 3: a third,
    /// 4: a quarter; 0: stacked). Planks' ends are scattered whatever it is.
    pub offset: u32,
    /// The joint's width: each unit is drawn with its own edges, the joint between them.
    /// 0: one line for a joint.
    pub joint: f64,
}

/// Where each row of planks starts, as parts of 48 of a plank's length.
const PLANK_STARTS: [f64; 7] = [0.0, 17.0, 31.0, 9.0, 40.0, 23.0, 5.0];

impl SizedFinish {
    /// What picking Tile, Plank or Brick starts from (US nominal sizes).
    pub fn new(kind: SizedKind) -> Self {
        let inch = drift_core::units::MM_PER_INCH;
        let (width, height, offset) = match kind {
            SizedKind::Tile => (24.0, 12.0, 3),
            SizedKind::Brick => (8.0, 8.0 / 3.0, 2),
            SizedKind::Plank => (48.0, 5.0, 0),
        };
        Self {
            kind,
            width: width * inch,
            height: height * inch,
            offset,
            joint: 0.0,
        }
    }

    /// Whether the sizes can be drawn.
    pub fn is_valid(&self) -> bool {
        let sizes = 1.0..=100_000.0;
        sizes.contains(&self.width)
            && sizes.contains(&self.height)
            && self.joint >= 0.0
            && self.joint < self.width.min(self.height) / 2.0
            && matches!(self.offset, 0 | 2 | 3 | 4)
    }

    /// The finish a pattern name stands for, if it is one.
    pub fn parse(name: &str) -> Option<Self> {
        let mut parts = name.split(':');
        let kind = parts.next()?.trim();
        let kind = SizedKind::ALL
            .into_iter()
            .find(|k| k.word().eq_ignore_ascii_case(kind))?;
        let (width, height) = parts.next()?.split_once(['x', 'X'])?;
        let spec = Self {
            kind,
            width: width.trim().parse().ok()?,
            height: height.trim().parse().ok()?,
            offset: parts.next()?.trim().parse().ok()?,
            joint: parts.next()?.trim().parse().ok()?,
        };
        (parts.next().is_none() && spec.is_valid()).then_some(spec)
    }

    /// The pattern name that stands for it.
    pub fn name(&self) -> String {
        // (To a tenth of a micron: the same sizes always give the same name.)
        let n = |v: f64| format!("{}", (v * 1e4).round() / 1e4);
        format!(
            "{}:{}x{}:{}:{}",
            self.kind.word().to_ascii_uppercase(),
            n(self.width),
            n(self.height),
            self.offset,
            n(self.joint)
        )
    }

    /// The size of one unit's face (its module less the joint).
    pub fn face(&self) -> DVec2 {
        DVec2::new(self.width - self.joint, self.height - self.joint)
    }

    fn shift(&self) -> f64 {
        if self.offset == 0 {
            0.0
        } else {
            self.width / f64::from(self.offset)
        }
    }

    /// The faces that reach into `area` (in the pattern's own coordinates), each as its low
    /// and high corner. None if there are more than `limit`.
    pub fn faces(&self, area: Bounds, limit: usize) -> Option<Vec<[DVec2; 2]>> {
        let face = self.face();
        let rows = (
            (area.min.y / self.height).floor() - 1.0,
            (area.max.y / self.height).ceil(),
        );
        let columns = (area.max.x - area.min.x) / self.width + 3.0;
        let count = (rows.1 - rows.0 + 1.0) * columns;
        if !count.is_finite() || count > limit as f64 {
            return None;
        }
        let mut out = Vec::new();
        for row in rows.0 as i64..=rows.1 as i64 {
            let y = row as f64 * self.height;
            let start = match self.kind {
                SizedKind::Plank => {
                    PLANK_STARTS[row.rem_euclid(PLANK_STARTS.len() as i64) as usize] / 48.0
                        * self.width
                }
                _ => -(row as f64) * self.shift(),
            };
            let first = ((area.min.x - start) / self.width).floor() - 1.0;
            let last = ((area.max.x - start) / self.width).ceil();
            for k in first as i64..=last as i64 {
                let low = DVec2::new(start + k as f64 * self.width, y);
                let high = low + face;
                if high.x >= area.min.x
                    && low.x <= area.max.x
                    && high.y >= area.min.y
                    && low.y <= area.max.y
                {
                    out.push([low, high]);
                }
            }
        }
        Some(out)
    }

    /// The pattern, named and described by its sizes (in millimetres).
    pub fn pattern(&self) -> Option<Pattern> {
        if !self.is_valid() {
            return None;
        }
        let n = |v: f64| format!("{}", (v * 100.0).round() / 100.0);
        let layout = match (self.kind, self.offset) {
            (SizedKind::Plank, _) => "scattered ends",
            (_, 0) => "stacked",
            (_, 2) => "running bond",
            (_, 3) => "third offset",
            _ => "quarter offset",
        };
        // In inches where the sizes are inch sizes (to a sixteenth), else millimetres.
        let inch = drift_core::units::MM_PER_INCH;
        let sixteenths = |v: f64| ((v / inch * 16.0).round() - v / inch * 16.0).abs() < 1e-6;
        let sizes = if sixteenths(self.width) && sixteenths(self.height) {
            format!("{} × {} in", n(self.width / inch), n(self.height / inch))
        } else {
            format!("{} × {} mm", n(self.width), n(self.height))
        };
        let description = format!("{} {sizes}, {layout}", self.kind.word());
        let mut f = Finishes(String::from(";%UNITS=MM\n;%GROUP=Finishes/Made to size\n"));
        let (w, h, j) = (self.width, self.height, self.joint);
        match self.kind {
            SizedKind::Plank => f.planks(&self.name(), &description, h, w, j),
            _ => f.jointed_bond(&self.name(), &description, w, h, self.offset, j),
        }
        parse_pat(&f.0).ok()?.pop()
    }
}

/// The pattern of a finish made to size, by its name. Each one asked for is worked out once
/// and kept for as long as Drift runs.
fn made_to_size(name: &str) -> Option<&'static Pattern> {
    use std::collections::HashMap;
    use std::sync::Mutex;

    static MADE: OnceLock<Mutex<HashMap<String, &'static Pattern>>> = OnceLock::new();
    let spec = SizedFinish::parse(name)?;
    let key = spec.name();
    let mut made = MADE.get_or_init(Mutex::default).lock().ok()?;
    if let Some(p) = made.get(&key) {
        return Some(p);
    }
    let pattern: &'static Pattern = Box::leak(Box::new(spec.pattern()?));
    made.insert(key, pattern);
    Some(pattern)
}

/// A built-in pattern by name (case-insensitive), or the finish made to size that a name
/// stands for.
pub fn find(name: &str) -> Option<&'static Pattern> {
    builtin()
        .iter()
        .find(|p| p.name.eq_ignore_ascii_case(name))
        .or_else(|| made_to_size(name))
}

/// Write patterns back out in `.pat` format (millimetres).
pub fn to_pat(patterns: &[Pattern]) -> String {
    let mut out = String::from(";%UNITS=MM\n");
    let mut group = "";
    for p in patterns {
        if p.group != group {
            group = &p.group;
            out.push_str(";%GROUP=");
            out.push_str(group);
            out.push('\n');
        }
        out.push('*');
        out.push_str(&p.name);
        if !p.description.is_empty() {
            out.push_str(", ");
            out.push_str(&p.description);
        }
        out.push('\n');
        if p.model {
            out.push_str(";%TYPE=MODEL\n");
        } else if p.tile.is_some() {
            out.push_str(";%TYPE=DRAFTING\n");
        }
        let mut row = |key: &str, fields: &[f64]| {
            let text: Vec<String> = fields.iter().map(|v| format!("{v}")).collect();
            out.push_str(key);
            out.push_str(&text.join(", "));
            out.push('\n');
        };
        if let Some(t) = &p.tile {
            row(";%TILE=", &[t.a.x, t.a.y, t.b.x, t.b.y]);
            for s in &t.shapes {
                match *s {
                    TileShape::Line { a, b } => row(";%LINE=", &[a.x, a.y, b.x, b.y]),
                    TileShape::Arc {
                        center,
                        radius,
                        start,
                        sweep,
                    } => row(";%ARC=", &[center.x, center.y, radius, start, sweep]),
                }
            }
        }
        for l in &p.lines {
            let mut fields = vec![l.angle, l.origin.x, l.origin.y, l.delta.x, l.delta.y];
            fields.extend(&l.dashes);
            row("", &fields);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtins_parse() {
        let all = builtin();
        assert!(all.len() >= 18);
        let ansi31 = find("ansi31").unwrap();
        assert_eq!(ansi31.lines.len(), 1);
        assert_eq!(ansi31.lines[0].delta, DVec2::new(0.0, 3.175));
        assert!(find("BRICK").unwrap().model);
        assert!(!find("ANSI37").unwrap().model);
        assert!((find("ANSI32").unwrap().min_spacing() - 9.525).abs() < 1e-12);
    }

    #[test]
    fn parses_inch_patterns_and_comments() {
        let text = ";; a user pattern\n;%UNITS=INCH\n*MINE, Mine ; comment\n0, 0,0, 0,0.125, 0.25,-0.125 ; trailing\n";
        let p = parse_pat(text).unwrap();
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].name, "MINE");
        assert!((p[0].lines[0].delta.y - 3.175).abs() < 1e-12);
        assert_eq!(p[0].lines[0].dashes.len(), 2);
        assert!(parse_pat("0, 0,0, 0,1\n").is_err());
        assert!(parse_pat("*BAD\n0, 0, x, 0, 1\n").is_err());
    }

    #[test]
    fn finishes_are_real_size_tiles() {
        for name in ["PENNY", "FISHSCALE", "SOFTSQUARE"] {
            let p = find(name).unwrap();
            assert!(p.model, "{name} is a model pattern");
            assert!(p.tile.is_some(), "{name} is a tile");
        }
        // Every finish has a real size, and nothing else does: the rest are drawn for paper.
        for p in builtin() {
            assert_eq!(p.model, p.section() == "Finishes", "{}", p.name);
        }
        // Each pattern is in a section, under a name of its own.
        let sections = ["ANSI", "ISO", "Materials", "Finishes", "Site", "Decorative"];
        for (i, p) in builtin().iter().enumerate() {
            assert!(sections.contains(&p.section()), "{}", p.name);
            assert!(
                builtin()[..i]
                    .iter()
                    .all(|q| !q.name.eq_ignore_ascii_case(&p.name)),
                "{} twice",
                p.name
            );
        }
        for s in sections {
            assert!(builtin().iter().any(|p| p.section() == s), "{s} is empty");
        }
        // A modular brick course is 2 2/3 in, a brick 8 in: joints every 4 in along.
        let brick = find("BRICK-RUNNING").unwrap();
        assert!((brick.lines[0].delta.y - 25.4 * 8.0 / 3.0).abs() < 1e-9);
        assert!((brick.lines[1].delta.y - 101.6).abs() < 1e-9);
        // Rounds 3/4 in across, their rows closer than their centres (hex packed).
        let penny = find("PENNY").unwrap();
        assert!((penny.min_spacing() - 0.8125 * 25.4 * 3f64.sqrt() / 2.0).abs() < 1e-5);
        let shapes = &penny.tile.as_ref().unwrap().shapes;
        assert_eq!(
            shapes[..],
            [TileShape::Arc {
                center: DVec2::ZERO,
                radius: 0.375 * 25.4,
                start: 0.0,
                sweep: 360.0,
            }]
        );
    }

    #[test]
    fn reads_tiles_in_inches_and_refuses_bad_ones() {
        let text = ";%UNITS=INCH\n*T, Tile\n;%TILE = 1,0, 0,1\n;%CIRCLE = 0.5,0.5, 0.25 ; a note\n0, 0,0, 0,1\n";
        let p = parse_pat(text).unwrap();
        let tile = p[0].tile.as_ref().unwrap();
        assert_eq!(tile.a, DVec2::new(25.4, 0.0));
        assert_eq!(
            tile.shapes[..],
            [TileShape::Arc {
                center: DVec2::new(12.7, 12.7),
                radius: 6.35,
                start: 0.0,
                sweep: 360.0,
            }]
        );
        assert_eq!(p[0].lines.len(), 1);
        // A tile alone is a pattern; other comments still pass.
        let alone = "*T\n; a note\n;%TILE=1,0,0,1\n;%LINE=0,0,1,0\n";
        assert_eq!(parse_pat(alone).unwrap().len(), 1);
        for bad in [
            "*T\n;%CIRCLE=0,0,1\n",
            "*T\n;%TILE=1,0,2,0\n",
            "*T\n;%TILE=1,0,0,1\n;%CIRCLE=0,0,0\n",
            "*T\n;%TILE=1,0,0\n",
            ";%TILE=1,0,0,1\n",
        ] {
            assert!(parse_pat(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_tile_is_real_size_unless_its_file_says_paper() {
        let p = parse_pat("*A\n;%TILE=1,0,0,1\n;%CIRCLE=0,0,0.4\n*B\n;%TYPE=DRAFTING\n;%TILE=1,0,0,1\n;%CIRCLE=0,0,0.4\n*C\n0, 0,0, 0,1\n").unwrap();
        assert_eq!(
            p.iter().map(|p| p.model).collect::<Vec<_>>(),
            [true, false, false]
        );
        assert_eq!(parse_pat(&to_pat(&p)).unwrap(), p);
        assert_eq!(find("PENNY").unwrap().subsection(), "Mosaic");
        assert_eq!(find("ANSI31").unwrap().subsection(), "");
    }

    #[test]
    fn finishes_are_made_to_size_by_name() {
        // A name gives its finish back, however it is written.
        let tile = SizedFinish::parse("tile:600x300:2:3").unwrap();
        assert_eq!(tile.name(), "TILE:600x300:2:3");
        assert_eq!(SizedFinish::parse(&tile.name()), Some(tile));
        let p = find("tile:600x300:2:3").unwrap();
        assert!(p.model && p.section() == "Finishes" && p.name == tile.name());
        // The same pattern each time it is asked for.
        assert!(std::ptr::eq(p, find("TILE:600x300:2:3").unwrap()));
        // With a joint each tile has its own four edges: two families along, two up.
        assert_eq!(p.lines.len(), 4);
        assert_eq!(p.lines[0].dashes, [597.0, -3.0]);
        // Without one, a joint is one line.
        assert_eq!(find("TILE:600x300:2:0").unwrap().lines.len(), 2);
        assert_eq!(find("PLANK:1200x125:0:0").unwrap().lines.len(), 8);
        // What can't be drawn isn't a pattern.
        for bad in [
            "TILE:600x300:2",
            "TILE:600x300:5:0",
            "TILE:600x0:2:0",
            "TILE:600x300:2:200",
            "SLAB:600x300:2:0",
        ] {
            assert!(find(bad).is_none(), "{bad}");
        }
        // The faces of a 2 × 2 patch of stacked tile.
        let stack = SizedFinish::parse("TILE:100x100:0:10").unwrap();
        let area = Bounds {
            min: DVec2::new(5.0, 5.0),
            max: DVec2::new(195.0, 195.0),
        };
        let faces = stack.faces(area, 1000).unwrap();
        assert_eq!(faces.len(), 4);
        assert!(faces.contains(&[DVec2::new(100.0, 0.0), DVec2::new(190.0, 90.0)]));
        assert!(stack.faces(area, 3).is_none());
    }

    #[test]
    fn round_trips_through_pat_text() {
        let again = parse_pat(&to_pat(builtin())).unwrap();
        assert_eq!(again, builtin());
    }
}
