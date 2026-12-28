//! Which way round a model is seen: the turn from the file's axes to the views', where the
//! front is towards −Y and up is Z.

use drift_core::DVec3;

use super::{Camera, Side};

/// Directions this near to one of the axes (0.06°, as a cosine) are along it: a file's rounding
/// may set a square face that far off.
const SQUARE: f64 = 1.0 - 5e-7;

/// A turn of the model. Quarter turns are exact, so they move the vertices without rounding and
/// the views are the same whichever way the file had the model.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Turn {
    /// The views' X, Y and Z, in the file's axes.
    axes: [DVec3; 3],
}

impl Turn {
    /// As a file with Z up has it.
    pub const NONE: Turn = Turn {
        axes: [DVec3::X, DVec3::Y, DVec3::Z],
    };

    /// As a file with Y up has it.
    pub const Y_UP: Turn = Turn {
        axes: [DVec3::X, DVec3::NEG_Z, DVec3::Y],
    };

    /// How files of this name's type mostly are: OBJ files have Y up (Blender's exporter turns
    /// them so), STL files Z.
    pub fn usual(name: &str) -> Turn {
        if name.to_ascii_lowercase().ends_with(".obj") {
            Turn::Y_UP
        } else {
            Turn::NONE
        }
    }

    /// The views' X, Y and Z, in the file's axes, as a drawing's record keeps them.
    pub fn axes(&self) -> [DVec3; 3] {
        self.axes
    }

    /// The turn that has these: unit vectors, square to each other.
    pub fn from_axes(axes: [DVec3; 3]) -> Self {
        Turn { axes }
    }

    /// A direction in the file, as the views have it.
    pub fn apply(&self, v: DVec3) -> DVec3 {
        DVec3::from_array(self.axes.map(|a| a.dot(v)))
    }

    /// A direction in the views, as the file has it.
    pub fn undone(&self, v: DVec3) -> DVec3 {
        let [x, y, z] = self.axes;
        x * v.x + y * v.y + z * v.z
    }

    /// A camera placed about the views' axes, in the file's.
    pub fn camera(&self, c: Camera) -> Camera {
        Camera {
            right: self.undone(c.right),
            up: self.undone(c.up),
            toward: self.undone(c.toward),
        }
    }

    /// Whether it is made of quarter turns alone.
    pub fn is_square(&self) -> bool {
        self.axes.iter().all(|a| square(*a) == Some(*a))
    }

    /// Turned so what looks along `toward` (in the views now) is the front. What is up stays
    /// up; the top and the bottom come round as their own views show them.
    #[must_use]
    pub fn facing(&self, toward: DVec3) -> Turn {
        let toward = square(toward).unwrap_or_else(|| toward.normalize_or(DVec3::NEG_Y));
        let up = if toward.z.abs() < 0.94 {
            DVec3::Z
        } else {
            DVec3::Y * toward.z.signum()
        };
        let up = (up - toward * up.dot(toward)).normalize();
        Turn {
            axes: [up.cross(toward), -toward, up].map(|v| self.undone(v)),
        }
        .settled()
    }

    /// Turned so this side is the front.
    #[must_use]
    pub fn from_side(&self, side: Side) -> Turn {
        self.facing(side.camera().toward)
    }

    /// Turned upright by a quarter, as seen from the front.
    #[must_use]
    pub fn rolled(&self, clockwise: bool) -> Turn {
        let [x, y, z] = self.axes;
        Turn {
            axes: if clockwise { [z, y, -x] } else { [-z, y, x] },
        }
    }

    /// Turned clockwise by `angle`, as seen from the front.
    #[must_use]
    pub(super) fn rolled_by(&self, angle: f64) -> Turn {
        let [x, y, z] = self.axes;
        let (sin, cos) = angle.sin_cos();
        Turn {
            axes: [x * cos + z * sin, y, z * cos - x * sin],
        }
        .settled()
    }

    /// Exactly square, if it is as good as that.
    fn settled(self) -> Turn {
        match self.axes.map(square) {
            [Some(x), Some(y), Some(z)] => Turn { axes: [x, y, z] },
            _ => self,
        }
    }
}

/// The axis a unit vector is along, if it is along one.
pub(super) fn square(v: DVec3) -> Option<DVec3> {
    [DVec3::X, DVec3::Y, DVec3::Z]
        .into_iter()
        .find(|a| a.dot(v).abs() > SQUARE)
        .map(|a| a * a.dot(v).signum())
}
