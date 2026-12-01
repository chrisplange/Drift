//! Modify operations on the document: trim, extend, split, fillet, chamfer, offset, mirror and
//! patterns. Each is one undoable step that is solved and committed, or refused with a reason.

use std::collections::BTreeSet;

use drift_core::{ConstraintId, EntityId};

use crate::editor::EditError;

mod array;
mod corners;
mod mirror;
mod offset;
mod trim;

pub use array::{ARRAY_PREVIEW_MAX, ArrayRequest, Arrayed};
pub(crate) use corners::fillet_reaches;
pub use corners::{Arm, ChamferInfo, FilletInfo, Reach, Run, corner_angle, fillet_geometry};
pub use drift_geom::offsets::OffsetPiece;
pub use mirror::{MirrorAxis, Mirrored, reflect_about, reflect_shape};
pub use offset::move_offset;
pub use trim::{Area, Cut, CuttingSet, TrimBy, piece};

fn invalid(msg: impl Into<String>) -> EditError {
    EditError::Invalid(msg.into())
}

/// An error at one of several corners names that corner.
fn at_corner(corners: &[EntityId], p: EntityId, e: EditError) -> EditError {
    match e {
        EditError::Invalid(why) if corners.len() > 1 => invalid(format!("at {p}: {why}")),
        e => e,
    }
}

/// How far off a constraint may be and still count as met: a share of a quarter of its part's
/// size, as `drift_solver::unmet` reads it (a sine, for angles).
const UNMET: f64 = 1e-7;

/// The constraints in a document before an edit, and those it didn't meet already; and the
/// leader tips on curves, and where they were (#460).
struct ConstraintState {
    all: BTreeSet<ConstraintId>,
    unmet: std::collections::HashSet<ConstraintId>,
    tips: Vec<crate::tips::Tip>,
}

/// What fillets that took a side whole did beyond the rounding, for the notice.
#[derive(Default)]
struct Said {
    /// Radii made driven, as the arc's tangency to the curve it runs on into sets its size.
    driven: usize,
    /// Leader tips moved from a taken side onto its arc.
    moved: usize,
    /// The annotations that kept a taken side (as construction).
    kept_for: Vec<&'static str>,
}

impl Said {
    /// Add what was done to the notice the edit left, if anything.
    fn tell(self, out: &mut crate::editor::Outbox) {
        let plural = |n: usize, one: &str, many: &str| {
            if n == 1 {
                one.to_string()
            } else {
                format!("{n} {many}")
            }
        };
        let mut parts = Vec::new();
        if self.moved > 0 {
            parts.push(format!(
                "moved {} from the side it took onto the arc",
                plural(self.moved, "a leader", "leaders")
            ));
        }
        if !self.kept_for.is_empty() {
            let names: Vec<String> = self.kept_for.iter().map(|n| n.to_lowercase()).collect();
            parts.push(format!(
                "kept the side it took as construction, for the {} on it",
                names.join(" and ")
            ));
        }
        if self.driven > 0 {
            parts.push(format!(
                "made {} driven, so the arc follows the drawing and stays smooth where it runs on",
                plural(self.driven, "the radius", "radii")
            ));
        }
        if parts.is_empty() {
            return;
        }
        let said = format!("Fillet {}", parts.join("; "));
        out.info = Some(match out.info.take() {
            Some(before) => format!("{before}. {said}"),
            None => said,
        });
    }
}

#[cfg(test)]
mod tests;
