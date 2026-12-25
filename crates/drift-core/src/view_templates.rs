//! View templates: settings of views under a name, which any number of views follow. One that
//! sets only which layers show is a layer combination. See
//! [`crate::Document::view_templates`].

use std::collections::{BTreeMap, BTreeSet};

use crate::{LayerId, LayerLook, View};

/// Stable identifier of a view template (spelled as a named style's: both are numbered
/// together, so no two share one).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ViewTemplateId(pub u32);

impl std::fmt::Display for ViewTemplateId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "h{}", self.0)
    }
}

/// Settings any number of views share. What it leaves out (`None`) stays each view's own.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ViewTemplate {
    pub name: String,
    pub dimensions: Option<bool>,
    pub notes: Option<bool>,
    pub construction: Option<bool>,
    pub fills: Option<bool>,
    pub opening_marks: Option<bool>,
    pub texts: Option<bool>,
    /// The layers left out, as a view keeps them: a new layer shows.
    pub hidden_layers: Option<BTreeSet<LayerId>>,
    pub layer_looks: Option<BTreeMap<LayerId, LayerLook>>,
}

/// Why a template can't be called that.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewTemplateError {
    Blank,
    Taken,
}

impl std::fmt::Display for ViewTemplateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            ViewTemplateError::Blank => "A view template needs a name",
            ViewTemplateError::Taken => "Another view template has that name",
        })
    }
}

impl ViewTemplate {
    /// One that sets all that `view` has. Dimensions, or Notes, is left to each view while it is
    /// as a new view's is at the annotation scale `annotation`: it goes by the scale of the view
    /// ([`View::annotated_for`]), not by what was chosen for it.
    pub fn of(name: impl Into<String>, view: &View, annotation: f64) -> Self {
        let on = crate::sheets::same_scale(view.scale, annotation);
        Self {
            name: name.into(),
            dimensions: (view.dimensions != on).then_some(view.dimensions),
            notes: (view.notes != on).then_some(view.notes),
            construction: Some(view.construction),
            fills: Some(view.fills),
            opening_marks: Some(view.opening_marks),
            texts: Some(view.texts),
            hidden_layers: Some(view.hidden_layers.clone()),
            layer_looks: Some(view.layer_looks.clone()),
        }
    }

    /// Set on `view` what it sets.
    pub fn give(&self, view: &mut View) {
        for (set, on) in [
            (self.dimensions, &mut view.dimensions),
            (self.notes, &mut view.notes),
            (self.construction, &mut view.construction),
            (self.fills, &mut view.fills),
            (self.opening_marks, &mut view.opening_marks),
            (self.texts, &mut view.texts),
        ] {
            *on = set.unwrap_or(*on);
        }
        if let Some(hidden) = &self.hidden_layers {
            view.hidden_layers.clone_from(hidden);
        }
        if let Some(looks) = &self.layer_looks {
            view.layer_looks.clone_from(looks);
        }
    }

    /// Whether `view` has all that it sets.
    pub fn fits(&self, view: &View) -> bool {
        let mut given = view.clone();
        self.give(&mut given);
        given == *view
    }
}
