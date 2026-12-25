//! What marks, detail callouts and sheet notes say of the view they name: which placement of it
//! they read, what is written beside them, and the scale they are left out below.

use drift_core::{
    AnnotationId, Document, MarkSet, PortId, SheetAnnotation, SheetAnnotationId, SheetId, ViewId,
};
use eframe::egui;

use crate::{DriftApp, theme};

/// What names a view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NamesView {
    /// A section or elevation mark, and which of its ways.
    Mark(AnnotationId, usize),
    /// The callout of a detail view.
    Detail(ViewId),
    Note(SheetId, SheetAnnotationId),
}

/// A placement (a sheet, and a viewport by its index), or none in particular.
pub(crate) type Placement = Option<(SheetId, usize)>;
pub(crate) type Chosen = (NamesView, Placement);

/// How a view's number and sheet are read where it is on none.
fn reads(doc: &Document, view: ViewId, port: Option<PortId>) -> (String, String) {
    let none = || ("–".to_owned(), "–".to_owned());
    doc.view_reference_at(view, port).unwrap_or_else(none)
}

/// The Reads row of what names `view` and `port`: the number and sheet it reads and, where the
/// view is placed more than once, a menu of its placements. `free` is what naming none is
/// called. Returns the placement chosen.
pub(crate) fn reads_row(
    ui: &mut egui::Ui,
    doc: &Document,
    view: ViewId,
    port: Option<PortId>,
    free: &str,
) -> Option<Placement> {
    let all: Vec<(SheetId, usize)> = doc.placements(view).collect();
    let mut chosen = None;
    theme::row(ui, "Reads", |ui| {
        let (number, on) = reads(doc, view, port);
        if all.len() < 2 {
            let r = ui.label(format!("{number} / {on}"));
            r.on_hover_text(if all.is_empty() {
                "The view isn't on a sheet yet"
            } else {
                "The view's number on its sheet, and the sheet's number"
            });
            return;
        }
        let id_of = |(s, k): (SheetId, usize)| doc.sheet(s)?.viewports.get(k)?.id;
        let named = port.filter(|p| all.iter().any(|at| id_of(*at) == Some(*p)));
        let shown = match named {
            Some(_) => format!("{number} / {on}"),
            None => free.to_owned(),
        };
        egui::ComboBox::from_id_salt("mark_port")
            .icon(theme::combo_icon)
            .selected_text(shown)
            .width(ui.available_width())
            .truncate()
            .show_ui(ui, |ui| {
                if ui.selectable_label(named.is_none(), free).clicked() {
                    chosen = Some(None);
                }
                for (sheet, k) in &all {
                    let Some(s) = doc.sheet(*sheet) else {
                        continue;
                    };
                    let number = s.view_number(*k).unwrap_or_default();
                    let on = match s.fields.number.trim() {
                        "" => s.name.trim(),
                        n => n,
                    };
                    let here = named.is_some() && id_of((*sheet, *k)) == named;
                    let row = ui.selectable_label(here, format!("{number} / {on}"));
                    if row.clicked() {
                        chosen = Some(Some((*sheet, *k)));
                    }
                }
            })
            .response
            .on_hover_text("The view is placed more than once: which one's number and sheet");
    });
    chosen
}

/// The rows for what is written beside a mark, and the scale it is left out below. `drawing` is
/// the drawing's scale, where a limit starts. True if text was typed.
pub(crate) fn mark_set_rows(
    ui: &mut egui::Ui,
    set: &mut MarkSet,
    drawing: f64,
    imperial: bool,
) -> bool {
    let mut typed = false;
    theme::row(ui, "Beside it", |ui| {
        let field = theme::field(
            ui,
            egui::TextEdit::singleline(&mut set.note)
                .hint_text("SIM")
                .desired_width(ui.available_width()),
        );
        field.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, "Beside it")
        });
        typed = field.on_hover_text("Written beside the mark").changed();
    });
    theme::row(ui, "Hide", |ui| {
        let mut on = set.coarsest.is_some();
        theme::checkbox(ui, &mut on, "Below a scale").on_hover_text(
            "Left out of views on sheets at a smaller scale than this. The model still shows it",
        );
        if on != set.coarsest.is_some() {
            set.coarsest = on.then_some(drawing);
        }
    });
    if let Some(scale) = &mut set.coarsest {
        theme::row(ui, "Smallest scale", |ui| {
            let width = ui.available_width();
            crate::app::scale_menu::scale_menu(ui, "mark_coarsest", scale, imperial, width);
        });
    }
    typed
}

impl DriftApp {
    /// Write the placement just chosen in the Inspector, once its other changes are.
    pub(crate) fn write_chosen_placement(&mut self) {
        if let Some((of, at)) = self.drawing.view.placement_chosen.take() {
            self.read_placement(of, at);
        }
    }

    /// Have `of` read placement `at` of the view it names, or none in particular: one step.
    pub(crate) fn read_placement(&mut self, of: NamesView, at: Placement) {
        let doc = &mut self.drawing.editor.doc;
        doc.begin();
        // (A viewport from an older Drift has no id yet.)
        let port = at.and_then(|(sheet, index)| doc.tie_viewport(sheet, index));
        match of {
            NamesView::Mark(id, way) => {
                if let Some(mut a) = doc.annotation(id).cloned() {
                    if let Some((_, now)) = a.links_mut().into_iter().nth(way) {
                        *now = port;
                    }
                    let _ = doc.set_annotation(id, a);
                }
            }
            NamesView::Detail(id) => {
                if let Some(mut v) = doc.view(id).cloned() {
                    if let Some(d) = &mut v.detail {
                        d.set.port = port;
                    }
                    doc.set_view(id, v);
                }
            }
            NamesView::Note(sheet, id) => {
                if let Some(mut a) = doc.sheet_annotation(sheet, id).cloned() {
                    if let SheetAnnotation::Note { reads: Some(r), .. } = &mut a {
                        r.port = port;
                    }
                    let _ = doc.set_sheet_annotation(sheet, id, a);
                }
            }
        }
        self.drawing.editor.commit("Placement read");
    }
}
