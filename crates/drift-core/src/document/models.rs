//! The records of the 3D models the drawing has views of ([`crate::models`]).

use super::*;
use crate::models::{ModelId, ModelSource};

impl Document {
    pub fn models(&self) -> impl Iterator<Item = (ModelId, &ModelSource)> {
        self.models.iter().map(|(id, m)| (*id, &**m))
    }

    pub fn model(&self, id: ModelId) -> Option<&ModelSource> {
        self.models.get(&id).map(|m| &**m)
    }

    /// Whether any of a model's curves is still in the drawing.
    pub fn model_is_drawn(&self, id: ModelId) -> bool {
        self.model(id).is_some_and(|m| {
            let mut ids = m.curves().filter_map(|c| c.id);
            ids.any(|c| self.contains(c))
        })
    }

    pub fn add_model(&mut self, model: ModelSource) -> Result<ModelId, DocumentError> {
        let id = ModelId(self.next_drafting());
        self.put_model(id, model)?;
        Ok(id)
    }

    /// Insert a model's record with a known id (loading a file).
    pub fn insert_model(&mut self, id: ModelId, model: ModelSource) -> Result<(), DocumentError> {
        self.next_drafting_id = self.next_drafting_id.max(id.0.saturating_add(1));
        self.put_model(id, model)
    }

    /// Replace a model's record. The curves are the caller's to change.
    pub fn set_model(&mut self, id: ModelId, model: ModelSource) -> Result<(), DocumentError> {
        match self.models.get(&id) {
            Some(was) if **was != model => self.put_model(id, model),
            _ => Ok(()),
        }
    }

    fn put_model(&mut self, id: ModelId, model: ModelSource) -> Result<(), DocumentError> {
        if !model.is_valid() {
            return Err(DocumentError::InvalidValue);
        }
        self.touch_key(Key::Model(id));
        self.models.insert(id, Shared::new(model));
        Ok(())
    }

    /// Forget where a model's views came from. They stay as they are.
    pub fn remove_model(&mut self, id: ModelId) {
        if self.models.contains_key(&id) {
            self.touch_key(Key::Model(id));
            self.models.remove(&id);
        }
    }
}
