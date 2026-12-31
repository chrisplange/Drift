//! A line image to curves (#981): what a pen drew, as the lines, arcs, circles and pen curves
//! it drew, each stroke one curve along its middle.
//!
//! [`trace`] is a pure function: pixels and [`Options`] in, [`Shape`]s out, with no clock and
//! no UI. The steps, each a module:
//!
//! 0. The picture is enlarged smoothly (see [`Options::finer`]), so that a stroke's soft
//!    edge places it within a pixel.
//! 1. [`ink`]: which pixels are ink (a threshold, found from the image unless given);
//!    lettering left out; ink wider than a pen (a filled shape) replaced by its outline;
//!    and the strokes thinned to lines a pixel wide.
//! 2. [`graph`]: those lines as strokes between junctions and ends, so strokes that meet
//!    share a point; specks and the stubs thinning leaves are dropped.
//! 3. [`fit`]: each stroke cut at its corners, and each piece fitted with a line, an arc, a
//!    circle or pen curves, within the tolerance.
//! 4. [`tidy`]: lines nearly level or plumb made so, nearly equal radii made equal, an arc
//!    nearly tangent to a line made tangent, and ([`symmetry`]) a part that nearly mirrors
//!    itself made to.
//!
//! The curves come back in the image's own pixels, x to the right and **y up** from the
//! image's lower-left corner, for the caller to place. No relations or dimensions are made.

mod fit;
mod graph;
mod ink;
mod symmetry;
mod tidy;

use drift_core::{DVec2, Shape};

/// A picture to trace: `width` × `height` pixels, a byte each, 0 black to 255 white, rows
/// from the top.
#[derive(Clone, Copy, Debug)]
pub struct Image<'a> {
    pub width: u32,
    pub height: u32,
    pub luma: &'a [u8],
}

/// How light each pixel of an RGBA picture (a byte a channel, not premultiplied) is on white
/// paper, as [`Image::luma`] has it.
pub fn luma_of_rgba(rgba: &[u8]) -> Vec<u8> {
    rgba.as_chunks::<4>()
        .0
        .iter()
        .map(|&[r, g, b, a]| {
            let light = 0.299 * f64::from(r) + 0.587 * f64::from(g) + 0.114 * f64::from(b);
            let a = f64::from(a) / 255.0;
            (light * a + 255.0 * (1.0 - a)).round() as u8
        })
        .collect()
}

/// How a picture is traced.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Options {
    /// Pixels darker than this are ink. `None`: found from the picture (Otsu's method).
    pub threshold: Option<u8>,
    /// Detail: strokes shorter than this (pixels) are left out, as are the stubs thinning
    /// leaves at a stroke's side.
    pub detail: f64,
    /// Smoothness: how far (pixels) a curve may lie from the middle of the stroke it stands
    /// for.
    pub smoothness: f64,
    /// Lines within this angle (degrees) of level or plumb are made so. 0: none are.
    pub straighten: f64,
    /// The widest a pen's stroke is (pixels). Wider ink is an area (a photo's dark shape, a
    /// filled symbol), traced by its outline. `None`: 12 pixels, or a fiftieth of the
    /// picture's longer side if that is more.
    pub pen: Option<f64>,
    /// Leave lettering out: runs of four or more small blots in a row (a dimension's
    /// figures, a caption).
    pub ignore_text: bool,
    /// How many times finer than its pixels the picture is traced (1 to 4). A stroke's soft
    /// edge says where it lies within a pixel: enlarged smoothly before the ink is found,
    /// lines a few pixels apart stay apart and curves come out smoother. `None`: 3 for a
    /// picture up to 1.5 megapixels, 2 up to 4, else 1.
    pub finer: Option<u32>,
    /// Notice symmetry: a part of the picture that is nearly its own mirror image about a
    /// plumb line is traced on one side and mirrored, where its two sides match; what is on
    /// one side only stays.
    pub symmetry: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            threshold: None,
            detail: 8.0,
            smoothness: 1.5,
            straighten: 3.0,
            pen: None,
            ignore_text: true,
            finer: None,
            symmetry: true,
        }
    }
}

/// Trace a line image: the curves of its strokes, in its pixels with y up (see the
/// [crate]). An image with no ink, or whose size and pixels disagree, gives none.
pub fn trace(image: Image<'_>, options: &Options) -> Vec<Shape> {
    let (w, h) = (image.width as usize, image.height as usize);
    if w == 0 || h == 0 || image.luma.len() != w * h {
        return Vec::new();
    }
    let options = Options {
        detail: options.detail.max(1.0),
        smoothness: options.smoothness.clamp(0.25, 50.0),
        straighten: options.straighten.clamp(0.0, 20.0),
        ..*options
    };
    let finer = options
        .finer
        .unwrap_or(match w * h {
            0..=1_500_000 => 3,
            1_500_001..=4_000_000 => 2,
            _ => 1,
        })
        .clamp(1, 4) as usize;
    let enlarged;
    let (image, k) = if finer > 1 {
        enlarged = enlarge(image, finer);
        let image = Image {
            width: (w * finer) as u32,
            height: (h * finer) as u32,
            luma: &enlarged,
        };
        (image, finer as f64)
    } else {
        (image, 1.0)
    };
    // Finding the ink, and the strokes in it, at the finer size; fitting them in the
    // picture's own pixels.
    let mut ink = ink::Ink::of(image, options.threshold);
    let longer = w.max(h) as f64;
    if options.ignore_text {
        // (A letter: up to a few times the shortest stroke kept, or a thirtieth of the
        // picture.)
        ink.drop_text(k * (2.5 * options.detail).max(longer / 30.0));
    }
    ink.outline_areas(k * options.pen.unwrap_or((longer / 50.0).max(12.0)).max(2.0));
    ink.thin();
    let mut strokes = graph::strokes(&mut ink, k * options.detail);
    strokes.shrink(finer);
    let plan = if options.symmetry {
        symmetry::plan(&mut strokes, options.smoothness)
    } else {
        symmetry::Plan::default()
    };
    let mut drawing = fit::fit(&strokes, &options);
    drawing.mirrors = symmetry::reflect(&mut drawing, &plan);
    tidy::tidy(&mut drawing, &options);
    drawing.shapes()
}

/// Tidy curves that were drawn, not traced (an assistant's redraw of a picture, say): ends
/// that nearly meet are made to, and then what a trace gets: lines nearly level or plumb
/// made so, lines in a row made one, arcs of nearly one radius given it. In the same pixels
/// as [`trace`], whose `smoothness` is how near "nearly" is. Lines and pen curves are tidied;
/// anything else is passed through as it is.
pub fn regularize(shapes: &[Shape], options: &Options) -> Vec<Shape> {
    let near = options.smoothness.clamp(0.25, 50.0) * 2.0;
    let mut drawing = fit::Drawing::default();
    let node = |p: DVec2, nodes: &mut Vec<DVec2>| -> usize {
        match nodes.iter().position(|q| q.distance(p) <= near) {
            Some(i) => i,
            None => {
                nodes.push(p);
                nodes.len() - 1
            }
        }
    };
    let mut passed = Vec::new();
    for shape in shapes {
        let seg = match *shape {
            Shape::Line { a, b } => {
                let (ia, ib) = (node(a, &mut drawing.nodes), node(b, &mut drawing.nodes));
                (ia != ib).then_some(fit::Seg::Line {
                    a: ia,
                    b: ib,
                    middle: (a + b) / 2.0,
                    weight: a.distance(b).max(1.0),
                })
            }
            Shape::Bezier { p } => {
                let (ia, ib) = (
                    node(p[0], &mut drawing.nodes),
                    node(p[3], &mut drawing.nodes),
                );
                // (The handles go with the ends, as far as those moved to meet others.)
                let (c1, c2) = (
                    p[1] + drawing.nodes[ia] - p[0],
                    p[2] + drawing.nodes[ib] - p[3],
                );
                Some(fit::Seg::Bezier {
                    a: ia,
                    b: ib,
                    c1,
                    c2,
                })
            }
            other => {
                passed.push(other);
                None
            }
        };
        if let Some(seg) = seg {
            let at = drawing.segs.len();
            drawing.segs.push(seg);
            drawing.seg_ranges.push(at..at + 1);
        }
    }
    tidy::tidy(&mut drawing, options);
    let mut out = drawing.shapes();
    out.extend(passed);
    out
}

/// A picture `times` as big each way, each new pixel between the old ones' middles as the
/// tones there run (bilinear).
fn enlarge(image: Image<'_>, times: usize) -> Vec<u8> {
    let (w, h) = (image.width as usize, image.height as usize);
    let at = |x: usize, y: usize| f64::from(image.luma[y * w + x]);
    // Where along a side of `n` pixels the new pixel `i` falls: the old pixel before it,
    // the one after, and how far between them.
    let place = |i: usize, n: usize| -> (usize, usize, f64) {
        let p = ((i as f64 + 0.5) / times as f64 - 0.5).clamp(0.0, (n - 1) as f64);
        let before = p.floor() as usize;
        (before, (before + 1).min(n - 1), p - before as f64)
    };
    let columns: Vec<(usize, usize, f64)> = (0..w * times).map(|x| place(x, w)).collect();
    let mut out = Vec::with_capacity(w * h * times * times);
    for y in 0..h * times {
        let (y0, y1, fy) = place(y, h);
        for &(x0, x1, fx) in &columns {
            let top = at(x0, y0) * (1.0 - fx) + at(x1, y0) * fx;
            let bottom = at(x0, y1) * (1.0 - fx) + at(x1, y1) * fx;
            out.push((top * (1.0 - fy) + bottom * fy).round() as u8);
        }
    }
    out
}

/// The middle of pixel (`x`, `y`) of an image `height` high, with y up.
fn middle(x: usize, y: usize, height: usize) -> DVec2 {
    DVec2::new(x as f64 + 0.5, height as f64 - (y as f64 + 0.5))
}

#[cfg(test)]
mod tests;
