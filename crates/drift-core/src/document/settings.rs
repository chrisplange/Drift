//! Drawing-wide settings carried in the file: patterns, logo, rules, project, fonts and
//! the drafting style.

use super::*;

impl Document {
    /// Imported hatch patterns, in `.pat` format.
    pub fn custom_patterns(&self) -> &str {
        &self.patterns
    }

    pub fn set_custom_patterns(&mut self, pat: String) {
        if *self.patterns != pat {
            self.touch_key(Key::Patterns);
            self.patterns = pat.into();
        }
    }

    /// The logo drawn in the sheets' title blocks, as SVG text ("" for none).
    pub fn logo(&self) -> &str {
        &self.logo
    }

    pub fn set_logo(&mut self, svg: String) {
        if *self.logo != svg {
            self.touch_key(Key::Logo);
            self.logo = svg.into();
        }
    }

    /// How the drawing's closed areas and fills behave (saved with it).
    pub fn rules(&self) -> crate::DrawingRules {
        self.rules
    }

    pub fn set_rules(&mut self, rules: crate::DrawingRules) {
        if self.rules != rules {
            self.touch_key(Key::Rules);
            self.rules = rules;
        }
    }

    /// The project the sheets are for: their shared title block fields.
    pub fn project(&self) -> &crate::Project {
        &self.project
    }

    pub fn set_project(&mut self, project: crate::Project) {
        if self.project != project {
            self.touch_key(Key::Project);
            self.project = project;
        }
    }

    /// The fonts kept in the drawing, and the one its annotations are set in.
    pub fn fonts(&self) -> &crate::fonts::FontSet {
        &self.fonts
    }

    pub fn set_fonts(&mut self, fonts: crate::fonts::FontSet) {
        if *self.fonts != fonts {
            self.touch_key(Key::Fonts);
            self.fonts = fonts.into();
        }
    }

    /// The families the drawing uses: its annotations' font, and the system fonts of its texts,
    /// its notes, its sheets' and its styles for notes.
    pub fn fonts_in_use(&self) -> BTreeSet<String> {
        let mut used: BTreeSet<String> = self.fonts.drawing.iter().cloned().collect();
        let texts = self.texts.values().map(|t| &t.font);
        let in_blocks = self
            .blocks
            .values()
            .flat_map(|b| b.texts.iter().map(|t| &t.font));
        for font in texts.chain(in_blocks).chain(self.note_fonts()) {
            if let crate::texts::TextFont::System(family) = font {
                used.insert(family.clone());
            }
        }
        used
    }

    /// The fonts notes have of their own: the model's, the sheets' and those of styles for them.
    pub fn note_fonts(&self) -> impl Iterator<Item = &crate::texts::TextFont> {
        let model = self.annotations.values().filter_map(|a| match a {
            crate::Annotation::Note { style, .. } => Some(style),
            _ => None,
        });
        let on_sheets = self.sheets.values().flat_map(|s| s.annotations.values());
        let on_sheets = on_sheets.filter_map(|a| match a {
            crate::SheetAnnotation::Note { style, .. } => Some(style),
            _ => None,
        });
        let styles = self.named_styles.values().filter_map(|s| s.note.as_ref());
        let all = model.chain(on_sheets).chain(styles);
        all.filter_map(|s| s.font.as_ref())
    }

    pub fn draft_style(&self) -> DraftStyle {
        self.draft
    }

    ///
    /// A new annotation scale sets the Dimensions and Notes switches of the views whose
    /// switches are still as a new view's are ([`crate::View::has_default_switches`]) as a new
    /// view's would be: on at the new annotation scale, off at any other (#426).
    ///
    /// The model's dimensions keep their labels where they are in the model, as Revit and
    /// AutoCAD keep a dimension line when the scale changes: a label's offset is kept in paper
    /// mm at the annotation scale, so it is scaled by the old scale over the new (only text
    /// and arrows change size).
    pub fn set_draft_style(&mut self, style: DraftStyle) {
        let was = self.draft.scale;
        if self.draft == style {
            return;
        }
        self.restore_draft_style(style);
        self.follow_annotation_scale(was);
    }

    /// The drafting style set as it is, with nothing following it: what a file reader sets,
    /// where the views' switches and the labels' offsets are read as they were saved.
    pub fn restore_draft_style(&mut self, style: DraftStyle) {
        if self.draft != style {
            self.touch_key(Key::Draft);
            self.draft = style;
        }
    }

    /// What a change of the annotation scale from `was` brings along (see
    /// [`Self::set_draft_style`]): labels kept in place in the model, and the views whose
    /// switches are still as a new view's set as a new view's at the new scale.
    fn follow_annotation_scale(&mut self, was: f64) {
        let style = self.draft;
        if crate::sheets::same_scale(was, style.scale) {
            return;
        }
        if was > 0.0 && style.scale > 0.0 {
            let k = was / style.scale;
            let placed: Vec<(crate::ConstraintId, DVec2)> = self
                .constraints()
                .filter_map(|(id, _)| Some((id, self.placement(id)?)))
                .collect();
            for (id, at) in placed {
                let _ = self.set_placement(id, at * k);
            }
        }
        let follow: Vec<(crate::ViewId, crate::View)> = self
            .views
            .iter()
            .filter(|(_, v)| self.switches_follow_scale(v, was))
            .map(|(id, v)| (*id, self.stamped(v.clone().annotated_for(style.scale))))
            .filter(|(id, v)| self.views.get(id) != Some(v))
            .collect();
        for (id, v) in follow {
            self.touch_key(Key::View(id));
            self.views.insert(id, v);
        }
        // And the placements with a scale of their own.
        let mut sheets: Vec<(crate::SheetId, crate::Sheet)> = Vec::new();
        for (id, sheet) in &self.sheets {
            let mut now = sheet.clone();
            for f in now.viewports.iter_mut().filter_map(|p| p.framing.as_mut()) {
                if f.has_default_switches(was) {
                    *f = f.annotated_for(style.scale);
                }
            }
            if now != *sheet {
                sheets.push((*id, now));
            }
        }
        for (id, sheet) in sheets {
            self.touch_key(Key::Sheet(id));
            self.sheets.insert(id, sheet);
        }
    }
}
