//! How drawings look on paper: every pen width, text height and annotation size, as measured
//! from the office's sheets (`rooms/docs/reference/*.md`, "Graphic style"). Where the sheets
//! disagree, the sheet of small-room elevations wins. Nothing else in the crate, and nothing
//! in the canvas, has a size of its own.
//!
//! Sizes are points on the sheet (1/72 inch) unless a name says otherwise; colours are
//! `#rrggbb`.

use rooms_model::FinishKind;

use crate::ir::{Pen, TextLook};

/// Points to the inch.
pub const PT_PER_INCH: f64 = 72.0;
/// Millimetres to the point.
pub const MM_PER_PT: f64 = 25.4 / 72.0;

/// A length on paper, in points, as inches of a view drawn at `scale` (model inches to one
/// inch of paper: 24 is 1/2" = 1'-0"). 0 for a scale that isn't one.
pub fn paper_pt(pt: f64, scale: f64) -> f64 {
    if scale.is_finite() && scale > 0.0 && pt.is_finite() {
        pt / PT_PER_INCH * scale
    } else {
        0.0
    }
}

/// A length of a view at `scale`, in inches, as points on paper. 0 for a scale that isn't one.
pub fn view_to_pt(inches: f64, scale: f64) -> f64 {
    if scale.is_finite() && scale > 0.0 && inches.is_finite() {
        inches * PT_PER_INCH / scale
    } else {
        0.0
    }
}

/// How a pen draws.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PenLook {
    /// Width in points.
    pub width: f64,
    pub color: &'static str,
    /// Dashed: points on, points off.
    pub dash: Option<[f64; 2]>,
}

impl PenLook {
    const fn solid(width: f64, color: &'static str) -> Self {
        Self {
            width,
            color,
            dash: None,
        }
    }
}

/// How a piece of text is set.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextStyle {
    /// Font size in points.
    pub size: f64,
    pub bold: bool,
}

/// How a dimension line ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DimEnd {
    /// A closed filled arrowhead ([`Style::arrow_length`] by [`Style::arrow_width`]).
    Arrow,
    /// A 45° slash ([`Style::tick`] long), the lines running past it.
    Tick,
}

/// The look of every drawing and sheet.
#[derive(Clone, Debug, PartialEq)]
pub struct Style {
    // Pens, one for each [`Pen`], and those the notes are drawn with.
    /// The view's frame: floor, ceiling and corners in an elevation; walls in a plan.
    pub cut: PenLook,
    /// Built-in things: doors, casings, bars, lights, mirrors.
    pub object: PenLook,
    /// Fixtures and the edges within things.
    pub fine: PenLook,
    /// Tile joints, boards, hatches.
    pub joint: PenLook,
    /// Hidden, overhead or by others: dashed.
    pub hidden: PenLook,
    /// Dimension, witness and leader lines, tag and dimension boxes.
    pub note: PenLook,
    /// The edge of a finish zone (a wainscot's rectangle, a pier, a stepped tile edge):
    /// between `cut` and `object` ([`Pen::Zone`]).
    pub zone: PenLook,
    /// A title's bubble and rule.
    pub title_pen: PenLook,
    /// An elevation key's diamond and circle.
    pub key_pen: PenLook,
    /// The sheet's border.
    pub border: PenLook,

    // Text.
    /// The regular face, and the bold one (titles, bubble numbers, the title block): the
    /// names of the bundled font's ([`crate::font`]), which sheets and the canvas set text in.
    pub font: &'static str,
    pub font_bold: &'static str,
    /// A view's title and the number in its bubble.
    pub title: TextStyle,
    /// Finish tags, dimensions, notes.
    pub note_text: TextStyle,
    /// Hardware and trim tags, small notes.
    pub small: TextStyle,
    /// The scale line under a title, on sheets whose views carry one (the room-elevation
    /// sheet says its scale once, in the title block).
    pub scale_text: TextStyle,
    /// The numerator and denominator of a fraction, as a part of the whole number's size.
    pub fraction: f64,
    /// Line pitch in boxes of several lines, as a multiple of the text size.
    pub line_spacing: f64,
    /// Capital height as a part of the font size (for centring text in a box).
    pub cap_height: f64,
    /// Text colour.
    pub ink: &'static str,

    // Tags.
    /// Clear space left and right of a tag's text.
    pub tag_pad_x: f64,
    /// Clear space above and below: the box is the font size and twice this high.
    pub tag_pad_y: f64,
    /// Clear space left and right of a dimension's text in its box.
    pub dim_pad_x: f64,
    /// Above and below it.
    pub dim_pad_y: f64,
    /// What tag, dimension and key boxes are filled with (they hide what is behind).
    pub paper: &'static str,

    // Leaders and dimensions.
    /// A filled arrowhead, on leaders and dimensions: its length and its width at the back.
    pub arrow_length: f64,
    pub arrow_width: f64,
    /// The diameter of the dot a door's paint leader ends in.
    pub leader_dot: f64,
    pub dim_end: DimEnd,
    /// The length of a 45° tick, for [`DimEnd::Tick`].
    pub tick: f64,
    /// How far a witness line runs past the dimension line. It starts at the thing with no gap.
    pub witness_past: f64,
    /// How far a dimension line stands off what it measures when nothing says otherwise.
    pub dim_offset: f64,

    // Titles.
    /// The number bubble's diameter.
    pub bubble: f64,
    /// The rule from the bubble's right edge at its mid-height: its usual length (3.5"); a
    /// title's own `width` wins where it is given.
    pub rule: f64,
    /// From the bubble's right edge to the title's first letter.
    pub title_indent: f64,
    /// The title's baseline above the rule.
    pub title_lift: f64,
    /// The rule below the view's floor line (its lowest edge).
    pub title_drop: f64,
    /// The scale line's baseline below the rule, where there is one.
    pub scale_drop: f64,

    // Elevation keys in plans.
    /// The diamond, point to point.
    pub key_diamond: f64,
    /// The circle inside it (touching the diamond's sides).
    pub key_circle: f64,
    /// The sheet number in the circle, and the view numbers at the points.
    pub key_sheet_text: TextStyle,
    pub key_number_text: TextStyle,
    /// From the key's middle to the middle of a view number.
    pub key_number_out: f64,

    // Tones.
    /// Walls cut in a plan.
    pub poche: &'static str,
    /// What an object's face is filled with so it hides patterns behind it.
    pub face: &'static str,

    // Sheets.
    /// The border's inset from the paper's edge.
    pub border_inset: f64,
    /// The drawing area's margin from the paper's left, top and bottom edges.
    pub margin: f64,
    /// The width of the title block's column at the right edge.
    pub title_block: f64,
    /// Between a room's views, and between one room's views and the next's.
    pub view_gap: f64,
    pub room_gap: f64,
    /// Sheet number, and sheet title, in the title block.
    pub sheet_number_text: TextStyle,
    pub sheet_title_text: TextStyle,
}

impl Style {
    /// The office's look, as measured.
    pub fn office() -> Style {
        const BLACK: &str = "#000000";
        const WHITE: &str = "#FFFFFF";
        Style {
            cut: PenLook::solid(0.992, BLACK),
            object: PenLook::solid(0.5, BLACK),
            fine: PenLook::solid(0.283, BLACK),
            joint: PenLook::solid(0.177, GREY),
            hidden: PenLook {
                width: 0.283,
                color: BLACK,
                dash: Some([2.8, 2.8]),
            },
            note: PenLook::solid(0.25, BLACK),
            zone: PenLook::solid(0.709, BLACK),
            title_pen: PenLook::solid(0.709, "#1E1E1E"),
            key_pen: PenLook::solid(1.0, "#2E2E2E"),
            border: PenLook::solid(0.283, "#3E3E3E"),

            font: "Jost",
            font_bold: "Jost Bold",
            title: TextStyle {
                size: 13.5,
                bold: true,
            },
            note_text: TextStyle {
                size: 8.0,
                bold: false,
            },
            small: TextStyle {
                size: 7.0,
                bold: false,
            },
            scale_text: TextStyle {
                size: 12.5,
                bold: true,
            },
            fraction: 0.7,
            line_spacing: 1.2,
            cap_height: 0.7,
            ink: BLACK,

            tag_pad_x: 3.25,
            tag_pad_y: 2.8,
            dim_pad_x: 3.5,
            dim_pad_y: 2.45,
            paper: WHITE,

            arrow_length: 4.43,
            arrow_width: 1.56,
            leader_dot: 2.0,
            dim_end: DimEnd::Arrow,
            tick: 4.5,
            witness_past: 3.0,
            dim_offset: 18.0,

            bubble: 27.0,
            rule: 252.6,
            title_indent: 13.0,
            title_lift: 4.0,
            title_drop: 24.0,
            scale_drop: 12.0,

            key_diamond: 35.23,
            key_circle: 24.9,
            key_sheet_text: TextStyle {
                size: 8.86,
                bold: true,
            },
            key_number_text: TextStyle {
                size: 8.0,
                bold: true,
            },
            key_number_out: 23.0,

            poche: "#C0C0C0",
            face: WHITE,

            border_inset: 18.0,
            margin: 72.0,
            title_block: 216.0,
            view_gap: 48.0,
            room_gap: 110.0,
            sheet_number_text: TextStyle {
                size: 65.7,
                bold: true,
            },
            sheet_title_text: TextStyle {
                size: 24.6,
                bold: true,
            },
        }
    }

    /// How a pen draws.
    pub fn pen(&self, pen: Pen) -> PenLook {
        match pen {
            Pen::Cut => self.cut,
            Pen::Zone => self.zone,
            Pen::Object => self.object,
            Pen::Fine => self.fine,
            Pen::Joint => self.joint,
            Pen::Hidden => self.hidden,
            Pen::Note => self.note,
        }
    }

    /// How a kind of text is set.
    pub fn text(&self, look: TextLook) -> TextStyle {
        match look {
            TextLook::Title => self.title,
            TextLook::Note => self.note_text,
            TextLook::Small => self.small,
        }
    }

    /// The font a text style is set in.
    pub fn font_of(&self, text: TextStyle) -> &'static str {
        if text.bold { self.font_bold } else { self.font }
    }

    /// A tag's box round text `text_width` wide of `lines` lines at `size`: its width and height.
    pub fn tag_box(&self, text_width: f64, size: f64, lines: usize) -> (f64, f64) {
        (
            text_width + 2.0 * self.tag_pad_x,
            self.lines_height(size, lines) + 2.0 * self.tag_pad_y,
        )
    }

    /// A dimension's text box, likewise.
    pub fn dim_box(&self, text_width: f64, size: f64, lines: usize) -> (f64, f64) {
        (
            text_width + 2.0 * self.dim_pad_x,
            self.lines_height(size, lines) + 2.0 * self.dim_pad_y,
        )
    }

    /// The height of `lines` lines of text at `size`, first line's top to last line's bottom.
    pub fn lines_height(&self, size: f64, lines: usize) -> f64 {
        size + size * self.line_spacing * lines.saturating_sub(1) as f64
    }
}

impl Default for Style {
    fn default() -> Self {
        Style::office()
    }
}

/// The one grey of the drawings: tile joints, the dots of glass.
pub const GREY: &str = "#7F7F7F";

/// How a finish is shown on a wall in an elevation. Lengths in points are on paper (turn
/// them into the view's inches with [`paper_pt`]); those in inches are real.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FinishLook {
    /// Nothing: white.
    Plain,
    /// Joints at the tile's true size, by the finish's own [`rooms_model::Tile`]
    /// ([`crate::pattern::tile_joints`]), in the `Joint` pen over a white face. `fallback`
    /// is the tile drawn when the finish names none.
    Tile { fallback: (f64, f64) },
    /// A light scatter of dots ([`crate::pattern::stipple`]): `dot` their diameter and
    /// `spacing` their mean distance apart, in points.
    Stipple {
        spacing: f64,
        dot: f64,
        color: &'static str,
    },
    /// A flat tone.
    Tone(&'static str),
    /// Vertical board lines `width` real inches apart ([`crate::pattern::board_lines`]), in
    /// the `Joint` pen.
    Boards { width: f64, color: &'static str },
    /// Diagonal strokes ([`crate::pattern::hatch`]) `spacing` points apart at `angle`
    /// degrees, each a row of dots of diameter `dot` every `pitch` points
    /// ([`crate::pattern::dots_along`]); or, with `pitch` 0, a plain line.
    Diagonal {
        spacing: f64,
        angle: f64,
        dot: f64,
        pitch: f64,
        color: &'static str,
    },
}

/// How each kind of finish is shown in an elevation.
pub fn finish_fill(kind: FinishKind) -> FinishLook {
    match kind {
        // 3 x 6 running bond is the office's wainscot.
        FinishKind::Tile => FinishLook::Tile {
            fallback: (6.0, 3.0),
        },
        // About one 0.5 pt dot to 10 square points: reads as a very light tone.
        FinishKind::Wallcovering | FinishKind::Stone | FinishKind::Carpet => FinishLook::Stipple {
            spacing: 3.16,
            dot: 0.5,
            color: "#231F20",
        },
        // Beadboard: lines about 4 pt apart at 3/8" = 1'-0".
        FinishKind::Wood => FinishLook::Boards {
            width: 1.75,
            color: GREY,
        },
        FinishKind::Glass => FinishLook::Diagonal {
            spacing: 4.0,
            angle: 45.0,
            dot: 0.6,
            pitch: 1.7,
            color: GREY,
        },
        FinishKind::Paint | FinishKind::Metal | FinishKind::Trim | FinishKind::Other => {
            FinishLook::Plain
        }
    }
}

/// The flat tone a wallcovering or a glass panel has on the sheets that tone them instead
/// of patterning them (the overall elevations): for a view too small for a pattern to read.
pub fn finish_tone(kind: FinishKind) -> Option<&'static str> {
    match kind {
        FinishKind::Wallcovering => Some("#F7F7F7"),
        FinishKind::Glass => Some("#E6E6E6"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pens_step_down_as_measured() {
        let s = Style::office();
        assert_eq!(s.pen(Pen::Cut).width, 0.992);
        assert_eq!(s.pen(Pen::Object).width, 0.5);
        assert_eq!(s.pen(Pen::Fine).width, 0.283);
        assert_eq!(s.pen(Pen::Joint).width, 0.177);
        assert_eq!(s.pen(Pen::Joint).color, "#7F7F7F");
        assert_eq!(s.pen(Pen::Note).width, 0.25);
        assert_eq!(s.pen(Pen::Hidden).dash, Some([2.8, 2.8]));
        // Only the hidden pen is dashed, and the hierarchy is cut > zone > object > fine > note > joint.
        for p in [Pen::Cut, Pen::Object, Pen::Fine, Pen::Joint, Pen::Note] {
            assert_eq!(s.pen(p).dash, None);
        }
        let w = [
            s.cut.width,
            s.zone.width,
            s.object.width,
            s.fine.width,
            s.note.width,
            s.joint.width,
        ];
        assert!(w.windows(2).all(|p| p[0] > p[1]), "{w:?}");
    }

    #[test]
    fn text_sizes() {
        let s = Style::office();
        assert_eq!(
            s.text(TextLook::Title),
            TextStyle {
                size: 13.5,
                bold: true
            }
        );
        assert_eq!(
            s.text(TextLook::Note),
            TextStyle {
                size: 8.0,
                bold: false
            }
        );
        assert_eq!(
            s.text(TextLook::Small),
            TextStyle {
                size: 7.0,
                bold: false
            }
        );
        assert_eq!(s.font_of(s.title), "Jost Bold");
        assert_eq!(s.font_of(s.small), "Jost");
        // A fraction's figures: 5.6 pt beside an 8 pt whole number.
        assert!((s.note_text.size * s.fraction - 5.6).abs() < 1e-9);
    }

    #[test]
    fn boxes_match_the_measured_tags() {
        let s = Style::office();
        // T-8 at 8 pt: text 10.5 wide in a box 17.0 x 13.6.
        let (w, h) = s.tag_box(10.5, 8.0, 1);
        assert!(
            (w - 17.0).abs() < 1e-9 && (h - 13.6).abs() < 1e-9,
            "{w} {h}"
        );
        // Hardware tags at 7 pt are 12.5 high (to a tenth); corridor tags at 10 pt 16.0.
        assert!((s.tag_box(0.0, 7.0, 1).1 - 12.5).abs() < 0.11);
        assert!((s.tag_box(0.0, 10.0, 1).1 - 16.0).abs() < 0.41);
        // A dimension's box at 8 pt is 12.9 high, and 22.5 with (VIF) under it.
        assert!((s.dim_box(0.0, 8.0, 1).1 - 12.9).abs() < 1e-9);
        assert!((s.dim_box(0.0, 8.0, 2).1 - 22.5).abs() < 1e-9);
        // No lines is no taller than one.
        assert_eq!(s.lines_height(8.0, 0), 8.0);
    }

    #[test]
    fn annotation_sizes() {
        let s = Style::office();
        assert_eq!((s.arrow_length, s.arrow_width), (4.43, 1.56));
        assert_eq!(s.bubble, 27.0);
        assert_eq!(s.rule, 252.6);
        assert_eq!(
            s.title_pen,
            PenLook {
                width: 0.709,
                color: "#1E1E1E",
                dash: None
            }
        );
        // The bubble spans 10.5 to 37.5 pt below the floor line: its middle is the rule.
        assert_eq!(s.title_drop - s.bubble / 2.0, 10.5);
        // The key's circle touches the diamond's sides.
        assert!((s.key_diamond / 2.0_f64.sqrt() - s.key_circle).abs() < 0.02);
        assert_eq!(Style::default(), s);
    }

    #[test]
    fn colours_are_hex() {
        let s = Style::office();
        let mut all = vec![s.ink, s.paper, s.poche, s.face, GREY];
        for p in [
            s.cut,
            s.object,
            s.fine,
            s.joint,
            s.hidden,
            s.note,
            s.zone,
            s.title_pen,
            s.key_pen,
            s.border,
        ] {
            assert!(p.width > 0.0 && p.width < 1.5);
            all.push(p.color);
        }
        for k in KINDS {
            match finish_fill(k) {
                FinishLook::Stipple { color, .. }
                | FinishLook::Boards { color, .. }
                | FinishLook::Diagonal { color, .. } => all.push(color),
                FinishLook::Tone(c) => all.push(c),
                FinishLook::Plain | FinishLook::Tile { .. } => {}
            }
            all.extend(finish_tone(k));
        }
        for c in all {
            assert!(
                c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|h| h.is_ascii_hexdigit()),
                "{c}"
            );
        }
    }

    const KINDS: [FinishKind; 10] = [
        FinishKind::Tile,
        FinishKind::Paint,
        FinishKind::Wallcovering,
        FinishKind::Wood,
        FinishKind::Stone,
        FinishKind::Metal,
        FinishKind::Glass,
        FinishKind::Carpet,
        FinishKind::Trim,
        FinishKind::Other,
    ];

    #[test]
    fn finishes_look_like_what_they_are() {
        assert_eq!(finish_fill(FinishKind::Paint), FinishLook::Plain);
        assert_eq!(
            finish_fill(FinishKind::Tile),
            FinishLook::Tile {
                fallback: (6.0, 3.0)
            }
        );
        assert!(matches!(
            finish_fill(FinishKind::Wallcovering),
            FinishLook::Stipple { spacing, dot, .. } if dot == 0.5 && (spacing * spacing - 10.0).abs() < 0.05
        ));
        assert!(
            matches!(finish_fill(FinishKind::Wood), FinishLook::Boards { width, .. } if width == 1.75)
        );
        assert!(matches!(
            finish_fill(FinishKind::Glass),
            FinishLook::Diagonal { spacing, angle, dot, pitch, .. } if spacing == 4.0 && angle == 45.0 && dot == 0.6 && pitch == 1.7
        ));
        assert_eq!(finish_tone(FinishKind::Wallcovering), Some("#F7F7F7"));
        assert_eq!(finish_tone(FinishKind::Paint), None);
    }

    #[test]
    fn paper_and_view_lengths() {
        // At 1/2" = 1'-0" a real inch is 3 pt.
        assert!((view_to_pt(1.0, 24.0) - 3.0).abs() < 1e-12);
        assert!((paper_pt(3.0, 24.0) - 1.0).abs() < 1e-12);
        assert!((paper_pt(view_to_pt(17.25, 32.0), 32.0) - 17.25).abs() < 1e-12);
        for bad in [0.0, -24.0, f64::NAN, f64::INFINITY] {
            assert_eq!(paper_pt(3.0, bad), 0.0);
            assert_eq!(view_to_pt(3.0, bad), 0.0);
        }
        assert_eq!(paper_pt(f64::NAN, 24.0), 0.0);
        assert!((MM_PER_PT * 72.0 - 25.4).abs() < 1e-12);
    }
}
