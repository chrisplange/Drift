//! An angle by three points (#805) as it is made: which points can have one, and which of the two
//! angles there it is.

use drift_core::{
    AnnotationRef, Constraint, ConstraintId, DVec2, DimNote, DraftStyle, EntityId, ExtensionLines,
    SheetAnnotation, SheetAnnotationId, SheetId, StyleOverride, Tolerance,
};

use crate::editor::{EditError, Editor};

/// The two angles about one corner with sides one way (or all but): 0° and once round.
const ONE_WAY: &str = "Its sides are one way: the other angle is once round";

/// A formula that sets an angle sets that one.
const BY_FORMULA: &str = "A formula sets this angle: type a value first";

impl Editor {
    /// Why an angle by three points can't have the point `id`, and what to do instead with the
    /// Dimension tool. The file has the angle as lines to its points (see `drift_io`'s
    /// `point_angles`), which what makes these would pull apart.
    pub fn no_angle_at(&self, id: EntityId) -> Option<(String, &'static str)> {
        let lines = "use Single and click two of its lines";
        let (whose, instead) = if self.doc.is_block_ref(id) {
            ("a block copy's", lines)
        } else if self.is_build(id) {
            ("a wall's", "use Single and click two faces")
        } else if self.offset_of(id).is_some() {
            ("an offset's", lines)
        } else if self.array_of(id).is_some() {
            ("an array's", lines)
        } else if self.sweep_of(id).is_some() {
            ("a sweep's", lines)
        } else {
            return None;
        };
        let why = format!("An angle by three points can't use {whose} points");
        Some((why, instead))
    }

    /// Whether `p` is at `corner`, where a side has no way to point.
    pub(crate) fn at_the_corner(&self, corner: EntityId, p: EntityId) -> bool {
        let (Ok(c), Ok(q)) = (self.doc.point(corner), self.doc.point(p)) else {
            return true;
        };
        p == corner || c.distance(q) <= drift_core::tolerance::same(c.abs().max_element())
    }

    /// Why `c` can't be added, if it is an angle by three points that can't be on them.
    pub fn no_point_angle(&self, c: &Constraint) -> Option<String> {
        let Constraint::PointAngle { at, a, b, .. } = *c else {
            return None;
        };
        if let Some((why, _)) = [at, a, b].iter().find_map(|p| self.no_angle_at(*p)) {
            return Some(why);
        }
        let shut = [a, b].iter().any(|p| self.at_the_corner(at, *p));
        shut.then(|| AT_CORNER.to_owned())
    }

    /// Dimension the other angle at the corner of an angle by three points: the rest of the turn.
    /// Nothing moves. One undoable step.
    pub fn other_angle(&mut self, id: ConstraintId) -> Result<(), EditError> {
        let refused = |why: &str| Err(EditError::Invalid(why.into()));
        let (Some(c), Some(now)) = (self.doc.constraint(id).copied(), self.dimension_value(id))
        else {
            return refused("it is gone");
        };
        if self.doc.expression(id).is_some() {
            return refused(BY_FORMULA);
        }
        let Some(other) = turned_round(c, now) else {
            return refused(ONE_WAY);
        };
        let of = AnnotationRef::Dimension(id);
        let (style, own) = (self.doc.draft_style_for(of), self.doc.style_override(of));
        self.doc.begin();
        let set = self.doc.set_constraint(id, other);
        if let Err(e) = set {
            self.doc.rollback();
            self.sync();
            return Err(EditError::Invalid(e.to_string()));
        }
        // (The two are opposite ways from the corner, and the label with each.)
        if let Some(label) = self.doc.placement(id) {
            let _ = self.doc.set_placement(id, -label);
        }
        if let Some(note) = self.doc.dim_note(id).cloned() {
            self.doc.set_dim_note(id, Some(note_round(note)));
        }
        self.doc.set_style_override(of, ends_round(own, &style));
        self.commit(OTHER_ANGLE);
        Ok(())
    }

    /// [`other_angle`](Self::other_angle) of a sheet's own dimension.
    pub fn other_sheet_angle(
        &mut self,
        sheet: SheetId,
        id: SheetAnnotationId,
    ) -> Result<(), EditError> {
        let Some(SheetAnnotation::Dimension {
            port,
            measure,
            label,
            spot,
            note,
            look,
        }) = self.doc.sheet_annotation(sheet, id).cloned()
        else {
            return Err(EditError::Invalid("it is gone".into()));
        };
        let now = drift_solver::measure(&self.doc, &measure).unwrap_or(0.0);
        let Some(measure) = turned_round(measure, now) else {
            return Err(EditError::Invalid(ONE_WAY.into()));
        };
        let look = ends_round(look, &look.apply(&self.doc.draft_style()));
        let other = SheetAnnotation::Dimension {
            port,
            measure,
            label: label.map(|l| -l),
            spot,
            note: note_round(note),
            look,
        };
        self.set_sheet_annotation(sheet, id, other, OTHER_ANGLE)
    }

    /// Whether [`other_angle`](Self::other_angle) can be had of `id`.
    pub fn has_other_angle(&self, id: ConstraintId) -> bool {
        let is = matches!(self.doc.constraint(id), Some(Constraint::PointAngle { .. }));
        is && self.doc.expression(id).is_none()
    }
}

/// Said of a side point where the corner is.
pub(crate) const AT_CORNER: &str = "That point is at the corner: pick one away from it";

/// The command, and its undo step.
pub const OTHER_ANGLE: &str = "Dimension the other angle";

/// The angle about a point that `at` is in, of the two between the ways to `a` and `b` from the
/// corner.
pub(crate) fn angle_with(
    ed: &Editor,
    [corner, a, b]: [EntityId; 3],
    at: DVec2,
) -> Option<Constraint> {
    let c = ed.doc.point(corner).ok()?;
    let turn = |to: DVec2| {
        let from = ed.doc.point(a).ok()? - c;
        let turn = from.perp_dot(to - c).atan2(from.dot(to - c)).to_degrees();
        Some(drift_core::constraint::full_turn(turn))
    };
    let (sweep, pointer) = (turn(ed.doc.point(b).ok()?)?, turn(at)?);
    let (a, b) = if at == c || pointer <= sweep {
        (a, b)
    } else {
        (b, a)
    };
    Some(Constraint::PointAngle {
        at: corner,
        a,
        b,
        degrees: 0.0,
    })
}

/// The rest of the turn from an angle about a point that is `now`: `None` where the two are 0° and
/// once round, which reads 0° too.
fn turned_round(c: Constraint, now: f64) -> Option<Constraint> {
    let Constraint::PointAngle { at, a, b, .. } = c else {
        return None;
    };
    let degrees = 360.0 - now;
    (now > 1e-6 && degrees > 1e-6).then_some(Constraint::PointAngle {
        at,
        a: b,
        b: a,
        degrees,
    })
}

/// A dimension's texts on the rest of the turn: what it may be over by, that may be under.
fn note_round(note: DimNote) -> DimNote {
    let tolerance = match note.tolerance {
        Tolerance::Deviation { upper, lower } => Tolerance::Deviation {
            upper: lower,
            lower: upper,
        },
        Tolerance::Limits { upper, lower } => Tolerance::Limits {
            upper: lower,
            lower: upper,
        },
        same => same,
    };
    DimNote { tolerance, ..note }
}

/// A dimension's own settings `own` with what differs from end to end the other way round, its ends
/// having changed places; it is drawn in `style` with them.
fn ends_round(mut own: StyleOverride, style: &DraftStyle) -> StyleOverride {
    if let Some(far) = style.arrow_far.filter(|far| *far != style.arrow) {
        (own.arrow, own.arrow_far) = (Some(far), Some(style.arrow));
    }
    match style.extensions {
        ExtensionLines::Start => own.extensions = Some(ExtensionLines::End),
        ExtensionLines::End => own.extensions = Some(ExtensionLines::Start),
        ExtensionLines::Both | ExtensionLines::None => {}
    }
    own
}
