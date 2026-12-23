//! Symbols on a sheet's paper ([`SheetAnnotation::Symbol`]): what a north arrow, a scale bar
//! or a break line puts on the page, a symbol's outline on a map of the paper (for picking it
//! and showing it picked), and the grips that turn and size it. A block's page items are made
//! in `output.rs`, with the model's copies.

use drift_core::blocks::exact_rotor;
use drift_core::{
    Block, BlockId, BlockItem, Bounds, DVec2, Document, LineKind, LineType, PaperSymbol,
    PlacedView, Placement, PortId, Sheet, SheetAnnotation,
};
use drift_draft::page::{Pen, Prim};
use drift_draft::symbols;

use crate::overlay::ScreenMap;
use crate::sheet_lines::LineLayout;

/// A symbol to place: which one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SymbolPick {
    NorthArrow,
    ScaleBar,
    BreakLine,
    Block(BlockId),
}

impl SymbolPick {
    pub fn label(self) -> &'static str {
        match self {
            SymbolPick::NorthArrow => "North arrow",
            SymbolPick::ScaleBar => "Scale bar",
            SymbolPick::BreakLine => "Break line",
            SymbolPick::Block(_) => "Block",
        }
    }
}

/// A new north arrow's size, a new scale bar's longest length, and the larger side a block
/// too big for the paper is put in at (paper mm).
const NEW_ARROW: f64 = 15.0;
const NEW_BAR: f64 = 60.0;
const NEW_BLOCK: f64 = 20.0;
/// A symbol isn't dragged smaller than this (paper mm).
const LEAST: f64 = 0.5;

/// A new symbol of kind `pick` on `sheet` (`port`: the viewport a scale bar reads; a break
/// line's `length`). `None` for a block that is gone or has nothing to print.
pub fn new_symbol(
    doc: &Document,
    sheet: &Sheet,
    pick: SymbolPick,
    port: PortId,
    length: f64,
) -> Option<PaperSymbol> {
    Some(match pick {
        SymbolPick::NorthArrow => PaperSymbol::NorthArrow { size: NEW_ARROW },
        SymbolPick::ScaleBar => PaperSymbol::ScaleBar {
            port,
            length: NEW_BAR,
        },
        SymbolPick::BreakLine => PaperSymbol::BreakLine { length },
        SymbolPick::Block(block) => {
            let side = block_side(doc, block)?;
            let room = drift_draft::sheet::drawing_area(sheet).size().min_element() / 2.0;
            PaperSymbol::Block {
                block,
                scale: if side <= room { 1.0 } else { NEW_BLOCK / side },
            }
        }
    })
}

/// The curves of a block that print as a symbol, or bound a fill that does.
fn printed(block: &Block) -> impl Iterator<Item = &BlockItem> {
    let shown = |it: &&BlockItem| !it.hidden && it.style != LineKind::Construction;
    block.items.iter().filter(shown)
}

/// The box round what prints of a block, in its own coordinates (`None` for one with nothing
/// to print).
fn block_bounds(block: &Block) -> Option<Bounds> {
    let b: Bounds = printed(block).map(|it| it.shape.bounds()).collect();
    (!b.is_empty() && b.size().max_element() > 0.0).then_some(b)
}

/// The larger side of what prints of a block (mm).
pub fn block_side(doc: &Document, block: BlockId) -> Option<f64> {
    Some(block_bounds(doc.block(block)?)?.size().max_element())
}

/// The view a scale bar put at `at` on `sheet` reads: the one under it, else the nearest, as
/// its viewport's index and how it is placed.
pub fn bar_view(doc: &Document, sheet: &Sheet, at: DVec2) -> Option<(usize, PlacedView)> {
    drift_edit::sheet_leaders::port_at(doc, sheet, at).or_else(|| {
        let away = |v: &PlacedView| {
            let b = v.frame.bounds();
            at.distance(at.clamp(b.min, b.max))
        };
        sheet
            .viewports
            .iter()
            .enumerate()
            .filter_map(|(i, p)| Some((i, PlacedView::new(p.view, doc.view(p.view)?, p))))
            .min_by(|a, b| away(&a.1).total_cmp(&away(&b.1)))
    })
}

/// The scale (1 : n) of the view a symbol reads: 1 for one that reads none.
pub fn view_scale(doc: &Document, sheet: &Sheet, what: &PaperSymbol) -> f64 {
    match what {
        PaperSymbol::ScaleBar { port, .. } => doc.port_view(sheet, *port).map_or(1.0, |v| v.scale),
        _ => 1.0,
    }
}

/// What a symbol other than a block puts on the page, in paper mm; `scale` is that of the
/// view it reads.
pub fn prims(
    doc: &Document,
    what: &PaperSymbol,
    at: DVec2,
    angle: f64,
    scale: f64,
) -> Vec<(Pen, Prim)> {
    match *what {
        PaperSymbol::NorthArrow { size } => symbols::north_arrow(at, angle, size),
        PaperSymbol::ScaleBar { length, .. } => {
            let text = doc.draft_style().text_height;
            symbols::scale_bar(at, angle, length, scale, &doc.units(), text)
        }
        PaperSymbol::BreakLine { length } => symbols::break_line(at, angle, length),
        PaperSymbol::Block { .. } => Vec::new(),
    }
}

/// The box a symbol fills, before it is turned: about where it is put.
fn extent(doc: &Document, what: &PaperSymbol, scale: f64) -> Bounds {
    let of = |min: DVec2, max: DVec2| Bounds { min, max };
    match *what {
        PaperSymbol::NorthArrow { size } => of(DVec2::splat(-size / 2.0), DVec2::splat(size / 2.0)),
        PaperSymbol::ScaleBar { length, .. } => {
            let text = doc.draft_style().text_height;
            let long = symbols::bar_steps(length, scale, &doc.units()).length(scale);
            // (Its boxes, and its marks over them.)
            of(DVec2::ZERO, DVec2::new(long, 2.5 + text))
        }
        PaperSymbol::BreakLine { length } => of(DVec2::ZERO, DVec2::new(length, 0.0)),
        PaperSymbol::Block { block, scale } => match doc.block(block).and_then(block_bounds) {
            Some(b) => of(b.min * scale, b.max * scale),
            None => of(DVec2::ZERO, DVec2::ZERO),
        },
    }
}

/// A symbol laid out on a map of the paper: what is drawn of it as strokes. An arrow and a
/// bar are picked anywhere in the box round them; a break line and a block by their lines, so
/// what is seen through a big block can still be picked.
pub fn layout(
    paper: &ScreenMap,
    doc: &Document,
    what: &PaperSymbol,
    at: DVec2,
    angle: f64,
    scale: f64,
) -> LineLayout {
    let to_screen =
        |points: Vec<DVec2>| -> Vec<_> { points.into_iter().map(|p| paper.to_screen(p)).collect() };
    let strokes = match *what {
        PaperSymbol::Block { block, scale } => {
            let place = Placement {
                at,
                angle,
                scale,
                mirror: false,
            };
            let tolerance = 0.5 / paper.camera.scale.max(1e-9);
            let all: Vec<&BlockItem> = doc.block(block).into_iter().flat_map(printed).collect();
            let stroked =
                |it: &&BlockItem| it.appearance.line_type.is_none_or(LineType::is_stroked);
            // (One of fills alone, its outlines without a stroke, is held by those outlines.)
            let bare = !all.iter().any(stroked);
            all.into_iter()
                .filter(|it| bare || stroked(it))
                .map(|it| to_screen(place.shape(&it.shape).flatten(tolerance)))
                .collect()
        }
        _ => prims(doc, what, at, angle, scale)
            .into_iter()
            .filter_map(|(_, p)| match p {
                Prim::Polyline { mut points, closed } => {
                    if closed {
                        points.extend(points.first().copied());
                    }
                    Some(to_screen(points))
                }
                _ => None,
            })
            .collect(),
    };
    let boxed = matches!(
        what,
        PaperSymbol::NorthArrow { .. } | PaperSymbol::ScaleBar { .. }
    );
    let outline = if boxed {
        let b = extent(doc, what, scale);
        let r = exact_rotor(angle);
        let corners = [
            b.min,
            DVec2::new(b.max.x, b.min.y),
            b.max,
            DVec2::new(b.min.x, b.max.y),
            b.min,
        ];
        to_screen(corners.map(|p| at + r.rotate(p)).to_vec())
    } else {
        Vec::new()
    };
    LineLayout {
        outline,
        heads: strokes,
        filled: boxed,
        tag: Vec::new(),
    }
}

/// Where a symbol's grip pulls from, before it is turned: the arrow's top, the bar's or the
/// break line's far end, or the corner of a block farthest from its base point.
fn pull(doc: &Document, what: &PaperSymbol, scale: f64) -> Option<DVec2> {
    let b = extent(doc, what, scale);
    let at = match what {
        PaperSymbol::NorthArrow { .. } => DVec2::new(0.0, b.max.y),
        PaperSymbol::ScaleBar { .. } | PaperSymbol::BreakLine { .. } => DVec2::new(b.max.x, 0.0),
        PaperSymbol::Block { .. } => [
            b.min,
            b.max,
            DVec2::new(b.max.x, b.min.y),
            DVec2::new(b.min.x, b.max.y),
        ]
        .into_iter()
        .max_by(|p, q| p.length_squared().total_cmp(&q.length_squared()))?,
    };
    (at.length() > 1e-9).then_some(at)
}

/// The points symbol `a` of `sheet` is turned and sized by (none for anything else). A break
/// line has its two ends, the rest one.
pub fn grips(doc: &Document, sheet: &Sheet, a: &SheetAnnotation) -> Vec<DVec2> {
    let SheetAnnotation::Symbol { what, at, angle } = a else {
        return Vec::new();
    };
    let end =
        pull(doc, what, view_scale(doc, sheet, what)).map(|p| *at + exact_rotor(*angle).rotate(p));
    match what {
        PaperSymbol::BreakLine { .. } => std::iter::once(*at).chain(end).collect(),
        _ => end.into_iter().collect(),
    }
}

/// Symbol `a` with grip `grip` (as [`grips`] numbers them) dragged to `to`: turned and sized
/// about where it is put, a break line about its other end. `steps`: its angle is held to
/// 45° steps. `None` where that leaves nothing of it.
pub fn with_grip(
    doc: &Document,
    sheet: &Sheet,
    a: &SheetAnnotation,
    grip: usize,
    to: DVec2,
    steps: bool,
) -> Option<SheetAnnotation> {
    let SheetAnnotation::Symbol { what, at, angle } = a else {
        return None;
    };
    let from = pull(doc, what, view_scale(doc, sheet, what))?;
    // (A break line's start dragged: its end stays, and the line runs back to it.)
    let backwards = matches!(what, PaperSymbol::BreakLine { .. }) && grip == 0;
    let end = *at + exact_rotor(*angle).rotate(from);
    let d = if backwards { end - to } else { to - *at };
    let long = d.length();
    if long < LEAST {
        return None;
    }
    let mut turn = (d.to_angle() - from.to_angle()).to_degrees();
    if steps {
        turn = (turn / 45.0).round() * 45.0;
    }
    let angle = (turn + 180.0).rem_euclid(360.0) - 180.0;
    let what = match *what {
        PaperSymbol::NorthArrow { .. } => PaperSymbol::NorthArrow { size: long * 2.0 },
        PaperSymbol::ScaleBar { port, .. } => PaperSymbol::ScaleBar { port, length: long },
        PaperSymbol::BreakLine { .. } => PaperSymbol::BreakLine { length: long },
        PaperSymbol::Block { block, scale } => PaperSymbol::Block {
            block,
            scale: scale * long / from.length(),
        },
    };
    let at = if backwards {
        end - exact_rotor(angle).rotate(DVec2::X * long)
    } else {
        *at
    };
    Some(SheetAnnotation::Symbol { what, at, angle })
}
