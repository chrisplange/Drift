//! The Inspector's rows for a sheet's own notes and dimensions, shared by one picked and
//! several: how a note's text is set, a leader's end, and the Inspector for several at once
//! (each setting shows "Mixed" where they differ, and a change goes to them all in one undo
//! step).

use drift_core::{
    DraftStyle, LeaderEnd, NoteFrame, NoteStyle, SheetAnnotation, SheetAnnotationId, SheetId,
    StyleOverride, TextAlign, TextSizeUnit, Tolerance,
};
use eframe::egui;

use crate::app::drafting_ui::{StyleRows, differ, style_rows, tolerance_rows};
use crate::app::note_look::{angle_field, kind_ticks, list_menu, spacing_field};
use crate::app::note_ui::{LeaderRow, WRAP_START, leader_rows};
use crate::*;

/// One change to how the picked notes' text is set.
pub(crate) struct NoteEdit {
    pub set: Box<dyn Fn(&mut NoteStyle)>,
    /// The undo step it is part of, for one typed or dragged.
    pub typed: Option<&'static str>,
}

impl NoteEdit {
    pub(crate) fn new(set: impl Fn(&mut NoteStyle) + 'static) -> Self {
        Self {
            set: Box::new(set),
            typed: None,
        }
    }

    pub(crate) fn typed(label: &'static str, set: impl Fn(&mut NoteStyle) + 'static) -> Self {
        Self {
            typed: Some(label),
            ..Self::new(set)
        }
    }
}

/// The undo step a run of typing in several dimensions' tolerance makes.
const TYPED_TOLERANCES: &str = "Edit sheet dimension tolerances";
/// The undo step a run of typing in several notes' leader end size makes.
const TYPED_END_SIZES: &str = "Edit sheet leader end sizes";

/// How the picked sheet notes' text is set: its height, weight, alignment, spacing, list, wrap
/// width, angle, frame and background. Each row shows the first note's value, or that they differ; what is
/// changed is returned, for them all.
pub(crate) fn sheet_note_rows(
    ui: &mut egui::Ui,
    styles: &[NoteStyle],
    draft: &DraftStyle,
    unit: TextSizeUnit,
) -> Option<NoteEdit> {
    note_rows(ui, styles, draft, unit, true)
}

/// [`sheet_note_rows`], with the rows for what is each note's own, the width it wraps to and its
/// angle, only if `own` (a named style has none).
pub(crate) fn note_rows(
    ui: &mut egui::Ui,
    styles: &[NoteStyle],
    draft: &DraftStyle,
    unit: TextSizeUnit,
    own: bool,
) -> Option<NoteEdit> {
    let first = styles.first()?;
    let mut edit: Option<NoteEdit> = None;
    let mixed = |of: fn(&NoteStyle) -> bool| differ(styles.iter().map(of));
    egui::Grid::new("sheet-note-style")
        .num_columns(2)
        .spacing([10.0, 6.0])
        .show(ui, |ui| {
            ui.label("Text height");
            let height = |s: &NoteStyle| s.height.unwrap_or(draft.text_height);
            let mut h = height(first);
            let several = differ(styles.iter().map(height));
            if crate::theme::text_size(ui, 90.0, &mut h, unit, 0.5..=100.0, several)
                .on_hover_text("The height of its capitals on the paper")
                .changed()
            {
                edit = Some(NoteEdit::new(move |s| s.height = Some(h)));
            }
            ui.end_row();
            ui.label("Style");
            ui.horizontal(|ui| {
                if let Some(e) = kind_ticks(ui, styles) {
                    edit = Some(e);
                }
            });
            ui.end_row();
            ui.label("Align");
            ui.horizontal(|ui| {
                let several = differ(styles.iter().map(|s| s.align));
                for al in TextAlign::ALL {
                    let on = !several && first.align == al;
                    if ui.selectable_label(on, theme::us(al.label())).clicked() && !on {
                        edit = Some(NoteEdit::new(move |s| s.align = al));
                    }
                }
            });
            ui.end_row();
            ui.label("Spacing");
            if let Some(e) = spacing_field(ui, 90.0, styles) {
                edit = Some(e);
            }
            ui.end_row();
            ui.label("List");
            if let Some(e) = list_menu(ui, None, styles) {
                edit = Some(e);
            }
            ui.end_row();
            let wrap_row = |ui: &mut egui::Ui, edit: &mut Option<NoteEdit>| {
                let several = differ(styles.iter().map(|s| s.wrap));
                // (A mixed tick is a dash; a click wraps them all.)
                let mut wraps = first.wrap.is_some() && !several;
                let tick = crate::theme::Checkbox::new(&mut wraps, "").indeterminate(several);
                if ui
                    .add(tick)
                    .on_hover_text("Wrap the text to a width")
                    .changed()
                {
                    *edit = Some(NoteEdit::new(move |s| {
                        s.wrap = wraps.then(|| s.wrap.unwrap_or(WRAP_START));
                    }));
                }
                if let Some(mut w) = first.wrap.filter(|_| !several)
                    && crate::theme::drag_sized(
                        ui,
                        90.0,
                        egui::DragValue::new(&mut w)
                            .speed(0.5)
                            .range(5.0..=1000.0)
                            .suffix(" mm"),
                    )
                    .on_hover_text("The width on the paper its lines break at")
                    .changed()
                {
                    *edit = Some(NoteEdit::new(move |s| s.wrap = Some(w)));
                }
            };
            if own {
                ui.label("Wrap");
                ui.horizontal(|ui| wrap_row(ui, &mut edit));
                ui.end_row();
                ui.label("Angle");
                if let Some(e) = angle_field(ui, 90.0, styles) {
                    edit = Some(e);
                }
                ui.end_row();
            }
            ui.label("Frame");
            let several = differ(styles.iter().map(|s| s.frame));
            egui::ComboBox::from_id_salt("sheet-note-frame")
                .icon(crate::theme::combo_icon)
                .selected_text(if several {
                    "Mixed"
                } else {
                    first.frame.label()
                })
                .show_ui(ui, |ui| {
                    for f in NoteFrame::ALL {
                        let on = !several && first.frame == f;
                        if ui.selectable_label(on, f.label()).clicked() && !on {
                            edit = Some(NoteEdit::new(move |s| s.frame = f));
                        }
                    }
                });
            ui.end_row();
            ui.label("Background");
            let several = mixed(|s| s.mask);
            let mut mask = first.mask && !several;
            let tick =
                crate::theme::Checkbox::new(&mut mask, "Fill background").indeterminate(several);
            if ui
                .add(tick)
                .on_hover_text("Opaque: paper behind the text, so it reads over lines and hatches")
                .changed()
            {
                edit = Some(NoteEdit::new(move |s| s.mask = mask));
            }
            ui.end_row();
        });
    edit
}

/// A menu of leader ends showing what `ends` have ("Mixed" when they differ): the one chosen.
pub(crate) fn leader_end_menu(
    ui: &mut egui::Ui,
    salt: impl egui::AsIdSalt,
    width: Option<f32>,
    ends: &[LeaderEnd],
) -> Option<LeaderEnd> {
    let first = *ends.first()?;
    let mixed = differ(ends.iter().copied());
    let mut chosen = None;
    let mut menu = egui::ComboBox::from_id_salt(salt)
        .icon(crate::theme::combo_icon)
        .selected_text(if mixed { "Mixed" } else { first.label() });
    if let Some(w) = width {
        menu = menu.width(w);
    }
    menu = menu.height(crate::theme::HEADS_MENU);
    menu.show_ui(ui, |ui| {
        for e in LeaderEnd::ALL {
            let on = !mixed && first == e;
            if ui.selectable_label(on, e.label()).clicked() && !on {
                chosen = Some(e);
            }
        }
    })
    .response
    .on_hover_text("What the leader ends in, where it points");
    chosen
}

/// What several picked sheet annotations are called together.
fn kind_name(picked: &[(SheetAnnotationId, SheetAnnotation)]) -> &'static str {
    let notes = picked
        .iter()
        .filter(|(_, a)| matches!(a, SheetAnnotation::Note { .. }))
        .count();
    let lines = picked
        .iter()
        .filter(|(_, a)| matches!(a, SheetAnnotation::Line { .. }))
        .count();
    let fills = picked
        .iter()
        .filter(|(_, a)| matches!(a, SheetAnnotation::Region { .. }))
        .count();
    let symbols = picked
        .iter()
        .filter(|(_, a)| matches!(a, SheetAnnotation::Symbol { .. }))
        .count();
    let tables = picked
        .iter()
        .filter(|(_, a)| matches!(a, SheetAnnotation::Table(_)))
        .count();
    let clouds = picked
        .iter()
        .filter(|(_, a)| matches!(a, SheetAnnotation::Cloud(_)))
        .count();
    if clouds == picked.len() {
        "revision clouds"
    } else if tables == picked.len() {
        "sheet tables"
    } else if symbols == picked.len() {
        "sheet symbols"
    } else if fills == picked.len() {
        "sheet fills"
    } else if notes == picked.len() {
        "sheet notes"
    } else if lines == picked.len() {
        "sheet lines"
    } else if notes + lines + fills + symbols + tables + clouds == 0 {
        "sheet dimensions"
    } else {
        "sheet annotations"
    }
}

impl DriftApp {
    /// Write several changed annotations of `sheet` back as one undo step, or (`typing`)
    /// merged into the step the same ones' typing under `label` began. One the document
    /// refuses leaves them all as they were.
    pub(crate) fn update_sheet_annotations(
        &mut self,
        sheet: SheetId,
        changed: Vec<(SheetAnnotationId, SheetAnnotation)>,
        label: &'static str,
        typing: bool,
    ) {
        // (What is picked is known by its first: picking anything else ends the typing.)
        let typed = changed.first().map(|(id, _)| *id).filter(|_| typing);
        // (What is locked keeps its place.)
        let changed: Vec<_> = changed
            .into_iter()
            .map(|(id, a)| (id, self.kept_in_place(sheet, id, a)))
            .collect();
        let doc = &mut self.drawing.editor.doc;
        let changed: Vec<_> = changed
            .into_iter()
            .filter(|(id, a)| {
                // (An issued revision's cloud stays as it is.)
                let was = doc.sheet_annotation(sheet, *id);
                was.is_some_and(|was| was != a && doc.cloud_locked(was).is_none())
            })
            .collect();
        if changed.is_empty() {
            return;
        }
        doc.begin();
        for (id, a) in changed {
            if doc.set_sheet_annotation(sheet, id, a).is_err() {
                doc.rollback();
                return;
            }
        }
        let tx = doc.commit(label);
        let history = &mut self.drawing.editor.history;
        let same = typed.is_some()
            && self.drawing.view.sheet_note_typing == typed
            && history.undo_label() == Some(label);
        if same {
            history.merge_into_last(tx);
        } else {
            history.push(tx);
        }
        self.drawing.view.sheet_note_typing = typed;
        self.drawing.editor.sync();
    }

    /// Write changed fills or symbols of `sheet` back as one undo step named `label`; a run of
    /// typing or dragging in one field of theirs is one step.
    pub(crate) fn update_drawn_on_sheet(
        &mut self,
        sheet: SheetId,
        changed: Vec<(SheetAnnotationId, SheetAnnotation)>,
        label: &str,
    ) {
        let ids: Vec<String> = changed.iter().map(|(id, _)| id.to_string()).collect();
        let unmarked = self.drawing.editor.doc.unmarked_openings();
        // (What is locked keeps its place.)
        let changed: Vec<_> = changed
            .into_iter()
            .map(|(id, a)| (id, self.kept_in_place(sheet, id, a)))
            .collect();
        let doc = &mut self.drawing.editor.doc;
        let changed: Vec<_> = changed
            .into_iter()
            .filter(|(id, a)| {
                // (An issued revision's cloud stays as it is.)
                let was = doc.sheet_annotation(sheet, *id);
                was.is_some_and(|was| was != a && doc.cloud_locked(was).is_none())
            })
            .collect();
        if changed.is_empty() {
            return;
        }
        doc.begin();
        for (id, a) in changed {
            if doc.set_sheet_annotation(sheet, id, a).is_err() {
                doc.rollback();
                self.drawing.editor.sync();
                return;
            }
        }
        let key = format!("drawn on sheet {}", ids.join(","));
        self.commit_typing(label, Some(&key));
        self.say_marked(unmarked);
    }

    /// The Inspector with several annotations picked: what they share. Notes show how their
    /// text is set and their leaders' ends, dimensions their tolerance, and all of them the
    /// drafting style they set themselves. A row shows "Mixed" where they differ; changing
    /// it changes them all, in one undo step.
    pub(crate) fn sheet_annotations_inspector(&mut self, ui: &mut egui::Ui, on: &str) {
        let Some(sheet) = self.current_sheet() else {
            return;
        };
        let mut doc = &self.drawing.editor.doc;
        let picked: Vec<(SheetAnnotationId, SheetAnnotation)> = self
            .picked_sheet_annotations()
            .into_iter()
            .filter_map(|id| Some((id, doc.sheet_annotation(sheet, id)?.clone())))
            .collect();
        if picked.is_empty() {
            return;
        }
        let name = kind_name(&picked);
        crate::app::panels::title(
            ui,
            None,
            &format!("{} {name}", picked.len()),
            &format!("On {on}"),
        );
        ui.label(
            egui::RichText::new(
                "Drag one to move them all. Shift-click one to leave it out, or a view to \
                 move it with them.",
            )
            .small()
            .weak(),
        );
        ui.add_space(6.0);
        let draft = doc.draft_style();
        let units = doc.units();
        let mut after = picked.clone();
        let mut label = "Edit sheet annotations";
        let mut typing = false;
        // Notes: how their text is set, and their leaders' ends.
        let styles: Vec<NoteStyle> = picked
            .iter()
            .filter_map(|(_, a)| match a {
                SheetAnnotation::Note { style, .. } => Some(style.clone()),
                SheetAnnotation::Dimension { .. }
                | SheetAnnotation::Line { .. }
                | SheetAnnotation::Region { .. }
                | SheetAnnotation::Symbol { .. }
                | SheetAnnotation::Table(_)
                | SheetAnnotation::Cloud(_) => None,
            })
            .collect();
        let notes = styles.len() == picked.len();
        if notes {
            label = "Edit sheet notes";
            let font = self.note_font_row(ui, &styles);
            doc = &self.drawing.editor.doc;
            let edit = sheet_note_rows(ui, &styles, &draft, units.text_size_unit()).or(font);
            if let Some(field) = edit.as_ref().and_then(|e| e.typed) {
                (typing, label) = (true, field);
            }
            let ends: Vec<LeaderEnd> = picked
                .iter()
                .flat_map(|(_, a)| match a {
                    SheetAnnotation::Note { leaders, .. } => leaders.as_slice(),
                    SheetAnnotation::Dimension { .. }
                    | SheetAnnotation::Line { .. }
                    | SheetAnnotation::Region { .. }
                    | SheetAnnotation::Symbol { .. }
                    | SheetAnnotation::Table(_)
                    | SheetAnnotation::Cloud(_) => &[],
                })
                .map(|l| l.leader.end)
                .collect();
            let mut end = None;
            if !ends.is_empty() {
                theme::row(ui, "All leaders", |ui| {
                    end = leader_end_menu(ui, "sheet-notes-end", None, &ends);
                });
            }
            for (_, a) in &mut after {
                if let SheetAnnotation::Note { style, leaders, .. } = a {
                    if let Some(edit) = &edit {
                        (edit.set)(style);
                    }
                    if let Some(end) = end {
                        for l in leaders.iter_mut() {
                            l.leader.end = end;
                        }
                    }
                }
            }
            let mut rows: Vec<LeaderRow<'_>> = after
                .iter_mut()
                .filter_map(|(_, a)| match a {
                    SheetAnnotation::Note {
                        leaders,
                        style,
                        look,
                        ..
                    } => Some((
                        leaders,
                        look.apply(&draft).arrow_size,
                        style.frame != NoteFrame::None,
                    )),
                    _ => None,
                })
                .flat_map(|(leaders, arrow_size, framed)| {
                    leaders.iter_mut().map(move |l| LeaderRow {
                        leader: &mut l.leader,
                        arrow_size,
                        framed,
                    })
                })
                .collect();
            if leader_rows(ui, &mut rows) {
                typing = true;
                label = TYPED_END_SIZES;
            }
        }
        // Dimensions: their tolerance, while they measure one kind of thing (a length's is
        // in the drawing's unit, an angle's in degrees).
        let measured: Vec<(bool, &Tolerance)> = picked
            .iter()
            .filter_map(|(_, a)| match a {
                SheetAnnotation::Dimension { measure, note, .. } => Some((
                    matches!(measure, drift_core::Constraint::Angle { .. }),
                    &note.tolerance,
                )),
                SheetAnnotation::Note { .. }
                | SheetAnnotation::Line { .. }
                | SheetAnnotation::Region { .. }
                | SheetAnnotation::Symbol { .. }
                | SheetAnnotation::Table(_)
                | SheetAnnotation::Cloud(_) => None,
            })
            .collect();
        let dimensions = measured.len() == picked.len();
        if dimensions {
            label = "Edit sheet dimensions";
        }
        if dimensions
            && let Some(&(angle, was)) = measured.first()
            && !differ(measured.iter().map(|(angle, _)| *angle))
        {
            let mixed = differ(measured.iter().map(|(_, t)| *t));
            let mut tolerance = was.clone();
            let change = tolerance_rows(ui, &mut tolerance, mixed, angle, units);
            // A kind chosen goes to them all, even the one the first already had (they
            // differed, and the menu said Mixed).
            if change.chosen || tolerance != *was {
                for (_, a) in &mut after {
                    if let SheetAnnotation::Dimension { note, .. } = a {
                        note.tolerance = tolerance.clone();
                    }
                }
            }
            if change.typed {
                typing = true;
                label = TYPED_TOLERANCES;
            }
        }
        // Lines: their pen and heads, while every one picked is a line.
        let lines = picked
            .iter()
            .all(|(_, a)| matches!(a, SheetAnnotation::Line { .. }));
        if lines {
            label = "Edit sheet lines";
            let open = picked
                .iter()
                .any(|(_, a)| matches!(a, SheetAnnotation::Line { shape, .. } if shape.is_open()));
            let mut rows: Vec<_> = after
                .iter_mut()
                .filter_map(|(_, a)| match a {
                    SheetAnnotation::Line { pen, ends, .. } => Some((pen, ends)),
                    _ => None,
                })
                .collect();
            let dark = ui.visuals().dark_mode;
            crate::app::sheet_draw::line_rows(ui, open, &mut rows, dark);
        }
        // Fills: their style and outline, while every one picked is a fill.
        let fills = picked
            .iter()
            .all(|(_, a)| matches!(a, SheetAnnotation::Region { .. }));
        if fills {
            self.hatch_patterns.update(doc.custom_patterns());
            let mut rows: Vec<_> = after
                .iter_mut()
                .filter_map(|(_, a)| match a {
                    SheetAnnotation::Region { fill, outline, .. } => Some((fill, outline)),
                    _ => None,
                })
                .collect();
            let patterns = &self.hatch_patterns;
            crate::app::sheet_draw::region_rows(ui, patterns, draft.scale, &mut rows);
        }
        // Tables: their headings and text, while every one picked is a table.
        let mut tables: Vec<_> = after
            .iter_mut()
            .filter_map(|(_, a)| match a {
                SheetAnnotation::Table(t) => Some(t),
                _ => None,
            })
            .collect();
        let all_tables = tables.len() == picked.len();
        if all_tables {
            crate::app::sheet_table_ui::header_and_height(ui, doc, &mut tables);
        }
        // Clouds: their revision, scallops and tags, while every one picked is a cloud.
        let mut clouds: Vec<_> = after
            .iter_mut()
            .filter_map(|(_, a)| match a {
                SheetAnnotation::Cloud(c) => Some(c),
                _ => None,
            })
            .collect();
        let all_clouds = clouds.len() == picked.len();
        let new_revision = all_clouds && crate::app::cloud_ui::cloud_rows(ui, doc, &mut clouds);
        // (What is drawn on the paper has no drafting style of its own.)
        let drawn = |a: &SheetAnnotation| {
            !matches!(
                a,
                SheetAnnotation::Note { .. } | SheetAnnotation::Dimension { .. }
            )
        };
        let own: Vec<StyleOverride> = picked
            .iter()
            .filter(|(_, a)| !drawn(a))
            .map(|(_, a)| a.look())
            .collect();
        let texts: Vec<Option<NoteStyle>> = picked
            .iter()
            .filter(|(_, a)| !drawn(a))
            .map(|(_, a)| match a {
                SheetAnnotation::Note { style, .. } => Some(style.clone()),
                _ => None,
            })
            .collect();
        let change = if own.is_empty() {
            crate::app::drafting_ui::StyleChange::NONE
        } else {
            style_rows(
                ui,
                &StyleRows {
                    drawing: draft,
                    own: &own,
                    styles: doc.named_styles_shared(),
                    for_notes: (notes || dimensions).then_some(notes),
                    notes: &texts,
                    of_style: false,
                    text_height: dimensions,
                    arrows: !notes,
                    two_ends: picked.iter().all(|(_, a)| {
                        matches!(a, SheetAnnotation::Dimension { measure, .. }
                            if crate::app::drafting_ui::has_two_ends(measure))
                    }),
                    numbers: dimensions,
                    lengths: dimensions && measured.iter().any(|(angle, _)| !angle),
                    angles: dimensions && measured.iter().any(|(angle, _)| *angle),
                    units,
                    extension: dimensions,
                    unit: units.text_size_unit(),
                },
            )
        };
        if let Some(edit) = &change.edit {
            for (_, a) in &mut after {
                match a {
                    SheetAnnotation::Note { look, .. }
                    | SheetAnnotation::Dimension { look, .. } => edit(look),
                    SheetAnnotation::Line { .. }
                    | SheetAnnotation::Region { .. }
                    | SheetAnnotation::Symbol { .. }
                    | SheetAnnotation::Table(_)
                    | SheetAnnotation::Cloud(_) => {}
                }
            }
        }
        // Align and Space on sheet: run after this Inspector has written the sheet, which
        // would otherwise put back what they moved.
        let lined_up = self.sheet_align_rows(ui);
        theme::section(ui, "Arrange");
        let arrange = Self::arrange_buttons(ui, "this sheet");
        ui.add_space(16.0);
        if theme::danger_button(ui, "Delete")
            .on_hover_text("Delete them from this sheet (Delete)")
            .clicked()
        {
            self.delete_picked_whole();
        } else {
            if fills {
                self.update_drawn_on_sheet(sheet, after, "Edit sheet fills");
            } else if all_tables {
                self.update_drawn_on_sheet(sheet, after, "Edit tables");
            } else if all_clouds {
                self.update_drawn_on_sheet(sheet, after, "Edit revision clouds");
                if new_revision {
                    let ids: Vec<_> = picked.iter().map(|(id, _)| *id).collect();
                    self.new_cloud_revision(sheet, &ids);
                }
            } else {
                self.update_sheet_annotations(sheet, after, label, typing);
            }
            if let Some(how) = arrange {
                self.arrange(ui.ctx(), how);
            }
            if let Some(command) = lined_up {
                let ctx = ui.ctx().clone();
                self.run_command(&ctx, command);
            }
        }
        if let Some(pick) = &change.pick {
            let picked: Vec<_> = picked
                .iter()
                .map(|(id, _)| drift_edit::match_props::Annotated::Sheet(sheet, *id))
                .collect();
            self.pick_named_style(ui.ctx(), &picked, pick);
        }
        if change.open_settings {
            self.open_drawing_settings(ui.ctx());
        }
        ui.add_space(10.0);
    }
}
