//! The drawing's view templates, and the views that follow them.
//!
//! What a template sets is written on each view that follows it, so whatever draws, prints or
//! exports a view needs to know nothing of the list; and it is written there again whenever
//! the view changes, so it holds against anything that would set it otherwise.

use super::*;
use crate::{ViewTemplate, ViewTemplateError, ViewTemplateId};

impl Document {
    /// The drawing's view templates, in the order they were made.
    pub fn view_templates(&self) -> &BTreeMap<ViewTemplateId, ViewTemplate> {
        &self.view_templates
    }

    /// The list, shared: for what outlives a borrow of the drawing.
    pub fn view_templates_shared(&self) -> crate::Shared<BTreeMap<ViewTemplateId, ViewTemplate>> {
        self.view_templates.clone()
    }

    pub fn view_template(&self, id: ViewTemplateId) -> Option<&ViewTemplate> {
        self.view_templates.get(&id)
    }

    /// The template view `view` follows.
    pub fn template_of(&self, view: ViewId) -> Option<&ViewTemplate> {
        self.view_template(self.views.get(&view)?.template?)
    }

    fn view_template_called(&self, name: &str) -> Option<ViewTemplateId> {
        let mut found = self
            .view_templates
            .iter()
            .filter(|(_, t)| t.name == name.trim());
        found.next().map(|(id, _)| *id)
    }

    /// `name`, or `name 2`, `name 3`... if a template has it.
    pub fn free_view_template_name(&self, name: &str) -> String {
        let name = match name.trim() {
            "" => "View template",
            n => n,
        };
        std::iter::once(name.to_owned())
            .chain((2..).map(|n| format!("{name} {n}")))
            .find(|n| self.view_template_called(n).is_none())
            .unwrap_or_default()
    }

    /// How many views follow it.
    pub fn view_template_uses(&self, id: ViewTemplateId) -> usize {
        let follow = |v: &&View| v.template == Some(id);
        self.views.values().filter(follow).count()
    }

    /// `template` as the drawing keeps it: nothing of layers that aren't there, and no look
    /// that sets nothing.
    fn kept_template(&self, mut template: ViewTemplate) -> ViewTemplate {
        template.name = template.name.trim().to_owned();
        if let Some(hidden) = &mut template.hidden_layers {
            hidden.retain(|l| self.layer(*l).is_some());
        }
        if let Some(looks) = &mut template.layer_looks {
            looks.retain(|l, look| self.layer(*l).is_some() && !look.is_empty());
        }
        template
    }

    fn checked_template(
        &self,
        id: Option<ViewTemplateId>,
        template: ViewTemplate,
    ) -> Result<ViewTemplate, ViewTemplateError> {
        let template = self.kept_template(template);
        if template.name.is_empty() {
            return Err(ViewTemplateError::Blank);
        }
        match self.view_template_called(&template.name) {
            Some(other) if Some(other) != id => Err(ViewTemplateError::Taken),
            _ => Ok(template),
        }
    }

    /// Add a template, which no view follows yet.
    pub fn add_view_template(
        &mut self,
        template: ViewTemplate,
    ) -> Result<ViewTemplateId, ViewTemplateError> {
        let template = self.checked_template(None, template)?;
        let id = ViewTemplateId(self.next_drafting());
        self.touch_key(Key::ViewTemplates);
        self.view_templates.insert(id, template);
        Ok(id)
    }

    /// Add a template with a known id (loading a file). A name that is blank, or that another
    /// has, is made one of its own.
    pub fn insert_view_template(&mut self, id: ViewTemplateId, template: ViewTemplate) {
        self.next_drafting_id = self.next_drafting_id.max(id.0.saturating_add(1));
        let mut template = self.kept_template(template);
        template.name = self.free_view_template_name(&template.name);
        self.touch_key(Key::ViewTemplates);
        self.view_templates.insert(id, template);
    }

    /// Change a template, and with it every view that follows it. What it no longer sets stays
    /// on them as it was, their own from then on.
    pub fn set_view_template(
        &mut self,
        id: ViewTemplateId,
        template: ViewTemplate,
    ) -> Result<(), ViewTemplateError> {
        if !self.view_templates.contains_key(&id) {
            return Ok(());
        }
        let template = self.checked_template(Some(id), template)?;
        if self.view_templates.get(&id) == Some(&template) {
            return Ok(());
        }
        self.touch_key(Key::ViewTemplates);
        self.view_templates.insert(id, template);
        // (Written again, each has what the template sets now.)
        for (view, v) in self.followers(id) {
            self.set_view(view, v);
        }
        Ok(())
    }

    /// Take a template off the list. The views that followed it stay as they look, following
    /// none.
    pub fn remove_view_template(&mut self, id: ViewTemplateId) {
        if !self.view_templates.contains_key(&id) {
            return;
        }
        for (view, mut v) in self.followers(id) {
            v.template = None;
            self.set_view(view, v);
        }
        self.touch_key(Key::ViewTemplates);
        self.view_templates.remove(&id);
    }

    fn followers(&self, id: ViewTemplateId) -> Vec<(ViewId, View)> {
        let follow = self.views.iter().filter(|(_, v)| v.template == Some(id));
        follow.map(|(view, v)| (*view, v.clone())).collect()
    }

    /// `view` with what the template it follows sets; following none if that isn't there.
    pub(super) fn stamped(&self, mut view: View) -> View {
        match view.template.map(|id| self.view_template(id).cloned()) {
            Some(Some(t)) => t.give(&mut view),
            Some(None) => view.template = None,
            None => {}
        }
        view
    }

    /// Whether the Dimensions and Notes of `view` go by its scale
    /// ([`View::has_default_switches`]): those its template leaves to it.
    pub(super) fn switches_follow_scale(&self, view: &View, annotation: f64) -> bool {
        let on = crate::sheets::same_scale(view.scale, annotation);
        let t = view.template.and_then(|id| self.view_template(id));
        let free = |set: Option<bool>, now: bool| set.is_some() || now == on;
        free(t.and_then(|t| t.dimensions), view.dimensions)
            && free(t.and_then(|t| t.notes), view.notes)
    }

    /// Layer `layer` is going: no template says anything of it.
    pub(super) fn layer_leaves_templates(&mut self, layer: LayerId) {
        let names = |t: &ViewTemplate| {
            t.hidden_layers.as_ref().is_some_and(|h| h.contains(&layer))
                || t.layer_looks
                    .as_ref()
                    .is_some_and(|l| l.contains_key(&layer))
        };
        if !self.view_templates.values().any(names) {
            return;
        }
        self.touch_key(Key::ViewTemplates);
        for t in self.view_templates.values_mut() {
            if let Some(hidden) = &mut t.hidden_layers {
                hidden.remove(&layer);
            }
            if let Some(looks) = &mut t.layer_looks {
                looks.remove(&layer);
            }
        }
    }
}
