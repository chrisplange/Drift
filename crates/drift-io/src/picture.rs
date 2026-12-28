//! A picture file (PNG or JPEG) as pixels, for placing on a drawing: its size, the size it
//! says it prints at (a PNG's `pHYs`, a JPEG's JFIF density or EXIF resolution) and the way
//! up a camera says it goes (EXIF orientation). A JPEG's file is kept as it is, to save and
//! export without turning a photo into a PNG many times its size.
// Reads files from anywhere: bad input is an error, never a panic
// (tests/import_robustness.rs). Tests may unwrap.
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)
)]

use std::sync::Arc;

use drift_core::{DVec2, UnderlayImage};

/// Pictures with more pixels than this aren't read (64 megapixels: 256 MB as pixels).
pub const MAX_PIXELS: u64 = 64_000_000;

const MM_PER_INCH: f64 = 25.4;

/// A picture as read from a file.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    /// The pixels' size as the file stores them (before `orientation`).
    pub width: u32,
    pub height: u32,
    /// RGBA, a byte a channel (not premultiplied), rows from the top.
    pub rgba: Vec<u8>,
    /// The file itself, when it is a JPEG.
    pub jpeg: Option<Vec<u8>>,
    /// The size of a pixel across and down (of the stored pixels), where the file says.
    pub mm_per_pixel: Option<DVec2>,
    /// How the stored pixels are to be turned to stand upright, as EXIF numbers it (1 to 8;
    /// 1 is as stored).
    pub orientation: u8,
}

/// Whether a file's name says it is a picture this reads.
pub fn is_picture_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    [".png", ".jpg", ".jpeg", ".jpe", ".jfif"]
        .iter()
        .any(|ext| lower.ends_with(ext))
}

/// Whether a file starts as a PNG or a JPEG does.
pub fn is_picture(bytes: &[u8]) -> bool {
    bytes.starts_with(PNG_START) || bytes.starts_with(JPEG_START)
}

const PNG_START: &[u8] = b"\x89PNG\r\n\x1a\n";
const JPEG_START: &[u8] = &[0xff, 0xd8, 0xff];

/// Read a PNG or JPEG file (told apart by how it starts, not by its name).
pub fn read_picture(bytes: &[u8]) -> Result<Picture, String> {
    if bytes.starts_with(PNG_START) {
        read_png(bytes)
    } else if bytes.starts_with(JPEG_START) {
        read_jpeg(bytes)
    } else {
        Err("Not a PNG or JPEG picture".into())
    }
}

fn too_big(width: u32, height: u32) -> Result<(), String> {
    if width == 0 || height == 0 {
        return Err("The picture is empty".into());
    }
    if u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err(format!(
            "The picture is too big ({width} × {height} pixels; the most is {} megapixels)",
            MAX_PIXELS / 1_000_000
        ));
    }
    Ok(())
}

fn read_png(bytes: &[u8]) -> Result<Picture, String> {
    const BAD: &str = "The PNG file can't be read";
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(|_| BAD)?;
    let (width, height) = (reader.info().width, reader.info().height);
    too_big(width, height)?;
    let mm_per_pixel = reader.info().pixel_dims.and_then(|d| {
        (d.unit == png::Unit::Meter && d.xppu > 0 && d.yppu > 0)
            .then(|| DVec2::new(1000.0 / f64::from(d.xppu), 1000.0 / f64::from(d.yppu)))
    });
    let mut buf = vec![0; reader.output_buffer_size().ok_or(BAD)?];
    let info = reader.next_frame(&mut buf).map_err(|_| BAD)?;
    buf.truncate(info.buffer_size());
    let rgba: Vec<u8> = match info.color_type {
        png::ColorType::Rgba => buf,
        png::ColorType::Rgb => buf
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|c| [c[0], c[1], c[2], 255])
            .collect(),
        png::ColorType::GrayscaleAlpha => buf
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|c| [c[0], c[0], c[0], c[1]])
            .collect(),
        png::ColorType::Grayscale => buf.iter().flat_map(|g| [*g, *g, *g, 255]).collect(),
        png::ColorType::Indexed => return Err(BAD.into()),
    };
    if rgba.len() != (width as usize) * (height as usize) * 4 {
        return Err(BAD.into());
    }
    Ok(Picture {
        width,
        height,
        rgba,
        jpeg: None,
        mm_per_pixel,
        orientation: 1,
    })
}

/// The way up a JPEG file's EXIF says it goes (1: as stored, or it doesn't say).
pub(crate) fn jpeg_orientation(bytes: &[u8]) -> u8 {
    use zune_jpeg::JpegDecoder;
    use zune_jpeg::zune_core::bytestream::ZCursor;
    let mut decoder = JpegDecoder::new(ZCursor::new(bytes));
    if decoder.decode_headers().is_err() {
        return 1;
    }
    decoder
        .exif()
        .and_then(|e| exif_facts(e).orientation)
        .unwrap_or(1)
}

/// A JPEG's pixels as RGBA with its size, or `None` when it can't be read.
pub(crate) fn decode_jpeg_rgba(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    read_jpeg(bytes).ok().map(|p| (p.width, p.height, p.rgba))
}

fn read_jpeg(bytes: &[u8]) -> Result<Picture, String> {
    use zune_jpeg::JpegDecoder;
    use zune_jpeg::zune_core::bytestream::ZCursor;
    use zune_jpeg::zune_core::colorspace::ColorSpace;
    use zune_jpeg::zune_core::options::DecoderOptions;
    const BAD: &str = "The JPEG file can't be read";
    let options = DecoderOptions::default()
        .jpeg_set_out_colorspace(ColorSpace::RGBA)
        .set_max_width(1 << 16)
        .set_max_height(1 << 16);
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(bytes), options);
    decoder.decode_headers().map_err(|_| BAD)?;
    let info = decoder.info().ok_or(BAD)?;
    let (width, height) = (u32::from(info.width), u32::from(info.height));
    too_big(width, height)?;
    let exif = decoder.exif().map(|e| exif_facts(e)).unwrap_or_default();
    let jfif = jfif_mm_per_pixel(bytes);
    let rgba = decoder.decode().map_err(|_| BAD)?;
    if rgba.len() != (width as usize) * (height as usize) * 4 {
        return Err(BAD.into());
    }
    Ok(Picture {
        width,
        height,
        rgba,
        jpeg: Some(bytes.to_vec()),
        mm_per_pixel: exif.mm_per_pixel.or(jfif),
        orientation: exif.orientation.unwrap_or(1),
    })
}

/// The size of a pixel a JPEG's JFIF header gives (its first segments are walked to find
/// it): density unit 1 is dots an inch, 2 dots a centimetre (0 is only a pixel's shape).
fn jfif_mm_per_pixel(bytes: &[u8]) -> Option<DVec2> {
    let mut at = 2;
    loop {
        let head = bytes.get(at..at + 4)?;
        // (Only the application segments at the start; the picture's own follow.)
        if head[0] != 0xff || !(0xe0..=0xef).contains(&head[1]) {
            return None;
        }
        let length = usize::from(u16::from_be_bytes([head[2], head[3]]));
        let body = bytes.get(at + 4..at + 2 + length)?;
        if head[1] == 0xe0 && body.starts_with(b"JFIF\0") {
            let unit = match *body.get(7)? {
                1 => MM_PER_INCH,
                2 => 10.0,
                _ => return None,
            };
            let x = u16::from_be_bytes([*body.get(8)?, *body.get(9)?]);
            let y = u16::from_be_bytes([*body.get(10)?, *body.get(11)?]);
            return (x > 0 && y > 0).then(|| DVec2::new(unit / f64::from(x), unit / f64::from(y)));
        }
        at += 2 + length;
    }
}

#[derive(Default)]
struct ExifFacts {
    orientation: Option<u8>,
    mm_per_pixel: Option<DVec2>,
}

/// The orientation and resolution an EXIF block (a TIFF header and its first directory,
/// with or without `Exif\0\0` before it) gives.
fn exif_facts(data: &[u8]) -> ExifFacts {
    let mut facts = ExifFacts::default();
    let tiff = data.strip_prefix(b"Exif\0\0").unwrap_or(data);
    let little = match tiff.get(..2) {
        Some(b"II") => true,
        Some(b"MM") => false,
        _ => return facts,
    };
    let u16_at = |at: usize| -> Option<u32> {
        let b = tiff.get(at..at.checked_add(2)?)?;
        Some(u32::from(if little {
            u16::from_le_bytes([b[0], b[1]])
        } else {
            u16::from_be_bytes([b[0], b[1]])
        }))
    };
    let u32_at = |at: usize| -> Option<u32> {
        let b = tiff.get(at..at.checked_add(4)?)?;
        let b = [b[0], b[1], b[2], b[3]];
        Some(if little {
            u32::from_le_bytes(b)
        } else {
            u32::from_be_bytes(b)
        })
    };
    let rational = |entry: usize| -> Option<f64> {
        let at = u32_at(entry + 8)? as usize;
        let (n, d) = (u32_at(at)?, u32_at(at.checked_add(4)?)?);
        (d > 0 && n > 0).then(|| f64::from(n) / f64::from(d))
    };
    let Some(dir) = u32_at(4).map(|d| d as usize) else {
        return facts;
    };
    let Some(count) = u16_at(dir) else {
        return facts;
    };
    let (mut x, mut y, mut unit) = (None, None, 2);
    for k in 0..count as usize {
        let entry = dir + 2 + k * 12;
        let (Some(tag), Some(kind)) = (u16_at(entry), u16_at(entry + 2)) else {
            break;
        };
        match (tag, kind) {
            // Orientation, a SHORT.
            (0x0112, 3) => {
                facts.orientation = u16_at(entry + 8)
                    .filter(|o| (1..=8).contains(o))
                    .map(|o| o as u8);
            }
            // X and Y resolution, RATIONALs, and their unit, a SHORT (2 inch, 3 cm).
            (0x011a, 5) => x = rational(entry),
            (0x011b, 5) => y = rational(entry),
            (0x0128, 3) => unit = u16_at(entry + 8).unwrap_or(2),
            _ => {}
        }
    }
    let unit = match unit {
        2 => Some(MM_PER_INCH),
        3 => Some(10.0),
        _ => None,
    };
    if let (Some(x), Some(y), Some(unit)) = (x, y, unit) {
        facts.mm_per_pixel = Some(DVec2::new(unit / x, unit / y));
    }
    facts
}

impl Picture {
    /// Its size upright, in pixels: the stored size, with the sides swapped when the
    /// camera was held on its side.
    pub fn upright_pixels(&self) -> (u32, u32) {
        if self.orientation >= 5 {
            (self.height, self.width)
        } else {
            (self.width, self.height)
        }
    }

    /// Width over height, upright.
    pub fn aspect(&self) -> f64 {
        let (w, h) = self.upright_pixels();
        match self.mm_per_pixel {
            Some(mm) => {
                let (mw, mh) = if self.orientation >= 5 {
                    (mm.y, mm.x)
                } else {
                    (mm.x, mm.y)
                };
                (f64::from(w) * mw) / (f64::from(h) * mh)
            }
            None => f64::from(w) / f64::from(h),
        }
    }

    /// The width it says it prints at upright, in mm, where the file says.
    pub fn true_width(&self) -> Option<f64> {
        let mm = self.mm_per_pixel?;
        Some(if self.orientation >= 5 {
            f64::from(self.height) * mm.y
        } else {
            f64::from(self.width) * mm.x
        })
    }

    /// The picture upright and `width` wide, its lower-left corner at the origin (y up, as
    /// a drawing has it).
    pub fn image(self, width: f64) -> UnderlayImage {
        let height = width / self.aspect();
        // Where the stored pixels' top-left corner goes, and the directions their rows and
        // columns run, in a box of 1 × 1 with y down (as EXIF describes the eight ways).
        let (at, across, down): ((f64, f64), (f64, f64), (f64, f64)) = match self.orientation {
            2 => ((1.0, 0.0), (-1.0, 0.0), (0.0, 1.0)),
            3 => ((1.0, 1.0), (-1.0, 0.0), (0.0, -1.0)),
            4 => ((0.0, 1.0), (1.0, 0.0), (0.0, -1.0)),
            5 => ((0.0, 0.0), (0.0, 1.0), (1.0, 0.0)),
            6 => ((1.0, 0.0), (0.0, 1.0), (-1.0, 0.0)),
            7 => ((1.0, 1.0), (0.0, -1.0), (-1.0, 0.0)),
            8 => ((0.0, 1.0), (0.0, -1.0), (1.0, 0.0)),
            _ => ((0.0, 0.0), (1.0, 0.0), (0.0, 1.0)),
        };
        // From that box to the drawing: x by the width, y flipped and by the height.
        let place = |(x, y): (f64, f64)| DVec2::new(x * width, (1.0 - y) * height);
        let dir = |(x, y): (f64, f64)| DVec2::new(x * width, -y * height);
        UnderlayImage {
            width: self.width,
            height: self.height,
            rgba: Arc::new(self.rgba),
            at: place(at),
            across: dir(across),
            down: dir(down),
            jpeg: self.jpeg.map(Arc::new),
        }
    }
}

/// A PNG file of `rgba` pixels (`width` × `height` × 4 bytes), saying `dpi` when given.
/// Empty when the pixels aren't that many.
pub fn png_file(width: u32, height: u32, rgba: &[u8], dpi: Option<f64>) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    if let Some(dpi) = dpi {
        let ppm = (dpi / MM_PER_INCH * 1000.0).round() as u32;
        encoder.set_pixel_dims(Some(png::PixelDimensions {
            xppu: ppm,
            yppu: ppm,
            unit: png::Unit::Meter,
        }));
    }
    let written = encoder.write_header().and_then(|mut writer| {
        writer.write_image_data(rgba)?;
        writer.finish()
    });
    if written.is_err() {
        out.clear();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 2 × 1 baseline JPEG (a red pixel and a blue one, roughly), 72 dots an inch in its
    /// JFIF header, made once with an ordinary encoder.
    pub(crate) const TINY_JPEG: &[u8] = include_bytes!("../tests/fixtures/tiny.jpg");

    #[test]
    fn a_png_gives_its_pixels_and_its_print_size() {
        let rgba = [255, 0, 0, 255, 0, 255, 0, 128, 0, 0, 255, 255, 9, 9, 9, 0];
        let p = read_picture(&png_file(2, 2, &rgba, Some(254.0))).unwrap();
        assert_eq!((p.width, p.height, p.orientation), (2, 2, 1));
        assert_eq!(p.rgba, rgba);
        assert!(p.jpeg.is_none());
        // 254 dots an inch: a tenth of a millimetre a pixel.
        assert!((p.true_width().unwrap() - 0.2).abs() < 1e-9);
        assert!(
            read_picture(&png_file(2, 2, &rgba, None))
                .unwrap()
                .true_width()
                .is_none()
        );
    }

    #[test]
    fn a_jpeg_gives_its_pixels_and_keeps_its_file() {
        let p = read_picture(TINY_JPEG).unwrap();
        assert_eq!((p.width, p.height), (2, 1));
        assert_eq!(p.rgba.len(), 8);
        // Lossy, so roughly: red, then blue, both opaque.
        assert!(
            p.rgba[0] > 180 && p.rgba[2] < 90 && p.rgba[3] == 255,
            "{:?}",
            p.rgba
        );
        assert!(
            p.rgba[6] > 180 && p.rgba[4] < 90 && p.rgba[7] == 255,
            "{:?}",
            p.rgba
        );
        assert_eq!(p.jpeg.as_deref(), Some(TINY_JPEG));
        // 72 dots an inch.
        assert!((p.true_width().unwrap() - 2.0 * 25.4 / 72.0).abs() < 1e-9);
    }

    #[test]
    fn what_is_not_a_picture_is_said_so_and_never_panics() {
        assert!(read_picture(b"").is_err());
        assert!(read_picture(b"%PDF-1.4").is_err());
        assert!(read_picture(b"\x89PNG\r\n\x1a\nrubbish").is_err());
        assert!(read_picture(&[0xff, 0xd8, 0xff, 0xe0, 0, 1]).is_err());
        let whole = png_file(2, 2, &[7; 16], None);
        for cut in 0..whole.len() {
            let _ = read_picture(&whole[..cut]);
        }
        for cut in 0..TINY_JPEG.len() {
            let _ = read_picture(&TINY_JPEG[..cut]);
        }
    }

    #[test]
    fn a_picture_is_placed_upright_at_its_width() {
        let picture = |orientation| Picture {
            width: 4,
            height: 2,
            rgba: vec![0; 32],
            jpeg: None,
            mm_per_pixel: None,
            orientation,
        };
        // As stored: 4 × 2 pixels, 100 wide, so 50 high; rows run right from the top-left.
        let i = picture(1).image(100.0);
        assert_eq!(i.at, DVec2::new(0.0, 50.0));
        assert_eq!(i.across, DVec2::new(100.0, 0.0));
        assert_eq!(i.down, DVec2::new(0.0, -50.0));
        // Held on its side (6: the stored top is the upright picture's right side): 2 × 4
        // upright, so 200 high; rows run down from the top-right.
        let i = picture(6).image(100.0);
        assert_eq!(i.at, DVec2::new(100.0, 200.0));
        assert_eq!(i.across, DVec2::new(0.0, -200.0));
        assert_eq!(i.down, DVec2::new(-100.0, 0.0));
        // Upside down (3).
        let i = picture(3).image(100.0);
        assert_eq!(i.at, DVec2::new(100.0, 0.0));
        assert_eq!(i.across, DVec2::new(-100.0, 0.0));
        assert_eq!(i.down, DVec2::new(0.0, 50.0));
        // Every way fills the same box.
        for o in 1..=8 {
            let i = picture(o).image(100.0);
            let (w, h) = if o >= 5 {
                (100.0, 200.0)
            } else {
                (100.0, 50.0)
            };
            let mut b = drift_core::Bounds::EMPTY;
            i.corners().into_iter().for_each(|p| b.include(p));
            assert_eq!((b.min, b.max), (DVec2::ZERO, DVec2::new(w, h)), "{o}");
        }
    }

    #[test]
    fn exif_gives_the_way_up_and_the_resolution() {
        // A little-endian TIFF: orientation 6, 300 × 300 dots an inch.
        let mut t: Vec<u8> = b"Exif\0\0II*\0\x08\0\0\0".to_vec();
        t.extend(4u16.to_le_bytes());
        let entry = |tag: u16, kind: u16, value: u32| {
            let mut e = Vec::new();
            e.extend(tag.to_le_bytes());
            e.extend(kind.to_le_bytes());
            e.extend(1u32.to_le_bytes());
            e.extend(value.to_le_bytes());
            e
        };
        // (Offsets count from the TIFF header: 8 + 2 + 4 × 12 + 4 = 62.)
        t.extend(entry(0x0112, 3, 6));
        t.extend(entry(0x011a, 5, 62));
        t.extend(entry(0x011b, 5, 62));
        t.extend(entry(0x0128, 3, 2));
        t.extend(0u32.to_le_bytes());
        t.extend(300u32.to_le_bytes());
        t.extend(1u32.to_le_bytes());
        let facts = exif_facts(&t);
        assert_eq!(facts.orientation, Some(6));
        let mm = facts.mm_per_pixel.unwrap();
        assert!((mm.x - 25.4 / 300.0).abs() < 1e-12 && (mm.y - mm.x).abs() < 1e-12);
        // Cut short anywhere, it is passed over.
        for cut in 0..t.len() {
            let _ = exif_facts(&t[..cut]);
        }
    }
}
