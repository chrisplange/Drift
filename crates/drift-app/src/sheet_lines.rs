//! Linework drawn on a sheet's paper ([`drift_core::SheetAnnotation::Line`]): what it puts on the page
//! (its strokes in its own pen, and the heads at its ends), and its outline on a map of the
//! paper, for picking it and showing it picked.

use drift_core::{DVec2, LeaderEnd, LineType, PaperPen, PaperShape};
use drift_draft::page::{Pen, Prim};
use eframe::egui::{self, Pos2};

use crate::annotations::{AnnotationColors, AnnotationState, Pen as Painter};
use crate::heads::Part;
use crate::overlay::ScreenMap;

/// The included angle of a line's arrowhead: slim, as a leader's.
const HEAD_HALF_ANGLE_DEG: f64 = 10.0;
/// A head is at least this many times as long as its line is wide, so a heavy line's
/// arrowhead still reads as one.
const HEAD_PER_WEIGHT: f64 = 4.0;
/// How many sides a dot is drawn with.
const DOT_SIDES: usize = 16;

/// How long a head of a line in `pen` is (paper mm), in a drawing whose arrows are
/// `arrow_size` long.
pub fn head_length(pen: &PaperPen, arrow_size: f64) -> f64 {
    arrow_size.max(pen.weight.mm() * HEAD_PER_WEIGHT)
}

/// A line's end: where it is, and the way the line runs into it (a unit vector).
#[derive(Clone, Copy, Debug, PartialEq)]
struct End {
    tip: DVec2,
    toward: DVec2,
}

/// The two ends of an open `shape`, and the way it runs into each: along its last piece for
/// a polyline; for an arc, along the chord of its last `back` mm, so a head of that length
/// sits on the curve.
fn ends_of(shape: &PaperShape, back: f64) -> Option<[End; 2]> {
    let toward = |tip: DVec2, from: DVec2| {
        let d = (tip - from).normalize_or_zero();
        (d != DVec2::ZERO).then_some(End { tip, toward: d })
    };
    match shape {
        PaperShape::Polyline {
            points,
            closed: false,
        } => {
            let (start, end) = (*points.first()?, *points.last()?);
            // (The nearest corner that isn't the end itself.)
            let first = points.iter().find(|p| **p != start)?;
            let last = points.iter().rev().find(|p| **p != end)?;
            Some([toward(start, *first)?, toward(end, *last)?])
        }
        PaperShape::Polyline { .. } | PaperShape::Circle { .. } => None,
        PaperShape::Arc {
            center,
            radius,
            from,
            to,
        } => {
            let sweep = PaperShape::arc_sweep(*from, *to);
            // No further back than half the arc: a short arc's two heads don't cross.
            let turn = (back / radius).min(sweep / 2.0).max(1e-6);
            let at = |a: f64| *center + DVec2::from_angle(a) * *radius;
            Some([
                toward(at(*from), at(*from + turn))?,
                toward(at(*to), at(*to - turn))?,
            ])
        }
    }
}

/// The page's own width for a weight of none: what a hairline prints at everywhere else.
const HAIRLINE: f64 = crate::output::HAIRLINE;

/// What is stroked of a line: its shape, less what its closed arrowheads cover.
enum Body {
    Polyline {
        points: Vec<DVec2>,
        closed: bool,
    },
    Circle {
        center: DVec2,
        radius: f64,
    },
    /// From angle `start`, `sweep` radians anticlockwise.
    Arc {
        center: DVec2,
        radius: f64,
        start: f64,
        sweep: f64,
    },
}

/// `shape` with each end pulled back into its head by `by` mm (0: not at all), so a heavy
/// line's square end doesn't show past the tip and no line runs through an open head. An end
/// whose last piece is too short for that is left. An arc keeps the turn it has (a whole turn
/// stays whole: it isn't worked out again from its two angles).
fn pulled_back(shape: &PaperShape, by: [f64; 2]) -> Body {
    match shape {
        PaperShape::Polyline { points, closed } => {
            let mut points = points.clone();
            let back = |tip: DVec2, next: DVec2, by: f64| {
                let d = next - tip;
                (by > 0.0 && d.length() > by * 1.5).then(|| tip + d.normalize() * by)
            };
            if let [first, next, ..] = points[..]
                && let Some(to) = back(first, next, by[0])
                && let Some(p) = points.first_mut()
            {
                *p = to;
            }
            if let [.., before, last] = points[..]
                && let Some(to) = back(last, before, by[1])
                && let Some(p) = points.last_mut()
            {
                *p = to;
            }
            Body::Polyline {
                points,
                closed: *closed,
            }
        }
        PaperShape::Circle { center, radius } => Body::Circle {
            center: *center,
            radius: *radius,
        },
        PaperShape::Arc {
            center,
            radius,
            from,
            to,
        } => {
            let (mut start, mut sweep) = (*from, PaperShape::arc_sweep(*from, *to));
            let turn = by.map(|by| by / *radius);
            let both = turn[0] + turn[1];
            if both * 1.5 < sweep {
                start += turn[0];
                sweep -= both;
            }
            Body::Arc {
                center: *center,
                radius: *radius,
                start,
                sweep,
            }
        }
    }
}

/// The radius of a line's dot or ring, for heads `len` long.
fn dot_radius(len: f64) -> f64 {
    len / 3.5
}

/// A piece of a head on the paper: a filled shape's corners, or a stroke's points.
enum HeadPiece {
    Fill(Vec<DVec2>),
    Line(Vec<DVec2>),
}

/// The pieces of head `kind` at `end`, `len` mm long.
fn head_pieces(kind: LeaderEnd, end: End, len: f64) -> Vec<HeadPiece> {
    let left = end.toward.perp();
    let at = |p: DVec2| end.tip - end.toward * p.x + left * p.y;
    let half = len * HEAD_HALF_ANGLE_DEG.to_radians().tan();
    crate::heads::parts(kind.head(), len, half, dot_radius(len))
        .into_iter()
        .map(|part| match part {
            Part::Fill(points) => HeadPiece::Fill(points.into_iter().map(at).collect()),
            Part::Line { points, .. } => HeadPiece::Line(points.into_iter().map(at).collect()),
            Part::Disc(r) => HeadPiece::Fill(
                (0..DOT_SIDES)
                    .map(|k| {
                        let a = std::f64::consts::TAU * k as f64 / DOT_SIDES as f64;
                        end.tip + DVec2::from_angle(a) * r
                    })
                    .collect(),
            ),
        })
        .collect()
}

/// What line `shape` in `pen` with heads `ends` puts on the page, in paper mm: its stroke
/// in its weight, dashes and colour, then its heads (filled ones as fills, open ones as
/// solid strokes of the line's weight). `arrow_size` is the drawing's.
pub fn page_prims(
    shape: &PaperShape,
    pen: &PaperPen,
    ends: [LeaderEnd; 2],
    arrow_size: f64,
) -> Vec<(Pen, Prim)> {
    let stroke = Pen {
        color: pen.color.unwrap_or(Pen::BLACK),
        line_type: pen.line_type,
        ..Pen::new(match pen.weight.mm() {
            w if w > 0.0 => w,
            _ => HAIRLINE,
        })
    };
    let solid = Pen {
        line_type: LineType::Continuous,
        ..stroke
    };
    let len = head_length(pen, arrow_size);
    let at = ends_of(shape, len);
    // A closed arrowhead covers the line's end: the line stops inside it.
    let by = [0, 1].map(|k| match ends[k] {
        _ if at.is_none() => 0.0,
        LeaderEnd::Arrow => len * 0.5,
        end => crate::heads::stop(end.head(), len, dot_radius(len)),
    });
    let body = pulled_back(shape, by);
    let prim = match body {
        Body::Polyline { points, closed } => match points[..] {
            [a, b] if !closed => Prim::Line(a, b),
            _ => Prim::Polyline { points, closed },
        },
        Body::Circle { center, radius } => Prim::Circle { center, radius },
        Body::Arc {
            center,
            radius,
            start,
            sweep,
        } => Prim::Arc {
            center,
            radius,
            start,
            sweep,
        },
    };
    let mut out = vec![(stroke, prim)];
    for (k, end) in at.into_iter().flatten().enumerate() {
        for piece in head_pieces(ends[k], end, len) {
            let prim = match piece {
                HeadPiece::Line(points) => Prim::Polyline {
                    points,
                    closed: false,
                },
                HeadPiece::Fill(points) => {
                    // (A fan from its first corner.)
                    let triangles = match points.split_first() {
                        Some((first, rest)) => {
                            rest.windows(2).map(|w| [*first, w[0], w[1]]).collect()
                        }
                        None => Vec::new(),
                    };
                    Prim::Fill {
                        rings: vec![points],
                        triangles,
                        mask: false,
                    }
                }
            };
            out.push((solid, prim));
        }
    }
    out
}

/// The area `shape` shuts in, if it does (anticlockwise, as a region's outline runs).
pub fn region_of(shape: &PaperShape) -> Option<drift_geom::regions::Region> {
    use drift_geom::regions::{Edge, Loop, Region};
    if !shape.has_area() {
        return None;
    }
    let edges: Vec<Edge> = match shape {
        PaperShape::Circle { center, radius } => vec![Edge::Arc {
            center: *center,
            radius: *radius,
            start: 0.0,
            sweep: std::f64::consts::TAU,
        }],
        PaperShape::Polyline { points, .. } => {
            let mut points = points.clone();
            points.dedup();
            if points.first() == points.last() {
                points.pop();
            }
            let next = |k: usize| points[(k + 1) % points.len()];
            let turn: f64 = (0..points.len())
                .map(|k| (points[k] - points[0]).perp_dot(next(k) - points[0]))
                .sum();
            if turn < 0.0 {
                points.reverse();
            }
            (0..points.len())
                .map(|k| Edge::Line {
                    a: points[k],
                    b: points[(k + 1) % points.len()],
                })
                .collect()
        }
        PaperShape::Arc { .. } => return None,
    };
    let sources = (0..edges.len()).collect();
    let mut region = Region::from_loops(Loop { edges, sources }, Vec::new());
    // (One that crosses itself can come to no area at all, and its centroid to anywhere:
    // it is filled about its middle.)
    region.centroid = region.bounds.center();
    Some(region)
}

/// A line on a sheet laid out on a map of the paper: its outline as straight pieces, and
/// its heads' outlines. A filled area of the paper is one too, without heads; and a symbol,
/// its strokes as the heads and the box it is picked by, if any, as the outline.
#[derive(Clone, Debug, PartialEq)]
pub struct LineLayout {
    pub outline: Vec<Pos2>,
    pub heads: Vec<Vec<Pos2>>,
    /// It is an area: picked anywhere inside too.
    pub filled: bool,
    /// A revision cloud's tag, picked anywhere inside.
    pub tag: Vec<Pos2>,
}

impl LineLayout {
    pub fn of(
        paper: &ScreenMap,
        shape: &PaperShape,
        pen: &PaperPen,
        ends: [LeaderEnd; 2],
        arrow_size: f64,
    ) -> Self {
        // Chords within half a point of the curve on screen.
        let tolerance = 0.5 / paper.camera.scale.max(1e-9);
        let len = head_length(pen, arrow_size);
        let heads = ends_of(shape, len)
            .into_iter()
            .flatten()
            .enumerate()
            .flat_map(|(k, end)| {
                let kind = ends[k];
                head_pieces(kind, end, len).into_iter().map(move |piece| {
                    let points = match piece {
                        HeadPiece::Line(points) => points,
                        // (Picked and shown along its outline: all the way round. An
                        // arrowhead's base and a dot's last side were never.)
                        HeadPiece::Fill(mut points) => {
                            if !matches!(kind, LeaderEnd::Arrow | LeaderEnd::Dot) {
                                points.extend(points.first().copied());
                            }
                            points
                        }
                    };
                    points.into_iter().map(|p| paper.to_screen(p)).collect()
                })
            })
            .collect();
        Self {
            outline: shape
                .outline(tolerance)
                .into_iter()
                .map(|p| paper.to_screen(p))
                .collect(),
            heads,
            filled: false,
            tag: Vec::new(),
        }
    }

    /// A filled area of `shape`.
    pub fn area(paper: &ScreenMap, shape: &PaperShape) -> Self {
        Self {
            filled: true,
            ..Self::of(
                paper,
                shape,
                &PaperPen::default(),
                [LeaderEnd::None; 2],
                0.0,
            )
        }
    }

    /// Whether `p` is on the line: within `reach` of one of its pieces (a closed shape is
    /// picked by its edge, not its inside, so what is under it can still be). A filled area
    /// is picked inside too, where it is filled.
    pub fn hit(&self, p: Pos2, reach: f32) -> bool {
        self.filled && crate::notes::in_polygon(&self.outline, p)
            || crate::notes::in_polygon(&self.tag, p)
            || self
                .outline
                .windows(2)
                .any(|w| distance_to_segment(p, w[0], w[1]) <= reach)
            || self.heads.iter().any(|h| {
                h.windows(2)
                    .any(|w| distance_to_segment(p, w[0], w[1]) <= reach)
            })
    }

    /// The box round it on screen (round its strokes, for a symbol with no outline).
    pub fn bounds(&self) -> egui::Rect {
        if self.outline.is_empty() {
            let heads: Vec<Pos2> = self.heads.iter().flatten().copied().collect();
            return egui::Rect::from_points(&heads);
        }
        egui::Rect::from_points(&self.outline).union(egui::Rect::from_points(&self.tag))
    }

    /// Paint it picked, hovered or held by the pointer as a copy, over the page (which draws
    /// the line itself): its outline and heads in that state's colour. Nothing as it is.
    pub fn paint(&self, pen: &dyn Painter, state: AnnotationState, colors: &AnnotationColors) {
        let color = match state {
            AnnotationState::Selected => colors.selected,
            AnnotationState::Hovered => colors.hovered,
            AnnotationState::Preview => colors.preview,
            AnnotationState::Normal | AnnotationState::Conflict => return,
        };
        let stroke = egui::Stroke::new(1.5, color);
        pen.line(&self.outline, stroke);
        for h in &self.heads {
            pen.line(h, stroke);
        }
    }
}

/// How far `p` is from the piece `a`–`b`.
pub fn distance_to_segment(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let t = if ab.length_sq() > 0.0 {
        ((p - a).dot(ab) / ab.length_sq()).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (a + ab * t - p).length()
}

#[cfg(test)]
mod tests {
    use drift_core::{LineWeight, Rgb};

    use super::*;

    const V: fn(f64, f64) -> DVec2 = DVec2::new;

    fn pen(weight: u16) -> PaperPen {
        PaperPen {
            weight: LineWeight(weight),
            ..PaperPen::default()
        }
    }

    #[test]
    fn a_line_goes_on_the_page_in_its_own_pen() {
        let own = PaperPen {
            weight: LineWeight(70),
            line_type: LineType::Phantom,
            color: Some(Rgb([200, 0, 0])),
        };
        let prims = page_prims(
            &PaperShape::line(V(10.0, 10.0), V(60.0, 10.0)),
            &own,
            [LeaderEnd::None; 2],
            2.5,
        );
        let [(p, Prim::Line(a, b))] = &prims[..] else {
            panic!("{prims:?}");
        };
        assert_eq!((*a, *b), (V(10.0, 10.0), V(60.0, 10.0)));
        assert_eq!(
            (p.width, p.line_type, p.color),
            (0.7, LineType::Phantom, Rgb([200, 0, 0]))
        );
        // Without a colour of its own it is the ink's.
        let prims = page_prims(
            &PaperShape::Circle {
                center: V(0.0, 0.0),
                radius: 5.0,
            },
            &pen(25),
            [LeaderEnd::Arrow; 2],
            2.5,
        );
        // (A circle has no ends: its heads are nothing.)
        let [(p, Prim::Circle { radius, .. })] = &prims[..] else {
            panic!("{prims:?}");
        };
        assert_eq!((p.color, *radius), (Pen::BLACK, 5.0));
    }

    #[test]
    fn an_arrowhead_points_along_the_line_and_the_line_stops_inside_it() {
        let prims = page_prims(
            &PaperShape::line(V(10.0, 10.0), V(60.0, 10.0)),
            &pen(25),
            [LeaderEnd::None, LeaderEnd::Arrow],
            3.0,
        );
        let [
            (_, Prim::Line(a, b)),
            (
                head,
                Prim::Fill {
                    rings, triangles, ..
                },
            ),
        ] = &prims[..]
        else {
            panic!("{prims:?}");
        };
        // The line stops half a head short of its end, inside the head; its start stays.
        assert_eq!((*a, *b), (V(10.0, 10.0), V(58.5, 10.0)));
        // The head: its tip at the line's end, its base a head's length back, solid.
        let ring = &rings[0];
        assert_eq!(ring[1], V(60.0, 10.0));
        assert!((ring[0].x - 57.0).abs() < 1e-9 && (ring[2].x - 57.0).abs() < 1e-9);
        assert!((ring[0].y - 10.0 + ring[2].y - 10.0).abs() < 1e-9 && ring[0].y != 10.0);
        assert_eq!(triangles.len(), 1);
        assert_eq!(head.line_type, LineType::Continuous);
        // A heavy line's head grows with it.
        assert_eq!(head_length(&pen(200), 3.0), 8.0);
        // An open arrowhead is two strokes, and the line runs to its tip.
        let prims = page_prims(
            &PaperShape::line(V(10.0, 10.0), V(60.0, 10.0)),
            &pen(25),
            [LeaderEnd::OpenArrow, LeaderEnd::Dot],
            3.0,
        );
        assert!(matches!(prims[0].1, Prim::Line(a, b) if a == V(10.0, 10.0) && b == V(60.0, 10.0)));
        assert!(
            matches!(&prims[1].1, Prim::Polyline { points, closed: false } if points[1] == V(10.0, 10.0))
        );
        assert!(matches!(&prims[2].1, Prim::Fill { rings, .. } if rings[0].len() == DOT_SIDES));
    }

    #[test]
    fn an_arcs_heads_sit_on_the_arc() {
        let arc = PaperShape::Arc {
            center: V(0.0, 0.0),
            radius: 50.0,
            from: 0.0,
            to: std::f64::consts::FRAC_PI_2,
        };
        let [start, end] = ends_of(&arc, 3.0).unwrap();
        assert!(start.tip.distance(V(50.0, 0.0)) < 1e-9 && end.tip.distance(V(0.0, 50.0)) < 1e-9);
        // Into its start the arc runs clockwise (down), into its end anticlockwise (left).
        assert!(start.toward.y < -0.99 && end.toward.x < -0.99);
        let prims = page_prims(&arc, &pen(25), [LeaderEnd::Arrow; 2], 3.0);
        let (_, Prim::Arc { start, sweep, .. }) = &prims[0] else {
            panic!("{prims:?}");
        };
        // Pulled back into each head by half its length along the arc.
        assert!((*start - 1.5 / 50.0).abs() < 1e-12);
        assert!((*sweep - (std::f64::consts::FRAC_PI_2 - 3.0 / 50.0)).abs() < 1e-12);
        assert_eq!(prims.len(), 3);
    }

    #[test]
    fn a_whole_turn_of_an_arc_prints_whole_and_a_hairline_at_the_pages_hairline() {
        // An arc whose two angles are the same is a whole turn, whatever the angle: the
        // page gets all of it (worked out again from `from + 2π` it could come to nothing).
        for k in 0..2000 {
            let from = -std::f64::consts::PI + f64::from(k) * 0.003_141_3;
            let arc = PaperShape::Arc {
                center: V(0.0, 0.0),
                radius: 20.0,
                from,
                to: from,
            };
            let prims = page_prims(&arc, &pen(25), [LeaderEnd::None; 2], 3.0);
            let [(_, Prim::Arc { start, sweep, .. })] = &prims[..] else {
                panic!("{prims:?}");
            };
            assert_eq!((*start, *sweep), (from, std::f64::consts::TAU), "{from}");
        }
        // (The value the page once lost.)
        let from = 2.443_934_345_926_329;
        let arc = PaperShape::Arc {
            center: V(0.0, 0.0),
            radius: 20.0,
            from,
            to: from,
        };
        let prims = page_prims(&arc, &pen(25), [LeaderEnd::OpenArrow; 2], 3.0);
        assert!(matches!(prims[0].1, Prim::Arc { sweep, .. } if sweep == std::f64::consts::TAU));
        // A weight of none is the page's hairline, as a layer's is: not a width of nothing.
        let line = PaperShape::line(V(0.0, 0.0), V(10.0, 0.0));
        let prims = page_prims(&line, &pen(0), [LeaderEnd::None; 2], 3.0);
        assert_eq!(prims[0].0.width, crate::output::HAIRLINE);
        // A shape with nothing in it (never one in a drawing) puts nothing to trip on.
        let none = PaperShape::Polyline {
            points: Vec::new(),
            closed: false,
        };
        let prims = page_prims(&none, &pen(25), [LeaderEnd::Arrow; 2], 3.0);
        assert_eq!(prims.len(), 1);
    }

    #[test]
    fn a_sheet_line_takes_the_new_heads() {
        let paper = ScreenMap {
            rect: egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(400.0, 300.0)),
            camera: drift_render::Camera {
                turn: Default::default(),
                center: V(100.0, 75.0),
                scale: 10.0,
            },
        };
        let len = 3.5;
        let shapes = [
            PaperShape::line(V(90.0, 75.0), V(110.0, 75.0)),
            PaperShape::Arc {
                center: V(60.0, 75.0),
                radius: 50.0,
                from: -0.5,
                to: 0.0,
            },
        ];
        for shape in &shapes {
            for kind in [
                LeaderEnd::Tick,
                LeaderEnd::HeavyTick,
                LeaderEnd::OpenDot,
                LeaderEnd::Box,
                LeaderEnd::Triangle,
                LeaderEnd::Loop,
            ] {
                let prims = page_prims(shape, &pen(25), [LeaderEnd::None, kind], len);
                assert_eq!(prims.len(), 2, "{kind:?}: the line and its head");
                let filled = matches!(prims[1].1, Prim::Fill { .. });
                let want = matches!(
                    kind,
                    LeaderEnd::HeavyTick | LeaderEnd::Box | LeaderEnd::Triangle
                );
                assert_eq!(filled, want, "{kind:?}");
                assert_eq!(prims[1].0.line_type, LineType::Continuous);
                // How far short of its end the stroke stops.
                let short = match &prims[0].1 {
                    Prim::Line(_, b) => 110.0 - b.x,
                    Prim::Arc { start, sweep, .. } => -(start + sweep) * 50.0,
                    other => panic!("{other:?}"),
                };
                let want = match kind {
                    LeaderEnd::OpenDot => len / 3.5,
                    LeaderEnd::Loop => len,
                    _ => 0.0,
                };
                assert!((short - want).abs() < 1e-9, "{kind:?}: {short}");
                // It is picked by its head: every side of it, a box's four among them.
                let l = LineLayout::of(&paper, shape, &pen(25), [LeaderEnd::None, kind], len);
                assert_eq!(l.heads.len(), 1);
                if filled {
                    assert_eq!(l.heads[0].first(), l.heads[0].last(), "{kind:?}");
                }
                for w in l.heads[0].windows(2) {
                    assert!(l.hit(w[0] + (w[1] - w[0]) * 0.5, 1.0), "{kind:?}");
                }
            }
        }
    }

    #[test]
    fn a_line_is_picked_by_its_edge() {
        let paper = ScreenMap {
            rect: egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(400.0, 300.0)),
            camera: drift_render::Camera {
                turn: Default::default(),
                center: V(100.0, 75.0),
                scale: 2.0,
            },
        };
        let rect = PaperShape::rectangle(V(50.0, 50.0), V(150.0, 100.0));
        let l = LineLayout::of(&paper, &rect, &pen(25), [LeaderEnd::None; 2], 2.5);
        // (A closed outline comes back to where it began.)
        assert_eq!(l.outline.len(), 5);
        let on_edge = paper.to_screen(V(100.0, 50.0));
        let inside = paper.to_screen(V(100.0, 75.0));
        assert!(l.hit(on_edge + egui::vec2(0.0, 3.0), 8.0));
        assert!(!l.hit(inside, 8.0));
        let circle = PaperShape::Circle {
            center: V(100.0, 75.0),
            radius: 20.0,
        };
        let l = LineLayout::of(&paper, &circle, &pen(25), [LeaderEnd::None; 2], 2.5);
        assert!(l.hit(paper.to_screen(V(120.0, 75.0)), 8.0));
        assert!(!l.hit(paper.to_screen(V(100.0, 75.0)), 8.0));
    }
}
