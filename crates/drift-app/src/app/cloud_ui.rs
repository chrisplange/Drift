//! Revision clouds in the Inspector: the revision they are for, their scallops and tags.

use drift_core::sheet_annotations::CLOUD_ARCS;
use drift_core::{Document, RevisionCloud, SheetAnnotation, SheetAnnotationId, SheetId};
use eframe::egui;

use crate::app::drafting_ui::differ;
use crate::*;

/// The rows clouds picked together share (or one has). Those of a revision that has been issued
/// are left as they are. Returns whether they are to be for a new revision.
pub(crate) fn cloud_rows(
    ui: &mut egui::Ui,
    doc: &Document,
    clouds: &mut [&mut RevisionCloud],
) -> bool {
    let lock = |c: &RevisionCloud| c.issue.and_then(|i| doc.issue(i)).filter(|i| i.issued);
    if let Some(issue) = clouds.iter().find_map(|c| lock(c)) {
        ui.label(
            egui::RichText::new(format!(
                "Revision {} is issued: untick Issued in Drawing settings to change its clouds",
                issue.rev.trim()
            ))
            .small()
            .weak(),
        );
    }
    // The rows are for the others, or say what the locked ones are if they all are.
    let all_locked = clouds.iter().all(|c| lock(c).is_some());
    let mut clouds: Vec<&mut RevisionCloud> = clouds
        .iter_mut()
        .map(|c| &mut **c)
        .filter(|c| all_locked || lock(c).is_none())
        .collect();
    let mut new = false;
    ui.add_enabled_ui(!all_locked, |ui| {
        let Some((first, tagged, arc)) = clouds.first().map(|c| (c.issue, c.tag.is_some(), c.arc))
        else {
            return;
        };
        let name = |i: &drift_core::Issue| {
            let parts = [i.rev.trim(), i.description.trim()];
            let parts: Vec<&str> = parts.into_iter().filter(|p| !p.is_empty()).collect();
            parts.join(" · ")
        };
        let mixed = differ(clouds.iter().map(|c| c.issue));
        let shown = match first.and_then(|i| doc.issue(i)) {
            _ if mixed => "Mixed".to_owned(),
            Some(i) => name(i),
            None => "None".to_owned(),
        };
        let mut chosen = None;
        theme::row(ui, "Revision", |ui| {
            egui::ComboBox::from_id_salt("cloud-revision")
                .icon(crate::theme::combo_icon)
                .selected_text(shown)
                .truncate()
                .width(ui.available_width())
                .show_ui(ui, |ui| {
                    let none = first.is_none() && !mixed;
                    if ui.selectable_label(none, "None").clicked() {
                        chosen = Some(None);
                    }
                    for (id, i) in doc.issues() {
                        let on = first == Some(*id) && !mixed;
                        let row = egui::Button::selectable(on, name(i));
                        let row = ui.add_enabled(!i.issued, row);
                        if row.on_disabled_hover_text("Issued").clicked() {
                            chosen = Some(Some(*id));
                        }
                    }
                    ui.separator();
                    new = ui.button("New revision").clicked();
                })
                .response
                .on_hover_text("The drawing's revision it is for (Drawing settings has the list)");
        });
        if let Some(issue) = chosen {
            for c in clouds.iter_mut() {
                c.issue = issue;
            }
        }
        theme::row(ui, "Arc size", |ui| {
            let mut mm = arc;
            let imperial = !doc.units().length.is_metric();
            let tip = "How long each scallop is on the paper";
            let w = ui.available_width();
            if crate::app::sheets_ui::paper_place(ui, w, &mut mm, 0.0, imperial, tip) {
                for c in clouds.iter_mut() {
                    c.arc = mm.clamp(*CLOUD_ARCS.start(), *CLOUD_ARCS.end());
                }
            }
        });
        let mixed = differ(clouds.iter().map(|c| c.tag.is_some()));
        let mut tag = tagged && !mixed;
        let tick = theme::Checkbox::new(&mut tag, "Tag").indeterminate(mixed);
        let tip = "A triangle with the revision's name. Drag it to move it";
        if ui.add(tick).on_hover_text(tip).changed() {
            for c in clouds.iter_mut() {
                // (Clear of the first corner, where it can be dragged from.)
                c.tag = tag.then(|| c.tag.unwrap_or(DVec2::splat(-8.0)));
            }
        }
    });
    new
}

impl DriftApp {
    /// Add a revision to the drawing's list, and make clouds `ids` of `sheet` for it: one undo
    /// step.
    pub(crate) fn new_cloud_revision(&mut self, sheet: SheetId, ids: &[SheetAnnotationId]) {
        let ed = &mut self.drawing.editor;
        ed.doc.begin();
        let next = crate::app::revisions_ui::next_issue(&ed.doc);
        let issue = ed.doc.add_issue(next);
        for id in ids {
            if let Some(a @ SheetAnnotation::Cloud(c)) = ed.doc.sheet_annotation(sheet, *id)
                && ed.doc.cloud_locked(a).is_none()
            {
                let mut c = c.clone();
                c.issue = Some(issue);
                let _ = ed
                    .doc
                    .set_sheet_annotation(sheet, *id, SheetAnnotation::Cloud(c));
            }
        }
        ed.commit("Add revision");
    }
}
