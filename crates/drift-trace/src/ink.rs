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

    /// How far each pixel is from the nearest pixel that is `from` (0 on those), measured
    /// along rows, columns and diagonals (a two-pass chamfer). Beyond the picture counts as
    /// `from` if `edge` does: a pixel on the edge is then one away.
    fn distances(&self, from: impl Fn(usize) -> bool, edge: bool) -> Vec<f32> {
        const FAR: f32 = f32::MAX / 4.0;
        const DIAGONAL: f32 = std::f32::consts::SQRT_2;
        let (w, h) = (self.w, self.h);
        let outside = if edge { 0.0 } else { FAR };
        let mut d: Vec<f32> = (0..w * h)
            .map(|i| if from(i) { 0.0 } else { FAR })
            .collect();
        let at = |d: &[f32], x: isize, y: isize| -> f32 {
            if x < 0 || y < 0 || x as usize >= w || y as usize >= h {
                outside
            } else {
                d[y as usize * w + x as usize]
            }
        };
        for y in 0..h as isize {
            for x in 0..w as isize {
                let i = y as usize * w + x as usize;
                let near = (at(&d, x - 1, y) + 1.0)
                    .min(at(&d, x, y - 1) + 1.0)
                    .min(at(&d, x - 1, y - 1) + DIAGONAL)
                    .min(at(&d, x + 1, y - 1) + DIAGONAL);
                d[i] = d[i].min(near);
            }
        }
        for y in (0..h as isize).rev() {
            for x in (0..w as isize).rev() {
                let i = y as usize * w + x as usize;
                let near = (at(&d, x + 1, y) + 1.0)
                    .min(at(&d, x, y + 1) + 1.0)
                    .min(at(&d, x + 1, y + 1) + DIAGONAL)
                    .min(at(&d, x - 1, y + 1) + DIAGONAL);
                d[i] = d[i].min(near);
            }
        }
        d
    }

    /// Ink wider than a pen `pen` pixels wide is an area, not a stroke (a photo's dark
    /// shape, a filled symbol): it is replaced by its outline, a pixel wide, which is then
    /// traced as a stroke is. Strokes that run into an area meet its outline.
    pub fn outline_areas(&mut self, pen: f64) {
        let half = (pen / 2.0) as f32;
        // Deep inside: further from paper than half a pen.
        let depth = self.distances(|i| !self.on[i], true);
        if !depth.iter().any(|d| *d > half) {
            return;
        }
        // The area: the ink within reach of its deep part (a little more than straight
        // out, to take a square corner in; a stroke that runs into it keeps all but its
        // first few pixels).
        let reach = half * 1.5 + 1.0;
        let from_deep = self.distances(|i| depth[i] > half, false);
        let area: Vec<bool> = (0..self.on.len())
            .map(|i| self.on[i] && from_deep[i] <= reach)
            .collect();
        let (w, h) = (self.w, self.h);
        let in_area = |x: isize, y: isize| {
            x >= 0
                && y >= 0
                && (x as usize) < w
                && (y as usize) < h
                && area[y as usize * w + x as usize]
        };
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                if !area[i] {
                    continue;
                }
                let (x, y) = (x as isize, y as isize);
                let edge = !in_area(x - 1, y)
                    || !in_area(x + 1, y)
                    || !in_area(x, y - 1)
                    || !in_area(x, y + 1);
                self.on[i] = edge;
            }
        }
    }

    /// Take out lettering: runs of four or more small blots close together in a row or a
    /// column (a dimension's figures, a caption, a watermark), each no bigger than `size`
    /// pixels. Three of a kind stay (three buttons in a row are not a word), as does
    /// anything that touches the drawing.
    pub fn drop_text(&mut self, size: f64) {
        // Each blot: its pixels and its box.
        struct Blot {
            pixels: Vec<usize>,
            min: (usize, usize),
            max: (usize, usize),
        }
        let mut seen = vec![false; self.on.len()];
        let mut blots: Vec<Blot> = Vec::new();
        for start in 0..self.on.len() {
            if !self.on[start] || seen[start] {
                continue;
            }
            seen[start] = true;
            let mut blot = Blot {
                pixels: vec![start],
                min: (usize::MAX, usize::MAX),
                max: (0, 0),
            };
            let mut k = 0;
            while k < blot.pixels.len() {
                let i = blot.pixels[k];
                let (x, y) = (i % self.w, i / self.w);
                blot.min = (blot.min.0.min(x), blot.min.1.min(y));
                blot.max = (blot.max.0.max(x), blot.max.1.max(y));
                for (dx, dy) in AROUND {
                    let (nx, ny) = (x as isize + dx, y as isize + dy);
                    if self.at(nx, ny) {
                        let j = ny as usize * self.w + nx as usize;
                        if !seen[j] {
                            seen[j] = true;
                            blot.pixels.push(j);
                        }
                    }
                }
                k += 1;
            }
            let side = (blot.max.0 - blot.min.0).max(blot.max.1 - blot.min.1) + 1;
            if side as f64 <= size {
                blots.push(blot);
            }
        }
        let side = |b: &Blot| ((b.max.0 - b.min.0).max(b.max.1 - b.min.1) + 1) as f64;
        // How far apart two boxes are along one axis (0 where they overlap).
        let gap = |a0: usize, a1: usize, b0: usize, b1: usize| -> f64 {
            if a1 < b0 {
                (b0 - a1) as f64
            } else if b1 < a0 {
                (a0 - b1) as f64
            } else {
                0.0
            }
        };
        // Letters of a word: side by side (or one over the other), closer than most of a
        // letter's height.
        let mut group: Vec<usize> = (0..blots.len()).collect();
        fn root(group: &mut [usize], mut i: usize) -> usize {
            while group[i] != i {
                group[i] = group[group[i]];
                i = group[i];
            }
            i
        }
        for i in 0..blots.len() {
            for j in i + 1..blots.len() {
                let (a, b) = (&blots[i], &blots[j]);
                let across = gap(a.min.0, a.max.0, b.min.0, b.max.0);
                let down = gap(a.min.1, a.max.1, b.min.1, b.max.1);
                let tall = side(a).max(side(b));
                let beside = across <= 0.6 * tall && down == 0.0;
                let stacked = down <= 0.6 * tall && across == 0.0;
                if beside || stacked {
                    let (ri, rj) = (root(&mut group, i), root(&mut group, j));
                    group[ri] = rj;
                }
            }
        }
        let mut counts = vec![0usize; blots.len()];
        for i in 0..blots.len() {
            counts[root(&mut group, i)] += 1;
        }
        for i in 0..blots.len() {
            if counts[root(&mut group, i)] >= 4 {
                for p in &blots[i].pixels {
                    self.on[*p] = false;
                }
            }
        }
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
