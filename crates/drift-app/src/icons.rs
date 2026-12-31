//! Vector icons for tools and view toggles, drawn with the painter so they stay crisp at any
//! scale and follow the theme.

use std::f32::consts::{FRAC_PI_2, PI};

use eframe::egui::{self, Color32, Pos2, Rect, Shape, Stroke, Vec2, pos2, vec2};

use drift_edit::tools::ToolKind;

/// Icons for view toggles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Glyph {
    Grid,
    Snap,
    /// Angle snapping: two rays and the arc between them.
    Angle,
    Thin,
    Axes,
    Eye,
    Lock,
    Unlock,
    /// Sketch status colors: a curve with a fixed and a free end.
    Status,
    /// End points always shown: a line with dots at its ends.
    Endpoints,
    /// Clicks pick whole chains: three lines joined end to end, with dots at the joints.
    Chain,
    /// Automatic relations: two lines meeting square, with the perpendicular mark.
    AutoRelations,
    /// Auto merge: two lines whose ends meet in one shared point.
    AutoMerge,
    /// Perpendicular and tangent snaps: a circle touched by a line, with a line square to it.
    /// Smart guides: a marked point, and the dashed guides level and plumb with it.
    SmartGuides,
    // Panels.
    Inspector,
    Parameters,
    Layers,
    Sheets,
    Blocks,
    // Panel controls.
    More,
    ChevronsLeft,
    ChevronsRight,
    /// Dock a floating panel: a window with a bar along that side, an arrow into it.
    DockLeft,
    DockRight,
    Search,
    /// Delete: a bin.
    Delete,
    /// Back to the inherited value: an anticlockwise arrow.
    Reset,
    /// Add a view to a sheet: a frame with a plus at its corner.
    AddView,
    /// A detail view: a circle, and a bigger one it leads to.
    DetailView,
    /// A north arrow: symbols on a sheet.
    Symbol,
    Table,
    Keynote,
    Cloud,
    // Commands on the tool rail.
    /// Lasso: a loop of rope, its end hanging down.
    Lasso,
    Move,
    Rotate,
    /// A quarter turn clockwise, and anticlockwise: three quarters of a circle and the
    /// arrow at its end, round one way or the other.
    TurnCw,
    TurnCcw,
    /// Arrange in a layer's stack: an arrow up (forward) or down (backward), to a bar for
    /// all the way (to front, to back), as Figma has them.
    ToFront,
    Forward,
    Backward,
    ToBack,
    /// Scale: a small square grown to a big one along its diagonal.
    Scale,
    Array,
    // The top bar's and the status bar's buttons.
    Undo,
    Redo,
    /// Show or hide the panels: a window with a pane down its side.
    Panels,
    Minus,
    Plus,
    ChevronDown,
    /// A collapsed tree row: a chevron pointing right.
    ChevronRight,
    /// A view placed on a sheet: a frame with a line in it.
    View,
    /// Back (from a sheet to the model): an arrow to the left.
    Back,
    /// The Selection filter is narrowed: a funnel.
    Filter,
    /// Printed and exported: a printer.
    Print,
}

/// Maps a 20 × 20 design grid into `rect`.
struct Pen<'a> {
    painter: &'a egui::Painter,
    rect: Rect,
    stroke: Stroke,
    color: Color32,
}

impl Pen<'_> {
    fn p(&self, x: f32, y: f32) -> Pos2 {
        let s = self.rect.width().min(self.rect.height()) / 20.0;
        let o = self.rect.center() - vec2(10.0 * s, 10.0 * s);
        pos2(o.x + x * s, o.y + y * s)
    }

    fn s(&self, v: f32) -> f32 {
        self.rect.width().min(self.rect.height()) / 20.0 * v
    }

    fn line(&self, a: (f32, f32), b: (f32, f32)) {
        self.painter
            .line_segment([self.p(a.0, a.1), self.p(b.0, b.1)], self.stroke);
    }

    fn poly(&self, pts: &[(f32, f32)], closed: bool) {
        let pts: Vec<Pos2> = pts.iter().map(|(x, y)| self.p(*x, *y)).collect();
        self.painter.add(if closed {
            Shape::closed_line(pts, self.stroke)
        } else {
            Shape::line(pts, self.stroke)
        });
    }

    fn dot(&self, x: f32, y: f32, r: f32) {
        self.painter
            .circle_filled(self.p(x, y), self.s(r), self.color);
    }

    fn circle(&self, x: f32, y: f32, r: f32) {
        self.painter
            .circle_stroke(self.p(x, y), self.s(r), self.stroke);
    }

    /// Arc around (x, y), screen angles (y down), from `a0` sweeping `sweep`.
    fn arc(&self, x: f32, y: f32, r: f32, a0: f32, sweep: f32) {
        let n = 24;
        let pts: Vec<Pos2> = (0..=n)
            .map(|k| {
                let a = a0 + sweep * k as f32 / n as f32;
                self.p(x + r * a.cos(), y + r * a.sin())
            })
            .collect();
        self.painter.add(Shape::line(pts, self.stroke));
    }

    fn dashed(&self, a: (f32, f32), b: (f32, f32)) {
        let pts = [self.p(a.0, a.1), self.p(b.0, b.1)];
        self.painter.extend(Shape::dashed_line(
            &pts,
            self.stroke,
            self.s(2.2),
            self.s(1.8),
        ));
    }

    /// An open arrow head at `tip`, pointing along `dir`: two strokes `size` units back.
    fn chevron(&self, tip: (f32, f32), dir: Vec2, size: f32) {
        let d = dir.normalized();
        let n = d.rot90();
        let t = vec2(tip.0, tip.1);
        let (a, b) = (t - d * size + n * size, t - d * size - n * size);
        self.poly(&[(a.x, a.y), tip, (b.x, b.y)], false);
    }

    fn arrow_head(&self, tip: (f32, f32), dir: Vec2) {
        let d = dir.normalized();
        let n = d.rot90();
        let t = self.p(tip.0, tip.1);
        let back = t - d * self.s(3.2);
        self.painter.add(Shape::convex_polygon(
            vec![t, back + n * self.s(2.0), back - n * self.s(2.0)],
            self.color,
            Stroke::NONE,
        ));
    }
}

fn pen<'a>(painter: &'a egui::Painter, rect: Rect, color: Color32) -> Pen<'a> {
    let width = (rect.width() / 20.0 * 1.5).clamp(1.2, 2.2);
    Pen {
        painter,
        rect,
        stroke: Stroke::new(width, color),
        color,
    }
}

/// Draw a tool's icon in `rect`.
pub fn tool(painter: &egui::Painter, rect: Rect, kind: ToolKind, color: Color32) {
    let p = pen(painter, rect, color);
    match kind {
        ToolKind::Select => {
            let pts = [
                (6.0, 3.0),
                (6.0, 16.5),
                (9.4, 13.4),
                (11.8, 18.0),
                (13.8, 17.0),
                (11.4, 12.4),
                (15.8, 12.0),
            ];
            let pts: Vec<Pos2> = pts.iter().map(|(x, y)| p.p(*x, *y)).collect();
            painter.add(Shape::convex_polygon(
                pts.clone(),
                Color32::TRANSPARENT,
                p.stroke,
            ));
        }
        ToolKind::Line => {
            p.line((4.0, 16.0), (16.0, 4.0));
            p.dot(4.0, 16.0, 1.8);
            p.dot(16.0, 4.0, 1.8);
        }
        ToolKind::Text => {
            // A capital T.
            p.line((4.0, 4.0), (16.0, 4.0));
            p.line((10.0, 4.0), (10.0, 17.0));
            p.line((7.5, 17.0), (12.5, 17.0));
        }
        ToolKind::Pen => {
            // A pen nib over a curve.
            p.poly(
                &[
                    (10.0, 2.5),
                    (14.5, 9.5),
                    (12.0, 15.0),
                    (8.0, 15.0),
                    (5.5, 9.5),
                ],
                true,
            );
            p.line((10.0, 2.5), (10.0, 9.0));
            p.dot(10.0, 10.0, 1.0);
            p.line((8.0, 17.5), (12.0, 17.5));
        }
        ToolKind::Ellipse => {
            let pts: Vec<(f32, f32)> = (0..32)
                .map(|k| {
                    let t = std::f32::consts::TAU * k as f32 / 32.0;
                    (10.0 + 7.5 * t.cos(), 10.0 + 4.6 * t.sin())
                })
                .collect();
            p.poly(&pts, true);
            p.dot(10.0, 10.0, 0.9);
        }
        ToolKind::EllipseArc => {
            let pts: Vec<(f32, f32)> = (0..=20)
                .map(|k| {
                    let t = std::f32::consts::PI * (1.0 + k as f32 / 20.0);
                    (10.0 + 7.5 * t.cos(), 11.5 + 4.6 * t.sin())
                })
                .collect();
            p.poly(&pts, false);
            p.dot(10.0, 11.5, 0.9);
        }
        ToolKind::Polygon => {
            let pts: Vec<(f32, f32)> = (0..6)
                .map(|k| {
                    let a = std::f32::consts::FRAC_PI_3 * k as f32;
                    (10.0 + 7.5 * a.cos(), 10.0 + 7.5 * a.sin())
                })
                .collect();
            p.poly(&pts, true);
        }
        ToolKind::Wall => {
            // A wall turning a corner: two faces and an end cap.
            p.poly(&[(3.0, 4.0), (16.0, 4.0), (16.0, 17.0)], false);
            p.poly(&[(3.0, 8.5), (11.5, 8.5), (11.5, 17.0)], false);
            p.line((3.0, 4.0), (3.0, 8.5));
            p.line((11.5, 17.0), (16.0, 17.0));
        }
        ToolKind::Sweep => {
            // Trim mitred round the top of an opening.
            p.poly(&[(3.0, 17.0), (3.0, 3.5), (17.0, 3.5), (17.0, 17.0)], false);
            p.poly(&[(7.0, 17.0), (7.0, 7.5), (13.0, 7.5), (13.0, 17.0)], false);
            p.line((3.0, 3.5), (7.0, 7.5));
            p.line((17.0, 3.5), (13.0, 7.5));
        }
        ToolKind::Opening => {
            // A door in a wall: the wall either side, the leaf and its swing.
            p.poly(&[(2.0, 3.5), (5.5, 3.5), (5.5, 7.0), (2.0, 7.0)], false);
            p.poly(&[(18.0, 3.5), (14.5, 3.5), (14.5, 7.0), (18.0, 7.0)], false);
            p.line((5.5, 7.0), (5.5, 16.0));
            p.arc(5.5, 7.0, 9.0, 0.0, PI / 2.0);
        }
        ToolKind::Room => {
            // A room with its name in it.
            p.poly(&[(3.0, 4.0), (17.0, 4.0), (17.0, 16.0), (3.0, 16.0)], true);
            p.line((6.5, 8.7), (13.5, 8.7));
            p.line((8.0, 11.7), (12.0, 11.7));
        }
        ToolKind::Slot => {
            p.line((6.5, 6.0), (13.5, 6.0));
            p.line((6.5, 14.0), (13.5, 14.0));
            p.arc(6.5, 10.0, 4.0, PI / 2.0, PI);
            p.arc(13.5, 10.0, 4.0, -PI / 2.0, PI);
            p.dot(6.5, 10.0, 0.9);
            p.dot(13.5, 10.0, 0.9);
        }
        ToolKind::Rectangle => {
            p.poly(&[(3.5, 5.5), (16.5, 5.5), (16.5, 14.5), (3.5, 14.5)], true);
        }
        ToolKind::Circle => {
            p.circle(10.0, 10.0, 6.8);
            p.dot(10.0, 10.0, 1.3);
        }
        ToolKind::Arc => {
            p.arc(10.0, 13.0, 7.0, PI, PI);
            p.dot(10.0, 13.0, 1.3);
            p.dashed((10.0, 13.0), (15.0, 8.0));
        }
        ToolKind::ThreePointArc => {
            p.arc(10.0, 14.0, 7.0, PI, PI);
            p.dot(3.0, 14.0, 1.6);
            p.dot(10.0, 7.0, 1.6);
            p.dot(17.0, 14.0, 1.6);
        }
        ToolKind::TangentArc => {
            p.line((2.5, 14.0), (9.0, 14.0));
            p.arc(9.0, 7.5, 6.5, FRAC_PI_2, -PI);
            p.dot(9.0, 14.0, 1.4);
        }
        ToolKind::Point => {
            p.dot(10.0, 10.0, 2.4);
            p.line((10.0, 3.5), (10.0, 6.5));
            p.line((10.0, 13.5), (10.0, 16.5));
            p.line((3.5, 10.0), (6.5, 10.0));
            p.line((13.5, 10.0), (16.5, 10.0));
        }
        ToolKind::Dimension => {
            p.line((3.5, 5.0), (3.5, 15.0));
            p.line((16.5, 5.0), (16.5, 15.0));
            p.line((5.0, 10.0), (15.0, 10.0));
            p.arrow_head((4.0, 10.0), vec2(-1.0, 0.0));
            p.arrow_head((16.0, 10.0), vec2(1.0, 0.0));
        }
        ToolKind::Block => {
            // A chair seen from above, with its base point.
            p.poly(&[(5.0, 6.0), (15.0, 6.0), (15.0, 16.0), (5.0, 16.0)], true);
            p.line((4.0, 3.5), (16.0, 3.5));
            p.dot(10.0, 11.0, 1.4);
        }
        ToolKind::Ordinate => {
            p.line((3.5, 16.0), (17.0, 16.0));
            p.dot(3.5, 16.0, 1.6);
            for x in [3.5, 9.0, 15.0] {
                p.line((x, 3.0), (x, 12.5));
            }
            p.line((3.5, 3.0), (3.5, 6.0));
        }
        ToolKind::Spot => {
            // A level: a triangle standing on its line, a shelf from its top.
            p.line((2.5, 15.0), (17.5, 15.0));
            p.poly(&[(3.0, 7.5), (11.0, 7.5), (7.0, 15.0)], true);
            p.line((11.0, 7.5), (17.5, 7.5));
        }
        ToolKind::Note => {
            p.line((8.0, 5.0), (17.0, 5.0));
            p.line((8.0, 9.0), (17.0, 9.0));
            p.line((8.0, 13.0), (13.5, 13.0));
            p.line((3.0, 17.0), (6.5, 9.0));
            p.line((6.5, 9.0), (8.0, 9.0));
            p.arrow_head((2.8, 17.5), vec2(-0.4, 1.0));
        }
        ToolKind::Callout => {
            p.circle(6.5, 13.0, 4.0);
            p.line((9.3, 10.2), (13.0, 5.0));
            p.line((13.0, 5.0), (18.0, 5.0));
            p.arrow_head((9.0, 10.6), vec2(-0.6, 0.8));
            p.dot(6.5, 13.0, 1.0);
        }
        ToolKind::CentreMark => {
            p.circle(10.0, 10.0, 5.5);
            p.dashed((1.5, 10.0), (18.5, 10.0));
            p.dashed((10.0, 1.5), (10.0, 18.5));
        }
        ToolKind::Section => {
            // A cutting line, heavy at its ends, with an arrow at each end looking up.
            p.dashed((6.5, 14.0), (13.5, 14.0));
            p.line((2.5, 14.0), (6.0, 14.0));
            p.line((14.0, 14.0), (17.5, 14.0));
            p.line((3.5, 14.0), (3.5, 7.0));
            p.line((16.5, 14.0), (16.5, 7.0));
            p.arrow_head((3.5, 4.0), vec2(0.0, -1.0));
            p.arrow_head((16.5, 4.0), vec2(0.0, -1.0));
        }
        ToolKind::Elevation => {
            // A flag: a ring with a pointer.
            p.circle(10.0, 12.0, 4.6);
            p.poly(&[(5.4, 12.0), (10.0, 3.5), (14.6, 12.0)], false);
            p.line((5.4, 12.0), (14.6, 12.0));
        }
        ToolKind::Grid => {
            // Two grid lines, a bubble at the head of each.
            for x in [6.0, 14.0] {
                p.circle(x, 4.6, 2.8);
                p.dashed((x, 7.6), (x, 18.0));
            }
            p.dashed((2.0, 13.0), (18.0, 13.0));
        }
        ToolKind::View => {
            // A dashed crop with its name tab, round a little plan.
            p.dashed((3.0, 6.0), (17.0, 6.0));
            p.dashed((17.0, 6.0), (17.0, 17.0));
            p.dashed((17.0, 17.0), (3.0, 17.0));
            p.dashed((3.0, 17.0), (3.0, 6.0));
            p.line((3.0, 3.0), (10.0, 3.0));
            p.poly(&[(7.0, 9.5), (13.0, 9.5), (13.0, 13.5), (7.0, 13.5)], true);
        }
        ToolKind::Measure => {
            // A ruler laid across, with its ticks.
            p.poly(&[(2.5, 12.5), (12.5, 2.5), (17.5, 7.5), (7.5, 17.5)], true);
            for (k, long) in [
                (0.0, true),
                (1.0, false),
                (2.0, true),
                (3.0, false),
                (4.0, true),
            ] {
                let (x, y) = (4.5 + 2.0 * k, 10.5 - 2.0 * k);
                let d = if long { 3.0 } else { 1.8 };
                p.line((x, y), (x + d * 0.7, y + d * 0.7));
            }
        }
        ToolKind::Fill => {
            // An outline with three hatch lines (four read as a solid block at 16 px).
            p.poly(&[(3.5, 4.5), (16.5, 4.5), (16.5, 15.5), (3.5, 15.5)], true);
            for k in 0..3 {
                let x = 3.5 + 4.6 * k as f32;
                let (x0, y0, x1, y1) = (
                    x,
                    15.5,
                    (x + 11.0).min(16.5),
                    15.5 - ((x + 11.0).min(16.5) - x),
                );
                p.line((x0, y0), (x1, y1));
            }
        }
        ToolKind::Trim => {
            p.line((6.0, 3.0), (6.0, 17.0));
            p.line((2.5, 10.0), (6.0, 10.0));
            p.dashed((6.0, 10.0), (17.5, 10.0));
            p.line((12.0, 6.0), (15.0, 8.5));
            p.line((12.0, 14.0), (15.0, 11.5));
        }
        ToolKind::Extend => {
            p.line((16.0, 3.0), (16.0, 17.0));
            p.line((3.0, 10.0), (8.0, 10.0));
            p.dashed((8.5, 10.0), (14.0, 10.0));
            p.arrow_head((15.5, 10.0), vec2(1.0, 0.0));
        }
        ToolKind::Split => {
            p.line((2.5, 13.0), (8.5, 9.0));
            p.line((11.5, 7.0), (17.5, 3.0));
            p.dot(10.0, 8.0, 1.8);
            p.line((8.0, 14.0), (12.0, 16.5));
        }
        ToolKind::Fillet => {
            p.line((4.0, 3.0), (4.0, 9.0));
            p.arc(11.0, 9.0, 7.0, PI, -FRAC_PI_2);
            p.line((11.0, 16.0), (17.0, 16.0));
            p.dashed((4.0, 12.0), (4.0, 16.0));
            p.dashed((4.0, 16.0), (8.0, 16.0));
        }
        ToolKind::Chamfer => {
            p.line((4.0, 3.0), (4.0, 10.0));
            p.line((4.0, 10.0), (10.0, 16.0));
            p.line((10.0, 16.0), (17.0, 16.0));
            p.dashed((4.0, 12.5), (4.0, 16.0));
            p.dashed((4.0, 16.0), (7.5, 16.0));
        }
        ToolKind::Offset => {
            p.arc(10.0, 16.0, 11.0, PI + 0.35, PI - 0.7);
            p.arc(10.0, 16.0, 6.0, PI + 0.35, PI - 0.7);
            p.arrow_head((10.0, 9.5), vec2(0.0, 1.0));
            p.line((10.0, 6.0), (10.0, 8.0));
        }
        ToolKind::Align => {
            // The line that stays, and two boxes flush with it.
            p.line((3.0, 2.5), (3.0, 17.5));
            p.poly(&[(3.0, 4.0), (16.5, 4.0), (16.5, 8.5), (3.0, 8.5)], false);
            p.poly(
                &[(3.0, 11.5), (11.5, 11.5), (11.5, 16.0), (3.0, 16.0)],
                false,
            );
        }
        ToolKind::Mirror => {
            p.dashed((10.0, 2.5), (10.0, 17.5));
            p.poly(&[(3.0, 15.0), (8.0, 15.0), (8.0, 6.0)], true);
            p.poly(&[(17.0, 15.0), (12.0, 15.0), (12.0, 6.0)], true);
        }
        ToolKind::Calibrate => {
            // A ruler.
            p.poly(&[(2.5, 7.0), (17.5, 7.0), (17.5, 13.0), (2.5, 13.0)], true);
            for (x, h) in [(5.5, 3.0), (8.5, 2.0), (11.5, 3.0), (14.5, 2.0)] {
                p.line((x, 7.0), (x, 7.0 + h));
            }
        }
        ToolKind::PlacePicture => {
            // A framed picture: a hill and a sun.
            p.poly(&[(2.5, 4.0), (17.5, 4.0), (17.5, 16.0), (2.5, 16.0)], true);
            p.poly(
                &[
                    (4.0, 14.5),
                    (8.5, 9.0),
                    (11.5, 12.5),
                    (13.5, 10.5),
                    (16.0, 14.5),
                ],
                false,
            );
            p.line((13.5, 6.5), (14.5, 6.5));
        }
        ToolKind::CropPicture => {
            // Crop marks: two corners that cross.
            p.poly(&[(6.0, 2.5), (6.0, 14.0), (17.5, 14.0)], false);
            p.poly(&[(2.5, 6.0), (14.0, 6.0), (14.0, 17.5)], false);
        }
        ToolKind::MoveUnderlay => {
            p.line((10.0, 2.5), (10.0, 17.5));
            p.line((2.5, 10.0), (17.5, 10.0));
            p.arrow_head((10.0, 2.0), vec2(0.0, -1.0));
            p.arrow_head((10.0, 18.0), vec2(0.0, 1.0));
            p.arrow_head((2.0, 10.0), vec2(-1.0, 0.0));
            p.arrow_head((18.0, 10.0), vec2(1.0, 0.0));
        }
        ToolKind::BasePoint => {
            // A block's box with a cross at its corner.
            p.poly(&[(6.0, 6.0), (17.0, 6.0), (17.0, 15.0), (6.0, 15.0)], true);
            p.line((2.5, 15.0), (9.5, 15.0));
            p.line((6.0, 11.5), (6.0, 18.5));
        }
        ToolKind::Array => {
            // Three boxes in a row.
            for x in [2.5, 8.0, 13.5] {
                p.poly(
                    &[(x, 7.5), (x + 4.0, 7.5), (x + 4.0, 12.5), (x, 12.5)],
                    true,
                );
            }
        }
    }
}

/// Drift's mark: an open "D" (a black stem, and a red bowl drifted a little away from it)
/// on a cream squircle tile with a hairline rim. The app icon is the same drawing:
/// `apps/native/assets/make_icon.py` holds the geometry, in units (the D is 76 tall).
pub fn logo(painter: &egui::Painter, rect: Rect) {
    let s = rect.width().min(rect.height());
    let c = rect.min + Vec2::splat(s / 2.0);
    // The tile: a superellipse with exponent 5.
    let squircle = |a: f32| -> Vec<Pos2> {
        (0..96)
            .map(|i| {
                let t = 2.0 * PI * i as f32 / 96.0;
                let lobe = |v: f32| v.abs().powf(0.4).copysign(v);
                c + a * vec2(lobe(t.cos()), lobe(t.sin()))
            })
            .collect()
    };
    painter.add(Shape::convex_polygon(
        squircle(s / 2.0 - 0.5),
        Color32::from_rgb(0xf4, 0xf1, 0xea),
        Stroke::new(1.0, Color32::from_rgb(0xd9, 0xd4, 0xc8)),
    ));
    // Units to points: the D is 55% of the tile, and its unit (63.5, 148) sits at the
    // centre (6.5 units right of the outline's centre, so it looks centred).
    let k = 0.55 * s / 76.0;
    let to = |u: f32, v: f32| c + k * vec2(u - 63.5, v - 148.0);
    painter.rect_filled(
        Rect::from_min_max(to(40.0, 110.0), to(52.0, 186.0)),
        0.0,
        Color32::from_rgb(0x14, 0x14, 0x14),
    );
    // The bowl, a half ring from radius 26 to 38 round (62, 148), drawn as its midline.
    let bowl: Vec<Pos2> = (0..=48)
        .map(|i| {
            let t = -FRAC_PI_2 + PI * i as f32 / 48.0;
            to(62.0 + 32.0 * t.cos(), 148.0 + 32.0 * t.sin())
        })
        .collect();
    painter.add(Shape::line(bowl, Stroke::new(12.0 * k, LOGO_RED)));
}

/// The logo's one accent: the part that drifted.
const LOGO_RED: Color32 = Color32::from_rgb(0xe0, 0x3a, 0x2f);

/// The wordmark's size at `height` points (it is twice as wide as it is tall).
pub fn wordmark_size(height: f32) -> Vec2 {
    vec2(2.0 * height, height)
}

/// Drift's wordmark in `rect`: the open D (bowl in ink) and a geometric "rift" in `ink`,
/// the i's dot drifted up and to the right, in red. The same drawing as
/// `apps/native/assets/drift-wordmark.svg` (units 40..236 × 88..186, from make_icon.py).
pub fn wordmark(painter: &egui::Painter, rect: Rect, ink: Color32) {
    let k = rect.height() / 98.0;
    let to = |u: f32, v: f32| rect.min + k * vec2(u - 40.0, v - 88.0);
    let quad = |a: (f32, f32), b: (f32, f32), c: (f32, f32)| -> Vec<Pos2> {
        (0..=16)
            .map(|i| {
                let t = i as f32 / 16.0;
                let s = 1.0 - t;
                to(
                    s * s * a.0 + 2.0 * s * t * b.0 + t * t * c.0,
                    s * s * a.1 + 2.0 * s * t * b.1 + t * t * c.1,
                )
            })
            .collect()
    };
    let stem = Stroke::new(12.0 * k, ink);
    let bar = Stroke::new(10.0 * k, ink);
    // D
    painter.rect_filled(
        Rect::from_min_max(to(40.0, 110.0), to(52.0, 186.0)),
        0.0,
        ink,
    );
    let bowl: Vec<Pos2> = (0..=48)
        .map(|i| {
            let t = -FRAC_PI_2 + PI * i as f32 / 48.0;
            to(62.0 + 32.0 * t.cos(), 148.0 + 32.0 * t.sin())
        })
        .collect();
    painter.add(Shape::line(bowl, stem));
    // r
    painter.line_segment([to(122.0, 134.0), to(122.0, 186.0)], stem);
    painter.add(Shape::line(
        quad((122.0, 162.0), (122.0, 140.0), (146.0, 140.0)),
        stem,
    ));
    // i (its dot comes last)
    painter.line_segment([to(162.0, 134.0), to(162.0, 186.0)], stem);
    // f
    let mut f = vec![to(190.0, 186.0)];
    f.extend(quad((190.0, 132.0), (190.0, 116.0), (208.0, 116.0)));
    painter.add(Shape::line(f, stem));
    painter.line_segment([to(178.0, 146.0), to(204.0, 146.0)], bar);
    // t
    painter.line_segment([to(224.0, 122.0), to(224.0, 186.0)], stem);
    painter.line_segment([to(212.0, 146.0), to(236.0, 146.0)], bar);
    // The i's dot, drifted up and right from (162, 118).
    painter.circle_filled(to(182.0, 96.0), 8.0 * k, LOGO_RED);
}

/// Draw a view toggle's icon in `rect`.
pub fn glyph(painter: &egui::Painter, rect: Rect, glyph: Glyph, color: Color32) {
    let p = pen(painter, rect, color);
    match glyph {
        Glyph::Grid => {
            for t in [5.0, 10.0, 15.0] {
                p.line((t, 3.0), (t, 17.0));
                p.line((3.0, t), (17.0, t));
            }
        }
        Glyph::Snap => {
            // A horseshoe magnet, drawn in outline with banded poles.
            p.arc(10.0, 10.0, 6.5, 0.0, PI);
            p.arc(10.0, 10.0, 2.5, 0.0, PI);
            p.line((3.5, 10.0), (3.5, 3.5));
            p.line((16.5, 10.0), (16.5, 3.5));
            p.line((7.5, 10.0), (7.5, 3.5));
            p.line((12.5, 10.0), (12.5, 3.5));
            p.line((3.5, 3.5), (7.5, 3.5));
            p.line((12.5, 3.5), (16.5, 3.5));
            p.line((3.5, 6.5), (7.5, 6.5));
            p.line((12.5, 6.5), (16.5, 6.5));
        }
        Glyph::Angle => {
            p.line((3.5, 16.0), (17.0, 16.0));
            p.line((3.5, 16.0), (13.5, 4.5));
            p.arc(3.5, 16.0, 8.0, -0.86, 0.86);
        }
        Glyph::Thin => {
            for (y, w) in [(5.0, 3.2), (10.0, 1.8), (15.0, 0.9)] {
                painter.line_segment(
                    [p.p(3.0, y), p.p(17.0, y)],
                    Stroke::new(p.s(w).max(1.0), color),
                );
            }
        }
        Glyph::Axes => {
            p.line((4.0, 16.0), (17.0, 16.0));
            p.line((4.0, 16.0), (4.0, 3.0));
            p.arrow_head((17.5, 16.0), vec2(1.0, 0.0));
            p.arrow_head((4.0, 2.5), vec2(0.0, -1.0));
        }
        Glyph::Eye => {
            p.arc(10.0, 17.0, 9.5, PI + 0.72, PI - 1.44);
            p.arc(10.0, 3.0, 9.5, 0.72, PI - 1.44);
            p.circle(10.0, 10.0, 2.6);
        }
        Glyph::Print => {
            // The paper in, the body, the sheet out.
            p.poly(&[(6.0, 7.5), (6.0, 3.0), (14.0, 3.0), (14.0, 7.5)], false);
            p.poly(&[(3.5, 7.5), (16.5, 7.5), (16.5, 14.0), (3.5, 14.0)], true);
            p.poly(
                &[(6.5, 12.0), (13.5, 12.0), (13.5, 17.0), (6.5, 17.0)],
                true,
            );
            p.dot(14.0, 10.0, 0.9);
        }
        // A padlock: closed, a solid body; open, an outlined one with its keyhole, the shackle
        // raised off its right leg.
        Glyph::Lock | Glyph::Unlock => {
            let locked = glyph == Glyph::Lock;
            let body = Rect::from_min_max(p.p(3.75, 9.0), p.p(16.25, 18.0));
            let (bend, right_end) = if locked { (6.0, 9.0) } else { (4.75, 6.75) };
            let mut shackle = vec![p.p(6.25, 9.0)];
            shackle.extend((0..=16).map(|k| {
                let a = PI + PI * k as f32 / 16.0;
                p.p(10.0 + 3.75 * a.cos(), bend + 3.75 * a.sin())
            }));
            shackle.push(p.p(13.75, right_end));
            painter.add(Shape::line(shackle, p.stroke));
            if locked {
                painter.rect_filled(body, p.s(1.75), color);
            } else {
                painter.rect_stroke(body, p.s(1.75), p.stroke, egui::StrokeKind::Inside);
                p.line((10.0, 12.0), (10.0, 15.0));
            }
        }
        Glyph::AutoRelations => {
            p.line((4.0, 4.0), (4.0, 16.0));
            p.line((4.0, 16.0), (16.0, 16.0));
            p.poly(&[(4.0, 10.5), (9.5, 10.5), (9.5, 16.0)], false);
            p.dot(4.0, 16.0, 1.8);
        }
        Glyph::AutoMerge => {
            p.line((3.0, 15.0), (10.0, 8.0));
            p.line((10.0, 8.0), (17.0, 15.0));
            p.dot(10.0, 8.0, 2.4);
            p.line((6.5, 4.0), (8.5, 6.0));
            p.line((13.5, 4.0), (11.5, 6.0));
        }
        Glyph::SmartGuides => {
            p.line((1.5, 15.0), (7.5, 15.0));
            p.line((4.5, 12.0), (4.5, 18.0));
            for x in [10.0, 14.5] {
                p.line((x, 15.0), (x + 2.8, 15.0));
            }
            for y in [9.5, 5.0] {
                p.line((4.5, y), (4.5, y - 2.8));
            }
        }
        Glyph::Endpoints => {
            p.line((5.0, 14.0), (15.0, 6.0));
            p.dot(5.0, 14.0, 2.2);
            p.dot(15.0, 6.0, 2.2);
        }
        Glyph::Chain => {
            p.line((2.5, 14.5), (7.0, 6.0));
            p.line((7.0, 6.0), (13.0, 14.0));
            p.line((13.0, 14.0), (17.5, 5.5));
            p.dot(7.0, 6.0, 2.2);
            p.dot(13.0, 14.0, 2.2);
        }
        Glyph::Status => {
            p.line((4.0, 15.0), (16.0, 5.0));
            p.dot(4.0, 15.0, 2.2);
            p.circle(16.0, 5.0, 2.2);
            p.line((2.0, 18.5), (6.0, 18.5));
        }
        Glyph::Inspector => {
            // "i" in a circle.
            p.circle(10.0, 10.0, 7.5);
            p.dot(10.0, 6.3, 1.2);
            p.line((10.0, 9.0), (10.0, 14.2));
        }
        Glyph::Parameters => {
            // Sliders.
            for (y, x) in [(5.0, 7.0), (10.0, 13.0), (15.0, 9.0)] {
                p.line((3.0, y), (x - 2.2, y));
                p.line((x + 2.2, y), (17.0, y));
                p.circle(x, y, 2.2);
            }
        }
        Glyph::Layers => {
            p.poly(&[(10.0, 3.0), (17.5, 7.0), (10.0, 11.0), (2.5, 7.0)], true);
            p.poly(&[(2.5, 10.5), (10.0, 14.5), (17.5, 10.5)], false);
            p.poly(&[(2.5, 14.0), (10.0, 18.0), (17.5, 14.0)], false);
        }
        Glyph::Sheets => {
            p.poly(
                &[
                    (4.5, 2.5),
                    (11.5, 2.5),
                    (15.5, 6.5),
                    (15.5, 17.5),
                    (4.5, 17.5),
                ],
                true,
            );
            p.poly(&[(11.5, 2.5), (11.5, 6.5), (15.5, 6.5)], false);
            p.line((7.0, 11.0), (13.0, 11.0));
            p.line((7.0, 14.0), (11.0, 14.0));
        }
        Glyph::Blocks => {
            // A cube.
            p.poly(
                &[
                    (10.0, 2.5),
                    (16.5, 6.0),
                    (16.5, 13.5),
                    (10.0, 17.5),
                    (3.5, 13.5),
                    (3.5, 6.0),
                ],
                true,
            );
            p.poly(&[(3.5, 6.0), (10.0, 9.8), (16.5, 6.0)], false);
            p.line((10.0, 9.8), (10.0, 17.5));
        }
        Glyph::More => {
            for x in [4.5, 10.0, 15.5] {
                p.dot(x, 10.0, 1.5);
            }
        }
        Glyph::ChevronsLeft | Glyph::ChevronsRight => {
            let s = if glyph == Glyph::ChevronsLeft {
                1.0
            } else {
                -1.0
            };
            for x in [7.5, 12.5] {
                p.poly(
                    &[(x + 2.5 * s, 5.5), (x - 2.5 * s, 10.0), (x + 2.5 * s, 14.5)],
                    false,
                );
            }
        }
        Glyph::DockLeft | Glyph::DockRight => {
            // Drawn for the right; mirrored for the left.
            let m = |x: f32| {
                if glyph == Glyph::DockLeft {
                    20.0 - x
                } else {
                    x
                }
            };
            p.poly(
                &[
                    (m(2.5), 4.0),
                    (m(17.5), 4.0),
                    (m(17.5), 16.0),
                    (m(2.5), 16.0),
                ],
                true,
            );
            p.line((m(12.5), 4.0), (m(12.5), 16.0));
            p.line((m(5.0), 10.0), (m(8.5), 10.0));
            p.arrow_head((m(10.5), 10.0), vec2(m(1.0) - m(0.0), 0.0));
        }
        Glyph::Search => {
            p.circle(8.5, 8.5, 5.0);
            p.line((12.2, 12.2), (16.5, 16.5));
        }
        Glyph::AddView => {
            p.poly(&[(3.0, 5.0), (13.0, 5.0), (13.0, 13.0), (3.0, 13.0)], true);
            p.line((6.0, 10.0), (10.0, 8.0));
            p.line((16.0, 12.5), (16.0, 18.5));
            p.line((13.0, 15.5), (19.0, 15.5));
        }
        Glyph::Symbol => {
            p.line((10.0, 2.5), (14.5, 17.0));
            p.line((14.5, 17.0), (10.0, 14.0));
            p.line((10.0, 14.0), (5.5, 17.0));
            p.line((5.5, 17.0), (10.0, 2.5));
            p.line((10.0, 2.5), (10.0, 14.0));
        }
        Glyph::Keynote => {
            let ring = [
                (6.5, 3.0),
                (13.5, 3.0),
                (17.0, 7.5),
                (13.5, 12.0),
                (6.5, 12.0),
                (3.0, 7.5),
            ];
            p.poly(&ring, true);
            p.line((8.0, 12.0), (5.0, 17.0));
            p.line((8.0, 7.5), (12.0, 7.5));
        }
        Glyph::Table => {
            p.poly(&[(3.0, 4.0), (17.0, 4.0), (17.0, 16.0), (3.0, 16.0)], true);
            p.line((3.0, 8.0), (17.0, 8.0));
            p.line((3.0, 12.0), (17.0, 12.0));
            p.line((8.0, 4.0), (8.0, 16.0));
        }
        Glyph::Cloud => {
            let ring = [
                (5.5, 7.5),
                (10.0, 5.8),
                (14.5, 7.5),
                (14.5, 12.5),
                (10.0, 14.2),
                (5.5, 12.5),
            ];
            for (i, (x, y)) in ring.into_iter().enumerate() {
                let mid = std::f32::consts::PI + i as f32 * std::f32::consts::FRAC_PI_3 + 0.6;
                let arc: Vec<(f32, f32)> = (0..=8)
                    .map(|k| {
                        let a = mid + (k as f32 / 8.0 - 0.5) * 3.4;
                        (x + 2.6 * a.cos(), y + 2.6 * a.sin())
                    })
                    .collect();
                p.poly(&arc, false);
            }
        }
        Glyph::DetailView => {
            p.circle(5.0, 14.5, 2.6);
            p.line((6.9, 12.6), (8.8, 10.7));
            p.circle(12.5, 7.0, 5.2);
            p.line((12.5, 4.6), (12.5, 9.4));
            p.line((10.1, 7.0), (14.9, 7.0));
        }
        Glyph::Move => {
            p.line((10.0, 2.5), (10.0, 17.5));
            p.line((2.5, 10.0), (17.5, 10.0));
            p.arrow_head((10.0, 2.5), vec2(0.0, -1.0));
            p.arrow_head((10.0, 17.5), vec2(0.0, 1.0));
            p.arrow_head((2.5, 10.0), vec2(-1.0, 0.0));
            p.arrow_head((17.5, 10.0), vec2(1.0, 0.0));
        }
        Glyph::Rotate => {
            // Most of a turn, with its arrow at the end.
            p.arc(10.0, 10.0, 6.0, -1.2, 5.0);
            let end = 3.8_f32;
            p.arrow_head(
                (10.0 + 6.0 * end.cos(), 10.0 + 6.0 * end.sin()),
                vec2(end.sin(), -end.cos()),
            );
            p.dot(10.0, 10.0, 1.1);
        }
        Glyph::TurnCw | Glyph::TurnCcw => {
            // Open on the right (left, mirrored), the head at the top pointing on round. (Screen
            // y runs down: a growing angle goes round clockwise.)
            let (start, sweep) = if glyph == Glyph::TurnCw {
                (0.25 * PI, 1.5 * PI)
            } else {
                (0.75 * PI, -1.5 * PI)
            };
            p.arc(10.0, 10.0, 6.0, start, sweep);
            let end = start + sweep;
            let tip = (10.0 + 6.0 * end.cos(), 10.0 + 6.0 * end.sin());
            p.chevron(tip, vec2(-end.sin(), end.cos()) * sweep.signum(), 3.0);
        }
        Glyph::ToFront | Glyph::Forward | Glyph::Backward | Glyph::ToBack => {
            // Drawn pointing up, mirrored top to bottom for the backward pair.
            let down = matches!(glyph, Glyph::Backward | Glyph::ToBack);
            let y = |y: f32| if down { 20.0 - y } else { y };
            let all_the_way = matches!(glyph, Glyph::ToFront | Glyph::ToBack);
            let tip = if all_the_way { 6.5 } else { 3.5 };
            if all_the_way {
                p.line((4.0, y(3.0)), (16.0, y(3.0)));
            }
            p.line((10.0, y(17.0)), (10.0, y(tip)));
            p.chevron(
                (10.0, y(tip)),
                vec2(0.0, if down { 1.0 } else { -1.0 }),
                4.5,
            );
        }
        Glyph::Lasso => {
            // A loop leaning a little, nearly closed at its lower left, where the rope's end
            // hangs down in an S.
            let (cx, cy, rx, ry, lean) = (11.0_f32, 8.0_f32, 6.5_f32, 4.5_f32, -0.25_f32);
            let (s, c) = lean.sin_cos();
            let n = 28;
            let mut pts: Vec<(f32, f32)> = (0..=n)
                .map(|k| {
                    let t = 2.35 + (std::f32::consts::TAU - 0.55) * k as f32 / n as f32;
                    let (x, y) = (rx * t.cos(), ry * t.sin());
                    (cx + x * c - y * s, cy + x * s + y * c)
                })
                .collect();
            pts.extend([(5.6, 13.2), (6.6, 15.0), (6.0, 16.6), (4.8, 17.6)]);
            p.poly(&pts, false);
            p.dot(7.0, 11.9, 1.3);
        }
        Glyph::Scale => {
            // The small square, the big one it grows to (open where they meet), and the
            // arrow along the diagonal between their corners.
            p.poly(&[(3.0, 11.0), (9.0, 11.0), (9.0, 17.0), (3.0, 17.0)], true);
            p.poly(
                &[
                    (3.0, 8.0),
                    (3.0, 3.0),
                    (17.0, 3.0),
                    (17.0, 17.0),
                    (12.0, 17.0),
                ],
                false,
            );
            p.line((10.5, 9.5), (14.5, 5.5));
            p.arrow_head((14.5, 5.5), vec2(0.707, -0.707));
        }
        Glyph::Array => {
            // The first copy, then fainter ones in a row.
            p.poly(&[(2.5, 7.5), (6.5, 7.5), (6.5, 12.5), (2.5, 12.5)], true);
            let faint = Pen {
                stroke: Stroke::new(p.stroke.width * 0.8, color.gamma_multiply(0.55)),
                ..pen(painter, rect, color)
            };
            faint.poly(&[(8.0, 7.5), (12.0, 7.5), (12.0, 12.5), (8.0, 12.5)], true);
            faint.poly(
                &[(13.5, 7.5), (17.5, 7.5), (17.5, 12.5), (13.5, 12.5)],
                true,
            );
        }
        Glyph::Reset => {
            p.arc(10.0, 10.5, 5.5, -2.4, 4.3);
            p.poly(&[(3.2, 4.2), (4.6, 7.2), (7.8, 6.6)], false);
        }
        Glyph::Undo | Glyph::Redo => {
            // An arrow back along a line that hooks round underneath (mirrored for redo).
            let m = |x: f32| if glyph == Glyph::Undo { x } else { 20.0 - x };
            p.poly(&[(m(7.5), 3.8), (m(3.8), 7.5), (m(7.5), 11.2)], false);
            p.line((m(4.2), 7.5), (m(11.5), 7.5));
            let sweep = if glyph == Glyph::Undo { PI } else { -PI };
            p.arc(m(11.5), 11.5, 4.0, -PI / 2.0, sweep);
            p.line((m(11.5), 15.5), (m(8.0), 15.5));
        }
        Glyph::Panels => {
            p.poly(&[(3.0, 4.5), (17.0, 4.5), (17.0, 15.5), (3.0, 15.5)], true);
            p.line((12.0, 4.5), (12.0, 15.5));
            p.line((14.0, 8.0), (15.2, 8.0));
            p.line((14.0, 10.5), (15.2, 10.5));
        }
        Glyph::Minus => p.line((5.0, 10.0), (15.0, 10.0)),
        Glyph::Plus => {
            p.line((5.0, 10.0), (15.0, 10.0));
            p.line((10.0, 5.0), (10.0, 15.0));
        }
        Glyph::ChevronDown => p.poly(&[(5.5, 8.0), (10.0, 12.5), (14.5, 8.0)], false),
        Glyph::ChevronRight => p.poly(&[(8.0, 5.5), (12.5, 10.0), (8.0, 14.5)], false),
        Glyph::View => {
            p.poly(&[(3.5, 5.0), (16.5, 5.0), (16.5, 15.0), (3.5, 15.0)], true);
            p.line((6.5, 12.0), (12.5, 8.0));
        }
        Glyph::Back => {
            p.line((4.0, 10.0), (16.0, 10.0));
            p.poly(&[(8.5, 5.5), (4.0, 10.0), (8.5, 14.5)], false);
        }
        Glyph::Delete => {
            p.line((3.5, 5.5), (16.5, 5.5));
            p.poly(&[(7.5, 5.5), (7.5, 3.5), (12.5, 3.5), (12.5, 5.5)], false);
            p.poly(&[(5.0, 5.5), (6.0, 16.5), (14.0, 16.5), (15.0, 5.5)], false);
            p.line((8.5, 8.5), (8.5, 13.5));
            p.line((11.5, 8.5), (11.5, 13.5));
        }
        Glyph::Filter => {
            // Solid, so it still reads at the rail's badge size.
            let pts: Vec<Pos2> = [
                (2.5, 3.5),
                (17.5, 3.5),
                (11.8, 10.5),
                (11.8, 16.5),
                (8.2, 14.5),
                (8.2, 10.5),
            ]
            .iter()
            .map(|(x, y)| p.p(*x, *y))
            .collect();
            painter.add(Shape::convex_polygon(pts, color, Stroke::NONE));
        }
    }
}

/// The glyph of a kind the Selection filter picks, beside its name wherever the filter is set
/// (the bar's control and its list, and the hold-S pie, #481). The
/// drawing tools' icons where there is one: Text, Fill, Block, Dimension.
pub fn pick_kind(
    painter: &egui::Painter,
    rect: Rect,
    kind: drift_edit::editor::PickKind,
    color: Color32,
) {
    use drift_edit::editor::PickKind;
    let p = pen(painter, rect, color);
    match kind {
        PickKind::Points => {
            // A point: a dot in a ring.
            p.circle(10.0, 10.0, 5.5);
            p.dot(10.0, 10.0, 2.2);
        }
        PickKind::Edges => {
            // A line running into an arc, no end points.
            p.line((3.0, 16.0), (9.0, 10.0));
            p.arc(13.0, 14.0, 5.66, -PI * 0.75, PI * 0.5);
        }
        PickKind::Areas => {
            // An empty closed outline, dashed.
            p.dashed((3.5, 4.5), (16.5, 4.5));
            p.dashed((16.5, 4.5), (16.5, 15.5));
            p.dashed((16.5, 15.5), (3.5, 15.5));
            p.dashed((3.5, 15.5), (3.5, 4.5));
        }
        PickKind::Fills => tool(painter, rect, ToolKind::Fill, color),
        PickKind::Blocks => tool(painter, rect, ToolKind::Block, color),
        PickKind::Text => tool(painter, rect, ToolKind::Text, color),
        PickKind::Annotations => tool(painter, rect, ToolKind::Dimension, color),
    }
}

/// A full-width toolbar row: icon, name and (dimmed, at the right) shortcut key.
pub fn tool_row(
    ui: &mut egui::Ui,
    selected: bool,
    label: &str,
    key: Option<&str>,
    draw: impl FnOnce(&egui::Painter, Rect, Color32),
) -> egui::Response {
    tool_row_sized(ui, 24.0, selected, label, key, draw)
}

/// [`tool_row`] at a height (the rail's rows are shorter in a short window).
pub fn tool_row_sized(
    ui: &mut egui::Ui,
    height: f32,
    selected: bool,
    label: &str,
    key: Option<&str>,
    draw: impl FnOnce(&egui::Painter, Rect, Color32),
) -> egui::Response {
    let size = vec2(ui.available_width(), height);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let enabled = ui.is_enabled();
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, enabled, selected, label)
    });
    let dark = ui.visuals().dark_mode;
    let accent = crate::theme::accent(dark);
    let n = crate::theme::neutrals(dark);
    // The current tool: a soft accent fill, its icon in the accent and the accent bar (never
    // a solid accent block).
    let (bg, fg, weak) = if selected {
        (Some(crate::theme::accent_soft(dark)), n.text, n.secondary)
    } else if response.is_pointer_button_down_on() {
        (
            Some(ui.visuals().widgets.active.bg_fill),
            ui.visuals().strong_text_color(),
            ui.visuals().weak_text_color(),
        )
    } else if response.hovered() {
        (
            Some(ui.visuals().widgets.hovered.bg_fill),
            ui.visuals().strong_text_color(),
            ui.visuals().weak_text_color(),
        )
    } else {
        (None, ui.visuals().text_color(), n.secondary)
    };
    let painter = ui.painter();
    if let Some(bg) = bg {
        painter.rect_filled(rect, crate::theme::radius::CONTROL, bg);
    }
    // The current one also has a bar at its left edge, so it doesn't rest on colour alone.
    if selected {
        let bar = Rect::from_min_size(rect.left_top() + vec2(0.0, 4.0), vec2(2.0, height - 8.0));
        painter.rect_filled(bar, 1.0, accent);
    }
    let icon = Rect::from_center_size(
        egui::pos2(rect.left() + 17.0, rect.center().y),
        Vec2::splat(18.0),
    );
    draw(painter, icon, if selected { accent } else { fg });
    // Text is centred on its ink (cap height), not its line box, so capitals and the key
    // letter sit on the row's middle.
    let centred = |g: &std::sync::Arc<egui::Galley>| rect.center().y - g.mesh_bounds.center().y;
    let mut right = rect.right() - 9.0;
    if let Some(key) = key {
        let g = painter.layout_no_wrap(
            key.to_owned(),
            egui::FontId::proportional(crate::theme::size::CAPTION),
            weak,
        );
        right -= g.size().x;
        let y = centred(&g);
        painter.galley(egui::pos2(right, y), g, weak);
        right -= 6.0;
    }
    let left = rect.left() + 34.0;
    let mut job = egui::text::LayoutJob::single_section(
        label.to_owned(),
        egui::TextFormat {
            font_id: egui::FontId::proportional(crate::theme::size::BODY),
            color: fg,
            ..Default::default()
        },
    );
    job.wrap.max_width = (right - left).max(10.0);
    job.wrap.max_rows = 1;
    let g = painter.layout_job(job);
    let y = centred(&g);
    painter.galley(egui::pos2(left, y), g, fg);
    response
}

/// A tile on the slim tool rail: the icon alone (18 pt), centred. The current tool's is on a
/// soft accent fill with its icon in the accent and an accent bar at its left edge. `label`
/// names it for accessibility (screen readers and UI tests).
pub fn tool_tile(
    ui: &mut egui::Ui,
    size: Vec2,
    selected: bool,
    label: &str,
    draw: impl FnOnce(&egui::Painter, Rect, Color32),
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let enabled = ui.is_enabled();
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, enabled, selected, label)
    });
    let dark = ui.visuals().dark_mode;
    let accent = crate::theme::accent(dark);
    let (bg, fg) = if selected {
        (Some(crate::theme::accent_soft(dark)), accent)
    } else if response.is_pointer_button_down_on() {
        (
            Some(ui.visuals().widgets.active.bg_fill),
            ui.visuals().strong_text_color(),
        )
    } else if response.hovered() {
        (
            Some(ui.visuals().widgets.hovered.bg_fill),
            ui.visuals().strong_text_color(),
        )
    } else {
        (None, ui.visuals().text_color())
    };
    let painter = ui.painter();
    // (A pixel of air above and below, so neighbours' fills never touch.)
    let tile = rect.shrink2(vec2(0.0, 1.0));
    if let Some(bg) = bg {
        painter.rect_filled(tile, crate::theme::radius::CONTROL, bg);
    }
    if selected {
        let bar = Rect::from_min_max(
            tile.left_top() + vec2(0.0, 4.0),
            tile.left_bottom() + vec2(2.0, -4.0),
        );
        painter.rect_filled(bar, 1.0, accent);
    }
    let icon = Rect::from_center_size(rect.center(), Vec2::splat(18.0));
    draw(painter, icon, fg);
    response
}

pub fn button(
    ui: &mut egui::Ui,
    size: f32,
    selected: bool,
    label: &str,
    draw: impl FnOnce(&egui::Painter, Rect, Color32),
) -> egui::Response {
    // A square icon button: a neutral tile with an accent icon when `selected`, a soft hover
    // otherwise. `label` names it for accessibility (screen readers and UI tests).
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::click());
    let enabled = ui.is_enabled();
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, enabled, selected, label)
    });
    paint_tile(ui, rect, &response, selected, size, draw);
    response
}

/// An icon button that switches `on` when clicked, with the look of an unselected
/// [`button`] (the icon itself shows the state). It tells assistive tech its state once,
/// as it is after the click.
pub fn toggle(
    ui: &mut egui::Ui,
    size: f32,
    on: &mut bool,
    label: &str,
    draw: impl FnOnce(&egui::Painter, Rect, Color32, bool),
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::click());
    if response.clicked() {
        *on = !*on;
    }
    let enabled = ui.is_enabled();
    let state = *on;
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, enabled, state, label)
    });
    paint_tile(ui, rect, &response, false, size, |p, r, c| {
        draw(p, r, c, state)
    });
    response
}

/// An icon button's tile and icon.
fn paint_tile(
    ui: &egui::Ui,
    rect: Rect,
    response: &egui::Response,
    selected: bool,
    size: f32,
    draw: impl FnOnce(&egui::Painter, Rect, Color32),
) {
    let dark = ui.visuals().dark_mode;
    let accent = crate::theme::accent(dark);
    // On: a neutral raised tile with the icon in the accent (never a solid accent block).
    let (bg, fg) = if selected {
        let fill = if response.hovered() {
            ui.visuals().widgets.hovered.bg_fill
        } else {
            ui.visuals().widgets.inactive.bg_fill
        };
        (Some(fill), accent)
    } else if response.is_pointer_button_down_on() {
        (
            Some(ui.visuals().widgets.active.bg_fill),
            ui.visuals().strong_text_color(),
        )
    } else if response.hovered() {
        (
            Some(ui.visuals().widgets.hovered.bg_fill),
            ui.visuals().strong_text_color(),
        )
    } else {
        (None, ui.visuals().text_color())
    };
    if let Some(bg) = bg {
        ui.painter()
            .rect_filled(rect, crate::theme::radius::CONTROL, bg);
    }
    let inner = rect.shrink(size * 0.2);
    draw(ui.painter(), inner, fg);
}
