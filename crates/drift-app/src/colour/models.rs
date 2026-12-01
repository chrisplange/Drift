//! The colour models the picker's sliders work in: HSL, RGB and OKLCH. OKLCH is OKLab
//! (Björn Ottosson, 2020) in polar form: its lightness steps look even to the eye, where
//! HSL's don't (a yellow and a blue of the same HSL lightness look nothing alike).

/// A colour model of the picker's sliders.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Model {
    #[default]
    Hsl,
    Rgb,
    Oklch,
}

/// One slider of a model: its short label, its name, its range (0 to `max`) and how many
/// decimals it is shown and typed with.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Channel {
    pub short: &'static str,
    pub name: &'static str,
    pub max: f32,
    pub decimals: usize,
}

const fn ch(short: &'static str, name: &'static str, max: f32, decimals: usize) -> Channel {
    Channel {
        short,
        name,
        max,
        decimals,
    }
}

/// The most chroma the OKLCH slider offers: a little past the most any sRGB colour has
/// (0.32, a pure blue), as CSS's `oklch()` pickers do.
pub(crate) const MAX_CHROMA: f32 = 0.37;

impl Model {
    pub(crate) const ALL: [Model; 3] = [Model::Hsl, Model::Rgb, Model::Oklch];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Model::Hsl => "HSL",
            Model::Rgb => "RGB",
            Model::Oklch => "OKLCH",
        }
    }

    pub(crate) fn key(self) -> &'static str {
        match self {
            Model::Hsl => "hsl",
            Model::Rgb => "rgb",
            Model::Oklch => "oklch",
        }
    }

    pub(crate) fn parse(s: &str) -> Option<Model> {
        Model::ALL.into_iter().find(|m| m.key() == s)
    }

    pub(crate) fn channels(self) -> [Channel; 3] {
        match self {
            Model::Hsl => [
                ch("H", "Hue (degrees)", 360.0, 0),
                ch("S", "Saturation (%)", 100.0, 0),
                ch("L", "Lightness (%)", 100.0, 0),
            ],
            Model::Rgb => [
                ch("R", "Red", 255.0, 0),
                ch("G", "Green", 255.0, 0),
                ch("B", "Blue", 255.0, 0),
            ],
            Model::Oklch => [
                ch("L", "Perceptual lightness (%)", 100.0, 1),
                ch("C", "Chroma", MAX_CHROMA, 3),
                ch("H", "Hue (degrees)", 360.0, 0),
            ],
        }
    }

    /// A colour's values in this model.
    pub(crate) fn values_of(self, c: [u8; 3]) -> [f32; 3] {
        match self {
            Model::Rgb => c.map(f32::from),
            Model::Hsl => rgb_to_hsl(c),
            Model::Oklch => rgb_to_oklch(c),
        }
    }

    /// The colour of values in this model. OKLCH values outside sRGB give the sRGB colour of
    /// the same lightness and hue with the most chroma that fits.
    pub(crate) fn colour_of(self, v: [f32; 3]) -> [u8; 3] {
        match self {
            Model::Rgb => v.map(|x| x.round().clamp(0.0, 255.0) as u8),
            Model::Hsl => hsl_to_rgb(v),
            Model::Oklch => oklch_to_rgb(v),
        }
    }
}

fn byte(x: f64) -> u8 {
    (x * 255.0).round().clamp(0.0, 255.0) as u8
}

fn rgb_to_hsl(c: [u8; 3]) -> [f32; 3] {
    let [r, g, b] = c.map(|x| f64::from(x) / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    let d = max - min;
    if d == 0.0 {
        return [0.0, 0.0, (l * 100.0) as f32];
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs());
    let h = if max == r {
        60.0 * ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    [h as f32, (s * 100.0) as f32, (l * 100.0) as f32]
}

fn hsl_to_rgb(v: [f32; 3]) -> [u8; 3] {
    let h = f64::from(v[0]).rem_euclid(360.0);
    let s = (f64::from(v[1]) / 100.0).clamp(0.0, 1.0);
    let l = (f64::from(v[2]) / 100.0).clamp(0.0, 1.0);
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0).rem_euclid(2.0) - 1.0).abs());
    let (r, g, b) = match (h / 60.0) as i64 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    [byte(r + m), byte(g + m), byte(b + m)]
}

fn to_linear(x: f64) -> f64 {
    if x <= 0.04045 {
        x / 12.92
    } else {
        ((x + 0.055) / 1.055).powf(2.4)
    }
}

fn from_linear(x: f64) -> f64 {
    if x <= 0.003_130_8 {
        x * 12.92
    } else {
        1.055 * x.powf(1.0 / 2.4) - 0.055
    }
}

fn rgb_to_oklch(c: [u8; 3]) -> [f32; 3] {
    let [r, g, b] = c.map(|x| to_linear(f64::from(x) / 255.0));
    let l = (0.412_221_470_8 * r + 0.536_332_536_3 * g + 0.051_445_992_9 * b).cbrt();
    let m = (0.211_903_498_2 * r + 0.680_699_545_1 * g + 0.107_396_956_6 * b).cbrt();
    let s = (0.088_302_461_9 * r + 0.281_718_837_6 * g + 0.629_978_700_5 * b).cbrt();
    let lightness = 0.210_454_255_3 * l + 0.793_617_785 * m - 0.004_072_046_8 * s;
    let a = 1.977_998_495_1 * l - 2.428_592_205 * m + 0.450_593_709_9 * s;
    let bb = 0.025_904_037_1 * l + 0.782_771_766_2 * m - 0.808_675_766 * s;
    let chroma = a.hypot(bb);
    // A grey has no hue: 0, as CSS gives it.
    let hue = if chroma < 1e-4 {
        0.0
    } else {
        bb.atan2(a).to_degrees().rem_euclid(360.0)
    };
    [(lightness * 100.0) as f32, chroma as f32, hue as f32]
}

/// OKLCH to linear sRGB, unclamped.
fn oklch_to_linear(l: f64, c: f64, h: f64) -> [f64; 3] {
    let (a, b) = (c * h.to_radians().cos(), c * h.to_radians().sin());
    let l_ = l + 0.396_337_777_4 * a + 0.215_803_757_3 * b;
    let m_ = l - 0.105_561_345_8 * a - 0.063_854_172_8 * b;
    let s_ = l - 0.089_484_177_5 * a - 1.291_485_548 * b;
    let (l3, m3, s3) = (l_.powi(3), m_.powi(3), s_.powi(3));
    [
        4.076_741_662_1 * l3 - 3.307_711_591_3 * m3 + 0.230_969_929_2 * s3,
        -1.268_438_004_6 * l3 + 2.609_757_401_1 * m3 - 0.341_319_396_5 * s3,
        -0.004_196_086_3 * l3 - 0.703_418_614_7 * m3 + 1.707_614_701 * s3,
    ]
}

fn in_gamut(rgb: [f64; 3]) -> bool {
    const EPS: f64 = 1e-6;
    rgb.iter().all(|x| (-EPS..=1.0 + EPS).contains(x))
}

fn oklch_to_rgb(v: [f32; 3]) -> [u8; 3] {
    let l = (f64::from(v[0]) / 100.0).clamp(0.0, 1.0);
    let c = f64::from(v[1]).max(0.0);
    let h = f64::from(v[2]);
    let mut rgb = oklch_to_linear(l, c, h);
    if !in_gamut(rgb) {
        // The most chroma that fits, at the same lightness and hue.
        let (mut lo, mut hi) = (0.0, c);
        for _ in 0..24 {
            let mid = (lo + hi) / 2.0;
            if in_gamut(oklch_to_linear(l, mid, h)) {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        rgb = oklch_to_linear(l, lo, h);
    }
    rgb.map(|x| byte(from_linear(x.clamp(0.0, 1.0))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_model_gives_back_the_colour_it_was_given() {
        let mut seed = 12345_u32;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            (seed & 0xff) as u8
        };
        for _ in 0..4000 {
            let c = [next(), next(), next()];
            for m in Model::ALL {
                assert_eq!(m.colour_of(m.values_of(c)), c, "{m:?} {c:?}");
            }
        }
        for c in [
            [0, 0, 0],
            [255, 255, 255],
            [255, 0, 0],
            [0, 0, 255],
            [128; 3],
        ] {
            for m in Model::ALL {
                assert_eq!(m.colour_of(m.values_of(c)), c, "{m:?} {c:?}");
            }
        }
    }

    #[test]
    fn known_values() {
        assert_eq!(Model::Hsl.colour_of([0.0, 100.0, 50.0]), [255, 0, 0]);
        assert_eq!(Model::Hsl.colour_of([120.0, 100.0, 25.0]), [0, 128, 0]);
        let white = Model::Oklch.values_of([255, 255, 255]);
        assert!(
            (white[0] - 100.0).abs() < 0.01 && white[1] < 1e-3,
            "{white:?}"
        );
        // CSS's oklch(62.8% 0.2577 29.23) is sRGB red.
        let red = Model::Oklch.values_of([255, 0, 0]);
        assert!((red[0] - 62.8).abs() < 0.05, "{red:?}");
        assert!((red[1] - 0.2577).abs() < 0.001, "{red:?}");
        assert!((red[2] - 29.23).abs() < 0.1, "{red:?}");
    }

    #[test]
    fn oklch_past_srgb_keeps_lightness_and_hue() {
        // A chroma no sRGB colour has, at a mid lightness: the most that fits instead.
        let c = Model::Oklch.colour_of([60.0, MAX_CHROMA, 145.0]);
        let back = Model::Oklch.values_of(c);
        assert!((back[0] - 60.0).abs() < 1.0, "{back:?}");
        assert!((back[2] - 145.0).abs() < 3.0, "{back:?}");
        assert!(back[1] < MAX_CHROMA, "{back:?}");
    }
}
