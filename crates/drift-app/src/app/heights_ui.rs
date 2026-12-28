//! The fields a wall's height and an opening's sill are typed in: the Inspector's, and the
//! drawing's walls' in Drawing settings.

use drift_core::{Amount, OpeningId, Units, WallId};

use crate::*;

/// Whose height is being typed.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum HeightOf {
    Walls(Vec<WallId>),
    /// The walls without a height of their own.
    Drawing,
    Sill(Vec<OpeningId>),
}

/// A height as its field shows it: its expression, else its length.
fn written(units: Units, a: Option<&Amount>) -> String {
    a.map_or_else(String::new, |a| {
        (a.expr.clone()).unwrap_or_else(|| units.format_readout(a.value))
    })
}

/// What `all` have in common: None where they differ.
fn common<'a>(mut all: impl Iterator<Item = &'a Option<Amount>>) -> Option<Option<&'a Amount>> {
    let first = all.next()?;
    all.all(|a| a == first).then_some(first.as_ref())
}

impl DriftApp {
    /// A row to type the height of `of` in, `empty` standing in it where there is none. Taken
    /// when the typing ends, as one undo step.
    fn height_row(
        &mut self,
        ui: &mut egui::Ui,
        label: &str,
        of: HeightOf,
        current: String,
        empty: &str,
        tip: &str,
    ) {
        let mut text = match &self.drawing.height_text {
            Some((whose, t)) if *whose == of => t.clone(),
            _ => current.clone(),
        };
        let mut done = false;
        theme::row(ui, label, |ui| {
            let field = egui::TextEdit::singleline(&mut text)
                .desired_width(ui.available_width())
                .hint_text(empty);
            // (As tall as the fields it is among: an opening's are the lower ones.)
            let r = match of {
                HeightOf::Sill(_) => crate::theme::field(ui, field),
                HeightOf::Walls(_) | HeightOf::Drawing => crate::theme::row_field(ui, field),
            };
            let r = r.on_hover_text(tip);
            if r.changed() {
                self.drawing.height_text = Some((of.clone(), text.clone()));
            }
            done = r.lost_focus();
        });
        if !done {
            return;
        }
        self.drawing.height_text = None;
        // (Esc leaves the field too: with the height as it was.)
        if text == current || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            return;
        }
        let ed = &mut self.drawing.editor;
        let set = match &of {
            HeightOf::Walls(walls) => ed.set_wall_height(walls, &text),
            HeightOf::Drawing => ed.set_drawing_wall_height(&text),
            HeightOf::Sill(openings) => ed.set_opening_sill(openings, &text),
        };
        if let Err(e) = set {
            self.drawing.editor.out.notice = Some(e.to_string());
        }
    }

    /// The picked walls' height: their own, else what the drawing's walls have.
    pub(crate) fn wall_height_row(&mut self, ui: &mut egui::Ui, walls: &[WallId]) {
        let doc = &self.drawing.editor.doc;
        let units = doc.units();
        let own = common(walls.iter().filter_map(|w| Some(&doc.wall(*w)?.height)));
        let usual = match (own, doc.wall_height()) {
            (None, _) => "various".to_owned(),
            (_, None) => "not set".to_owned(),
            (_, Some(h)) => format!("{} (the drawing's)", units.format_readout(h.value)),
        };
        let current = written(units, own.flatten());
        self.height_row(
            ui,
            "Height",
            HeightOf::Walls(walls.to_vec()),
            current,
            &usual,
            "A length, or an expression of variables. Empty: as high as the drawing's walls \
             (File → Drawing settings → Walls)",
        );
    }

    /// The picked openings' sill, and the top it gives one of a known height.
    pub(crate) fn sill_rows(&mut self, ui: &mut egui::Ui, openings: &[OpeningId]) {
        let doc = &self.drawing.editor.doc;
        let units = doc.units();
        let picked = || openings.iter().filter_map(|o| doc.opening(*o));
        let own = common(picked().map(|o| &o.sill));
        let floor = picked().all(|o| o.sill_height().is_some());
        let usual = match own {
            None => "various".to_owned(),
            Some(_) if floor => format!("{} (on the floor)", units.format_readout(0.0)),
            Some(_) => "not set".to_owned(),
        };
        let current = written(units, own.flatten());
        let head = match openings {
            [o] => doc.opening(*o).and_then(|o| o.head_height()),
            _ => None,
        };
        self.height_row(
            ui,
            "Sill",
            HeightOf::Sill(openings.to_vec()),
            current,
            &usual,
            "How far over the floor it starts: a length, or an expression of variables. Empty: \
             a door is on the floor, and a window's isn't known",
        );
        if let Some(head) = head {
            theme::row(ui, "Head", |ui| {
                ui.label(units.format_readout(head))
                    .on_hover_text("How far over the floor its top is: its sill and its height");
            });
        }
    }

    /// Drawing settings → Walls: how high they are, and the sizes their openings come in.
    pub(crate) fn walls_section(&mut self, ui: &mut egui::Ui) {
        theme::section(ui, "Walls and openings");
        let doc = &self.drawing.editor.doc;
        let current = written(doc.units(), doc.wall_height());
        self.height_row(
            ui,
            "Wall height",
            HeightOf::Drawing,
            current,
            "not set",
            "How high walls without a height of their own are: a length, or an expression of \
             variables",
        );
        theme::hint(
            ui,
            "For the link to Blender and for tags: a plan doesn't draw it. A wall can have its \
             own, in the Inspector.",
        );
        ui.add_space(4.0);
        theme::row(ui, "Size set", |ui| {
            self.size_set_picker(ui, "drawing_size_set");
        });
    }
}
