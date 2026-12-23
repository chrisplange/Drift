//! Changing a title block template's items by hand (#846): the grips an item has, moving an
//! item and dragging a grip, and the names and first shapes of the kinds that can be added.
//!
//! Places here are the item's own, at the template's design width. An item shown on wider or
//! narrower paper is [placed](TemplateItem::placed) first; [`TemplateItem::design_delta`]
//! turns a drag seen there back into one here.

use glam::DVec2;

use super::{Pin, TemplateDraw, TemplateItem, TextLook};
use crate::Rgb;
use crate::texts::TextAlign;

/// The least a box or a fitted width is dragged down to (mm).
const LEAST: f64 = 0.5;
/// How far from the block's corner a place may be (mm), as `.drifttb` files allow.
pub const FARTHEST: f64 = 10_000.0;

/// The kinds of item a template has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemKind {
    Line,
    Box,
    Fill,
    Text,
    Field,
    Cell,
    Spot,
    Logo,
}

impl ItemKind {
    pub const ALL: [ItemKind; 8] = [
        ItemKind::Line,
        ItemKind::Box,
        ItemKind::Fill,
        ItemKind::Text,
        ItemKind::Field,
        ItemKind::Cell,
        ItemKind::Spot,
        ItemKind::Logo,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ItemKind::Line => "Line",
            ItemKind::Box => "Box",
            ItemKind::Fill => "Fill",
            ItemKind::Text => "Text",
            ItemKind::Field => "Field",
            ItemKind::Cell => "Cell",
            ItemKind::Spot => "Click spot",
            ItemKind::Logo => "Logo",
        }
    }

    /// What it is, in a line.
    pub fn about(self) -> &'static str {
        match self {
            ItemKind::Line => "A ruled line",
            ItemKind::Box => "An outlined box",
            ItemKind::Fill => "A solid box of color",
            ItemKind::Text => "A line of text, with any of the sheet's fields in it",
            ItemKind::Field => "A small label over its value, with no box",
            ItemKind::Cell => "A box with a small label and its value",
            ItemKind::Spot => "A place to click to type a field that is inside another's text",
            ItemKind::Logo => "Where the drawing's logo goes",
        }
    }

    /// One to start from, its bottom-left corner at `at`.
    pub fn new_item(self, at: DVec2) -> TemplateItem {
        let to = |x, y| at + DVec2::new(x, y);
        TemplateItem::new(match self {
            ItemKind::Line => TemplateDraw::Line {
                a: at,
                b: to(40.0, 0.0),
                pen: 0.25,
                color: None,
            },
            ItemKind::Box => TemplateDraw::Rect {
                min: at,
                max: to(40.0, 10.0),
                pen: 0.25,
                color: None,
            },
            ItemKind::Fill => TemplateDraw::Fill {
                min: at,
                max: to(10.0, 10.0),
                color: Rgb([17, 17, 20]),
            },
            ItemKind::Text => TemplateDraw::Text {
                at,
                height: 2.5,
                align: TextAlign::Left,
                look: TextLook::default(),
                width: None,
                text: "Text".into(),
            },
            ItemKind::Field => TemplateDraw::Field {
                at,
                label: "Title".into(),
                value: "{title}".into(),
                size: 2.5,
                width: 40.0,
                look: TextLook::default(),
                label_color: None,
            },
            ItemKind::Cell => TemplateDraw::Cell {
                min: at,
                max: to(40.0, 9.0),
                label: "Title".into(),
                value: "{title}".into(),
                size: 2.5,
            },
            ItemKind::Spot => TemplateDraw::Spot {
                field: "date".into(),
                min: at,
                max: to(20.0, 5.0),
                at: to(1.0, 1.0),
                height: 2.5,
            },
            ItemKind::Logo => TemplateDraw::Logo {
                min: at,
                max: to(30.0, 10.0),
                left: true,
            },
        })
    }
}

/// A grip on an item: which part of it a drag takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grip {
    /// A line's first end.
    Start,
    /// Its other end.
    End,
    /// A box's side or corner: the way it lies from the middle (-1, 0 or 1 each way).
    Side(i8, i8),
    /// The end of the width a text is fitted to.
    Width,
}

impl TemplateDraw {
    pub fn kind(&self) -> ItemKind {
        match self {
            TemplateDraw::Line { .. } => ItemKind::Line,
            TemplateDraw::Rect { .. } => ItemKind::Box,
            TemplateDraw::Fill { .. } => ItemKind::Fill,
            TemplateDraw::Text { .. } => ItemKind::Text,
            TemplateDraw::Field { .. } => ItemKind::Field,
            TemplateDraw::Cell { .. } => ItemKind::Cell,
            TemplateDraw::Spot { .. } => ItemKind::Spot,
            TemplateDraw::Logo { .. } => ItemKind::Logo,
        }
    }

    /// The corners of a kind that is a box.
    pub fn corners(&self) -> Option<(DVec2, DVec2)> {
        match self {
            TemplateDraw::Rect { min, max, .. }
            | TemplateDraw::Fill { min, max, .. }
            | TemplateDraw::Cell { min, max, .. }
            | TemplateDraw::Spot { min, max, .. }
            | TemplateDraw::Logo { min, max, .. } => Some((*min, *max)),
            _ => None,
        }
    }

    pub fn corners_mut(&mut self) -> Option<(&mut DVec2, &mut DVec2)> {
        match self {
            TemplateDraw::Rect { min, max, .. }
            | TemplateDraw::Fill { min, max, .. }
            | TemplateDraw::Cell { min, max, .. }
            | TemplateDraw::Spot { min, max, .. }
            | TemplateDraw::Logo { min, max, .. } => Some((min, max)),
            _ => None,
        }
    }

    /// Its grips and where they are.
    pub fn grips(&self) -> Vec<(Grip, DVec2)> {
        if let Some((min, max)) = self.corners() {
            let mid = (min + max) / 2.0;
            let pick = |s: i8, lo: f64, mid: f64, hi: f64| match s {
                -1 => lo,
                0 => mid,
                _ => hi,
            };
            // (Corners last: where a small box's grips crowd, the last is the one taken.)
            return [
                (0, -1),
                (0, 1),
                (-1, 0),
                (1, 0),
                (-1, -1),
                (1, -1),
                (-1, 1),
                (1, 1),
            ]
            .into_iter()
            .map(|(x, y)| {
                let at = DVec2::new(pick(x, min.x, mid.x, max.x), pick(y, min.y, mid.y, max.y));
                (Grip::Side(x, y), at)
            })
            .collect();
        }
        match self {
            TemplateDraw::Line { a, b, .. } => vec![(Grip::Start, *a), (Grip::End, *b)],
            TemplateDraw::Text {
                at,
                height,
                align,
                width: Some(w),
                ..
            } => {
                let x = match align {
                    TextAlign::Left => *w,
                    TextAlign::Center => *w / 2.0,
                    TextAlign::Right => -*w,
                };
                vec![(Grip::Width, *at + DVec2::new(x, height / 2.0))]
            }
            TemplateDraw::Field {
                at, size, width, ..
            } => vec![(Grip::Width, *at + DVec2::new(*width, size / 2.0))],
            _ => Vec::new(),
        }
    }

    /// Move it by `by`.
    pub fn move_by(&mut self, by: DVec2) {
        let go = |p: &mut DVec2| *p = near(*p + by);
        match self {
            TemplateDraw::Line { a, b, .. } => {
                go(a);
                go(b);
            }
            TemplateDraw::Rect { min, max, .. }
            | TemplateDraw::Fill { min, max, .. }
            | TemplateDraw::Cell { min, max, .. }
            | TemplateDraw::Logo { min, max, .. } => {
                go(min);
                go(max);
            }
            TemplateDraw::Spot { min, max, at, .. } => {
                go(min);
                go(max);
                go(at);
            }
            TemplateDraw::Text { at, .. } | TemplateDraw::Field { at, .. } => go(at),
        }
    }

    /// Drag `grip` by `by`. A box stays right way round, at least half a millimetre a side.
    pub fn drag_grip(&mut self, grip: Grip, by: DVec2) {
        if let (Grip::Side(sx, sy), Some((min, max))) = (grip, self.corners_mut()) {
            let side = |s: i8, lo: &mut f64, hi: &mut f64, by: f64| match s {
                -1 => *lo = (*lo + by).min(*hi - LEAST),
                1 => *hi = (*hi + by).max(*lo + LEAST),
                _ => {}
            };
            side(sx, &mut min.x, &mut max.x, by.x);
            side(sy, &mut min.y, &mut max.y, by.y);
            (*min, *max) = (near(*min), near(*max));
            return;
        }
        match (self, grip) {
            (TemplateDraw::Line { a, .. }, Grip::Start) => *a = near(*a + by),
            (TemplateDraw::Line { b, .. }, Grip::End) => *b = near(*b + by),
            (
                TemplateDraw::Text {
                    align,
                    width: Some(w),
                    ..
                },
                Grip::Width,
            ) => {
                let grow = match align {
                    TextAlign::Left => by.x,
                    TextAlign::Center => 2.0 * by.x,
                    TextAlign::Right => -by.x,
                };
                *w = (*w + grow).clamp(LEAST, FARTHEST);
            }
            (TemplateDraw::Field { width, .. }, Grip::Width) => {
                *width = (*width + by.x).clamp(LEAST, FARTHEST);
            }
            _ => {}
        }
    }
}

/// `p`, no farther out than a file may hold.
pub fn near(p: DVec2) -> DVec2 {
    p.clamp(DVec2::splat(-FARTHEST), DVec2::splat(FARTHEST))
}

impl TemplateItem {
    /// The change to its own places that shows as `by` in a block `width` wide, designed
    /// `design` wide: the same, but for an item that scales with the block.
    pub fn design_delta(&self, by: DVec2, design: f64, width: f64) -> DVec2 {
        if self.pin == Pin::Scale && design > 0.0 && width > 0.0 {
            DVec2::new(by.x * design / width, by.y)
        } else {
            by
        }
    }
}

/// The shift nearest `shift` (within `within`) that puts one of `edges` on one of `targets`;
/// with none that near, `shift` in whole `step`s. One under `still` is none at all, so a drag
/// along one axis leaves the other alone, wherever the item lies.
pub fn snap_shift(
    edges: &[f64],
    shift: f64,
    targets: &[f64],
    within: f64,
    step: f64,
    still: f64,
) -> f64 {
    if shift.abs() < still {
        return 0.0;
    }
    let best = edges
        .iter()
        .flat_map(|e| targets.iter().map(move |t| t - e))
        .filter(|s| (s - shift).abs() <= within)
        .min_by(|a, b| (a - shift).abs().total_cmp(&(b - shift).abs()));
    match best {
        Some(s) => s,
        None if step > 0.0 => (shift / step).round() * step,
        None => shift,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_moves_whole() {
        for kind in ItemKind::ALL {
            let mut item = kind.new_item(DVec2::new(5.0, 5.0));
            assert_eq!(item.draw.kind(), kind);
            let was = item.draw.grips();
            let by = DVec2::new(3.0, -2.0);
            item.draw.move_by(by);
            assert_eq!(item, kind.new_item(DVec2::new(8.0, 3.0)), "{kind:?}");
            for ((g, a), (h, b)) in was.into_iter().zip(item.draw.grips()) {
                assert_eq!((g, a + by), (h, b), "{kind:?}");
            }
        }
    }

    #[test]
    fn a_dragged_grip_lands_where_it_is_taken() {
        let by = DVec2::new(4.0, 2.0);
        for kind in ItemKind::ALL {
            for align in TextAlign::ALL {
                let mut item = kind.new_item(DVec2::new(50.0, 50.0));
                if let TemplateDraw::Text {
                    width, align: a, ..
                } = &mut item.draw
                {
                    (*width, *a) = (Some(30.0), align);
                }
                for (grip, at) in item.draw.grips() {
                    let mut d = item.draw.clone();
                    d.drag_grip(grip, by);
                    let now = d.grips().into_iter().find(|(g, _)| *g == grip).unwrap().1;
                    let want = match grip {
                        Grip::Start | Grip::End => by,
                        Grip::Side(x, y) => by * DVec2::new(f64::from(x).abs(), f64::from(y).abs()),
                        Grip::Width => DVec2::new(by.x, 0.0),
                    };
                    assert!((now - at - want).length() < 1e-9, "{kind:?} {grip:?}");
                }
            }
        }
    }

    #[test]
    fn a_box_never_turns_inside_out() {
        let mut d = ItemKind::Box.new_item(DVec2::ZERO).draw;
        d.drag_grip(Grip::Side(-1, 1), DVec2::new(900.0, -900.0));
        let (min, max) = d.corners().unwrap();
        assert_eq!((min.x, max.x), (39.5, 40.0));
        assert_eq!((min.y, max.y), (0.0, 0.5));
    }

    #[test]
    fn a_drag_on_other_paper_follows_the_pointer() {
        let by = DVec2::new(6.0, 1.0);
        for pin in Pin::ALL {
            let item = ItemKind::Box.new_item(DVec2::new(10.0, 2.0)).pinned(pin);
            let mut moved = item.clone();
            moved.draw.move_by(item.design_delta(by, 100.0, 300.0));
            let a = item.placed(100.0, 300.0).corners().unwrap();
            let b = moved.placed(100.0, 300.0).corners().unwrap();
            assert!((b.0 - a.0 - by).length() < 1e-9, "{pin:?}");
            assert!((b.1 - a.1 - by).length() < 1e-9, "{pin:?}");
        }
    }

    #[test]
    fn a_shift_snaps_to_an_edge_then_to_the_step() {
        // The right edge (20) comes to 30.
        assert_eq!(
            snap_shift(&[10.0, 20.0], 9.6, &[0.0, 30.0], 1.0, 0.5, 0.25),
            10.0
        );
        // Nothing near: by half millimetres, from where it was.
        assert_eq!(snap_shift(&[10.2], 3.1, &[0.0], 1.0, 0.5, 0.25), 3.0);
        // Not dragged this way: it stays, off the grid and beside an edge.
        assert_eq!(snap_shift(&[14.4], 0.0, &[14.6], 1.0, 0.5, 0.25), 0.0);
        assert_eq!(snap_shift(&[14.4], -0.2, &[14.6], 1.0, 0.5, 0.25), 0.0);
    }
}
