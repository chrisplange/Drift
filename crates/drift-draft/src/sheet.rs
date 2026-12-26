//! Sheet furniture: the border, the title block (Drift's modern strip, ISO 7200 or
//! ASME Y14.1 style) and the revision table, drawn into a [`Drawing`] in paper millimetres.

use drift_core::PlacedView;
use drift_core::sheets::scale_label;
use drift_core::{
    Bounds, DVec2, DetailShape, FieldSet, Project, RevisionTable, Rgb, Sheet, SheetAnnotationId,
    TemplateBorder, TemplateDraw, TemplateItem, TextAlign, TextLook, TitleBlock,
    TitleBlockTemplate, TitleFields, Units,
};

use crate::page::{Align, Drawing, Pen, Prim, TextStyle, styled_width};

/// A paper-coloured patch, so the view doesn't show through a table.
fn blank(d: &mut Drawing, min: DVec2, max: DVec2) {
    d.push(
        FRAME_LAYER,
        Pen::new(0.0),
        Prim::Fill {
            rings: vec![vec![
                min,
                DVec2::new(max.x, min.y),
                max,
                DVec2::new(min.x, max.y),
            ]],
            triangles: Vec::new(),
            mask: true,
        },
    );
}

/// The layer sheet furniture is drawn on.
pub const FRAME_LAYER: &str = "SHEET";

const BORDER_PEN: f64 = 0.7;
const RULE_PEN: f64 = 0.35;
const THIN_PEN: f64 = 0.18;
const TEXT_PEN: f64 = 0.25;
const LABEL_HEIGHT: f64 = 1.8;
const VALUE_HEIGHT: f64 = 3.0;
const TITLE_HEIGHT: f64 = 5.0;
const REV_ROW: f64 = 6.0;

/// How far in from the paper's edge blank paper's drawing area keeps (what printers leave).
pub const PRINT_MARGIN: f64 = 5.0;

/// The border's inner rectangle: (left, bottom, right, top) margins differ by standard (ISO
/// leaves 20 mm on the left for filing). Blank paper has no border: the paper less the
/// print margin.
pub fn border(sheet: &Sheet) -> Bounds {
    let size = sheet.size();
    let (left, other) = if let Some(t) = sheet.template() {
        t.border
            .map_or((PRINT_MARGIN, PRINT_MARGIN), |b| (b.left, b.margin))
    } else if sheet.title_block == TitleBlock::None {
        (PRINT_MARGIN, PRINT_MARGIN)
    } else if sheet.title_block == TitleBlock::Modern {
        // Even all round.
        (10.0, 10.0)
    } else if sheet.paper.is_ansi() || sheet.title_block == TitleBlock::Ansi {
        (12.7, 12.7)
    } else {
        (20.0, 10.0)
    };
    Bounds {
        min: DVec2::new(left, other),
        max: size - DVec2::splat(other),
    }
}

/// Where the view of the sketch goes: the area inside the border (above the modern strip).
pub fn drawing_area(sheet: &Sheet) -> Bounds {
    let mut b = border(sheet);
    match sheet.template() {
        Some(t) if t.stretch && t.has_block() => b.min.y += t.size.y,
        Some(_) => {}
        None if sheet.title_block == TitleBlock::Modern => b.min.y += STRIP,
        None => {}
    }
    b
}

/// The part of the drawing area a view should be centred in: clear of a corner title block.
pub fn view_area(sheet: &Sheet) -> Bounds {
    let mut area = drawing_area(sheet);
    let corner = match sheet.template() {
        Some(t) => !t.stretch,
        None => matches!(sheet.title_block, TitleBlock::Iso | TitleBlock::Ansi),
    };
    if let (true, Some(tb)) = (corner, title_block_bounds(sheet)) {
        area.min.y = tb.max.y;
    }
    area
}

/// Whether a frame fills the sheet's drawing area (as a sheet's one view did before views
/// were cropped in the model): its title then goes inside the area's corner.
pub fn fills_drawing_area(sheet: &Sheet, frame: Bounds) -> bool {
    let area = drawing_area(sheet);
    (frame.min - area.min).abs().max_element() < 1e-6
        && (frame.max - area.max).abs().max_element() < 1e-6
}

/// What a piece of text on a sheet says, for typing it where it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SheetField {
    Title,
    /// The sheet's own name, under a title that is another.
    SheetName,
    Company,
    Number,
    Author,
    Checked,
    Date,
    Material,
    Status,
    Client,
    ProjectNumber,
    Address,
    /// The latest revision's name.
    Rev,
    /// The views' shared scale.
    Scale,
    /// The paper's size.
    Paper,
    /// A cell of the revision table: the row, then rev, description, date, by.
    Revision(usize, usize),
    /// A placed view's name and scale, in its title.
    ViewName(usize),
    ViewScale(usize),
    /// A placed view's number, in the ring beside its title.
    ViewNumber(usize),
    /// A table's typed cell (its row and column), a heading of it, or its title.
    TableCell(SheetAnnotationId, usize, usize),
    TableHeading(SheetAnnotationId, usize),
    TableTitle(SheetAnnotationId),
    /// What a legend says in a row, by its place there.
    LegendText(SheetAnnotationId, usize),
}

/// Where a field is on the paper (mm).
#[derive(Clone, Copy, Debug)]
pub struct FieldSpot {
    pub field: SheetField,
    /// What a click takes for the field: its label and its value, or the room for one.
    pub area: Bounds,
    /// Its value's baseline start, and cap height.
    pub at: DVec2,
    pub height: f64,
    pub bold: bool,
}

/// The sheet's fields as [`draw_views`] and [`draw_frame`] draw them, the topmost last.
pub fn field_spots(
    sheet: &Sheet,
    project: &Project,
    views: &[PlacedView],
    imperial: bool,
    logo: Option<&crate::logo::Logo>,
) -> Vec<FieldSpot> {
    let mut d = Drawing::new(sheet.size());
    let mut spots = Vec::new();
    // (How lengths are written is only the scale bars', which aren't fields.)
    let units = if imperial {
        Units::architectural()
    } else {
        Units::default()
    };
    views_and_spots(sheet, views, &units, &mut d, &mut spots);
    frame_and_spots(sheet, project, "", (1, 1), logo, &mut d, &mut spots);
    // With no one scale there is none to set.
    if !views
        .first()
        .is_some_and(|f| views.iter().all(|v| v.scale == f.scale))
    {
        spots.retain(|s| s.field != SheetField::Scale);
    }
    spots
}

/// How far under a view its title reaches as it is by default (paper mm), for laying views
/// out.
pub const VIEW_TITLE_DEPTH: f64 = 11.0;
/// How much further one with a scale bar reaches, and one naming the sheets that refer to it.
const BAR_DEPTH: f64 = 6.5;
const REFERENCES_DEPTH: f64 = 3.4;
/// The longest a title's scale bar is, unless its rule is given a length.
const BAR_LENGTH: f64 = 40.0;
/// Room for what is written past the end of a title's scale bar: its last number and unit.
const BAR_OVERHANG: f64 = 5.0;
/// The narrowest a title's list of sheets is before it goes on to another line.
const REFERENCES_WIDTH: f64 = 60.0;
/// The radius of the ring round a view's number.
const NUMBER_RING: f64 = 3.2;

/// A placed view's title, laid out on the paper.
struct TitleLayout {
    /// Its top left corner, and where its text starts (past the number's ring).
    x: f64,
    top: f64,
    left: f64,
    text: String,
    height: f64,
    /// How long its rule is.
    rule: f64,
    depth: f64,
    /// The sheets that refer to it, a line at a time.
    references: Vec<String>,
    /// The widest of what is under the rule.
    under: f64,
}

/// `sheets` as a title lists them, in lines no wider than `room` (a sheet's number is never
/// cut in two).
fn reference_lines(sheets: &[String], room: f64) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for (k, sheet) in sheets.iter().enumerate() {
        let comma = if k + 1 < sheets.len() { "," } else { "" };
        match lines.last_mut() {
            None => lines.push(format!("Referenced on {sheet}{comma}")),
            Some(line) if label_width(&format!("{line} {sheet}{comma}")) <= room => {
                *line = format!("{line} {sheet}{comma}");
            }
            Some(_) => lines.push(format!("{sheet}{comma}")),
        }
    }
    lines
}

/// The line of a title that gives the view's scale.
fn scale_line(view: &PlacedView, imperial: bool) -> String {
    format!("Scale {}", scale_label(view.scale, imperial))
}

impl TitleLayout {
    fn of(sheet: &Sheet, view: &PlacedView, several: bool) -> Option<Self> {
        if !view.title {
            return None;
        }
        let set = &view.caption;
        let mut depth = VIEW_TITLE_DEPTH;
        if set.bar {
            depth += BAR_DEPTH;
        }
        let frame = view.frame.bounds();
        // Inside the drawing area's corner for a view that fills it.
        let fills = fills_drawing_area(sheet, frame);
        let x = frame.min.x + if fills { 6.0 } else { 0.0 };
        let ring = if several {
            2.0 * NUMBER_RING + 2.0
        } else {
            0.0
        };
        let wide = set.rule.unwrap_or(0.0).max(frame.max.x - x - ring);
        let references = reference_lines(&view.referenced_on, wide.max(REFERENCES_WIDTH));
        depth += REFERENCES_DEPTH * references.len() as f64;
        let bar = if set.bar {
            set.rule.unwrap_or(BAR_LENGTH) + BAR_OVERHANG
        } else {
            0.0
        };
        // (The scale as it is written in mm or in feet and inches, whichever is longer.)
        let scales = [false, true].map(|imperial| scale_line(view, imperial));
        let under = references
            .iter()
            .chain(&scales)
            .map(|l| label_width(l))
            .fold(bar, f64::max);
        let top = if fills {
            frame.min.y + 6.0 + depth
        } else {
            frame.min.y - 2.0
        };
        let room = (frame.max.x - x - ring).max(30.0);
        let room = set.rule.map_or(room, |r| room.max(r));
        let (text, height) = fitted(view.caption_text(), 3.2, TextStyle::BOLD, room);
        let fits = styled_width(&text, height, TextStyle::BOLD).max(24.0) + 4.0;
        Some(Self {
            x: x + set.offset.x,
            top: top + set.offset.y,
            left: x + ring + set.offset.x,
            rule: set.rule.unwrap_or(fits.min(room)),
            text,
            height,
            depth,
            references,
            under,
        })
    }

    fn bounds(&self) -> Bounds {
        let text = styled_width(&self.text, self.height, TextStyle::BOLD);
        Bounds {
            min: DVec2::new(self.x, self.top - self.depth),
            max: DVec2::new(self.left + self.rule.max(text).max(self.under), self.top),
        }
    }
}

/// Where the title of the sheet's view `index` is on the paper, if it has one.
pub fn view_title_bounds(sheet: &Sheet, views: &[PlacedView], index: usize) -> Option<Bounds> {
    let title = TitleLayout::of(sheet, views.get(index)?, views.len() > 1)?;
    Some(title.bounds())
}

/// The views' outlines and titles: a title is the view's name (or a text of its own) in bold
/// over a rule, with its scale beneath, at the frame's lower left or as far from there as it
/// has been moved. Each view's number (see [`Sheet::view_numbers`]) is in a ring before its
/// name when a sheet has more than one. Under the scale, where it is asked for, are a scale bar
/// and the sheets that refer to the view. Scales are written as `units` are.
pub fn draw_views(sheet: &Sheet, views: &[PlacedView], units: &Units, d: &mut Drawing) {
    views_and_spots(sheet, views, units, d, &mut Vec::new());
}

fn views_and_spots(
    sheet: &Sheet,
    views: &[PlacedView],
    units: &Units,
    d: &mut Drawing,
    spots: &mut Vec<FieldSpot>,
) {
    let imperial = !units.length.is_metric();
    let several = views.len() > 1;
    // (One made without its sheet has no number: the same rule as the sheet's then.)
    let numbers =
        drift_core::sheets::view_numbers_of(views.iter().map(|v| Some(v.number.as_str())));
    for (i, view) in views.iter().enumerate() {
        let frame = view.frame.bounds();
        let fills = fills_drawing_area(sheet, frame);
        if view.border && view.is_round() {
            d.push(
                FRAME_LAYER,
                Pen::new(RULE_PEN).with_color(INK),
                Prim::Circle {
                    center: frame.center(),
                    radius: view.frame.size.x * 0.5,
                },
            );
        } else if view.border && !fills {
            d.rect(FRAME_LAYER, Pen::new(THIN_PEN), frame.min, frame.max);
        }
        let Some(title) = TitleLayout::of(sheet, view, several) else {
            continue;
        };
        let TitleLayout {
            x,
            top,
            left,
            height,
            ..
        } = title;
        let ink = Pen::new(TEXT_PEN).with_color(INK);
        if several {
            // The view's number, in a ring.
            let centre = DVec2::new(x + NUMBER_RING, top - NUMBER_RING);
            d.push(
                FRAME_LAYER,
                Pen::new(RULE_PEN).with_color(INK),
                Prim::Circle {
                    center: centre,
                    radius: NUMBER_RING,
                },
            );
            let number = numbers.get(i).cloned().unwrap_or_default();
            // A long one is set smaller, to stay inside the ring.
            let height = 2.5 * (5.2 / styled_width(&number, 2.5, TextStyle::BOLD)).min(1.0);
            d.styled_text(
                FRAME_LAYER,
                ink,
                centre - DVec2::new(0.0, height * 0.5),
                height,
                Align::Center,
                TextStyle::BOLD,
                number,
            );
            spots.push(FieldSpot {
                field: SheetField::ViewNumber(i),
                area: Bounds {
                    min: centre - DVec2::splat(NUMBER_RING),
                    max: centre + DVec2::splat(NUMBER_RING),
                },
                at: centre - DVec2::new(2.2, height * 0.5),
                height,
                bold: true,
            });
        }
        let right = left + title.rule;
        d.styled_text(
            FRAME_LAYER,
            ink,
            DVec2::new(left, top - 3.6),
            height,
            Align::Left,
            TextStyle::BOLD,
            title.text,
        );
        d.line(
            FRAME_LAYER,
            Pen::new(RULE_PEN).with_color(INK),
            DVec2::new(left, top - 5.2),
            DVec2::new(right, top - 5.2),
        );
        label(
            d,
            DVec2::new(left, top - 8.4),
            &scale_line(view, imperial),
            MUTED,
        );
        let mut foot = top - 8.4;
        if view.caption.bar {
            foot -= BAR_DEPTH;
            let long = view.caption.rule.unwrap_or(BAR_LENGTH);
            let at = DVec2::new(left, foot);
            let bar = crate::symbols::scale_bar(at, 0.0, long, view.scale, units, LABEL);
            for (pen, prim) in bar {
                d.push(FRAME_LAYER, pen, prim);
            }
        }
        for line in &title.references {
            foot -= REFERENCES_DEPTH;
            label(d, DVec2::new(left, foot), line, MUTED);
        }
        spots.push(FieldSpot {
            field: SheetField::ViewName(i),
            area: Bounds {
                min: DVec2::new(left, top - 5.2),
                max: DVec2::new(right, top),
            },
            at: DVec2::new(left, top - 3.6),
            height,
            bold: true,
        });
        spots.push(FieldSpot {
            field: SheetField::ViewScale(i),
            area: Bounds {
                min: DVec2::new(left, top - 9.4),
                max: DVec2::new(right, top - 5.6),
            },
            at: DVec2::new(left, top - 8.4),
            height: LABEL,
            bold: true,
        });
    }
}

/// The height of a detail callout's letter, and the gap between it and its circle (paper mm).
pub const CALLOUT_HEIGHT: f64 = 3.5;
const CALLOUT_GAP: f64 = 1.5;

/// A callout on the paper, seen through `view`: its middle, and half its size.
pub fn callout_box(view: &PlacedView, c: &drift_core::DetailCallout) -> (DVec2, DVec2) {
    (
        view.to_paper(c.center),
        view.turn.sides(c.half) / view.scale,
    )
}

/// The radius of a callout's bubble (paper mm).
pub const BUBBLE_RADIUS: f64 = 5.0;

/// How far a callout's outline, half as big as `half`, is from its middle along `dir`.
fn outline_reach(shape: DetailShape, half: DVec2, dir: DVec2) -> f64 {
    match shape {
        DetailShape::Circle => half.x,
        DetailShape::Rectangle => (half / dir.abs().max(DVec2::splat(1e-9))).min_element(),
    }
}

/// Where the leader of a callout's bubble leaves the outline, and the middle of its ring, on the
/// paper (`None` for a callout that is a letter).
pub fn callout_bubble(view: &PlacedView, c: &drift_core::DetailCallout) -> Option<(DVec2, DVec2)> {
    let leader = c.bubble.as_ref()?.leader;
    let (center, half) = callout_box(view, c);
    let dir = view.paper_way(DVec2::from_angle(c.angle));
    let at = center + dir * outline_reach(c.shape, half, dir);
    Some((at, at + dir * (leader + BUBBLE_RADIUS)))
}

/// The angle and the leader that put a bubble's middle at `ring`, or as near as its outline
/// (`center` and `half`, on the paper) lets it. `None` on the outline's own middle.
pub fn bubble_to(
    shape: DetailShape,
    center: DVec2,
    half: DVec2,
    ring: DVec2,
) -> Option<(f64, f64)> {
    let out = ring - center;
    let dir = out.try_normalize()?;
    let leader = out.length() - outline_reach(shape, half, dir) - BUBBLE_RADIUS;
    let most = drift_core::sheets::BUBBLE_LEADER_MAX;
    Some((out.to_angle(), leader.clamp(0.0, most)))
}

/// Where a callout's letter goes on the paper: its box, outside the outline. A bubble's is the
/// square round its ring.
pub fn callout_text(view: &PlacedView, c: &drift_core::DetailCallout) -> Bounds {
    if let Some((_, ring)) = callout_bubble(view, c) {
        return Bounds {
            min: ring - DVec2::splat(BUBBLE_RADIUS),
            max: ring + DVec2::splat(BUBBLE_RADIUS),
        };
    }
    let (center, out) = callout_box(view, c);
    let dir = view.paper_way(DVec2::from_angle(c.angle));
    let reach = outline_reach(c.shape, out, dir);
    let half = DVec2::new(
        styled_width(&c.text, CALLOUT_HEIGHT, TextStyle::BOLD),
        CALLOUT_HEIGHT,
    ) * 0.5;
    let at = center
        + dir * (reach + CALLOUT_GAP)
        + half * (dir * std::f64::consts::SQRT_2).clamp(DVec2::NEG_ONE, DVec2::ONE);
    Bounds {
        min: at - half,
        max: at + half,
    }
}

/// The outlines of the details called out from `view`, with their letters.
pub fn draw_callouts(view: &PlacedView, callouts: &[drift_core::DetailCallout], d: &mut Drawing) {
    for c in callouts {
        let (center, half) = callout_box(view, c);
        let pen = Pen::new(RULE_PEN).with_color(INK);
        match c.shape {
            DetailShape::Circle => d.push(
                FRAME_LAYER,
                pen,
                Prim::Circle {
                    center,
                    radius: half.x,
                },
            ),
            DetailShape::Rectangle => d.rect(FRAME_LAYER, pen, center - half, center + half),
        }
        if let (Some(b), Some((at, ring))) = (&c.bubble, callout_bubble(view, c)) {
            draw_bubble(b, at, ring, d);
            continue;
        }
        let text = callout_text(view, c);
        d.styled_text(
            FRAME_LAYER,
            Pen::new(TEXT_PEN).with_color(INK),
            DVec2::new(text.center().x, text.min.y),
            CALLOUT_HEIGHT,
            Align::Center,
            TextStyle::BOLD,
            c.text.clone(),
        );
    }
}

/// A callout's bubble round `ring`, its leader from the outline at `at`: its number over its
/// sheet, and what is written beside it on the side away from the outline.
fn draw_bubble(b: &drift_core::CalloutBubble, at: DVec2, ring: DVec2, d: &mut Drawing) {
    let pen = Pen::new(RULE_PEN).with_color(INK);
    let ink = Pen::new(TEXT_PEN).with_color(INK);
    let out = (ring - at).normalize_or(DVec2::X);
    if b.leader > 0.0 {
        d.line(FRAME_LAYER, pen, at, ring - out * BUBBLE_RADIUS);
    }
    d.push(
        FRAME_LAYER,
        pen,
        Prim::Circle {
            center: ring,
            radius: BUBBLE_RADIUS,
        },
    );
    let rule = DVec2::X * BUBBLE_RADIUS;
    d.line(FRAME_LAYER, pen, ring - rule, ring + rule);
    // (A long one is set smaller, to stay inside the ring.)
    let fit = |text: &str, height: f64, width: f64, style| {
        height * (width / styled_width(text, height, style).max(1e-9)).min(1.0)
    };
    let height = fit(&b.number, 2.8, 5.8, TextStyle::BOLD);
    let up = ring + DVec2::new(0.0, 0.8);
    let number = b.number.clone();
    d.styled_text(
        FRAME_LAYER,
        ink,
        up,
        height,
        Align::Center,
        TextStyle::BOLD,
        number,
    );
    let plain = TextStyle::default();
    let height = fit(&b.sheet, 2.0, 6.8, plain);
    let down = ring - DVec2::new(0.0, 0.9 + height);
    d.styled_text(
        FRAME_LAYER,
        ink,
        down,
        height,
        Align::Center,
        plain,
        b.sheet.clone(),
    );
    if !b.note.is_empty() {
        const NOTE: f64 = 2.5;
        let (side, align) = if out.x >= 0.0 {
            (1.0, Align::Left)
        } else {
            (-1.0, Align::Right)
        };
        let beside = ring + DVec2::new(side * (BUBBLE_RADIUS + CALLOUT_GAP), -NOTE * 0.5);
        d.styled_text(FRAME_LAYER, ink, beside, NOTE, align, plain, b.note.clone());
    }
}

/// A patch of paper over a frame's corners, outside the circle in it: what makes a
/// detail view round.
pub fn round_mask(frame: Bounds) -> Prim {
    const N: usize = 128;
    let (c, r) = (frame.center(), frame.size().x * 0.5);
    let step = std::f64::consts::TAU / N as f64;
    let circle: Vec<DVec2> = (0..N)
        .map(|k| c + DVec2::from_angle(k as f64 * step) * r)
        .collect();
    // (A little over the frame, so a line along its edge is under the patch too.)
    let h = r + 0.1;
    // Where a ray through each circle point leaves the square.
    let square: Vec<DVec2> = (0..N)
        .map(|k| {
            let u = DVec2::from_angle(k as f64 * step);
            c + u * (h / u.abs().max_element())
        })
        .collect();
    let mut triangles = Vec::with_capacity(2 * N);
    for k in 0..N {
        let j = (k + 1) % N;
        triangles.push([circle[k], square[k], square[j]]);
        triangles.push([circle[k], square[j], circle[j]]);
    }
    Prim::Fill {
        rings: vec![square, circle],
        triangles,
        mask: true,
    }
}

/// The title block's outline, if the sheet has one.
pub fn title_block_bounds(sheet: &Sheet) -> Option<Bounds> {
    let b = border(sheet);
    if let Some(t) = sheet.template() {
        // A corner block keeps its size; a strip spans the border.
        let w = if t.stretch {
            b.max.x - b.min.x
        } else {
            t.size.x
        };
        return t.has_block().then(|| Bounds {
            min: DVec2::new(b.max.x - w, b.min.y),
            max: DVec2::new(b.max.x, b.min.y + t.size.y),
        });
    }
    let (w, h): (f64, f64) = match sheet.title_block {
        TitleBlock::Modern => (b.max.x - b.min.x, STRIP),
        TitleBlock::Iso => (180.0, 36.0),
        TitleBlock::Ansi => (177.8, 38.1),
        TitleBlock::Border | TitleBlock::None => return None,
    };
    let w = w.min(b.max.x - b.min.x);
    Some(Bounds {
        min: DVec2::new(b.max.x - w, b.min.y),
        max: DVec2::new(b.max.x, b.min.y + h),
    })
}

/// A cell: a small label at the top left and a value below it.
#[allow(clippy::too_many_arguments)]
fn cell(
    d: &mut Drawing,
    spots: &mut Vec<FieldSpot>,
    field: Option<SheetField>,
    min: DVec2,
    max: DVec2,
    label: &str,
    value: &str,
    value_height: f64,
) {
    let text = Pen::new(TEXT_PEN);
    let height = value_height.min(max.y - min.y - LABEL_HEIGHT - 3.5);
    d.rect(FRAME_LAYER, Pen::new(THIN_PEN), min, max);
    d.text(
        FRAME_LAYER,
        text,
        DVec2::new(min.x + 1.2, max.y - 1.2 - LABEL_HEIGHT),
        LABEL_HEIGHT,
        Align::Left,
        label,
    );
    // (A cell too low for its value is drawn without it, not with it upside down.)
    if height > 0.0 {
        d.text(
            FRAME_LAYER,
            text,
            DVec2::new(min.x + 1.5, min.y + 1.6),
            height,
            Align::Left,
            value,
        );
    }
    let height = if height > 0.0 { height } else { 1.0 };
    spots.extend(field.map(|field| FieldSpot {
        field,
        area: Bounds { min, max },
        at: DVec2::new(min.x + 1.5, min.y + 1.6),
        height,
        bold: false,
    }));
}

/// Draw the border, title block and revision table. `project` fills in what the sheet
/// leaves to it, and says which fields the title block carries; `scale` is what the title
/// block's scale reads; `sheet_no` is (this sheet, of how many); `logo` goes in the title
/// block.
pub fn draw_frame(
    sheet: &Sheet,
    project: &Project,
    scale: &str,
    sheet_no: (usize, usize),
    logo: Option<&crate::logo::Logo>,
    d: &mut Drawing,
) {
    frame_and_spots(sheet, project, scale, sheet_no, logo, d, &mut Vec::new());
}

fn frame_and_spots(
    sheet: &Sheet,
    project: &Project,
    scale: &str,
    sheet_no: (usize, usize),
    logo: Option<&crate::logo::Logo>,
    d: &mut Drawing,
    spots: &mut Vec<FieldSpot>,
) {
    if let Some(t) = sheet.template() {
        draw_template(t, sheet, project, scale, sheet_no, logo, d, spots);
        return;
    }
    match sheet.title_block {
        // Blank paper.
        TitleBlock::None => return,
        TitleBlock::Modern => {
            draw_modern(sheet, project, scale, sheet_no, logo, d, spots);
            return;
        }
        TitleBlock::Iso | TitleBlock::Ansi | TitleBlock::Border => {}
    }
    let b = border(sheet);
    d.rect(FRAME_LAYER, Pen::new(BORDER_PEN), b.min, b.max);
    centring_marks(sheet, b, d);

    let f = &sheet.fields_with(project);
    let arch = project.fields == FieldSet::Architectural;
    let sheet_text = format!("{} / {}", sheet_no.0, sheet_no.1);
    let rev = sheet.revision().unwrap_or("-").to_owned();
    if let Some(tb) = title_block_bounds(sheet) {
        blank(d, tb.min, tb.max);
        d.rect(FRAME_LAYER, Pen::new(RULE_PEN), tb.min, tb.max);
        let (x0, y0, x1, y1) = (tb.min.x, tb.min.y, tb.max.x, tb.max.y);
        let left_w = 60.0_f64.min((x1 - x0) / 3.0);
        let xl = x0 + left_w;
        let row = (y1 - y0) / 4.0;
        let labels = match (sheet.title_block, arch) {
            (TitleBlock::Ansi, false) => ["CONTRACTOR", "DRAWN", "CHECKED", "MATERIAL"],
            (TitleBlock::Ansi, true) => ["CLIENT", "DRAWN", "CHECKED", "STATUS"],
            (_, false) => ["Company", "Drawn by", "Checked by", "Material"],
            (_, true) => ["Client", "Drawn by", "Checked by", "Status"],
        };
        use SheetField as F;
        let fields = if arch {
            [F::Client, F::Author, F::Checked, F::Status]
        } else {
            [F::Company, F::Author, F::Checked, F::Material]
        };
        let values = if arch {
            [&project.client, &f.author, &f.checked, &f.status]
        } else {
            [&f.company, &f.author, &f.checked, &f.material]
        };
        // The logo, at the right of the company's cell.
        if let Some(logo) = logo {
            let room = DVec2::new(left_w * 0.45, row - 2.0);
            let k = (room.x / logo.size.x).min(room.y / logo.size.y);
            let w = logo.size.x * k;
            let area = Bounds {
                min: DVec2::new(xl - 1.2 - w, y1 - row + 1.0),
                max: DVec2::new(xl - 1.2, y1 - 1.0),
            };
            logo.draw(d, FRAME_LAYER, area);
        }
        for (k, (label, value)) in labels.iter().zip(values).enumerate() {
            let top = y1 - row * k as f64;
            let label = if k == 1 && !f.date.is_empty() {
                format!("{label}  {}", f.date)
            } else {
                (*label).to_owned()
            };
            cell(
                d,
                spots,
                Some(fields[k]),
                DVec2::new(x0, top - row),
                DVec2::new(xl, top),
                &label,
                value,
                VALUE_HEIGHT,
            );
            // The date goes after the drawn-by label: the right of its cell.
            if k == 1 {
                let w = xl - x0;
                spots.push(FieldSpot {
                    field: F::Date,
                    area: Bounds {
                        min: DVec2::new(x0 + w * 0.5, top - row),
                        max: DVec2::new(xl, top),
                    },
                    at: DVec2::new(x0 + w * 0.5, top - 1.2 - LABEL_HEIGHT),
                    height: LABEL_HEIGHT,
                    bold: false,
                });
            }
        }
        // Right part: title above, then number / revision / scale / sheet.
        let split = y0 + row * 1.6;
        let title_label = match sheet.title_block {
            TitleBlock::Ansi => "TITLE",
            _ => "Title",
        };
        cell(
            d,
            spots,
            Some(F::Title),
            DVec2::new(xl, split),
            DVec2::new(x1, y1),
            title_label,
            if f.title.is_empty() {
                &sheet.name
            } else {
                &f.title
            },
            TITLE_HEIGHT,
        );
        let w = x1 - xl;
        let cols: Vec<(&str, String, f64)> = match sheet.title_block {
            TitleBlock::Ansi if arch => vec![
                ("PROJECT NO", project.number.clone(), 0.2),
                ("DWG NO", f.number.clone(), 0.35),
                ("REV", rev, 0.12),
                ("SCALE", scale.to_owned(), 0.16),
                ("SHEET", sheet_text, 0.17),
            ],
            _ if arch => vec![
                ("Project no.", project.number.clone(), 0.2),
                ("Drawing number", f.number.clone(), 0.27),
                ("Rev", rev, 0.13),
                ("Scale", scale.to_owned(), 0.2),
                ("Sheet", sheet_text, 0.2),
            ],
            TitleBlock::Ansi => vec![
                ("SIZE", ansi_letter(sheet), 0.12),
                ("DWG NO", f.number.clone(), 0.43),
                ("REV", rev, 0.12),
                ("SCALE", scale.to_owned(), 0.16),
                ("SHEET", sheet_text, 0.17),
            ],
            _ => vec![
                ("Drawing number", f.number.clone(), 0.47),
                ("Rev", rev, 0.13),
                ("Scale", scale.to_owned(), 0.2),
                ("Sheet", sheet_text, 0.2),
            ],
        };
        let mut x = xl;
        for (label, value, frac) in cols {
            let next = x + w * frac;
            let field = match label {
                "PROJECT NO" | "Project no." => Some(F::ProjectNumber),
                "DWG NO" | "Drawing number" => Some(F::Number),
                "REV" | "Rev" => Some(F::Rev),
                "SCALE" | "Scale" => Some(F::Scale),
                "SIZE" => Some(F::Paper),
                // (The sheet's place among the sheets.)
                _ => None,
            };
            cell(
                d,
                spots,
                field,
                DVec2::new(x, y0),
                DVec2::new(next, split),
                label,
                &value,
                VALUE_HEIGHT,
            );
            x = next;
        }
    }
    if !sheet.revisions.is_empty() {
        revision_table(sheet, d, spots);
    }
}

/// Centring marks at the middle of each side of border `b`, ISO style.
fn centring_marks(sheet: &Sheet, b: Bounds, d: &mut Drawing) {
    let size = sheet.size();
    let mid = size / 2.0;
    let mark = Pen::new(BORDER_PEN);
    d.line(
        FRAME_LAYER,
        mark,
        DVec2::new(mid.x, 0.0),
        DVec2::new(mid.x, b.min.y),
    );
    d.line(
        FRAME_LAYER,
        mark,
        DVec2::new(mid.x, b.max.y),
        DVec2::new(mid.x, size.y),
    );
    d.line(
        FRAME_LAYER,
        mark,
        DVec2::new(0.0, mid.y),
        DVec2::new(b.min.x, mid.y),
    );
    d.line(
        FRAME_LAYER,
        mark,
        DVec2::new(b.max.x, mid.y),
        DVec2::new(size.x, mid.y),
    );
}

// --- Title block templates (#445) -----------------------------------------------------------

/// What field `token` (one of [`drift_core::title_template::TOKENS`]) reads on `sheet`, or
/// `None` for a token that is neither Drift's nor one of the project's own fields: `f` is the sheet's fields with the project's behind
/// them ([`Sheet::fields_with`]), `scale` what the title block's scale reads and `sheet_no`
/// (this sheet, of how many). A title block template's texts are filled by it, and a sheet
/// note's.
pub fn sheet_token(
    token: &str,
    sheet: &Sheet,
    f: &TitleFields,
    project: &Project,
    scale: &str,
    sheet_no: (usize, usize),
) -> Option<String> {
    // (The drawing's own first: one that has the name of a field a later Drift adds goes on
    // reading what it did.)
    if let Some(own) = project.custom_text(sheet, token) {
        return Some(own);
    }
    let latest = sheet.revisions.last();
    Some(match token {
        "title" if f.title.is_empty() => sheet.name.clone(),
        "title" => f.title.clone(),
        "name" => sheet.name.clone(),
        "number" => f.number.clone(),
        "company" => f.company.clone(),
        "author" => f.author.clone(),
        "checked" => f.checked.clone(),
        "date" => f.date.clone(),
        "material" => f.material.clone(),
        "status" => f.status.clone(),
        "project" => project.name.clone(),
        "project_number" => project.number.clone(),
        "client" => project.client.clone(),
        "address" => project.address.clone(),
        "rev" => sheet.revision().unwrap_or("-").to_owned(),
        "rev_date" => latest.map_or_else(String::new, |r| r.date.clone()),
        "rev_description" => latest.map_or_else(String::new, |r| r.description.clone()),
        "scale" => scale.to_owned(),
        "sheet" => format!("{} / {}", sheet_no.0, sheet_no.1),
        "sheet_no" => format!("{:02}", sheet_no.0),
        "sheets" => format!("{:02}", sheet_no.1),
        "size" => ansi_letter(sheet),
        "paper" => sheet.paper.label(),
        _ => return None,
    })
}

/// Whether token `token` is a field that can be typed on the sheet.
pub fn can_type_token(token: &str) -> bool {
    template_field(token).is_some()
}

/// The field typing token `token` in place sets, if it can be typed.
fn template_field(token: &str) -> Option<SheetField> {
    use SheetField as F;
    Some(match token {
        "title" => F::Title,
        "name" => F::SheetName,
        "number" => F::Number,
        "company" => F::Company,
        "author" => F::Author,
        "checked" => F::Checked,
        "date" => F::Date,
        "material" => F::Material,
        "status" => F::Status,
        "project_number" => F::ProjectNumber,
        "client" => F::Client,
        "address" => F::Address,
        "rev" => F::Rev,
        "scale" => F::Scale,
        "size" | "paper" => F::Paper,
        _ => return None,
    })
}

fn page_align(a: TextAlign) -> Align {
    match a {
        TextAlign::Left => Align::Left,
        TextAlign::Center => Align::Center,
        TextAlign::Right => Align::Right,
    }
}

/// The pen colour `c` gives, black for none.
fn ink_of(c: Option<Rgb>) -> Rgb {
    c.unwrap_or(Rgb([0, 0, 0]))
}

/// The text style a template's look sets.
fn style_of(look: &TextLook) -> TextStyle {
    let style = if look.bold {
        TextStyle::BOLD
    } else {
        TextStyle::REGULAR
    };
    style.tracked(look.tracking)
}

/// Draw a sheet with title block template `t`: its border, then its block along the
/// border's bottom (in the corner, or across it), then the revision table.
#[allow(clippy::too_many_arguments)]
fn draw_template(
    t: &TitleBlockTemplate,
    sheet: &Sheet,
    project: &Project,
    scale: &str,
    sheet_no: (usize, usize),
    logo: Option<&crate::logo::Logo>,
    d: &mut Drawing,
    spots: &mut Vec<FieldSpot>,
) {
    let Some(frame) = t.border else {
        // Blank paper, but for a block.
        draw_template_block(t, sheet, project, scale, sheet_no, logo, d, spots);
        return;
    };
    let b = border(sheet);
    d.rect(
        FRAME_LAYER,
        Pen::new(frame.pen).with_color(ink_of(frame.color)),
        b.min,
        b.max,
    );
    if frame.marks {
        centring_marks(sheet, b, d);
    }
    draw_template_block(t, sheet, project, scale, sheet_no, logo, d, spots);
    if !sheet.revisions.is_empty() {
        if t.revisions == RevisionTable::Hairline {
            modern_revisions(sheet, d, spots);
        } else {
            revision_table(sheet, d, spots);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_template_block(
    t: &TitleBlockTemplate,
    sheet: &Sheet,
    project: &Project,
    scale: &str,
    sheet_no: (usize, usize),
    logo: Option<&crate::logo::Logo>,
    d: &mut Drawing,
    spots: &mut Vec<FieldSpot>,
) {
    use drift_core::title_template::{fill_tokens, sole_token};
    let Some(tb) = title_block_bounds(sheet) else {
        return;
    };
    let f = &sheet.fields_with(project);
    let fill =
        |text: &str| fill_tokens(text, |k| sheet_token(k, sheet, f, project, scale, sheet_no));
    let o = tb.min;
    let width = tb.max.x - tb.min.x;
    blank(d, tb.min, tb.max);
    for item in &t.items {
        if !item.shown(width, logo.is_some()) {
            continue;
        }
        match item.placed(t.size.x, width) {
            TemplateDraw::Line { a, b, pen, color } => {
                d.line(
                    FRAME_LAYER,
                    Pen::new(pen).with_color(ink_of(color)),
                    o + a,
                    o + b,
                );
            }
            TemplateDraw::Rect {
                min,
                max,
                pen,
                color,
            } => {
                d.rect(
                    FRAME_LAYER,
                    Pen::new(pen).with_color(ink_of(color)),
                    o + min,
                    o + max,
                );
            }
            TemplateDraw::Fill { min, max, color } => {
                d.filled_rect(
                    FRAME_LAYER,
                    Pen::new(0.0).with_color(color),
                    o + min,
                    o + max,
                );
            }
            TemplateDraw::Text {
                at,
                height,
                align,
                look,
                width: room,
                text,
            } => {
                let style = style_of(&look);
                let mut value = fill(&text);
                if look.caps {
                    value = value.to_uppercase();
                }
                let (value, height) = match room {
                    Some(room) => fitted(&value, height, style, room),
                    None => (value, height),
                };
                let at = o + at;
                if let Some(field) = sole_token(&text).and_then(template_field) {
                    let w = room
                        .unwrap_or_else(|| styled_width(&value, height, style).max(height * 4.0));
                    let x = match align {
                        TextAlign::Left => at.x,
                        TextAlign::Center => at.x - w / 2.0,
                        TextAlign::Right => at.x - w,
                    };
                    spots.push(FieldSpot {
                        field,
                        area: Bounds {
                            min: DVec2::new(x - 1.0, at.y - 1.2),
                            max: DVec2::new(x + w + 1.0, at.y + height + 1.2),
                        },
                        at: DVec2::new(x, at.y),
                        height,
                        bold: look.bold,
                    });
                }
                d.styled_text(
                    FRAME_LAYER,
                    Pen::new(TEXT_PEN).with_color(ink_of(look.color)),
                    at,
                    height,
                    page_align(align),
                    style,
                    value,
                );
            }
            TemplateDraw::Field {
                at,
                label: name,
                value,
                size,
                width: room,
                look,
                label_color,
            } => {
                let at = o + at;
                let caption = fill(&name);
                if !caption.trim().is_empty() {
                    label(
                        d,
                        DVec2::new(at.x, at.y + size + 2.5),
                        &caption,
                        label_color.unwrap_or(MUTED),
                    );
                }
                if let Some(field) = sole_token(&value).and_then(template_field) {
                    spots.push(FieldSpot {
                        field,
                        area: Bounds {
                            min: DVec2::new(at.x - 1.0, at.y - 1.2),
                            max: DVec2::new(at.x + room + 1.0, at.y + size + 2.5 + LABEL + 0.6),
                        },
                        at,
                        height: size,
                        bold: look.bold,
                    });
                }
                let style = style_of(&look);
                let mut text = fill(&value);
                if look.caps {
                    text = text.to_uppercase();
                }
                let (text, height) = fitted(&text, size, style, room);
                d.styled_text(
                    FRAME_LAYER,
                    Pen::new(TEXT_PEN).with_color(look.color.unwrap_or(INK)),
                    at,
                    height,
                    Align::Left,
                    style,
                    text,
                );
            }
            TemplateDraw::Cell {
                min,
                max,
                label,
                value,
                size,
            } => {
                let field = sole_token(&value).and_then(template_field);
                cell(
                    d,
                    spots,
                    field,
                    o + min,
                    o + max,
                    fill(&label).trim_end(),
                    &fill(&value),
                    size,
                );
            }
            TemplateDraw::Spot {
                field,
                min,
                max,
                at,
                height,
            } => {
                if let Some(field) = template_field(&field) {
                    spots.push(FieldSpot {
                        field,
                        area: Bounds {
                            min: o + min,
                            max: o + max,
                        },
                        at: o + at,
                        height,
                        bold: false,
                    });
                }
            }
            TemplateDraw::Logo { min, max, left } => {
                if let Some(logo) = logo {
                    let (min, max) = (o + min, o + max);
                    let room = max - min;
                    let k = (room.x / logo.size.x).min(room.y / logo.size.y);
                    let w = logo.size.x * k;
                    let area = if left {
                        Bounds {
                            min,
                            max: DVec2::new(min.x + w, max.y),
                        }
                    } else {
                        Bounds {
                            min: DVec2::new(max.x - w, min.y),
                            max,
                        }
                    };
                    logo.draw(d, FRAME_LAYER, area);
                }
            }
        }
    }
}

/// The box `draw` takes in its block (mm from the block's bottom-left corner), for picking it
/// in the template editor: a text's is the room it is fitted to, else what it reads with its
/// tokens filled in by `fill`.
pub fn template_item_bounds(draw: &TemplateDraw, fill: impl Fn(&str) -> String) -> Bounds {
    if let Some((a, b)) = draw.corners() {
        return Bounds {
            min: a.min(b),
            max: a.max(b),
        };
    }
    match draw {
        TemplateDraw::Text {
            at,
            height,
            align,
            look,
            width,
            text,
        } => {
            let w = width.filter(|w| *w > 0.0).unwrap_or_else(|| {
                let mut text = fill(text);
                if look.caps {
                    text = text.to_uppercase();
                }
                // (An empty one still has somewhere to click.)
                styled_width(&text, *height, style_of(look)).max(*height)
            });
            let x = match align {
                TextAlign::Left => at.x,
                TextAlign::Center => at.x - w / 2.0,
                TextAlign::Right => at.x - w,
            };
            Bounds {
                min: DVec2::new(x, at.y),
                max: DVec2::new(x + w, at.y + height),
            }
        }
        TemplateDraw::Field {
            at,
            label,
            size,
            width,
            ..
        } => Bounds {
            min: *at,
            max: DVec2::new(
                at.x + width.max(*size),
                at.y + size
                    + if label.trim().is_empty() {
                        0.0
                    } else {
                        2.5 + LABEL
                    },
            ),
        },
        TemplateDraw::Line { a, b, .. } => Bounds {
            min: a.min(*b),
            max: a.max(*b),
        },
        // (Boxes, above.)
        _ => Bounds {
            min: DVec2::ZERO,
            max: DVec2::ZERO,
        },
    }
}

/// A built-in title block as a template, laid out as it is on `sheet` (the fields it carries
/// are `project`'s): a start for one's own. ISO 7200, ASME Y14.1, border only and blank paper
/// draw exactly as they do built in; the modern strip becomes a stretching strip in its
/// manner (see [`modern_template`]).
pub fn builtin_template(sheet: &Sheet, project: &Project) -> Option<TitleBlockTemplate> {
    if let Some(t) = sheet.template() {
        return Some(t.clone());
    }
    let arch = project.fields == FieldSet::Architectural;
    if sheet.title_block == TitleBlock::Modern {
        return Some(modern_template(arch));
    }
    let mut probe = sheet.clone();
    probe.template = None;
    let sheet = &probe;
    let b = border(sheet);
    let marks = TemplateBorder {
        left: b.min.x,
        margin: b.min.y,
        marks: true,
        pen: BORDER_PEN,
        color: None,
    };
    let (border, name) = match sheet.title_block {
        TitleBlock::Modern | TitleBlock::None => (None, "Blank"),
        TitleBlock::Border => (Some(marks), "Border only"),
        TitleBlock::Iso => (Some(marks), "ISO 7200"),
        TitleBlock::Ansi => (Some(marks), "ASME Y14.1"),
    };
    let ansi = sheet.title_block == TitleBlock::Ansi;
    let mut t = TitleBlockTemplate {
        name: name.into(),
        border,
        size: DVec2::ZERO,
        stretch: false,
        items: Vec::new(),
        revisions: if ansi {
            RevisionTable::BoxedCaps
        } else {
            RevisionTable::Boxed
        },
    };
    let Some(tb) = title_block_bounds(sheet) else {
        return Some(t);
    };
    // As the ISO and ASME blocks are drawn (see `frame_and_spots`), relative to the block.
    let size = tb.max - tb.min;
    t.size = size;
    let (x0, y0, x1, y1) = (0.0, 0.0, size.x, size.y);
    let left_w = 60.0_f64.min((x1 - x0) / 3.0);
    let xl = x0 + left_w;
    let row = (y1 - y0) / 4.0;
    let items = &mut t.items;
    let mut push = |draw| items.push(TemplateItem::new(draw));
    push(TemplateDraw::Rect {
        min: DVec2::ZERO,
        max: size,
        pen: RULE_PEN,
        color: None,
    });
    push(TemplateDraw::Logo {
        min: DVec2::new(xl - 1.2 - left_w * 0.45, y1 - row + 1.0),
        max: DVec2::new(xl - 1.2, y1 - 1.0),
        left: false,
    });
    let labels = match (ansi, arch) {
        (true, false) => ["CONTRACTOR", "DRAWN", "CHECKED", "MATERIAL"],
        (true, true) => ["CLIENT", "DRAWN", "CHECKED", "STATUS"],
        (false, false) => ["Company", "Drawn by", "Checked by", "Material"],
        (false, true) => ["Client", "Drawn by", "Checked by", "Status"],
    };
    let values = if arch {
        ["{client}", "{author}", "{checked}", "{status}"]
    } else {
        ["{company}", "{author}", "{checked}", "{material}"]
    };
    let cell = |min: DVec2, max: DVec2, label: String, value: &str, size: f64| TemplateDraw::Cell {
        min,
        max,
        label,
        value: value.into(),
        size,
    };
    for (k, (label, value)) in labels.iter().zip(values).enumerate() {
        let top = y1 - row * k as f64;
        let label = if k == 1 {
            format!("{label}  {{date}}")
        } else {
            (*label).to_owned()
        };
        push(cell(
            DVec2::new(x0, top - row),
            DVec2::new(xl, top),
            label,
            value,
            VALUE_HEIGHT,
        ));
        if k == 1 {
            let w = xl - x0;
            push(TemplateDraw::Spot {
                field: "date".into(),
                min: DVec2::new(x0 + w * 0.5, top - row),
                max: DVec2::new(xl, top),
                at: DVec2::new(x0 + w * 0.5, top - 1.2 - LABEL_HEIGHT),
                height: LABEL_HEIGHT,
            });
        }
    }
    let split = y0 + row * 1.6;
    push(cell(
        DVec2::new(xl, split),
        DVec2::new(x1, y1),
        if ansi { "TITLE" } else { "Title" }.into(),
        "{title}",
        TITLE_HEIGHT,
    ));
    let w = x1 - xl;
    let cols: Vec<(&str, &str, f64)> = match (ansi, arch) {
        (true, true) => vec![
            ("PROJECT NO", "{project_number}", 0.2),
            ("DWG NO", "{number}", 0.35),
            ("REV", "{rev}", 0.12),
            ("SCALE", "{scale}", 0.16),
            ("SHEET", "{sheet}", 0.17),
        ],
        (false, true) => vec![
            ("Project no.", "{project_number}", 0.2),
            ("Drawing number", "{number}", 0.27),
            ("Rev", "{rev}", 0.13),
            ("Scale", "{scale}", 0.2),
            ("Sheet", "{sheet}", 0.2),
        ],
        (true, false) => vec![
            ("SIZE", "{size}", 0.12),
            ("DWG NO", "{number}", 0.43),
            ("REV", "{rev}", 0.12),
            ("SCALE", "{scale}", 0.16),
            ("SHEET", "{sheet}", 0.17),
        ],
        (false, false) => vec![
            ("Drawing number", "{number}", 0.47),
            ("Rev", "{rev}", 0.13),
            ("Scale", "{scale}", 0.2),
            ("Sheet", "{sheet}", 0.2),
        ],
    };
    let mut x = xl;
    for (label, value, frac) in cols {
        let next = x + w * frac;
        push(cell(
            DVec2::new(x, y0),
            DVec2::new(next, split),
            label.into(),
            value,
            VALUE_HEIGHT,
        ));
        x = next;
    }
    Some(t)
}

/// The modern strip as a template: the same hairline frame, strong rule, tracked small-capital
/// labels over plain values and the sheet number reversed out of a black square, laid out at
/// A3's width (400 mm inside the border) and stretching to any other. The title takes up the
/// room the groups at the right leave; on narrow paper the who-and-when group (under 260 mm)
/// and the project group (under 300 mm, `arch` only) are left out, and with a logo the title
/// moves over beside it.
pub fn modern_template(arch: bool) -> TitleBlockTemplate {
    use drift_core::Pin;
    const W: f64 = 400.0;
    let (top, bottom) = (STRIP - 9.6, 3.6);
    let pad = 4.0;
    let (num_w, cell_w) = (60.0, 40.0);
    let bx = W - STRIP;
    let nx = bx - num_w;
    let half = (num_w - pad) / 2.0;
    let mx = nx - 2.0 * cell_w;
    let px = mx - 2.0 * cell_w;
    let room = cell_w - pad - 4.0;
    let mut items: Vec<TemplateItem> = Vec::new();
    let tracked = TextLook {
        bold: true,
        caps: true,
        tracking: TRACK,
        color: None,
    };
    let plain = TextLook::default();
    let bold = TextLook {
        bold: true,
        ..TextLook::default()
    };
    let field = |at: DVec2, label: &str, value: &str, size: f64, width: f64, look: TextLook| {
        TemplateItem::new(TemplateDraw::Field {
            at,
            label: label.into(),
            value: value.into(),
            size,
            width,
            look,
            label_color: None,
        })
        .pinned(Pin::Right)
    };
    let rule = |x: f64| {
        TemplateItem::new(TemplateDraw::Line {
            a: DVec2::new(x, 3.0),
            b: DVec2::new(x, STRIP - 3.0),
            pen: THIN_PEN,
            color: Some(FAINT),
        })
        .pinned(Pin::Right)
    };
    // The rule the strip hangs from.
    items.push(
        TemplateItem::new(TemplateDraw::Line {
            a: DVec2::new(0.0, STRIP),
            b: DVec2::new(W, STRIP),
            pen: 0.6,
            color: Some(INK),
        })
        .pinned(Pin::Stretch),
    );
    // The sheet number, reversed out of a black square.
    items.push(
        TemplateItem::new(TemplateDraw::Fill {
            min: DVec2::new(bx, 0.0),
            max: DVec2::new(W, STRIP),
            color: INK,
        })
        .pinned(Pin::Right),
    );
    let white = |look: TextLook| TextLook {
        color: Some(WHITE),
        ..look
    };
    let text = |at: DVec2, height: f64, align: TextAlign, look: TextLook, s: &str| {
        TemplateItem::new(TemplateDraw::Text {
            at,
            height,
            align,
            look,
            width: None,
            text: s.into(),
        })
        .pinned(Pin::Right)
    };
    items.push(text(
        DVec2::new(bx + 3.2, STRIP - 4.6),
        LABEL,
        TextAlign::Left,
        white(tracked),
        "Sheet",
    ));
    items.push(text(
        DVec2::new(bx + 3.0, bottom),
        8.4,
        TextAlign::Left,
        white(bold),
        "{sheet_no}",
    ));
    items.push(text(
        DVec2::new(W - 3.4, bottom),
        1.9,
        TextAlign::Right,
        white(plain),
        "/ {sheets}",
    ));
    // Drawing number, revision and scale.
    items.push(field(
        DVec2::new(nx + pad, top - 0.6),
        "Drawing no.",
        "{number}",
        3.1,
        num_w - 2.0 * pad,
        bold,
    ));
    items.push(field(
        DVec2::new(nx + pad, bottom),
        "Rev",
        "{rev}",
        VALUE,
        half - pad,
        bold,
    ));
    items.push(field(
        DVec2::new(nx + pad + half, bottom),
        "Scale",
        "{scale}",
        VALUE,
        half - pad,
        plain,
    ));
    items.push(rule(nx));
    // Who and when, and what it's made of (or for).
    let (last, last_value) = if arch {
        ("Status", "{status}")
    } else {
        ("Material", "{material}")
    };
    for (at, label, value) in [
        (DVec2::new(mx + pad, top), "Drawn", "{author}"),
        (DVec2::new(mx + pad + cell_w, top), "Checked", "{checked}"),
        (DVec2::new(mx + pad, bottom), "Date", "{date}"),
        (DVec2::new(mx + pad + cell_w, bottom), last, last_value),
    ] {
        items.push(field(at, label, value, VALUE, room, plain).from_width(260.0));
    }
    items.push(rule(mx).from_width(260.0));
    let mut hero_end = mx;
    if arch {
        for (at, label, value, width) in [
            (DVec2::new(px + pad, top), "Client", "{client}", room),
            (
                DVec2::new(px + pad + cell_w, top),
                "Project no.",
                "{project_number}",
                room,
            ),
            (
                DVec2::new(px + pad, bottom),
                "Address",
                "{address}",
                2.0 * cell_w - pad - 4.0,
            ),
        ] {
            items.push(field(at, label, value, VALUE, width, plain).from_width(300.0));
        }
        items.push(rule(px).from_width(300.0));
        hero_end = px;
    }
    // The logo leads the strip; the title sits beside it, or at the start without one.
    items.push(TemplateItem::new(TemplateDraw::Logo {
        min: DVec2::new(5.0, 4.0),
        max: DVec2::new(49.0, STRIP - 4.0),
        left: true,
    }));
    items.push(
        TemplateItem::new(TemplateDraw::Line {
            a: DVec2::new(53.6, 3.0),
            b: DVec2::new(53.6, STRIP - 3.0),
            pen: THIN_PEN,
            color: Some(FAINT),
        })
        .with_logo(true),
    );
    // The title runs up to the first group shown: one for each band of widths.
    let bands: Vec<(f64, f64, f64)> = if arch {
        vec![(0.0, 260.0, nx), (260.0, 300.0, mx), (300.0, 0.0, hero_end)]
    } else {
        vec![(0.0, 260.0, nx), (260.0, 0.0, hero_end)]
    };
    for ((hx, with_logo), (from, until, end)) in [(58.0, true), (5.0, false)]
        .into_iter()
        .flat_map(|h| bands.iter().map(move |b| (h, *b)))
    {
        let room = end - hx - 6.0;
        items.push(
            TemplateItem::new(TemplateDraw::Text {
                at: DVec2::new(hx, STRIP - 4.6),
                height: LABEL,
                align: TextAlign::Left,
                look: TextLook {
                    color: Some(MUTED),
                    ..tracked
                },
                width: Some(room),
                text: "{company|Title}".into(),
            })
            .pinned(Pin::Stretch)
            .with_logo(with_logo)
            .from_width(from)
            .until_width(until),
        );
        items.push(
            TemplateItem::new(TemplateDraw::Text {
                at: DVec2::new(hx, 8.6),
                height: 5.4,
                align: TextAlign::Left,
                look: TextLook {
                    color: Some(INK),
                    ..bold
                },
                width: Some(room),
                text: "{title}".into(),
            })
            .pinned(Pin::Stretch)
            .with_logo(with_logo)
            .from_width(from)
            .until_width(until),
        );
    }
    TitleBlockTemplate {
        name: "Modern".into(),
        border: Some(TemplateBorder {
            left: 10.0,
            margin: 10.0,
            marks: false,
            pen: 0.25,
            color: Some(INK),
        }),
        size: DVec2::new(W, STRIP),
        stretch: true,
        items,
        revisions: RevisionTable::Hairline,
    }
}

// --- The modern sheet -----------------------------------------------------------------------
//
// In the Swiss tradition: a hairline frame, one strong rule, generous space, and type doing
// the work. A full-width strip along the bottom carries the title (the largest thing on the
// sheet), small tracked capitals as labels over plain values, and the sheet number reversed
// out of a black square as the one graphic accent. No boxes round the cells.

/// Height of the modern title strip.
const STRIP: f64 = 24.0;
const INK: Rgb = Rgb([0x11, 0x11, 0x14]);
/// Labels and secondary text.
const MUTED: Rgb = Rgb([0x6e, 0x6e, 0x76]);
/// Hairlines between groups.
const FAINT: Rgb = Rgb([0xc2, 0xc2, 0xc8]);
const WHITE: Rgb = Rgb([0xff, 0xff, 0xff]);
const LABEL: f64 = 1.45;
const VALUE: f64 = 2.5;
/// Tracking for small capitals.
const TRACK: f64 = 0.16;

/// `text` set to fit `room`: shrunk a little if need be, then cut short.
pub(crate) fn fitted(text: &str, height: f64, style: TextStyle, room: f64) -> (String, f64) {
    let width = styled_width(text, height, style);
    if width <= room || room <= 0.0 {
        return (text.to_owned(), height);
    }
    let height = (height * room / width).max(height * 0.62);
    if styled_width(text, height, style) <= room {
        return (text.to_owned(), height);
    }
    // The most of it that fits (found by halving: it is measured whole each time).
    let short = |end: usize| format!("{}...", text.get(..end).unwrap_or_default().trim_end());
    let ends: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
    let fits = ends.partition_point(|end| styled_width(&short(*end), height, style) <= room);
    let end = fits.checked_sub(1).and_then(|k| ends.get(k));
    (short(end.copied().unwrap_or(0)), height)
}

/// A small tracked label in capitals.
/// How wide [`label`] writes `text`.
fn label_width(text: &str) -> f64 {
    styled_width(&text.to_uppercase(), LABEL, TextStyle::BOLD.tracked(TRACK))
}

fn label(d: &mut Drawing, at: DVec2, text: &str, color: Rgb) {
    d.styled_text(
        FRAME_LAYER,
        Pen::new(TEXT_PEN).with_color(color),
        at,
        LABEL,
        Align::Left,
        TextStyle::BOLD.tracked(TRACK),
        text.to_uppercase(),
    );
}

/// A label over a value, the value's baseline at `base`.
#[allow(clippy::too_many_arguments)]
fn field(
    d: &mut Drawing,
    spots: &mut Vec<FieldSpot>,
    of: SheetField,
    x: f64,
    base: f64,
    name: &str,
    value: &str,
    room: f64,
    bold: bool,
) {
    field_sized(d, spots, of, x, base, name, value, room, bold, VALUE);
}

/// A label over a value of cap height `size`.
#[allow(clippy::too_many_arguments)]
fn field_sized(
    d: &mut Drawing,
    spots: &mut Vec<FieldSpot>,
    of: SheetField,
    x: f64,
    base: f64,
    name: &str,
    value: &str,
    room: f64,
    bold: bool,
    size: f64,
) {
    label(d, DVec2::new(x, base + size + 2.5), name, MUTED);
    spots.push(FieldSpot {
        field: of,
        area: Bounds {
            min: DVec2::new(x - 1.0, base - 1.2),
            max: DVec2::new(x + room + 1.0, base + size + 2.5 + LABEL + 0.6),
        },
        at: DVec2::new(x, base),
        height: size,
        bold,
    });
    let style = if bold {
        TextStyle::BOLD
    } else {
        TextStyle::REGULAR
    };
    let (text, height) = fitted(value, size, style, room);
    d.styled_text(
        FRAME_LAYER,
        Pen::new(TEXT_PEN).with_color(INK),
        DVec2::new(x, base),
        height,
        Align::Left,
        style,
        text,
    );
}

fn draw_modern(
    sheet: &Sheet,
    project: &Project,
    scale: &str,
    sheet_no: (usize, usize),
    logo: Option<&crate::logo::Logo>,
    d: &mut Drawing,
    spots: &mut Vec<FieldSpot>,
) {
    let b = border(sheet);
    let (x0, y0, x1) = (b.min.x, b.min.y, b.max.x);
    let y1 = y0 + STRIP;
    let width = x1 - x0;
    let f = &sheet.fields_with(project);
    let arch = project.fields == FieldSet::Architectural;
    let ink = |w: f64| Pen::new(w).with_color(INK);
    let faint = Pen::new(THIN_PEN).with_color(FAINT);

    // The frame, and the rule the strip hangs from.
    d.rect(FRAME_LAYER, ink(0.25), b.min, b.max);
    d.line(
        FRAME_LAYER,
        ink(0.6),
        DVec2::new(x0, y1),
        DVec2::new(x1, y1),
    );

    // The sheet number, reversed out of a black square at the right.
    let block = STRIP.min(width / 4.0);
    let bx = x1 - block;
    d.filled_rect(
        FRAME_LAYER,
        ink(0.0),
        DVec2::new(bx, y0),
        DVec2::new(x1, y1),
    );
    label(d, DVec2::new(bx + 3.2, y1 - 4.6), "Sheet", WHITE);
    let white = Pen::new(TEXT_PEN).with_color(WHITE);
    let number = format!("{:02}", sheet_no.0);
    let numeral = 8.4_f64.min(block * 0.36);
    d.styled_text(
        FRAME_LAYER,
        white,
        DVec2::new(bx + 3.0, y0 + 3.6),
        numeral,
        Align::Left,
        TextStyle::BOLD,
        number.clone(),
    );
    d.styled_text(
        FRAME_LAYER,
        white,
        DVec2::new(x1 - 3.4, y0 + 3.6),
        1.9,
        Align::Right,
        TextStyle::REGULAR,
        format!("/ {:02}", sheet_no.1),
    );

    // Narrow paper gets narrower groups; very narrow paper drops the middle one.
    let (num_w, cell_w) = if width >= 260.0 {
        (60.0, 40.0)
    } else {
        (44.0, 28.0)
    };
    let pad = 4.0;
    let top = y1 - 9.6;
    let bottom = y0 + 3.6;
    let rule = |d: &mut Drawing, x: f64| {
        d.line(
            FRAME_LAYER,
            faint,
            DVec2::new(x, y0 + 3.0),
            DVec2::new(x, y1 - 3.0),
        );
    };

    // Drawing number, revision and scale.
    let nx = bx - num_w;
    let half = (num_w - pad) / 2.0;
    // A little larger than the other values, and set lower so the labels stay in line.
    field_sized(
        d,
        spots,
        SheetField::Number,
        nx + pad,
        top - 0.6,
        "Drawing no.",
        &f.number,
        num_w - 2.0 * pad,
        true,
        3.1,
    );
    field(
        d,
        spots,
        SheetField::Rev,
        nx + pad,
        bottom,
        "Rev",
        sheet.revision().unwrap_or("-"),
        half - pad,
        true,
    );
    field(
        d,
        spots,
        SheetField::Scale,
        nx + pad + half,
        bottom,
        "Scale",
        scale,
        half - pad,
        false,
    );
    rule(d, nx);

    // Who and when, and what it's made of.
    let mut hero_end = nx;
    if width >= 170.0 {
        let mx = nx - 2.0 * cell_w;
        let room = cell_w - pad - 4.0;
        field(
            d,
            spots,
            SheetField::Author,
            mx + pad,
            top,
            "Drawn",
            &f.author,
            room,
            false,
        );
        field(
            d,
            spots,
            SheetField::Checked,
            mx + pad + cell_w,
            top,
            "Checked",
            &f.checked,
            room,
            false,
        );
        field(
            d,
            spots,
            SheetField::Date,
            mx + pad,
            bottom,
            "Date",
            &f.date,
            room,
            false,
        );
        let (of, name, value) = if arch {
            (SheetField::Status, "Status", &f.status)
        } else {
            (SheetField::Material, "Material", &f.material)
        };
        field(
            d,
            spots,
            of,
            mx + pad + cell_w,
            bottom,
            name,
            value,
            room,
            false,
        );
        rule(d, mx);
        hero_end = mx;
    }
    // Who it's for and where, on paper wide enough.
    if arch && width >= 300.0 {
        let px = hero_end - 2.0 * cell_w;
        let room = cell_w - pad - 4.0;
        field(
            d,
            spots,
            SheetField::Client,
            px + pad,
            top,
            "Client",
            &project.client,
            room,
            false,
        );
        field(
            d,
            spots,
            SheetField::ProjectNumber,
            px + pad + cell_w,
            top,
            "Project no.",
            &project.number,
            room,
            false,
        );
        field(
            d,
            spots,
            SheetField::Address,
            px + pad,
            bottom,
            "Address",
            &project.address,
            2.0 * cell_w - pad - 4.0,
            false,
        );
        rule(d, px);
        hero_end = px;
    }

    // The logo leads the strip, with the title beside it.
    let mut hx = x0 + 5.0;
    if let Some(logo) = logo {
        let area = Bounds {
            min: DVec2::new(hx, y0 + 4.0),
            max: DVec2::new(hx + ((hero_end - hx) * 0.3).min(44.0), y1 - 4.0),
        };
        let used = logo.draw(d, FRAME_LAYER, area);
        if used > 0.0 {
            hx += used + 5.0;
            d.line(
                FRAME_LAYER,
                faint,
                DVec2::new(hx - 0.4, y0 + 3.0),
                DVec2::new(hx - 0.4, y1 - 3.0),
            );
            hx += 4.0;
        }
    }
    // The title: the largest type on the sheet, under whose drawing it is.
    let room = hero_end - hx - 6.0;
    let title = if f.title.trim().is_empty() {
        &sheet.name
    } else {
        &f.title
    };
    let over = if f.company.trim().is_empty() {
        "Title"
    } else {
        f.company.trim()
    };
    let (over, _) = fitted(
        &over.to_uppercase(),
        LABEL,
        TextStyle::BOLD.tracked(TRACK),
        room,
    );
    label(d, DVec2::new(hx, y1 - 4.6), &over, MUTED);
    spots.push(FieldSpot {
        field: SheetField::Company,
        area: Bounds {
            min: DVec2::new(hx - 1.0, y1 - 5.8),
            max: DVec2::new(hx + room, y1 - 1.8),
        },
        at: DVec2::new(hx, y1 - 4.6),
        height: LABEL,
        bold: true,
    });
    spots.push(FieldSpot {
        field: SheetField::Title,
        area: Bounds {
            min: DVec2::new(hx - 1.0, y0 + 6.6),
            max: DVec2::new(hx + room, y1 - 6.2),
        },
        at: DVec2::new(hx, y0 + 8.6),
        height: 5.4,
        bold: true,
    });
    let (text, height) = fitted(title, 5.4, TextStyle::BOLD, room);
    d.styled_text(
        FRAME_LAYER,
        ink(TEXT_PEN),
        DVec2::new(hx, y0 + 8.6),
        height,
        Align::Left,
        TextStyle::BOLD,
        text,
    );
    // Under it, the sheet's own name when the title is the drawing's.
    if !f.title.trim().is_empty() && f.title.trim() != sheet.name.trim() {
        let (text, height) = fitted(&sheet.name, 2.1, TextStyle::REGULAR, room);
        d.styled_text(
            FRAME_LAYER,
            Pen::new(TEXT_PEN).with_color(MUTED),
            DVec2::new(hx, bottom),
            height,
            Align::Left,
            TextStyle::REGULAR,
            text,
        );
        spots.push(FieldSpot {
            field: SheetField::SheetName,
            area: Bounds {
                min: DVec2::new(hx - 1.0, bottom - 1.4),
                max: DVec2::new(hx + room, y0 + 6.4),
            },
            at: DVec2::new(hx, bottom),
            height,
            bold: false,
        });
    }

    if !sheet.revisions.is_empty() {
        modern_revisions(sheet, d, spots);
    }
}

/// The revision table in the top-right corner, newest at the bottom: labels, a rule, and
/// rows parted by hairlines.
fn modern_revisions(sheet: &Sheet, d: &mut Drawing, spots: &mut Vec<FieldSpot>) {
    let b = border(sheet);
    let widths = [11.0, 64.0, 23.0, 14.0];
    let total: f64 = widths.iter().sum::<f64>().min(b.max.x - b.min.x);
    let x0 = b.max.x - total;
    let row = 5.6;
    let head = 6.4;
    let bottom = b.max.y - head - row * sheet.revisions.len() as f64;
    blank(d, DVec2::new(x0, bottom), b.max);
    let ink = |w: f64| Pen::new(w).with_color(INK);
    let faint = Pen::new(THIN_PEN).with_color(FAINT);
    let mut x = x0 + 3.0;
    for (w, name) in widths.iter().zip(["Rev", "Description", "Date", "By"]) {
        label(d, DVec2::new(x, b.max.y - head + 2.3), name, MUTED);
        x += w;
    }
    d.line(
        FRAME_LAYER,
        ink(0.35),
        DVec2::new(x0, b.max.y - head),
        DVec2::new(b.max.x, b.max.y - head),
    );
    for (k, r) in sheet.revisions.iter().enumerate() {
        let base = b.max.y - head - row * (k + 1) as f64;
        let cells = [&r.rev, &r.description, &r.date, &r.by];
        let mut x = x0 + 3.0;
        for (i, (w, value)) in widths.iter().zip(cells).enumerate() {
            let style = if i == 0 {
                TextStyle::BOLD
            } else {
                TextStyle::REGULAR
            };
            spots.push(FieldSpot {
                field: SheetField::Revision(k, i),
                area: Bounds {
                    min: DVec2::new(x - 1.0, base),
                    max: DVec2::new(x + w - 1.0, base + row),
                },
                at: DVec2::new(x, base + 1.8),
                height: 2.2,
                bold: i == 0,
            });
            let (text, height) = fitted(value, 2.2, style, w - 4.0);
            d.styled_text(
                FRAME_LAYER,
                ink(TEXT_PEN),
                DVec2::new(x, base + 1.8),
                height,
                Align::Left,
                style,
                text,
            );
            x += w;
        }
        if k + 1 < sheet.revisions.len() {
            d.line(
                FRAME_LAYER,
                faint,
                DVec2::new(x0 + 3.0, base),
                DVec2::new(b.max.x - 3.0, base),
            );
        }
    }
    // Closed off below and to the left.
    d.line(
        FRAME_LAYER,
        ink(0.35),
        DVec2::new(x0, bottom),
        DVec2::new(b.max.x, bottom),
    );
    d.line(
        FRAME_LAYER,
        ink(0.25),
        DVec2::new(x0, bottom),
        DVec2::new(x0, b.max.y),
    );
}

fn ansi_letter(sheet: &Sheet) -> String {
    use drift_core::PaperSize::*;
    match sheet.paper {
        AnsiA => "A",
        AnsiB => "B",
        AnsiC => "C",
        AnsiD => "D",
        AnsiE => "E",
        A4 => "A4",
        A3 => "A3",
        A2 => "A2",
        A1 => "A1",
        A0 => "A0",
        Custom(..) => "-",
    }
    .to_owned()
}

/// The revision table in the top-right corner: newest at the bottom.
fn revision_table(sheet: &Sheet, d: &mut Drawing, spots: &mut Vec<FieldSpot>) {
    let b = border(sheet);
    let widths = [12.0, 70.0, 24.0, 14.0];
    let total: f64 = widths.iter().sum();
    let x0 = b.max.x - total.min(b.max.x - b.min.x);
    let caps = match sheet.template() {
        Some(t) => t.revisions == drift_core::RevisionTable::BoxedCaps,
        None => sheet.title_block == TitleBlock::Ansi,
    };
    let header = if caps {
        ["REV", "DESCRIPTION", "DATE", "BY"]
    } else {
        ["Rev", "Description", "Date", "By"]
    };
    let text = Pen::new(TEXT_PEN);
    blank(
        d,
        DVec2::new(x0, b.max.y - REV_ROW * (sheet.revisions.len() + 1) as f64),
        DVec2::new(x0 + total, b.max.y),
    );
    let rows = std::iter::once(header.map(str::to_owned)).chain(sheet.revisions.iter().map(|r| {
        [
            r.rev.clone(),
            r.description.clone(),
            r.date.clone(),
            r.by.clone(),
        ]
    }));
    for (k, cells) in rows.enumerate() {
        let top = b.max.y - REV_ROW * k as f64;
        let mut x = x0;
        for (i, (w, value)) in widths.iter().zip(cells).enumerate() {
            if k > 0 {
                spots.push(FieldSpot {
                    field: SheetField::Revision(k - 1, i),
                    area: Bounds {
                        min: DVec2::new(x, top - REV_ROW),
                        max: DVec2::new(x + w, top),
                    },
                    at: DVec2::new(x + 1.2, top - REV_ROW / 2.0 - 1.25),
                    height: 2.5,
                    bold: false,
                });
            }
            d.rect(
                FRAME_LAYER,
                Pen::new(if k == 0 { RULE_PEN } else { THIN_PEN }),
                DVec2::new(x, top - REV_ROW),
                DVec2::new(x + w, top),
            );
            let h = if k == 0 { LABEL_HEIGHT + 0.2 } else { 2.5 };
            d.text(
                FRAME_LAYER,
                text,
                DVec2::new(x + 1.2, top - REV_ROW / 2.0 - h / 2.0),
                h,
                Align::Left,
                value,
            );
            x += w;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::page::Prim;
    use drift_core::Revision;

    fn texts(d: &Drawing) -> Vec<String> {
        d.items
            .iter()
            .filter_map(|i| match &i.prim {
                Prim::Text { text, .. } => Some(text.clone()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn frame_fits_the_paper_and_fills_the_block() {
        let mut sheet = Sheet::new("Plate");
        sheet.title_block = TitleBlock::Iso;
        sheet.fields.number = "DR-001".into();
        sheet.fields.author = "CP".into();
        sheet.revisions.push(Revision {
            rev: "A".into(),
            date: "2026-10-08".into(),
            description: "First issue".into(),
            by: "CP".into(),
            issue: None,
        });
        let mut d = Drawing::new(sheet.size());
        draw_frame(&sheet, &Project::default(), "1:2", (1, 2), None, &mut d);
        let b = d.bounds();
        assert!(b.min.x >= -1e-9 && b.min.y >= -1e-9);
        assert!(b.max.x <= 420.0 + 1e-9 && b.max.y <= 297.0 + 1e-9);
        let t = texts(&d);
        for want in ["Plate", "DR-001", "1:2", "1 / 2", "A", "First issue", "CP"] {
            assert!(t.iter().any(|x| x == want), "{want} in {t:?}");
        }
        // The title block sits in the bottom-right corner of the border.
        let tb = title_block_bounds(&sheet).unwrap();
        assert!((tb.max.x - 410.0).abs() < 1e-9 && (tb.min.y - 10.0).abs() < 1e-9);
        sheet.title_block = TitleBlock::Border;
        assert!(title_block_bounds(&sheet).is_none());
    }

    #[test]
    fn border_only_draws_the_frame_and_none_draws_nothing() {
        let mut sheet = Sheet::new("Board");
        sheet.revisions.push(Revision {
            rev: "A".into(),
            date: "2026-10-20".into(),
            description: "First issue".into(),
            by: "CL".into(),
            issue: None,
        });
        let frame = |sheet: &Sheet| {
            let mut d = Drawing::new(sheet.size());
            draw_frame(sheet, &Project::default(), "1:1", (1, 1), None, &mut d);
            d
        };
        // Border only: the ISO border and four centring marks, with the revision table.
        sheet.title_block = TitleBlock::Border;
        let d = frame(&sheet);
        let b = border(&sheet);
        assert!(d.items.iter().any(|i| matches!(
            &i.prim,
            Prim::Polyline { points, closed: true } if points.contains(&b.min)
        )));
        let marks = d
            .items
            .iter()
            .filter(|i| {
                matches!(i.prim, Prim::Line(a, _) if a.x == 0.0 || a.y == 0.0
                || a.x == 210.0 || a.y == 148.5)
            })
            .count();
        assert!(marks >= 2, "{:?}", d.items);
        assert!(texts(&d).iter().any(|t| t == "First issue"));
        assert_eq!(view_area(&sheet), drawing_area(&sheet));
        // None: blank paper, and the whole of it less a print margin to draw on.
        sheet.title_block = TitleBlock::None;
        assert!(frame(&sheet).items.is_empty());
        assert!(title_block_bounds(&sheet).is_none());
        assert_eq!(
            view_area(&sheet),
            Bounds {
                min: DVec2::splat(PRINT_MARGIN),
                max: DVec2::new(420.0, 297.0) - DVec2::splat(PRINT_MARGIN),
            }
        );
        // Keys: an old "none" is Border only, so old files print as before.
        assert_eq!(TitleBlock::parse("none"), Some(TitleBlock::Border));
        assert_eq!(TitleBlock::parse("blank"), Some(TitleBlock::None));
    }

    #[test]
    fn the_modern_strip_fits_every_paper() {
        use drift_core::PaperSize;
        for (paper, portrait) in [
            (PaperSize::A3, false),
            (PaperSize::A4, true),
            (PaperSize::A4, false),
            (PaperSize::A0, false),
            (PaperSize::AnsiA, true),
        ] {
            let mut sheet = Sheet::new("General arrangement");
            assert_eq!(sheet.title_block, TitleBlock::Modern);
            sheet.paper = paper;
            sheet.portrait = portrait;
            sheet.fields.title = "A title long enough that it must be shrunk or cut to fit".into();
            sheet.fields.number = "DR-0142-REV-LONG-NUMBER".into();
            sheet.fields.company = "Northlight Works".into();
            sheet.fields.author = "A very long name indeed".into();
            sheet.fields.material = "6061-T6, clear anodised, 25 µm".into();
            sheet.revisions.push(Revision {
                rev: "A".into(),
                date: "2026-10-11".into(),
                description: "First issue".into(),
                by: "CL".into(),
                issue: None,
            });
            let mut d = Drawing::new(sheet.size());
            draw_frame(&sheet, &Project::default(), "1:1", (3, 12), None, &mut d);
            let b = border(&sheet);
            // The view sits above the strip; the strip spans the frame.
            let area = drawing_area(&sheet);
            let strip = title_block_bounds(&sheet).unwrap();
            assert!((area.min.y - strip.max.y).abs() < 1e-9);
            assert!((strip.max.x - strip.min.x - (b.max.x - b.min.x)).abs() < 1e-9);
            assert_eq!(view_area(&sheet), area);
            // Every line of text stays inside the frame, whatever the paper.
            for item in &d.items {
                if let Prim::Text {
                    at,
                    height,
                    align,
                    text,
                    style,
                    ..
                } = &item.prim
                {
                    let w = styled_width(text, *height, *style);
                    let (left, right) = match align {
                        Align::Left => (at.x, at.x + w),
                        Align::Right => (at.x - w, at.x),
                        Align::Center => (at.x - w / 2.0, at.x + w / 2.0),
                    };
                    assert!(
                        left >= b.min.x - 1e-9 && right <= b.max.x + 1e-9,
                        "{text:?} on {paper:?}: {left}..{right}"
                    );
                    assert!(at.y >= b.min.y && at.y + height <= b.max.y);
                }
            }
            let t = texts(&d);
            assert!(
                t.iter().any(|x| x == "03") && t.iter().any(|x| x == "/ 12"),
                "{t:?}"
            );
            assert!(t.iter().any(|x| x == "NORTHLIGHT WORKS"));
        }
    }

    /// `text` with every decimal number cut to 6 places, so drawings that differ only by
    /// rounding (a place moved into a block and back) compare equal.
    fn rounded(text: &str) -> String {
        let mut out = String::new();
        let mut num = String::new();
        let flush = |num: &mut String, out: &mut String| {
            if num.contains('.') {
                match num.parse::<f64>() {
                    Ok(v) => {
                        let v = format!("{v:.6}");
                        out.push_str(if v == "-0.000000" { "0.000000" } else { &v });
                    }
                    Err(_) => out.push_str(num),
                }
            } else {
                out.push_str(num);
            }
            num.clear();
        };
        for c in text.chars() {
            let starts = c == '-' && num.is_empty();
            if c.is_ascii_digit() || c == '.' || starts || (c == 'e' && !num.is_empty()) {
                num.push(c);
            } else {
                flush(&mut num, &mut out);
                out.push(c);
            }
        }
        flush(&mut num, &mut out);
        out
    }

    fn drawn(sheet: &Sheet, project: &Project, logo: Option<&crate::logo::Logo>) -> String {
        let mut d = Drawing::new(sheet.size());
        let mut spots = Vec::new();
        frame_and_spots(sheet, project, "1:2", (2, 3), logo, &mut d, &mut spots);
        rounded(&format!("{:?}\n{spots:?}", d.items))
    }

    #[test]
    fn a_built_in_title_block_as_a_template_draws_the_same() {
        use std::sync::Arc;
        let logo = crate::logo::parse(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 60 20"><rect width="60" height="20"/></svg>"#,
        )
        .unwrap();
        let mut checked = 0;
        for block in [
            TitleBlock::Iso,
            TitleBlock::Ansi,
            TitleBlock::Border,
            TitleBlock::None,
        ] {
            for paper in [drift_core::PaperSize::A3, drift_core::PaperSize::AnsiB] {
                for fields in FieldSet::ALL {
                    for portrait in [false, true] {
                        let mut sheet = Sheet::new("Plate");
                        sheet.title_block = block;
                        sheet.paper = paper;
                        sheet.portrait = portrait;
                        sheet.fields.number = "DR-001".into();
                        sheet.fields.author = "CP".into();
                        sheet.fields.date = "2026-12-19".into();
                        sheet.revisions.push(Revision {
                            rev: "B".into(),
                            date: "2026-12-19".into(),
                            description: "Issued".into(),
                            by: "CP".into(),
                            issue: None,
                        });
                        let project = Project {
                            name: "Mill".into(),
                            number: "P-7".into(),
                            client: "Ada".into(),
                            fields,
                            ..Project::default()
                        };
                        let t = builtin_template(&sheet, &project).unwrap();
                        let mut as_template = sheet.clone();
                        as_template.set_template(Some(Arc::new(t)));
                        assert!(as_template.template().is_some());
                        for logo in [None, Some(&logo)] {
                            assert_eq!(
                                drawn(&as_template, &project, logo),
                                drawn(&sheet, &project, logo),
                                "{block:?} on {paper:?}, {fields:?}, portrait {portrait}"
                            );
                        }
                        assert_eq!(border(&as_template), border(&sheet));
                        assert_eq!(view_area(&as_template), view_area(&sheet));
                        assert_eq!(title_block_bounds(&as_template), title_block_bounds(&sheet));
                        checked += 1;
                    }
                }
            }
        }
        assert_eq!(checked, 32);
    }

    #[test]
    fn the_latest_revisions_date_and_description_fill_their_tokens() {
        let project = Project::default();
        let mut sheet = Sheet::new("Plan");
        let read = |sheet: &Sheet, text: &str| {
            let value = |k: &str| sheet_token(k, sheet, &sheet.fields, &project, "1:1", (1, 1));
            drift_core::title_template::fill_tokens(text, value)
        };
        let text = "{rev} {rev_date|-} {rev_description|none}";
        assert_eq!(read(&sheet, text), "- - none");
        for (rev, date) in [("A", "2026-01-05"), ("B", "2026-02-01")] {
            sheet.revisions.push(Revision {
                rev: rev.into(),
                date: date.into(),
                description: format!("Issue {rev}"),
                ..Revision::default()
            });
        }
        assert_eq!(read(&sheet, text), "B 2026-02-01 Issue B");
    }

    #[test]
    fn a_cell_too_low_for_its_value_leaves_it_out() {
        for (high, drawn) in [(4.0, false), (9.0, true)] {
            let (mut d, mut spots) = (Drawing::new(DVec2::splat(100.0)), Vec::new());
            let max = DVec2::new(40.0, high);
            let field = Some(SheetField::Title);
            cell(
                &mut d,
                &mut spots,
                field,
                DVec2::ZERO,
                max,
                "Title",
                "Plate",
                2.5,
            );
            let texts: Vec<(&str, f64)> = d
                .items
                .iter()
                .filter_map(|i| match &i.prim {
                    Prim::Text { text, height, .. } => Some((text.as_str(), *height)),
                    _ => None,
                })
                .collect();
            assert!(texts.iter().all(|(_, h)| *h > 0.0), "{texts:?}");
            assert_eq!(texts.iter().any(|(t, _)| *t == "Plate"), drawn);
            assert!(spots[0].height > 0.0);
        }
    }

    #[test]
    fn a_template_fills_its_tokens_and_sets_its_fields() {
        use drift_core::{TemplateBorder, TemplateDraw, TemplateItem, TextLook};
        use std::sync::Arc;
        let t = TitleBlockTemplate {
            name: "Studio".into(),
            border: Some(TemplateBorder {
                left: 15.0,
                margin: 8.0,
                marks: false,
                pen: 0.5,
                color: None,
            }),
            size: DVec2::new(120.0, 30.0),
            stretch: false,
            items: vec![
                TemplateItem::new(TemplateDraw::Text {
                    at: DVec2::new(5.0, 20.0),
                    height: 4.0,
                    align: TextAlign::Left,
                    look: TextLook {
                        bold: true,
                        ..TextLook::default()
                    },
                    width: None,
                    text: "{title}".into(),
                }),
                TemplateItem::new(TemplateDraw::Text {
                    at: DVec2::new(115.0, 5.0),
                    height: 2.5,
                    align: TextAlign::Right,
                    look: TextLook::default(),
                    width: None,
                    text: "Sheet {sheet}, {job}".into(),
                }),
                TemplateItem::new(TemplateDraw::Cell {
                    min: DVec2::new(60.0, 10.0),
                    max: DVec2::new(120.0, 30.0),
                    label: "Drawing no.".into(),
                    value: "{number}".into(),
                    size: 3.0,
                }),
            ],
            revisions: RevisionTable::Boxed,
        };
        let mut sheet = Sheet::new("Plate");
        sheet.fields.number = "DR-9".into();
        sheet.set_template(Some(Arc::new(t)));
        assert_eq!(sheet.title_block, TitleBlock::Border);
        let mut d = Drawing::new(sheet.size());
        let mut spots = Vec::new();
        frame_and_spots(
            &sheet,
            &Project::default(),
            "1:1",
            (2, 4),
            None,
            &mut d,
            &mut spots,
        );
        let t = texts(&d);
        for want in ["Plate", "Sheet 2 / 4, {job}", "Drawing no.", "DR-9"] {
            assert!(t.iter().any(|x| x == want), "{want} in {t:?}");
        }
        let fields: Vec<SheetField> = spots.iter().map(|s| s.field).collect();
        assert_eq!(fields, [SheetField::Title, SheetField::Number]);
        // A field of the project's own fills its token; the sheet's value of it wins.
        let mut project = Project::default();
        project.custom.push(drift_core::CustomField {
            name: "job".into(),
            value: "J-7".into(),
        });
        for (own, want) in [("", "Sheet 2 / 4, J-7"), ("J-8", "Sheet 2 / 4, J-8")] {
            let mut sheet = sheet.clone();
            sheet.custom.insert("job".into(), own.into());
            let mut d = Drawing::new(sheet.size());
            draw_frame(&sheet, &project, "1:1", (2, 4), None, &mut d);
            assert!(texts(&d).iter().any(|x| x == want), "{want}");
        }
        // The block sits in the corner of the template's own border.
        let b = border(&sheet);
        assert_eq!((b.min, b.max), (DVec2::new(15.0, 8.0), sheet.size() - 8.0));
        let tb = title_block_bounds(&sheet).unwrap();
        assert_eq!(
            (tb.min, tb.max),
            (DVec2::new(292.0, 8.0), DVec2::new(412.0, 38.0))
        );
        assert_eq!(view_area(&sheet).min.y, 38.0);
        // An older Drift that changed the built-in title block let the template go.
        sheet.title_block = TitleBlock::Iso;
        assert!(sheet.template().is_none());
        assert!(title_block_bounds(&sheet).unwrap().max.y < 50.0);
    }

    /// Where the drawn text `text` starts (its anchor).
    fn text_at(d: &Drawing, text: &str) -> Option<DVec2> {
        d.items.iter().find_map(|i| match &i.prim {
            Prim::Text { text: t, at, .. } if t == text => Some(*at),
            _ => None,
        })
    }

    #[test]
    fn the_modern_strip_as_a_template_stretches_across_any_paper() {
        use drift_core::PaperSize;
        use std::sync::Arc;
        let logo = crate::logo::parse(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 60 20"><rect width="60" height="20"/></svg>"#,
        )
        .unwrap();
        for arch in [false, true] {
            let project = Project {
                name: "Mill house".into(),
                client: "Ada".into(),
                fields: if arch {
                    FieldSet::Architectural
                } else {
                    FieldSet::Mechanical
                },
                ..Project::default()
            };
            let t = Arc::new(builtin_template(&Sheet::new("A-101"), &project).unwrap());
            assert!(t.stretch && t.name == "Modern");
            for (paper, portrait) in [
                (PaperSize::A3, false),
                (PaperSize::A1, false),
                (PaperSize::A4, true),
                (PaperSize::AnsiD, false),
            ] {
                let mut sheet = Sheet::new("A-101");
                sheet.paper = paper;
                sheet.portrait = portrait;
                sheet.fields.number = "A-101".into();
                sheet.fields.author = "CP".into();
                let mut modern = sheet.clone();
                sheet.set_template(Some(t.clone()));
                // The same strip, frame and drawing area as the built-in one.
                assert_eq!(border(&sheet), border(&modern));
                assert_eq!(drawing_area(&sheet), drawing_area(&modern));
                assert_eq!(view_area(&sheet), view_area(&modern));
                assert_eq!(title_block_bounds(&sheet), title_block_bounds(&modern));
                let width = border(&sheet).max.x - border(&sheet).min.x;
                for logo in [None, Some(&logo)] {
                    let draw = |s: &Sheet| {
                        let mut d = Drawing::new(s.size());
                        let mut spots = Vec::new();
                        frame_and_spots(s, &project, "1:50", (3, 12), logo, &mut d, &mut spots);
                        (d, spots)
                    };
                    let (d, spots) = draw(&sheet);
                    let (m, _) = draw(&modern);
                    // All of it on the paper (texts by their anchors: bounds pad a text
                    // both ways, whatever its alignment).
                    let paper = sheet.size();
                    for it in &d.items {
                        let mut one = Drawing::new(paper);
                        let b = match &it.prim {
                            Prim::Text { at, .. } => Bounds { min: *at, max: *at },
                            _ => {
                                one.items.push(it.clone());
                                one.bounds()
                            }
                        };
                        assert!(b.min.min_element() >= -1e-9, "{paper:?} {:?}", it.prim);
                        assert!(b.max.x <= paper.x + 1e-9 && b.max.y <= paper.y + 1e-9);
                    }
                    // The sheet number reversed out of the square at the right, where the
                    // built-in strip sets it (which narrows its groups on narrow paper).
                    for t in ["03", "/ 12", "A-101"] {
                        let (a, b) = (text_at(&d, t).unwrap(), text_at(&m, t).unwrap());
                        assert!(
                            width < 260.0 || (a - b).abs().max_element() < 1e-9,
                            "{t}: {a:?} {b:?}"
                        );
                        assert!(
                            (a.x - border(&sheet).max.x).abs() < 90.0,
                            "{t} at the right"
                        );
                    }
                    // The title is there, and typed where it is.
                    assert!(texts(&d).iter().any(|t| t == "Mill house"));
                    assert!(spots.iter().any(|s| s.field == SheetField::Title));
                    assert!(spots.iter().any(|s| s.field == SheetField::Number));
                    // Who and when only where there's room, as built in.
                    let drawn = texts(&d).iter().any(|t| t == "CP");
                    assert_eq!(drawn, width >= 260.0, "{paper:?} {width}");
                    if width >= 300.0 {
                        assert_eq!(texts(&d).iter().any(|t| t == "Ada"), arch);
                    }
                    // With a logo the title moves over beside it.
                    let title = text_at(&d, "Mill house").unwrap();
                    let hx = border(&sheet).min.x + if logo.is_some() { 58.0 } else { 5.0 };
                    assert!((title.x - hx).abs() < 1e-9);
                }
                modern.title_block = TitleBlock::Modern;
            }
        }
    }

    /// A plan at 1:50 and a detail beside it on an A3 sheet, both titled, the plan's title as
    /// `set` sets it up.
    fn two_titled(set: drift_core::Caption, referenced: &[&str]) -> (Sheet, Vec<PlacedView>) {
        let mut sheet = Sheet::new("Plans");
        sheet.title_block = TitleBlock::Border;
        let mut views = Vec::new();
        for (k, (name, x)) in [("Ground floor", 100.0), ("Detail", 280.0)]
            .into_iter()
            .enumerate()
        {
            let crop = Bounds {
                min: DVec2::ZERO,
                max: DVec2::new(5000.0, 4000.0),
            };
            let view = drift_core::View::new(name, crop, 50.0);
            let mut port =
                drift_core::Viewport::new(drift_core::ViewId(k as u32), DVec2::new(x, 180.0));
            port.title = true;
            if k == 0 {
                port.caption = set.clone();
            }
            sheet.viewports.push(port.clone());
            views.push(PlacedView::new(port.view, &view, &port));
        }
        views[0].referenced_on = referenced.iter().map(|s| (*s).to_owned()).collect();
        (sheet, views)
    }

    fn views_drawn(sheet: &Sheet, views: &[PlacedView]) -> Drawing {
        let mut d = Drawing::new(sheet.size());
        draw_views(sheet, views, &Units::default(), &mut d);
        d
    }

    #[test]
    fn a_title_is_drawn_at_its_offset_with_a_scale_bar() {
        let (sheet, plain) = two_titled(Default::default(), &[]);
        let was = views_drawn(&sheet, &plain);
        let offset = DVec2::new(35.0, -12.0);
        let set = drift_core::Caption {
            offset,
            text: "Level 0".into(),
            rule: Some(70.0),
            bar: true,
            references: true,
        };
        let (sheet, views) = two_titled(set, &["A-101", "A-301"]);
        let d = views_drawn(&sheet, &views);
        // Its text, its number and its scale are all as far from where they were.
        let name = text_at(&was, "Ground floor").expect("the view's name");
        assert!(text_at(&d, "Level 0").unwrap().distance(name + offset) < 1e-9);
        assert_eq!(text_at(&d, "Ground floor"), None, "its own text instead");
        for same in ["1", "SCALE 1:50"] {
            let moved = text_at(&d, same).unwrap() - text_at(&was, same).unwrap();
            assert!(moved.distance(offset) < 1e-9, "{same}: {moved:?}");
        }
        // The rule is as long as it was given.
        let left = name + offset;
        let rule = d.items.iter().find_map(|i| match &i.prim {
            Prim::Line(a, b) if (a.x - left.x).abs() < 1e-9 => Some(b.x - a.x),
            _ => None,
        });
        assert_eq!(rule, Some(70.0));
        // The bar's boxes under the scale, starting where the text does, in round metres.
        let boxes: Vec<&Vec<DVec2>> = d
            .items
            .iter()
            .filter_map(|i| match &i.prim {
                Prim::Polyline {
                    points,
                    closed: true,
                } if points.len() == 4 => Some(points),
                _ => None,
            })
            .collect();
        let scale = text_at(&d, "SCALE 1:50").unwrap();
        assert!(!boxes.is_empty());
        assert!(boxes.iter().flat_map(|b| b.iter()).all(|p| p.y < scale.y));
        assert!((boxes[0][0].x - left.x).abs() < 1e-9);
        let on = text_at(&d, "REFERENCED ON A-101, A-301").expect("who refers to it");
        assert!(boxes.iter().flat_map(|b| b.iter()).all(|p| p.y > on.y));
        // All of it is in the title's box, and the other view's is where it was.
        let b = view_title_bounds(&sheet, &views, 0).unwrap();
        assert!(b.min.y < on.y && b.max.y > left.y && b.max.x >= left.x + 70.0);
        assert_eq!(text_at(&d, "Detail"), text_at(&was, "Detail"));
        assert_eq!(
            view_title_bounds(&sheet, &views, 1),
            view_title_bounds(&sheet, &plain, 1)
        );
        // Where a click types follows it.
        let project = Project::default();
        let spots = field_spots(&sheet, &project, &views, false, None);
        let spot = spots
            .iter()
            .find(|s| s.field == SheetField::ViewName(0))
            .unwrap();
        assert!(spot.at.distance(left) < 1e-9);
    }

    #[test]
    fn a_title_inside_a_view_that_fills_the_sheet_keeps_all_of_itself_in_it() {
        let set = drift_core::Caption {
            bar: true,
            references: true,
            ..Default::default()
        };
        let (sheet, mut views) = two_titled(set, &["A-101"]);
        views.truncate(1);
        let area = drawing_area(&sheet);
        views[0].frame.at = area.center();
        views[0].frame.size = area.size();
        let b = view_title_bounds(&sheet, &views, 0).unwrap();
        assert!(
            b.min.cmpge(area.min).all() && b.max.cmple(area.max).all(),
            "{b:?}"
        );
        // A long list of sheets goes on to more lines, every one in its box.
        views[0].frame.size = DVec2::new(80.0, 60.0);
        views[0].referenced_on = (1..=20).map(|n| format!("A-{n:03}")).collect();
        let b = view_title_bounds(&sheet, &views, 0).unwrap();
        let d = views_drawn(&sheet, &views);
        let lines: Vec<(DVec2, String)> = d
            .items
            .iter()
            .filter_map(|i| match &i.prim {
                Prim::Text { at, text, .. } if text.contains("A-0") => Some((*at, text.clone())),
                _ => None,
            })
            .collect();
        assert!(lines.len() > 1, "{lines:?}");
        for (at, text) in &lines {
            assert!(
                at.y > b.min.y && at.x + label_width(text) <= b.max.x + 1e-9,
                "{text}"
            );
        }
        let all: Vec<String> = lines.into_iter().map(|(_, t)| t).collect();
        assert_eq!(all.join(" ").matches("A-0").count(), 20);
        // In a view that fills the sheet, beside another, they stop short of its edge.
        let (sheet, mut views) = two_titled(Default::default(), &[]);
        views[0].frame.at = area.center();
        views[0].frame.size = area.size();
        views[0].referenced_on = (101..=160).map(|n| format!("A-{n}")).collect();
        let b = view_title_bounds(&sheet, &views, 0).unwrap();
        assert!(b.max.x <= area.max.x && b.min.y >= area.min.y, "{b:?}");
        // A rule shorter than the scale leaves the scale in the box.
        views[1].name = "A".into();
        views[1].caption.rule = Some(5.0);
        let b = view_title_bounds(&sheet, &views, 1).unwrap();
        let scale = text_at(&views_drawn(&sheet, &views[1..]), "SCALE 1:50").unwrap();
        assert!(b.max.x >= scale.x + label_width("Scale 1:50"), "{b:?}");
        // One without a title has no box.
        views[0].title = false;
        assert_eq!(view_title_bounds(&sheet, &views, 0), None);
    }

    #[test]
    fn a_rectangular_callout_turns_with_its_parent() {
        use drift_core::{DetailCallout, QuarterTurn, View};
        let crop = Bounds::from_center_half_size(DVec2::ZERO, DVec2::new(1000.0, 500.0));
        let mut port = drift_core::Viewport::new(drift_core::ViewId(1), DVec2::new(200.0, 150.0));
        port.turn = QuarterTurn::Left;
        let view = PlacedView::new(port.view, &View::new("Plan", crop, 10.0), &port);
        let c = DetailCallout {
            shape: DetailShape::Rectangle,
            center: DVec2::new(100.0, 0.0),
            half: DVec2::new(200.0, 50.0),
            text: "A".into(),
            // (To its right in the model.)
            angle: 0.0,
            view: drift_core::ViewId(2),
            bubble: None,
        };
        let (center, half) = callout_box(&view, &c);
        assert_eq!(
            (center, half),
            (DVec2::new(200.0, 160.0), DVec2::new(5.0, 20.0))
        );
        // Its letter is over it on the paper, level.
        let text = callout_text(&view, &c);
        assert!(
            text.min.y > 180.0 && (text.center().x - 200.0).abs() < 1e-6,
            "{text:?}"
        );
    }

    #[test]
    fn a_callout_with_a_bubble_writes_number_over_sheet() {
        use drift_core::{CalloutBubble, DetailCallout, View};
        let crop = Bounds {
            min: DVec2::ZERO,
            max: DVec2::new(1000.0, 1000.0),
        };
        let mut doc = drift_core::Document::new();
        let id = doc.add_view(View::new("Plan", crop, 10.0));
        let port = drift_core::Viewport::new(id, DVec2::new(200.0, 150.0));
        let view = PlacedView::new(id, doc.view(id).unwrap(), &port);
        for shape in [DetailShape::Circle, DetailShape::Rectangle] {
            for (angle, sheet) in [(0.6, "A-501"), (3.0, "A-501-ENLARGED-9")] {
                let mut c = DetailCallout {
                    view: id,
                    center: DVec2::new(500.0, 500.0),
                    half: DVec2::new(100.0, 100.0),
                    shape,
                    angle,
                    text: "A".into(),
                    bubble: Some(CalloutBubble {
                        leader: 12.0,
                        number: "3".into(),
                        sheet: sheet.into(),
                        note: "SIM".into(),
                    }),
                };
                let mut d = Drawing::default();
                draw_callouts(&view, std::slice::from_ref(&c), &mut d);
                let (at, ring) = callout_bubble(&view, &c).unwrap();
                // The leader starts on the outline and ends on the ring, straight out.
                let (center, half) = callout_box(&view, &c);
                let off = (at - center).abs() / half;
                let on = match shape {
                    DetailShape::Circle => off.length(),
                    DetailShape::Rectangle => off.max_element(),
                };
                assert!((on - 1.0).abs() < 1e-9, "{shape:?}");
                assert!((at.distance(ring) - 12.0 - BUBBLE_RADIUS).abs() < 1e-9);
                assert!((ring - center).perp_dot(at - center).abs() < 1e-9);
                assert!(d.items.iter().any(|i| matches!(&i.prim, Prim::Line(a, b)
                    if *a == at && (b.distance(ring) - BUBBLE_RADIUS).abs() < 1e-9)));
                // Its number over its sheet, both inside the ring; no letter.
                let (up, down) = (text_at(&d, "3").unwrap(), text_at(&d, sheet).unwrap());
                assert!(up.x == ring.x && down.x == ring.x && up.y > ring.y && down.y < ring.y);
                assert_eq!(text_at(&d, "A"), None);
                for i in &d.items {
                    let Prim::Text {
                        text, height, at, ..
                    } = &i.prim
                    else {
                        continue;
                    };
                    if text != "SIM" {
                        let bold = if text == "3" {
                            TextStyle::BOLD
                        } else {
                            TextStyle::default()
                        };
                        let half = styled_width(text, *height, bold) * 0.5;
                        for y in [0.0, *height] {
                            let corner = *at + DVec2::new(half, y);
                            assert!(corner.distance(ring) < BUBBLE_RADIUS, "{text}");
                        }
                    }
                }
                // What is beside it is past the ring, on the side away from the outline.
                let beside = text_at(&d, "SIM").unwrap().x - ring.x;
                assert!(beside * angle.cos() > 0.0 && beside.abs() > BUBBLE_RADIUS);
                // Put where it is, it has the angle and the leader it has.
                let (a, l) = bubble_to(shape, center, half, ring).unwrap();
                assert!((a - angle).abs() < 1e-9 && (l - 12.0).abs() < 1e-9);
                assert_eq!(
                    bubble_to(shape, center, half, center + half * 0.1)
                        .unwrap()
                        .1,
                    0.0
                );
                // Without one, the letter alone.
                c.bubble = None;
                let mut d = Drawing::default();
                draw_callouts(&view, &[c], &mut d);
                assert_eq!(d.items.len(), 2);
                assert!(text_at(&d, "A").is_some());
            }
        }
    }
}
