//! Where a section cuts, as it is shown and moved: a length people say, a line across the views
//! that see its plane edge-on, and a pane through the model itself.

use drift_core::{DVec2, DVec3};

use super::{Frame, Placed, Side, ViewSet};

/// A section's cut through a model of some size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cut {
    pub side: Side,
    /// How deep the model is the way the section looks, in millimetres.
    pub depth: f64,
}

/// A cut seen edge-on in a view, in the views' millimetres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CutLine {
    pub a: DVec2,
    pub b: DVec2,
    /// The way to the section's looker, on the sheet: what is on this side of the line is cut
    /// away. A unit vector.
    pub toward: DVec2,
}

/// A flat pane through the model, in the file's units from the model's middle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pane {
    pub middle: DVec3,
    /// Half of each of its sides.
    pub half: [DVec3; 2],
    /// One millimetre of the views towards the section's looker.
    pub toward: DVec3,
}

impl Pane {
    /// A corner: `by` is −1 or 1 along each side.
    pub fn corner(&self, by: [f64; 2]) -> DVec3 {
        self.middle + self.half[0] * by[0] + self.half[1] * by[1]
    }
}

impl Cut {
    /// The cut of the section `side` in a model of `size`: none for a view that isn't a section,
    /// or a model with no depth that way.
    pub fn new(side: Side, size: DVec3) -> Option<Cut> {
        let depth = size.dot(side.camera().toward.abs());
        (side.is_section() && depth > 0.0 && depth.is_finite()).then_some(Cut { side, depth })
    }

    /// Whether it cuts level, and so is said as a height.
    pub fn is_level(&self) -> bool {
        self.side == Side::SectionPlan
    }

    /// The length people say for a cut `through` the model (0 to 1, away from the looker): a
    /// level one's height above the bottom, the others' distance in from the side they are seen
    /// from.
    pub fn length(&self, through: f64) -> f64 {
        let through = through.clamp(0.0, 1.0);
        self.depth
            * if self.is_level() {
                1.0 - through
            } else {
                through
            }
    }

    /// How far through the model a cut of that length is.
    pub fn through(&self, length: f64) -> f64 {
        let through = (length / self.depth).clamp(0.0, 1.0);
        if self.is_level() {
            1.0 - through
        } else {
            through
        }
    }

    /// Where its plane is from the model's middle, towards the looker.
    pub fn offset(&self, through: f64) -> f64 {
        self.depth * (0.5 - through.clamp(0.0, 1.0))
    }

    /// The cut as `view` shows it, if that sees its plane edge-on: a line right across the view
    /// and `over` beyond it at each end.
    pub fn line(&self, through: f64, view: &Placed, over: f64) -> Option<CutLine> {
        if view.side == Side::Isometric || view.side == self.side {
            return None;
        }
        let toward = self.side.camera().toward;
        let camera = view.side.camera();
        if toward.dot(camera.toward).abs() > 0.5 {
            return None;
        }
        let toward = camera.flat(toward).normalize_or_zero();
        let along = toward.perp();
        let half = view.bounds.size() * 0.5;
        // (`over` may be less than nothing, for a line that stops short: never to nothing.)
        let across = along.x.abs() * half.x + along.y.abs() * half.y;
        let reach = (across + over).max(across * 0.25);
        let middle = view.bounds.center() + toward * self.offset(through);
        Some(CutLine {
            a: middle - along * reach,
            b: middle + along * reach,
            toward,
        })
    }

    /// Where a cut that was `from` through the model is once dragged `by`, where `toward` is
    /// how far a millimetre towards the looker goes in what it is dragged over (a view on the
    /// sheet, a picture of the model), in the units of `by`. None where that is nothing: the
    /// plane is seen flat on.
    pub fn moved(&self, from: f64, toward: DVec2, by: DVec2) -> Option<f64> {
        let long = toward.length_squared();
        if !(long > 1e-12 && long.is_finite()) {
            return None;
        }
        let nearer = by.dot(toward) / long;
        Some((from.clamp(0.0, 1.0) - nearer / self.depth).clamp(0.0, 1.0))
    }

    /// [`Cut::moved`], to the nearest `step` of its length (none for a step of 0). Its ends are
    /// reached whatever the step.
    pub fn moved_by_steps(&self, from: f64, toward: DVec2, by: DVec2, step: f64) -> Option<f64> {
        let through = self.moved(from, toward, by)?;
        if !(step > 0.0 && step.is_finite()) || through <= 0.0 || through >= 1.0 {
            return Some(through);
        }
        let length = (self.length(through) / step).round() * step;
        Some(self.through(length))
    }
}

/// How a set of views has the model: its size as it is turned, and where that is in the file.
/// Enough to say where a cut's pane is, without the views themselves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Framing {
    size: DVec3,
    frame: Frame,
}

impl ViewSet {
    pub fn framing(&self) -> Framing {
        Framing {
            size: self.size,
            frame: self.frame,
        }
    }
}

impl Framing {
    /// A direction or a distance in the views' millimetres, in the file's units and axes.
    fn in_file(&self, v: DVec3) -> DVec3 {
        self.frame.turn.undone(v) / self.frame.unit_mm
    }

    /// Where a point of the file is in the views' millimetres, from the middle of the model as
    /// it is turned: just where the views, and what cuts them, have it.
    pub fn placed(&self, p: DVec3) -> DVec3 {
        self.frame.place(p)
    }

    /// A direction of the file, as the views have it.
    pub fn turned(&self, v: DVec3) -> DVec3 {
        self.frame.turn.apply(v)
    }

    /// The model's size as the views have it, in millimetres.
    pub fn size(&self) -> DVec3 {
        self.size
    }

    /// The pane a cut `through` the model lies in, `margin` times the model's size across.
    pub fn pane(&self, cut: &Cut, through: f64, margin: f64) -> Pane {
        let camera = cut.side.camera();
        let half = self.size * 0.5 * margin;
        let middle = camera.toward * cut.offset(through);
        Pane {
            // (A model turned askew has its box's middle off its own.)
            middle: self.in_file(middle + self.frame.off),
            half: [
                self.in_file(camera.right * half.dot(camera.right.abs())),
                self.in_file(camera.up * half.dot(camera.up.abs())),
            ],
            toward: self.in_file(camera.toward),
        }
    }
}
