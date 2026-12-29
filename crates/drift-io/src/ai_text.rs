//! The text of an Illustrator file from Illustrator CS on. It isn't among the artwork: a frame
//! there says only which text it shows (`/AI11Text`), and the text itself, all of it, is in one
//! document of Adobe's text engine before the layers (`/AI11TextDocument`, in ASCII85), a tree
//! of dictionaries. Illustrator CS names its keys (`/FrameMatrix`); from CS2 on they are
//! numbers (`/2`) with the same meaning, which a file saved both ways shows. Both are read here.
//!
//! The document has the text as Illustrator last set it: where each line breaks and starts,
//! and how wide it is. So a line comes in where it was, whatever font Drift draws it in.
// Reads files from anywhere: bad input is an error or is skipped, never a panic
// (tests/import_robustness.rs). Tests may unwrap.
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)
)]

use std::collections::HashMap;

use drift_core::{Affine2, DVec2, Rgb, TextAlign};

/// Dictionaries and lists nest at most this deep (Illustrator's own go to about 20).
const MAX_DEPTH: usize = 64;

/// A line of text as Illustrator set it, in points, y up, from the corner of its canvas.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Line {
    pub text: String,
    pub at: DVec2,
    pub size: f64,
    /// Degrees, anticlockwise.
    pub angle: f64,
    pub color: Rgb,
    pub align: TextAlign,
    /// It runs along a path (and comes in straight).
    pub on_path: bool,
}

/// What a text document's tree is made of. Strings and names are as the file has them.
#[derive(Debug)]
enum Node<'a> {
    Num(f64),
    Str(&'a [u8]),
    Word(&'a [u8]),
    List(Vec<Node<'a>>),
    Dict(Vec<(&'a [u8], Node<'a>)>),
}

impl<'a> Node<'a> {
    /// A dictionary's entry, by its name (Illustrator CS) or its number (later).
    fn get(&self, name: &str, number: &str) -> Option<&Node<'a>> {
        let Node::Dict(entries) = self else {
            return None;
        };
        entries
            .iter()
            .find(|(k, _)| *k == name.as_bytes() || *k == number.as_bytes())
            .map(|(_, v)| v)
    }

    fn list(&self) -> &[Node<'a>] {
        match self {
            Node::List(l) => l,
            _ => &[],
        }
    }

    fn num(&self) -> Option<f64> {
        match self {
            Node::Num(n) => Some(*n),
            _ => None,
        }
    }

    /// A number that counts or picks something.
    fn index(&self) -> Option<usize> {
        self.num()
            .filter(|n| (0.0..1e9).contains(n))
            .map(|n| n as usize)
    }

    fn nums(&self) -> Vec<f64> {
        self.list().iter().filter_map(Node::num).collect()
    }

    fn point(&self) -> Option<DVec2> {
        match self.list() {
            [x, y, ..] => Some(DVec2::new(x.num()?, y.num()?)),
            _ => None,
        }
    }
}

struct Parser<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.at).copied()
    }

    fn space(&mut self) {
        while self
            .peek()
            .is_some_and(|b| b.is_ascii_whitespace() || b == 0)
        {
            self.at += 1;
        }
    }

    fn closes(&mut self) -> bool {
        self.space();
        let end = self
            .bytes
            .get(self.at..)
            .is_some_and(|r| r.starts_with(b">>"));
        if end {
            self.at += 2;
        }
        end
    }

    /// A dictionary's entries, up to its `>>` (the outermost has none: to the end).
    fn dict(&mut self, depth: usize) -> Option<Node<'a>> {
        let mut entries = Vec::new();
        loop {
            if self.closes() {
                return Some(Node::Dict(entries));
            }
            if self.peek().is_none() {
                return (depth == 0).then_some(Node::Dict(entries));
            }
            let Node::Word(key) = self.node(depth + 1)? else {
                return None;
            };
            entries.push((key, self.node(depth + 1)?));
        }
    }

    fn node(&mut self, depth: usize) -> Option<Node<'a>> {
        if depth > MAX_DEPTH {
            return None;
        }
        self.space();
        let start = self.at;
        match self.peek()? {
            b'<' if self.bytes.get(start + 1) == Some(&b'<') => {
                self.at += 2;
                self.dict(depth.max(1))
            }
            b'[' => {
                self.at += 1;
                let mut list = Vec::new();
                loop {
                    self.space();
                    if self.peek()? == b']' {
                        self.at += 1;
                        return Some(Node::List(list));
                    }
                    list.push(self.node(depth + 1)?);
                }
            }
            b'(' => {
                self.at += 1;
                loop {
                    match self.peek()? {
                        b')' => break,
                        b'\\' => self.at += 2,
                        _ => self.at += 1,
                    }
                }
                let s = self.bytes.get(start + 1..self.at)?;
                self.at += 1;
                Some(Node::Str(s))
            }
            b']' | b')' | b'<' | b'>' => None,
            _ => {
                self.at += 1;
                while self
                    .peek()
                    .is_some_and(|b| !b.is_ascii_whitespace() && b != 0 && !b"/[]<>()".contains(&b))
                {
                    self.at += 1;
                }
                let word = self.bytes.get(start..self.at)?;
                let number = std::str::from_utf8(word)
                    .ok()
                    .filter(|_| !word.starts_with(b"/"))
                    .and_then(|w| w.parse::<f64>().ok())
                    .filter(|n| n.is_finite());
                Some(number.map_or(Node::Word(word), Node::Num))
            }
        }
    }
}

/// A string's characters, in UTF-16 (which the document counts them in).
fn units(raw: &[u8]) -> Vec<u16> {
    let mut plain = Vec::with_capacity(raw.len());
    let mut escaped = false;
    for b in raw {
        if *b == b'\\' && !escaped {
            escaped = true;
            continue;
        }
        escaped = false;
        plain.push(*b);
    }
    match plain.strip_prefix(b"\xFE\xFF") {
        Some(wide) => wide
            .as_chunks()
            .0
            .iter()
            .map(|c| u16::from_be_bytes(*c))
            .collect(),
        None => plain.into_iter().map(u16::from).collect(),
    }
}

/// The bytes of the text document called `key` in an Illustrator file: ASCII85 in comment
/// lines.
pub(crate) fn document(file: &[u8], key: &str) -> Option<Vec<u8>> {
    let mark = format!("{key} : /ASCII85Decode ,");
    let start = file
        .windows(mark.len())
        .position(|w| w == mark.as_bytes())?
        + mark.len();
    let mut out = Vec::new();
    let (mut word, mut n) = (0u32, 0);
    let mut line_start = false;
    for b in file.get(start..)? {
        match b {
            b'\r' | b'\n' => {
                line_start = true;
                continue;
            }
            // (Each line is a comment; anywhere else a % is a digit.)
            b'%' if line_start => {}
            b' ' | b'\t' => {}
            b'~' => break,
            b'z' if n == 0 => out.extend([0; 4]),
            b'!'..=b'u' => {
                word = word.wrapping_mul(85).wrapping_add(u32::from(b - b'!'));
                n += 1;
                if n == 5 {
                    out.extend(word.to_be_bytes());
                    (word, n) = (0, 0);
                }
            }
            _ => return None,
        }
        line_start = false;
    }
    // The last few digits make one byte fewer than there are of them.
    if n > 1 {
        for _ in n..5 {
            word = word.wrapping_mul(85).wrapping_add(84);
        }
        out.extend(word.to_be_bytes().iter().take(n - 1));
    }
    Some(out)
}

/// The resources of one kind: fonts, styles, frames.
fn resources<'t, 'a>(root: &'t Node<'a>, name: &str, number: &str) -> Vec<Option<&'t Node<'a>>> {
    root.get("/DocumentResources", "/0")
        .and_then(|r| r.get(name, number)?.get("/Resources", "/0"))
        .map(|l| l.list().iter().map(|r| r.get("/Resource", "/0")).collect())
        .unwrap_or_default()
}

/// Styles that fall back on one another: a run's own, the style it is based on, and what the
/// document starts from.
struct Styles<'t, 'a> {
    sheets: Vec<Option<&'t Node<'a>>>,
    normal: Option<&'t Node<'a>>,
    /// The numbers of a sheet's features and of the sheet it is based on.
    features: &'static str,
    parent: &'static str,
}

impl<'t, 'a> Styles<'t, 'a> {
    /// A feature of a sheet, given as a run has it: a sheet of its own, or one's number.
    fn feature(
        &self,
        sheet: Option<&'t Node<'a>>,
        name: &str,
        number: &str,
    ) -> Option<&'t Node<'a>> {
        let mut sheet = sheet;
        for _ in 0..16 {
            if let Some(Node::Num(_)) = sheet {
                sheet = sheet
                    .and_then(Node::index)
                    .and_then(|i| self.sheets.get(i).copied().flatten());
            }
            let Some(s) = sheet else { break };
            let own = s
                .get("/Features", self.features)
                .and_then(|f| f.get(name, number));
            if own.is_some() {
                return own;
            }
            sheet = s.get("/Parent", self.parent);
        }
        self.normal.and_then(|f| f.get(name, number))
    }
}

/// The runs of a story: where each ends, and the sheet it is in.
fn runs<'t, 'a>(
    model: &'t Node<'a>,
    (name, number): (&str, &str),
    sheet: &str,
) -> Vec<(usize, &'t Node<'a>)> {
    let mut end = 0usize;
    model
        .get(name, number)
        .and_then(|r| r.get("/RunArray", "/0"))
        .map(Node::list)
        .unwrap_or_default()
        .iter()
        .filter_map(|r| {
            end = end.saturating_add(r.get("/Length", "/1")?.index()?);
            Some((end, r.get("/RunData", "/0")?.get(sheet, "/0")?))
        })
        .collect()
}

fn run_at<'t, 'a>(runs: &[(usize, &'t Node<'a>)], at: usize) -> Option<&'t Node<'a>> {
    runs.get(runs.partition_point(|(end, _)| *end <= at))
        .map(|(_, sheet)| *sheet)
}

/// A colour as a run has it: how opaque, then its grey, red, green and blue, or CMYK.
fn color(paint: Option<&Node>) -> Rgb {
    let Some(paint) = paint else {
        return Rgb([0, 0, 0]);
    };
    let color = paint.get("/Color", "/0");
    let kind = color.and_then(|c| c.get("/Type", "/0")?.num());
    let values = color
        .and_then(|c| c.get("/Values", "/1"))
        .map(Node::nums)
        .unwrap_or_default();
    match (kind, values.get(1..)) {
        (Some(0.0), Some([g, ..])) => crate::ai::gray(*g),
        (Some(1.0), Some(c @ [_, _, _, ..])) => crate::ai::rgb_of(c),
        (Some(2.0), Some(c @ [_, _, _, _, ..])) => crate::ai::cmyk(c),
        // (A gradient or a pattern.)
        _ => Rgb([128, 128, 128]),
    }
}

/// A frame: a point, a box or a path that a story is set in.
struct Frame {
    matrix: Affine2,
    /// The path its text runs along, as Bézier curves, and how far along it (in curves) the
    /// text begins.
    path: Option<(Vec<[DVec2; 4]>, f64)>,
}

impl Frame {
    fn read(frame: &Node) -> Self {
        let data = frame.get("/Data", "/2");
        let nums = |name, number| {
            data.and_then(|d| d.get(name, number))
                .map(Node::nums)
                .unwrap_or_default()
        };
        let matrix =
            <[f64; 6]>::try_from(nums("/FrameMatrix", "/2")).map_or(Affine2::IDENTITY, Affine2);
        let on_path = data.and_then(|d| d.get("/Type", "/0")?.num()) == Some(2.0);
        let curves: Vec<[DVec2; 4]> = if on_path {
            frame
                .get("/Bezier", "/1")
                .and_then(|b| b.get("/Points", "/0"))
                .map(Node::nums)
                .unwrap_or_default()
                .as_chunks()
                .0
                .iter()
                .map(|[a, b, c, d, e, f, g, h]| {
                    [
                        DVec2::new(*a, *b),
                        DVec2::new(*c, *d),
                        DVec2::new(*e, *f),
                        DVec2::new(*g, *h),
                    ]
                })
                .collect()
        } else {
            Vec::new()
        };
        let from = nums("/TextOnPathTRange", "/6").first().copied();
        Self {
            matrix,
            path: (!curves.is_empty()).then(|| (curves, from.unwrap_or(0.0).max(0.0))),
        }
    }
}

/// The point `far` along a path of curves from `from` (in curves); past its end, straight on.
fn along(curves: &[[DVec2; 4]], from: f64, far: f64) -> Option<DVec2> {
    const STEPS: usize = 32;
    let on = |c: &[DVec2; 4], t: f64| {
        let [a, b, d, e] = *c;
        let s = 1.0 - t;
        a * (s * s * s) + b * (3.0 * s * s * t) + d * (3.0 * s * t * t) + e * (t * t * t)
    };
    let last = curves.len().checked_sub(1)?;
    let first = (from as usize).min(last);
    let start = (from - first as f64).clamp(0.0, 1.0);
    let mut here = on(curves.get(first)?, start);
    if far <= 0.0 {
        return Some(here);
    }
    let mut left = far;
    let mut heading = DVec2::X;
    for (k, c) in curves.iter().enumerate().skip(first) {
        let t0 = if k == first { start } else { 0.0 };
        for i in 1..=STEPS {
            let next = on(c, t0 + (1.0 - t0) * i as f64 / STEPS as f64);
            let step = next.distance(here);
            if step > 0.0 {
                heading = (next - here) / step;
            }
            if step >= left {
                return Some(here + heading * left);
            }
            left -= step;
            here = next;
        }
    }
    Some(here + heading * left)
}

/// A vector turned by degrees, in the document's space (y down).
fn turned(v: DVec2, degrees: f64) -> DVec2 {
    if degrees == 0.0 {
        return v;
    }
    let (sin, cos) = degrees.to_radians().sin_cos();
    DVec2::new(v.x * cos - v.y * sin, v.x * sin + v.y * cos)
}

/// A stretch of a line in one style.
struct Piece {
    from: usize,
    to: usize,
    /// Where it starts and ends along the line, and how far down from it.
    x: (f64, f64),
    down: f64,
}

/// A story being read.
struct Story<'t, 'a> {
    text: Vec<u16>,
    character: Vec<(usize, &'t Node<'a>)>,
    paragraph: Vec<(usize, &'t Node<'a>)>,
    characters: &'t Styles<'t, 'a>,
    paragraphs: &'t Styles<'t, 'a>,
    frames: &'t [Option<Frame>],
    /// The first character no line has yet.
    next: usize,
    /// The lines of each frame, by its number in the document.
    lines: HashMap<usize, Vec<Line>>,
}

/// Where in a frame the text is being set.
#[derive(Clone, Copy, Default)]
struct Place {
    frame: usize,
    origin: DVec2,
    rotation: f64,
    /// From the origin, before its rotation.
    offset: DVec2,
    /// The column's width (none for text at a point).
    width: f64,
}

impl<'t, 'a> Story<'t, 'a> {
    fn size(&self, at: usize) -> f64 {
        self.characters
            .feature(run_at(&self.character, at), "/FontSize", "/1")
            .and_then(Node::num)
            .unwrap_or(12.0)
    }

    fn color(&self, at: usize) -> Rgb {
        color(
            self.characters
                .feature(run_at(&self.character, at), "/FillColor", "/53"),
        )
    }

    fn align(&self, at: usize) -> TextAlign {
        let how = self
            .paragraphs
            .feature(run_at(&self.paragraph, at), "/Justification", "/0")
            .and_then(Node::num);
        match how {
            Some(1.0) => TextAlign::Right,
            Some(2.0) => TextAlign::Center,
            _ => TextAlign::Left,
        }
    }

    /// Follow the tree of what is set down to its lines.
    fn walk(&mut self, strike: &'t Node<'a>, mut place: Place, depth: usize) {
        if depth > MAX_DEPTH {
            return;
        }
        let transform = strike.get("/Transform", "/0");
        let origin = transform
            .and_then(|t| t.get("/Origin", "/0")?.point())
            .unwrap_or_default();
        let kind = match strike.get("/StreamTag", "/99") {
            Some(Node::Word(w)) => *w,
            _ => return,
        };
        let children = strike
            .get("/Children", "/6")
            .map(Node::list)
            .unwrap_or_default();
        match kind {
            b"/F" | b"/FrameStrike" => {
                place = Place {
                    frame: strike
                        .get("/Frame", "/10")
                        .and_then(Node::index)
                        .unwrap_or(0),
                    origin,
                    rotation: transform
                        .and_then(|t| t.get("/Rotation", "/1")?.num())
                        .unwrap_or(0.0),
                    ..Place::default()
                };
            }
            b"/L" | b"/LineStrike" => {
                place.offset += origin;
                self.line(children, place);
                return;
            }
            _ => {
                place.offset += origin;
                if let Some([x0, _, x1, ..]) =
                    strike.get("/Bounds", "/1").map(Node::nums).as_deref()
                {
                    place.width = x1 - x0;
                }
            }
        }
        for child in children {
            self.walk(child, place, depth + 1);
        }
    }

    /// The pieces of a line's segments: one for each stretch in one size and colour, so far as
    /// the file says where in the line it starts.
    fn pieces(&mut self, segments: &'t [Node<'a>]) -> Vec<Piece> {
        let mut out: Vec<Piece> = Vec::new();
        for segment in segments {
            let offset = segment
                .get("/Transform", "/0")
                .and_then(|t| t.get("/Origin", "/0")?.point())
                .unwrap_or_default();
            let from = segment
                .get("/FirstCharacterIndexInSegment", "/16")
                .and_then(Node::index)
                // (Before Illustrator CS5 they only follow on from one another.)
                .unwrap_or(self.next);
            let count = segment
                .get("/Mapping", "/15")
                .and_then(|m| m.get("/CharacterCount", "/0")?.index())
                .unwrap_or(0);
            let to = from.saturating_add(count).min(self.text.len());
            if from >= to {
                continue;
            }
            self.next = to;
            let strikes: Vec<Glyphs> = segment
                .get("/Children", "/6")
                .map(Node::list)
                .unwrap_or_default()
                .iter()
                .map(|g| Glyphs::read(g, offset))
                .collect();
            // Where the characters of each strike end: a glyph for each, or (two letters can be
            // one glyph) a strike for each stretch in one style. Otherwise the segment is taken
            // whole.
            let mut end = from;
            let mut ends: Vec<usize> = strikes
                .iter()
                .map(|g| {
                    end = end.saturating_add(g.count);
                    end
                })
                .collect();
            if end != to {
                let first = self.character.partition_point(|(end, _)| *end <= from);
                ends = self
                    .character
                    .get(first..)
                    .unwrap_or_default()
                    .iter()
                    .map(|(end, _)| (*end).min(to))
                    .take_while(|end| *end < to)
                    .chain([to])
                    .take(strikes.len() + 1)
                    .collect();
            }
            if ends.len() == strikes.len() {
                let mut at = from;
                for (g, end) in strikes.iter().zip(ends) {
                    let (mut first, mut x0) = (at, g.at.x);
                    for k in at..end {
                        // What a tab sets apart stays where it is.
                        if self.text.get(k) == Some(&u16::from(b'\t'))
                            && let (Some(stop), Some(next)) =
                                (g.xs.get(k - at), g.xs.get(k - at + 1))
                        {
                            out.push(Piece {
                                from: first,
                                to: k,
                                x: (x0, g.at.x + stop),
                                down: g.at.y,
                            });
                            (first, x0) = (k + 1, g.at.x + next);
                        }
                    }
                    out.push(Piece {
                        from: first,
                        to: end,
                        x: (x0, g.at.x + g.width),
                        down: g.at.y,
                    });
                    at = end;
                }
            } else {
                let first = strikes.first().map_or(offset, |g| g.at);
                let end = strikes.last().map_or(first.x, |g| g.at.x + g.width);
                out.push(Piece {
                    from,
                    to,
                    x: (first.x, end),
                    down: first.y,
                });
            }
        }
        // Stretches that only the font tells apart are one.
        let mut joined: Vec<Piece> = Vec::with_capacity(out.len());
        for p in out {
            match joined.last_mut() {
                Some(last)
                    if last.to == p.from
                        && last.down == p.down
                        && self.size(last.from) == self.size(p.from)
                        && self.color(last.from) == self.color(p.from) =>
                {
                    last.to = p.to;
                    last.x.1 = p.x.1;
                }
                _ => joined.push(p),
            }
        }
        joined
    }

    /// The characters of a piece as they show, or nothing if none do.
    fn shown(&self, piece: &Piece) -> Option<String> {
        let text = String::from_utf16_lossy(self.text.get(piece.from..piece.to)?);
        let capitals = self
            .characters
            .feature(run_at(&self.character, piece.from), "/FontCaps", "/12")
            .and_then(Node::num)
            == Some(2.0);
        let text = text.replace('\t', "   ");
        // (The end of a paragraph, and a line break within one, are characters.)
        let text: String = text.chars().filter(|c| !c.is_control()).collect();
        let text = text.trim_end();
        (!text.trim().is_empty()).then(|| {
            if capitals {
                text.to_uppercase()
            } else {
                text.to_owned()
            }
        })
    }

    fn line(&mut self, segments: &'t [Node<'a>], place: Place) {
        let Some(Some(frame)) = self.frames.get(place.frame) else {
            return;
        };
        let pieces: Vec<(Piece, String)> = self
            .pieces(segments)
            .into_iter()
            .filter_map(|p| {
                let text = self.shown(&p)?;
                Some((p, text))
            })
            .collect();
        let alone = pieces.len() == 1;
        let mut lines = Vec::new();
        for (piece, text) in pieces {
            let size = self.size(piece.from);
            let (x0, x1) = piece.x;
            // A line in one piece hangs from where its paragraph is aligned: the point it is
            // set at, or the middle or right of its box. (Its own width can have the space it
            // was broken at in it.)
            let (align, x) = match self.align(piece.from) {
                how @ (TextAlign::Center | TextAlign::Right) if alone => {
                    let part = if how == TextAlign::Right { 1.0 } else { 0.5 };
                    let own = x0 + (x1 - x0) * part;
                    let given = place.width * part - place.offset.x;
                    let near = frame.path.is_none() && (own - given).abs() < size;
                    (how, if near { given } else { own })
                }
                _ => (TextAlign::Left, x0),
            };
            let far = place.offset + DVec2::new(x, piece.down);
            let (at, along_it) = match &frame.path {
                Some((curves, from)) => {
                    // Straight, from where it starts on its path to where it ends.
                    let far = place.offset.x + x0;
                    let (Some(a), Some(b)) = (
                        along(curves, *from, far),
                        along(curves, *from, far + (x1 - x0).max(size * 0.1)),
                    ) else {
                        continue;
                    };
                    let part = match align {
                        TextAlign::Left => 0.0,
                        TextAlign::Center => 0.5,
                        TextAlign::Right => 1.0,
                    };
                    (a.lerp(b, part), (b - a).normalize_or(DVec2::X))
                }
                None => (
                    place.origin + turned(far, place.rotation),
                    turned(DVec2::X, place.rotation),
                ),
            };
            let zero = frame.matrix.apply(DVec2::ZERO);
            // (The document's y runs down.)
            let page = |v: DVec2| DVec2::new(v.x, -v.y);
            let dir = page(frame.matrix.apply(along_it) - zero);
            let up = page(frame.matrix.apply(DVec2::new(along_it.y, -along_it.x)) - zero);
            let at = page(frame.matrix.apply(at));
            // Mirrored text comes in the right way round, in the same place.
            let mirrored = dir.perp_dot(up) < 0.0;
            let (heading, align) = match (mirrored, align) {
                (false, a) => (dir, a),
                (true, TextAlign::Left) => (-up.perp(), TextAlign::Right),
                (true, TextAlign::Right) => (-up.perp(), TextAlign::Left),
                (true, a) => (-up.perp(), a),
            };
            // (Matrices are written to five places: a turn of 30° isn't 29.9999°.)
            let scale = up.length();
            let scale = if (scale - 1.0).abs() < 1e-4 {
                1.0
            } else {
                scale
            };
            let angle = (heading.y.atan2(heading.x).to_degrees() * 1e3).round() / 1e3;
            let size = size * scale;
            if !(at.is_finite() && angle.is_finite() && size.is_finite() && size > 0.0) {
                continue;
            }
            lines.push(Line {
                text,
                at,
                size,
                // (Never minus zero.)
                angle: angle + 0.0,
                color: self.color(piece.from),
                align,
                on_path: frame.path.is_some(),
            });
        }
        self.lines.entry(place.frame).or_default().extend(lines);
    }
}

/// A strike of glyphs in a line: how many, where it starts and how wide it is, and (in newer
/// files) where each glyph starts in it, and the last ends.
struct Glyphs {
    count: usize,
    at: DVec2,
    width: f64,
    xs: Vec<f64>,
}

impl Glyphs {
    fn read(node: &Node, offset: DVec2) -> Self {
        let origin = node
            .get("/Transform", "/0")
            .and_then(|t| t.get("/Origin", "/0")?.point());
        // (Newer files have the glyphs with their places.)
        let placed = node.get("", "/21");
        let count = node
            .get("/Glyphs", "/5")
            .or_else(|| placed?.get("", "/0"))
            .map_or(0, |g| g.list().len());
        Self {
            count,
            at: offset + origin.unwrap_or_default(),
            width: node
                .get("/Bounds", "/1")
                .and_then(|b| b.list().get(2)?.num())
                .unwrap_or(0.0),
            xs: placed
                .and_then(|p| p.get("", "/1"))
                .map(Node::nums)
                .filter(|xs| xs.len() > count)
                .unwrap_or_default(),
        }
    }
}

/// The lines each frame of each story shows: by the story's number, then the frame's among
/// the story's own, as the artwork refers to them.
#[derive(Debug, Default)]
pub(crate) struct Stories(HashMap<(usize, usize), Vec<Line>>);

impl Stories {
    /// Read a text document. `None`: it isn't one Drift can read.
    pub fn read(document: &[u8]) -> Option<Self> {
        let root = Parser {
            bytes: document,
            at: 0,
        }
        .dict(0)?;
        let objects = root.get("/DocumentObjects", "/1")?;
        let characters = Styles {
            sheets: resources(&root, "/StyleSheetSet", "/5"),
            normal: objects.get("/OriginalNormalStyleFeatures", "/2"),
            features: "/6",
            parent: "/5",
        };
        let paragraphs = Styles {
            sheets: resources(&root, "/ParagraphSheetSet", "/6"),
            normal: objects.get("/OriginalNormalParagraphFeatures", "/3"),
            features: "/5",
            parent: "/6",
        };
        let frames: Vec<Option<Frame>> = resources(&root, "/TextFrameSet", "/8")
            .into_iter()
            .map(|f| f.map(Frame::read))
            .collect();
        let mut out = HashMap::new();
        for (number, object) in objects.get("/TextObjects", "/1")?.list().iter().enumerate() {
            let (Some(model), Some(view)) = (object.get("/Model", "/0"), object.get("/View", "/1"))
            else {
                continue;
            };
            let mut story = Story {
                text: match model.get("/Text", "/0") {
                    Some(Node::Str(s)) => units(s),
                    _ => continue,
                },
                character: runs(model, ("/StyleRun", "/6"), "/StyleSheet"),
                paragraph: runs(model, ("/ParagraphRun", "/5"), "/ParagraphSheet"),
                characters: &characters,
                paragraphs: &paragraphs,
                frames: &frames,
                next: 0,
                lines: HashMap::new(),
            };
            for strike in view
                .get("/Strikes", "/2")
                .map(Node::list)
                .unwrap_or_default()
            {
                story.walk(strike, Place::default(), 0);
            }
            let own = view
                .get("/Frames", "/0")
                .map(Node::list)
                .unwrap_or_default();
            for (k, frame) in own.iter().enumerate() {
                let set = frame
                    .get("/Resource", "/0")
                    .and_then(Node::index)
                    .and_then(|f| story.lines.remove(&f));
                out.insert((number, k), set.unwrap_or_default());
            }
        }
        Some(Self(out))
    }

    /// The lines of a frame, once: each is in the artwork in one place. `None` if there is no
    /// such frame.
    pub fn take(&mut self, story: usize, frame: usize) -> Option<Vec<Line>> {
        self.0.remove(&(story, frame))
    }
}
