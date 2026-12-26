//! Lining views up on a sheet: smart guides while a view is dragged (its frame's edges and
//! middle to other frames' and to the drawing area's, and the spots that even the gaps
//! between frames), drawings at the same scale lining up (so the floors of side-by-side
//! elevations meet), and align commands. A sheet note's text, dragged, lines up the same way.

use drift_core::{Bounds, DVec2, PlacedView, Sheet};
use drift_edit::distribute::{Axis, Spacing};

use crate::commands::Even;

use super::sheets_ui::{ViewGrip, dragged_view};

/// What a view or a sheet note being dragged snapped to, on the paper: a line, or the spot
/// that evens two gaps.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct AlignGuide {
    /// Up the page (x is fixed), or across it. For even gaps: they are side by side (the
    /// box moved along x), or one above the other.
    pub vertical: bool,
    /// Where on the paper (mm). For even gaps: where across them their marks are drawn.
    pub at: f64,
    /// The drawings line up here (rather than frames' edges).
    pub drawings: bool,
    /// The two gaps made equal: each one's ends along the axis moved on (mm).
    pub gaps: Option<[(f64, f64); 2]>,
}

impl AlignGuide {
    /// The marks of two gaps made equal, on the paper: each from one end of its gap to the
    /// other. `None` for a line.
    pub(crate) fn gap_marks(&self) -> Option<[(DVec2, DVec2); 2]> {
        let end = |t: f64| {
            if self.vertical {
                DVec2::new(t, self.at)
            } else {
                DVec2::new(self.at, t)
            }
        };
        self.gaps
            .map(|gaps| gaps.map(|(from, to)| (end(from), end(to))))
    }
}

/// How to align a view with another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AlignTo {
    Left,
    Centre,
    Right,
    Top,
    Middle,
    Bottom,
    /// The drawings level with each other (the same height of the model at the same height
    /// on the paper): side by side.
    DrawingsAcross,
    /// The drawings one above the other, the same x of the model at the same x.
    DrawingsDown,
}

impl AlignTo {
    pub const FRAMES: [(AlignTo, &'static str, &'static str); 6] = [
        (AlignTo::Left, "Left", "Left edges in line"),
        (
            AlignTo::Centre,
            "Center",
            "Middles in line, one above the other",
        ),
        (AlignTo::Right, "Right", "Right edges in line"),
        (AlignTo::Top, "Top", "Top edges level"),
        (AlignTo::Middle, "Middle", "Middles level, side by side"),
        (AlignTo::Bottom, "Bottom", "Bottom edges level"),
    ];
}

/// Where a view's drawing sits on the paper: the paper point of the model's origin.
fn offset(v: &PlacedView) -> DVec2 {
    v.frame.at - v.paper_way(v.center) / v.scale
}

pub(crate) fn same_scale(a: &PlacedView, b: &PlacedView) -> bool {
    (a.scale - b.scale).abs() <= 1e-9 * a.scale.max(1.0)
}

/// Whether one part of the model is as big in both and lies the same way, so that their drawings can
/// line up.
pub(crate) fn same_drawing(a: &PlacedView, b: &PlacedView) -> bool {
    same_scale(a, b) && a.turn == b.turn
}

/// The nearest thing to snap to on one axis, so far: how far to go, and what to show.
struct Nearest {
    tol: f64,
    best: Option<(f64, AlignGuide)>,
}

impl Nearest {
    /// Drawings lining up count as twice as near as frame lines: they're what matters most
    /// between views at one scale (frames line up with the align buttons too).
    fn reach(shift: f64, g: &AlignGuide) -> f64 {
        shift.abs() * if g.drawings { 0.5 } else { 1.0 }
    }

    /// Offer going `shift` to `guide`: taken if within reach and nearer than the best so far
    /// (of two as near, the one offered first stays).
    fn consider(&mut self, shift: f64, guide: AlignGuide) {
        let nearer = self
            .best
            .is_none_or(|(s, g)| Self::reach(shift, &guide) < Self::reach(s, &g));
        if shift.abs() <= self.tol && nearer {
            self.best = Some((shift, guide));
        }
    }
}

/// A box's lower edge, middle and upper edge on axis `k`.
fn side(b: Bounds, k: usize) -> [f64; 3] {
    [b.min[k], b.center()[k], b.max[k]]
}

/// Offer each of `lines` (on axis `k`) the edges and middles of `targets` and of `area`.
fn offer_lines(near: &mut Nearest, k: usize, lines: &[f64], targets: &[Bounds], area: Bounds) {
    for m in lines {
        for t in std::iter::once(&area)
            .chain(targets)
            .flat_map(|b| side(*b, k))
        {
            near.consider(
                t - m,
                AlignGuide {
                    vertical: k == 0,
                    at: t,
                    drawings: false,
                    gaps: None,
                },
            );
        }
    }
}

/// Offer `moving` the spots on axis `k` that even two gaps: midway between its nearest
/// neighbours either side, and as far from its nearest neighbour as that one is from the
/// next one on. Neighbours are the `targets` beside it on that axis (level with it, for
/// gaps side by side).
fn offer_gaps(near: &mut Nearest, k: usize, moving: Bounds, targets: &[Bounds]) {
    let j = 1 - k;
    let level = |a: &Bounds, b: &Bounds| a.min[j] < b.max[j] && b.min[j] < a.max[j];
    let tol = near.tol;
    // Those before it and after it on the axis (it may reach into one by as much as it
    // would snap), nearest first.
    let mut before: Vec<&Bounds> = targets
        .iter()
        .filter(|t| level(t, &moving) && t.max[k] <= moving.min[k] + tol)
        .collect();
    before.sort_by(|a, b| b.max[k].total_cmp(&a.max[k]));
    let mut after: Vec<&Bounds> = targets
        .iter()
        .filter(|t| level(t, &moving) && t.min[k] >= moving.max[k] - tol)
        .collect();
    after.sort_by(|a, b| a.min[k].total_cmp(&b.min[k]));
    // Where across the gaps their marks go: the middle of the moving box.
    let guide = |gaps| AlignGuide {
        vertical: k == 0,
        at: moving.center()[j],
        drawings: false,
        gaps: Some(gaps),
    };
    let size = moving.size()[k];
    if let (Some(a), Some(b)) = (before.first(), after.first()) {
        let gap = (b.min[k] - a.max[k] - size) * 0.5;
        if gap > 0.0 {
            let min = a.max[k] + gap;
            near.consider(
                min - moving.min[k],
                guide([(a.max[k], min), (min + size, b.min[k])]),
            );
        }
    }
    // The next one on in the row: level with the nearest (they are a row, not a stagger),
    // and clear of it (a gap, not an overlap).
    let next_on = |row: &[&Bounds], clear: &dyn Fn(&Bounds, &Bounds) -> bool| {
        let (&a, rest) = row.split_first()?;
        let b = rest.iter().copied().find(|b| level(a, b) && clear(a, b))?;
        Some((*a, *b))
    };
    if let Some((a, b)) = next_on(&before, &|a, b| a.min[k] > b.max[k]) {
        let gap = a.min[k] - b.max[k];
        let min = a.max[k] + gap;
        near.consider(
            min - moving.min[k],
            guide([(b.max[k], a.min[k]), (a.max[k], min)]),
        );
    }
    if let Some((a, b)) = next_on(&after, &|a, b| b.min[k] > a.max[k]) {
        let gap = b.min[k] - a.max[k];
        let max = a.min[k] - gap;
        near.consider(
            max - moving.max[k],
            guide([(max, a.min[k]), (a.max[k], b.min[k])]),
        );
    }
}

/// Snap moving `lines` to a master's `guides`.
fn offer_guides(near: &mut Nearest, k: usize, lines: &[f64], guides: impl Iterator<Item = f64>) {
    for at in guides {
        for line in lines {
            near.consider(
                at - line,
                AlignGuide {
                    vertical: k == 0,
                    at,
                    drawings: false,
                    gaps: None,
                },
            );
        }
    }
}

/// Snap a box being moved on the paper (a sheet note's text): whichever of its edges and
/// middle comes within `tol` of one of `targets`' or of `area`'s goes to it, and so does the
/// box to a spot that evens two gaps (see [`offer_gaps`]). Returns how far it goes, and what
/// it snapped to.
pub(crate) fn snap_box(
    moving: Bounds,
    targets: &[Bounds],
    area: Bounds,
    lines: &drift_core::Guides,
    tol: f64,
) -> (DVec2, Vec<AlignGuide>) {
    let mut shift = DVec2::ZERO;
    let mut guides = Vec::new();
    for k in 0..2 {
        let mut near = Nearest { tol, best: None };
        offer_guides(
            &mut near,
            k,
            &side(moving, k),
            lines.along(k).iter().copied(),
        );
        offer_lines(&mut near, k, &side(moving, k), targets, area);
        offer_gaps(&mut near, k, moving, targets);
        if let Some((by, guide)) = near.best {
            shift[k] = by;
            guides.push(guide);
        }
    }
    (shift, guides)
}

/// Snap a drag of view `index` of `views` (on `sheet`; as it `was`) by `paper` mm: whichever
/// of its frame's edges and middle (or, panning, its drawing) comes within `tol` of another
/// view's, or of the drawing area's, goes to it; moved, it also goes to a spot that evens two
/// gaps between frames (see [`offer_gaps`]). `traced` are the views of a sheet traced under
/// this one: its drawings and frame lines count as the other views' do, so a view lands
/// where its counterpart sits on that sheet (gaps are evened between this sheet's views
/// alone). Returns the drag snapped, and what it snapped to.
#[allow(clippy::too_many_arguments)]
pub(crate) fn snap_drag(
    sheet: &Sheet,
    views: &[PlacedView],
    traced: &[PlacedView],
    guide_lines: &drift_core::Guides,
    index: usize,
    was: &PlacedView,
    grip: ViewGrip,
    paper: DVec2,
    tol: f64,
) -> (DVec2, Vec<AlignGuide>) {
    let moved = dragged_view(was, grip, paper);
    let frame = moved.frame.bounds();
    let mine = offset(&moved);
    let area = drift_draft::sheet::drawing_area(sheet);
    let others: Vec<&PlacedView> = views
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != index)
        .map(|(_, v)| v)
        .collect();
    // This sheet's frames, and with them the traced sheet's.
    let frames: Vec<Bounds> = others.iter().map(|o| o.frame.bounds()).collect();
    let lined: Vec<Bounds> = frames
        .iter()
        .copied()
        .chain(traced.iter().map(|t| t.frame.bounds()))
        .collect();
    let mut paper = paper;
    let mut guides = Vec::new();
    for k in 0..2 {
        // What moves on this axis: frame lines, and the drawing.
        let mut lines: Vec<f64> = Vec::new();
        let mut drawing = false;
        match grip {
            ViewGrip::Move => {
                lines.extend(side(frame, k));
                drawing = true;
            }
            ViewGrip::Pan => drawing = true,
            ViewGrip::Resize(dx, dy) => {
                let d = if k == 0 { dx } else { dy };
                match d {
                    -1 => lines.push(frame.min[k]),
                    1 => lines.push(frame.max[k]),
                    _ => {}
                }
            }
            ViewGrip::Fixed => {}
        }
        // What it can go to: other drawings at its scale; other frames and the drawing
        // area; a spot that evens the gaps between frames.
        let mut near = Nearest { tol, best: None };
        // Drawings first: where a frame and a drawing would line up alike, the drawing's
        // guide is the one shown.
        if drawing {
            for o in others
                .iter()
                .copied()
                .chain(traced)
                .filter(|o| same_drawing(o, &moved))
            {
                let theirs = offset(o);
                near.consider(
                    theirs[k] - mine[k],
                    AlignGuide {
                        vertical: k == 0,
                        // Through the other view's middle: the model is the same there.
                        at: o.frame.at[k],
                        drawings: true,
                        gaps: None,
                    },
                );
            }
        }
        // (Before the frames, so that it is a guide of two alike. Not one outside the drawing area:
        // a view is kept inside it after.)
        let inside = area.min[k]..=area.max[k];
        let on = guide_lines.along(k).iter().copied();
        offer_guides(&mut near, k, &lines, on.filter(|g| inside.contains(g)));
        offer_lines(&mut near, k, &lines, &lined, area);
        if grip == ViewGrip::Move {
            offer_gaps(&mut near, k, frame, &frames);
        }
        if let Some((shift, guide)) = near.best {
            paper[k] += shift;
            guides.push(guide);
        }
    }
    (paper, guides)
}

/// How far a box at `mine` goes to line up with one at `theirs`: an edge or the middle, on
/// one axis. `None` for lining drawings up, which boxes alone can't say.
fn box_shift(theirs: Bounds, mine: Bounds, how: AlignTo) -> Option<DVec2> {
    Some(match how {
        AlignTo::Left => DVec2::new(theirs.min.x - mine.min.x, 0.0),
        AlignTo::Centre => DVec2::new(theirs.center().x - mine.center().x, 0.0),
        AlignTo::Right => DVec2::new(theirs.max.x - mine.max.x, 0.0),
        AlignTo::Top => DVec2::new(0.0, theirs.max.y - mine.max.y),
        AlignTo::Middle => DVec2::new(0.0, theirs.center().y - mine.center().y),
        AlignTo::Bottom => DVec2::new(0.0, theirs.min.y - mine.min.y),
        AlignTo::DrawingsAcross | AlignTo::DrawingsDown => return None,
    })
}

/// How far each of `boxes` (on the paper) goes to line up with the one at `anchor`, which
/// stays: edges or middles, as [`AlignTo::FRAMES`] has them. (Lining drawings up is between
/// two views: nothing moves for it here.)
pub(crate) fn align_boxes(boxes: &[Bounds], anchor: usize, how: AlignTo) -> Vec<DVec2> {
    let Some(theirs) = boxes.get(anchor) else {
        return vec![DVec2::ZERO; boxes.len()];
    };
    boxes
        .iter()
        .enumerate()
        .map(|(i, mine)| {
            if i == anchor {
                DVec2::ZERO
            } else {
                box_shift(*theirs, *mine, how).unwrap_or(DVec2::ZERO)
            }
        })
        .collect()
}

/// How far each of `boxes` (on the paper) goes to be spaced evenly along `axis`, the two
/// outermost staying: by their middles, or with equal gaps between them, as the model's
/// Distribute has it. All zero if they are even already; why not, if equal gaps would make
/// them pass each other.
pub(crate) fn distribute_boxes(
    boxes: &[Bounds],
    axis: Axis,
    even: Even,
) -> Result<Vec<DVec2>, String> {
    let spacing = match even {
        Even::Centers => Spacing::Centers,
        Even::Gaps => Spacing::Gaps,
    };
    drift_edit::distribute::spaced_boxes(boxes, axis, spacing)
}

/// Align view `index` of `views` with view `other`: its frame moves, and its drawing with it.
/// False if it can't (drawings at different scales).
pub(crate) fn align_view(
    views: &mut [PlacedView],
    index: usize,
    other: usize,
    how: AlignTo,
) -> bool {
    if index == other || index >= views.len() || other >= views.len() {
        return false;
    }
    let (target, view) = (&views[other], &views[index]);
    let shift = match box_shift(target.frame.bounds(), view.frame.bounds(), how) {
        Some(shift) => shift,
        None => {
            if !same_drawing(view, target) {
                return false;
            }
            let d = offset(target) - offset(view);
            if how == AlignTo::DrawingsAcross {
                DVec2::new(0.0, d.y)
            } else {
                DVec2::new(d.x, 0.0)
            }
        }
    };
    views[index].frame.at += shift;
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use drift_core::Guides;

    fn v(x: f64, y: f64) -> DVec2 {
        DVec2::new(x, y)
    }

    fn placed(scale: f64, center: DVec2, at: DVec2, size: DVec2) -> PlacedView {
        PlacedView {
            id: drift_core::ViewId(1),
            name: String::new(),
            scale,
            center,
            turn: Default::default(),
            frame: drift_core::ViewFrame { at, size },
            dimensions: true,
            notes: true,
            construction: false,
            hidden_layers: Default::default(),
            layer_looks: Default::default(),
            hidden_things: Default::default(),
            thing_looks: Default::default(),
            fills: true,
            texts: true,
            opening_marks: false,
            title: false,
            border: false,
            port: None,
            number: String::new(),
            caption: Default::default(),
            referenced_on: Vec::new(),
            detail: None,
            own: false,
            colours: None,
            halftone: false,
            clear: false,
        }
    }

    /// Two views at 1 : 24 (two elevations), side by side and not quite level.
    fn two_elevations() -> (Sheet, Vec<PlacedView>) {
        let a = placed(24.0, v(0.0, 1000.0), v(150.0, 200.0), v(200.0, 120.0));
        let b = placed(24.0, v(5000.0, 1000.0), v(420.0, 203.0), v(150.0, 100.0));
        (Sheet::new("A-201"), vec![a, b])
    }

    #[test]
    fn dragging_snaps_to_edges_and_lines_drawings_up() {
        let (sheet, views) = two_elevations();
        let was = views[1].clone();
        let snap = |views: &[PlacedView], was: &PlacedView, grip, d| {
            snap_drag(&sheet, views, &[], &Guides::default(), 1, was, grip, d, 1.0)
        };
        // Moving view 2 down by 2.5: its drawing is then 0.5 off the first's: it snaps level.
        let (snapped, guides) = snap(&views, &was, ViewGrip::Move, v(0.0, -2.5));
        assert!((snapped.y + 3.0).abs() < 1e-9, "{snapped:?}");
        assert!(guides.iter().any(|g| g.drawings && !g.vertical));
        let moved = dragged_view(&was, ViewGrip::Move, snapped);
        assert!((offset(&moved).y - offset(&views[0]).y).abs() < 1e-9);
        // Its left edge near the first's right edge: it goes to it.
        let (snapped, guides) = snap(&views, &was, ViewGrip::Move, v(-94.6, 40.0));
        let left = 420.0 - 75.0 + snapped.x;
        assert!((left - 250.0).abs() < 1e-9, "{snapped:?}");
        assert!(
            guides
                .iter()
                .any(|g| g.vertical && (g.at - 250.0).abs() < 1e-9)
        );
        // Far from anything: as dragged.
        let (snapped, guides) = snap(&views, &was, ViewGrip::Move, v(13.3, 31.7));
        assert_eq!((snapped, guides.len()), (v(13.3, 31.7), 0));
        // Resizing: the edge being dragged snaps; the others don't move.
        let (snapped, _) = snap(&views, &was, ViewGrip::Resize(0, 1), v(0.0, 6.5));
        let top = 203.0 + 50.0 + snapped.y;
        assert!((top - 260.0).abs() < 1e-9, "the first view's top: {top}");
        // At another scale, drawings don't line up (frames still do).
        let mut other = views.clone();
        other[1].scale = 48.0;
        let was = other[1].clone();
        let (snapped, guides) = snap(&other, &was, ViewGrip::Move, v(0.0, -2.5));
        assert!(!guides.iter().any(|g| g.drawings));
        assert_eq!(snapped.y, -3.0, "the frames' middles still level");
    }

    /// Three frames 40 wide and 30 tall in a row, their tops level: the first two 20 apart.
    fn row_of_three(third: f64) -> (Sheet, Vec<PlacedView>) {
        let size = v(40.0, 30.0);
        let frame = |left: f64| placed(10.0, v(0.0, 0.0), v(left + 20.0, 200.0), size);
        // (At different scales, so drawings lining up are out of it.)
        let mut views = vec![frame(60.0), frame(120.0), frame(third)];
        views[1].scale = 20.0;
        views[2].scale = 50.0;
        (Sheet::new("A-101"), views)
    }

    #[test]
    fn snap_drag_offers_the_spot_that_evens_two_gaps() {
        // The third, 23.7 from the second: 20 from it is what the first two are apart.
        let (sheet, views) = row_of_three(183.7);
        let was = views[2].clone();
        let (snapped, guides) = snap_drag(
            &sheet,
            &views,
            &[],
            &Guides::default(),
            2,
            &was,
            ViewGrip::Move,
            v(-3.0, 0.0),
            1.0,
        );
        let left = 183.7 + snapped.x;
        assert!((left - 180.0).abs() < 1e-9, "{snapped:?}");
        let gaps = guides.iter().find_map(|g| g.gaps).expect("a gap guide");
        assert_eq!(gaps[0], (100.0, 120.0), "the gap it matches");
        assert!((gaps[1].0 - 160.0).abs() < 1e-9 && (gaps[1].1 - 180.0).abs() < 1e-9);
        assert!(guides.iter().any(|g| g.gaps.is_some() && g.vertical));
        // With the first two on a sheet traced under it, there are no gaps to even: gaps
        // are between this sheet's views.
        let (_, guides) = snap_drag(
            &sheet,
            &views[2..],
            &views[..2],
            &Guides::default(),
            0,
            &was,
            ViewGrip::Move,
            v(-3.0, 0.0),
            1.0,
        );
        assert!(guides.iter().all(|g| g.gaps.is_none()), "{guides:?}");
        // Between the other two (the second out of the way, the third at 200): midway
        // leaves 30 either side, and no edge or middle of theirs is near.
        let (sheet, mut views) = row_of_three(200.0);
        views.swap(1, 2);
        let was = views[2].clone();
        let (snapped, guides) = snap_drag(
            &sheet,
            &views,
            &[],
            &Guides::default(),
            2,
            &was,
            ViewGrip::Move,
            v(9.4, 0.0),
            1.0,
        );
        let left = 120.0 + snapped.x;
        assert!((left - 130.0).abs() < 1e-9, "{snapped:?}");
        let gaps = guides.iter().find_map(|g| g.gaps).expect("a gap guide");
        assert!((gaps[0].1 - gaps[0].0 - 30.0).abs() < 1e-9, "{gaps:?}");
        assert!((gaps[1].1 - gaps[1].0 - 30.0).abs() < 1e-9, "{gaps:?}");
        // Out of reach: as dragged. Not level with them: they aren't its neighbours.
        let (snapped, guides) = snap_drag(
            &sheet,
            &views,
            &[],
            &Guides::default(),
            2,
            &was,
            ViewGrip::Move,
            v(4.3, 0.0),
            1.0,
        );
        assert_eq!(
            (snapped.x, guides.iter().any(|g| g.gaps.is_some())),
            (4.3, false)
        );
        let (snapped, guides) = snap_drag(
            &sheet,
            &views,
            &[],
            &Guides::default(),
            2,
            &was,
            ViewGrip::Move,
            v(9.4, -63.3),
            1.0,
        );
        assert_eq!(snapped.x, 9.4, "{guides:?}");
        // Resizing evens nothing: only the edge dragged lines up.
        let (_, guides) = snap_drag(
            &sheet,
            &views,
            &[],
            &Guides::default(),
            2,
            &was,
            ViewGrip::Resize(1, 0),
            v(-10.6, 0.0),
            1.0,
        );
        assert!(!guides.iter().any(|g| g.gaps.is_some()));
    }

    #[test]
    fn a_row_is_continued_only_past_frames_level_with_each_other() {
        let area = boxed(v(0.0, 0.0), v(1000.0, 1000.0));
        // Two to the left, each level with the tall moving box but not with each other
        // (one high, one low): they aren't a row, so nothing is evened.
        let stagger = [
            boxed(v(203.0, 520.0), v(243.0, 560.0)),
            boxed(v(123.0, 403.0), v(163.0, 443.0)),
        ];
        let moving = boxed(v(283.7, 400.0), v(323.7, 600.0));
        let (by, guides) = snap_box(moving, &stagger, area, &Guides::default(), 1.0);
        assert_eq!(
            (by.x, guides.iter().any(|g| g.gaps.is_some())),
            (0.0, false)
        );
        // Two stacked in a column beside it, and a third further on, level with the
        // nearest: the row is the nearest and that third (40 apart).
        let column = [
            boxed(v(203.0, 520.0), v(243.0, 560.0)),
            boxed(v(201.0, 403.0), v(241.0, 443.0)),
            boxed(v(123.0, 517.0), v(163.0, 557.0)),
        ];
        let (by, guides) = snap_box(moving, &column, area, &Guides::default(), 1.0);
        assert!((by.x + 0.7).abs() < 1e-9, "{by:?}");
        let g = guides.iter().find(|g| g.gaps.is_some()).expect("a gap");
        assert_eq!(g.gaps.unwrap()[0], (163.0, 203.0));
        // Its marks run along the row (x), at the moving box's middle (y).
        let marks = g.gap_marks().unwrap();
        assert_eq!(marks[0], (v(163.0, 500.0), v(203.0, 500.0)));
        assert!((marks[1].0 - v(243.0, 500.0)).length() < 1e-9);
        assert!((marks[1].1 - v(283.0, 500.0)).length() < 1e-9);
        // One above the other: the marks run up the page, and a line has none.
        let above = AlignGuide {
            vertical: false,
            at: 50.0,
            drawings: false,
            gaps: Some([(10.0, 20.0), (60.0, 70.0)]),
        };
        assert_eq!(
            above.gap_marks().unwrap()[1],
            (v(50.0, 60.0), v(50.0, 70.0))
        );
        assert!(
            AlignGuide {
                gaps: None,
                ..above
            }
            .gap_marks()
            .is_none()
        );
    }

    #[test]
    fn snap_box_lines_a_box_up_with_others_and_the_area() {
        let area = boxed(v(10.0, 10.0), v(410.0, 287.0));
        let targets = [
            boxed(v(50.0, 200.0), v(90.0, 210.0)),
            boxed(v(150.0, 100.0), v(250.0, 180.0)),
        ];
        // Its left edge 0.6 from the first's, its top 0.4 under the second's bottom.
        let moving = boxed(v(50.6, 92.6), v(80.6, 99.6));
        let (by, guides) = snap_box(moving, &targets, area, &Guides::default(), 1.0);
        assert!((by - v(-0.6, 0.4)).length() < 1e-9, "{by:?}");
        assert!(guides.iter().any(|g| g.vertical && g.at == 50.0));
        assert!(guides.iter().any(|g| !g.vertical && g.at == 100.0));
        // The drawing area's edges count; far from everything, it stays.
        let (by, _) = snap_box(
            boxed(v(10.5, 30.0), v(30.5, 37.0)),
            &targets,
            area,
            &Guides::default(),
            1.0,
        );
        assert!((by.x + 0.5).abs() < 1e-9, "{by:?}");
        let (by, guides) = snap_box(
            boxed(v(300.3, 30.0), v(320.3, 37.0)),
            &targets,
            area,
            &Guides::default(),
            1.0,
        );
        assert_eq!((by, guides.len()), (DVec2::ZERO, 0));
    }

    #[test]
    fn a_traced_sheets_views_are_snapped_to_as_this_sheets_are() {
        let (sheet, views) = two_elevations();
        // Alone on its sheet, the second view; the first is on the sheet traced under it.
        let (alone, traced) = (&views[1..], &views[..1]);
        let was = alone[0].clone();
        let snap = |traced: &[PlacedView], grip, d| {
            snap_drag(
                &sheet,
                alone,
                traced,
                &Guides::default(),
                0,
                &was,
                grip,
                d,
                1.0,
            )
        };
        // Nearly on the traced view's middle (150, 200): it goes there, drawings level.
        let (snapped, guides) = snap(traced, ViewGrip::Move, v(-270.4, -2.5));
        let moved = dragged_view(&was, ViewGrip::Move, snapped);
        assert!((moved.frame.at.x - 150.0).abs() < 1e-9, "{snapped:?}");
        assert!((offset(&moved).y - offset(&traced[0]).y).abs() < 1e-9);
        assert_eq!(guides.len(), 2);
        // With nothing traced the same drag is as dragged across, and level with nothing.
        let (snapped, guides) = snap(&[], ViewGrip::Move, v(-270.4, -2.5));
        assert_eq!(
            (snapped.x, guides.iter().any(|g| g.drawings)),
            (-270.4, false)
        );
    }

    #[test]
    fn align_commands_move_frames_and_line_drawings_up() {
        let (_, mut views) = two_elevations();
        assert!(align_view(&mut views, 1, 0, AlignTo::Top));
        let top = |vs: &[PlacedView], i: usize| vs[i].frame.bounds().max.y;
        assert!((top(&views, 1) - top(&views, 0)).abs() < 1e-9);
        assert!(align_view(&mut views, 1, 0, AlignTo::DrawingsAcross));
        assert!((offset(&views[1]).y - offset(&views[0]).y).abs() < 1e-9);
        // Its x is untouched.
        assert_eq!(views[1].frame.at.x, 420.0);
        assert!(align_view(&mut views, 1, 0, AlignTo::Left));
        assert_eq!(views[1].frame.at.x, 50.0 + 75.0);
        // Nor can drawings that lie different ways, or at different scales.
        views[1].turn = drift_core::QuarterTurn::Left;
        assert!(!align_view(&mut views, 1, 0, AlignTo::DrawingsDown));
        views[0].turn = drift_core::QuarterTurn::Left;
        assert!(align_view(&mut views, 1, 0, AlignTo::DrawingsDown));
        let x = |v: &PlacedView| v.to_paper(DVec2::new(3.0, 4.0)).x;
        assert!((x(&views[0]) - x(&views[1])).abs() < 1e-9);
        views[1].scale = 48.0;
        assert!(!align_view(&mut views, 1, 0, AlignTo::DrawingsDown));
        assert!(
            !align_view(&mut views, 0, 0, AlignTo::Left),
            "not with itself"
        );
    }

    fn boxed(min: DVec2, max: DVec2) -> Bounds {
        Bounds { min, max }
    }

    #[test]
    fn align_boxes_puts_left_edges_on_the_anchors() {
        let boxes = [
            boxed(v(40.0, 100.0), v(90.0, 140.0)),
            boxed(v(20.0, 30.0), v(120.0, 80.0)),
            boxed(v(75.0, 200.0), v(80.0, 204.0)),
        ];
        let by = align_boxes(&boxes, 1, AlignTo::Left);
        assert_eq!(by, vec![v(-20.0, 0.0), v(0.0, 0.0), v(-55.0, 0.0)]);
        for (b, d) in boxes.iter().zip(&by) {
            assert_eq!(b.min.x + d.x, 20.0);
        }
        // Each of the others, by its own edge or middle; never across the other axis.
        let by = align_boxes(&boxes, 0, AlignTo::Right);
        assert_eq!(by, vec![v(0.0, 0.0), v(-30.0, 0.0), v(10.0, 0.0)]);
        let by = align_boxes(&boxes, 0, AlignTo::Centre);
        assert_eq!(by, vec![v(0.0, 0.0), v(-5.0, 0.0), v(-12.5, 0.0)]);
        let by = align_boxes(&boxes, 2, AlignTo::Top);
        assert_eq!(by, vec![v(0.0, 64.0), v(0.0, 124.0), v(0.0, 0.0)]);
        let by = align_boxes(&boxes, 2, AlignTo::Middle);
        assert_eq!(by, vec![v(0.0, 82.0), v(0.0, 147.0), v(0.0, 0.0)]);
        let by = align_boxes(&boxes, 2, AlignTo::Bottom);
        assert_eq!(by, vec![v(0.0, 100.0), v(0.0, 170.0), v(0.0, 0.0)]);
        // Drawings line up between two views, not between boxes; no anchor, nothing moves.
        let still = vec![DVec2::ZERO; 3];
        assert_eq!(align_boxes(&boxes, 0, AlignTo::DrawingsAcross), still);
        assert_eq!(align_boxes(&boxes, 7, AlignTo::Left), still);
    }

    #[test]
    fn distribute_boxes_evens_the_gaps() {
        // Widths 20, 40 and 10 between x = 0 and x = 130: 60 of room, so gaps of 30.
        let boxes = [
            boxed(v(0.0, 0.0), v(20.0, 10.0)),
            boxed(v(120.0, 50.0), v(130.0, 60.0)),
            boxed(v(25.0, 20.0), v(65.0, 30.0)),
        ];
        let by = distribute_boxes(&boxes, Axis::Horizontal, Even::Gaps).expect("room");
        assert_eq!(by, vec![v(0.0, 0.0), v(0.0, 0.0), v(25.0, 0.0)]);
        // By their middles: 10, 125 and 45, so the one between goes to 67.5.
        let by = distribute_boxes(&boxes, Axis::Horizontal, Even::Centers).expect("room");
        assert_eq!(by, vec![v(0.0, 0.0), v(0.0, 0.0), v(22.5, 0.0)]);
        // Down the page: heights 10 each from y = 60 down to y = 0, gaps of 15.
        let by = distribute_boxes(&boxes, Axis::Vertical, Even::Gaps).expect("room");
        assert_eq!(by, vec![v(0.0, 0.0), v(0.0, 0.0), v(0.0, 5.0)]);
        // Even already: nothing moves. Too few to have a gap between: nothing moves.
        let placed: Vec<Bounds> = boxes
            .iter()
            .zip(&by)
            .map(|(b, d)| boxed(b.min + *d, b.max + *d))
            .collect();
        let still = Ok(vec![DVec2::ZERO; 3]);
        assert_eq!(distribute_boxes(&placed, Axis::Vertical, Even::Gaps), still);
        assert_eq!(
            distribute_boxes(&boxes[..2], Axis::Horizontal, Even::Gaps),
            Ok(vec![DVec2::ZERO; 2])
        );
        // A wide one between two narrow ones that it reaches past: with equal gaps it would
        // pass them, and the reason is the model's Distribute's own.
        let crossing = [
            boxed(v(0.0, 0.0), v(10.0, 10.0)),
            boxed(v(-40.0, 0.0), v(60.0, 10.0)),
            boxed(v(20.0, 0.0), v(30.0, 10.0)),
        ];
        let why = distribute_boxes(&crossing, Axis::Horizontal, Even::Gaps).expect_err("passes");
        assert!(why.contains("would pass each other"), "{why}");
    }

    #[test]
    fn a_dragged_view_snaps_to_a_masters_guide() {
        let mut doc = drift_core::Document::new();
        let mut sheet = Sheet::new("Sheet 1");
        sheet.set_title_block(drift_core::TitleBlock::Iso);
        let mut master = drift_core::SheetMaster::of("Studio", &sheet);
        master.guides.x = vec![5.0, 101.0, 250.0, 9000.0];
        master.guides.y = vec![120.0];
        sheet.master = Some(doc.add_sheet_master(master).unwrap());
        let id = doc.add_sheet(sheet);
        let sheet = doc.sheet(id).unwrap();
        let guides = doc.guides_of(sheet).on(sheet.size());
        assert_eq!(guides.x, [5.0, 101.0, 250.0], "those on the paper");
        // A view 60 by 40 whose left edge is at 100, its bottom at 100.
        let was = placed(100.0, v(0.0, 0.0), v(130.0, 120.0), v(60.0, 40.0));
        let drag = |grip, d: DVec2, guides: &Guides| {
            let (by, shown) = snap_drag(
                sheet,
                std::slice::from_ref(&was),
                &[],
                guides,
                0,
                &was,
                grip,
                d,
                1.0,
            );
            // (Less what rounding adds.)
            ((by * 1e6).round() / 1e6, shown)
        };
        let (by, shown) = drag(ViewGrip::Move, v(0.4, 7.0), &guides);
        assert_eq!(by, v(1.0, 7.0), "its left edge");
        assert_eq!(
            (shown.len(), shown[0].vertical, shown[0].at),
            (1, true, 101.0)
        );
        assert_eq!(
            drag(ViewGrip::Move, v(119.5, 0.3), &guides).0,
            v(120.0, 0.0),
            "middles"
        );
        assert_eq!(
            drag(ViewGrip::Move, v(90.5, 7.0), &guides).0.x,
            90.0,
            "its right edge"
        );
        assert_eq!(
            drag(ViewGrip::Resize(1, 0), v(90.5, 0.0), &guides).0.x,
            90.0
        );
        assert_eq!(
            drag(ViewGrip::Move, v(2.5, 7.0), &guides).0,
            v(2.5, 7.0),
            "too far"
        );
        assert_eq!(drag(ViewGrip::Pan, v(0.4, 0.3), &guides).0, v(0.4, 0.3));
        // One in the margin, where no view is kept, takes none.
        let (by, shown) = drag(ViewGrip::Move, v(-95.4, 7.0), &guides);
        assert_eq!((by, shown.len()), (v(-95.4, 7.0), 0));
        assert!(
            drag(ViewGrip::Move, v(0.4, 7.0), &Guides::default())
                .1
                .is_empty()
        );
        // A note's text goes to it too.
        let text = Bounds {
            min: v(101.4, 60.0),
            max: v(111.4, 64.0),
        };
        let area = drift_draft::sheet::drawing_area(sheet);
        assert!((snap_box(text, &[], area, &guides, 1.0).0.x + 0.4).abs() < 1e-9);
    }
}
