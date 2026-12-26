//! What the drawing's legends say of what they list.

use super::*;
use crate::legends::{LegendKey, LegendRow};
use crate::tables::MAX_TEXT;

impl Document {
    /// The words typed for what legends list.
    pub fn all_legend_words(&self) -> &[(LegendKey, String)] {
        &self.legend_words
    }

    /// The words typed for `row`, if any were: the first of what it is of that has some.
    pub fn legend_words(&self, row: &LegendRow) -> Option<&str> {
        row.keys.iter().find_map(|k| {
            let mut all = self.legend_words.iter();
            all.find(|(w, _)| w == k).map(|(_, t)| t.as_str())
        })
    }

    /// Have every legend say `text` for all of `keys`; what they are called again if it is empty.
    pub fn set_legend_words(&mut self, keys: &[LegendKey], text: &str) {
        let text: String = text.chars().take(MAX_TEXT).collect();
        let mut words = self.legend_words.to_vec();
        if text.trim().is_empty() {
            words.retain(|(k, _)| !keys.contains(k));
        } else {
            for key in keys {
                match words.iter_mut().find(|(k, _)| k == key) {
                    Some((_, was)) => was.clone_from(&text),
                    None => words.push((key.clone(), text.clone())),
                }
            }
        }
        self.put_legend_words(words);
    }

    /// Put `words` in place of all there are.
    pub fn put_legend_words(&mut self, words: Vec<(LegendKey, String)>) {
        if *self.legend_words != words {
            self.touch_key(Key::LegendWords);
            self.legend_words = Shared::new(words);
        }
    }

    /// Forget what legends keep of those `gone` is true of: words, places and hidden rows. (A
    /// type's number is given out again.)
    pub fn forget_in_legends(&mut self, gone: impl Fn(&LegendKey) -> bool) {
        let mut words = self.legend_words.to_vec();
        words.retain(|(k, _)| !gone(k));
        self.put_legend_words(words);
        let mut changed: Vec<(SheetId, Sheet)> = Vec::new();
        for (id, sheet) in self.sheets.iter() {
            let has = |a: &SheetAnnotation| match a {
                SheetAnnotation::Table(t) => {
                    t.legend.order.iter().chain(&t.legend.hidden).any(&gone)
                }
                _ => false,
            };
            if !sheet.annotations.values().any(has) {
                continue;
            }
            let mut sheet = sheet.clone();
            for a in sheet.annotations.values_mut() {
                if let SheetAnnotation::Table(t) = a {
                    t.legend.retain(|k| !gone(k));
                }
            }
            changed.push((*id, sheet));
        }
        for (id, sheet) in changed {
            self.set_sheet(id, sheet);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::legends::{Printed, Swatch};
    use crate::{LineType, LineWeight, PaperTable, TableSource};

    fn row(keys: Vec<LegendKey>) -> LegendRow {
        LegendRow {
            keys,
            swatch: Swatch::Line {
                color: None,
                weight: LineWeight(25),
                line_type: LineType::Continuous,
            },
            printed: Printed::default(),
            name: String::new(),
            type_name: String::new(),
            says: "Dashed".into(),
        }
    }

    #[test]
    fn legend_words_are_one_undo_step_and_empty_ones_are_taken_out() {
        let mut doc = Document::new();
        let dashed = LegendKey::LineType(LineType::Dashed);
        let hidden = LegendKey::LineType(LineType::Hidden);
        let both = row(vec![dashed.clone(), hidden.clone()]);
        doc.begin();
        doc.set_legend_words(&both.keys, "Overhead");
        let mut history = crate::History::default();
        history.push(doc.commit("Edit legend text"));
        // Apart again, each half keeps the words.
        for key in [&dashed, &hidden] {
            assert_eq!(doc.legend_words(&row(vec![key.clone()])), Some("Overhead"));
        }
        let with = doc.clone();
        history.undo(&mut doc);
        assert_eq!(doc.legend_words(&both), None);
        assert!(doc != with, "words are part of the drawing");
        history.redo(&mut doc);
        assert!(doc == with);
        doc.set_legend_words(&both.keys, " ");
        assert!(doc.all_legend_words().is_empty());
        doc.set_legend_words(&both.keys, &"x".repeat(MAX_TEXT + 5));
        assert_eq!(doc.legend_words(&both).unwrap().len(), MAX_TEXT);
    }

    #[test]
    fn what_a_legend_keeps_goes_with_its_source() {
        let mut doc = Document::new();
        let sheet = doc.add_sheet(Sheet::new("Plan"));
        let mut t = PaperTable::new(TableSource::LineTypes, DVec2::new(20.0, 280.0));
        t.shows = crate::Shows::Sheets;
        let dashed = LegendKey::LineType(LineType::Dashed);
        t.legend.hidden = vec![dashed.clone(), LegendKey::Layer(LayerId::DEFAULT)];
        let id = doc
            .add_sheet_annotation(sheet, SheetAnnotation::Table(t.clone()))
            .unwrap();
        let kept = |doc: &Document| match doc.sheet_annotation(sheet, id) {
            Some(SheetAnnotation::Table(t)) => t.clone(),
            _ => panic!("a table"),
        };
        assert_eq!(
            kept(&doc).legend.hidden,
            std::slice::from_ref(&dashed),
            "none of a layer"
        );
        assert_eq!(kept(&doc).shows, crate::Shows::Sheets);
        doc.forget_in_legends(|k| *k == dashed);
        assert!(kept(&doc).legend.is_empty());
        t.source = TableSource::Views;
        doc.set_sheet_annotation(sheet, id, SheetAnnotation::Table(t.clone()))
            .unwrap();
        assert!(kept(&doc).legend.is_empty() && kept(&doc).shows == crate::Shows::Sheet);
        t.source = TableSource::Layers;
        t.shows = crate::Shows::All;
        doc.set_sheet_annotation(sheet, id, SheetAnnotation::Table(t))
            .unwrap();
        assert_eq!(
            kept(&doc).shows,
            crate::Shows::Sheet,
            "no whole list of these"
        );
    }
    /// However a type goes (here with the block's sketch), what legends said of it goes too: the
    /// next one made has its number.
    #[test]
    fn a_type_that_goes_takes_what_legends_say_of_it() {
        let mut doc = Document::new();
        let set = crate::ValueSet {
            name: "Queen".into(),
            ..Default::default()
        };
        let block = doc.add_block(crate::Block {
            name: "Bed".into(),
            sketch: Some(Document::new().into()),
            sets: [(1, set)].into_iter().collect(),
            ..Default::default()
        });
        let key = |of| LegendKey::Block { block, of };
        doc.set_legend_words(&[key(Some(1)), key(None)], "Queen bed");
        let mut b = doc.block(block).unwrap().clone();
        (b.sketch, b.sets) = (None, Default::default());
        doc.set_block(block, b);
        assert_eq!(
            doc.all_legend_words(),
            [(key(None), "Queen bed".to_owned())]
        );
    }
}
