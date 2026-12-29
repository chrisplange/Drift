//! Which pixels are ink, and the strokes thinned to a pixel wide.

use crate::Image;

/// The ink of a picture: a pixel is `true` where it is ink.
pub(crate) struct Ink {
    pub w: usize,
    pub h: usize,
    pub on: Vec<bool>,
}

/// The eight neighbours of a pixel, clockwise from the one above: N, NE, E, SE, S, SW, W, NW.
pub(crate) const AROUND: [(isize, isize); 8] = [
    (0, -1),
    (1, -1),
    (1, 0),
    (1, 1),
    (0, 1),
    (-1, 1),
    (-1, 0),
    (-1, -1),
];

/// The threshold that best parts a picture's dark pixels from its light ones (Otsu's
/// method: the split with the most variance between the two sides). A picture all of one
/// tone has no ink: `None`.
fn otsu(luma: &[u8]) -> Option<u8> {
    let mut counts = [0u64; 256];
    for v in luma {
        counts[usize::from(*v)] += 1;
    }
    let total = luma.len() as f64;
    let sum: f64 = counts
        .iter()
        .enumerate()
        .map(|(v, count)| v as f64 * *count as f64)
        .sum();
    let (mut below, mut sum_below) = (0.0, 0.0);
    let mut best: Option<(f64, usize)> = None;
    for (v, count) in counts.iter().enumerate().take(255) {
        below += *count as f64;
        sum_below += v as f64 * *count as f64;
        let above = total - below;
        if below == 0.0 || above == 0.0 {
            continue;
        }
        let gap = sum_below / below - (sum - sum_below) / above;
        let between = below * above * gap * gap;
        if best.is_none_or(|(b, _)| between > b) {
            best = Some((between, v));
        }
    }
    // (Darker than the threshold is ink: the pixels at `v` are on the dark side.)
    best.map(|(_, v)| v as u8 + 1)
}

impl Ink {
    pub fn of(image: Image<'_>, threshold: Option<u8>) -> Self {
        let (w, h) = (image.width as usize, image.height as usize);
        let on = match threshold.or_else(|| otsu(image.luma)) {
            Some(t) => image.luma.iter().map(|v| *v < t).collect(),
            None => vec![false; w * h],
        };
        Self { w, h, on }
    }

    pub fn at(&self, x: isize, y: isize) -> bool {
        x >= 0
            && y >= 0
            && (x as usize) < self.w
            && (y as usize) < self.h
            && self.on[y as usize * self.w + x as usize]
    }

    /// The neighbours of (`x`, `y`) that are ink, in [`AROUND`]'s order.
    pub fn around(&self, x: usize, y: usize) -> [bool; 8] {
        AROUND.map(|(dx, dy)| self.at(x as isize + dx, y as isize + dy))
    }

    /// Thin every stroke to a line a pixel wide along its middle (Zhang and Suen's
    /// thinning), then take out the pixels that only fill a stair's corner, so that along a
    /// stroke each pixel has two neighbours.
    pub fn thin(&mut self) {
        // Only pixels beside one taken last time can go next time.
        let mut live: Vec<usize> = (0..self.on.len()).filter(|i| self.on[*i]).collect();
        loop {
            let mut any = false;
            for pass in 0..2 {
                let mut gone = Vec::new();
                for &i in &live {
                    if !self.on[i] {
                        continue;
                    }
                    let n = self.around(i % self.w, i / self.w);
                    let count = n.iter().filter(|b| **b).count();
                    if !(2..=6).contains(&count) {
                        continue;
                    }
                    // One run of ink round it: taking it joins or parts nothing.
                    let runs = (0..8).filter(|k| !n[*k] && n[(k + 1) % 8]).count();
                    if runs != 1 {
                        continue;
                    }
                    let (north, east, south, west) = (n[0], n[2], n[4], n[6]);
                    let edge = if pass == 0 {
                        !(north && east && south) && !(east && south && west)
                    } else {
                        !(north && east && west) && !(north && south && west)
                    };
                    if edge {
                        gone.push(i);
                    }
                }
                any |= !gone.is_empty();
                for i in gone {
                    self.on[i] = false;
                }
            }
            if !any {
                break;
            }
            live.retain(|i| self.on[*i]);
        }
        self.unstair();
    }

    /// Take out a pixel that only fills the inside corner of a stair: two neighbours at
    /// right angles, which touch each other at a corner without it, and nothing on its
    /// other sides.
    fn unstair(&mut self) {
        for y in 0..self.h {
            for x in 0..self.w {
                if !self.on[y * self.w + x] {
                    continue;
                }
                let n = self.around(x, y);
                // (For each pair of sides at right angles: the two opposite sides and the
                // corner between those must be empty.)
                let corner = (0..4).any(|q| {
                    let k = 2 * q;
                    n[k] && n[(k + 2) % 8] && !n[(k + 4) % 8] && !n[(k + 6) % 8] && !n[(k + 5) % 8]
                });
                if corner {
                    self.on[y * self.w + x] = false;
                }
            }
        }
    }
}
