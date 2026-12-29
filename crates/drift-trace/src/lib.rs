//! A line image to curves (#981): what a pen drew, as the lines, arcs, circles and pen curves
//! it drew, each stroke one curve along its middle.
//!
//! [`trace`] is a pure function: pixels and [`Options`] in, [`Shape`]s out, with no clock and
//! no UI. The steps, each a module:
//!
//! 1. [`ink`]: which pixels are ink (a threshold, found from the image unless given), and
//!    the strokes thinned to lines a pixel wide.
//! 2. [`graph`]: those lines as strokes between junctions and ends, so strokes that meet
//!    share a point; specks and the stubs thinning leaves are dropped.
//! 3. [`fit`]: each stroke cut at its corners, and each piece fitted with a line, an arc, a
//!    circle or pen curves, within the tolerance.
//! 4. [`tidy`]: lines nearly level or plumb made so, nearly equal radii made equal, and an
//!    arc nearly tangent to a line made tangent.
//!
//! The curves come back in the image's own pixels, x to the right and **y up** from the
//! image's lower-left corner, for the caller to place. No relations or dimensions are made.

mod fit;
mod graph;
mod ink;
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
}

impl Default for Options {
    fn default() -> Self {
        Self {
            threshold: None,
            detail: 8.0,
            smoothness: 1.5,
            straighten: 3.0,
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
    let mut ink = ink::Ink::of(image, options.threshold);
    ink.thin();
    let strokes = graph::strokes(&mut ink, options.detail);
    let mut drawing = fit::fit(&strokes, &options);
    tidy::tidy(&mut drawing, &options);
    drawing.shapes()
}

/// The middle of pixel (`x`, `y`) of an image `height` high, with y up.
fn middle(x: usize, y: usize, height: usize) -> DVec2 {
    DVec2::new(x as f64 + 0.5, height as f64 - (y as f64 + 0.5))
}

#[cfg(test)]
mod tests;
