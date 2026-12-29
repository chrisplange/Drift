//! Keep or Once (#925): whether the relation buttons add a relation, or only move the picks
//! into place and store nothing. One switch for the quick bar, the Inspector, the canvas
//! menu and the pie; Alt+click on a relation does the other. (See `drift_edit::align::once`
//! for how it is made.)

use crate::*;
use drift_edit::align::Aligned;
use drift_edit::align::once::UNFIT;
use drift_edit::editor::OncePicked;

/// Fix moves nothing, so it is always kept.
pub(crate) const FIX: &str = "Fix";

/// The switch's tooltips.
pub(crate) const KEEP_ABOUT: &str = "The relation stays on the drawing.";
pub(crate) const ONCE_ABOUT: &str = "Moves the picks into place and stores no relation. \
     Alt+click a relation for the other.";

/// Fix's tooltip, whatever the switch says.
const FIX_ABOUT: &str = "Holds what is picked where it is. Always kept.";

/// What a relation made once does with what is `picked`, for its tooltip.
fn once_about(label: &str, picked: OncePicked) -> String {
    let about = match label {
        "Parallel" => "Turns it parallel to the one picked last.",
        "Perpendicular" => "Turns it square to the one picked last.",
        "Collinear" => "Puts it on the line picked last.",
        "Horizontal" if picked.points => "Moves each point level with the last one.",
        "Horizontal" if picked.level_one => "Turns it level.",
        "Horizontal" if picked.level_shape => "Turns each one level, the last one too.",
        "Horizontal" => "Turns each picked line level, the last one too.",
        "Vertical" if picked.points => "Moves each point directly above or below the last one.",
        "Vertical" if picked.level_one => "Turns it upright.",
        "Vertical" if picked.level_shape => "Turns each one upright, the last one too.",
        "Vertical" => "Turns each picked line upright, the last one too.",
        "Coincident" => "Moves each point onto the last one. They aren't joined.",
        "Midpoint" => "Moves the first pick, so the point is at the line's middle.",
        "On curve" => "Moves it to the nearest place on the curve, or the curve to the point.",
        "Tangent" => "Slides it until it just touches. Where they meet, it turns instead.",
        "Concentric" => "Moves it onto the last one's centre.",
        "Equal" if picked.rounds => "Gives it the last one's size.",
        "Equal" => "Gives it the last one's size. In a shape, only the clicked side changes.",
        "Coradial" => "Gives it the last one's centre and radius.",
        "Symmetric" => {
            "The point picked last and the line stay. The other goes to its mirror image."
        }
        _ => "Moves the picks into place, and keeps no relation.",
    };
    // What is still to be clicked, or it is refused.
    let of_lines = matches!(label, "Horizontal" | "Vertical") && !picked.points;
    let wanted = match label {
        "Symmetric" if !picked.stays || !picked.point_clicked => "point",
        _ if !picked.stays && !of_lines => "one",
        _ => return about.to_owned(),
    };
    format!("{about} None was picked last: Shift-click the {wanted} that should stay.")
}

/// What is said where the picks were in place already (`shape`: a whole shape, by a side).
fn already(label: &str, shape: bool) -> &'static str {
    match label {
        "Parallel" => "Already parallel",
        "Perpendicular" => "Already square to it",
        "Collinear" => "Already on that line",
        // (Its other sides need not be.)
        "Horizontal" if shape => "One side of it is already level",
        "Vertical" if shape => "One side of it is already upright",
        "Horizontal" => "Already level",
        "Vertical" => "Already upright",
        "Equal" => "Already equal",
        "Tangent" => "Already tangent",
        "Concentric" => "Already concentric",
        _ => "Already there",
    }
}

/// The relation buttons' tooltips, for all of them at once.
pub(crate) struct RelationTips {
    /// The switch is on Once.
    once: bool,
    picked: OncePicked,
    /// The relations the other way offers: Alt+click does those.
    other: Vec<&'static str>,
}

impl RelationTips {
    /// The tooltip of the relation called `label`. `kept`: what it says of one that is added.
    pub(crate) fn of(&self, label: &str, kept: Option<String>) -> Option<String> {
        if label == FIX {
            return Some(FIX_ABOUT.to_owned());
        }
        let about = if self.once {
            Some(once_about(label, self.picked))
        } else {
            kept
        };
        let alt = self.other.contains(&label).then_some(if self.once {
            "Alt+click: keep it."
        } else {
            "Alt+click: once."
        });
        match (about, alt) {
            (Some(about), Some(alt)) => Some(format!("{about} {alt}")),
            (about, alt) => about.or(alt.map(str::to_owned)),
        }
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
                None => self.set_status(format!("{label} {UNFIT}"), true, now),
            }
            return;
        }
        match self.drawing.editor.relate_once(label) {
            Ok(Aligned::Moved) => {}
            Ok(Aligned::Already) => {
                let shape = self.drawing.editor.once_picked().level_shape;
                self.set_status(already(label, shape).into(), false, now);
            }
            Err(refused) if refused.why == UNFIT => {
                self.set_status(format!("{label} {UNFIT}"), true, now);
            }
            Err(refused) => self.set_status(format!("{label}: {}", refused.why), true, now),
        }
    }

    /// Whether Even curvature has a joint to work on.
    pub(crate) fn can_even_curvature(&mut self) -> bool {
        let d = &mut self.drawing;
        !d.view.sheet_preview && d.pick_memo.evenable(&d.editor)
    }

    /// Match the curvature at the picked joints once, or say why not.
    pub(crate) fn even_curvature(&mut self, now: f64) {
        self.abort_operation();
        match self.drawing.editor.even_curvature() {
            Ok(Aligned::Moved) => {}
            Ok(Aligned::Already) => self.set_status("Already even".into(), false, now),
            Err(why) => self.set_status(format!("Even curvature: {why}"), true, now),
        }
    }

    /// What the relations are headed with, in the Inspector and the canvas menu.
    pub(crate) fn relations_heading(&self, offered: &[&str]) -> &'static str {
        if self.relate_once && offered.iter().any(|l| *l != FIX) {
            "Relate once"
        } else {
            "Add relation"
        }
    }

    /// The line under the relations' heading in the Inspector, with the switch on Once.
    pub(crate) fn once_hint(&mut self) -> &'static str {
        let d = &mut self.drawing;
        let once = d.pick_memo.once(&d.editor);
        if once.labels.is_empty() {
            "Nothing here can be made once. Fix is kept."
        } else {
            once.picked.hint
        }
    }

    /// The relation buttons' tooltips.
    pub(crate) fn relation_tips(&mut self) -> RelationTips {
        let d = &mut self.drawing;
        let once = d.pick_memo.once(&d.editor);
        RelationTips {
            once: self.relate_once,
            picked: once.picked,
            other: if self.relate_once {
                d.pick_memo.relations(&d.editor)
            } else {
                once.labels
            },
        }
    }

    /// The tooltip of a relation's button in the Inspector and the canvas menu.
    pub(crate) fn relation_tip(&self, tips: &RelationTips, label: &str) -> Option<String> {
        let role = self.drawing.editor.relation_role(label);
        tips.of(label, role.map(|r| format!("{r}.")))
    }
}
