//! Keep or Once (#925): whether the relation buttons add a relation, or only move the picks
//! into place and store nothing. One switch for the quick bar, the Inspector, the canvas
//! menu and the pie; Alt+click on a relation does the other. (See `drift_edit::align::once`
//! for how it is made.)

use crate::*;
use drift_edit::align::Aligned;

/// Fix moves nothing, so it is always kept.
pub(crate) const FIX: &str = "Fix";

/// The switch's tooltips.
pub(crate) const KEEP_ABOUT: &str = "The relation stays on the drawing.";
pub(crate) const ONCE_ABOUT: &str = "Moves the picks into place and stores no relation. \
     Alt+click a relation for the other.";

/// What a relation made once does, in a sentence, for its tooltip (`points`: between points).
pub(crate) fn once_about(label: &str, points: bool) -> &'static str {
    match label {
        "Parallel" => "Turns it parallel to the one picked last.",
        "Perpendicular" => "Turns it square to the one picked last.",
        "Collinear" => "Puts it on the line picked last.",
        "Horizontal" if points => "Moves each point level with the last one.",
        "Horizontal" => "Turns each picked line level, the last one too.",
        "Vertical" if points => "Moves each point directly above or below the last one.",
        "Vertical" => "Turns each picked line upright, the last one too.",
        "Coincident" => "Moves each point onto the last one. They aren't joined.",
        "Midpoint" => "Moves the first pick, so the point is at the line's middle.",
        "On curve" => "Moves it to the nearest place on the curve, or the curve to the point.",
        "Tangent" => "Slides it until it just touches. Where they meet, it turns instead.",
        "Concentric" => "Moves it onto the last one's centre.",
        "Equal" => "Gives it the last one's size. In a shape, only the clicked side changes.",
        "Coradial" => "Gives it the last one's centre and radius.",
        "Symmetric" => {
            "The point picked last and the line stay. The other goes to its mirror image."
        }
        _ => "Moves the picks into place, and keeps no relation.",
    }
}

/// What is said where the picks were in place already.
fn already(label: &str) -> &'static str {
    match label {
        "Parallel" => "Already parallel",
        "Perpendicular" => "Already square to it",
        "Collinear" => "Already on that line",
        "Horizontal" => "Already level",
        "Vertical" => "Already upright",
        "Equal" => "Already equal",
        "Tangent" => "Already tangent",
        "Concentric" => "Already concentric",
        _ => "Already there",
    }
}

impl DriftApp {
    /// The relations offered for the picks, by name: to add, or with the switch on Once to
    /// make once (and Fix, which is always added).
    pub(crate) fn relations_offered(&mut self) -> Vec<&'static str> {
        let d = &mut self.drawing;
        let keep = d.pick_memo.relations(&d.editor);
        if !self.relate_once {
            return keep;
        }
        let mut labels = d.pick_memo.once(&d.editor).labels;
        labels.extend(keep.into_iter().filter(|l| *l == FIX));
        labels
    }

    /// Whether the Keep and Once switch shows: a relation it changes is offered either way.
    /// (Either way, or there would be no way back from the one with none.)
    pub(crate) fn relate_switch_shows(&mut self) -> bool {
        let d = &mut self.drawing;
        d.pick_memo.relations(&d.editor).iter().any(|l| *l != FIX)
            || !d.pick_memo.once(&d.editor).labels.is_empty()
    }

    /// Make the relation called `label` between the picks: kept or once, as the switch says
    /// (`flip`: the other).
    pub(crate) fn apply_relation(&mut self, label: &str, flip: bool, now: f64) {
        if label == FIX || self.relate_once == flip {
            // (Offered by name: what it adds is found now.)
            let options = self.drawing.editor.relation_options();
            match options.iter().find(|o| o.label == label) {
                Some(option) => {
                    self.apply_constraint_option(option, false, now);
                }
                None => self.set_status(format!("{label} doesn't fit this selection"), true, now),
            }
            return;
        }
        match self.drawing.editor.relate_once(label) {
            Ok(Aligned::Moved) => {}
            Ok(Aligned::Already) => self.set_status(already(label).into(), false, now),
            Err(refused) => self.set_status(format!("{label}: {}", refused.why), true, now),
        }
    }

    /// The end of a relation's tooltip: what Alt+click does. (None for Fix.)
    pub(crate) fn relation_flip_tip(&self, label: &str) -> Option<&'static str> {
        (label != FIX).then_some(if self.relate_once {
            "Alt+click: keep it."
        } else {
            "Alt+click: once."
        })
    }

    /// What the relation called `label` does with what is picked, with the switch on Once.
    pub(crate) fn once_tip(&self, label: &str) -> &'static str {
        let ed = &self.drawing.editor;
        let first = ed.selection.first().and_then(|id| ed.doc.get(*id));
        once_about(label, first.is_some_and(|e| e.kind.is_point()))
    }

    /// The tooltip of a relation's button in the Inspector and the canvas menu.
    pub(crate) fn relation_tip(&self, label: &str) -> Option<String> {
        let about = if self.relate_once && label != FIX {
            Some(self.once_tip(label).to_owned())
        } else {
            let role = self.drawing.editor.relation_role(label);
            role.map(|r| format!("{r}."))
        };
        match (about, self.relation_flip_tip(label)) {
            (Some(about), Some(flip)) => Some(format!("{about} {flip}")),
            (about, flip) => about.or(flip.map(str::to_owned)),
        }
    }
}
