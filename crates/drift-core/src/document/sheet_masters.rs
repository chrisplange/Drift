//! The drawing's title block masters, and the sheets that follow them.
//!
//! A master's title block is written on each sheet that follows it, so whatever draws or prints a
//! sheet (and a build that knows nothing of masters) needs no list; and it is written there again
//! whenever the sheet changes. Its guides are only here.

use super::*;
use crate::{Guides, SheetMaster, SheetMasterError, SheetMasterId};

impl Document {
    /// The drawing's title block masters, in the order they were made.
    pub fn sheet_masters(&self) -> &BTreeMap<SheetMasterId, SheetMaster> {
        &self.sheet_masters
    }

    /// The list, shared: for what outlives a borrow of the drawing.
    pub fn sheet_masters_shared(&self) -> Shared<BTreeMap<SheetMasterId, SheetMaster>> {
        self.sheet_masters.clone()
    }

    pub fn sheet_master(&self, id: SheetMasterId) -> Option<&SheetMaster> {
        self.sheet_masters.get(&id)
    }

    fn sheet_master_called(&self, name: &str) -> Option<SheetMasterId> {
        let mut found = (self.sheet_masters.iter()).filter(|(_, m)| m.name == name.trim());
        found.next().map(|(id, _)| *id)
    }

    /// `name`, or `name 2`, `name 3`... if a master has it.
    pub fn free_sheet_master_name(&self, name: &str) -> String {
        let name = match name.trim() {
            "" => "Master",
            n => n,
        };
        std::iter::once(name.to_owned())
            .chain((2..).map(|n| format!("{name} {n}")))
            .find(|n| self.sheet_master_called(n).is_none())
            .unwrap_or_default()
    }

    /// The sheets that follow it.
    pub fn sheets_on_master(&self, id: SheetMasterId) -> Vec<SheetId> {
        let on = self.sheets.iter().filter(|(_, s)| s.master == Some(id));
        on.map(|(id, _)| *id).collect()
    }

    /// The guides on `sheet`: its master's.
    pub fn guides_of(&self, sheet: &Sheet) -> Guides {
        let master = sheet.master.and_then(|id| self.sheet_master(id));
        master.map(|m| m.guides.clone()).unwrap_or_default()
    }

    fn checked_master(
        &self,
        id: Option<SheetMasterId>,
        mut master: SheetMaster,
    ) -> Result<SheetMaster, SheetMasterError> {
        master.name = master.name.trim().to_owned();
        master.guides = master.guides.settled();
        if master.name.is_empty() {
            return Err(SheetMasterError::Blank);
        }
        match self.sheet_master_called(&master.name) {
            Some(other) if Some(other) != id => Err(SheetMasterError::Taken),
            _ => Ok(master),
        }
    }

    /// Add a master, which no sheet follows yet.
    pub fn add_sheet_master(
        &mut self,
        master: SheetMaster,
    ) -> Result<SheetMasterId, SheetMasterError> {
        let master = self.checked_master(None, master)?;
        let id = SheetMasterId(self.next_drafting());
        self.touch_key(Key::SheetMasters);
        self.sheet_masters.insert(id, master);
        Ok(id)
    }

    /// Add a master with a known id (loading a file). A name that is blank, or that another has, is
    /// made one of its own.
    pub fn insert_sheet_master(&mut self, id: SheetMasterId, mut master: SheetMaster) {
        self.next_drafting_id = self.next_drafting_id.max(id.0.saturating_add(1));
        master.guides = master.guides.settled();
        master.name = self.free_sheet_master_name(&master.name);
        self.touch_key(Key::SheetMasters);
        self.sheet_masters.insert(id, master);
    }

    /// Change a master, and with it the title block of every sheet that follows it.
    pub fn set_sheet_master(
        &mut self,
        id: SheetMasterId,
        master: SheetMaster,
    ) -> Result<(), SheetMasterError> {
        let Some(was) = self.sheet_masters.get(&id) else {
            return Ok(());
        };
        let master = self.checked_master(Some(id), master)?;
        if *was == master {
            return Ok(());
        }
        let block = |m: &SheetMaster| (m.title_block, m.template.clone());
        let same = block(was) == block(&master);
        self.touch_key(Key::SheetMasters);
        self.sheet_masters.insert(id, master);
        // (Written again, each has the title block it has now. Its guides are on no sheet.)
        if !same {
            for sheet in self.sheets_on_master(id) {
                self.set_sheet(sheet, self.sheets[&sheet].clone());
            }
        }
        Ok(())
    }

    /// Take a master off the list. The sheets that followed it stay as they look, their title
    /// blocks their own.
    pub fn remove_sheet_master(&mut self, id: SheetMasterId) {
        if !self.sheet_masters.contains_key(&id) {
            return;
        }
        for sheet in self.sheets_on_master(id) {
            let mut s = self.sheets[&sheet].clone();
            s.master = None;
            self.set_sheet(sheet, s);
        }
        self.touch_key(Key::SheetMasters);
        self.sheet_masters.remove(&id);
    }

    /// Give `sheet` the title block of the master it follows; following none if that isn't there.
    /// Whether that changed anything.
    pub(super) fn follow_master(&self, sheet: &mut Sheet) -> bool {
        let Some(id) = sheet.master else {
            return false;
        };
        let Some(master) = self.sheet_masters.get(&id) else {
            sheet.master = None;
            return true;
        };
        if master.fits(sheet) {
            return false;
        }
        master.give(sheet);
        true
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::title_template::TitleBlockTemplate;
    use crate::{History, TitleBlock};

    fn template(name: &str) -> Arc<TitleBlockTemplate> {
        Arc::new(TitleBlockTemplate {
            name: name.into(),
            border: None,
            size: DVec2::new(100.0, 20.0),
            stretch: false,
            items: Vec::new(),
            revisions: Default::default(),
        })
    }

    /// Three sheets, the first two on a master.
    fn office() -> (Document, SheetMasterId, [SheetId; 3]) {
        let mut doc = Document::new();
        let mut first = Sheet::new("A-101");
        first.set_template(Some(template("Studio")));
        let id = doc
            .add_sheet_master(SheetMaster::of("Studio", &first))
            .unwrap();
        let sheets = [Some(id), Some(id), None].map(|master| {
            let mut s = Sheet::new("Plan");
            s.fields.number = "A-1".into();
            s.master = master;
            doc.add_sheet(s)
        });
        (doc, id, sheets)
    }

    fn block(doc: &Document, id: SheetId) -> Option<&str> {
        doc.sheet(id).unwrap().template().map(|t| t.name.as_str())
    }

    #[test]
    fn changing_a_masters_template_changes_every_sheet_on_it() {
        let (mut doc, id, sheets) = office();
        assert_eq!(
            sheets.map(|s| block(&doc, s)),
            [Some("Studio"), Some("Studio"), None]
        );
        let was = sheets.map(|s| doc.sheet(s).unwrap().clone());
        let mut history = History::default();
        doc.begin();
        let mut m = doc.sheet_master(id).unwrap().clone();
        m.set_template(template("Office"));
        doc.set_sheet_master(id, m).unwrap();
        history.push(doc.commit("Edit title block"));
        assert_eq!(
            sheets.map(|s| block(&doc, s)),
            [Some("Office"), Some("Office"), None]
        );
        for (id, was) in sheets.iter().zip(&was) {
            let mut now = doc.sheet(*id).unwrap().clone();
            (now.title_block, now.template) = (was.title_block, was.template.clone());
            assert_eq!(now, *was, "the rest is the sheet's own");
        }
        history.undo(&mut doc);
        assert_eq!(sheets.map(|s| doc.sheet(s).unwrap().clone()), was);
        assert_eq!(
            doc.sheet_master(id)
                .unwrap()
                .template
                .as_ref()
                .unwrap()
                .name,
            "Studio"
        );
        history.redo(&mut doc);
        assert_eq!(block(&doc, sheets[1]), Some("Office"));
    }

    #[test]
    fn a_sheet_given_its_own_title_block_lets_go_of_its_master() {
        let (mut doc, id, sheets) = office();
        let mut s = doc.sheet(sheets[0]).unwrap().clone();
        s.set_title_block(TitleBlock::Iso);
        doc.set_sheet(sheets[0], s);
        assert_eq!(doc.sheets_on_master(id), [sheets[1]]);
        let mut m = doc.sheet_master(id).unwrap().clone();
        m.set_title_block(TitleBlock::None);
        doc.set_sheet_master(id, m).unwrap();
        let blocks = sheets.map(|s| doc.sheet(s).unwrap().title_block);
        assert_eq!(
            blocks,
            [TitleBlock::Iso, TitleBlock::None, TitleBlock::Modern]
        );
        // A copy of a sheet taken before the master changed, written after it.
        let mut m = doc.sheet_master(id).unwrap().clone();
        let stale = doc.sheet(sheets[1]).unwrap().clone();
        m.set_title_block(TitleBlock::Ansi);
        doc.set_sheet_master(id, m).unwrap();
        doc.set_sheet(sheets[1], stale);
        assert_eq!(doc.sheet(sheets[1]).unwrap().title_block, TitleBlock::Ansi);
    }

    #[test]
    fn a_master_goes_with_its_sheets_order_and_with_an_option() {
        let (mut doc, id, sheets) = office();
        let option = doc.sketch_copy();
        let mut history = History::default();
        doc.begin();
        doc.remove_sheet_master(id);
        history.push(doc.commit("Delete title block master"));
        let without = doc.clone();
        doc.begin();
        doc.restore_sketch(&option);
        history.push(doc.commit("Apply option"));
        assert!(doc.same_sketch(&option));
        assert_eq!(doc.sheets_on_master(id), sheets[..2]);
        history.undo(&mut doc);
        assert!(doc == without);
        history.redo(&mut doc);
        // The third sheet to the front: what the ids hold moves along.
        doc.move_sheet(sheets[2], 0);
        assert_eq!(doc.sheets_on_master(id), sheets[1..]);
    }

    #[test]
    fn deleting_a_master_leaves_its_sheets_as_they_look() {
        let (mut doc, id, sheets) = office();
        let was = doc.clone();
        let mut history = History::default();
        doc.begin();
        doc.remove_sheet_master(id);
        history.push(doc.commit("Delete title block master"));
        assert!(doc.sheet_masters().is_empty());
        assert_eq!(block(&doc, sheets[0]), Some("Studio"));
        assert_eq!(doc.sheet(sheets[0]).unwrap().master, None);
        history.undo(&mut doc);
        assert!(doc == was);
    }

    #[test]
    fn a_guide_or_a_name_changes_no_sheet_and_names_are_each_ones_own() {
        let (mut doc, id, sheets) = office();
        let was = sheets.map(|s| doc.sheet(s).unwrap().clone());
        let mut m = doc.sheet_master(id).unwrap().clone();
        m.name = " Office ".into();
        m.guides.x = vec![210.0, 30.0];
        doc.set_sheet_master(id, m.clone()).unwrap();
        assert_eq!(sheets.map(|s| doc.sheet(s).unwrap().clone()), was);
        assert_eq!(doc.guides_of(&was[0]).x, [30.0, 210.0]);
        assert!(doc.guides_of(&was[2]).is_empty());
        assert_eq!(
            doc.add_sheet_master(m.clone()),
            Err(SheetMasterError::Taken)
        );
        assert_eq!(doc.free_sheet_master_name("Office"), "Office 2");
        m.name = "  ".into();
        assert_eq!(doc.set_sheet_master(id, m), Err(SheetMasterError::Blank));
    }
}
