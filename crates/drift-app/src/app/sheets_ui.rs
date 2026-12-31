//! Sheets: the Sheets tab, the sheet preview on the canvas, PDF / SVG / DXF export, printing
//! and DXF import.

use crate::app::view_templates_ui::{LookOf, by_template, set_tick};
use drift_core::sheets::scale_label;
use drift_core::{PaperSize, PlacedView, Sheet, SheetId, ViewFrame, ViewId, Viewport};
use drift_draft::page::Drawing;
use drift_platform::FileType;

use crate::agent::raster::{Ground, PngSize};
use crate::agent::sketch::{Medium, SketchStyle, Tone};
use crate::app::png_preview::{PngLook, PngPreview, PngPrompt};
use crate::output::PdfPlacement;
use crate::*;

pub(crate) const PDF_FILE: FileType = FileType {
    name: "PDF",
    extensions: &["pdf"],
};
/// A title block template (#445).
pub(crate) const TITLE_BLOCK_FILE: FileType = FileType {
    name: "Drift title block",
    extensions: &[drift_io::title_blocks::TITLE_BLOCK_EXTENSION],
};
pub(crate) const SVG_FILE: FileType = FileType {
    name: "SVG",
    extensions: &["svg"],
};
pub(crate) const AI_FILE: FileType = FileType {
    name: "Adobe Illustrator",
    extensions: &["ai"],
};
pub(crate) const DXF_FILE: FileType = FileType {
    name: "DXF",
    extensions: &["dxf"],
};
pub(crate) const DWG_FILE: FileType = FileType {
    name: "DWG",
    extensions: &["dwg"],
};
pub(crate) const PNG_FILE: FileType = FileType {
    name: "PNG",
    extensions: &["png"],
};
/// How Export PNG sizes the picture.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum PngMode {
    #[default]
    Auto,
    Ppi,
    Width,
    Height,
}

pub(crate) const PROFILES_FILE: FileType = FileType {
    name: "Drift profiles for Blender",
    extensions: &["json"],
};
/// What an import brought in and what it couldn't, shown until closed.
#[derive(Clone, Debug, Default)]
pub(crate) struct ImportSummary {
    pub title: String,
    pub summary: String,
    /// Kinds of object left out, with counts.
    pub skipped: Vec<String>,
    /// What was read approximately, in sentences.
    pub notes: Vec<String>,
    /// Geometry that came in far off (see [`drift_core::FAR_MM`]), to pick.
    pub far: Vec<drift_core::EntityId>,
}

/// How the sheet preview is looked at.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct PreviewView {
    /// Paper point at the canvas centre (mm).
    pub center: DVec2,
    /// Screen points per paper mm; 0 means "fit on the next frame".
    pub zoom: f32,
}

/// A sheet left for the model by Zoom to view, as it was left: what Back to sheet brings
/// back.
#[derive(Clone, Debug)]
pub(crate) struct LeftSheet {
    pub sheet: SheetId,
    /// How it was looked at, and the canvas it was looked at in.
    preview: PreviewView,
    canvas: egui::Rect,
    /// The views picked on it: where each was among the sheet's views, the view it showed
    /// (so one that went meanwhile is not taken for its neighbour), and whether it was the
    /// one the Inspector followed.
    views: Vec<(usize, ViewId, bool)>,
    /// The annotation the Inspector showed, and every one picked.
    annotation: Option<drift_core::SheetAnnotationId>,
    annotations: std::collections::BTreeSet<drift_core::SheetAnnotationId>,
}

/// What a drag on a view in the sheet editor does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum ViewGrip {
    /// Slide the drawing inside the view.
    Pan,
    /// Move the view on the paper.
    Move,
    /// Move an edge or corner of its frame: which way each axis' edge goes (-1 the lower,
    /// 1 the upper, 0 neither).
    Resize(i8, i8),
    /// Nothing: a view that fills the drawing area stays put (Alt-drag slides its drawing).
    Fixed,
}

/// A drag on a view in progress: the view as it was, and the pointer, when it started.
#[derive(Clone, Debug)]
pub(crate) struct ViewDrag {
    sheet: SheetId,
    index: usize,
    grip: ViewGrip,
    was: PlacedView,
    from: egui::Pos2,
    /// The other picked views moving with it (by index, as they were).
    group: Vec<(usize, PlacedView)>,
    /// The picked annotations moving with it.
    annos: Vec<crate::app::sheet_select::AnnoMove>,
}

impl ViewDrag {
    /// Whether the drag only moves frames about on its sheet: no view is panned or cropped,
    /// so nothing changes on any other sheet.
    pub(crate) fn moves_frames_only(&self) -> bool {
        matches!(self.grip, ViewGrip::Move | ViewGrip::Fixed)
    }
}

/// How far `paper` may move views whose frames span `frames` and keep them all inside the
/// sheet's drawing area (a set wider than the area keeps to its lower side).
pub(crate) fn contain_set(frames: drift_core::Bounds, sheet: &Sheet, paper: DVec2) -> DVec2 {
    let area = drift_draft::sheet::drawing_area(sheet);
    let mut paper = paper;
    for k in 0..2 {
        let (lo, hi) = (area.min[k] - frames.min[k], area.max[k] - frames.max[k]);
        paper[k] = if lo <= hi { paper[k].clamp(lo, hi) } else { lo };
    }
    paper
}

/// The smallest a view's frame can be made (paper mm), and how near a handle counts (points).
const MIN_FRAME: f64 = 10.0;
const HANDLE_REACH: f32 = 8.0;
/// The room Fit frame to drawing leaves around the drawing (paper mm).
const FIT_MARGIN: f64 = 5.0;
/// What a view's Construction switch does.
const CONSTRUCTION_TIP: &str = "Construction geometry, as thin dashed lines, in this view on \
                                sheets (points and an import's fill edges stay out)";

/// The eight handles of a frame: which way each resizes (see [`ViewGrip::Resize`]).
const HANDLES: [(i8, i8); 8] = [
    (-1, -1),
    (0, -1),
    (1, -1),
    (1, 0),
    (1, 1),
    (0, 1),
    (-1, 1),
    (-1, 0),
];

/// `was` after a drag of `paper` millimetres by `grip`.
pub(crate) fn dragged_view(was: &PlacedView, grip: ViewGrip, paper: DVec2) -> PlacedView {
    let mut v = was.clone();
    let f = was.frame;
    match grip {
        ViewGrip::Fixed => {}
        ViewGrip::Pan => v.center = was.center - was.model_way(paper) * was.scale,
        ViewGrip::Move => v.frame.at = f.at + paper,
        ViewGrip::Resize(dx, dy) => {
            let b = f.bounds();
            let (mut min, mut max) = (b.min, b.max);
            // The dragged edges follow the pointer, never past the opposite ones.
            match dx {
                -1 => min.x = (min.x + paper.x).min(max.x - MIN_FRAME),
                1 => max.x = (max.x + paper.x).max(min.x + MIN_FRAME),
                _ => {}
            }
            match dy {
                -1 => min.y = (min.y + paper.y).min(max.y - MIN_FRAME),
                1 => max.y = (max.y + paper.y).max(min.y + MIN_FRAME),
                _ => {}
            }
            let at = (min + max) * 0.5;
            // A detail's circle grows about its middle.
            if was.is_round() {
                let out = DVec2::new(f64::from(dx), f64::from(dy)) * paper;
                let n = f64::from(dx.abs() + dy.abs()).max(1.0);
                let grow = 2.0 * (out.x + out.y) / n;
                v.frame.size = DVec2::splat((f.size.x + grow).max(MIN_FRAME));
                return v;
            }
            v.frame = ViewFrame {
                at,
                size: max - min,
            };
            // The drawing stays where it is on the paper: the frame only crops it.
            v.center = was.center + was.model_way(at - f.at) * was.scale;
        }
    }
    v
}

/// Keep a moved or resized view's frame inside the sheet's drawing area: a moved one slides
/// back in, a resized one stops at the edge.
fn contain(view: &mut PlacedView, sheet: &Sheet, grip: ViewGrip) {
    let area = drift_draft::sheet::drawing_area(sheet);
    let f = view.frame;
    let b = f.bounds();
    if view.is_round() && matches!(grip, ViewGrip::Resize(..)) {
        let room = (f.at - area.min).min(area.max - f.at).min_element();
        view.frame.size = DVec2::splat(f.size.x.min((room * 2.0).max(MIN_FRAME)));
        return;
    }
    let (min, max) = match grip {
        ViewGrip::Move => {
            let size = f.size.min(area.size());
            let at = f.at.max(area.min + size * 0.5).min(area.max - size * 0.5);
            (at - size * 0.5, at + size * 0.5)
        }
        ViewGrip::Resize(..) => (b.min.max(area.min), b.max.min(area.max)),
        _ => return,
    };
    let at = (min + max) * 0.5;
    // A crop leaves the drawing where it is on the paper; a move takes it along.
    if matches!(grip, ViewGrip::Resize(..)) {
        view.center += view.model_way(at - f.at) * view.scale;
    }
    view.frame = ViewFrame {
        at,
        size: max - min,
    };
}

/// Today's date as `YYYY-MM-DD` (UTC).
pub(crate) fn today() -> String {
    let secs = web_time::SystemTime::now()
        .duration_since(web_time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let days = (secs / 86_400) as i64;
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

/// The revision after `rev`: A → B … Z → AA; numbers count up.
pub(crate) fn next_revision(rev: Option<&str>) -> String {
    match rev {
        None => "A".into(),
        Some(r) if r.chars().all(|c| c.is_ascii_digit()) && !r.is_empty() => {
            (r.parse::<u64>().unwrap_or(0) + 1).to_string()
        }
        Some(r) => {
            let mut chars: Vec<u8> = r.to_ascii_uppercase().into_bytes();
            let mut i = chars.len();
            loop {
                if i == 0 {
                    chars.insert(0, b'A');
                    break;
                }
                i -= 1;
                if chars[i] == b'Z' {
                    chars[i] = b'A';
                } else if chars[i].is_ascii_uppercase() {
                    chars[i] += 1;
                    break;
                } else {
                    chars.push(b'A');
                    break;
                }
            }
            String::from_utf8(chars).unwrap_or_else(|_| "A".into())
        }
    }
}

/// The prompt for how to place a drawing with no sheets on a PDF or print (#245), as it was
/// when it opened.
pub(crate) struct PlacePrompt {
    /// What it makes: a PDF to export, or one to print.
    pub(crate) kind: Output,
    /// The 1 : 1 page's size (mm); `None` with nothing to print.
    pub(crate) page: Option<DVec2>,
    /// The fitted choice's label, with its scale.
    pub(crate) fit: String,
    /// The choice: 1 : 1 when its page is no bigger than A0, else Fit.
    pub(crate) choice: PdfPlacement,
}

/// What the output dialog (or a sheet's right-click menu) makes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Output {
    Pdf,
    /// A file for each sheet.
    Svg,
    /// An Illustrator file for each sheet.
    Ai,
    Print,
}

/// How far in from a sheet row's left edge its glyph sits: the room on its left holds the
/// chevron that opens and closes the views on it.
const TREE_INDENT: f32 = 18.0;

/// Whether a click on a sheet row at `x` landed on its chevron.
fn on_chevron(row: egui::Rect, x: f32) -> bool {
    x < row.left() + TREE_INDENT
}

/// A sheet's row in the Sheets tab: the chevron (when views are on it, `open` says whether
/// they show beneath), the sheet glyph, its number in the tertiary tone and its name; the open
/// sheet in the selected row's look. `label` is what it is called (as its tab is).
fn sheet_row(
    ui: &mut egui::Ui,
    shown: bool,
    selected: bool,
    open: Option<bool>,
    (label, number, name): (&str, &str, &str),
    clash: bool,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), theme::LIST_ROW),
        egui::Sense::click(),
    );
    // (Read as selected while it's the sheet shown, filled or not.)
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, shown, label)
    });
    let dark = ui.visuals().dark_mode;
    let n = theme::neutrals(dark);
    theme::paint_row(ui, rect, selected, response.hovered());
    if let Some(open) = open {
        let chevron = egui::Rect::from_center_size(
            egui::pos2(rect.left() + TREE_INDENT / 2.0 + 1.0, rect.center().y),
            egui::Vec2::splat(12.0),
        );
        let glyph = if open {
            crate::icons::Glyph::ChevronDown
        } else {
            crate::icons::Glyph::ChevronRight
        };
        crate::icons::glyph(ui.painter(), chevron, glyph, n.tertiary);
    }
    let icon = egui::Rect::from_center_size(
        egui::pos2(rect.left() + TREE_INDENT + 9.0, rect.center().y),
        egui::Vec2::splat(14.0),
    );
    crate::icons::glyph(
        ui.painter(),
        icon,
        crate::icons::Glyph::Sheets,
        if shown {
            theme::accent(dark)
        } else {
            n.secondary
        },
    );
    // The number, then the name, each ending in "…" at the row's right edge; a row that
    // can't show all of it names the sheet in a tooltip.
    let painter = &ui
        .painter()
        .with_clip_rect(rect.shrink2(egui::vec2(6.0, 0.0)));
    let end = rect.right() - 6.0;
    let mut x = rect.left() + TREE_INDENT + 24.0;
    let mut elided = false;
    if !number.is_empty() {
        let g = theme::one_line(
            painter,
            number,
            egui::FontId::proportional(theme::size::LABEL),
            if clash {
                theme::warning_color(dark)
            } else {
                n.tertiary
            },
            end - x,
        );
        elided |= g.elided;
        x = paint_at_left(painter, x, rect.center().y, g) + 8.0;
    }
    let family = if shown {
        theme::bold()
    } else {
        egui::FontFamily::Proportional
    };
    if x < end {
        let g = theme::one_line(
            painter,
            name,
            egui::FontId::new(theme::size::BODY, family),
            n.text,
            end - x,
        );
        elided |= g.elided;
        paint_at_left(painter, x, rect.center().y, g);
    } else {
        elided |= !name.is_empty();
    }
    let why = clash.then(|| crate::app::sheet_list_ui::number_clash(number));
    if let Some(why) = &why {
        ui.ctx()
            .accesskit_node_builder(response.id, |n| n.set_description(why.as_str()));
    }
    match (elided, why) {
        (true, Some(why)) => response.on_hover_text(format!("{label}\n{why}")),
        (false, Some(why)) => response.on_hover_text(why),
        (true, None) => response.on_hover_text(label),
        (false, None) => response,
    }
}

/// Add `item` to what a box picks; with `toggle`, one already picked is let go of instead.
fn box_pick<T: Ord + Copy>(set: &mut std::collections::BTreeSet<T>, item: T, toggle: bool) {
    if !set.insert(item) && toggle {
        set.remove(&item);
    }
}

/// Paint `galley` with its left edge at `x`, centred on `y`. Returns its right edge.
fn paint_at_left(
    painter: &egui::Painter,
    x: f32,
    y: f32,
    galley: std::sync::Arc<egui::Galley>,
) -> f32 {
    let right = x + galley.size().x;
    let at = egui::pos2(x, y - galley.size().y / 2.0);
    painter.galley(at, galley, egui::Color32::PLACEHOLDER);
    right
}

/// A view's row: under its sheet in the Sheets list (`nested`), or in the Views list. The
/// view glyph, its name, then `detail` (its scale, and where it is placed) in the tertiary
/// tone; the picked view in the selected row's look.
fn view_row(
    ui: &mut egui::Ui,
    selected: bool,
    nested: bool,
    name: &str,
    detail: &str,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), theme::LIST_ROW),
        egui::Sense::click_and_drag(),
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, selected, name)
    });
    let dark = ui.visuals().dark_mode;
    let n = theme::neutrals(dark);
    theme::paint_row(ui, rect, selected, response.hovered());
    // Nested, the glyph sits under its sheet's name, a step in from the sheet's own glyph.
    let left = rect.left() + if nested { TREE_INDENT + 24.0 } else { 6.0 };
    let icon = egui::Rect::from_center_size(
        egui::pos2(left + 9.0, rect.center().y),
        egui::Vec2::splat(14.0),
    );
    crate::icons::glyph(
        ui.painter(),
        icon,
        crate::icons::Glyph::View,
        if selected {
            theme::accent(dark)
        } else {
            n.secondary
        },
    );
    // The name first, then the detail in what room is left, each ending in "…" at the row's
    // right edge; a row that can't show all of it gives both in a tooltip.
    let painter = &ui
        .painter()
        .with_clip_rect(rect.shrink2(egui::vec2(6.0, 0.0)));
    let end = rect.right() - 6.0;
    let x = left + 24.0;
    let g = theme::one_line(
        painter,
        name,
        egui::FontId::proportional(theme::size::BODY),
        n.text,
        end - x,
    );
    let mut elided = g.elided;
    let x = paint_at_left(painter, x, rect.center().y, g) + 8.0;
    // (With less room than a short word, the detail is left to the tooltip.)
    if end - x >= 24.0 {
        let g = theme::one_line(
            painter,
            detail,
            egui::FontId::proportional(theme::size::LABEL),
            n.tertiary,
            end - x,
        );
        elided |= g.elided;
        paint_at_left(painter, x, rect.center().y, g);
    } else {
        elided |= !detail.is_empty();
    }
    if elided {
        response.on_hover_text(format!("{name} \u{b7} {detail}"))
    } else {
        response
    }
}

/// The Name row of a view's settings. True if it was typed in.
fn view_name_row(ui: &mut egui::Ui, name: &mut String) -> bool {
    let mut typing = false;
    theme::row(ui, "Name", |ui| {
        typing |= crate::theme::row_field(
            ui,
            egui::TextEdit::singleline(name)
                .hint_text("Plan, Detail A…")
                .desired_width(ui.available_width()),
        )
        .changed();
    });
    typing
}

/// A place on the paper (`mm`, from `origin`) as a number of `width`: in mm, or in inches in
/// an imperial drawing. True if it was changed.
pub(crate) fn paper_place(
    ui: &mut egui::Ui,
    width: f32,
    mm: &mut f64,
    origin: f64,
    imperial: bool,
    tip: &str,
) -> bool {
    let (per, suffix, speed) = if imperial {
        (25.4, " in", 0.0625)
    } else {
        (1.0, " mm", 1.0)
    };
    let mut shown = (*mm - origin) / per;
    let field = egui::DragValue::new(&mut shown)
        .speed(speed)
        .max_decimals(4)
        .suffix(suffix);
    let changed = theme::drag_sized(ui, width, field)
        .on_hover_text(tip)
        .changed();
    if changed && shown.is_finite() {
        *mm = origin + shown * per;
    }
    changed
}

/// What a view's typed place and size are kept within on `sheet`: the drawing area, for a
/// view whose `frame` is inside it (as a dragged view is kept); the paper, for one put outside
/// the border on purpose (so a slip of the keys can't send it out of reach).
fn typed_limits(sheet: &Sheet, frame: ViewFrame) -> Bounds {
    let area = drift_draft::sheet::drawing_area(sheet);
    let b = frame.bounds();
    // (Within rounding: a view snapped to the border is inside it.)
    let slack = DVec2::splat(1e-6);
    if b.min.cmpge(area.min - slack).all() && b.max.cmple(area.max + slack).all() {
        area
    } else {
        Bounds {
            min: DVec2::ZERO.min(b.min),
            max: sheet.size().max(b.max),
        }
    }
}

/// How far a view's `frame` can reach either side of its middle on each axis, within
/// [`typed_limits`]: half the most its typed size can be.
fn typed_room(sheet: &Sheet, frame: ViewFrame) -> DVec2 {
    let within = typed_limits(sheet, frame);
    (frame.at - within.min)
        .min(within.max - frame.at)
        .max(DVec2::splat(MIN_FRAME * 0.5))
}

/// A size in the model (`mm`, from `least` to `most`) as a number row in the drawing's units.
/// True if it was changed.
fn model_size_row(
    ui: &mut egui::Ui,
    label: &str,
    mm: &mut f64,
    (least, most): (f64, f64),
    units: drift_core::Units,
    tip: &str,
) -> bool {
    let per = units.length.mm_per_unit();
    let mut shown = *mm / per;
    let mut changed = false;
    theme::row(ui, label, |ui| {
        changed = theme::drag(
            ui,
            egui::DragValue::new(&mut shown)
                .speed(1.0)
                .max_decimals(4)
                .suffix(format!(" {}", units.length.symbol())),
        )
        .on_hover_text(tip)
        .changed();
    });
    if changed && shown.is_finite() {
        *mm = (shown * per).min(most).max(least);
    }
    changed
}

/// One of a view's actions, as its menus offer them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum ViewAction {
    /// Place it on this sheet (again, if it is already there).
    Place(SheetId),
    /// Call out a detail of a view on the sheet.
    Detail,
    /// Fit scale to frame.
    Fit,
    /// Fill drawing area.
    Fill,
    /// Fit frame to drawing.
    FitFrame,
    /// Turn it a quarter turn on the sheet it is picked on, with the views picked with it.
    Turn(drift_core::QuarterTurn),
    Zoom,
    /// Copy it with the geometry in its crop and its notes and dimensions (on the sheet it is
    /// picked on, it is placed there too).
    Duplicate,
    /// A second view of the same part of the model, with its settings (on the sheet it is
    /// picked on, it is placed there too); with `detailing`, with the notes and dimensions
    /// drawn in it alone, and the sheet's through it.
    DuplicateView {
        detailing: bool,
    },
    /// A new sheet for it (for each of the views picked in the Views list), with it on it.
    SheetEach,
    /// Move it, from the sheet it is picked on, to this one.
    MoveTo(SheetId),
    /// Take it off the sheet it is picked on.
    Remove,
    /// Delete it from the model.
    Delete,
    /// Follow this view template, or none.
    Template(Option<drift_core::ViewTemplateId>),
}

/// The ways a view is turned: what the menus call it, and its glyph.
pub(crate) const TURNS: [(drift_core::QuarterTurn, &str, crate::icons::Glyph); 2] = [
    (
        drift_core::QuarterTurn::Right,
        "Turn 90° clockwise",
        crate::icons::Glyph::TurnCw,
    ),
    (
        drift_core::QuarterTurn::Left,
        "Turn 90° counterclockwise",
        crate::icons::Glyph::TurnCcw,
    ),
];
const TURN_TIP: &str =
    "On this sheet only: the view turns about its middle, and its title stays level";

/// Which of a view's actions a menu offers. Every menu of a view (its rows in the Sheets
/// panel, the Inspector's ⋯, the right-click on a sheet or on the model) is this one list, in
/// this order, less what doesn't apply there.
#[derive(Default)]
pub(crate) struct ViewActions {
    /// The sheet it would be placed on (its label), and whether it is already there.
    pub(crate) place: Option<(SheetId, String, bool)>,
    /// Fit scale to frame and Fill drawing area (a view on a sheet).
    pub(crate) frame: bool,
    /// Turn it (a view on a sheet).
    pub(crate) turn: bool,
    /// Detail view (a view on the sheet shown).
    pub(crate) detail: bool,
    pub(crate) zoom: bool,
    /// Duplicate view, with or without its notes and dimensions, and Duplicate with contents
    /// (one view picked).
    pub(crate) duplicate: bool,
    /// How many views of the Views list Place puts on the sheet, when several are picked
    /// there (0 or 1: the one).
    pub(crate) count: usize,
    /// New sheet for each view (several picked in the Views list).
    pub(crate) each_sheet: bool,
    /// The other sheets it can move to (a view on a sheet).
    pub(crate) moves: Vec<(SheetId, String)>,
    /// Remove from sheet (a view on a sheet).
    pub(crate) remove: bool,
    /// Delete view, and whether that asks first (it does for a view on a sheet, and the item
    /// then ends in "…").
    pub(crate) delete: Option<bool>,
    /// Several views picked: Remove and Delete act on them all.
    pub(crate) several: bool,
    /// The view templates there are to follow (`DriftApp::template_choices`).
    pub(crate) templates: Vec<(Option<drift_core::ViewTemplateId>, String, bool)>,
}

/// A view's menu: the actions `a` offers, in the one order. Returns the one chosen.
/// A picked view's "Export view as PNG…" in a right-click menu: whether it was chosen. It
/// opens Export PNG on Selected view.
pub(crate) fn export_view_item(ui: &mut egui::Ui) -> bool {
    let chosen = ui
        .button("Export view as PNG…")
        .on_hover_text(
            "A picture of this view by itself, as a sheet shows it: its size, background and \
             look are chosen next",
        )
        .clicked();
    if chosen {
        ui.close();
    }
    chosen
}

pub(crate) fn view_actions(ui: &mut egui::Ui, a: &ViewActions) -> Option<ViewAction> {
    let mut chose = None;
    if let Some((sheet, label, here)) = &a.place {
        let text = if a.count > 1 {
            format!("Place {} views on {label}", a.count)
        } else if *here {
            format!("Place again on {label}")
        } else {
            format!("Place on {label}")
        };
        if theme::name_item(ui, &text).clicked() {
            chose = Some(ViewAction::Place(*sheet));
        }
    }
    if a.each_sheet
        && ui
            .button("New sheet for each view")
            .on_hover_text("A new sheet for each of the picked views, with the view on it")
            .clicked()
    {
        chose = Some(ViewAction::SheetEach);
    }
    if a.detail
        && ui
            .button("Detail view")
            .on_hover_text("Outline part of a view, then place its enlarged detail on the sheet")
            .clicked()
    {
        chose = Some(ViewAction::Detail);
    }
    if a.frame {
        if ui
            .button("Fit scale to frame")
            .on_hover_text("Center the drawing in the view at the largest scale that fits")
            .clicked()
        {
            chose = Some(ViewAction::Fit);
        }
        if ui
            .button("Fit frame to drawing")
            .on_hover_text(
                "Close its frame in on what it draws, with a little room around; the \
                 drawing stays where it is on the sheet, at its scale",
            )
            .clicked()
        {
            chose = Some(ViewAction::FitFrame);
        }
        if ui
            .button("Fill drawing area")
            .on_hover_text(
                "Frame it to the sheet's whole drawing area, cropping more or less of the model",
            )
            .clicked()
        {
            chose = Some(ViewAction::Fill);
        }
    }
    for (by, label, _) in TURNS.into_iter().filter(|_| a.turn) {
        if ui.button(label).on_hover_text(TURN_TIP).clicked() {
            chose = Some(ViewAction::Turn(by));
        }
    }
    if a.zoom
        && ui
            .button("Zoom to view")
            .on_hover_text("Show its crop on the model canvas")
            .clicked()
    {
        chose = Some(ViewAction::Zoom);
    }
    if a.duplicate {
        if ui
            .button("Duplicate view")
            .on_hover_text(
                "A second view of the same part of the model, with the same scale, layers \
                 and switches. Nothing in the model is copied",
            )
            .clicked()
        {
            chose = Some(ViewAction::DuplicateView { detailing: false });
        }
        if ui
            .button("Duplicate view with notes and dimensions")
            .on_hover_text(
                "A second view of the same part of the model that also draws the notes and \
                 dimensions drawn in this view alone (and on a sheet, copies of the sheet's \
                 notes and dimensions through it)",
            )
            .clicked()
        {
            chose = Some(ViewAction::DuplicateView { detailing: true });
        }
    }
    if a.duplicate
        && ui
            .button("Duplicate with contents")
            .on_hover_text(
                "A new view of a copy of what it shows: the geometry in its crop with its \
                 dimensions and notes, copied beside the model (and on a sheet, the sheet's \
                 notes and dimensions through it), as one step",
            )
            .clicked()
    {
        chose = Some(ViewAction::Duplicate);
    }
    if !a.moves.is_empty() {
        ui.menu_button("Move to sheet", |ui| {
            for (sheet, label) in &a.moves {
                if theme::name_item(ui, label).clicked() {
                    chose = Some(ViewAction::MoveTo(*sheet));
                }
            }
        });
    }
    if !a.templates.is_empty() {
        ui.menu_button("View template", |ui| {
            for (id, name, on) in &a.templates {
                if theme::menu_check(ui, *on, name, "").clicked() {
                    chose = Some(ViewAction::Template(*id));
                    ui.close();
                }
            }
        });
    }
    let above = a.place.is_some()
        || a.each_sheet
        || a.detail
        || a.frame
        || a.zoom
        || a.duplicate
        || !a.moves.is_empty()
        || !a.templates.is_empty();
    if above && (a.remove || a.delete.is_some()) {
        ui.separator();
    }
    if a.remove
        && ui
            .button("Remove from sheet")
            .on_hover_text("Take it off this sheet; it stays in the model, for placing again")
            .clicked()
    {
        chose = Some(ViewAction::Remove);
    }
    if let Some(asks) = a.delete {
        let label = match (a.several, asks) {
            (true, true) => "Delete views\u{2026}",
            (true, false) => "Delete views",
            (false, true) => "Delete view\u{2026}",
            (false, false) => "Delete view",
        };
        let tip = if a.several {
            "Delete them from the model, and so from every sheet they are on"
        } else {
            "Delete it from the model, and so from every sheet it is on"
        };
        if ui.button(label).on_hover_text(tip).clicked() {
            chose = Some(ViewAction::Delete);
        }
    }
    chose
}

/// A placed view being dragged from under its sheet in the Sheets list: dropped on another
/// sheet's row, it moves there.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct PlacedDrag {
    pub(crate) sheet: SheetId,
    pub(crate) index: usize,
}

/// Views being dragged from the Views list, in the list's order: dropped on a sheet (its
/// row, or the paper), they are placed there.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct ViewsDrag(pub(crate) Vec<ViewId>);

/// The Views list of the Sheets panel: what narrows it, and the views picked in it.
#[derive(Default)]
pub(crate) struct ViewsList {
    /// Only the views whose names contain this (any case).
    pub(crate) filter: String,
    /// Only the views on no sheet.
    pub(crate) not_placed: bool,
    /// The views picked (Shift/Ctrl-click picks several). One picked alone is also the
    /// drawing's picked view.
    pub(crate) picked: std::collections::BTreeSet<ViewId>,
    /// Where a Shift-click's run starts: the view last clicked without Shift.
    pub(crate) anchor: Option<ViewId>,
    /// Deleting the picked ones is waiting for a yes (some are on sheets).
    pub(crate) confirm_delete: bool,
    /// Open the list, if it is folded, when it is next drawn.
    pub(crate) reveal: bool,
}

impl ViewsList {
    /// Let go of the views picked in the list: the drawing's picked view was picked
    /// somewhere else (on the canvas, on a sheet), alone.
    pub(crate) fn let_go(&mut self) {
        self.picked.clear();
        self.anchor = None;
        self.confirm_delete = false;
    }
}

/// What the rows of the Sheets list asked for in a frame, done once they are all drawn.
#[derive(Default)]
struct SheetListActions {
    /// Each sheet row's top and bottom, for dropping a dragged row between them.
    spots: Vec<(SheetId, f32, f32)>,
    /// Each group's heading: the group, and its top and bottom.
    headings: Vec<(String, f32, f32)>,
    /// A group's heading clicked: it folds or opens.
    fold: Option<String>,
    /// What a heading's menu asked for, and the menu of several picked sheets.
    group: Option<(String, crate::app::sheet_set_ui::HeadingChoice)>,
    several: Option<crate::app::sheet_list_ui::SeveralChoice>,
    /// The sheet whose row is being dragged, and the one let go of.
    dragging: Option<SheetId>,
    dropped: Option<SheetId>,
    /// A sheet's menu, and what was chosen in it.
    chose: Option<(SheetId, crate::app::sheet_editor::SheetMenu)>,
    /// A view picked under a sheet: the sheet, the view's index on it, the view.
    pick_placed: Option<(SheetId, usize, ViewId)>,
    /// The same of a view whose menu was used, and what was chosen in it.
    view_chose: Option<(SheetId, usize, ViewId, ViewAction)>,
    /// A view moved from one sheet to another: from, its index there, to.
    move_to: Option<(SheetId, usize, SheetId)>,
    /// Views of the Views list dropped on a sheet: they, the sheet.
    place_on: Option<(Vec<ViewId>, SheetId)>,
}

impl DriftApp {
    /// The file name without its extension, for exports.
    pub(crate) fn file_stem(&self) -> String {
        let name = &self.drawing.file.name;
        name.rsplit_once('.')
            .map_or(name.as_str(), |(s, _)| s)
            .to_owned()
    }

    /// The sheet shown in the Sheets tab and the preview (the first, if none is picked).
    pub(crate) fn current_sheet(&self) -> Option<SheetId> {
        self.drawing
            .view
            .active_sheet
            .filter(|id| self.drawing.editor.doc.sheet(*id).is_some())
            .or_else(|| self.drawing.editor.doc.sheets().next().map(|(id, _)| id))
    }

    /// A new sheet titled after the file.
    pub(crate) fn fresh_sheet(&self, name: &str) -> Sheet {
        self.fresh_sheet_in(&self.drawing.editor.doc, name)
    }

    /// The same for `doc`.
    pub(crate) fn fresh_sheet_in(&self, doc: &Document, name: &str) -> Sheet {
        let mut sheet = Sheet::new(name);
        let last = doc.sheets().last().map(|(_, s)| s.fields.number.clone());
        sheet.fields.number = crate::app::sheet_editor::free_sheet_number(doc, last.as_deref());
        // (After the last sheet, and with it.)
        let group = doc.sheets().last();
        sheet.set_group = group.map(|(_, s)| s.set_group.clone()).unwrap_or_default();
        // The title is the project's; with no project name yet, the file's.
        if doc.project().name.trim().is_empty() {
            sheet.fields.title = self.file_stem();
        }
        sheet.fields.date = today();
        // The title block template new sheets start with (#445), if one is set.
        if let Some(t) = &self.new_drawing.title_block {
            sheet.set_template(Some(t.clone()));
        }
        // (The last sheet's master, before that; and its paper, which the master's guides are on.)
        if let Some((_, last)) = doc.sheets().last()
            && let Some(master) = last.master.and_then(|id| doc.sheet_master(id))
        {
            master.give(&mut sheet);
            sheet.master = last.master;
            (sheet.paper, sheet.portrait) = (last.paper, last.portrait);
        }
        sheet
    }

    /// A view of the whole drawing fitted on `sheet`, at the drawing's own scale if it fits,
    /// and where it goes there (see [`crate::output::sheet_view`]). The model's dimensions and
    /// notes show in it only at that scale, the annotation scale (#426).
    fn fitted_view(&self, sheet: &Sheet) -> (drift_core::View, Viewport) {
        let scale = self.drawing.editor.doc.draft_style().scale;
        let (view, port) =
            crate::output::sheet_view(self.fit_bounds(), sheet, self.imperial(), scale);
        (view.annotated_for(scale), port)
    }

    /// Bring the hatch patterns up to date with the drawing's own, before fills are drawn.
    pub(crate) fn sync_patterns(&mut self) {
        self.hatch_patterns
            .update(self.drawing.editor.doc.custom_patterns());
    }

    /// `View n`, for the first `n` no view is called.
    pub(crate) fn next_view_name(&self) -> String {
        drift_edit::tools::view::next_view_name(&self.drawing.editor.doc)
    }

    /// Add a new, empty sheet after the others, in the open undo step.
    pub(crate) fn push_sheet(&mut self) -> SheetId {
        let n = self.drawing.editor.doc.sheets().count() + 1;
        let mut sheet = self.fresh_sheet(&format!("Sheet {n}"));
        // The first sheet names the project after the file: every sheet's title.
        if !sheet.fields.title.is_empty() {
            let mut project = self.drawing.editor.doc.project().clone();
            project.name = std::mem::take(&mut sheet.fields.title);
            self.drawing.editor.doc.set_project(project);
        }
        self.drawing.editor.doc.add_sheet(sheet)
    }

    /// A new, empty sheet: views go on it from the Views list or with V (Add view).
    pub(crate) fn add_sheet(&mut self) -> SheetId {
        self.drawing.editor.doc.begin();
        let id = self.push_sheet();
        self.drawing.editor.commit("New sheet");
        self.drawing.view.active_sheet = Some(id);
        self.drawing.view.sheet_view = 0;
        id
    }

    /// A new view of the whole drawing on sheet `id`, filling the space clear of the title
    /// block, picked: one undo step.
    pub(crate) fn add_whole_view(&mut self, id: SheetId) {
        let Some(mut sheet) = self.drawing.editor.doc.sheet(id).cloned() else {
            return;
        };
        let (mut view, mut port) = self.fitted_view(&sheet);
        view.name = self.next_view_name();
        self.drawing.editor.doc.begin();
        let added = self.drawing.editor.doc.add_view(view);
        port.view = added;
        sheet.viewports.push(port);
        let index = sheet.viewports.len() - 1;
        self.drawing.editor.doc.set_sheet(id, sheet);
        self.drawing.editor.commit("Add view");
        self.drawing.view.sheet_view = index;
        self.drawing.picked_view = Some(added);
        self.drawing.view.view_set = None;
        self.drawing.view.sheet_pick = crate::app::sheet_editor::SheetPick::View;
    }

    /// Change a sheet, and the picked view on it (`view`: its index and its new state).
    /// Typing into their fields merges into one undo step.
    pub(crate) fn update_sheet(
        &mut self,
        id: SheetId,
        sheet: Sheet,
        view: Option<(usize, PlacedView)>,
        typing: bool,
    ) {
        // (A locked view keeps its place, and at the same scale its crop.)
        let view = view.map(|(i, v)| (i, self.kept_view(id, &sheet, i, v)));
        let doc = &self.drawing.editor.doc;
        let view = view.filter(|(i, v)| doc.placed_views(&sheet).get(*i) != Some(v));
        if doc.sheet(id) == Some(&sheet) && view.is_none() {
            return;
        }
        // A view's place or size typed is a move or a resize, as when it is dragged.
        let placed = |v: &(usize, PlacedView)| {
            let was = doc.placed_views(&sheet).get(v.0)?.frame;
            let mut only = v.1.clone();
            only.frame = was;
            let rest_same =
                doc.sheet(id) == Some(&sheet) && doc.placed_views(&sheet).get(v.0) == Some(&only);
            match (rest_same, v.1.frame.size == was.size) {
                (true, true) => Some("Move view on sheet"),
                (true, false) if v.1.frame.at == was.at => Some("Resize view"),
                _ => None,
            }
        };
        // Only its number: the same step as when it is typed on its ring.
        let numbered = |v: &(usize, PlacedView)| {
            let was = doc.placed_views(&sheet).get(v.0)?.number.clone();
            let mut only = v.1.clone();
            only.number = was;
            (doc.sheet(id) == Some(&sheet) && doc.placed_views(&sheet).get(v.0) == Some(&only))
                .then_some("View number")
        };
        let label = match typing {
            true => view.as_ref().and_then(placed).unwrap_or("Edit sheet text"),
            false => view.as_ref().and_then(numbered).unwrap_or("Edit sheet"),
        };
        let unmarked = self.drawing.editor.doc.unmarked_openings();
        // (The export dialog may be open beside its setup: ticked as it is set there.)
        self.tick_as_exported(id, sheet.exported);
        self.drawing.editor.doc.begin();
        self.drawing.editor.doc.set_sheet(id, sheet);
        if let Some((i, v)) = view {
            self.drawing.editor.doc.set_placed_view(id, i, &v);
        }
        let key = format!("sheet {}", id.0);
        self.commit_typing(label, typing.then_some(key.as_str()));
        self.say_marked(unmarked);
    }

    /// The export dialog, if it is open, ticks sheet `id` as In exports is about to be.
    pub(crate) fn tick_as_exported(&mut self, id: SheetId, exported: bool) {
        if (self.drawing.output_dialog.is_some() || self.cad_dialog)
            && self.drawing.editor.doc.sheet(id).map(|s| s.exported) != Some(exported)
        {
            if exported {
                self.drawing.pdf_left_out.remove(&id);
            } else {
                self.drawing.pdf_left_out.insert(id);
            }
        }
    }

    /// Every sheet as a page (or, with no sheets, a fitted A3 sheet).
    pub(crate) fn pages(&mut self, painter: &egui::Painter) -> Vec<Drawing> {
        self.pages_for(painter, false)
    }

    /// [`Self::pages`], or with `ai` for Illustrator files: hatches whole, unless they are to
    /// be lines there too.
    pub(crate) fn pages_for(&mut self, painter: &egui::Painter, ai: bool) -> Vec<Drawing> {
        let doc = &self.drawing.editor.doc;
        let mut sheets: Vec<(Sheet, Vec<PlacedView>)> = doc
            .sheets()
            .map(|(_, s)| (s.clone(), doc.placed_views(s)))
            .collect();
        let mut made_up = false;
        if sheets.is_empty() {
            let sheet = self.fresh_sheet("Sheet 1");
            let (view, port) = self.fitted_view(&sheet);
            let placed = PlacedView::new(port.view, &view, &port);
            sheets.push((sheet, vec![placed]));
            made_up = true;
        }
        let count = sheets.len();
        self.sync_patterns();
        let whole = (ai && self.ai_swatches).then(|| self.hatch_patterns.kept_whole());
        let patterns = whole.as_ref().unwrap_or(&self.hatch_patterns);
        // (Mid block edit, with the block as it now stands.)
        let mut pages: Vec<Drawing> = crate::output::as_finished(&mut self.drawing.editor, |ed| {
            sheets
                .iter()
                .enumerate()
                .map(|(i, (s, views))| {
                    crate::output::sheet_drawing(ed, patterns, painter, s, views, (i + 1, count))
                })
                .collect()
        });
        if made_up {
            crate::output::unnamed(&mut pages);
        }
        pages
    }

    #[cfg(test)]
    /// [`Self::placed_pdf_bytes`] with no sheets fitted to A3 (for tests).
    pub(crate) fn pdf_bytes(&mut self, painter: &egui::Painter) -> Vec<u8> {
        self.placed_pdf_bytes(painter, PdfPlacement::Fit)
    }

    /// The sheets chosen for the PDF and print, as a PDF. Each keeps its number in the whole
    /// set ("2 / 5"), so a reissued sheet matches the set it belongs to. A drawing with no
    /// sheets is placed as `placement` says.
    pub(crate) fn placed_pdf_bytes(
        &mut self,
        painter: &egui::Painter,
        placement: PdfPlacement,
    ) -> Vec<u8> {
        // Only 1 : 1 with no sheets builds the drawing here (the sheets build it below).
        let no_sheets = self.drawing.editor.doc.sheets().next().is_none();
        if placement == PdfPlacement::TrueScale && no_sheets {
            self.sync_patterns();
            let patterns = &self.hatch_patterns;
            let true_scale = crate::output::as_finished(&mut self.drawing.editor, |ed| {
                placement.true_scale_page(ed, patterns, painter)
            });
            if let Some(d) = true_scale {
                return drift_io::pdf::write(&[d], &self.file_stem());
            }
        }
        let chosen: Vec<bool> = self
            .drawing
            .editor
            .doc
            .sheets()
            .map(|(id, _)| !self.drawing.pdf_left_out.contains(&id))
            .collect();
        let mut pages = self.pages(painter);
        if chosen.contains(&true) && chosen.len() == pages.len() {
            let mut keep = chosen.into_iter();
            pages.retain(|_| keep.next().unwrap_or(true));
        }
        drift_io::pdf::write(&pages, &self.file_stem())
    }

    /// Export a PDF: with several sheets, first a dialog to choose which; with none, first a
    /// prompt for how to place the drawing (#245).
    pub(crate) fn export_pdf(&mut self, painter: &egui::Painter) {
        match self.drawing.editor.doc.sheets().take(2).count() {
            2 => self.open_output_dialog(Output::Pdf),
            0 => self.open_place_prompt(painter, Output::Pdf),
            _ => self.write_pdf(painter, PdfPlacement::Fit),
        }
    }

    fn write_pdf(&mut self, painter: &egui::Painter, placement: PdfPlacement) {
        let bytes = self.placed_pdf_bytes(painter, placement);
        let name = format!("{}.pdf", self.file_stem());
        self.files.export(&name, PDF_FILE, bytes);
    }

    /// The current sheet as SVG.
    pub(crate) fn svg_text(&mut self, painter: &egui::Painter) -> String {
        let pages = self.pages(painter);
        let index = self
            .current_sheet()
            .and_then(|id| self.drawing.editor.doc.sheets().position(|(s, _)| s == id))
            .unwrap_or(0);
        drift_io::svg::write(&pages[index.min(pages.len() - 1)])
    }

    /// Export an SVG: with several sheets, first a dialog to choose which, a file each.
    pub(crate) fn export_svg(&mut self, painter: &egui::Painter) {
        if self.drawing.editor.doc.sheets().nth(1).is_some() {
            self.open_output_dialog(Output::Svg);
            return;
        }
        let text = self.svg_text(painter);
        let name = format!("{}.svg", self.file_stem());
        self.files.export(&name, SVG_FILE, text.into_bytes());
    }

    /// Export an Illustrator file: with several sheets, first a dialog to choose which, a
    /// file each; with none, the model at true size.
    pub(crate) fn export_ai(&mut self, painter: &egui::Painter) {
        match self.drawing.editor.doc.sheets().take(2).count() {
            2 => self.open_output_dialog(Output::Ai),
            0 => self.export_model_ai(painter),
            _ => {
                let Some(page) = self.pages_for(painter, true).into_iter().next() else {
                    return;
                };
                let name = format!("{}.ai", self.file_stem());
                if let Some(bytes) = self.ai_bytes(&page) {
                    self.files.export(&name, AI_FILE, bytes);
                }
            }
        }
    }

    /// Export the model (or the selection) at 1 : 1 as an Illustrator file, a layer for each
    /// of the drawing's.
    pub(crate) fn export_model_ai(&mut self, painter: &egui::Painter) {
        let Some(d) = self.model_page_for(painter, false, true, None) else {
            self.status_next = Some("Nothing to export: no geometry that prints".into());
            return;
        };
        let name = format!("{}.ai", self.file_stem());
        if let Some(bytes) = self.ai_bytes(&d) {
            self.files.export(&name, AI_FILE, bytes);
        }
    }

    /// A page as an Illustrator file, with what is to be said of it once it is written; or it is
    /// said why there is none.
    fn ai_bytes(&mut self, page: &Drawing) -> Option<Vec<u8>> {
        match drift_io::ai::write(page) {
            Ok((bytes, note)) => {
                self.export_note = note;
                Some(bytes)
            }
            Err(e) => {
                self.status_next = Some(format!("Couldn't export: {e}"));
                None
            }
        }
    }

    /// The model at true size on a page fitted to it: the selection, or (with nothing picked)
    /// everything that prints. `None` when there is nothing to draw.
    pub(crate) fn model_page(&mut self, painter: &egui::Painter) -> Option<Drawing> {
        self.model_page_of(painter, false)
    }

    /// [`Self::model_page`], or with `whole` everything that prints whatever is picked.
    pub(crate) fn model_page_of(
        &mut self,
        painter: &egui::Painter,
        whole: bool,
    ) -> Option<Drawing> {
        self.model_page_for(painter, whole, false, None)
    }

    /// [`Self::model_page_of`] for a picture: with the kinds of annotation Export PNG has on.
    pub(crate) fn model_page_png(
        &mut self,
        painter: &egui::Painter,
        whole: bool,
    ) -> Option<Drawing> {
        self.model_page_for(painter, whole, false, Some(self.png_shows))
    }

    /// [`Self::model_page_of`], or with `ai` for an Illustrator file (see [`Self::pages_for`]).
    fn model_page_for(
        &mut self,
        painter: &egui::Painter,
        whole: bool,
        ai: bool,
        kinds: Option<crate::output::Annotated>,
    ) -> Option<Drawing> {
        self.sync_patterns();
        let only = if whole { None } else { self.model_scope() };
        let kept = (ai && self.ai_swatches).then(|| self.hatch_patterns.kept_whole());
        let patterns = kept.as_ref().unwrap_or(&self.hatch_patterns);
        // (Model exports go by the one switch; a picture by its own choices.)
        let kinds = kinds.unwrap_or(if self.model_annotations {
            crate::output::Annotated::ALL
        } else {
            crate::output::Annotated::BARE
        });
        let page = |ed: &mut Editor| {
            crate::output::model_page_showing(ed, patterns, painter, only.as_ref(), kinds)
        };
        // Mid block edit: everything with the block as it now stands; the selection (of the
        // drawing as it is here, where its ids are) as it is, the copy being edited not in it.
        let d = if only.is_some() {
            page(&mut self.drawing.editor)
        } else {
            crate::output::as_finished(&mut self.drawing.editor, page)
        };
        (!d.items.is_empty()).then_some(d)
    }

    /// Export the model (or the selection) at 1 : 1 as SVG or PDF.
    pub(crate) fn export_model(&mut self, painter: &egui::Painter, pdf: bool) {
        let Some(d) = self.model_page(painter) else {
            self.status_next = Some("Nothing to export: no geometry that prints".into());
            return;
        };
        let stem = self.file_stem();
        if pdf {
            let bytes = drift_io::pdf::write(&[d], &stem);
            self.files.export(&format!("{stem}.pdf"), PDF_FILE, bytes);
        } else {
            let text = drift_io::svg::write(&d);
            self.files
                .export(&format!("{stem}.svg"), SVG_FILE, text.into_bytes());
        }
    }

    /// The hand-drawn look Export PNG gives the picture, if any.
    pub(crate) fn png_sketch(&self) -> Option<SketchStyle> {
        self.png_by_hand.then_some(self.png_sketch_style)
    }

    /// How Export PNG draws the picture's lines: by hand or not, and how heavy.
    pub(crate) fn png_lines(&self) -> crate::agent::raster::Lines {
        crate::agent::raster::Lines {
            sketch: self.png_sketch(),
            weights: self.png_weights,
        }
    }

    /// How big Export PNG makes the picture, from its choices.
    pub(crate) fn png_size(&self) -> PngSize {
        match self.png_mode {
            PngMode::Auto => PngSize::Auto,
            PngMode::Ppi => PngSize::Ppi(self.png_ppi),
            PngMode::Width => PngSize::Width(self.png_px),
            PngMode::Height => PngSize::Height(self.png_px),
        }
    }

    /// The selection (or everything that prints; with `whole`, everything whatever is
    /// picked) as a PNG at Export PNG's choices (see [`crate::agent::raster::model_png`]).
    /// `None` when nothing prints.
    pub(crate) fn png_bytes(
        &mut self,
        painter: &egui::Painter,
        whole: bool,
    ) -> Option<Result<Vec<u8>, String>> {
        let (d, n) = self.png_page(painter, whole)?;
        Some(crate::agent::raster::model_png(
            &d,
            n,
            self.png_size(),
            self.png_ground,
            self.png_lines(),
        ))
    }

    /// The views picked, by themselves on paper (see [`crate::output::views_drawing`]): those
    /// picked on the sheet shown, as it has them; or the one whose crop is picked on the model
    /// canvas (with nothing else picked), as a sheet would have it, at its scale. `None` with
    /// no view picked, or when they draw nothing.
    pub(crate) fn picked_views_page(&mut self, painter: &egui::Painter) -> Option<Drawing> {
        let (sheet, views) = if self.drawing.view.sheet_preview {
            let sheet = self
                .drawing
                .editor
                .doc
                .sheet(self.current_sheet()?)?
                .clone();
            let picked = self.picked_views(&sheet);
            let views: Vec<PlacedView> = (self.drawing.editor.doc.placed_views(&sheet))
                .into_iter()
                .enumerate()
                .filter(|(i, _)| picked.contains(i))
                .map(|(_, v)| v)
                .collect();
            (sheet, views)
        } else {
            if !crate::commands::When::PickedView.holds(self) {
                return None;
            }
            // A sheet of its own, never kept, with the view on it.
            let view = self.drawing.picked_view?;
            let mut sheet = Sheet::new("");
            let middle = sheet.size() / 2.0;
            sheet.viewports.push(Viewport::new(view, middle));
            let views = self.drawing.editor.doc.placed_views(&sheet);
            (sheet, views)
        };
        if views.is_empty() {
            return None;
        }
        self.sync_patterns();
        let ed = self.drawing.finished_for_preview();
        let d = crate::output::views_drawing(ed, &self.hatch_patterns, painter, &sheet, &views);
        let d = d.fitted(crate::output::MODEL_MARGIN);
        // (Something other than the paper under each view.)
        let drawn = |i: &drift_draft::page::Item| {
            !matches!(i.prim, drift_draft::page::Prim::Fill { mask: true, .. })
        };
        d.items.iter().any(drawn).then_some(d)
    }

    /// What Export PNG and Copy as PNG make a picture of, and the scale it is for: the views
    /// picked on the sheet shown (on its paper, 1 : 1), else the selection, else (or with
    /// `whole`) everything that prints. `None` when nothing prints.
    pub(crate) fn png_page(
        &mut self,
        painter: &egui::Painter,
        whole: bool,
    ) -> Option<(Drawing, f64)> {
        if !whole && let Some(d) = self.picked_views_page(painter) {
            return Some((d, 1.0));
        }
        let d = self.model_page_png(painter, whole)?;
        Some((d, self.drawing.editor.doc.draft_style().scale))
    }

    /// Export PNG's pages as its choices have them: everything that prints, what is picked,
    /// and whether that is views picked on a sheet (which show what their views show).
    fn png_pages(&mut self, painter: &egui::Painter) -> (Option<Drawing>, Option<Drawing>, bool) {
        let whole = self.model_page_png(painter, true);
        let views = self.picked_views_page(painter);
        let on_sheet = views.is_some();
        let selection = if on_sheet {
            views
        } else if self.model_scope().is_some() {
            self.model_page_png(painter, false)
        } else {
            None
        };
        (whole, selection, on_sheet)
    }

    /// Export PNG: first the dialog with its size and background.
    pub(crate) fn export_png(&mut self, painter: &egui::Painter) {
        let (whole, selection, on_sheet) = self.png_pages(painter);
        if whole.is_none() && selection.is_none() {
            self.status_next = Some("Nothing to export: no geometry that prints".into());
            return;
        }
        self.png_dialog = Some(PngPrompt {
            whole_drawing: selection.is_none(),
            whole,
            selection,
            n: self.drawing.editor.doc.draft_style().scale,
            selection_n: if on_sheet {
                1.0
            } else {
                self.drawing.editor.doc.draft_style().scale
            },
            views: on_sheet,
            preview: PngPreview::default(),
        });
    }

    /// The selection (or everything that prints) on the clipboard as a picture, at Export
    /// PNG's choices. (On Windows it goes as PNG and as a bitmap with alpha, so it pastes
    /// clear into browsers and Canva.)
    pub(crate) fn copy_png(&mut self, ctx: &egui::Context, painter: &egui::Painter, whole: bool) {
        let Some((d, n)) = self.png_page(painter, whole) else {
            self.status_next = Some("Nothing to copy: no geometry that prints".into());
            return;
        };
        let picture = crate::agent::raster::model_picture(
            &d,
            n,
            self.png_size(),
            self.png_ground,
            self.png_lines(),
        );
        match picture {
            Ok((p, _)) => {
                let (w, h) = (p.width(), p.height());
                // The clipboard takes these bytes as they are, as straight RGBA: so each pixel
                // is built from its straight values (not premultiplied again by egui).
                let pixels = crate::agent::raster::straight_rgba(&p)
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|c| egui::Color32::from_rgba_premultiplied(c[0], c[1], c[2], c[3]))
                    .collect();
                ctx.copy_image(egui::ColorImage::new([w as usize, h as usize], pixels));
                self.status_next = Some(format!("Copied a {w} × {h} px picture"));
            }
            Err(e) => self.status_next = Some(format!("Couldn't copy: {e}")),
        }
    }

    fn write_png(&mut self, painter: &egui::Painter, whole: bool) {
        match self.png_bytes(painter, whole) {
            None => self.status_next = Some("Nothing to export: no geometry that prints".into()),
            Some(Ok(bytes)) => {
                let name = format!("{}.png", self.file_stem());
                self.files.export(&name, PNG_FILE, bytes);
            }
            Some(Err(e)) => self.status_next = Some(format!("Couldn't export: {e}")),
        }
    }

    /// Export PNG's choices: what, how big, on what, and its look.
    fn png_choices(
        &mut self,
        ui: &mut egui::Ui,
        prompt: &mut PngPrompt,
        plan: Option<crate::agent::raster::PngPlan>,
    ) {
        ui.horizontal(|ui| {
            ui.add_enabled_ui(prompt.selection.is_some(), |ui| {
                let name = if prompt.views {
                    "Selected view"
                } else {
                    "Selection"
                };
                theme::radio_value(ui, &mut prompt.whole_drawing, false, name).on_hover_text(
                    if prompt.views {
                        "The view picked, as a sheet shows it: at its scale, cropped, with its \
                         layers and looks"
                    } else {
                        "What is picked in the drawing"
                    },
                );
            });
            ui.add_enabled_ui(prompt.whole.is_some(), |ui| {
                theme::radio_value(ui, &mut prompt.whole_drawing, true, "Whole drawing");
            });
        });
        ui.add_space(6.0);
        theme::radio_value(ui, &mut self.png_mode, PngMode::Auto, "Auto")
            .on_hover_text("3000 to 6000 pixels on its longer side");
        ui.horizontal(|ui| {
            theme::radio_value(ui, &mut self.png_mode, PngMode::Ppi, "PPI");
            let r = theme::drag_sized(
                ui,
                80.0,
                egui::DragValue::new(&mut self.png_ppi)
                    .range(1.0..=2400.0)
                    .speed(1.0)
                    .max_decimals(0),
            )
            .on_hover_text("Pixels per inch of paper, at the annotation scale");
            if r.changed() || r.gained_focus() {
                self.png_mode = PngMode::Ppi;
            }
        });
        ui.horizontal(|ui| {
            theme::radio_value(ui, &mut self.png_mode, PngMode::Width, "Width");
            theme::radio_value(ui, &mut self.png_mode, PngMode::Height, "Height");
            let r = theme::drag_sized(
                ui,
                80.0,
                egui::DragValue::new(&mut self.png_px)
                    .range(32..=16_000)
                    .speed(10.0)
                    .suffix(" px"),
            )
            .on_hover_text("The picture's width or height in pixels; the other follows");
            if (r.changed() || r.gained_focus())
                && !matches!(self.png_mode, PngMode::Width | PngMode::Height)
            {
                self.png_mode = PngMode::Width;
            }
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            theme::radio_value(ui, &mut self.png_ground, Ground::Clear, "Clear")
                .on_hover_text("No background, in the drawing's own colors");
            theme::radio_value(ui, &mut self.png_ground, Ground::White, "White")
                .on_hover_text("On a white background");
            theme::radio_value(
                ui,
                &mut self.png_ground,
                Ground::WhiteInk,
                "Clear, white ink",
            )
            .on_hover_text("No background, all drawn in white: to go on something dark");
        });
        ui.add_space(4.0);
        self.png_weight_rows(ui);
        ui.add_space(4.0);
        self.png_style_rows(ui);
        ui.add_space(4.0);
        // (Views picked on a sheet show what their views show.)
        let of_views = prompt.views && !prompt.whole_drawing;
        ui.add_enabled_ui(!of_views, |ui| self.png_show_rows(ui))
            .response
            .on_disabled_hover_text("A view picked on a sheet shows what the view shows");
        ui.add_space(4.0);
        let size = match plan {
            Some(p) if p.reduced => format!(
                "{} × {} px at {:.0} ppi: reduced to the most Drift makes",
                p.width,
                p.height,
                p.ppi()
            ),
            // (A width or height is exact; otherwise text is measured by its box.)
            Some(p) if matches!(self.png_mode, PngMode::Width | PngMode::Height) => {
                format!("{} × {} px at {:.0} ppi", p.width, p.height, p.ppi())
            }
            Some(p) => format!("About {} × {} px at {:.0} ppi", p.width, p.height, p.ppi()),
            None => "Nothing to draw".into(),
        };
        ui.label(egui::RichText::new(size).small().weak());
    }

    /// Export PNG's annotations: each kind in the picture or left out of it.
    fn png_show_rows(&mut self, ui: &mut egui::Ui) {
        use crate::output::Annotated;
        ui.horizontal(|ui| {
            ui.label("Annotations");
            if ui.small_button("All").clicked() {
                self.png_shows = Annotated::ALL;
            }
            if ui.small_button("None").clicked() {
                self.png_shows = Annotated {
                    centres: false,
                    ..Annotated::BARE
                };
            }
        });
        let k = &mut self.png_shows;
        let rows: [(&mut bool, &str, &str); 7] = [
            (
                &mut k.dimensions,
                "Dimensions",
                "Dimensions, ordinates among them",
            ),
            (&mut k.notes, "Notes", "Notes and their leaders"),
            (&mut k.callouts, "Callouts", "Hole and chamfer callouts"),
            (
                &mut k.marks,
                "Section and elevation marks",
                "Section lines and elevation marks, with their flags",
            ),
            (
                &mut k.grids,
                "Grid bubbles",
                "The names at the ends of grid lines (the lines stay)",
            ),
            (
                &mut k.levels,
                "Levels and slopes",
                "Level, coordinate and slope markers",
            ),
            (
                &mut k.centres,
                "Center marks",
                "Center marks and center lines",
            ),
        ];
        egui::Grid::new("png_shows").num_columns(2).show(ui, |ui| {
            for (i, (on, name, hint)) in rows.into_iter().enumerate() {
                theme::checkbox(ui, on, name).on_hover_text(hint);
                if i % 2 == 1 {
                    ui.end_row();
                }
            }
        });
    }

    /// Export PNG's line weights: all of them heavier or lighter, and thin and thick further
    /// apart or closer.
    fn png_weight_rows(&mut self, ui: &mut egui::Ui) {
        use crate::agent::raster::LineWeights;
        let percent = |r: std::ops::RangeInclusive<f64>| 100.0 * r.start()..=100.0 * r.end();
        let rows: [(&str, &str, &mut f64, _, bool); 2] = [
            (
                "Line weight",
                "How heavy every line is, in this picture only: 100 % is as drawn",
                &mut self.png_weights.weight,
                percent(LineWeights::WEIGHTS),
                true,
            ),
            (
                "Contrast",
                "How far apart thin and thick lines are, in this picture only: 0 makes them \
                 all alike, 100 % is as drawn",
                &mut self.png_weights.contrast,
                percent(LineWeights::CONTRASTS),
                false,
            ),
        ];
        for (name, hint, value, range, logarithmic) in rows {
            ui.horizontal(|ui| {
                let left = egui::Layout::left_to_right(egui::Align::Center);
                ui.allocate_ui_with_layout(egui::vec2(72.0, 20.0), left, |ui| {
                    ui.set_min_width(72.0);
                    ui.label(name).on_hover_text(hint);
                });
                let mut shown = (*value * 100.0).round();
                if theme::value_slider(ui, &mut shown, range, " %", logarithmic).changed() {
                    *value = shown / 100.0;
                }
            });
        }
        if self.png_weights != LineWeights::default()
            && ui
                .button("Reset line weights")
                .on_hover_text("Lines as heavy as the drawing has them")
                .clicked()
        {
            self.png_weights = LineWeights::default();
        }
    }

    /// Export PNG's look: clean, or by hand and how.
    fn png_style_rows(&mut self, ui: &mut egui::Ui) {
        // A row's name, the names all as wide.
        let named = |ui: &mut egui::Ui, name: &str| {
            let left = egui::Layout::left_to_right(egui::Align::Center);
            ui.allocate_ui_with_layout(egui::vec2(72.0, 20.0), left, |ui| {
                ui.set_min_width(72.0);
                ui.label(name)
            })
            .inner
        };
        let preset = SketchStyle::PRESETS
            .iter()
            .find(|(_, _, p)| self.png_sketch_style.looks_like(p));
        let look = match preset {
            _ if !self.png_by_hand => "Clean",
            Some((name, ..)) => name,
            None => "Custom",
        };
        ui.horizontal(|ui| {
            named(ui, "Style");
            egui::ComboBox::from_id_salt("png_look")
                .icon(theme::combo_icon)
                .selected_text(look)
                .width(160.0)
                .show_ui(ui, |ui| {
                    if ui.selectable_label(!self.png_by_hand, "Clean").clicked() {
                        self.png_by_hand = false;
                    }
                    for (name, hint, preset) in SketchStyle::PRESETS {
                        let on = look == name;
                        if ui.selectable_label(on, name).on_hover_text(hint).clicked() {
                            self.png_by_hand = true;
                            self.png_sketch_style = SketchStyle {
                                seed: self.png_sketch_style.seed,
                                ..preset
                            };
                        }
                    }
                });
        });
        if !self.png_by_hand {
            return;
        }
        ui.add_space(6.0);
        let style = &mut self.png_sketch_style;
        ui.horizontal(|ui| {
            named(ui, "Lines");
            ui.allocate_ui(egui::vec2(160.0, 24.0), |ui| {
                ui.set_width(160.0);
                let media = [(Medium::Felt, "Felt pen"), (Medium::Pencil, "Pencil")];
                if let Some(to) = theme::segmented(ui, style.medium, &media) {
                    style.medium = to;
                }
            });
        });
        ui.horizontal(|ui| {
            named(ui, "Tone").on_hover_text("How filled areas are shaded");
            let tones = [
                (Tone::Wash, "Colored pencil"),
                (Tone::Marker, "Marker"),
                (Tone::Lines, "Fine lines"),
                (Tone::Water, "Watercolor"),
            ];
            let shown = tones.iter().find(|(t, _)| *t == style.tone);
            egui::ComboBox::from_id_salt("png_tone")
                .icon(theme::combo_icon)
                .selected_text(shown.map_or("", |(_, name)| name))
                .width(160.0)
                .show_ui(ui, |ui| {
                    for (tone, name) in tones {
                        ui.selectable_value(&mut style.tone, tone, name);
                    }
                });
        });
        let mut loose = style.looseness * 100.0;
        let mut past = (style.overshoot * 100.0).round();
        let row =
            |ui: &mut egui::Ui, name: &str, hint: &str, slider: &mut dyn FnMut(&mut egui::Ui)| {
                ui.horizontal(|ui| {
                    named(ui, name).on_hover_text(hint);
                    slider(ui);
                });
            };
        row(
            ui,
            "Looseness",
            "How far lines wander: 0 is ruled",
            &mut |ui| {
                if theme::value_slider(ui, &mut loose, 0.0..=100.0, " %", false).changed() {
                    style.looseness = loose / 100.0;
                }
            },
        );
        row(
            ui,
            "Overshoot",
            "How far lines run on past corners, for the size of the picture: 0 stops them there",
            &mut |ui| {
                if theme::value_slider(ui, &mut past, 0.0..=100.0, " %", false).changed() {
                    style.overshoot = past / 100.0;
                }
            },
        );
        theme::checkbox(ui, &mut style.lettering, "Hand lettering")
            .on_hover_text("Text in a draughtsman's capitals; off keeps its own font");
        if ui
            .button("Redraw")
            .on_hover_text("The same drawing by hand again, a little different")
            .clicked()
        {
            style.seed = style.seed.wrapping_add(1);
        }
    }

    /// The Export PNG dialog: how big (automatic, a PPI, or a width or height in pixels) and
    /// on what, with the size in pixels it makes; then the file.
    pub(crate) fn png_window(&mut self, ctx: &egui::Context) {
        let Some(mut prompt) = self.png_dialog.take() else {
            return;
        };
        let title = "Export PNG";
        let dark = ctx.global_style().visuals.dark_mode;
        let (mut close, mut go, mut copy) = (false, false, false);
        let (page, n) = prompt.page();
        let plan = page.and_then(|d| crate::agent::raster::png_plan(d, n, self.png_size()));
        // The picture beside its choices, where there's room: the window takes most of the
        // screen, so the picture is big, and is resized by its edges.
        let screen = ctx.content_rect().size();
        let wide = screen.x >= 840.0;
        let shows_were = self.png_shows;
        let least = egui::vec2(780.0, 520.0);
        let most = (screen - egui::vec2(24.0, 24.0)).max(least);
        let mut window = theme::dialog(ctx, title).id(egui::Id::new("png_export"));
        if wide {
            window = window
                .resizable(true)
                .min_size(least)
                .max_size(most)
                .default_size((screen * 0.8).max(least).min(most));
        }
        window.show(ctx, |ui| {
            if !wide {
                ui.set_width(400.0);
            }
            if theme::dialog_title(ui, title, true) {
                close = true;
            }
            let animate = self.animates();
            let look = PngLook {
                ground: self.png_ground,
                sketch: self.png_sketch(),
                weights: self.png_weights,
                pen_k: plan.map_or(1.0, |p| p.pen_k),
                exact: plan.filter(|p| !p.reduced).map(|_| self.png_size()),
            };
            if wide {
                // The choices keep their width; the picture has the rest, as high as
                // the window leaves over its buttons.
                const CHOICES: f32 = 340.0;
                // (Its buttons go under it; never more than the screen has.)
                // All that goes beside and under the picture is taken off what the window
                // has, spacing and all, with some to spare: anything wider or higher than
                // the window would have it grow to fit, frame after frame.
                let gap = ui.spacing().item_spacing;
                let room = ui.available_size().max(least).min(most);
                let high = (room.y - 64.0 - 3.0 * gap.y - 8.0).max(380.0);
                let across = (room.x - CHOICES - 8.0 - 3.0 * gap.x - 8.0).max(380.0);
                ui.horizontal_top(|ui| {
                    ui.allocate_ui(egui::vec2(across, high), |ui| {
                        ui.vertical(|ui| {
                            prompt.show_preview(ui, high, look, animate, &mut self.wheel)
                        });
                    });
                    ui.add_space(8.0);
                    ui.vertical(|ui| {
                        ui.set_width(CHOICES);
                        ui.set_max_width(CHOICES);
                        let area = egui::ScrollArea::vertical()
                            .id_salt("png_choices")
                            .max_height(high);
                        theme::scroll(ui, area, |ui| {
                            ui.set_max_width(CHOICES - 20.0);
                            self.png_choices(ui, &mut prompt, plan);
                        });
                    });
                });
            } else {
                prompt.show_preview(ui, 228.0, look, animate, &mut self.wheel);
                ui.add_space(6.0);
                self.png_choices(ui, &mut prompt, plan);
            }
            theme::dialog_buttons(ui, |ui| {
                if ui.add(theme::primary_button("Export…", dark)).clicked() {
                    go = true;
                }
                if ui
                    .button("Copy")
                    .on_hover_text(
                        "Put the picture on the clipboard instead, to paste (Edit → Copy as PNG)",
                    )
                    .clicked()
                {
                    copy = true;
                }
                if ui.button("Cancel").clicked() {
                    close = true;
                }
            });
        });
        // Other kinds of annotation chosen: the pages drawn again, and the picture of them.
        if self.png_shows != shows_were {
            let painter = ctx.layer_painter(egui::LayerId::background());
            let (whole, selection, _) = self.png_pages(&painter);
            (prompt.whole, prompt.selection) = (whole, selection);
            prompt.preview.forget();
        }
        let whole = prompt.whole_drawing;
        if copy {
            let painter = ctx.layer_painter(egui::LayerId::background());
            self.copy_png(ctx, &painter, whole);
        } else if go {
            let painter = ctx.layer_painter(egui::LayerId::background());
            self.write_png(&painter, whole);
        } else if !close {
            self.png_dialog = Some(prompt);
        }
    }

    /// The model as DXF R12 text (for tests).
    #[cfg(test)]
    pub(crate) fn dxf_text(&mut self, painter: &egui::Painter) -> String {
        let bytes = self
            .cad_bytes(painter, crate::output::CadFormat::DxfR12)
            .unwrap_or_default();
        String::from_utf8(bytes).unwrap_or_default()
    }

    /// The model at full size as a CAD file (for tests).
    #[cfg(test)]
    pub(crate) fn cad_bytes(
        &mut self,
        painter: &egui::Painter,
        format: crate::output::CadFormat,
    ) -> Result<Vec<u8>, String> {
        self.cad_bytes_noting(painter, format).map(|(b, _)| b)
    }

    /// The model at full size as a CAD file, and what to say of it (see
    /// [`crate::output::cad_file_noting`]).
    pub(crate) fn cad_bytes_noting(
        &mut self,
        painter: &egui::Painter,
        format: crate::output::CadFormat,
    ) -> Result<(Vec<u8>, Option<String>), String> {
        self.sync_patterns();
        let patterns = &self.hatch_patterns;
        crate::output::as_finished(&mut self.drawing.editor, |ed| {
            crate::output::cad_file_noting(ed, patterns, painter, format)
        })
    }

    /// Export DWG / DXF: first the dialog choosing the format.
    pub(crate) fn export_dxf(&mut self) {
        self.cad_dialog = true;
        self.refill_output_dialog();
        self.fill_file_names();
    }

    /// Whether a DWG or DXF in the dialog's format has the sheets as layouts: where there are any,
    /// and the format has layouts.
    pub(crate) fn cad_layouts(&self) -> bool {
        let some = self.drawing.editor.doc.sheets().next().is_some();
        let has = cfg!(feature = "dwg") && self.cad_format != crate::output::CadFormat::DxfR12;
        self.cad_sheets && some && has
    }

    /// The sheets the dialog was left with, for layouts (none where there are to be none); the
    /// choice is kept.
    pub(crate) fn sheets_for_cad(&mut self) -> Vec<SheetId> {
        if !self.cad_layouts() {
            return Vec::new();
        }
        self.keep_output_choice();
        self.chosen_sheets()
    }

    /// [`Self::cad_bytes_noting`] with `sheets` as layouts.
    #[cfg_attr(not(feature = "dwg"), allow(unused_variables))]
    pub(crate) fn cad_bytes_with(
        &mut self,
        painter: &egui::Painter,
        format: crate::output::CadFormat,
        sheets: &[SheetId],
    ) -> Result<(Vec<u8>, Option<String>), String> {
        #[cfg(feature = "dwg")]
        if !sheets.is_empty() {
            self.sync_patterns();
            let patterns = &self.hatch_patterns;
            return crate::output::as_finished(&mut self.drawing.editor, |ed| {
                crate::output::cad_sheets_noting(ed, patterns, painter, format, sheets)
            });
        }
        self.cad_bytes_noting(painter, format)
    }

    fn write_cad(
        &mut self,
        painter: &egui::Painter,
        format: crate::output::CadFormat,
        sheets: &[SheetId],
    ) {
        match self.cad_bytes_with(painter, format, sheets) {
            Ok((bytes, note)) => {
                let name = format!("{}.{}", self.file_stem(), format.extension());
                let kind = match format {
                    crate::output::CadFormat::Dwg => DWG_FILE,
                    _ => DXF_FILE,
                };
                self.export_note = note;
                self.files.export(&name, kind, bytes);
            }
            Err(e) => self.status_next = Some(format!("Couldn't export: {e}")),
        }
    }

    /// The Export DWG / DXF dialog: which format, then the file.
    pub(crate) fn cad_window(&mut self, ctx: &egui::Context) {
        use crate::output::CadFormat;
        if !self.cad_dialog {
            return;
        }
        let title = "Export DWG / DXF";
        let dark = ctx.global_style().visuals.dark_mode;
        let (mut close, mut go) = (false, false);
        theme::dialog(ctx, title)
            .id(egui::Id::new("cad_export"))
            .show(ctx, |ui| {
                ui.set_width(380.0);
                if theme::dialog_title(ui, title, true) {
                    close = true;
                }
                ui.label(
                    egui::RichText::new(if self.cad_layouts() {
                        "The model at full size, and the sheets as layouts."
                    } else {
                        "The model at full size, in the drawing's units, with its layers."
                    })
                    .weak(),
                );
                ui.add_space(6.0);
                for format in CadFormat::ALL {
                    #[cfg(not(feature = "dwg"))]
                    if format != CadFormat::DxfR12 {
                        continue;
                    }
                    crate::theme::radio_value(ui, &mut self.cad_format, format, format.label());
                    ui.indent(format.extension(), |ui| {
                        ui.label(egui::RichText::new(format.hint()).small().weak());
                    });
                }
                let mut chosen = 1;
                if cfg!(feature = "dwg") && self.drawing.editor.doc.sheets().next().is_some() {
                    ui.add_space(6.0);
                    let has = self.cad_format != CadFormat::DxfR12;
                    ui.add_enabled_ui(has, |ui| {
                        theme::checkbox(ui, &mut self.cad_sheets, "Sheets as layouts")
                            .on_hover_text(
                                "Each sheet is a layout tab, its views viewports at their scale",
                            )
                            .on_disabled_hover_text("R12 has no layouts");
                    });
                    if self.drawing.editor.doc.sheets().nth(1).is_none() {
                        // (The one there is, whatever In exports says: the tick is on.)
                        self.drawing.pdf_left_out.clear();
                        self.drawing.output_once = true;
                    } else if self.cad_layouts() {
                        chosen = self.sheet_ticks(ui, 180.0);
                    }
                }
                theme::dialog_buttons(ui, |ui| {
                    if ui
                        .add_enabled(chosen > 0, theme::primary_button("Export…", dark))
                        .clicked()
                    {
                        go = true;
                    }
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                });
            });
        if go {
            self.cad_dialog = false;
            let painter = ctx.layer_painter(egui::LayerId::background());
            let sheets = self.sheets_for_cad();
            self.write_cad(&painter, self.cad_format, &sheets);
        } else if close {
            self.cad_dialog = false;
        }
    }

    /// With no sheets, the scale the fitted A3 sheet of a PDF or print has, as the prompt
    /// labels it: `Fit to A3 (1:5)`.
    pub(crate) fn fit_label(&self) -> String {
        let sheet = self.fresh_sheet("Sheet 1");
        let imperial = self.imperial();
        let (view, _) = self.fitted_view(&sheet);
        format!(
            "Fit to {} ({})",
            sheet.paper.label(),
            scale_label(view.scale, imperial)
        )
    }

    /// Open the prompt for how to place a drawing with no sheets: the 1 : 1 page is made once
    /// here, for its size, and preselected only when it is no bigger than A0 (#245).
    pub(crate) fn open_place_prompt(&mut self, painter: &egui::Painter, kind: Output) {
        self.sync_patterns();
        let patterns = &self.hatch_patterns;
        let page = crate::output::as_finished(&mut self.drawing.editor, |ed| {
            PdfPlacement::TrueScale.true_scale_page(ed, patterns, painter)
        })
        .map(|d| d.size);
        let (long, short) = PaperSize::A0.sides();
        let fits = |p: DVec2| p.max_element() <= long + 0.5 && p.min_element() <= short + 0.5;
        let choice = if page.is_some_and(fits) {
            PdfPlacement::TrueScale
        } else {
            PdfPlacement::Fit
        };
        self.pdf_place_dialog = Some(PlacePrompt {
            kind,
            page,
            fit: self.fit_label(),
            choice,
        });
    }

    /// The 1 : 1 choice's label, with its page's size in the drawing's units: `1:1 on a
    /// 130 x 90 mm page`.
    pub(crate) fn true_scale_label(&self, page: Option<DVec2>) -> String {
        let Some(p) = page else {
            return "1:1 (nothing to print)".into();
        };
        let units = self.drawing.editor.doc.units();
        let length = units.length;
        if length.is_metric() {
            // Whole millimetres: the margin and line widths make the rest noise.
            let side = |v: f64| units.format_length(v.round());
            format!(
                "1:1 on a {} x {} {} page",
                side(p.x),
                side(p.y),
                length.symbol()
            )
        } else {
            let side = |v: f64| units.format_length(v);
            format!("1:1 on a {} x {} page", side(p.x), side(p.y))
        }
    }

    /// Export PDF or Print with no sheets: how to place the drawing, at 1 : 1 or fitted to a
    /// sheet (#245). Cancel exports and prints nothing.
    pub(crate) fn pdf_place_window(&mut self, ctx: &egui::Context) {
        let Some(prompt) = &self.pdf_place_dialog else {
            return;
        };
        let (kind, page, fit, mut choice) =
            (prompt.kind, prompt.page, prompt.fit.clone(), prompt.choice);
        let true_scale = self.true_scale_label(page);
        let (title, action) = match kind {
            Output::Pdf | Output::Svg | Output::Ai => ("Export PDF", "Export…"),
            Output::Print => ("Print", "Print…"),
        };
        let dark = ctx.global_style().visuals.dark_mode;
        let (mut close, mut go) = (false, false);
        theme::dialog(ctx, title)
            .id(egui::Id::new("pdf_placement"))
            .show(ctx, |ui| {
                ui.set_width(380.0);
                if theme::dialog_title(ui, title, true) {
                    close = true;
                }
                ui.label(
                    egui::RichText::new("This drawing has no sheets. How should it be placed?")
                        .weak(),
                );
                ui.add_space(6.0);
                let choices = [
                    (
                        PdfPlacement::TrueScale,
                        true_scale,
                        "True scale: the drawing at full size with a 5 mm margin, its \
                         dimensions and notes at paper size",
                        page.is_some(),
                    ),
                    (
                        PdfPlacement::Fit,
                        fit,
                        "On one sheet with a title block, at the scale that fits",
                        true,
                    ),
                ];
                for (placement, label, hint, enabled) in choices {
                    ui.add_enabled_ui(enabled, |ui| {
                        crate::theme::radio_value(ui, &mut choice, placement, label);
                    });
                    ui.indent(hint, |ui| {
                        ui.label(egui::RichText::new(hint).small().weak());
                    });
                }
                theme::dialog_buttons(ui, |ui| {
                    if ui.add(theme::primary_button(action, dark)).clicked() {
                        go = true;
                    }
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                });
            });
        if go {
            self.pdf_place_dialog = None;
            self.make_output(ctx, kind, choice);
        } else if close {
            self.pdf_place_dialog = None;
        } else if let Some(prompt) = &mut self.pdf_place_dialog {
            prompt.choice = choice;
        }
    }

    /// Print: with several sheets, first a dialog to choose which; with none, first a prompt
    /// for how to place the drawing (#245).
    pub(crate) fn print(&mut self, painter: &egui::Painter) {
        match self.drawing.editor.doc.sheets().take(2).count() {
            2 => self.open_output_dialog(Output::Print),
            0 => self.open_place_prompt(painter, Output::Print),
            _ => self.open_to_print(painter, PdfPlacement::Fit),
        }
    }

    /// Choose the sheets for a PDF or print, then make it.
    pub(crate) fn output_window(&mut self, ctx: &egui::Context) {
        let Some(kind) = self.drawing.output_dialog else {
            return;
        };
        let title = match kind {
            Output::Pdf => "Export PDF",
            Output::Svg => "Export SVG",
            Output::Ai => "Export Illustrator",
            Output::Print => "Print",
        };
        let dark = ctx.global_style().visuals.dark_mode;
        let (mut close, mut go) = (false, false);
        theme::dialog(ctx, title)
            .id(egui::Id::new("output_sheets"))
            .show(ctx, |ui| {
                ui.set_width(340.0);
                if theme::dialog_title(ui, title, true) {
                    close = true;
                }
                let chosen = self.sheet_ticks(ui, 280.0);
                if kind == Output::Pdf {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        crate::theme::radio_value(ui, &mut self.export_apart, false, "One PDF");
                        crate::theme::radio_value(
                            ui,
                            &mut self.export_apart,
                            true,
                            "One per sheet",
                        );
                    });
                }
                if matches!(kind, Output::Svg | Output::Ai)
                    || kind == Output::Pdf && self.export_apart
                {
                    self.file_names_row(ui, kind);
                }
                theme::dialog_buttons(ui, |ui| {
                    let label = match kind {
                        Output::Pdf | Output::Svg | Output::Ai => "Export…",
                        Output::Print => "Print…",
                    };
                    if ui
                        .add_enabled(chosen > 0, theme::primary_button(label, dark))
                        .clicked()
                    {
                        go = true;
                    }
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                });
            });
        if go {
            self.drawing.output_dialog = None;
            // (What is printed is often a check: it changes nothing of the drawing's.)
            if kind != Output::Print {
                self.keep_output_choice();
            }
            self.make_output(ctx, kind, PdfPlacement::Fit);
        } else if close {
            self.drawing.output_dialog = None;
        }
    }

    /// An export dialog's list of the sheets, a tick each, `height` of it at most. How many are
    /// ticked.
    fn sheet_ticks(&mut self, ui: &mut egui::Ui, height: f32) -> usize {
        let doc = &self.drawing.editor.doc;
        let label = |s| crate::app::sheet_editor::sheet_label(s);
        let sheets: Vec<_> = doc.sheets().map(|(id, s)| (id, label(s))).collect();
        let current = self.current_sheet();
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Sheets").strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if let Some(c) = current
                    && ui.link("This sheet").clicked()
                {
                    let others = sheets.iter().map(|(id, _)| *id).filter(|id| *id != c);
                    self.drawing.pdf_left_out = others.collect();
                    self.drawing.output_once = true;
                }
                if ui.link("All").clicked() {
                    self.drawing.pdf_left_out.clear();
                    self.drawing.output_once = false;
                }
            });
        });
        theme::scroll(ui, egui::ScrollArea::vertical().max_height(height), |ui| {
            for (id, label) in &sheets {
                let mut on = !self.drawing.pdf_left_out.contains(id);
                if crate::theme::checkbox(ui, &mut on, label).changed() {
                    if on {
                        self.drawing.pdf_left_out.remove(id);
                    } else {
                        self.drawing.pdf_left_out.insert(*id);
                    }
                    self.drawing.output_once = false;
                }
            }
        });
        let left_out = &self.drawing.pdf_left_out;
        let chosen = sheets.iter().filter(|(id, _)| !left_out.contains(id));
        let chosen = chosen.count();
        ui.add_space(4.0);
        ui.label(
            egui::RichText::new(format!(
                "{chosen} of {} sheets. Each keeps its number in the set.",
                sheets.len()
            ))
            .small()
            .weak(),
        );
        chosen
    }

    /// The output dialog's row for what the files are called, and the first of them.
    fn file_names_row(&mut self, ui: &mut egui::Ui, kind: Output) {
        use crate::app::issue_set::file_names;
        let mut pattern = std::mem::take(&mut self.drawing.output_names);
        let custom = &self.drawing.editor.doc.project().custom;
        crate::app::title_block_editor::tokens_row(ui, "File name", &mut pattern, custom);
        let ending = match kind {
            Output::Svg => "svg",
            Output::Ai => "ai",
            Output::Pdf | Output::Print => "pdf",
        };
        let names = file_names(&self.drawing.editor.doc, &pattern, &self.chosen_sheets());
        if let Some(first) = names.first() {
            let text = format!("{first}.{ending}");
            let text = egui::RichText::new(text).small().weak();
            ui.add(egui::Label::new(text).truncate());
        }
        self.drawing.output_names = pattern;
    }

    /// What a PDF or print dialog's go button does: the PDF exported, or opened to print.
    fn make_output(&mut self, ctx: &egui::Context, kind: Output, placement: PdfPlacement) {
        let painter = ctx.layer_painter(egui::LayerId::background());
        match kind {
            Output::Pdf if self.export_apart && !self.chosen_sheets().is_empty() => {
                self.export_set(&painter, kind);
            }
            Output::Pdf => self.write_pdf(&painter, placement),
            Output::Svg | Output::Ai => self.export_set(&painter, kind),
            Output::Print => self.open_to_print(&painter, placement),
        }
    }

    /// Export one sheet as a PDF, or print it, from its right-click menu: no dialog, since the
    /// sheet is chosen.
    pub(crate) fn output_sheet(&mut self, painter: &egui::Painter, id: SheetId, kind: Output) {
        let Some((name, bytes)) = self.sheet_files(painter, &[id], kind).pop() else {
            return;
        };
        match kind {
            Output::Pdf => self.files.export(&name, PDF_FILE, bytes),
            Output::Svg => self.files.export(&name, SVG_FILE, bytes),
            Output::Ai => self.files.export(&name, AI_FILE, bytes),
            Output::Print => self.files.open_externally(&name, &bytes),
        }
    }

    /// Open the chosen sheets as a PDF in the system viewer (a browser tab on the web) to
    /// print.
    fn open_to_print(&mut self, painter: &egui::Painter, placement: PdfPlacement) {
        let bytes = self.placed_pdf_bytes(painter, placement);
        let name = format!("{}.pdf", self.file_stem());
        self.files.open_externally(&name, &bytes);
    }

    /// Say what an import brought in; what it left out or changed stays up in a report.
    pub(crate) fn report_import(
        &mut self,
        name: &str,
        report: &drift_io::dxf::ImportReport,
        now: f64,
    ) {
        let mut came_in = Vec::new();
        let mut count = |n: usize, one: &str, many: &str| {
            if n > 0 {
                came_in.push(format!("{n} {}", if n == 1 { one } else { many }));
            }
        };
        count(report.curves, "curve", "curves");
        count(report.texts, "line of text", "lines of text");
        count(report.fills, "hatch or fill", "hatches and fills");
        count(report.copies, "block copy", "block copies");
        count(report.blocks, "block", "blocks");
        count(report.dimensions, "dimension", "dimensions");
        count(report.layers, "new layer", "new layers");
        count(report.sheets, "sheet", "sheets");
        let summary = if came_in.is_empty() {
            format!("Nothing to import in {name}")
        } else {
            format!("Imported {} from {name}", came_in.join(", "))
        };
        let skipped: Vec<String> = report
            .skipped
            .iter()
            .map(|(kind, n)| format!("{n} × {kind}"))
            .collect();
        // What the import's commit put far off: listed here, not in the status bar.
        let far = std::mem::take(&mut self.drawing.editor.out.far_off);
        // Anything left out, read approximately or far off is worth more than a passing
        // message.
        if !skipped.is_empty() || !report.notes.is_empty() || !far.is_empty() {
            self.drawing.import_report = Some(ImportSummary {
                title: name.to_owned(),
                summary: summary.clone(),
                skipped,
                notes: report.notes.clone(),
                far,
            });
        }
        self.set_status(summary, false, now);
        self.drawing.view.fit_target = Some(self.fit_bounds());
    }

    /// The report of the last import, until it is closed.
    pub(crate) fn import_report_window(&mut self, ctx: &egui::Context) {
        let Some(report) = &self.drawing.import_report else {
            return;
        };
        let mut open = true;
        let mut close = false;
        let mut check = false;
        let mut pick_far = false;
        let far_count = (!report.far.is_empty())
            .then(|| checker::far_off_count(&self.drawing.editor.doc, &report.far));
        let title = format!("Imported {}", report.title);
        theme::dialog(ctx, &title)
            .id(egui::Id::new("import_report"))
            .open(&mut open)
            .show(ctx, |ui| {
                ui.set_width(420.0);
                if theme::dialog_title(ui, &title, true) {
                    close = true;
                }
                ui.label(&report.summary);
                if !report.skipped.is_empty() {
                    theme::section(ui, "Left out");
                    ui.label(
                        egui::RichText::new("Kinds of object Drift doesn't read yet:")
                            .small()
                            .weak(),
                    );
                    for line in &report.skipped {
                        ui.label(line);
                    }
                }
                if !report.notes.is_empty() {
                    theme::section(ui, "Read with changes");
                    for note in &report.notes {
                        ui.horizontal_wrapped(|ui| {
                            ui.label("•");
                            ui.label(note);
                        });
                    }
                }
                if let Some(what) = &far_count {
                    theme::section(ui, "Far off");
                    ui.label(format!(
                        "More than 100,000 km from the origin: {what}. Usually stray objects \
                         in the file; they make fitting the view show the drawing as a dot."
                    ));
                    if ui
                        .button("Select them")
                        .on_hover_text("Pick them, to look at or delete")
                        .clicked()
                    {
                        pick_far = true;
                        close = true;
                    }
                }
                theme::dialog_buttons(ui, |ui| {
                    if ui.button("Close").clicked() {
                        close = true;
                    }
                    if ui
                        .button("Check sketch…")
                        .on_hover_text(
                            "Drawings from other programs often have ends that nearly meet: \
                             find and fix them",
                        )
                        .clicked()
                    {
                        check = true;
                        close = true;
                    }
                    if ui
                        .button("Copy")
                        .on_hover_text("Copy this report")
                        .clicked()
                    {
                        let mut text = report.summary.clone();
                        for line in report.skipped.iter().chain(&report.notes) {
                            text.push('\n');
                            text.push_str(line);
                        }
                        ui.ctx().copy_text(text);
                    }
                });
            });
        if pick_far {
            let far = report.far.iter().copied().collect();
            self.abort_operation();
            self.ensure_select_tool();
            self.drawing.editor.selection = far;
            self.drawing.editor.retain_in_scope();
        }
        if check {
            self.open_sketch_check();
        }
        if close || !open {
            self.drawing.import_report = None;
        }
    }

    // ----- The Sheets tab --------------------------------------------------------------------

    /// While a view is dragged from the Sheets panel (from under its sheet, or from the Views
    /// list), its name follows the pointer, so you can see what you're carrying.
    fn view_drag_label(&self, ctx: &egui::Context) {
        let doc = &self.drawing.editor.doc;
        // (Several from the Views list: how many, rather than one's name.)
        let mut several = 0;
        let view = match egui::DragAndDrop::payload::<PlacedDrag>(ctx) {
            Some(d) => doc
                .sheet(d.sheet)
                .and_then(|s| s.viewports.get(d.index))
                .map(|p| p.view),
            None => egui::DragAndDrop::payload::<ViewsDrag>(ctx).and_then(|d| {
                several = d.0.len();
                d.0.first().copied()
            }),
        };
        let (Some(view), Some(at)) = (view.and_then(|v| doc.view(v)), ctx.pointer_latest_pos())
        else {
            return;
        };
        let text = if several > 1 {
            format!("{several} views")
        } else {
            view.title().to_owned()
        };
        let style = ctx.style_of(ctx.theme());
        let dark = style.visuals.dark_mode;
        let n = theme::neutrals(dark);
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Tooltip,
            egui::Id::new("view_drag_label"),
        ));
        let galley =
            painter.layout_no_wrap(text, egui::FontId::proportional(theme::size::BODY), n.text);
        let pad = egui::vec2(8.0, 4.0);
        let rect = egui::Rect::from_min_size(
            at + egui::vec2(14.0, 12.0),
            egui::vec2(galley.size().x + 22.0, galley.size().y) + pad * 2.0,
        );
        painter.rect(
            rect,
            4.0,
            style.visuals.window_fill,
            style.visuals.window_stroke,
            egui::StrokeKind::Inside,
        );
        let icon = egui::Rect::from_center_size(
            egui::pos2(rect.left() + pad.x + 7.0, rect.center().y),
            egui::Vec2::splat(14.0),
        );
        crate::icons::glyph(
            &painter,
            icon,
            crate::icons::Glyph::View,
            theme::accent(dark),
        );
        painter.galley(
            egui::pos2(rect.left() + pad.x + 22.0, rect.top() + pad.y),
            galley,
            n.text,
        );
    }

    pub(crate) fn sheets_panel(&mut self, ui: &mut egui::Ui) {
        self.view_drag_label(ui.ctx());
        // New sheet and Add view stay put over the lists, however long those are.
        let pinned = ui.horizontal(|ui| {
            ui.set_min_height(theme::ROW_HEIGHT + 4.0);
            if ui.button("New sheet").clicked() {
                self.new_sheet();
            }
            if let Some(id) = self.current_sheet()
                && ui
                    .button("Add view")
                    .on_hover_text("Drag out a view in the model, for this sheet")
                    .clicked()
            {
                self.start_add_view(id);
            }
        });
        let area = egui::ScrollArea::vertical().auto_shrink([false, false]);
        let output = theme::pane_scroll(ui, area, |ui| self.sheets_contents(ui));
        self.panel_scrolled(ui, crate::dock::Panel::Sheets, &output);
        // (What the pane holds, for a floating stack's shares: the lists and that row.)
        let row = pinned.response.rect.height() + ui.spacing().item_spacing.y;
        self.panel_holds_more(crate::dock::Panel::Sheets, row);
    }

    /// The two lists, sheets then views. Each folds, so a long one can give the other the
    /// height.
    fn sheets_contents(&mut self, ui: &mut egui::Ui) {
        if theme::fold_header(ui, "sheets_list", "Sheets", true) {
            self.sheets_section(ui);
        } else {
            // (No sheet is picked that isn't listed, as with a folded group's.)
            self.settle_sheets_list(&[]);
        }
        // (Export and Print are in the File menu, as in other drawing apps.)
        self.model_views_section(ui);
    }

    fn sheets_section(&mut self, ui: &mut egui::Ui) {
        // (Each sheet's label, as its tab has it, and its number and name apart.)
        let sheets: Vec<(SheetId, String, String, String)> = self
            .drawing
            .editor
            .doc
            .sheets()
            .map(|(id, s)| {
                (
                    id,
                    crate::app::sheet_editor::sheet_label(s),
                    s.fields.number.trim().to_owned(),
                    s.name.clone(),
                )
            })
            .collect();
        // (Inside a view, its sheet is the one shown.)
        let shown_tab = self.shown_tab();
        // Rows drag to reorder (a bar shows where one would go); right-click for more.
        use crate::app::sheet_editor::sheet_menu;
        use crate::app::sheet_list_ui::several_menu;
        let mut acts = SheetListActions::default();
        let groups: Vec<String> = {
            let sheets = self.drawing.editor.doc.sheets();
            sheets.map(|(_, s)| s.set_group.clone()).collect()
        };
        let grouped = groups.iter().any(|g| !g.is_empty());
        // What the filter leaves (a row keeps its place among all of them).
        let needle = self.drawing.sheets_list.filter.trim().to_lowercase();
        let has = |t: &str| t.to_lowercase().contains(&needle);
        let fits: Vec<bool> = sheets
            .iter()
            .zip(&groups)
            .map(|((_, label, ..), group)| needle.is_empty() || has(label) || has(group))
            .collect();
        let matched = fits.iter().filter(|f| **f).count();
        if sheets.len() > 1 || !needle.is_empty() {
            theme::filter_field(
                ui,
                &mut self.drawing.sheets_list.filter,
                "sheets_filter",
                "Filter sheets",
                (!needle.is_empty()).then_some((matched, sheets.len())),
                "Sheets matching the filter",
            );
            if matched == 0 {
                ui.label(egui::RichText::new("No sheets match the filter.").weak());
            }
        }
        let rows_shown: Vec<SheetId> = sheets
            .iter()
            .enumerate()
            .filter(|(k, _)| {
                // (Filtered, folded groups open.)
                fits[*k] && (!needle.is_empty() || !grouped || self.sheet_group_open(&groups[*k]))
            })
            .map(|(_, (id, ..))| *id)
            .collect();
        self.settle_sheets_list(&rows_shown);
        let several = self.several_sheets();
        let alike = self.drawing.editor.doc.sheets_numbered_alike();
        for (k, (id, label, number, name)) in sheets.iter().enumerate() {
            // (A heading over each group's first, once there are groups.)
            if grouped {
                let group = &groups[k];
                let open = self.sheet_group_open(group) || !needle.is_empty();
                let run = groups[k..].iter().take_while(|g| *g == group).count();
                let some = fits[k..k + run].iter().any(|f| *f);
                if (k == 0 || groups[k - 1] != *group) && some {
                    let count = run;
                    let row = crate::app::sheet_set_ui::group_heading(ui, open, group, count);
                    acts.headings
                        .push((group.clone(), row.rect.top(), row.rect.bottom()));
                    if row.clicked() {
                        acts.fold = Some(group.clone());
                    }
                    let last = k + run == sheets.len();
                    row.context_menu(|ui| {
                        use crate::app::sheet_set_ui::HeadingChoice;
                        let mut item = |ui: &mut egui::Ui, on: bool, name: &str, c| {
                            if ui.add_enabled(on, egui::Button::new(name)).clicked() {
                                acts.group = Some((group.clone(), c));
                                ui.close();
                            }
                        };
                        item(ui, !group.is_empty(), "Rename…", HeadingChoice::Rename);
                        item(ui, k > 0, "Move earlier", HeadingChoice::Move(false));
                        item(ui, !last, "Move later", HeadingChoice::Move(true));
                    });
                }
                if !open {
                    continue;
                }
            }
            if !fits[k] {
                continue;
            }
            let shown = shown_tab == Some(*id);
            // The views on it, as they nest under its row (as in a project browser).
            let doc = &self.drawing.editor.doc;
            let placed: Vec<(usize, ViewId, String, String)> = doc
                .sheet(*id)
                .map(|s| {
                    s.viewports
                        .iter()
                        .enumerate()
                        .filter_map(|(i, port)| {
                            let v = doc.framed(port)?;
                            let scale = scale_label(v.scale, self.imperial());
                            Some((i, port.view, v.title().to_owned(), scale))
                        })
                        .collect()
                })
                .unwrap_or_default();
            let open_id = ui.id().with(("sheet_open", *id));
            let open = ui.data(|d| d.get_temp::<bool>(open_id)).unwrap_or(true);
            // The sheet shown is bold; it's filled only while it is what's picked (not a
            // view on it, whose own row is filled then), so one row reads as the selection.
            let on_view = self.drawing.view.sheet_pick == crate::app::sheet_editor::SheetPick::View;
            let row = sheet_row(
                ui,
                shown,
                match &several {
                    Some(picked) => picked.contains(id),
                    None => shown && !on_view,
                },
                (!placed.is_empty()).then_some(open),
                (label, number, name),
                alike.contains(id),
            )
            .interact(egui::Sense::drag());
            // A view dragged onto the row: one from under another sheet moves here, one from
            // the Views list is placed here.
            let moving = row
                .dnd_hover_payload::<PlacedDrag>()
                .is_some_and(|d| d.sheet != *id);
            if moving || row.dnd_hover_payload::<ViewsDrag>().is_some() {
                ui.painter().rect_stroke(
                    row.rect,
                    theme::radius::CONTROL,
                    egui::Stroke::new(1.5, theme::accent(ui.visuals().dark_mode)),
                    egui::StrokeKind::Inside,
                );
            }
            // (Letting go takes the payload whatever it is, so each is asked for only when
            // it is what is held.)
            if moving
                && let Some(d) = row.dnd_release_payload::<PlacedDrag>()
                && d.sheet != *id
            {
                acts.move_to = Some((d.sheet, d.index, *id));
            }
            if row.dnd_hover_payload::<ViewsDrag>().is_some()
                && let Some(views) = row.dnd_release_payload::<ViewsDrag>()
            {
                acts.place_on = Some((views.0.clone(), *id));
            }
            acts.spots.push((*id, row.rect.top(), row.rect.bottom()));
            if row.dragged() {
                acts.dragging = Some(*id);
            }
            if row.drag_stopped() {
                acts.dropped = Some(*id);
            }
            let on_chevron = !placed.is_empty()
                && row
                    .interact_pointer_pos()
                    .is_some_and(|p| on_chevron(row.rect, p.x));
            if row.clicked() && on_chevron {
                ui.data_mut(|d| d.insert_temp(open_id, !open));
            } else if row.clicked() {
                let modifiers = ui.input(|i| i.modifiers);
                if modifiers.shift || modifiers.command {
                    self.pick_in_sheets_list(*id, &rows_shown, modifiers);
                } else {
                    self.drawing.sheets_list.picked.clear();
                    self.drawing.sheets_list.anchor = Some(*id);
                    self.show_sheet(Some(*id));
                    self.show_panel(crate::dock::Panel::Inspector);
                }
            }
            row.context_menu(|ui| {
                let trace = self.trace_offer(*id);
                let views = !placed.is_empty();
                let all = self.drawing.editor.doc.sheet_groups();
                if let Some(picked) = several.as_ref().filter(|p| p.contains(id)) {
                    let theirs = |s: &SheetId| {
                        let s = self.drawing.editor.doc.sheet(*s);
                        s.is_some_and(|s| s.set_group == groups[k])
                    };
                    let now = picked.iter().all(theirs).then_some(groups[k].as_str());
                    let chose = several_menu(ui, picked.len(), &all, now);
                    acts.several = chose.or(acts.several.take());
                    return;
                }
                let group = (&all[..], groups[k].as_str());
                if let Some(m) = sheet_menu(ui, k, sheets.len(), views, trace, group) {
                    acts.chose = Some((*id, m));
                }
            });
            if !open {
                continue;
            }
            self.placed_view_rows(ui, *id, shown, &placed, &mut acts);
        }
        self.apply_sheet_list(ui, acts);
    }

    /// The rows of the views on sheet `id`, nested under its row (`shown`: it is the sheet on
    /// the canvas). What they ask for goes in `acts`.
    fn placed_view_rows(
        &self,
        ui: &mut egui::Ui,
        id: SheetId,
        shown: bool,
        placed: &[(usize, ViewId, String, String)],
        acts: &mut SheetListActions,
    ) {
        for (index, view, title, scale) in placed {
            let picked = shown
                && self.drawing.view.sheet_pick == crate::app::sheet_editor::SheetPick::View
                && self.drawing.view.sheet_view == *index;
            let response = view_row(ui, picked, true, title, scale);
            response.dnd_set_drag_payload(PlacedDrag {
                sheet: id,
                index: *index,
            });
            if response.clicked() {
                acts.pick_placed = Some((id, *index, *view));
            }
            let actions = ViewActions {
                templates: self.template_choices(&[*view]),
                place: self.place_target(*view),
                frame: self
                    .drawing
                    .editor
                    .doc
                    .view(*view)
                    .is_none_or(|v| v.detail.is_none()),
                turn: true,
                detail: shown,
                zoom: true,
                duplicate: true,
                moves: self.other_sheets(id),
                remove: true,
                delete: Some(true),
                ..Default::default()
            };
            response.context_menu(|ui| {
                if let Some(a) = view_actions(ui, &actions) {
                    acts.view_chose = Some((id, *index, *view, a));
                }
            });
        }
    }

    /// Do what the Sheets list's rows asked for, now they are drawn, and draw the bar where a
    /// dragged sheet row would go.
    fn apply_sheet_list(&mut self, ui: &egui::Ui, acts: SheetListActions) {
        use crate::app::sheet_editor::{SheetMenu, drop_index, gap_at, place_in_group};
        let SheetListActions {
            spots,
            headings,
            fold,
            group,
            several,
            dragging,
            dropped,
            mut chose,
            pick_placed,
            view_chose,
            move_to,
            place_on,
        } = acts;
        if let Some(group) = fold {
            self.fold_sheet_group(&group);
        }
        if let Some((group, choice)) = group {
            self.change_group(&group, choice);
        }
        if let Some(choice) = several {
            self.choose_for_several(ui.ctx(), choice);
        }
        if let Some((sheet, index, view)) = pick_placed {
            self.pick_placed_view(sheet, index, view);
            self.show_panel(crate::dock::Panel::Inspector);
        }
        if let Some((sheet, index, view, a)) = view_chose {
            // (What acts on it where it is picks it there first; placing and zooming don't.)
            let on = match a {
                ViewAction::Place(_) | ViewAction::Zoom => None,
                _ => {
                    self.pick_placed_view(sheet, index, view);
                    Some(sheet)
                }
            };
            self.run_view_action(view, on, a);
        }
        if let Some((from, index, to)) = move_to {
            self.move_view_to_sheet(from, index, to);
        }
        if let Some((views, sheet)) = place_on {
            self.place_views(sheet, &views, None);
            self.show_sheet(Some(sheet));
        }
        if let (Some(id), Some(p)) = (dragging.or(dropped), ui.ctx().pointer_interact_pos()) {
            let to = drop_index(&spots, id, p.y);
            // The group whose heading is the last one above the pointer.
            let under = headings
                .iter()
                .rev()
                .find(|(_, top, bottom)| (top + bottom) / 2.0 < p.y);
            let group = under.or(headings.first()).map_or("", |(g, ..)| g.as_str());
            if dragging.is_some() {
                let mut y = gap_at(&spots, id, to);
                // (Where a heading is in that gap, on the side of it the sheet goes to.)
                if let Some((_, _, bottom)) = under.filter(|(_, top, _)| *top >= y - 2.0) {
                    y = bottom + 1.0;
                }
                let r = ui.min_rect();
                ui.painter().hline(
                    r.x_range(),
                    y,
                    egui::Stroke::new(2.0, theme::accent(ui.visuals().dark_mode)),
                );
            }
            if dropped.is_some() {
                let doc = &self.drawing.editor.doc;
                let from = doc.sheets().position(|(s, _)| s == id).unwrap_or(0);
                let every = doc.sheets().filter(|(s, _)| *s != id);
                let every: Vec<_> = every.map(|(s, x)| (s, x.set_group.clone())).collect();
                let mut showing = spots.iter().map(|(s, ..)| *s).filter(|s| *s != id);
                let before = to.checked_sub(1).and_then(|k| showing.nth(k));
                // (Let go in its own gap among the rows, it stays: what the filter hides there
                // is no reason to move.)
                let own = spots.iter().position(|(s, ..)| *s == id);
                let over = own
                    .and_then(|k| k.checked_sub(1))
                    .and_then(|k| spots.get(k));
                let stays = over.map(|(s, ..)| *s) == before
                    && doc.sheet(id).is_some_and(|s| s.set_group == group);
                if !stays {
                    let to = place_in_group(&every, before, group, from);
                    self.place_sheet(id, to, group);
                }
                chose = None;
            }
        }
        match chose {
            Some((id, SheetMenu::Duplicate(views))) => self.duplicate_sheet(id, views),
            Some((id, SheetMenu::Move(to))) => self.step_sheet(id, to),
            Some((id, SheetMenu::Group(choice))) => self.choose_group(vec![id], choice),
            Some((id, SheetMenu::Setup)) => self.open_sheet_setup(ui.ctx(), id),
            Some((id, SheetMenu::Delete)) => self.request_delete_sheet(id),
            Some((id, SheetMenu::Trace)) => self.trace_sheet(id),
            Some((_, SheetMenu::StopTrace)) => self.stop_tracing(),
            Some((id, SheetMenu::Output(kind))) => {
                let painter = ui.painter().clone();
                self.output_sheet(&painter, id, kind);
            }
            None => {}
        }
    }

    /// The sheets other than `id`, with their labels: where a view on it can move to.
    fn other_sheets(&self, id: SheetId) -> Vec<(SheetId, String)> {
        self.drawing
            .editor
            .doc
            .sheets()
            .filter(|(s, _)| *s != id)
            .map(|(s, sh)| (s, crate::app::sheet_editor::sheet_label(sh)))
            .collect()
    }

    /// Where a view's menu would place it: the open sheet (named), and whether it is on it
    /// already. None with no sheets.
    pub(crate) fn place_target(&self, view: ViewId) -> Option<(SheetId, String, bool)> {
        let sheet = self.current_sheet()?;
        let doc = &self.drawing.editor.doc;
        let label = crate::app::sheet_editor::sheet_label(doc.sheet(sheet)?);
        Some((sheet, label, doc.sheets_showing(view).contains(&sheet)))
    }

    /// Pick the view at `index` on sheet `sheet`, showing the sheet.
    pub(crate) fn pick_placed_view(&mut self, sheet: SheetId, index: usize, view: ViewId) {
        self.show_sheet(Some(sheet));
        self.drawing.view.sheet_leader = None;
        self.drawing.view.sheet_view = index;
        self.drawing.picked_view = Some(view);
        self.drawing.views_list.let_go();
        self.drawing.view.sheet_pick = crate::app::sheet_editor::SheetPick::View;
        self.drawing.view.view_set = None;
        self.pick_whole_groups(None);
    }

    /// Do what a view's menu chose. `on` is the sheet it is picked on, for what acts on it
    /// there (fitting, moving, removing; deleting then takes every picked view).
    pub(crate) fn run_view_action(&mut self, view: ViewId, on: Option<SheetId>, a: ViewAction) {
        match a {
            ViewAction::Place(sheet) => {
                self.place_view(sheet, view, None);
                self.drawing.view.sheet_preview = true;
            }
            ViewAction::Detail => {
                if let Some(id) = on {
                    self.start_detail(id);
                }
            }
            // (Where several are picked on the sheet, all of them.)
            ViewAction::Template(to) => {
                let sheet = on.and_then(|id| self.drawing.editor.doc.sheet(id));
                let picked = sheet.map(|s| {
                    let picked = self.picked_views(s);
                    let of = |i: &usize| Some(s.viewports.get(*i)?.view);
                    picked.iter().filter_map(of).collect::<Vec<_>>()
                });
                let views = picked.filter(|p| p.contains(&view)).unwrap_or(vec![view]);
                self.follow_view_template(&views, to);
            }
            ViewAction::Zoom => self.zoom_to_view(view),
            ViewAction::Duplicate => self.duplicate_view(view, on),
            ViewAction::DuplicateView { detailing } => self.copy_view(view, on, detailing),
            ViewAction::SheetEach => self.sheet_for_each(&[view]),
            ViewAction::Fit | ViewAction::Fill => {
                if let Some(id) = on {
                    self.frame_picked_view(id, a == ViewAction::Fill);
                }
            }
            ViewAction::FitFrame => {
                // (Done at the start of the next frame: see `ViewState::fit_frame`.)
                if let Some(id) = on
                    && let Some(sheet) = self.drawing.editor.doc.sheet(id)
                {
                    self.drawing.view.fit_frame = Some((id, self.current_view(sheet)));
                }
            }
            // (Done at the start of the next frame, where there is a painter to measure its
            // notes with.)
            ViewAction::Turn(by) => {
                if let Some(id) = on {
                    self.drawing.view.turn_views = Some((id, by));
                }
            }
            ViewAction::MoveTo(to) => {
                if let Some(id) = on
                    && let Some(sheet) = self.drawing.editor.doc.sheet(id)
                {
                    let index = self.current_view(sheet);
                    self.move_view_to_sheet(id, index, to);
                }
            }
            ViewAction::Remove => {
                if let Some(id) = on {
                    self.remove_picked_views(id);
                    self.drawing.view.sheet_pick = crate::app::sheet_editor::SheetPick::Paper;
                }
            }
            ViewAction::Delete => match on {
                Some(_) => self.delete_picked_view(view),
                None => self.request_delete_view(view),
            },
        }
    }

    /// Turn the views picked on `sheet` by `by`, with what belongs to them there, and say so.
    pub(crate) fn turn_picked_views(
        &mut self,
        ctx: &egui::Context,
        sheet: SheetId,
        by: drift_core::QuarterTurn,
    ) {
        let Some(s) = self.drawing.editor.doc.sheet(sheet).cloned() else {
            return;
        };
        let picked = self.picked_views(&s);
        let texts: std::collections::BTreeMap<_, _> =
            self.sheet_texts(ctx, sheet, &s).into_iter().collect();
        let ed = &mut self.drawing.editor;
        let did = ed.turn_views(sheet, &picked, by, &|id| texts.get(&id).copied());
        let Some(did) = did else {
            self.say_stays(sheet, &(picked, Default::default()));
            return;
        };
        let what = match did.views {
            1 => "Turned".to_owned(),
            n => format!("{n} views turned"),
        };
        let way = match by {
            drift_core::QuarterTurn::Right => "90° clockwise",
            drift_core::QuarterTurn::Left => "90° counterclockwise",
            _ => "180°",
        };
        let mut said = format!("{what} {way}");
        match did.arrows {
            0 => {}
            1 => said.push_str(" · the north arrow turned with it"),
            n => said.push_str(&format!(" · {n} north arrows turned too")),
        }
        for (on, more) in [
            (did.check_arrow, "check the north arrow"),
            (did.other_part, "it takes in another part of the model"),
            (did.own, "with its own crop and scale here"),
            (did.over, "its frame runs past the drawing area"),
        ] {
            if on {
                said.push_str(" · ");
                said.push_str(more);
            }
        }
        self.status_next = Some(said);
    }

    /// Duplicate a view with what it shows, as one undo step (#422): see
    /// [`drift_edit::editor::Editor::duplicate_view`]. `on` is the sheet it is picked on: the
    /// copy is placed there in a free spot and picked; from the model, the copy is picked and
    /// zoomed to.
    pub(crate) fn duplicate_view(&mut self, view: ViewId, on: Option<SheetId>) {
        let place = self.copy_spot(view, on);
        let Some(made) = self.drawing.editor.duplicate_view(view, place) else {
            return;
        };
        match (place, made.index) {
            (Some((sheet, ..)), Some(index)) => self.pick_placed_view(sheet, index, made.view),
            _ => {
                self.pick_view_alone(made.view);
                self.zoom_to_view(made.view);
            }
        }
    }

    /// Where a copy of `view`, picked on sheet `on`, goes there: the sheet, the index of the
    /// view's viewport on it, and a free spot for a frame of the view's size. `None` from
    /// the model, or if the sheet's picked view isn't `view`.
    fn copy_spot(&self, view: ViewId, on: Option<SheetId>) -> Option<(SheetId, usize, DVec2)> {
        let doc = &self.drawing.editor.doc;
        let id = on?;
        let sheet = doc.sheet(id)?;
        let index = self.current_view(sheet);
        let port = sheet.viewports.get(index).filter(|p| p.view == view)?;
        let size = port.paper_size(doc.view(view)?);
        let placed = doc.placed_views(sheet);
        // (Its title is set up as this one's is.)
        let title = crate::app::sheet_editor::copied_title(sheet, &placed, index);
        let model = self.fit_bounds();
        let at = crate::app::sheet_editor::free_spot_on_sheet(sheet, &placed, model, size, title)
            .unwrap_or_else(|| crate::output::place_frame(sheet, &placed, size));
        Some((id, index, at))
    }

    /// A second view of what `view` shows, as one undo step: see
    /// [`drift_edit::editor::Editor::copy_view`]. `on` is the sheet it is picked on: the copy
    /// is placed there in a free spot and picked; from the model or the Views list, the copy
    /// is picked where it is listed.
    pub(crate) fn copy_view(&mut self, view: ViewId, on: Option<SheetId>, detailing: bool) {
        let place = self.copy_spot(view, on);
        let Some(made) = self.drawing.editor.copy_view(view, detailing, place) else {
            return;
        };
        match (place, made.index) {
            (Some((sheet, ..)), Some(index)) => self.pick_placed_view(sheet, index, made.view),
            _ => {
                self.drawing.picked_view = Some(made.view);
                self.drawing.views_list.picked = [made.view].into();
                self.drawing.views_list.anchor = Some(made.view);
            }
        }
    }

    /// A new sheet for each of `views`, with the view in the middle of it: one undo step.
    /// The first of them is shown.
    pub(crate) fn sheet_for_each(&mut self, views: &[ViewId]) {
        let views: Vec<ViewId> = views
            .iter()
            .copied()
            .filter(|v| self.drawing.editor.doc.view(*v).is_some())
            .collect();
        if views.is_empty() {
            return;
        }
        self.drawing.editor.doc.begin();
        let mut first = None;
        for view in views {
            let id = self.push_sheet();
            let Some(mut sheet) = self.drawing.editor.doc.sheet(id).cloned() else {
                continue;
            };
            let mut port = Viewport::new(view, drift_draft::sheet::view_area(&sheet).center());
            port.title = true;
            sheet.viewports.push(port);
            self.drawing.editor.doc.set_sheet(id, sheet);
            first.get_or_insert((id, view));
        }
        self.drawing.editor.commit("New sheet for each view");
        if let Some((id, view)) = first {
            self.show_sheet(Some(id));
            self.drawing.view.sheet_view = 0;
            self.drawing.picked_view = Some(view);
        }
    }

    /// Show another view in the viewport at `index` on sheet `id`: it stays where it is on
    /// the paper, with its title and border as they are, and what the sheet's notes and
    /// dimensions through it are on. One undo step.
    pub(crate) fn swap_placed_view(&mut self, id: SheetId, index: usize, view: ViewId) {
        let doc = &self.drawing.editor.doc;
        let Some(mut sheet) = doc.sheet(id).cloned() else {
            return;
        };
        let Some(port) = sheet.viewports.get_mut(index) else {
            return;
        };
        if port.view == view || doc.view(view).is_none() {
            return;
        }
        port.view = view;
        // (A title of its own said what the view before was.)
        port.caption.text.clear();
        // (And a crop of its own was of what that showed.)
        port.framing = None;
        self.drawing.editor.doc.begin();
        self.drawing.editor.doc.set_sheet(id, sheet);
        self.drawing.editor.commit("Change view");
        self.drawing.picked_view = Some(view);
    }

    /// Fit the picked view on sheet `id` to its frame (the largest scale that shows the whole
    /// drawing), or with `fill`, frame it to the sheet's whole drawing area.
    pub(crate) fn frame_picked_view(&mut self, id: SheetId, fill: bool) {
        let Some(sheet) = self.drawing.editor.doc.sheet(id).cloned() else {
            return;
        };
        let index = self.current_view(&sheet);
        let Some(mut view) = self
            .drawing
            .editor
            .doc
            .placed_views(&sheet)
            .get(index)
            .cloned()
        else {
            return;
        };
        if fill {
            // (It would leave what it is grouped with, or a locked one's crop, behind.)
            let grouped = |i: drift_core::SheetItem| sheet.group_of(i).is_some();
            if self.say_crop_stays(id, &sheet, index) {
                return;
            }
            if sheet.view_item(index).is_some_and(grouped) {
                self.status_next = Some(crate::app::sheet_groups::GROUPED.to_owned());
                return;
            }
            let area = drift_draft::sheet::drawing_area(&sheet);
            view.frame = ViewFrame {
                at: area.center(),
                size: area.size(),
            };
        } else {
            crate::output::fit_view(self.fit_bounds(), &mut view, self.imperial());
        }
        self.update_sheet(id, sheet, Some((index, view)), false);
    }

    /// What view `placed` of `sheet` draws inside its frame, as a box on the paper (mm): its
    /// curves, fills, text and block copies, its dimensions, notes and centre lines, by the
    /// rules the sheet is printed by and cut at the frame as the print is. Empty if it draws
    /// nothing.
    fn view_drawn_box(
        &mut self,
        painter: &egui::Painter,
        sheet: &Sheet,
        placed: &PlacedView,
    ) -> Bounds {
        let frame = placed.frame.bounds();
        // The sheet with this view alone, and none of its own notes: the page's items seen
        // through the view's frame are what the view draws.
        let mut alone = sheet.clone();
        alone.annotations.clear();
        alone.title_block = drift_core::TitleBlock::None;
        self.sync_patterns();
        let ed = self.drawing.finished_for_preview();
        let views = std::slice::from_ref(placed);
        let mut d =
            crate::output::sheet_drawing(ed, &self.hatch_patterns, painter, &alone, views, (1, 1));
        d.items.retain(|i| i.clip == Some(frame));
        // Text is kept whole where it reaches the frame: its box, turned with it.
        let mut drawn = Bounds::EMPTY;
        for item in &d.items {
            if let drift_draft::page::Prim::Text {
                at,
                height,
                angle,
                align,
                text,
                style,
                font,
            } = &item.prim
            {
                let width = drift_draft::page::line_width_in(text, *height, *style, font.as_ref());
                let b = drift_draft::crop::text_box(*at, *height, *angle, *align, width);
                drawn = drawn.union(b);
            }
        }
        d.items
            .retain(|i| !matches!(i.prim, drift_draft::page::Prim::Text { .. }));
        drawn = drawn.union(d.bounds());
        // (Nothing shows past the frame.)
        let (min, max) = (drawn.min.max(frame.min), drawn.max.min(frame.max));
        if drawn.is_empty() || !min.is_finite() || !max.is_finite() || min.cmpgt(max).any() {
            return Bounds::EMPTY;
        }
        Bounds { min, max }
    }

    /// Crop view `index` of sheet `id` to what it draws in its frame (see
    /// [`Self::view_drawn_box`]) with [`FIT_MARGIN`] around: the drawing stays where it is
    /// on the paper, at its scale, and each side of the frame closes in on it. No side ever
    /// moves out, so nothing the crop cuts off comes back and the view never grows over its
    /// neighbours. The crop is the view's (or the placement's own), so every sheet showing it follows, as when a
    /// handle is dragged. One undo step.
    pub(crate) fn fit_frame_to_drawing(
        &mut self,
        painter: &egui::Painter,
        id: SheetId,
        index: usize,
    ) {
        let Some(sheet) = self.drawing.editor.doc.sheet(id).cloned() else {
            return;
        };
        if self.say_crop_stays(id, &sheet, index) {
            return;
        }
        let placed = self.drawing.editor.doc.placed_views(&sheet);
        let Some(was) = placed.get(index).filter(|v| !v.is_round()) else {
            return;
        };
        let drawn = self.view_drawn_box(painter, &sheet, was);
        if drawn.is_empty() {
            self.status_next = Some("Nothing is drawn in this view to fit its frame to".into());
            return;
        }
        let frame = was.frame.bounds();
        let margin = DVec2::splat(FIT_MARGIN);
        let (min, max) = (
            (drawn.min - margin).max(frame.min),
            (drawn.max + margin).min(frame.max),
        );
        // (No smaller than a frame can be dragged, and still inside the frame it had.)
        let size = (max - min).max(DVec2::splat(MIN_FRAME).min(was.frame.size));
        let at = ((min + max) * 0.5)
            .max(frame.min + size * 0.5)
            .min(frame.max - size * 0.5);
        let same = |a: DVec2, b: DVec2| (a - b).abs().max_element() < 1e-9;
        if same(size, was.frame.size) && same(at, was.frame.at) {
            self.status_next = Some("Its frame fits the drawing already".into());
            return;
        }
        let mut view = was.clone();
        view.center = was.center + was.model_way(at - was.frame.at) * was.scale;
        view.frame = ViewFrame { at, size };
        let ed = &mut self.drawing.editor;
        ed.doc.begin();
        ed.doc.set_placed_view(id, index, &view);
        ed.commit("Fit frame to drawing");
    }

    /// Delete a view, asking first (in the one confirmation) if it is on a sheet.
    pub(crate) fn request_delete_view(&mut self, view: ViewId) {
        if self.drawing.editor.doc.sheets_showing(view).is_empty() {
            self.delete_view(view);
        } else {
            self.drawing.confirm_delete_view = Some(view);
        }
    }

    /// The views picked together in the Views list, if several are: what Delete takes there.
    pub(crate) fn listed_views_picked(&self) -> Option<Vec<ViewId>> {
        let doc = &self.drawing.editor.doc;
        let list = &self.drawing.views_list;
        let views: Vec<ViewId> = list
            .picked
            .iter()
            .copied()
            .filter(|v| doc.view(*v).is_some())
            .collect();
        let current = self.drawing.picked_view?;
        (views.len() > 1 && views.contains(&current)).then_some(views)
    }

    /// Delete the views picked together in the Views list, asking first (in the one
    /// confirmation) if any is on a sheet.
    pub(crate) fn request_delete_listed_views(&mut self) {
        let Some(views) = self.listed_views_picked() else {
            return;
        };
        let doc = &self.drawing.editor.doc;
        if views.iter().all(|v| doc.sheets_showing(*v).is_empty()) {
            self.delete_listed_views();
        } else {
            self.drawing.views_list.confirm_delete = true;
        }
    }

    /// Delete the views picked together in the Views list from the model (and so from every
    /// sheet): one undo step.
    pub(crate) fn delete_listed_views(&mut self) {
        let Some(views) = self.listed_views_picked() else {
            return;
        };
        self.drawing.editor.doc.begin();
        for v in &views {
            self.drawing.editor.doc.remove_view(*v);
        }
        self.drawing.editor.commit("Delete views");
        self.drawing.picked_view = None;
        self.drawing.views_list.let_go();
        self.drawing.view.view_set = None;
        if self.drawing.view.sheet_pick == crate::app::sheet_editor::SheetPick::View {
            self.drawing.view.sheet_pick = crate::app::sheet_editor::SheetPick::Paper;
        }
    }

    /// Delete a sheet, asking first if views are on it.
    pub(crate) fn request_delete_sheet(&mut self, id: SheetId) {
        if self
            .drawing
            .editor
            .doc
            .sheet(id)
            .is_some_and(|s| !s.viewports.is_empty())
        {
            self.drawing.confirm_delete_sheet = Some(id);
        } else {
            self.delete_sheet(id);
        }
    }

    /// The one confirmation for deleting views and sheets, wherever it was asked for: a small
    /// dialog over everything, so it shows where you are. Esc or Cancel keeps them.
    pub(crate) fn delete_confirm_dialog(&mut self, ctx: &egui::Context) {
        enum What {
            View(ViewId),
            Views,
            Listed(usize),
            Sheet(SheetId),
            Block(drift_core::BlockId),
        }
        let what = if let Some(v) = self.drawing.confirm_delete_view {
            What::View(v)
        } else if self.drawing.confirm_delete_set {
            What::Views
        } else if self.drawing.views_list.confirm_delete {
            What::Listed(self.listed_views_picked().map_or(0, |v| v.len()))
        } else if let Some(s) = self.drawing.confirm_delete_sheet {
            What::Sheet(s)
        } else if let Some(b) = self.drawing.confirm_delete_block {
            What::Block(b)
        } else {
            return;
        };
        let doc = &self.drawing.editor.doc;
        let label_of = |s: SheetId| {
            doc.sheet(s)
                .map(crate::app::sheet_editor::sheet_label)
                .unwrap_or_default()
        };
        let (title, body, button) = match &what {
            What::View(v) => {
                let name = doc
                    .view(*v)
                    .map(|v| v.title().to_owned())
                    .unwrap_or_default();
                let on: Vec<String> = doc.sheets_showing(*v).into_iter().map(label_of).collect();
                (
                    format!("Delete \u{201c}{name}\u{201d}?"),
                    format!(
                        "It\u{2019}s on {}. Deleting it takes it out of the model and off {}.",
                        on.join(", "),
                        if on.len() == 1 {
                            "that sheet"
                        } else {
                            "all of them"
                        }
                    ),
                    "Delete view",
                )
            }
            What::Views | What::Listed(_) => {
                let n = match &what {
                    What::Listed(n) => *n,
                    _ => self
                        .current_sheet()
                        .and_then(|id| doc.sheet(id))
                        .map_or(0, |s| self.picked_views(s).len()),
                };
                (
                    format!("Delete {n} views?"),
                    "Deleting them takes them out of the model and off every sheet they\u{2019}re \
                     on."
                    .to_owned(),
                    "Delete views",
                )
            }
            What::Sheet(s) => {
                let n = doc.sheet(*s).map_or(0, |s| s.viewports.len());
                (
                    format!("Delete {}?", label_of(*s)),
                    if n == 1 {
                        "Its view stays in the model, for placing on another sheet.".to_owned()
                    } else {
                        format!("Its {n} views stay in the model, for placing on another sheet.")
                    },
                    "Delete sheet",
                )
            }
            What::Block(b) => {
                let name = doc.block(*b).map(|b| b.name.clone()).unwrap_or_default();
                let n = doc.instances().filter(|(_, i)| i.block == *b).count();
                (
                    format!("Delete the block \u{201c}{name}\u{201d}?"),
                    {
                        let mut goes = Vec::new();
                        match n {
                            0 => {}
                            1 => goes.push("Its copy in the drawing goes with it.".to_owned()),
                            n => goes
                                .push(format!("All {n} of its copies in the drawing go with it.")),
                        }
                        match doc.block_symbols(*b) {
                            0 => {}
                            1 => goes.push("Its symbol on a sheet goes with it.".to_owned()),
                            n => goes.push(format!("Its {n} symbols on sheets go with it.")),
                        }
                        match doc.sweeps().filter(|(_, s)| s.profile == *b).count() {
                            0 => {}
                            1 => {
                                goes.push("The sweep drawn with it becomes plain lines.".to_owned())
                            }
                            n => goes
                                .push(format!("The {n} sweeps drawn with it become plain lines.")),
                        }
                        goes.join(" ")
                    },
                    "Delete block",
                )
            }
        };
        let (mut yes, mut no) = (false, false);
        let modal = egui::Modal::new(egui::Id::new("confirm_delete"))
            .frame(theme::dialog_frame(&ctx.style_of(ctx.theme())))
            .show(ctx, |ui| {
                ui.set_width(360.0);
                theme::dialog_title(ui, &title, false);
                ui.label(body);
                ui.label(egui::RichText::new("Undo brings it back.").weak());
                theme::dialog_buttons(ui, |ui| {
                    if ui.button("Cancel").clicked() {
                        no = true;
                    }
                    if theme::danger_button(ui, button).clicked() {
                        yes = true;
                    }
                });
            });
        if modal.should_close() && !yes {
            no = true;
        }
        if yes {
            match what {
                What::View(v) => self.delete_view(v),
                What::Views => self.delete_picked_views(),
                What::Listed(_) => self.delete_listed_views(),
                What::Sheet(s) => self.delete_sheet(s),
                What::Block(b) => self.delete_block(b, ctx.input(|i| i.time)),
            }
        }
        if yes || no {
            self.drawing.confirm_delete_view = None;
            self.drawing.confirm_delete_set = false;
            self.drawing.views_list.confirm_delete = false;
            self.drawing.confirm_delete_sheet = None;
            self.drawing.confirm_delete_block = None;
        }
    }

    /// Drawing settings → Project: what every sheet's title block shares. Typing merges into
    /// one undo step.
    pub(crate) fn project_section(&mut self, ui: &mut egui::Ui) {
        theme::section_tip(
            ui,
            "Project",
            "Shared by every sheet's title block. A sheet's own title or company, set in \
             Sheet setup, wins.",
        );
        let before = self.drawing.editor.doc.project().clone();
        let mut p = before.clone();
        let mut typing = false;
        for (label, value, hint) in [
            ("Name", &mut p.name, "Riverside house"),
            ("Number", &mut p.number, "2026-014"),
            ("Client", &mut p.client, ""),
            ("Address", &mut p.address, ""),
            ("Company", &mut p.company, "Your practice"),
        ] {
            theme::row(ui, label, |ui| {
                typing |= crate::theme::field(
                    ui,
                    egui::TextEdit::singleline(value)
                        .hint_text(hint)
                        .desired_width(ui.available_width()),
                )
                .changed();
            });
        }
        theme::row(ui, "Logo", |ui| {
            let has = !self.drawing.editor.doc.logo().is_empty();
            if ui
                .button(if has { "Replace…" } else { "Choose SVG…" })
                .on_hover_text(
                    "A logo for every sheet's title block, from an SVG file (with its text \
                     converted to outlines). It is kept in the drawing's file, and new \
                     drawings start with it.",
                )
                .clicked()
            {
                self.pick_file(crate::app::document::Picking::Logo);
            }
            if has
                && ui
                    .button("Remove")
                    .on_hover_text(
                        "Remove the logo from this drawing. New drawings still start with it \
                         (Preferences → General clears that).",
                    )
                    .clicked()
            {
                self.drawing.editor.doc.begin();
                self.drawing.editor.doc.set_logo(String::new());
                self.drawing.editor.commit("Remove logo");
            }
        });
        ui.add_space(4.0);
        ui.label("Title block fields").on_hover_text(
            "Mechanical, for parts: each sheet's material.\nArchitectural, for buildings: \
             client, address, project number, and each sheet's status.",
        );
        let sets = drift_core::FieldSet::ALL.map(|f| (f, f.label()));
        if let Some(f) = theme::segmented(ui, p.fields, &sets) {
            p.fields = f;
        }
        typing |= self.custom_fields_rows(ui, &mut p.custom);
        // (Adding and removing a field are steps of their own, done by now.)
        let before = drift_core::Project {
            custom: self.drawing.editor.doc.project().custom.clone(),
            ..before
        };
        if p != before {
            let label = if typing {
                "Edit project text"
            } else {
                "Edit project"
            };
            self.drawing.editor.doc.begin();
            self.drawing.editor.doc.set_project(p);
            self.commit_typing(label, typing.then_some("project"));
        }
    }

    /// What a model export is limited to: the pick, if anything is picked.
    fn model_scope(&self) -> Option<crate::output::Scope> {
        let dimension = self.drawing.selected_constraint.filter(|id| {
            self.drawing
                .editor
                .doc
                .constraint(*id)
                .is_some_and(|c| c.is_dimension())
        });
        crate::output::Scope::of_selection(&self.drawing.editor, dimension)
    }

    // ----- The sheet preview -----------------------------------------------------------------

    /// The canvas in sheet mode: the page as it prints. Scroll zooms, middle drag
    /// pans, and dragging with the primary button moves the drawing within the sheet.
    pub(crate) fn sheet_canvas(&mut self, ui: &mut egui::Ui) {
        let Some(id) = self.current_sheet() else {
            self.drawing.view.sheet_preview = false;
            return;
        };
        let (rect, response) =
            ui.allocate_exact_size(ui.available_size(), egui::Sense::click_and_drag());
        self.set_canvas_rect(rect, ui.ctx().content_rect());
        self.drawing.view.pointer = None;
        let painter = ui.painter_at(rect);
        let dark = ui.visuals().dark_mode;
        painter.rect_filled(rect, 0.0, crate::theme::desk(dark));
        let Some(sheet) = self.drawing.editor.doc.sheet(id).cloned() else {
            return;
        };
        let size = sheet.size();
        self.refresh_preview_cache(&painter, id, &sheet);
        self.refresh_trace_cache(&painter);
        self.preview_zoom_pan(ui, &response, rect, size);
        let views = self.drawing.editor.doc.placed_views(&sheet);
        // The sheet's own annotations (#432), laid out where they show, for picking. The
        // Note and Dimension tools work on the paper; else the pointer picks and drags an
        // annotation under it, or the views.
        let paper = self.paper_map(rect);
        let laid_out_at = self.drawing.editor.doc.revision();
        let layouts = crate::sheet_notes::layout_sheet_annotations_typing(
            &painter,
            &crate::sheet_notes::SheetFields::at(&self.drawing.editor.doc, &sheet, id)
                .with_facts(self.drawing.view.facts.clone())
                .with_left_out(&self.drawing.editor),
            &paper,
            self.typed_sheet_note(id),
        );
        self.drawing.view.field_hover = None;
        // While a chain takes clicks (Add point, Remove point), this frame's clicks are
        // its own: a right-click that stops it opens no menu, and two quick clicks on one
        // of its extension lines are two points, not a double-click on the dimension.
        let chain_aiming = self.drawing.view.sheet_chain_aim.is_some();
        // A double-click on a view with a paper tool that had nothing begun puts the tool
        // down and enters the view as any double-click does, with the model's tool for the
        // same shape: what the message at the foot of the sheet says to do.
        let carried = self.paper_double_click(ui, &response, rect, &sheet, &views);
        // As are those of a line being drawn on the paper: its right-click finishes it, and
        // two quick clicks end it where they are.
        let drawing = self.drawing.view.paper_draw.is_some();
        // Whether the pointer was the views' this frame: nothing ahead of them took it.
        let mut on_views = false;
        let mut on_item = false;
        if self.sheet_grab_input(ui, &response, rect, id)
            || self.detail_draft_input(ui, &response, rect, id, &sheet, &views)
            || self.paper_draw_input(ui, &response, rect, id, &sheet, &views)
            || (self.drawing.view.callout_drag.is_some()
                && self.callout_input(ui, &response, rect, id, &sheet, &views))
        {
            self.drawing.view.sheet_anno_hover = None;
        } else if self.tool.kind() == ToolKind::Dimension
            && !self.tool.is_busy()
            && (self.drawing.view.sheet_anno_drag.is_some()
                || (response.drag_started_by(egui::PointerButton::Primary)
                    && ui
                        .input(|i| i.pointer.press_origin())
                        .and_then(|p| Self::sheet_annotation_at(&layouts, p))
                        .is_some()))
        {
            // Between dimensions, the Dimension tool drags the sheet's own, so a row just
            // placed can be moved (#782).
            self.sheet_annotation_input(ui, &response, id, &layouts);
        } else if self.sheet_tool() {
            self.drawing.view.sheet_anno_hover = None;
            self.drawing.view.sheet_leader_aim = None;
            self.drawing.view.sheet_chain_aim = None;
            self.sheet_tool_input(ui, &response, rect, id, &sheet);
        } else if self.sheet_chain_input(ui, &response, rect, id, &layouts)
            || self.sheet_leader_input(ui, &response, rect, id, &layouts)
            || self.paper_grip_input(ui, &response, rect, &sheet, &views)
            || self.table_edge_input(ui, &response, rect, &layouts)
            || self.title_drag_input(ui, &response, rect, id, &sheet, &views, &layouts)
        {
            self.drawing.view.sheet_anno_hover = None;
        } else if !{
            on_item = self.sheet_annotation_input(ui, &response, id, &layouts);
            on_item
        } && !self.callout_input(ui, &response, rect, id, &sheet, &views)
            && !self.sheet_field_input(ui, &response, rect, id, &sheet, &views)
        {
            on_views = true;
            self.view_input(ui, &response, rect, id, &sheet, &views, &layouts);
        }
        // A double-click on a dimension that drives the model, seen through a view or as a
        // sheet dimension measuring what one drives: its value, typed on the sheet (#426).
        // (Where the button came up, as the canvas takes it.)
        // On a view, with nothing of those under it: the view is entered, to work on the
        // model in its frame (at the end of the frame, which is still the sheet's).
        let mut enter = None;
        if !self.sheet_tool()
            && !chain_aiming
            && !drawing
            && self.double_clicked(&response)
            && let Some(pos) = crate::release_pos(ui, egui::PointerButton::Primary)
                .or_else(|| response.interact_pointer_pos())
        {
            let taken = self.sheet_double_click(&painter, rect, &sheet, &layouts, pos);
            let view = &self.drawing.view;
            // (A fill is picked all over: what is under it can still be entered.)
            let on_fill = Self::sheet_annotation_at(&layouts, pos)
                .filter(|_| on_item)
                .and_then(|a| sheet.annotations.get(&a))
                .is_some_and(|a| matches!(a, drift_core::SheetAnnotation::Region { .. }));
            if !taken
                && (on_views || on_fill)
                && !ui.input(|i| i.modifiers.any())
                && view.field_edit.is_none()
                && self.drawing.note_edit.is_none()
                && self.drawing.dimension_edit.is_none()
                && let Some((index, grip)) = self.view_grip_at(rect, &sheet, &views, pos, false)
                && !matches!(grip, ViewGrip::Resize(..))
            {
                // (Among the sheet's viewports: one whose view is missing is not placed.)
                let doc = &self.drawing.editor.doc;
                enter = sheet
                    .viewports
                    .iter()
                    .enumerate()
                    .filter(|(_, p)| doc.view(p.view).is_some())
                    .nth(index)
                    .map(|(at, _)| at);
            }
        }
        self.view_drop(ui, &response, rect, id);
        if !chain_aiming && !drawing {
            self.sheet_context_menus(&painter, &response, rect, id, &sheet, &views);
        }

        let dark_paper = self.paper_is_dark(ui.ctx());
        let white = crate::sheet_paper::shown(drift_core::Rgb([0xff; 3]), dark_paper);
        self.paint_page(&painter, rect, size, white);
        self.paint_sheet_guides(&painter, rect, &sheet);
        self.paint_view_frames(&painter, rect, &sheet, &views, ui.visuals().dark_mode);
        self.paint_hidden_things(&painter, rect, &sheet, &views, ui.visuals().dark_mode);
        // As they are now: laid out again only if a drag or a tool changed the drawing since
        // (one pass a frame otherwise).
        if self.drawing.editor.doc.revision() == laid_out_at {
            self.paint_sheet_annotations(&painter, rect, &sheet, &layouts, ui.visuals().dark_mode);
        } else if let Some(now) = self.drawing.editor.doc.sheet(id).cloned() {
            let layouts = crate::sheet_notes::layout_sheet_annotations_typing(
                &painter,
                &crate::sheet_notes::SheetFields::at(&self.drawing.editor.doc, &now, id)
                    .with_facts(self.drawing.view.facts.clone())
                    .with_left_out(&self.drawing.editor),
                &paper,
                self.typed_sheet_note(id),
            );
            self.paint_sheet_annotations(&painter, rect, &now, &layouts, ui.visuals().dark_mode);
        }
        self.paint_paper_draw(&painter, rect, ui.visuals().dark_mode);
        self.paint_details(&painter, rect, &sheet, &views, ui.visuals().dark_mode);
        self.paint_drop_ghost(ui, &response, rect, &views);
        self.paint_sheet_toast(ui, &painter, rect);
        self.sheet_field_editor(ui, &response, rect, id);
        if let Some(index) = enter {
            self.enter_view(id, index);
            if let Some(kind) = carried.filter(|_| self.in_view()) {
                self.set_tool(kind);
            }
        }
    }

    /// Build the page the preview paints, if the document or the sheet shown has changed
    /// since it was last built.
    pub(crate) fn refresh_preview_cache(
        &mut self,
        painter: &egui::Painter,
        id: SheetId,
        sheet: &Sheet,
    ) {
        // Build the page (cached while the document doesn't change).
        let revision = self.drawing.editor.doc.revision();
        // The note being typed in place is left off the page while its fields would read
        // filled there: it is drawn over the page as written (`paint_sheet_annotations`).
        // (A fill's area may be found only after the edit that changed it.)
        // (With the legend being placed, and those held by the pointer.)
        let mut legends = Vec::new();
        if let Some(crate::app::sheet_draw::PaperTool::Table(source)) = self.paper_tool() {
            legends.push((source, drift_core::Shows::Sheet));
        }
        if let Some(grab) = &self.drawing.view.sheet_grab {
            legends.extend(grab.copies.legends());
        }
        let facts = self
            .drawing
            .finished_for_preview()
            .sheet_facts(id, sheet, &legends);
        let written = self.typed_sheet_note(id).filter(|n| {
            matches!(
                sheet.annotations.get(n),
                Some(drift_core::SheetAnnotation::Note { text, leaders, reads, keynote, .. })
                    if crate::sheet_notes::SheetFields::at(&self.drawing.editor.doc, sheet, id)
                        .with_facts(facts.clone())
                        .fill(text, leaders, crate::sheet_notes::Named { view: *reads, keynote: *keynote })
                        != text.as_str()
            )
        });
        let stale = self.drawing.view.sheet_note_written != written
            || self.drawing.view.facts != facts
            || !matches!(&self.drawing.preview_cache, Some((r, s, _)) if *r == revision && *s == id);
        let without;
        let sheet = match written {
            Some(note) if stale => {
                let mut s = sheet.clone();
                s.annotations.remove(&note);
                without = s;
                &without
            }
            _ => sheet,
        };
        if stale {
            self.drawing.view.sheet_note_written = written;
            self.drawing.view.facts = facts;
            let d = self.sheet_page(painter, id, sheet);
            self.drawing.preview_cache = Some((revision, id, d));
        }
    }

    /// The page of `sheet` (sheet `id`, as it is here) as the preview shows it.
    pub(crate) fn sheet_page(
        &mut self,
        painter: &egui::Painter,
        id: SheetId,
        sheet: &Sheet,
    ) -> drift_draft::page::Drawing {
        let number = self
            .drawing
            .editor
            .doc
            .sheets()
            .position(|(s, _)| s == id)
            .map_or(1, |i| i + 1);
        let count = self.drawing.editor.doc.sheets().count();
        self.sync_patterns();
        let views = self.drawing.editor.doc.placed_views(sheet);
        let ed = self.drawing.finished_for_preview();
        crate::output::sheet_drawing(
            ed,
            &self.hatch_patterns,
            painter,
            sheet,
            &views,
            (number, count),
        )
    }

    /// Fit the page on the first frame and on a middle double-click; zoom at the pointer and
    /// pan with the wheel or a middle drag.
    fn preview_zoom_pan(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        rect: egui::Rect,
        size: DVec2,
    ) {
        if self.drawing.view.preview.zoom <= 0.0
            || response.double_clicked_by(PointerButton::Middle)
        {
            // (Not when a sheet is first shown: there is nowhere for it to come from.)
            self.ease_zoom();
            let fit =
                ((rect.width() - 48.0) / size.x as f32).min((rect.height() - 48.0) / size.y as f32);
            self.drawing.view.preview.zoom = fit.max(0.05);
            self.drawing.view.preview.center = size * 0.5;
        }
        self.preview_wheel_pan(ui, response, rect);
        self.step_zoom(ui.ctx(), true);
    }

    /// Zoom the paper at the pointer and pan it, with the wheel or a middle drag.
    pub(crate) fn preview_wheel_pan(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        rect: egui::Rect,
    ) {
        if let Some(pos) = response.hover_pos() {
            let (pan, factor) = self.wheel.read(ui);
            let factor = factor as f32;
            self.drawing.view.preview.center -= DVec2::new(f64::from(pan.x), -f64::from(pan.y))
                / f64::from(self.drawing.view.preview.zoom);
            if factor != 1.0 {
                let before = self.preview_to_paper(rect, pos);
                self.drawing.view.preview.zoom =
                    (self.drawing.view.preview.zoom * factor).clamp(0.05, 200.0);
                let after = self.preview_to_paper(rect, pos);
                self.drawing.view.preview.center += before - after;
            }
        }
        if response.dragged_by(PointerButton::Middle) {
            let d = response.drag_delta();
            self.drawing.view.preview.center -= DVec2::new(f64::from(d.x), -f64::from(d.y))
                / f64::from(self.drawing.view.preview.zoom);
        }
    }

    /// The right-click menus on the sheet: the picked views', or the picked sheet note's.
    fn sheet_context_menus(
        &mut self,
        painter: &egui::Painter,
        response: &egui::Response,
        rect: egui::Rect,
        id: SheetId,
        sheet: &Sheet,
        views: &[PlacedView],
    ) {
        // Right-click on a view: what can be done with it, and with the model's note or
        // dimension under the pointer there (found once, when the menu opens).
        if response.secondary_clicked() {
            (
                self.drawing.view.sheet_model_hit,
                self.drawing.view.sheet_thing_hit,
            ) = (None, None);
            let map = self.paper_map(rect);
            self.drawing.view.menu_paper = response.interact_pointer_pos().map(|p| map.to_world(p));
        }
        if response.secondary_clicked()
            && !self.sheet_tool()
            && let Some(pos) = response.interact_pointer_pos()
        {
            self.note_model_annotation_at(painter, rect, sheet, pos);
            self.note_thing_at(painter, rect, sheet, pos);
            self.note_table_part(rect, pos);
        }
        if self.drawing.view.sheet_pick == crate::app::sheet_editor::SheetPick::View
            && let Some(picked) = views.get(self.current_view(sheet)).map(|v| v.id)
        {
            let several = self.picked_views(sheet).len() > 1;
            let theirs = self.picked_views(sheet);
            let theirs = theirs.iter().filter_map(|i| Some(views.get(*i)?.id));
            let templates = self.template_choices(&theirs.collect::<Vec<_>>());
            let actions = if several {
                ViewActions {
                    turn: true,
                    remove: true,
                    delete: Some(true),
                    several: true,
                    templates,
                    ..Default::default()
                }
            } else {
                ViewActions {
                    frame: views[self.current_view(sheet)].detail.is_none(),
                    turn: true,
                    detail: true,
                    zoom: true,
                    duplicate: true,
                    moves: self.other_sheets(id),
                    templates,
                    remove: true,
                    delete: Some(true),
                    ..Default::default()
                }
            };
            let (mut chose, mut export) = (None, false);
            response.context_menu(|ui| {
                ui.set_min_width(210.0);
                self.thing_menu(ui);
                self.bring_menu(ui);
                self.tag_all_menu(ui);
                ui.separator();
                // Several things picked: line them up, or space them evenly.
                if self.can_align_on_sheet().0 {
                    self.sheet_align_menus(ui);
                    ui.separator();
                }
                // Which views are drawn over which, where there is more than one.
                if views.len() > 1 {
                    self.command_items(
                        ui,
                        &[
                            Some(crate::commands::Command::ArrangeViews(true)),
                            Some(crate::commands::Command::ArrangeViews(false)),
                            None,
                        ],
                    );
                }
                chose = view_actions(ui, &actions);
                export = export_view_item(ui);
                self.hold_menu(ui);
            });
            if let Some(a) = chose {
                self.run_view_action(picked, Some(id), a);
            }
            if export {
                self.export_png(painter);
            }
        } else if self.picked_sheet_note().is_some() && !self.typing_sheet_note() {
            response.context_menu(|ui| {
                ui.set_min_width(170.0);
                self.sheet_note_menu(ui);
                ui.separator();
                self.arrange_menu(ui);
                self.hold_menu(ui);
            });
        } else if !self.sheet_tool() && self.picked_table().is_some() {
            response.context_menu(|ui| {
                ui.set_min_width(170.0);
                self.table_menu(ui);
                ui.separator();
                self.arrange_menu(ui);
                self.hold_menu(ui);
            });
        } else if !self.sheet_tool() && self.can_align_on_sheet().0 {
            // Several notes picked: line them up, or space them evenly (and the dimensions
            // picked with them, by their own lines).
            let dimensions = self.can_align_dimensions().0;
            response.context_menu(|ui| {
                ui.set_min_width(210.0);
                self.sheet_align_menus(ui);
                self.arrange_menu(ui);
                self.hold_menu(ui);
                if dimensions {
                    ui.separator();
                    self.command_items(
                        ui,
                        &[
                            Some(crate::commands::Command::AlignDimensions),
                            Some(crate::commands::Command::SpaceDimensions),
                        ],
                    );
                }
            });
        } else if !self.sheet_tool() && self.picked_sheet_dimension().is_some() {
            // A dimension picked (others may be, with it): its chain, and lining up.
            response.context_menu(|ui| {
                ui.set_min_width(210.0);
                self.sheet_dimension_menu(ui);
                ui.separator();
                self.arrange_menu(ui);
                self.hold_menu(ui);
            });
        } else if !self.sheet_tool() && self.can_align_dimensions().0 {
            // Several parallel dimensions picked: line them up, or space them evenly.
            response.context_menu(|ui| {
                ui.set_min_width(210.0);
                self.command_items(
                    ui,
                    &[
                        Some(crate::commands::Command::AlignDimensions),
                        Some(crate::commands::Command::SpaceDimensions),
                    ],
                );
                ui.separator();
                self.arrange_menu(ui);
                self.hold_menu(ui);
            });
        } else if !self.sheet_tool()
            && !self.typing_sheet_note()
            && !self.picked_sheet_annotations().is_empty()
        {
            // Anything else of the sheet's own: a line, a fill, or several of a kind.
            response.context_menu(|ui| {
                ui.set_min_width(170.0);
                self.arrange_menu(ui);
                self.hold_menu(ui);
            });
        } else if !self.sheet_tool()
            && self.drawing.view.sheet_pick == crate::app::sheet_editor::SheetPick::Paper
        {
            // Bare paper or the title block: the sheet's own setup.
            response.context_menu(|ui| {
                self.command_items(ui, &[Some(crate::commands::Command::SheetSetup)]);
                ui.separator();
                self.guide_items(ui, sheet);
            });
        }
    }

    /// The paper with its shadow, and the page on it as it prints; between them, the sheet
    /// traced under it.
    pub(crate) fn paint_page(
        &self,
        painter: &egui::Painter,
        rect: egui::Rect,
        size: DVec2,
        paper: egui::Color32,
    ) {
        let zoom = self.drawing.view.preview.zoom;
        let to_screen = |p: DVec2| self.paper_to_preview(rect, p);
        let (a, b) = (to_screen(DVec2::ZERO), to_screen(size));
        let page = egui::Rect::from_two_pos(a, b);
        painter.rect_filled(
            page.translate(egui::vec2(0.0, 3.0)).expand(1.0),
            2.0,
            egui::Color32::from_black_alpha(60),
        );
        painter.rect_filled(page, 0.0, paper);
        // (Dark paper on a dark desk: its edge.)
        let dark = self.paper_is_dark(painter.ctx());
        if dark {
            let edge = egui::Stroke::new(1.0, crate::theme::neutrals(true).control_border);
            painter.rect_stroke(page, 0.0, edge, egui::StrokeKind::Outside);
        }
        let on_page = painter.with_clip_rect(page.intersect(rect));
        self.paint_trace(&on_page, to_screen, zoom);
        if let Some((_, _, d)) = &self.drawing.preview_cache {
            crate::output::paint_drawing_on(&on_page, d, to_screen, zoom, dark);
        }
    }

    /// The view of `sheet` picked in the sheet editor and the Sheets panel.
    pub(crate) fn current_view(&self, sheet: &Sheet) -> usize {
        self.drawing
            .view
            .sheet_view
            .min(sheet.viewports.len().saturating_sub(1))
    }

    /// The views picked on the sheet shown, by index: several after Shift/Ctrl-click, a box
    /// on the paper or Select all, else the current one alone, or none with the paper picked.
    pub(crate) fn picked_views(&self, sheet: &Sheet) -> std::collections::BTreeSet<usize> {
        let n = sheet.viewports.len();
        if self.drawing.view.sheet_pick != crate::app::sheet_editor::SheetPick::View || n == 0 {
            return Default::default();
        }
        let current = self.current_view(sheet);
        match &self.drawing.view.view_set {
            Some((id, set)) if Some(*id) == self.current_sheet() && set.contains(&current) => {
                set.iter().copied().filter(|i| *i < n).collect()
            }
            _ => [current].into(),
        }
    }

    /// Pick `set` (indices of views on sheet `id`), `current` the one the Inspector and
    /// handles follow; an empty set picks the paper.
    pub(crate) fn pick_views(
        &mut self,
        id: SheetId,
        views: &[PlacedView],
        set: std::collections::BTreeSet<usize>,
        current: usize,
    ) {
        use crate::app::sheet_editor::SheetPick;
        self.drawing.confirm_delete_set = false;
        self.drawing.view.anno_set = None;
        // (Picked on the sheet, or its bare paper: the Views list's picks are let go of.)
        self.drawing.views_list.let_go();
        let Some(&first) = set.first() else {
            self.drawing.view.view_set = None;
            self.drawing.view.sheet_pick = SheetPick::Paper;
            return;
        };
        let current = if set.contains(&current) {
            current
        } else {
            first
        };
        self.drawing.view.sheet_view = current;
        self.drawing.picked_view = views.get(current).map(|v| v.id);
        self.drawing.view.sheet_pick = SheetPick::View;
        self.drawing.view.view_set = (set.len() > 1).then_some((id, set));
    }

    /// Pick every view, note and dimension on the current sheet (Select all on a sheet).
    pub(crate) fn pick_all_views(&mut self) {
        if let Some(id) = self.current_sheet()
            && let Some(sheet) = self.drawing.editor.doc.sheet(id)
        {
            let views = self.drawing.editor.doc.placed_views(sheet);
            let current = self.drawing.view.sheet_view;
            // (Not a cloud that isn't drawn.)
            let doc = &self.drawing.editor.doc;
            let shown =
                |a: &drift_core::SheetAnnotation| crate::sheet_clouds::is_drawn(doc, sheet, a);
            let notes = sheet.annotations.iter().filter(|(_, a)| shown(a));
            let notes = notes.map(|(id, _)| *id).collect();
            self.pick_views(id, &views, (0..views.len()).collect(), current);
            self.pick_sheet_annotations(notes);
        }
    }

    /// Move what is picked on the current sheet by `paper` millimetres (arrow keys), views kept
    /// inside the drawing area: one undo step.
    pub(crate) fn nudge_on_sheet(&mut self, ctx: &egui::Context, paper: DVec2) {
        self.pick_whole_groups(None);
        let Some(id) = self.current_sheet() else {
            return;
        };
        let Some(sheet) = self.drawing.editor.doc.sheet(id).cloned() else {
            return;
        };
        let mut picked = self.picked_placed(&sheet);
        picked.retain(|(i, _)| !self.view_stays(&sheet, *i));
        let moving: Vec<usize> = picked.iter().map(|(i, _)| *i).collect();
        let layouts = self.sheet_layouts(ctx, &sheet);
        let annos = self.annotations_to_move(&sheet, &layouts, &moving);
        if self.say_stays(id, &self.sheet_picks()) && picked.is_empty() && annos.is_empty() {
            return;
        }
        if picked.is_empty() && annos.is_empty() {
            return;
        }
        let paper = Self::contained_move(&sheet, &picked, paper);
        if paper == DVec2::ZERO {
            return;
        }
        self.drawing.editor.doc.begin();
        self.place_moved(id, &annos, &picked, paper);
        self.drawing.editor.commit(if picked.is_empty() {
            "Move sheet annotations"
        } else if !self.picked_sheet_annotations().is_empty() {
            "Move on sheet"
        } else if picked.len() == 1 {
            "Move view on sheet"
        } else {
            "Move views on sheet"
        });
    }

    /// Take the picked views off sheet `id` (they stay in the model): one undo step.
    pub(crate) fn remove_picked_views(&mut self, id: SheetId) {
        self.pick_whole_groups(None);
        let Some(mut sheet) = self.drawing.editor.doc.sheet(id).cloned() else {
            return;
        };
        let mut picked = self.picked_views(&sheet);
        // (A group goes together, notes and all.)
        let grouped = |i: &usize| {
            sheet
                .view_item(*i)
                .is_some_and(|v| sheet.group_of(v).is_some())
        };
        if picked.iter().any(grouped) && self.delete_picked_whole() {
            return;
        }
        let several = picked.len() > 1;
        self.say_stays(id, &(picked.clone(), Default::default()));
        picked.retain(|i| !self.view_stays(&sheet, *i));
        if picked.is_empty() {
            return;
        }
        if !several {
            self.remove_viewport(id);
            return;
        }
        for i in picked.iter().rev() {
            sheet.viewports.remove(*i);
        }
        self.drawing.editor.doc.begin();
        self.drawing.editor.doc.set_sheet(id, sheet);
        self.drawing.editor.commit("Remove views from sheet");
        self.drawing.view.sheet_view = picked.first().map_or(0, |i| i.saturating_sub(1));
        self.drawing.view.view_set = None;
        self.drawing.view.sheet_pick = crate::app::sheet_editor::SheetPick::Paper;
    }

    /// Delete the picked views from the model (and so from every sheet): one undo step.
    pub(crate) fn delete_picked_views(&mut self) {
        let Some(sheet) = self
            .current_sheet()
            .and_then(|id| self.drawing.editor.doc.sheet(id))
        else {
            return;
        };
        let views = self.drawing.editor.doc.placed_views(sheet);
        let gone: Vec<ViewId> = self
            .picked_views(sheet)
            .iter()
            .map(|i| views[*i].id)
            .collect();
        self.drawing.editor.doc.begin();
        for v in &gone {
            self.drawing.editor.doc.remove_view(*v);
        }
        self.drawing.editor.commit("Delete views");
        self.drawing.picked_view = None;
        self.drawing.view.view_set = None;
        self.drawing.confirm_delete_set = false;
        self.drawing.view.sheet_pick = crate::app::sheet_editor::SheetPick::Paper;
    }

    /// A view's frame on screen.
    pub(crate) fn view_rect(&self, rect: egui::Rect, view: &PlacedView) -> egui::Rect {
        let b = view.frame.bounds();
        egui::Rect::from_two_pos(
            self.paper_to_preview(rect, b.min),
            self.paper_to_preview(rect, b.max),
        )
    }

    /// Whether `pos` is on a view: in its frame, or a round detail's circle.
    fn over_view(&self, rect: egui::Rect, view: &PlacedView, pos: egui::Pos2) -> bool {
        let frame = self.view_rect(rect, view);
        if view.is_round() {
            frame.center().distance(pos) <= frame.width() * 0.5
        } else {
            frame.contains(pos)
        }
    }

    /// Where a frame's handles are on screen, with what each one resizes.
    pub(crate) fn view_handles(frame: egui::Rect) -> [(egui::Pos2, (i8, i8)); 8] {
        HANDLES.map(|(dx, dy)| {
            let x = match dx {
                -1 => frame.left(),
                1 => frame.right(),
                _ => frame.center().x,
            };
            // Paper y is up: the lower edge is at the bottom of the screen.
            let y = match dy {
                -1 => frame.bottom(),
                1 => frame.top(),
                _ => frame.center().y,
            };
            (egui::pos2(x, y), (dx, dy))
        })
    }

    /// What a press at `pos` would take hold of: a handle of the picked view, else the view
    /// under the pointer (one in a frame of its own before one that fills the drawing area,
    /// which a plain drag slides the drawing in, having no room to move).
    pub(crate) fn view_grip_at(
        &self,
        rect: egui::Rect,
        sheet: &Sheet,
        views: &[PlacedView],
        pos: egui::Pos2,
        alt: bool,
    ) -> Option<(usize, ViewGrip)> {
        let picked = self.current_view(sheet);
        if let Some(v) = views.get(picked)
            && self.picked_views(sheet).len() <= 1
            && !self.view_stays(sheet, picked)
        {
            let frame = self.view_rect(rect, v);
            if let Some((_, (dx, dy))) = Self::view_handles(frame)
                .into_iter()
                // (A circle's are where it meets its frame: not the corners, off it.)
                .filter(|(_, (dx, dy))| !v.is_round() || *dx == 0 || *dy == 0)
                .find(|(at, _)| at.distance(pos) <= HANDLE_REACH)
            {
                return Some((picked, ViewGrip::Resize(dx, dy)));
            }
        }
        let fills =
            |v: &PlacedView| drift_draft::sheet::fills_drawing_area(sheet, v.frame.bounds());
        let under = |filling: bool| {
            views
                .iter()
                .enumerate()
                .rev()
                .find(|(_, v)| fills(v) == filling && self.over_view(rect, v, pos))
        };
        let (index, view) = under(false).or_else(|| under(true))?;
        let grip = if alt {
            ViewGrip::Pan
        } else if fills(view) {
            ViewGrip::Fixed
        } else {
            ViewGrip::Move
        };
        Some((index, grip))
    }

    /// Pick, move, resize and pan the sheet's views with the primary button.
    #[allow(clippy::too_many_arguments)]
    fn view_input(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        rect: egui::Rect,
        id: SheetId,
        sheet: &Sheet,
        views: &[PlacedView],
        layouts: &[crate::sheet_notes::SheetLayout],
    ) {
        let alt = ui.input(|i| i.modifiers.alt);
        // A click with Shift or Ctrl/⌘ adds to the views picked or takes one out; a box with
        // Shift adds, and with Ctrl/⌘ toggles what's in it.
        let mods = ui.input(|i| i.modifiers);
        let adding = mods.shift || mods.command;
        if response.drag_started_by(PointerButton::Primary)
            && let Some(from) = ui.input(|i| i.pointer.press_origin())
        {
            self.view_press(rect, id, sheet, views, layouts, from, alt);
        }
        self.view_box_input(ui, response, rect, id, sheet, views, layouts, mods);
        // A drag under way (this frame's press included) moves and, let go of, is committed;
        // only with none does a click pick.
        if let Some(drag) = self.drawing.view.view_drag.clone() {
            self.view_drag_input(ui, response, sheet, views, &drag);
        } else if response.clicked_by(PointerButton::Primary)
            || response.clicked_by(PointerButton::Secondary)
        {
            self.view_click(response, rect, id, sheet, views, adding);
        }
        if response.hovered() {
            self.view_cursor(ui, response, rect, sheet, views, alt);
        }
    }

    /// A drag begun at `from`: on a view, the start of moving, resizing or panning it, with
    /// what is picked coming along; on the paper (or a view filling the drawing area), the
    /// start of a box to pick views by.
    #[allow(clippy::too_many_arguments)]
    fn view_press(
        &mut self,
        rect: egui::Rect,
        id: SheetId,
        sheet: &Sheet,
        views: &[PlacedView],
        layouts: &[crate::sheet_notes::SheetLayout],
        from: egui::Pos2,
        alt: bool,
    ) {
        match self.view_grip_at(rect, sheet, views, from, alt) {
            Some((index, grip)) if grip != ViewGrip::Fixed => {
                // (A view picked by this press lets go of what was picked, and brings what it
                // is grouped with.)
                if !self.picked_views(sheet).contains(&index) {
                    self.pick_views(id, views, [index].into(), index);
                }
                self.pick_whole_groups(None);
                // A locked one isn't moved, nor anything by it, nor its drawing slid.
                if self.view_stays(sheet, index) {
                    self.say_stays(id, &([index].into(), Default::default()));
                    return;
                }
                // Nor is a crop changed that a locked one shares.
                if grip != ViewGrip::Move && self.say_crop_stays(id, sheet, index) {
                    return;
                }
                // A move of one of several picked views takes them all along.
                let picked = self.picked_views(sheet);
                let group: Vec<(usize, PlacedView)> = if grip == ViewGrip::Move {
                    picked
                        .iter()
                        .filter(|i| **i != index && !self.view_stays(sheet, **i))
                        .map(|i| (*i, views[*i].clone()))
                        .collect()
                } else {
                    Vec::new()
                };
                let set = if grip == ViewGrip::Move {
                    picked
                } else {
                    [index].into()
                };
                // The notes and dimensions picked with it come too.
                let notes = self.picked_sheet_annotations();
                let moving: Vec<usize> = [index]
                    .into_iter()
                    .chain(group.iter().map(|(i, _)| *i))
                    .collect();
                // In this order: picking views lets go of the picked notes, and which notes
                // move is read from what is picked.
                let annos = if grip == ViewGrip::Move {
                    self.annotations_to_move(sheet, layouts, &moving)
                } else {
                    Vec::new()
                };
                self.pick_views(id, views, set, index);
                self.pick_sheet_annotations(notes);
                self.pick_whole_groups(None);
                self.drawing.view.view_drag = Some(ViewDrag {
                    sheet: id,
                    index,
                    grip,
                    was: views[index].clone(),
                    from,
                    group,
                    annos,
                });
                self.drawing.editor.doc.begin();
            }
            // On the paper (or a view filling the drawing area): a box to pick views by.
            _ => self.drawing.view.view_box = Some((from, from)),
        }
    }

    /// The box being dragged on the paper follows the pointer; let go of, it picks the views
    /// and annotations in it.
    #[allow(clippy::too_many_arguments)]
    fn view_box_input(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        rect: egui::Rect,
        id: SheetId,
        sheet: &Sheet,
        views: &[PlacedView],
        layouts: &[crate::sheet_notes::SheetLayout],
        mods: egui::Modifiers,
    ) {
        let Some((start, _)) = self.drawing.view.view_box else {
            return;
        };
        let end = ui.input(|i| i.pointer.latest_pos()).unwrap_or(start);
        self.drawing.view.view_box = Some((start, end));
        if response.dragged_by(PointerButton::Primary) {
            return;
        }
        self.drawing.view.view_box = None;
        let adding = mods.shift || mods.command;
        // Left to right: views wholly inside; right to left: views it touches too.
        let area = egui::Rect::from_two_pos(start, end);
        let crossing = end.x < start.x;
        let boxes = |r: egui::Rect| {
            if crossing {
                area.intersects(r)
            } else {
                area.contains_rect(r)
            }
        };
        let hits = views
            .iter()
            .enumerate()
            .filter(|(_, v)| boxes(self.view_rect(rect, v)));
        let mut set = if adding {
            self.picked_views(sheet)
        } else {
            Default::default()
        };
        for (i, _) in hits {
            box_pick(&mut set, i, mods.command);
        }
        let mut notes = if adding {
            self.picked_sheet_annotations()
        } else {
            Default::default()
        };
        let boxed = layouts.iter().filter(|l| l.pick_rect().is_some_and(boxes));
        for l in boxed {
            box_pick(&mut notes, l.id, mods.command);
        }
        let current = self.drawing.view.sheet_view;
        let before = adding.then(|| self.sheet_picks());
        self.drawing.view.sheet_leader = None;
        self.pick_views(id, views, set, current);
        self.pick_sheet_annotations(notes);
        self.pick_whole_groups(before.as_ref());
        self.show_panel(crate::dock::Panel::Inspector);
    }

    /// A drag of a view under way: it follows the pointer, and is committed when let go of.
    fn view_drag_input(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        sheet: &Sheet,
        views: &[PlacedView],
        drag: &ViewDrag,
    ) {
        if let Some(pos) = response.interact_pointer_pos()
            && drag.index < views.len()
            && drag.group.iter().all(|(i, _)| *i < views.len())
        {
            self.move_view_drag(ui, sheet, views, drag, pos);
        }
        if !response.dragged_by(PointerButton::Primary) {
            self.drawing.view.view_drag = None;
            self.drawing.view.view_guides.clear();
            self.drawing.editor.commit(match drag.grip {
                ViewGrip::Move if !self.picked_sheet_annotations().is_empty() => "Move on sheet",
                ViewGrip::Pan => "Move sheet view",
                ViewGrip::Move if !drag.group.is_empty() => "Move views on sheet",
                ViewGrip::Move | ViewGrip::Fixed => "Move view on sheet",
                ViewGrip::Resize(..) => "Resize view",
            });
        }
    }

    /// Put the dragged view (and the views and annotations moving with it) where the pointer
    /// at `pos` takes them, in the open step.
    fn move_view_drag(
        &mut self,
        ui: &egui::Ui,
        sheet: &Sheet,
        views: &[PlacedView],
        drag: &ViewDrag,
        pos: egui::Pos2,
    ) {
        let d = pos - drag.from;
        let mut paper =
            DVec2::new(f64::from(d.x), -f64::from(d.y)) / f64::from(self.drawing.view.preview.zoom);
        let free = ui.input(|i| i.modifiers.command);
        // Edges, middles and drawings line up with the other views', and with those of a
        // sheet traced under this one (Ctrl: freely); the views moving along aren't lined
        // up with.
        self.drawing.view.view_guides.clear();
        if !free {
            let tol = 6.0 / f64::from(self.drawing.view.preview.zoom);
            let moving = |i: usize| drag.group.iter().any(|(g, _)| *g == i);
            let others: Vec<PlacedView> = views
                .iter()
                .enumerate()
                .filter(|(i, _)| !moving(*i))
                .map(|(_, v)| v.clone())
                .collect();
            let index = (0..drag.index).filter(|i| !moving(*i)).count();
            let traced = self.traced_views();
            let (snapped, guides) = crate::app::view_align::snap_drag(
                sheet,
                &others,
                &traced,
                &self.sheet_guides(sheet),
                index,
                &drag.was,
                drag.grip,
                paper,
                tol,
            );
            paper = snapped;
            self.drawing.view.view_guides = guides;
        }
        if !drag.group.is_empty() {
            // Several views: they keep their places relative to each other, and all
            // stay inside the border (Ctrl: anywhere).
            if !free {
                let frames: drift_core::Bounds = std::iter::once(&drag.was)
                    .chain(drag.group.iter().map(|(_, v)| v))
                    .map(|v| v.frame.bounds())
                    .collect();
                paper = contain_set(frames, sheet, paper);
            }
            self.place_moved(drag.sheet, &drag.annos, &[], paper);
            for (i, was) in std::iter::once((drag.index, &drag.was))
                .chain(drag.group.iter().map(|(i, v)| (*i, v)))
            {
                let moved = dragged_view(was, ViewGrip::Move, paper);
                self.drawing
                    .editor
                    .doc
                    .set_placed_view(drag.sheet, i, &moved);
            }
        } else {
            let mut moved = dragged_view(&drag.was, drag.grip, paper);
            // Views stay on the paper, inside the border (Ctrl: anywhere).
            if !free {
                contain(&mut moved, sheet, drag.grip);
            }
            self.drawing
                .editor
                .doc
                .set_placed_view(drag.sheet, drag.index, &moved);
            let by = moved.frame.at - drag.was.frame.at;
            self.place_moved(drag.sheet, &drag.annos, &[], by);
        }
    }

    /// A click on the sheet with no drag under way: the view under it (or the paper around
    /// the views) is picked, and shown in the Inspector.
    fn view_click(
        &mut self,
        response: &egui::Response,
        rect: egui::Rect,
        id: SheetId,
        sheet: &Sheet,
        views: &[PlacedView],
        adding: bool,
    ) {
        let Some(pos) = response.interact_pointer_pos() else {
            return;
        };
        // A view, or the paper around the views: picked, and shown in the Inspector. A
        // view filling the drawing area counts only where its drawing is.
        let model = self.fit_bounds();
        let at = self.preview_to_paper(rect, pos);
        let hit = self
            .view_grip_at(rect, sheet, views, pos, false)
            .filter(|(i, _)| {
                let v = &views[*i];
                !drift_draft::sheet::fills_drawing_area(sheet, v.frame.bounds())
                    || crate::app::sheet_editor::on_drawing(v, model, at)
            });
        let primary = response.clicked_by(PointerButton::Primary);
        let before = (primary && adding).then(|| self.sheet_picks());
        // (A leader picked before isn't what is picked now.)
        self.drawing.view.sheet_leader = None;
        match hit {
            // Shift or Ctrl/⌘: in or out of the views picked.
            Some((index, _)) if primary && adding => {
                let mut set = self.picked_views(sheet);
                if !set.remove(&index) {
                    set.insert(index);
                }
                self.pick_views_keeping_notes(id, views, set, index);
            }
            // A right-click on one of several picked views keeps them all.
            Some((index, _)) if !primary && self.picked_views(sheet).contains(&index) => {
                let set = self.picked_views(sheet);
                self.pick_views_keeping_notes(id, views, set, index);
            }
            Some((index, _)) => self.pick_views(id, views, [index].into(), index),
            None if primary && adding => {}
            None => self.pick_views(id, views, Default::default(), 0),
        }
        self.pick_whole_groups(before.as_ref());
        if response.clicked_by(PointerButton::Primary) {
            self.show_panel(crate::dock::Panel::Inspector);
        }
    }

    /// [`Self::pick_views`], with the notes and dimensions picked staying picked (picking
    /// views alone lets go of them).
    fn pick_views_keeping_notes(
        &mut self,
        id: SheetId,
        views: &[PlacedView],
        set: std::collections::BTreeSet<usize>,
        current: usize,
    ) {
        let notes = self.picked_sheet_annotations();
        self.pick_views(id, views, set, current);
        self.pick_sheet_annotations(notes);
    }

    /// The cursor over the sheet: what a press there would do, or the drag under way does.
    fn view_cursor(
        &self,
        ui: &egui::Ui,
        response: &egui::Response,
        rect: egui::Rect,
        sheet: &Sheet,
        views: &[PlacedView],
        alt: bool,
    ) {
        let grip = self
            .drawing
            .view
            .view_drag
            .as_ref()
            .map(|d| d.grip)
            .or_else(|| {
                response
                    .hover_pos()
                    .and_then(|p| self.view_grip_at(rect, sheet, views, p, alt))
                    .map(|(_, g)| g)
            });
        let dragging = self.drawing.view.view_drag.is_some();
        ui.ctx().set_cursor_icon(match grip {
            Some(ViewGrip::Resize(0, _)) => egui::CursorIcon::ResizeVertical,
            Some(ViewGrip::Resize(_, 0)) => egui::CursorIcon::ResizeHorizontal,
            Some(ViewGrip::Resize(dx, dy)) if dx == dy => egui::CursorIcon::ResizeNeSw,
            Some(ViewGrip::Resize(..)) => egui::CursorIcon::ResizeNwSe,
            Some(ViewGrip::Move) => egui::CursorIcon::Move,
            Some(ViewGrip::Pan) if dragging => egui::CursorIcon::Grabbing,
            Some(ViewGrip::Pan) => egui::CursorIcon::Grab,
            Some(ViewGrip::Fixed) | None => egui::CursorIcon::Default,
        });
    }

    /// Views dragged from the Views list and let go over the sheet go on it: one there,
    /// several with the first there and the rest on free paper.
    fn view_drop(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        rect: egui::Rect,
        id: SheetId,
    ) {
        let Some(pos) = ui
            .input(|i| i.pointer.hover_pos())
            .filter(|p| rect.contains(*p))
        else {
            return;
        };
        let at = self.preview_to_paper(rect, pos);
        if let Some(views) = response.dnd_release_payload::<ViewsDrag>() {
            self.place_views(id, &views.0, Some(at));
        }
    }

    /// While a view from the Views list is held over the sheet, its frame where it would go.
    fn paint_drop_ghost(
        &self,
        ui: &egui::Ui,
        response: &egui::Response,
        rect: egui::Rect,
        views: &[PlacedView],
    ) {
        let Some(pos) = ui
            .input(|i| i.pointer.hover_pos())
            .filter(|p| rect.contains(*p))
        else {
            return;
        };
        let Some(held) = response.dnd_hover_payload::<ViewsDrag>() else {
            return;
        };
        // (Of several, the first: it goes at the pointer, the rest on free paper.)
        let more = held.0.len().saturating_sub(1);
        let Some((held, view)) = held
            .0
            .first()
            .and_then(|id| Some((id, self.drawing.editor.doc.view(*id)?)))
        else {
            return;
        };
        let size = view.paper_size();
        let ghost = egui::Rect::from_center_size(
            pos,
            egui::vec2(size.x as f32, size.y as f32) * self.drawing.view.preview.zoom,
        );
        let accent = theme::accent(ui.visuals().dark_mode);
        let painter = ui.painter_at(rect);
        painter.rect_filled(ghost, 0.0, accent.gamma_multiply(0.12));
        painter.rect_stroke(
            ghost,
            0.0,
            egui::Stroke::new(1.5, accent),
            egui::StrokeKind::Outside,
        );
        let already = views.iter().any(|v| v.id == *held);
        let text = match (more, already) {
            (0, true) => format!("{} (again)", view.title()),
            (0, false) => view.title().to_owned(),
            (n, _) => format!("{} and {n} more", view.title()),
        };
        painter.text(
            ghost.left_bottom() + egui::vec2(0.0, 4.0),
            egui::Align2::LEFT_TOP,
            text,
            egui::FontId::proportional(12.0),
            accent,
        );
    }

    /// The editor's marks over the page (they don't print): the picked view's frame and
    /// handles, and the frame of the one under the pointer.
    fn paint_view_frames(
        &self,
        painter: &egui::Painter,
        rect: egui::Rect,
        sheet: &Sheet,
        views: &[PlacedView],
        dark: bool,
    ) {
        let accent = theme::accent(dark);
        let picked = self.picked_views(sheet);
        if let Some((a, b)) = self.drawing.view.view_box {
            let area = egui::Rect::from_two_pos(a, b);
            painter.rect_filled(area, 0.0, accent.gamma_multiply(0.08));
            painter.rect_stroke(
                area,
                0.0,
                egui::Stroke::new(1.0, accent),
                egui::StrokeKind::Middle,
            );
        }
        let hover = painter
            .ctx()
            .input(|i| i.pointer.hover_pos())
            .filter(|p| rect.contains(*p))
            .and_then(|p| self.view_grip_at(rect, sheet, views, p, false))
            .map(|(i, _)| i);
        // The lines a dragged view or note snapped to, across the sheet: frames in the accent,
        // drawings lining up in magenta. Two gaps made equal: a dashed mark across each.
        let paper = sheet.size();
        for g in &self.drawing.view.view_guides {
            if let Some(marks) = g.gap_marks() {
                let stroke = egui::Stroke::new(1.0, accent);
                // (Each mark's ends are ticked, where the gap meets what it is between.)
                let across = if g.vertical {
                    egui::vec2(0.0, 4.0)
                } else {
                    egui::vec2(4.0, 0.0)
                };
                for (from, to) in marks {
                    let a = self.paper_to_preview(rect, from);
                    let b = self.paper_to_preview(rect, to);
                    crate::overlay::dashed(painter, &[a, b], stroke, 4.0, 3.0);
                    for p in [a, b] {
                        painter.line_segment([p - across, p + across], stroke);
                    }
                }
                continue;
            }
            let (a, b) = if g.vertical {
                (DVec2::new(g.at, 0.0), DVec2::new(g.at, paper.y))
            } else {
                (DVec2::new(0.0, g.at), DVec2::new(paper.x, g.at))
            };
            let color = if g.drawings {
                egui::Color32::from_rgb(0xe0, 0x3c, 0xc8)
            } else {
                accent
            };
            crate::overlay::dashed(
                painter,
                &[
                    self.paper_to_preview(rect, a),
                    self.paper_to_preview(rect, b),
                ],
                egui::Stroke::new(1.0, color),
                6.0,
                4.0,
            );
        }
        for (i, view) in views.iter().enumerate() {
            let frame = self.view_rect(rect, view);
            // A round detail's bounds are its circle.
            let outline = |width: f32, color| {
                let stroke = egui::Stroke::new(width, color);
                if view.is_round() {
                    painter.circle_stroke(frame.center(), (frame.width() + width) * 0.5, stroke);
                } else {
                    painter.rect_stroke(frame, 0.0, stroke, egui::StrokeKind::Outside);
                }
            };
            if picked.contains(&i) {
                outline(1.5, accent);
                // Resize handles for one picked view only.
                let stays = self.view_stays(sheet, i);
                if stays {
                    // (A lock at its corner, in place of handles.)
                    let at = frame.left_top() + egui::vec2(10.0, 10.0);
                    let r = egui::Rect::from_center_size(at, egui::Vec2::splat(12.0));
                    painter.rect_filled(r.expand(3.0), 2.0, egui::Color32::WHITE);
                    crate::icons::glyph(painter, r, crate::icons::Glyph::Lock, accent);
                }
                let handles = if picked.len() == 1 && !stays {
                    Self::view_handles(frame).to_vec()
                } else {
                    Vec::new()
                };
                for (at, (dx, dy)) in handles {
                    if view.is_round() && dx != 0 && dy != 0 {
                        continue;
                    }
                    let knob = egui::Rect::from_center_size(at, egui::Vec2::splat(7.0));
                    painter.rect_filled(knob, 1.0, egui::Color32::WHITE);
                    painter.rect_stroke(
                        knob,
                        1.0,
                        egui::Stroke::new(1.5, accent),
                        egui::StrokeKind::Middle,
                    );
                }
            } else if hover == Some(i) {
                // Only under the pointer, so the sheet reads as it prints.
                outline(1.0, accent.gamma_multiply(0.9));
            }
        }
    }

    /// Put a model view on a sheet: its middle `at` a paper point, or, at the scale it has,
    /// on free paper clear of the views there (failing that, where `place_frame` puts it).
    /// Returns its index on the sheet.
    pub(crate) fn place_view(
        &mut self,
        id: SheetId,
        view: ViewId,
        at: Option<DVec2>,
    ) -> Option<usize> {
        self.place_views(id, &[view], at).first().copied()
    }

    /// Put model views on a sheet, in order, as one undo step: each at the scale it has, on
    /// free paper clear of the views there and of the ones just placed. With `at`, the first
    /// goes with its middle there instead. When no free paper is left, one view alone still
    /// goes on (where `place_frame` puts it); of several, the ones that fit nowhere are left
    /// off, and the status bar says how many (they would only pile up on one spot).
    /// Returns the indices on the sheet of the ones placed; the last placed is picked.
    pub(crate) fn place_views(
        &mut self,
        id: SheetId,
        views: &[ViewId],
        at: Option<DVec2>,
    ) -> Vec<usize> {
        let doc = &self.drawing.editor.doc;
        let Some(mut sheet) = doc.sheet(id).cloned() else {
            return Vec::new();
        };
        let model = self.fit_bounds();
        let mut made = Vec::new();
        let mut at = at;
        let mut last = None;
        let mut left_off = 0_usize;
        for view in views {
            let Some(size) = doc.view(*view).map(|v| v.paper_size()) else {
                continue;
            };
            // (With the ones placed so far in this loop: they take up paper too.)
            let placed = doc.placed_views(&sheet);
            let free = at.take().or_else(|| {
                crate::app::sheet_editor::free_spot_on_sheet(&sheet, &placed, model, size, None)
            });
            let spot = match free {
                Some(spot) => spot,
                None if made.is_empty() => crate::output::place_frame(&sheet, &placed, size),
                None => {
                    left_off += 1;
                    continue;
                }
            };
            let mut port = Viewport::new(*view, spot);
            port.title = true;
            sheet.viewports.push(port);
            made.push(sheet.viewports.len() - 1);
            last = Some(*view);
        }
        let (Some(index), Some(view)) = (made.last().copied(), last) else {
            return made;
        };
        let label = if made.len() == 1 {
            "Place view on sheet"
        } else {
            "Place views on sheet"
        };
        let on = crate::app::sheet_editor::sheet_label(&sheet);
        self.drawing.editor.doc.begin();
        self.drawing.editor.doc.set_sheet(id, sheet);
        self.drawing.editor.commit(label);
        if left_off > 0 {
            let (n, all) = (made.len(), made.len() + left_off);
            self.status_next = Some(format!(
                "Placed {n} of {all} views: no free paper on {on} for the rest"
            ));
        }
        self.drawing.view.active_sheet = Some(id);
        self.drawing.view.sheet_view = index;
        self.drawing.picked_view = Some(view);
        made
    }

    /// Move the view at `index` on sheet `from` to sheet `to`, as one undo step: same view,
    /// scale and settings, at the same spot on the paper (slid inside the new sheet's drawing
    /// area if it falls outside it). The dimensions placed on it on the old sheet, and the
    /// notes that point only into it, go with it; any other note stays. The new sheet is
    /// shown, with the view picked.
    pub(crate) fn move_view_to_sheet(&mut self, from: SheetId, index: usize, to: SheetId) {
        let doc = &self.drawing.editor.doc;
        let (Some(source), Some(target)) = (doc.sheet(from), doc.sheet(to)) else {
            return;
        };
        let Some(port) = source.viewports.get(index).filter(|_| from != to) else {
            return;
        };
        if self.view_stays(source, index) {
            self.say_stays(from, &([index].into(), Default::default()));
            return;
        }
        let view = port.view;
        let by = doc.view(view).map_or(DVec2::ZERO, |v| {
            let area = drift_draft::sheet::drawing_area(target);
            let half = port.paper_size(v).min(area.size()) * 0.5;
            port.at.max(area.min + half).min(area.max - half) - port.at
        });
        let reach = self.sheet_reach();
        let ed = &mut self.drawing.editor;
        let Some(index) = ed.move_viewport_to_sheet(from, index, to, by, reach) else {
            return;
        };
        self.show_sheet(Some(to));
        self.drawing.view.sheet_view = index;
        self.drawing.picked_view = Some(view);
        self.drawing.view.sheet_pick = crate::app::sheet_editor::SheetPick::View;
        self.drawing.view.view_set = None;
    }

    /// Take the picked view off a sheet. The view stays in the model, for placing again.
    pub(crate) fn remove_viewport(&mut self, id: SheetId) {
        let Some(mut sheet) = self.drawing.editor.doc.sheet(id).cloned() else {
            return;
        };
        if sheet.viewports.is_empty() {
            return;
        }
        let index = self.current_view(&sheet);
        sheet.viewports.remove(index);
        self.drawing.editor.doc.begin();
        self.drawing.editor.doc.set_sheet(id, sheet);
        self.drawing.editor.commit("Remove view from sheet");
        self.drawing.view.sheet_view = index.saturating_sub(1);
    }

    /// Draw the picked views of the sheet shown over its other views (`front`) or under
    /// them, in the order they were in among themselves: one undo step. Every view keeps its
    /// number, and the same views stay picked.
    pub(crate) fn arrange_views(&mut self, front: bool, now: f64) {
        let Some(id) = self.current_sheet() else {
            return;
        };
        let Some(mut sheet) = self.drawing.editor.doc.sheet(id).cloned() else {
            return;
        };
        let picked = self.picked_views(&sheet);
        if picked.is_empty() {
            self.set_status("Pick a view on a sheet first".into(), true, now);
            return;
        }
        let rest = (0..sheet.viewports.len()).filter(|i| !picked.contains(i));
        let order: Vec<usize> = if front {
            rest.chain(picked.iter().copied()).collect()
        } else {
            picked.iter().copied().chain(rest).collect()
        };
        if order.iter().enumerate().all(|(to, from)| to == *from) {
            let place = if front { "front" } else { "back" };
            self.set_status(format!("Already at the {place} of the sheet"), false, now);
            return;
        }
        sheet.reorder_views(&order);
        self.drawing.editor.doc.begin();
        self.drawing.editor.doc.set_sheet(id, sheet);
        self.drawing.editor.commit(match (front, picked.len()) {
            (true, 1) => "View to front",
            (true, _) => "Views to front",
            (false, 1) => "View to back",
            (false, _) => "Views to back",
        });
        // What is picked, and what the picked view is aligned with, is where it went.
        let moved = |was: usize| order.iter().position(|from| *from == was);
        let v = &mut self.drawing.view;
        v.field_edit = None;
        v.sheet_view = moved(v.sheet_view).unwrap_or(0);
        v.align_with = v.align_with.and_then(moved);
        if let Some((_, set)) = &mut v.view_set {
            *set = set.iter().filter_map(|i| moved(*i)).collect();
        }
    }

    /// Delete a view from the model, and so from every sheet it is on.
    pub(crate) fn delete_view(&mut self, view: ViewId) {
        self.drawing.editor.doc.begin();
        self.drawing.editor.doc.remove_view(view);
        self.drawing.editor.commit("Delete view");
        if self.drawing.picked_view == Some(view) {
            self.drawing.picked_view = None;
        }
        self.drawing.confirm_delete_view = None;
        self.drawing.view.view_set = None;
    }

    /// Show a view's crop on the canvas, in the model. From a sheet, the sheet is remembered
    /// for Back to sheet.
    pub(crate) fn zoom_to_view(&mut self, view: ViewId) {
        // From inside a view on a sheet it is that sheet which is remembered, as it was
        // when the view was entered and as it is looked at now.
        // (From a sheet it is another thing that shows, with nothing to ease from.)
        if self.paper_shown() {
            self.land_zoom();
        } else {
            self.ease_zoom();
        }
        let entered = self.end_entered(crate::app::enter_view::End::ToModel);
        if let Some(v) = self.drawing.editor.doc.view(view) {
            if self.drawing.view.sheet_preview {
                self.drawing.view.left_sheet = self.leave_sheet();
            } else if let Some(mut left) = entered.and_then(|e| e.left) {
                left.preview = self.drawing.view.preview;
                left.canvas = self.drawing.view.canvas_rect;
                self.drawing.view.left_sheet = Some(left);
            }
            let crop = v.crop();
            // A little air round it, so its name and grips show.
            let air = crop.size().max_element() * 0.08;
            self.drawing.view.fit_target = Some(Bounds {
                min: crop.min - DVec2::splat(air),
                max: crop.max + DVec2::splat(air),
            });
            self.drawing.view.sheet_preview = false;
            self.drawing.picked_view = Some(view);
        }
    }

    /// The sheet Back to sheet goes to: the one Zoom to view left for the model, while the
    /// model is still shown and the sheet is still in the drawing.
    pub(crate) fn back_sheet(&self) -> Option<SheetId> {
        let left = self.drawing.view.left_sheet.as_ref()?;
        Some(left.sheet).filter(|id| {
            !self.drawing.view.sheet_preview && self.drawing.editor.doc.sheet(*id).is_some()
        })
    }

    /// The sheet shown, as it is left for the model: what Back to sheet brings back.
    pub(crate) fn leave_sheet(&self) -> Option<LeftSheet> {
        let id = self.current_sheet()?;
        let sheet = self.drawing.editor.doc.sheet(id)?;
        let current = self.current_view(sheet);
        let views = self
            .picked_views(sheet)
            .into_iter()
            .filter_map(|i| Some((i, sheet.viewports.get(i)?.view, i == current)))
            .collect();
        Some(LeftSheet {
            sheet: id,
            preview: self.drawing.view.preview,
            canvas: self.drawing.view.canvas_rect,
            views,
            annotation: self.picked_sheet_annotation().map(|(_, a)| a),
            annotations: self.picked_sheet_annotations(),
        })
    }

    /// Back to the sheet Zoom to view was chosen on, as it was left: its zoom, and what was
    /// picked on it. A view or note that has gone from the sheet meanwhile is no longer
    /// picked; whatever else the model did, to the sheets or to which is current, the sheet
    /// comes back the same.
    pub(crate) fn back_to_sheet(&mut self) {
        if self.back_sheet().is_none() {
            return;
        }
        let Some(left) = self.drawing.view.left_sheet.take() else {
            return;
        };
        let id = left.sheet;
        self.show_sheet(Some(id));
        // (The canvas may be elsewhere than it was, as with another rail beside it: the paper
        // is kept where it was on the screen, as `set_canvas_rect` keeps it.)
        let mut preview = left.preview;
        let canvas = self.drawing.view.canvas_rect;
        if preview.zoom > 0.0 && canvas.is_positive() && left.canvas.is_positive() {
            let d = canvas.center() - left.canvas.center();
            preview.center += DVec2::new(f64::from(d.x), -f64::from(d.y)) / f64::from(preview.zoom);
        }
        self.drawing.view.preview = preview;
        self.restore_sheet_picks(&left);
    }

    /// Pick on the sheet shown what was picked on it when it was left (`left`), less what
    /// has gone from it since; the paper, if none of it is there.
    pub(crate) fn restore_sheet_picks(&mut self, left: &LeftSheet) {
        let id = left.sheet;
        let Some(sheet) = self.drawing.editor.doc.sheet(id) else {
            return;
        };
        // Each picked view where it is now: by the view it shows, at its old place if it is
        // still there (views before it may have gone, or come back, meanwhile).
        let mut set = std::collections::BTreeSet::new();
        let mut current = 0;
        for (was, view, first) in &left.views {
            let shows = |i: &usize| sheet.viewports.get(*i).is_some_and(|p| p.view == *view);
            let free = |i: &usize| !set.contains(i);
            let now = Some(*was)
                .filter(shows)
                .filter(free)
                .or_else(|| (0..sheet.viewports.len()).find(|i| shows(i) && free(i)));
            if let Some(now) = now {
                set.insert(now);
                if *first {
                    current = now;
                }
            }
        }
        let alive = |a: &drift_core::SheetAnnotationId| sheet.annotations.contains_key(a);
        let annotation = left.annotation.filter(alive);
        let annotations: std::collections::BTreeSet<_> =
            left.annotations.iter().copied().filter(alive).collect();
        let placed = self.drawing.editor.doc.placed_views(sheet);
        let views = !set.is_empty();
        self.pick_views(id, &placed, set, current);
        if !views {
            self.pick_sheet_annotation(annotation.or(annotations.first().copied()));
        }
        if annotations.len() > 1 || (views && !annotations.is_empty()) {
            self.pick_sheet_annotations(annotations);
        }
    }

    /// The filter over the Views list: names containing the text (any case), how many match,
    /// a button (or Escape) to clear it, and a switch for the views on no sheet.
    fn views_filter(&mut self, ui: &mut egui::Ui, matched: usize, total: usize) {
        let list = &mut self.drawing.views_list;
        let narrowed = !list.filter.is_empty() || list.not_placed;
        crate::theme::filter_field(
            ui,
            &mut list.filter,
            "views_filter",
            "Filter views",
            narrowed.then_some((matched, total)),
            "Views matching the filter",
        );
        crate::theme::checkbox(ui, &mut list.not_placed, "Not placed")
            .on_hover_text("List only the views on no sheet");
        ui.add_space(2.0);
    }

    /// The views picked in the Views list, in the order of its rows (`shown`).
    fn listed_picks(&self, shown: &[ViewId]) -> Vec<ViewId> {
        let picked = &self.drawing.views_list.picked;
        shown
            .iter()
            .copied()
            .filter(|v| picked.contains(v))
            .collect()
    }

    /// A click on `id`'s row in the Views list, whose rows are `shown` in order: alone it
    /// picks the view, with Ctrl it adds it to (or takes it from) the picked ones, with
    /// Shift it picks the run from the view last clicked to it.
    fn pick_in_views_list(&mut self, id: ViewId, shown: &[ViewId], modifiers: egui::Modifiers) {
        let list = &mut self.drawing.views_list;
        // (One picked on the canvas or under a sheet counts as picked here.)
        if list.picked.is_empty()
            && let Some(one) = self.drawing.picked_view.filter(|v| shown.contains(v))
        {
            list.picked.insert(one);
            list.anchor = Some(one);
        }
        let spot = |v: ViewId| shown.iter().position(|s| *s == v);
        if modifiers.shift
            && let Some((a, b)) = list.anchor.and_then(spot).zip(spot(id))
            && let Some(run) = shown.get(a.min(b)..=a.max(b))
        {
            if !modifiers.command {
                list.picked.clear();
            }
            list.picked.extend(run.iter().copied());
        } else if modifiers.command {
            if !list.picked.remove(&id) {
                list.picked.insert(id);
            }
            list.anchor = Some(id);
        } else {
            list.picked = [id].into();
            list.anchor = Some(id);
        }
        // The drawing's picked view (its crop shows its grips) is the one clicked, or, when
        // that click let go of it, another still picked.
        self.drawing.picked_view = if list.picked.contains(&id) {
            Some(id)
        } else {
            list.picked.iter().next().copied()
        };
    }

    /// Bring the Views list into sight, opening its panel and the list itself if they are
    /// folded: for a command that makes a view, or that sends the user to the list.
    pub(crate) fn show_views_list(&mut self) {
        self.open_panel(crate::dock::Panel::Sheets);
        self.drawing.views_list.reveal = true;
    }

    /// The Sheets panel's Views section: every view of the model, with the sheets it is on,
    /// narrowed by the filter. Click picks one (its crop shows its grips on the canvas),
    /// Shift/Ctrl-click picks several, double-click zooms to one, and dragging the picked
    /// ones onto a sheet (its row or the paper) places them there.
    fn model_views_section(&mut self, ui: &mut egui::Ui) {
        if std::mem::take(&mut self.drawing.views_list.reveal) {
            theme::open_fold(ui, "views_list");
        }
        if !theme::fold_header(ui, "views_list", "Views", true) {
            // (Several picked are let go of, so Delete never takes views that aren't
            // listed. The drawing's picked view stays: its crop is on the canvas.)
            self.drawing.views_list.let_go();
            return;
        }
        let doc = &self.drawing.editor.doc;
        let total = doc.views().count();
        let needle = self.drawing.views_list.filter.trim().to_lowercase();
        let not_placed = self.drawing.views_list.not_placed;
        let rows: Vec<(ViewId, String, String)> = doc
            .views()
            .filter_map(|(id, v)| {
                let on: Vec<String> = doc
                    .sheets_showing(id)
                    .into_iter()
                    .filter_map(|s| doc.sheet(s).map(crate::app::sheet_editor::sheet_label))
                    .collect();
                if (not_placed && !on.is_empty())
                    || (!needle.is_empty() && !v.title().to_lowercase().contains(&needle))
                {
                    return None;
                }
                let on = if on.is_empty() {
                    "not placed".to_owned()
                } else {
                    format!("on {}", on.join(", "))
                };
                Some((
                    id,
                    v.title().to_owned(),
                    format!("{} · {on}", scale_label(v.scale, self.imperial())),
                ))
            })
            .collect();
        let shown: Vec<ViewId> = rows.iter().map(|(id, ..)| *id).collect();
        if total > 0 {
            self.views_filter(ui, rows.len(), total);
        }
        if rows.is_empty() && total > 0 {
            ui.label(egui::RichText::new("No views match the filter.").weak());
        }
        // What is picked here is among the rows shown: a view picked here and then filtered
        // away is let go of, in the drawing too (another still picked takes its place, so
        // Delete never takes a view that isn't listed). And when the drawing's picked view
        // changed elsewhere (on the canvas, under a sheet), the list's are let go of, with
        // where a Shift-click's run would start.
        let list = &mut self.drawing.views_list;
        let is_picked =
            |list: &ViewsList, v: Option<ViewId>| v.is_some_and(|v| list.picked.contains(&v));
        let held = is_picked(list, self.drawing.picked_view);
        list.picked.retain(|v| shown.contains(v));
        if held && !is_picked(list, self.drawing.picked_view) {
            self.drawing.picked_view = shown.iter().copied().find(|v| list.picked.contains(v));
        }
        if !is_picked(list, self.drawing.picked_view) {
            list.let_go();
        }
        if list.anchor.is_some_and(|a| !shown.contains(&a)) {
            list.anchor = None;
        }
        let several = list.picked.len() > 1;
        let mut zoom = None;
        let mut chose = None;
        let mut clicked = None;
        for (id, name, detail) in &rows {
            // (A view picked on the sheet shown is filled under its sheet, not here too.)
            let on_sheet = self.drawing.view.sheet_preview
                && self.drawing.view.sheet_pick == crate::app::sheet_editor::SheetPick::View;
            let among = several && self.drawing.views_list.picked.contains(id);
            let picked = among || (self.drawing.picked_view == Some(*id) && !on_sheet);
            let response = view_row(ui, picked, false, name, detail);
            // Dragged, a picked view takes the others picked with it, in the list's order.
            if response.drag_started() {
                let carried = if among {
                    self.listed_picks(&shown)
                } else {
                    vec![*id]
                };
                egui::DragAndDrop::set_payload(ui.ctx(), ViewsDrag(carried));
            }
            if response.clicked() {
                clicked = Some((*id, ui.input(|i| i.modifiers)));
            } else if response.drag_started() && !among {
                clicked = Some((*id, egui::Modifiers::NONE));
            }
            if response.double_clicked() {
                zoom = Some(*id);
            }
            let actions = if among {
                let picked = &self.drawing.views_list.picked;
                let doc = &self.drawing.editor.doc;
                ViewActions {
                    place: self.place_target(*id),
                    count: picked.len(),
                    each_sheet: true,
                    templates: {
                        let picked: Vec<ViewId> = picked.iter().copied().collect();
                        self.template_choices(&picked)
                    },
                    delete: Some(picked.iter().any(|v| !doc.sheets_showing(*v).is_empty())),
                    several: true,
                    ..Default::default()
                }
            } else {
                ViewActions {
                    place: self.place_target(*id),
                    templates: self.template_choices(&[*id]),
                    zoom: true,
                    duplicate: true,
                    delete: Some(!self.drawing.editor.doc.sheets_showing(*id).is_empty()),
                    ..Default::default()
                }
            };
            response.context_menu(|ui| {
                if let Some(a) = view_actions(ui, &actions) {
                    chose = Some((*id, among, a));
                }
            });
        }
        if let Some((id, modifiers)) = clicked {
            self.pick_in_views_list(id, &shown, modifiers);
        }
        if let Some(id) = zoom {
            self.zoom_to_view(id);
        }
        match chose {
            // Several picked: placing and making sheets take them all, in the list's order.
            Some((_, true, a)) => {
                let views = self.listed_picks(&shown);
                match a {
                    ViewAction::Place(sheet) => {
                        self.place_views(sheet, &views, None);
                        self.drawing.view.sheet_preview = true;
                    }
                    ViewAction::SheetEach => self.sheet_for_each(&views),
                    ViewAction::Template(to) => self.follow_view_template(&views, to),
                    ViewAction::Delete => self.request_delete_listed_views(),
                    _ => {}
                }
            }
            Some((id, false, a)) => self.run_view_action(id, None, a),
            None => {}
        }
        // (Several picked: they are placed together; each one's settings are its own.)
        if several {
            return;
        }
        let Some(view_id) = self
            .drawing
            .picked_view
            .filter(|id| self.drawing.editor.doc.view(*id).is_some())
        else {
            return;
        };
        // A placed view is set up in the Inspector (pick it on a sheet), so its settings
        // aren't repeated here (#425). One on no sheet has no Inspector yet: its name and
        // scale (what placing it starts from) are set here.
        let placed = self.drawing.editor.doc.sheets_showing(view_id);
        if placed.is_empty()
            && let Some(original) = self.drawing.editor.doc.view(view_id).cloned()
        {
            let mut view = original.clone();
            let mut typing = false;
            typing |= view_name_row(ui, &mut view.name);
            theme::row(ui, "Scale", |ui| {
                self.scale_menu(ui, "model_view_scale", &mut view.scale);
            });
            self.update_view(view_id, view, typing);
            self.view_template_row(ui, &[view_id]);
        }
        self.referenced_by(ui, view_id);
        // (Placing, zooming to and deleting it are on its right-click menu.)
    }

    /// A scale menu: the one scale list, the drawing's units' scales first, and a typed
    /// custom scale.
    pub(crate) fn scale_menu(&self, ui: &mut egui::Ui, id: &str, scale: &mut f64) {
        crate::app::scale_menu::scale_menu(ui, id, scale, self.imperial(), ui.available_width());
    }

    /// The picked view's settings in the Inspector, on a sheet: the view's own (shared by every
    /// sheet it is on), then how this sheet shows it. Its edits come back in `edited` (its
    /// index and new state), and another view chosen to show in its place in `swap`. Returns
    /// true if text was typed (so the edits merge into one undo
    /// step).
    pub(crate) fn views_section(
        &mut self,
        ui: &mut egui::Ui,
        sheet: &Sheet,
        edited: &mut Option<(usize, PlacedView)>,
        swap: &mut Option<ViewId>,
    ) -> bool {
        let mut typing = false;
        // (The views on the sheet are picked on the canvas or in the Sheets panel, not here.)
        let views = self.drawing.editor.doc.placed_views(sheet);
        let picked = self.current_view(sheet);
        if let Some(original) = views.get(picked) {
            let mut view = original.clone();
            // The view itself: what every sheet it is on shows (#425). The crop's switch on
            // the model canvas is the view's too, though it never prints.
            let model_view = self.drawing.editor.doc.view(original.id).cloned();
            let mut crop_visible = model_view.as_ref().is_some_and(|v| v.crop_visible);
            if theme::fold_header(ui, "inspector_view", "View", true) {
                ui.label(
                    egui::RichText::new("Shared by every sheet it’s on")
                        .size(theme::size::CAPTION)
                        .color(ui.visuals().weak_text_color()),
                );
                typing |= view_name_row(ui, &mut view.name);
                typing |= self.detail_label_row(ui, &mut view);
                if !original.own {
                    typing |= self.view_crop_rows(ui, sheet, original, &mut view);
                }
                self.view_template_row(ui, &[original.id]);
                // (What its template sets is greyed.)
                let set = self.drawing.editor.doc.template_of(original.id).cloned();
                let set = set.unwrap_or_default();
                let by = |set: bool, name: &'_ str| set.then(|| name.to_owned());
                let by = |on: bool| by(on, &set.name);
                let (dimensions, notes) = (by(set.dimensions.is_some()), by(set.notes.is_some()));
                // What the view draws, in two even columns.
                theme::row(ui, "Shows", |ui| {
                    let two = two_columns(ui, "Opening marks", "Notes");
                    egui::Grid::new("view_show")
                        .num_columns(2)
                        .spacing([16.0, 4.0])
                        .show(ui, |ui| {
                            // (With a scale of its own, a placement has its own of these two.)
                            if !original.own {
                                let by = [dimensions.as_deref(), notes.as_deref()];
                                annotation_switches(ui, &mut view, by, two);
                            }
                            let by_name = by(set.construction.is_some());
                            let on = &mut view.construction;
                            set_tick(ui, on, "Construction", CONSTRUCTION_TIP, by_name.as_deref());
                            next_cell(ui, two);
                            let by_name = by(set.fills.is_some());
                            let tip = "Fills and hatches, in this view";
                            set_tick(ui, &mut view.fills, "Fills", tip, by_name.as_deref());
                            ui.end_row();
                            // (The longest first, where there is room for it.)
                            let by_name = by(set.opening_marks.is_some());
                            let tip = "Each door's, window's and opening's mark, beside it";
                            let on = &mut view.opening_marks;
                            set_tick(ui, on, "Opening marks", tip, by_name.as_deref());
                            next_cell(ui, two);
                            let by_name = by(set.texts.is_some());
                            let tip = "The model's text (the Text tool's), in this view";
                            set_tick(ui, &mut view.texts, "Text", tip, by_name.as_deref());
                            ui.end_row();
                        });
                });
                let by_name = by(set.hidden_layers.is_some());
                self.view_layers_row(ui, &mut view.hidden_layers, by_name.as_deref());
                let by_name = by(set.layer_looks.is_some());
                let of = LookOf::View(original.id);
                self.layer_look_rows(ui, of, &mut view.layer_looks, by_name.as_deref());
                self.thing_rows(ui, &mut view);
                theme::row(ui, "Model canvas", |ui| {
                    ui.add_enabled(
                        model_view.is_some(),
                        crate::theme::Checkbox::new(&mut crop_visible, "Show crop"),
                    )
                    .on_hover_text("Its crop and name on the model canvas (they never print)");
                });
                self.referenced_by(ui, original.id);
                if let Some(v) = model_view
                    && crop_visible != v.crop_visible
                {
                    self.update_view(original.id, drift_core::View { crop_visible, ..v }, false);
                }
            }
            // How this sheet shows it.
            if theme::fold_header(ui, "inspector_view_on_sheet", "On this sheet", true) {
                self.placed_view_row(ui, sheet, original, swap);
                theme::row(ui, "Crop", |ui| {
                    crate::theme::checkbox(ui, &mut view.own, "Own crop and scale").on_hover_text(
                        "Frame the view differently on this sheet, leaving its other sheets as \
                     they are. Off, it goes back to the view's",
                    );
                });
                if original.own {
                    typing |= self.view_crop_rows(ui, sheet, original, &mut view);
                    theme::row(ui, "Shows", |ui| {
                        let two = two_columns(ui, "Dimensions", "Notes");
                        egui::Grid::new("own_view_show")
                            .num_columns(2)
                            .spacing([16.0, 4.0])
                            .show(ui, |ui| annotation_switches(ui, &mut view, [None; 2], two));
                    });
                }
                self.view_number_row(ui, sheet, picked, &mut view);
                theme::row(ui, "Prints", |ui| {
                    let two = two_columns(ui, "Halftone", "See-through");
                    egui::Grid::new("placed_view_show")
                        .num_columns(2)
                        .spacing([16.0, 4.0])
                        .show(ui, |ui| {
                            crate::theme::checkbox(ui, &mut view.title, "Title")
                                .on_hover_text("Its name and scale, written under it");
                            next_cell(ui, two);
                            crate::theme::checkbox(ui, &mut view.border, "Border")
                                .on_hover_text("Print the frame's outline");
                            ui.end_row();
                            crate::theme::checkbox(ui, &mut view.halftone, "Halftone")
                                .on_hover_text("All of it at half strength, on this sheet");
                            next_cell(ui, two);
                            // (Paper is what a round detail's corners are hidden by, and a view
                            // that fills the sheet has none.)
                            let round = view.is_round();
                            let fills =
                                drift_draft::sheet::fills_drawing_area(sheet, view.frame.bounds());
                            let mut clear = view.clear && !round;
                            let r = ui.add_enabled(
                                !round && !fills,
                                crate::theme::Checkbox::new(&mut clear, "See-through"),
                            );
                            if r.changed() {
                                view.clear = clear;
                            }
                            r.on_hover_text(
                                "What is under it on the sheet shows through it. White-outs and \
                             paper fills in it still hide what is under them",
                            )
                            .on_disabled_hover_text(if round {
                                "Not for a round detail"
                            } else {
                                "It fills the sheet, and hides nothing"
                            });
                            ui.end_row();
                        });
                });
                theme::row(ui, "Plot style", |ui| {
                    let name = |c: Option<drift_core::SheetColours>| {
                        c.map_or("As sheet", |c| theme::us(c.label()))
                    };
                    egui::ComboBox::from_id_salt("view_plot_style")
                        .icon(crate::theme::combo_icon)
                        .selected_text(name(view.colours))
                        .width(ui.available_width())
                        .show_ui(ui, |ui| {
                            let all = drift_core::SheetColours::ALL.map(Some);
                            for c in std::iter::once(None).chain(all) {
                                ui.selectable_value(&mut view.colours, c, name(c));
                            }
                        });
                });
                if view.title {
                    typing |= crate::app::title_ui::caption_rows(ui, &mut view);
                }
                theme::row(ui, "Angle", |ui| {
                    let size = ui.spacing().interact_size.y;
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        for (by, tip, glyph) in TURNS {
                            let draw =
                                |p: &egui::Painter, r, c| crate::icons::glyph(p, r, glyph, c);
                            if crate::icons::button(ui, size, false, tip, draw)
                                .on_hover_text(format!("{tip}. {TURN_TIP}"))
                                .clicked()
                            {
                                let on = self.current_sheet();
                                self.drawing.view.turn_views = on.map(|id| (id, by));
                            }
                        }
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.label(format!("{}°", view.turn.degrees())).on_hover_text(
                                "How far it is turned on this sheet, counterclockwise",
                            );
                        });
                    });
                });
                // Where it is, typed: the middle of its frame, from the drawing area's lower left.
                let origin = drift_draft::sheet::drawing_area(sheet).min;
                let imperial = self.imperial();
                let tip = "The middle of its frame, from the lower left corner of the sheet's \
                       drawing area";
                // It stays inside the drawing area, as a dragged view does (one put outside the
                // border on purpose, on the paper).
                let within = typed_limits(sheet, original.frame);
                for (label, k) in [("X", 0), ("Y", 1)] {
                    theme::row(ui, label, |ui| {
                        let (width, at) = (ui.available_width(), &mut view.frame.at[k]);
                        if paper_place(ui, width, at, origin[k], imperial, tip) {
                            // (Its size may have been typed this frame too: by the size it has.)
                            let half = view.frame.size[k] * 0.5;
                            let (lo, hi) = (within.min[k] + half, within.max[k] - half);
                            *at = if lo <= hi {
                                at.clamp(lo, hi)
                            } else {
                                (lo + hi) * 0.5
                            };
                            typing = true;
                        }
                    });
                }
                if views.len() > 1 {
                    let mut all = views.clone();
                    all[picked] = view.clone();
                    if self.align_row(ui, &mut all, picked) {
                        view = all[picked].clone();
                    }
                }
            }
            if view != *original {
                *edited = Some((picked, view));
            }
        } else {
            ui.label(
                egui::RichText::new(
                    "No views yet: Add view in the rail, or drag one from the Views list in \
                     the Sheets panel onto the sheet.",
                )
                .weak(),
            );
        }
        typing
    }

    /// The rows of a placed view's scale and the size of its crop (whether it is the view's or
    /// this placement's own). Whether one is being typed.
    fn view_crop_rows(
        &mut self,
        ui: &mut egui::Ui,
        sheet: &Sheet,
        original: &PlacedView,
        view: &mut PlacedView,
    ) -> bool {
        let mut typing = false;
        theme::row(ui, "Scale", |ui| {
            self.scale_menu(ui, "sheet_scale", &mut view.scale);
        });
        // A new scale keeps the crop in the model: the frame on the paper grows or shrinks.
        if view.scale != original.scale {
            view.frame.size = original.frame.size * original.scale / view.scale;
        }
        // Its crop's size in the model, typed: the frame grows or shrinks about its middle.
        // It stops at the drawing area's edge, as a dragged handle does (a view put
        // outside the border on purpose, at the paper's edge).
        let units = self.drawing.editor.doc.units();
        let mut crop = view.turn.sides(view.frame.size) * view.scale;
        let least = MIN_FRAME * view.scale;
        let most = view.turn.sides(typed_room(sheet, original.frame)) * 2.0 * view.scale;
        if view.is_round() {
            let tip = "How wide a circle of the model this detail shows";
            let most = most.min_element();
            if model_size_row(ui, "Diameter", &mut crop.x, (least, most), units, tip) {
                view.frame.size = DVec2::splat(crop.x / view.scale);
                typing = true;
            }
        } else {
            let tip = if view.turn.is_sideways() {
                "How much of the model its crop takes in, before it is turned"
            } else {
                "How much of the model its crop takes in"
            };
            let wide = model_size_row(ui, "Width", &mut crop.x, (least, most.x), units, tip);
            let high = model_size_row(ui, "Height", &mut crop.y, (least, most.y), units, tip);
            if wide || high {
                view.frame.size = view.turn.sides(crop) / view.scale;
                typing = true;
            }
        }
        typing
    }

    /// The picked view's number on `sheet`, typed: taken when the typing ends (Enter, or a
    /// click elsewhere), and refused with a message if another view on the sheet has it. Esc
    /// puts it back.
    fn view_number_row(
        &mut self,
        ui: &mut egui::Ui,
        sheet: &Sheet,
        index: usize,
        view: &mut PlacedView,
    ) {
        // What is typed so far is this viewport's alone: not the next one picked, nor the
        // one at the same place on another sheet.
        let id = match view.port {
            Some(port) => ui.id().with(("view_number", port)),
            None => ui.id().with(("view_number", view.id, index)),
        };
        // (With the frame it was typed in: one left over from a field that lost its focus
        // unseen, the sheet or the pick having changed, is gone.)
        let frame = ui.ctx().cumulative_frame_nr();
        let typing: Option<(u64, String)> = ui.data(|d| d.get_temp(id));
        let typing = typing.filter(|(at, _)| frame.saturating_sub(*at) <= 1);
        let mut text = typing.map_or_else(|| view.number.clone(), |(_, text)| text);
        let mut response = None;
        theme::row(ui, "Number", |ui| {
            let field = egui::TextEdit::singleline(&mut text)
                .char_limit(drift_core::sheets::VIEW_NUMBER_LENGTH)
                .desired_width(60.0);
            response = Some(theme::row_field(ui, field).on_hover_text(
                "Its number on this sheet: in its title, and in the section and elevation \
                 marks that point at it. It stays when views are added, removed or put in \
                 another order",
            ));
        });
        let Some(response) = response else {
            return;
        };
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, "View number")
        });
        if response.has_focus() {
            ui.data_mut(|d| d.insert_temp(id, (frame, text)));
            return;
        }
        ui.data_mut(|d| d.remove::<(u64, String)>(id));
        // (Esc leaves the field too: with the number as it was.)
        let abandoned = ui.input(|i| i.key_pressed(egui::Key::Escape));
        if !response.lost_focus() || abandoned || text.trim() == view.number {
            return;
        }
        match sheet.checked_view_number(index, &text) {
            Ok(number) => view.number = number,
            // (Emptied: as it was.)
            Err(drift_core::ViewNumberError::Blank) => {}
            Err(e) => {
                let now = ui.input(|i| i.time);
                let why = crate::app::sheet_fields::view_number_refusal(e, &text);
                self.set_status(why, true, now);
            }
        }
    }

    /// Which view a placement on `sheet` shows, as a menu of the model's views (the ones
    /// already on the sheet say so; past a handful, a search): another chosen (it comes back
    /// in `swap`) takes this one's place on the sheet, where it is, with its title and border
    /// as they are.
    fn placed_view_row(
        &self,
        ui: &mut egui::Ui,
        sheet: &Sheet,
        placed: &PlacedView,
        swap: &mut Option<ViewId>,
    ) {
        let doc = &self.drawing.editor.doc;
        let shows = placed.id;
        let views: Vec<(ViewId, String, String)> = doc
            .views()
            .map(|(id, v)| {
                let scale = if id == shows { placed.scale } else { v.scale };
                let scale = scale_label(scale, self.imperial());
                let here = sheet.viewports.iter().any(|p| p.view == id);
                let label = if here && id != shows {
                    format!("{} \u{b7} {scale} \u{b7} on this sheet", v.title())
                } else {
                    format!("{} \u{b7} {scale}", v.title())
                };
                (id, v.title().to_lowercase(), label)
            })
            .collect();
        if views.len() < 2 {
            return;
        }
        let now = doc.view(shows).map_or("", |v| v.title());
        theme::row(ui, "Shows", |ui| {
            let id = ui.id().with("placed_view_shows");
            let search_id = id.with("search");
            egui::ComboBox::from_id_salt(id)
                .icon(crate::theme::combo_icon)
                .selected_text(now)
                .width(ui.available_width())
                .height(420.0)
                // (Typing in the search keeps it open; choosing a view closes it.)
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .show_ui(ui, |ui| {
                    ui.set_min_width(200.0);
                    let mut search: String = ui
                        .data(|d| d.get_temp::<String>(search_id))
                        .unwrap_or_default();
                    if views.len() > 8 {
                        crate::theme::field(
                            ui,
                            egui::TextEdit::singleline(&mut search)
                                .hint_text("Find a view")
                                .desired_width(ui.available_width()),
                        );
                        ui.separator();
                    }
                    let needle = search.trim().to_lowercase();
                    for (id, name, label) in &views {
                        if !needle.is_empty() && !name.contains(&needle) {
                            continue;
                        }
                        if ui.selectable_label(*id == shows, label).clicked() {
                            if *id != shows {
                                *swap = Some(*id);
                            }
                            search.clear();
                            ui.close();
                        }
                    }
                    ui.data_mut(|d| d.insert_temp(search_id, search));
                })
                .response
                .on_hover_text(
                    "Show another view here: same place on the sheet, same title and border \
                     settings",
                );
        });
    }

    /// The layers a view draws (all but `hidden`), as one row: a summary ("All layers", "3 of 12 layers") that
    /// opens a checklist, with All and None and, past a handful, a search. A layer hidden or
    /// not printed in the model is off in every view, and can't be ticked here.
    /// `by`: the view template that sets them, which greys the row.
    pub(crate) fn view_layers_row(
        &mut self,
        ui: &mut egui::Ui,
        hidden: &mut std::collections::BTreeSet<drift_core::LayerId>,
        by: Option<&str>,
    ) {
        let layers: Vec<(drift_core::LayerId, String, bool)> = self
            .drawing
            .editor
            .doc
            .layers()
            .map(|(id, l)| (id, l.name.clone(), l.visible && l.printable))
            .collect();
        let drawn = layers.iter().filter(|(_, _, d)| *d).count();
        let shown = layers
            .iter()
            .filter(|(id, _, d)| *d && !hidden.contains(id))
            .count();
        // (A layer hidden or not printed in the Layers panel is off in every view: the
        // summary is what this view leaves out.)
        let summary = if shown == layers.len() {
            "All layers".to_owned()
        } else if shown == drawn && shown > 0 {
            "All visible layers".to_owned()
        } else if shown == 0 {
            "No layers".to_owned()
        } else {
            format!("{shown} of {drawn} layers")
        };
        theme::row(ui, "Layers", |ui| {
            let id = ui.id().with("view_layers");
            let search_id = id.with("search");
            if by.is_some() {
                ui.disable();
            }
            let menu = egui::ComboBox::from_id_salt(id)
                .icon(crate::theme::combo_icon)
                .selected_text(summary)
                .width(ui.available_width())
                .height(420.0)
                // (Ticking several in a row keeps it open.)
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .show_ui(ui, |ui| {
                    ui.set_min_width(200.0);
                    ui.horizontal(|ui| {
                        if ui.button("All").clicked() {
                            hidden.clear();
                        }
                        if ui.button("None").clicked() {
                            *hidden = layers.iter().map(|(id, ..)| *id).collect();
                        }
                    });
                    let mut search: String = ui
                        .data(|d| d.get_temp::<String>(search_id))
                        .unwrap_or_default();
                    if layers.len() > 8 {
                        crate::theme::field(
                            ui,
                            egui::TextEdit::singleline(&mut search)
                                .hint_text("Find a layer")
                                .desired_width(ui.available_width()),
                        );
                    }
                    let needle = search.to_lowercase();
                    ui.separator();
                    for (layer, name, drawn) in &layers {
                        if !needle.is_empty() && !name.to_lowercase().contains(&needle) {
                            continue;
                        }
                        let mut on = *drawn && !hidden.contains(layer);
                        let r = ui.add_enabled(
                            *drawn,
                            crate::theme::Checkbox::new(&mut on, name.as_str()),
                        );
                        let r = if *drawn {
                            r.on_hover_text("Draw this layer")
                        } else {
                            r.on_disabled_hover_text(
                                "Hidden or not printed in the model (Layers panel)",
                            )
                        };
                        if r.changed() {
                            if on {
                                hidden.remove(layer);
                            } else {
                                hidden.insert(*layer);
                            }
                        }
                    }
                    ui.data_mut(|d| d.insert_temp(search_id, search));
                });
            if let Some(name) = by {
                menu.response.on_disabled_hover_text(by_template(name));
            }
        });
    }

    /// Align the picked view with another: frame edges and middles, or lining the drawings
    /// up (same scale). True if it moved.
    fn align_row(&mut self, ui: &mut egui::Ui, views: &mut [PlacedView], picked: usize) -> bool {
        use crate::app::view_align::{AlignTo, align_view, same_drawing};
        let others: Vec<(usize, String)> = views
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != picked)
            .map(|(i, v)| (i, format!("{} {}", i + 1, v.title())))
            .collect();
        let mut with = self
            .drawing
            .view
            .align_with
            .filter(|w| others.iter().any(|(i, _)| i == w))
            .unwrap_or(others[0].0);
        theme::row(ui, "Align with", |ui| {
            let shown = others
                .iter()
                .find(|(i, _)| *i == with)
                .map_or(String::new(), |(_, n)| n.clone());
            egui::ComboBox::from_id_salt("align_with")
                .icon(crate::theme::combo_icon)
                .selected_text(shown)
                .width(ui.available_width())
                .show_ui(ui, |ui| {
                    for (i, n) in &others {
                        ui.selectable_value(&mut with, *i, n);
                    }
                });
        });
        self.drawing.view.align_with = Some(with);
        let same_scale = same_drawing(&views[picked], &views[with]);
        let mut how = None;
        ui.horizontal_wrapped(|ui| {
            for (a, label, hint) in AlignTo::FRAMES {
                if ui
                    .add(egui::Button::new(label).small())
                    .on_hover_text(hint)
                    .clicked()
                {
                    how = Some(a);
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            for (a, label, hint) in [
                (
                    AlignTo::DrawingsAcross,
                    "Drawings level",
                    "Side by side: the same height of the model at the same height on the \
                     paper (floors meet)",
                ),
                (
                    AlignTo::DrawingsDown,
                    "Drawings in line",
                    "One above the other: the same x of the model at the same x on the paper",
                ),
            ] {
                if ui
                    .add_enabled(same_scale, egui::Button::new(label).small())
                    .on_hover_text(hint)
                    .on_disabled_hover_text("Only drawings at the same scale and angle line up")
                    .clicked()
                {
                    how = Some(a);
                }
            }
        });
        how.is_some_and(|a| align_view(views, picked, with, a))
    }

    pub(crate) fn paper_to_preview(&self, rect: egui::Rect, p: DVec2) -> egui::Pos2 {
        let d = (p - self.drawing.view.preview.center) * f64::from(self.drawing.view.preview.zoom);
        rect.center() + egui::vec2(d.x as f32, -d.y as f32)
    }

    fn preview_to_paper(&self, rect: egui::Rect, pos: egui::Pos2) -> DVec2 {
        let v = pos - rect.center();
        self.drawing.view.preview.center
            + DVec2::new(f64::from(v.x), -f64::from(v.y))
                / f64::from(self.drawing.view.preview.zoom)
    }
}

impl crate::Drawing {
    /// What the sheet preview draws the model from: while a block is edited in place, the
    /// drawing as if editing had finished, made once while the preview shows (again only if a
    /// layer's switches change; the sheet and its views come from the drawing here, so they
    /// follow every change). Making it takes as long as finding the drawing's areas, so a
    /// change to the model made meanwhile shows when editing finishes or the preview is
    /// shown again. Otherwise the drawing itself.
    pub(crate) fn finished_for_preview(&mut self) -> &mut Editor {
        let ed = &mut self.editor;
        let Some(group) = ed
            .block_edit
            .map(|e| e.group)
            .filter(|_| ed.edit_group().is_some())
        else {
            self.finished_preview = None;
            return &mut self.editor;
        };
        let key = (
            group,
            ed.doc
                .layers()
                .map(|(id, l)| (id, l.visible, l.printable))
                .collect(),
        );
        if self.finished_preview.as_ref().map(|(k, _)| k) != Some(&key) {
            self.finished_preview = ed.finished_view().map(|view| (key, view));
            self.finished_previews_made += 1;
        }
        match &mut self.finished_preview {
            Some((_, view)) => {
                // (Its legends read the views as they are now, and what is theirs is asked of
                // it for notes too.)
                let now = self.editor.doc.views();
                let now = now.filter(|(id, v)| view.doc.view(*id) != Some(*v));
                let now: Vec<_> = now.map(|(id, v)| (id, v.clone())).collect();
                for (id, v) in now {
                    view.doc.insert_view(id, v);
                }
                // (And which views each sheet has, for a legend of them all.)
                let live = &self.editor.doc;
                let gone = view.doc.sheets().map(|(id, _)| id);
                let gone: Vec<_> = gone.filter(|id| live.sheet(*id).is_none()).collect();
                for id in gone {
                    view.doc.remove_sheet(id);
                }
                for (id, s) in live.sheets() {
                    let was = view.doc.sheet(id);
                    if was.is_none_or(|w| w.viewports != s.viewports || w.listed != s.listed) {
                        view.doc.insert_sheet(id, s.clone());
                    }
                }
                view.doc.follow_keynotes(&self.editor.doc);
                view.doc
                    .put_legend_words(self.editor.doc.all_legend_words().to_vec());
                view
            }
            None => &mut self.editor,
        }
    }
}

/// Whether two columns of ticks fit what is left of a row, `left` and `right` being each
/// column's longest label. A narrow pane lists them in one.
fn two_columns(ui: &egui::Ui, left: &str, right: &str) -> bool {
    // (A tick is its box, a gap and its words; 16 between the columns.)
    let font = egui::TextStyle::Body.resolve(ui.style());
    let tick = |label: &str| {
        let words =
            ui.painter()
                .layout_no_wrap(label.to_owned(), font.clone(), egui::Color32::WHITE);
        14.0 + ui.spacing().icon_spacing + words.size().x
    };
    tick(left) + 16.0 + tick(right) <= ui.available_width()
}

/// Between the two ticks of a grid row: with one column, the second goes under the first.
fn next_cell(ui: &mut egui::Ui, two_columns: bool) {
    if !two_columns {
        ui.end_row();
    }
}

/// The Dimensions and Notes switches of a placed view, a row of the grid they are in. `by`: the
/// template that sets each, which greys it.
fn annotation_switches(
    ui: &mut egui::Ui,
    view: &mut PlacedView,
    by: [Option<&str>; 2],
    two_columns: bool,
) {
    let tip = "Dimensions and ordinates, in this view";
    set_tick(ui, &mut view.dimensions, "Dimensions", tip, by[0]);
    next_cell(ui, two_columns);
    let tip = "Notes and callouts, in this view";
    set_tick(ui, &mut view.notes, "Notes", tip, by[1]);
    ui.end_row();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn revisions_and_dates() {
        assert_eq!(next_revision(None), "A");
        assert_eq!(next_revision(Some("A")), "B");
        assert_eq!(next_revision(Some("Z")), "AA");
        assert_eq!(next_revision(Some("AZ")), "BA");
        assert_eq!(next_revision(Some("3")), "4");
        let t = today();
        assert_eq!(t.len(), 10);
        assert!(t.starts_with("20"));
        assert_eq!(&t[4..5], "-");
    }
}
