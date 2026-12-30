//! PDF output of [`Drawing`]s: one true-scale page each (MediaBox in points from paper mm),
//! vector paths with cubic Bézier arcs, even-odd fills, and text.
//!
//! Page content is compressed. Text is Helvetica (WinAnsi) unless the drawing has its own
//! font. Each face of that font that some text uses is embedded whole (compressed), with
//! its text written by glyph and a map back to Unicode, so it looks right anywhere and can
//! still be selected and searched; a face no text uses is left out. A font that can't be
//! embedded (its licence forbids it, or it comes from a font collection) has its text drawn
//! as outlines instead.

use std::fmt::Write as _;

use std::collections::BTreeMap;
use std::rc::Rc;

use drift_core::{DVec2, Shape};
use drift_draft::font::{DrawingFont, Face};
use drift_draft::page::{
    Align, CAP_HEIGHT, Drawing, ITALIC_SLANT, Item, PicturePrim, Prim, dash_pattern,
};

/// The drawing's font as a PDF uses it, and the glyphs used so far in each weight: glyph id
/// to its advance (ems) and the character it stands for.
struct Fonts {
    font: Rc<DrawingFont>,
    /// Embedded as fonts; otherwise text is drawn as outlines.
    embed: bool,
    used: [BTreeMap<u16, (f64, char)>; 2],
}

impl Fonts {
    fn of(pages: &[Drawing]) -> Option<Fonts> {
        let font = pages.iter().find_map(|d| d.font.clone())?;
        let embed = font.regular.embeddable() && font.bold.as_ref().is_none_or(Face::embeddable);
        Some(Fonts {
            font,
            embed,
            used: Default::default(),
        })
    }
}

const PT_PER_MM: f64 = 72.0 / drift_core::units::MM_PER_INCH;

fn n(v: f64) -> String {
    let s = format!("{v:.3}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.to_owned() }
}

fn pt(p: DVec2) -> String {
    format!("{} {}", n(p.x * PT_PER_MM), n(p.y * PT_PER_MM))
}

/// Text as a PDF string in WinAnsiEncoding (characters it lacks become close equivalents or
/// `?`).
fn pdf_string(s: &str) -> Vec<u8> {
    let mut out = vec![b'('];
    for c in s.chars() {
        let byte = match c {
            '(' | ')' | '\\' => {
                out.push(b'\\');
                c as u8
            }
            ' '..='~' => c as u8,
            '\u{a0}'..='\u{ff}' => c as u32 as u8,
            '−' | '–' => b'-',
            '—' => 0x97,
            '•' => 0x95,
            '…' => 0x85,
            'Σ' => b'S',
            _ => b'?',
        };
        out.push(byte);
    }
    out.push(b')');
    out
}

/// A PDF text string for `s`: as it is where plain ASCII, else UTF-16 with a byte-order mark.
fn actual_text(s: &str) -> String {
    if s.chars().all(|c| matches!(c, ' '..='~')) {
        return String::from_utf8_lossy(&pdf_string(s)).into_owned();
    }
    let mut hex = String::from("<FEFF");
    for unit in s.encode_utf16() {
        let _ = write!(hex, "{unit:04X}");
    }
    hex.push('>');
    hex
}

/// Cubic Bézier segments for an arc (at most 90° each).
fn arc_path(out: &mut String, center: DVec2, r: f64, start: f64, sweep: f64, move_to: bool) {
    let cubics =
        drift_core::shape::arc_cubics(center, r, start, sweep, std::f64::consts::FRAC_PI_2);
    if move_to {
        let _ = writeln!(out, "{} m", pt(cubics[0][0]));
    }
    for [_, c1, c2, end] in cubics {
        let _ = writeln!(out, "{} {} {} c", pt(c1), pt(c2), pt(end));
    }
}

fn item_ops(
    out: &mut String,
    text: &mut Vec<u8>,
    item: &Item,
    lts: f64,
    fonts: Option<&mut Fonts>,
) {
    let pen = &item.pen;
    let [r, g, b] = pen.color.0.map(|v| f64::from(v) / 255.0);
    let stroke_setup = |out: &mut String| {
        let _ = writeln!(out, "{} {} {} RG", n(r), n(g), n(b));
        let _ = writeln!(out, "{} w", n(pen.width.max(0.05) * PT_PER_MM));
        let dashes: Vec<String> = dash_pattern(pen.line_type)
            .iter()
            .map(|v| n(v * lts * PT_PER_MM))
            .collect();
        // A cropped piece starts its dashes where they were along the whole item (#258).
        let phase = if dashes.is_empty() {
            "0".to_owned()
        } else {
            n(pen.dash_offset * PT_PER_MM)
        };
        let _ = writeln!(out, "[{}] {phase} d", dashes.join(" "));
    };
    match &item.prim {
        Prim::Line(a, b) => {
            stroke_setup(out);
            let _ = writeln!(out, "{} m {} l S", pt(*a), pt(*b));
        }
        Prim::Polyline { points, closed } => {
            if points.is_empty() {
                return;
            }
            stroke_setup(out);
            let _ = writeln!(out, "{} m", pt(points[0]));
            for p in &points[1..] {
                let _ = writeln!(out, "{} l", pt(*p));
            }
            out.push_str(if *closed { "s\n" } else { "S\n" });
        }
        Prim::Circle { center, radius } => {
            stroke_setup(out);
            arc_path(out, *center, *radius, 0.0, std::f64::consts::TAU, true);
            out.push_str("s\n");
        }
        Prim::Arc {
            center,
            radius,
            start,
            sweep,
        } => {
            stroke_setup(out);
            arc_path(out, *center, *radius, *start, *sweep, true);
            out.push_str("S\n");
        }
        Prim::Ellipse { sweep, .. } => {
            stroke_setup(out);
            let pts = drift_draft::page::prim_points(&item.prim);
            for (k, p) in pts.iter().enumerate() {
                let _ = writeln!(out, "{} {}", pt(*p), if k == 0 { "m" } else { "l" });
            }
            out.push_str(if *sweep >= std::f64::consts::TAU - 1e-12 {
                "s\n"
            } else {
                "S\n"
            });
        }
        Prim::Bezier { p } => {
            stroke_setup(out);
            let _ = writeln!(out, "{} m", pt(p[0]));
            let _ = writeln!(out, "{} {} {} c", pt(p[1]), pt(p[2]), pt(p[3]));
            out.push_str("S\n");
        }
        Prim::Fill { rings, mask, .. } => {
            let (r, g, b) = if *mask { (1.0, 1.0, 1.0) } else { (r, g, b) };
            let _ = writeln!(out, "{} {} {} rg", n(r), n(g), n(b));
            for ring in rings {
                for (k, p) in ring.iter().enumerate() {
                    let _ = writeln!(out, "{} {}", pt(*p), if k == 0 { "m" } else { "l" });
                }
                out.push_str("h\n");
            }
            out.push_str("f*\n");
        }
        Prim::Text {
            at,
            height,
            angle,
            align,
            text: s,
            style,
            font: sketch,
        } => {
            let width = drift_draft::page::line_width_in(s, *height, *style, sketch.as_ref());
            let shift = match align {
                Align::Left => 0.0,
                Align::Center => width / 2.0,
                Align::Right => width,
            };
            let dir = DVec2::from_angle(*angle);
            let origin = *at - dir * shift;
            // Sketch text is written as text in the drawing's font when that is its font and
            // the PDF carries it (and its bold face, for bold text); in any other font, its
            // glyphs are filled (a PDF can only write text in a font it carries).
            if let Some(f) = sketch {
                let carried = match (f, fonts.as_deref()) {
                    (drift_core::TextFont::System(family), Some(fonts)) => {
                        fonts.embed
                            && fonts.font.regular.family == *family
                            && (!style.bold || fonts.font.bold.is_some())
                    }
                    _ => false,
                };
                if !carried {
                    let contours = drift_draft::outline::styled_text_contours(
                        s,
                        f,
                        *style,
                        *height,
                        origin,
                        angle.to_degrees(),
                    );
                    let _ = writeln!(out, "{} {} {} rg", n(r), n(g), n(b));
                    for ring in drift_draft::outline::contour_rings(&contours) {
                        for (k, p) in ring.iter().enumerate() {
                            let _ = writeln!(out, "{} {}", pt(*p), if k == 0 { "m" } else { "l" });
                        }
                        out.push_str("h\n");
                    }
                    out.push_str("f\n");
                    return;
                }
            }
            if let Some(fonts) = fonts {
                let font = fonts.font.clone();
                let face = font.face(style.bold);
                let size = height / face.cap_ratio() * PT_PER_MM;
                if !fonts.embed {
                    // Its outlines, filled.
                    let contours = drift_draft::outline::contours_in(
                        &face.data,
                        face.index,
                        s,
                        *height,
                        origin,
                        angle.to_degrees(),
                        style.tracking,
                    );
                    let contours = if style.italic {
                        drift_draft::outline::slanted(contours, origin, *angle)
                    } else {
                        contours
                    };
                    let _ = writeln!(out, "{} {} {} rg", n(r), n(g), n(b));
                    for contour in &contours {
                        let mut first = true;
                        for piece in contour {
                            match *piece {
                                Shape::Line { a, b } => {
                                    if first {
                                        let _ = writeln!(out, "{} m", pt(a));
                                    }
                                    let _ = writeln!(out, "{} l", pt(b));
                                }
                                Shape::Bezier { p } => {
                                    if first {
                                        let _ = writeln!(out, "{} m", pt(p[0]));
                                    }
                                    let _ =
                                        writeln!(out, "{} {} {} c", pt(p[1]), pt(p[2]), pt(p[3]));
                                }
                                _ => {}
                            }
                            first = false;
                        }
                        out.push_str("h\n");
                    }
                    out.push_str("f\n");
                    return;
                }
                // By glyph, in the embedded font.
                let slot = usize::from(style.bold && font.bold.is_some());
                let glyphs = face.glyphs(s);
                let mut hex = String::with_capacity(glyphs.len() * 4 + 2);
                hex.push('<');
                for ((gid, advance), ch) in glyphs.iter().zip(s.chars()) {
                    let _ = write!(hex, "{gid:04X}");
                    fonts.used[slot].entry(*gid).or_insert((*advance, ch));
                }
                hex.push('>');
                let (c, s_) = (angle.cos(), angle.sin());
                let lean = if style.italic { ITALIC_SLANT } else { 0.0 };
                // The words in plain sight too (marked content with its own text), so a tool
                // that reads the page without the font's glyph map still finds them.
                let _ = writeln!(out, "/Span << /ActualText {} >> BDC", actual_text(s));
                let _ = writeln!(
                    out,
                    "BT\n{} {} {} rg\n/F{} {} Tf\n{} Tc\n{} {} {} {} {} Tm",
                    n(r),
                    n(g),
                    n(b),
                    slot + 1,
                    n(size),
                    n(style.tracking * size),
                    n(c),
                    n(s_),
                    n(-s_ + lean * c),
                    n(c + lean * s_),
                    pt(origin)
                );
                let _ = writeln!(out, "{hex} Tj");
                out.push_str("ET\nEMC\n");
                return;
            }
            let size = height / CAP_HEIGHT * PT_PER_MM;
            let (c, s_) = (angle.cos(), angle.sin());
            let lean = if style.italic { ITALIC_SLANT } else { 0.0 };
            // Text goes straight into the byte stream (it may hold non-UTF-8 bytes).
            text.extend_from_slice(out.as_bytes());
            out.clear();
            text.extend_from_slice(
                format!(
                    "BT\n{} {} {} rg\n/{} {} Tf\n{} Tc\n{} {} {} {} {} Tm\n",
                    n(r),
                    n(g),
                    n(b),
                    if style.bold { "F2" } else { "F1" },
                    n(size),
                    n(style.tracking * size),
                    n(c),
                    n(s_),
                    n(-s_ + lean * c),
                    n(c + lean * s_),
                    pt(origin)
                )
                .as_bytes(),
            );
            text.extend_from_slice(&pdf_string(s));
            text.extend_from_slice(b" Tj\nET\n");
        }
        // (Pictures are the page's to draw: see `page_content`.)
        Prim::Insert { .. } | Prim::Picture(_) => {}
        Prim::Hatch(h) => {
            for part in item.hatch_parts(h) {
                item_ops(out, text, &part, lts, None);
            }
        }
    }
}

/// The pictures the pages draw, each kept once however often it is drawn (a view placed on
/// several sheets), in the order they are first met.
#[derive(Default)]
struct Pictures {
    /// Where a picture's pixels are kept, to its place in `list`.
    known: BTreeMap<usize, usize>,
    list: Vec<PicturePrim>,
}

/// What a page uses of the file's pictures and see-through strengths.
#[derive(Default)]
struct PageUses {
    pictures: std::collections::BTreeSet<usize>,
    /// Opacities, in 255ths.
    alphas: std::collections::BTreeSet<u8>,
}

impl Pictures {
    fn place(&mut self, p: &PicturePrim) -> usize {
        let key = std::sync::Arc::as_ptr(&p.rgba) as usize;
        *self.known.entry(key).or_insert_with(|| {
            self.list.push(p.clone());
            self.list.len() - 1
        })
    }
}

/// A picture on the page: clipped to what shows of it, at its strength, its unit square put
/// where it lies (a PDF image's rows run down from the top of that square).
fn picture_ops(out: &mut String, p: &PicturePrim, index: usize, uses: &mut PageUses) {
    if p.width == 0 || p.height == 0 || p.opacity <= 0.0 {
        return;
    }
    uses.pictures.insert(index);
    out.push_str("q\n");
    if let Some(region) = &p.region {
        for (k, q) in region.iter().enumerate() {
            let _ = writeln!(out, "{} {}", pt(*q), if k == 0 { "m" } else { "l" });
        }
        out.push_str("h W n\n");
    }
    let alpha = (p.opacity.clamp(0.0, 1.0) * 255.0).round() as u8;
    if alpha < 255 {
        uses.alphas.insert(alpha);
        let _ = writeln!(out, "/Ga{alpha} gs");
    }
    let _ = writeln!(
        out,
        "{} {} {} cm\n/Im{index} Do\nQ",
        pt(p.across),
        pt(-p.down),
        pt(p.at + p.down)
    );
}

/// How many colour components a JPEG file has (from its frame header), for the ones PDF
/// takes as they are.
fn jpeg_components(bytes: &[u8]) -> Option<u8> {
    let mut at = 2;
    loop {
        let head = bytes.get(at..at + 4)?;
        if head[0] != 0xff {
            return None;
        }
        let length = usize::from(u16::from_be_bytes([head[2], head[3]]));
        match head[1] {
            // Baseline, extended and progressive frames (what PDF's DCTDecode reads).
            0xc0..=0xc2 => return bytes.get(at + 9).copied(),
            // Other frames (lossless, arithmetic), or the scan with no frame before it.
            0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf | 0xda => return None,
            _ => at += 2 + length,
        }
    }
}

/// The objects of one picture: the image, and after it its soft mask when any of it is
/// see-through (`first` is the image's object number).
fn picture_objects(p: &PicturePrim, first: usize) -> Vec<Vec<u8>> {
    let pixels = p.rgba.as_chunks::<4>().0;
    let masked = pixels.iter().any(|px| px[3] != 255);
    let size = format!(
        "/Type /XObject /Subtype /Image /Width {} /Height {} /BitsPerComponent 8",
        p.width, p.height
    );
    let mask = if masked {
        format!(" /SMask {} 0 R", first + 1)
    } else {
        String::new()
    };
    // A grey or RGB JPEG goes in as the file it is.
    let as_file = p.jpeg.as_ref().and_then(|file| {
        let space = match jpeg_components(file)? {
            1 => "/DeviceGray",
            3 => "/DeviceRGB",
            _ => return None,
        };
        let mut out = format!(
            "<< {size} /ColorSpace {space} /Filter /DCTDecode /Length {} >>\nstream\n",
            file.len()
        )
        .into_bytes();
        out.extend_from_slice(file);
        out.extend_from_slice(b"\nendstream");
        Some(out)
    });
    let image = as_file.unwrap_or_else(|| {
        let rgb: Vec<u8> = pixels.iter().flat_map(|px| [px[0], px[1], px[2]]).collect();
        stream(&format!("{size} /ColorSpace /DeviceRGB{mask}"), &rgb)
    });
    let mut out = vec![image];
    if masked {
        let alpha: Vec<u8> = pixels.iter().map(|px| px[3]).collect();
        out.push(stream(&format!("{size} /ColorSpace /DeviceGray"), &alpha));
    }
    out
}

/// The content stream of one page.
fn page_content(
    d: &Drawing,
    mut fonts: Option<&mut Fonts>,
    pictures: &mut Pictures,
) -> (Vec<u8>, PageUses) {
    let d = &d.exploded();
    let mut uses = PageUses::default();
    let mut bytes = Vec::new();
    let mut out = String::from("1 J 1 j\n");
    // Runs of items seen through the same window share a clip.
    let mut clipping: Option<drift_core::Bounds> = None;
    for item in &d.items {
        if item.clip != clipping {
            if clipping.is_some() {
                out.push_str("Q\n");
            }
            if let Some(c) = item.clip {
                let size = c.max - c.min;
                let _ = writeln!(
                    out,
                    "q {} {} {} re W n",
                    pt(c.min),
                    n(size.x * PT_PER_MM),
                    n(size.y * PT_PER_MM)
                );
            }
            clipping = item.clip;
        }
        if let Prim::Picture(p) = &item.prim {
            let index = pictures.place(p);
            picture_ops(&mut out, p, index, &mut uses);
            continue;
        }
        item_ops(
            &mut out,
            &mut bytes,
            item,
            d.line_type_scale,
            fonts.as_deref_mut(),
        );
    }
    if clipping.is_some() {
        out.push_str("Q\n");
    }
    bytes.extend_from_slice(out.as_bytes());
    (bytes, uses)
}

/// A stream object, compressed.
fn stream(dict: &str, data: &[u8]) -> Vec<u8> {
    let packed = miniz_oxide::deflate::compress_to_vec_zlib(data, 6);
    let mut out = format!(
        "<< {dict} /Filter /FlateDecode /Length {} >>\nstream\n",
        packed.len()
    )
    .into_bytes();
    out.extend_from_slice(&packed);
    out.extend_from_slice(b"\nendstream");
    out
}

/// A name PDF accepts for a font: its family without spaces or odd characters.
fn font_name(face: &Face, bold: bool) -> String {
    let base: String = face
        .family
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    let base = if base.is_empty() {
        "Font".to_owned()
    } else {
        base
    };
    if bold { format!("{base}-Bold") } else { base }
}

/// The font dictionary a page's text names (`/F1`, `/F2`): a composite font whose codes are
/// glyph ids, pointing at the objects [`font_objects`] writes from `first` on.
fn type0(face: &Face, bold: bool, first: usize) -> Vec<u8> {
    format!(
        "<< /Type /Font /Subtype /Type0 /BaseFont /{} /Encoding /Identity-H \
         /DescendantFonts [{} 0 R] /ToUnicode {} 0 R >>",
        font_name(face, bold),
        first,
        first + 3
    )
    .into_bytes()
}

/// The four objects behind an embedded face, numbered from `first`: the font by glyph id
/// with the widths of the glyphs used, its descriptor, the font file, and the map from
/// glyph back to character.
fn font_objects(
    face: &Face,
    bold: bool,
    first: usize,
    used: &BTreeMap<u16, (f64, char)>,
) -> Vec<Vec<u8>> {
    let name = font_name(face, bold);
    let widths: String = used
        .iter()
        .map(|(gid, (advance, _))| format!("{gid} [{}]", n(advance * 1000.0)))
        .collect::<Vec<_>>()
        .join(" ");
    let (kind, map) = if face.cff {
        ("CIDFontType0", "")
    } else {
        ("CIDFontType2", " /CIDToGIDMap /Identity")
    };
    let descendant = format!(
        "<< /Type /Font /Subtype /{kind} /BaseFont /{name} \
         /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> \
         /FontDescriptor {} 0 R /DW 500 /W [{widths}]{map} >>",
        first + 1
    );
    let (ascent, descent) = face.extent();
    let file_key = if face.cff { "FontFile3" } else { "FontFile2" };
    let descriptor = format!(
        "<< /Type /FontDescriptor /FontName /{name} /Flags 4 \
         /FontBBox [-1000 {} 2000 {}] /ItalicAngle 0 /Ascent {} /Descent {} /CapHeight {} \
         /StemV {} /{file_key} {} 0 R >>",
        n(-descent * 1000.0 - 200.0),
        n(ascent * 1000.0 + 200.0),
        n(ascent * 1000.0),
        n(-descent * 1000.0),
        n(face.cap_ratio() * 1000.0),
        if bold { 140 } else { 80 },
        first + 2
    );
    let file = if face.cff {
        stream("/Subtype /OpenType", &face.data)
    } else {
        stream(&format!("/Length1 {}", face.data.len()), &face.data)
    };
    // Glyph ids back to text, so the PDF can be searched and copied from.
    let mut cmap = String::from(
        "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n\
         /CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n\
         /CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n\
         1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n",
    );
    let pairs: Vec<(u16, char)> = used.iter().map(|(gid, (_, ch))| (*gid, *ch)).collect();
    for block in pairs.chunks(100) {
        let _ = writeln!(cmap, "{} beginbfchar", block.len());
        for (gid, ch) in block {
            let mut units = [0u16; 2];
            let code: String = ch
                .encode_utf16(&mut units)
                .iter()
                .map(|u| format!("{u:04X}"))
                .collect();
            let _ = writeln!(cmap, "<{gid:04X}> <{code}>");
        }
        cmap.push_str("endbfchar\n");
    }
    cmap.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");
    vec![
        descendant.into_bytes(),
        descriptor.into_bytes(),
        file,
        stream("", cmap.as_bytes()),
    ]
}

/// For tests: a PDF's bytes with every compressed stream inflated in place, to search page
/// content as written. Not a PDF any more.
#[doc(hidden)]
pub fn inflated(pdf: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(pdf.len());
    let mut rest = pdf;
    let find = |hay: &[u8], needle: &[u8]| hay.windows(needle.len()).position(|w| w == needle);
    while let Some(start) = find(rest, b"stream\n") {
        let body = start + b"stream\n".len();
        let Some(len) = find(&rest[body..], b"\nendstream") else {
            break;
        };
        out.extend_from_slice(&rest[..body]);
        let data = &rest[body..body + len];
        match miniz_oxide::inflate::decompress_to_vec_zlib(data) {
            Ok(plain) => out.extend_from_slice(&plain),
            Err(_) => out.extend_from_slice(data),
        }
        out.extend_from_slice(b"\nendstream");
        rest = &rest[body + len + b"\nendstream".len()..];
    }
    out.extend_from_slice(rest);
    out
}

/// For tests: [`inflated`] as text.
#[doc(hidden)]
pub fn searchable(pdf: &[u8]) -> String {
    String::from_utf8_lossy(&inflated(pdf)).into_owned()
}

/// Say which sheets `pages` are, where they are any: each page's label is its sheet's number,
/// and with more than one page there is a bookmark for each sheet, shown as the file opens.
/// (The bookmarks come after every other object, so no other's place changes.)
fn name_pages(objects: &mut Vec<Vec<u8>>, pages: &[Drawing], page_ids: &[usize]) {
    let sheets: Vec<(usize, &drift_draft::page::PageName)> = pages
        .iter()
        .zip(page_ids)
        .filter_map(|(d, id)| Some((*id, d.sheet.as_ref()?)))
        .collect();
    if sheets.is_empty() {
        return;
    }
    let mut labels = String::new();
    for (i, d) in pages.iter().enumerate() {
        let _ = match &d.sheet {
            Some(s) => write!(labels, " {i} << /P {} >>", actual_text(&s.label)),
            None => write!(labels, " {i} << /S /D /St {} >>", i + 1),
        };
    }
    let mut more = format!(" /PageLabels << /Nums [{labels} ] >>");
    if pages.len() > 1 {
        let root = objects.len() + 1;
        let (first, last) = (root + 1, root + sheets.len());
        let _ = write!(more, " /Outlines {root} 0 R /PageMode /UseOutlines");
        objects.push(
            format!(
                "<< /Type /Outlines /First {first} 0 R /Last {last} 0 R /Count {} >>",
                sheets.len()
            )
            .into_bytes(),
        );
        for (k, (page, sheet)) in sheets.iter().enumerate() {
            let id = first + k;
            let mut item = format!(
                "<< /Title {} /Parent {root} 0 R /Dest [{page} 0 R /Fit]",
                actual_text(&sheet.title)
            );
            if id > first {
                let _ = write!(item, " /Prev {} 0 R", id - 1);
            }
            if id < last {
                let _ = write!(item, " /Next {} 0 R", id + 1);
            }
            item.push_str(" >>");
            objects.push(item.into_bytes());
        }
    }
    if let Some(catalog) = objects.first_mut() {
        *catalog = format!("<< /Type /Catalog /Pages 2 0 R{more} >>").into_bytes();
    }
}

/// Write drawings as a PDF, one page each.
pub fn write(pages: &[Drawing], title: &str) -> Vec<u8> {
    let mut fonts = Fonts::of(pages);
    // The pages first, to know which glyphs of each face they use.
    let mut pictures = Pictures::default();
    let contents: Vec<(Vec<u8>, PageUses)> = pages
        .iter()
        .map(|d| page_content(d, fonts.as_mut(), &mut pictures))
        .collect();
    let embedded = fonts.as_ref().filter(|f| f.embed).map(|f| f.font.clone());
    // A face no text uses is left out (#601): the regular face (slot 0), and the bold face
    // (slot 1), which bold text falls back from to the regular one when there is none.
    let used = |slot: usize| fonts.as_ref().is_some_and(|f| !f.used[slot].is_empty());
    let regular_used = embedded.is_some() && used(0);
    let bold_used = embedded.as_ref().is_some_and(|f| f.bold.is_some()) && used(1);
    // What the pages' /F1 and /F2 are: Helvetica when nothing is embedded; else the face
    // each stands for, when it is used (with no bold face, /F2 is the regular one).
    let (f1, f2) = match &embedded {
        None => (true, true),
        Some(font) if font.bold.is_some() => (regular_used, bold_used),
        Some(_) => (regular_used, regular_used),
    };
    // The objects behind the embedded faces come after the pages: the regular face's four,
    // then the bold face's.
    let after_pages = 6 + 2 * pages.len();
    let bold_first = after_pages + if regular_used { 4 } else { 0 };
    // The pictures come after the embedded faces: each its image, then its soft mask if it
    // has one.
    let mut picture_first = Vec::with_capacity(pictures.list.len());
    let mut next = bold_first + if bold_used { 4 } else { 0 };
    let picture_objects: Vec<Vec<Vec<u8>>> = pictures
        .list
        .iter()
        .map(|p| {
            let objects = picture_objects(p, next);
            picture_first.push(next);
            next += objects.len();
            objects
        })
        .collect();
    let mut objects: Vec<Vec<u8>> = Vec::new();
    // 1: catalog, 2: pages, 3: font, 4: info, 5: bold font; then per page: page, content.
    let page_ids: Vec<usize> = (0..pages.len()).map(|i| 6 + 2 * i).collect();
    objects.push(b"<< /Type /Catalog /Pages 2 0 R >>".to_vec());
    let kids: Vec<String> = page_ids.iter().map(|id| format!("{id} 0 R")).collect();
    objects.push(
        format!(
            "<< /Type /Pages /Kids [{}] /Count {} >>",
            kids.join(" "),
            pages.len()
        )
        .into_bytes(),
    );
    // An embedded face nothing uses is a null object, and no page names it.
    objects.push(match &embedded {
        Some(font) if regular_used => type0(&font.regular, false, after_pages),
        Some(_) => b"null".to_vec(),
        None => {
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"
                .to_vec()
        }
    });
    let mut info = b"<< /Producer (Drift) /Title ".to_vec();
    info.extend_from_slice(actual_text(title).as_bytes());
    info.extend_from_slice(b" >>");
    objects.push(info);
    objects.push(match &embedded {
        // Without a bold face, bold text is set in the regular face.
        Some(font) => match &font.bold {
            Some(bold) if bold_used => type0(bold, true, bold_first),
            Some(_) => b"null".to_vec(),
            None if regular_used => type0(&font.regular, false, after_pages),
            None => b"null".to_vec(),
        },
        None => b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>"
            .to_vec(),
    });
    let mut names = String::new();
    if f1 {
        names.push_str(" /F1 3 0 R");
    }
    if f2 {
        names.push_str(" /F2 5 0 R");
    }
    for ((d, (content, uses)), id) in pages.iter().zip(&contents).zip(&page_ids) {
        // A page's pictures, and the strengths it draws them at, by name.
        let mut more = String::new();
        if !uses.pictures.is_empty() {
            more.push_str(" /XObject <<");
            for k in &uses.pictures {
                let _ = write!(more, " /Im{k} {} 0 R", picture_first[*k]);
            }
            more.push_str(" >>");
        }
        if !uses.alphas.is_empty() {
            more.push_str(" /ExtGState <<");
            for a in &uses.alphas {
                let _ = write!(more, " /Ga{a} << /ca {} >>", n(f64::from(*a) / 255.0));
            }
            more.push_str(" >>");
        }
        objects.push(
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {} {}] /Contents {} 0 R \
                 /Resources << /Font <<{names} >>{more} >> >>",
                n(d.size.x * PT_PER_MM),
                n(d.size.y * PT_PER_MM),
                id + 1
            )
            .into_bytes(),
        );
        objects.push(stream("", content));
    }
    if let (Some(font), Some(fonts)) = (&embedded, &fonts) {
        if regular_used {
            objects.extend(font_objects(
                &font.regular,
                false,
                after_pages,
                &fonts.used[0],
            ));
        }
        if let Some(bold) = &font.bold
            && bold_used
        {
            objects.extend(font_objects(bold, true, bold_first, &fonts.used[1]));
        }
    }
    for (first, of_one) in picture_first.iter().zip(picture_objects) {
        // (Numbered before the pages were written: the faces before them are four objects
        // each.)
        debug_assert_eq!(objects.len() + 1, *first);
        objects.extend(of_one);
    }
    name_pages(&mut objects, pages, &page_ids);
    // OpenType font files in a PDF need version 1.6.
    let mut out = if regular_used || bold_used {
        b"%PDF-1.6\n%\xe2\xe3\xcf\xd3\n".to_vec()
    } else {
        b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec()
    };
    let mut offsets = Vec::new();
    for (i, obj) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
        out.extend_from_slice(obj);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref = out.len();
    out.extend_from_slice(
        format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes(),
    );
    for o in offsets {
        out.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R /Info 4 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objects.len() + 1
        )
        .as_bytes(),
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use drift_core::Bounds;
    use drift_draft::page::Pen;

    /// A red line, a blue fill, green text and a mask, in a sheet's colours.
    fn coloured(colours: drift_core::SheetColours) -> Drawing {
        use drift_core::Rgb;
        let mut d = Drawing::new(DVec2::new(100.0, 100.0));
        d.layer(drift_draft::page::LayerInfo {
            name: "Walls".into(),
            color: Rgb([255, 0, 0]),
            width: 0.35,
            line_type: drift_core::LineType::Continuous,
        });
        let pen = |c| Pen::new(0.35).with_color(Rgb(c));
        d.line("Walls", pen([255, 0, 0]), DVec2::ZERO, DVec2::splat(50.0));
        d.filled_rect("Walls", pen([0, 0, 255]), DVec2::ZERO, DVec2::splat(20.0));
        d.text(
            "Walls",
            pen([0, 200, 0]),
            DVec2::splat(30.0),
            3.5,
            Align::Left,
            "Ø6",
        );
        d.push(
            "Walls",
            pen([0, 0, 255]),
            Prim::Fill {
                rings: vec![vec![DVec2::ZERO, DVec2::X, DVec2::ONE]],
                triangles: vec![[DVec2::ZERO, DVec2::X, DVec2::ONE]],
                mask: true,
            },
        );
        d.set_colours(colours);
        d
    }

    #[test]
    fn writes_a_sheets_colours() {
        let content = |colours| {
            let pdf = write(&[coloured(colours)], "Colours");
            let parsed = lopdf::Document::load_mem(&pdf).expect("a valid PDF");
            let page = *parsed.get_pages().values().next().expect("a page");
            String::from_utf8_lossy(&parsed.get_page_content(page)).into_owned()
        };
        let colour = content(drift_core::SheetColours::Colour);
        assert!(
            colour.contains("1 0 0 RG") && colour.contains("0 0 1 rg"),
            "{colour}"
        );
        // Greyscale: red's grey (76) for the line, blue's (29) for the fill.
        let grey = content(drift_core::SheetColours::Greyscale);
        let g = |v: u8| n(f64::from(v) / 255.0);
        assert!(grey.contains(&format!("{0} {0} {0} RG", g(76))), "{grey}");
        assert!(grey.contains(&format!("{0} {0} {0} rg", g(29))), "{grey}");
        assert!(!grey.contains("1 0 0 RG") && !grey.contains("0 0 1 rg"));
        // Black & white: black lines and text, the fill grey, the mask white.
        let mono = content(drift_core::SheetColours::BlackWhite);
        assert!(mono.contains("0 0 0 RG") && !mono.contains(&format!("{0} {0} {0} RG", g(76))));
        assert!(mono.contains(&format!("{0} {0} {0} rg", g(29))), "{mono}");
        assert!(
            mono.contains("0 0 0 rg") && mono.contains("1 1 1 rg"),
            "{mono}"
        );
    }

    #[test]
    fn the_model_on_a_page_fitted_to_it() {
        let page = crate::svg::tests::model().fitted(5.0);
        let pdf = write(&[page], "Model");
        let parsed = lopdf::Document::load_mem(&pdf).expect("a valid PDF");
        assert_eq!(parsed.get_pages().len(), 1);
        // 110 × 60 mm in points.
        let text = String::from_utf8_lossy(&pdf);
        assert!(text.contains("/MediaBox [0 0 311.811 170.079]"), "{text}");
        let page = *parsed.get_pages().values().next().expect("a page");
        let content = String::from_utf8_lossy(&parsed.get_page_content(page)).into_owned();
        // The outline's first corner at (5, 5) mm.
        assert!(content.contains("14.173 14.173 m"), "{content}");
    }

    #[test]
    fn writes_a_valid_true_scale_pdf() {
        let mut d = Drawing::new(DVec2::new(297.0, 210.0));
        let window = Some(Bounds {
            min: DVec2::splat(10.0),
            max: DVec2::new(287.0, 200.0),
        });
        d.line("frame", Pen::new(0.7), DVec2::ZERO, DVec2::new(25.4, 0.0));
        d.items.push(Item {
            layer: "geometry".into(),
            pen: Pen::new(0.35),
            prim: Prim::Circle {
                center: DVec2::new(50.0, 50.0),
                radius: 10.0,
            },
            clip: window,
            hatch: false,
            group: None,
        });
        d.text(
            "notes",
            Pen::new(0.25),
            DVec2::new(20.0, 20.0),
            3.5,
            Align::Center,
            "Ø6 (THRU) ±0.1 − Σ",
        );
        let pdf = write(&[d.clone(), d], "Plate");
        let plain = inflated(&pdf);
        let text = String::from_utf8_lossy(&plain);
        assert!(text.starts_with("%PDF-1.4"));
        assert!(text.contains("/MediaBox [0 0 841.89 595.276]"));
        assert!(text.contains("/Count 2"));
        // 25.4 mm is exactly 72 pt.
        assert!(text.contains("0 0 m 72 0 l S"));
        assert!(text.contains("re W n"));
        // Escaped parentheses and WinAnsi bytes for Ø (0xD8) and ± (0xB1).
        let needle = b"(\xd86 \\(THRU\\) \xb10.1 - S) Tj";
        assert!(plain.windows(needle.len()).any(|w| w == needle));
        // The xref offsets point at the objects (byte offsets: the file isn't UTF-8).
        let find = |needle: &[u8]| pdf.windows(needle.len()).rposition(|w| w == needle);
        let tail = find(b"startxref\n").unwrap() + b"startxref\n".len();
        let line = |at: usize| {
            let end = pdf[at..].iter().position(|b| *b == b'\n').unwrap() + at;
            String::from_utf8(pdf[at..end].to_vec()).unwrap()
        };
        let xref_at: usize = line(tail).parse().unwrap();
        assert!(pdf[xref_at..].starts_with(b"xref"));
        for k in 1..=7 {
            // Entry k starts 20 bytes per entry after "xref\n0 N\n" and the free entry.
            let header = line(xref_at + 5).len() + 1;
            let entry = xref_at + 5 + header + 20 * k;
            let offset: usize = line(entry)[..10].parse().unwrap();
            assert!(
                pdf[offset..].starts_with(format!("{k} 0 obj").as_bytes()),
                "object {k}"
            );
        }
    }
}

#[cfg(test)]
mod font_tests {
    use super::*;
    use drift_draft::page::{Pen, TextStyle};

    fn page(font: Option<Rc<DrawingFont>>) -> Drawing {
        // Measured in the same font it is written in, as the app does.
        drift_draft::font::set_drawing_font(font.clone());
        let mut d = Drawing::new(DVec2::new(210.0, 148.0));
        d.font = font;
        d.styled_text(
            "notes",
            Pen::new(0.25),
            DVec2::new(20.0, 100.0),
            5.0,
            Align::Left,
            TextStyle::REGULAR,
            "Mounting plate Ø12",
        );
        d.styled_text(
            "notes",
            Pen::new(0.25),
            DVec2::new(190.0, 80.0),
            3.0,
            Align::Right,
            TextStyle::BOLD.tracked(0.1),
            "SHEET 01",
        );
        drift_draft::font::set_drawing_font(None);
        d
    }

    fn ubuntu() -> Face {
        Face::new(drift_draft::outline::builtin_font(false), 0).expect("the built-in sans")
    }

    #[test]
    fn the_drawing_font_is_embedded_and_its_text_can_be_read_back() {
        let font = Rc::new(DrawingFont {
            regular: ubuntu(),
            bold: None,
        });
        let pdf = write(&[page(Some(font.clone()))], "Fonts");
        let text = searchable(&pdf);
        assert!(text.starts_with("%PDF-1.6"));
        assert!(text.contains("/Subtype /Type0") && text.contains("/CIDFontType2"));
        assert!(text.contains("/BaseFont /Ubuntu") && text.contains("/FontFile2"));
        assert!(!text.contains("/Helvetica"), "no stand-in font");
        // Bold without a bold face: the regular face, as it is (no stroke).
        assert!(!text.contains("2 Tr") && !text.contains(" RG "));
        // The font file is in there whole, compressed: it comes back byte for byte.
        let parsed = lopdf::Document::load_mem(&pdf).expect("a PDF another reader accepts");
        let file = parsed
            .objects
            .values()
            .filter_map(|o| o.as_stream().ok())
            .find(|s| s.dict.has(b"Length1"))
            .expect("the font file");
        let unpacked = file.decompressed_content().expect("inflates");
        assert_eq!(unpacked.len(), font.regular.data.len());
        assert_eq!(unpacked, **font.regular.data);
        // Selecting or searching the text gives the words back, Ø included.
        let words = parsed.extract_text(&[1]).expect("text extraction");
        assert!(words.contains("Mounting plate Ø12"), "{words:?}");
        assert!(words.contains("SHEET 01"), "{words:?}");
        // And plain in the page, for a reader that doesn't use the glyph map.
        assert!(text.contains("/ActualText (SHEET 01)"));
        assert!(text.contains("/ActualText <FEFF"), "Ø is written as UTF-16");
        // Only the glyphs used have widths listed.
        let used: std::collections::BTreeSet<char> = "Mounting plate Ø12SHEET 01".chars().collect();
        let map = parsed
            .objects
            .values()
            .filter_map(|o| o.as_stream().ok())
            .filter_map(|s| s.decompressed_content().ok())
            .map(|c| String::from_utf8_lossy(&c).into_owned())
            .find(|c| c.contains("beginbfchar"))
            .expect("the glyph to character map");
        assert!(
            map.contains(&format!("{} beginbfchar", used.len())),
            "{map}"
        );
    }

    #[test]
    fn a_font_that_may_not_be_embedded_is_drawn_as_outlines() {
        let mut face = ubuntu();
        face.restricted = true;
        let font = Rc::new(DrawingFont {
            regular: face,
            bold: None,
        });
        let pdf = write(&[page(Some(font))], "Fonts");
        let text = searchable(&pdf);
        assert!(text.starts_with("%PDF-1.4"));
        assert!(!text.contains("/FontFile2") && !text.contains("Tj"));
        // Curves and closed paths instead, filled (bold too: never stroked).
        assert!(
            text.matches(" c\n").count() > 50 && text.contains("h\nf\n") && !text.contains(" B\n")
        );
        assert!(lopdf::Document::load_mem(&pdf).is_ok());
        // And with no drawing font at all, nothing has changed: Helvetica by name.
        let plain = write(&[page(None)], "Fonts");
        let text = searchable(&plain);
        assert!(text.starts_with("%PDF-1.4") && text.contains("/BaseFont /Helvetica"));
        assert!(text.contains("(Mounting plate \u{fffd}12) Tj") || text.contains("12) Tj"));
    }

    /// #601: a face no text uses is left out, and page content is compressed. One line and
    /// no text is a small file; regular text alone carries the regular face, not the bold.
    #[test]
    fn faces_no_text_uses_are_left_out() {
        let font = Rc::new(DrawingFont {
            regular: ubuntu(),
            // (The built-in mono face stands in for a bold one.)
            bold: Some(Face::new(drift_draft::outline::builtin_font(true), 0).unwrap()),
        });
        let mut line = Drawing::new(DVec2::new(420.0, 297.0));
        line.font = Some(font.clone());
        line.line(
            "lines",
            Pen::new(0.35),
            DVec2::new(20.0, 20.0),
            DVec2::new(200.0, 20.0),
        );
        let pdf = write(std::slice::from_ref(&line), "Line");
        assert!(pdf.len() < 20_000, "{} bytes", pdf.len());
        let text = String::from_utf8_lossy(&pdf);
        assert!(!text.contains("/FontFile") && !text.contains("/Font <<  >>"));
        assert!(
            text.contains("/Filter /FlateDecode"),
            "page content compressed"
        );
        assert!(!text.contains(" l S"), "no plain page ops");
        let parsed = lopdf::Document::load_mem(&pdf).expect("a PDF another reader accepts");
        let content = parsed.get_page_content(parsed.page_iter().next().unwrap());
        assert!(
            String::from_utf8_lossy(&content).contains(" l S"),
            "the line, inflated"
        );

        // Regular text only: the regular face is in, the bold isn't, and it reads back.
        let mut d = line.clone();
        drift_draft::font::set_drawing_font(Some(font.clone()));
        d.styled_text(
            "notes",
            Pen::new(0.25),
            DVec2::new(20.0, 100.0),
            5.0,
            Align::Left,
            TextStyle::REGULAR,
            "Plate",
        );
        drift_draft::font::set_drawing_font(None);
        let pdf = write(&[d], "Text");
        let text = String::from_utf8_lossy(&pdf);
        assert_eq!(text.matches("/FontFile2").count(), 1, "one face");
        assert!(text.contains("/BaseFont /Ubuntu") && !text.contains("Bold"));
        let parsed = lopdf::Document::load_mem(&pdf).unwrap();
        let words = parsed.extract_text(&[1]).expect("text extraction");
        assert!(words.contains("Plate"), "{words:?}");
    }

    /// A page that is a sheet, of the words "`title`".
    fn named(label: &str, title: &str) -> Drawing {
        let mut d = Drawing::new(DVec2::new(297.0, 210.0));
        let pen = Pen::new(0.25);
        d.text("notes", pen, DVec2::splat(20.0), 3.5, Align::Left, "HERE");
        d.sheet = Some(drift_draft::page::PageName {
            label: label.into(),
            title: title.into(),
        });
        d
    }

    /// A PDF text string as text.
    fn said(o: &lopdf::Object) -> String {
        let bytes = o.as_str().unwrap();
        match bytes.strip_prefix(b"\xfe\xff") {
            Some(wide) => {
                let units = wide.chunks(2).map(|c| u16::from_be_bytes([c[0], c[1]]));
                String::from_utf16(&units.collect::<Vec<_>>()).unwrap()
            }
            None => String::from_utf8(bytes.to_vec()).unwrap(),
        }
    }

    /// `pdf`'s bookmarks, each with the number of the page it goes to, and its pages' labels.
    fn names_in(pdf: &[u8]) -> (Vec<(String, u32)>, Vec<String>) {
        let doc = lopdf::Document::load_mem(pdf).expect("a valid PDF");
        let catalog = doc.catalog().unwrap();
        let mut marks = Vec::new();
        if let Ok(root) = catalog.get(b"Outlines") {
            let root = doc.get_dictionary(root.as_reference().unwrap()).unwrap();
            let mut next = root.get(b"First").ok().cloned();
            let mut last = None;
            while let Some(id) = next {
                let id = id.as_reference().unwrap();
                let item = doc.get_dictionary(id).unwrap();
                let prev = item.get(b"Prev").ok().map(|p| p.as_reference().unwrap());
                assert_eq!(prev, last);
                let to = item.get(b"Dest").unwrap().as_array().unwrap()[0]
                    .as_reference()
                    .unwrap();
                let page = doc.get_pages().into_iter().find(|(_, p)| *p == to);
                marks.push((said(item.get(b"Title").unwrap()), page.unwrap().0));
                last = Some(id);
                next = item.get(b"Next").ok().cloned();
            }
            assert_eq!(root.get(b"Last").unwrap().as_reference().ok(), last);
            assert_eq!(
                root.get(b"Count").unwrap().as_i64().unwrap(),
                marks.len() as i64
            );
        }
        let labels = catalog.get(b"PageLabels").ok().map(|l| {
            let nums = l
                .as_dict()
                .unwrap()
                .get(b"Nums")
                .unwrap()
                .as_array()
                .unwrap();
            let pairs = nums.chunks(2).enumerate().map(|(i, c)| {
                assert_eq!(c[0].as_i64().unwrap(), i as i64);
                let d = c[1].as_dict().unwrap();
                match d.get(b"P") {
                    Ok(p) => said(p),
                    Err(_) => format!("page {}", d.get(b"St").unwrap().as_i64().unwrap()),
                }
            });
            pairs.collect()
        });
        (marks, labels.unwrap_or_default())
    }

    #[test]
    fn a_pdf_of_three_sheets_has_three_bookmarks_and_page_labels() {
        let pages = [
            named("A-101", "A-101  Ground floor"),
            named("2", "Plān (平面)"),
            named("S(1)", "S(1)  Details"),
        ];
        let pdf = write(&pages, "Hūs");
        let (marks, labels) = names_in(&pdf);
        let want = [
            ("A-101  Ground floor".to_owned(), 1),
            ("Plān (平面)".to_owned(), 2),
            ("S(1)  Details".to_owned(), 3),
        ];
        assert_eq!(marks, want);
        assert_eq!(labels, ["A-101", "2", "S(1)"]);
        let text = searchable(&pdf);
        assert!(text.contains("/PageMode /UseOutlines"));
        // One sheet has its label, and no list of one; what isn't a sheet has neither.
        let (marks, labels) = names_in(&write(&pages[..1], "One"));
        assert_eq!((marks.len(), labels), (0, vec!["A-101".to_owned()]));
        let plain = Drawing::new(DVec2::new(100.0, 100.0));
        let (marks, labels) = names_in(&write(&[plain.clone(), plain.clone()], "Plain"));
        assert!(marks.is_empty() && labels.is_empty());
        let (marks, labels) = names_in(&write(&[plain, pages[0].clone()], "Both"));
        assert_eq!(
            (marks[0].1, labels),
            (2, vec!["page 1".into(), "A-101".into()])
        );
    }
}
