//! Single things a view hides, or has look its own way: hidden and shown again by a right-click
//! on the sheet or inside a view, listed and restyled in the view's Inspector, and painted
//! faded over the page while Show hidden is on (never into it: the page is as it prints).

use drift_core::{AnnotationRef, LayerLook, PlacedView, Sheet, ViewId, ViewThing};
use eframe::egui;

use crate::annotations::{self, AnnotationColors, AnnotationState};
use crate::app::layer_looks_ui::{LookRows, look_rows, summary};
use crate::app::sheet_annot_ui::{paint_shape, view_clip};
use crate::app::sheet_editor::SheetPick;
use crate::colour::Follows;
use crate::{DriftApp, PICK_RADIUS, notes, sheet_notes, theme};

impl DriftApp {
    /// What `t` is called in the Inspector.
    fn thing_name(&self, t: ViewThing) -> String {
        let ed = &self.drawing.editor;
        let doc = &ed.doc;
        let name = match t {
            ViewThing::Curve(id) => doc.get(id).map(|e| {
                let layer = doc.layer(e.layer).map_or("", |l| l.name.as_str());
                format!("{} \u{b7} {layer}", e.kind.type_name())
            }),
            ViewThing::Text(id) => doc.text(id).map(|t| {
                let words: String = t
                    .text
                    .lines()
                    .next()
                    .unwrap_or("")
                    .chars()
                    .take(24)
                    .collect();
                format!("Text \u{201c}{words}\u{201d}")
            }),
            ViewThing::Copy(id) => {
                let block = doc.instance(id).and_then(|i| doc.block(i.block));
                block.map(|b| format!("Copy of {}", b.name))
            }
            ViewThing::Fill(id) => doc.fill(id).map(|f| {
                let hatch = matches!(f.kind, drift_core::FillKind::Hatch(_));
                if hatch { "Hatch" } else { "Fill" }.to_owned()
            }),
            ViewThing::Wall(_) => Some("Wall".to_owned()),
            ViewThing::Opening(id) => doc.opening(id).map(|o| {
                let kind = o.kind().label();
                match &o.mark {
                    Some(mark) => format!("{kind} {mark}"),
                    None => kind.to_owned(),
                }
            }),
            ViewThing::Offset(_) => Some("Offset".to_owned()),
            ViewThing::Mark(AnnotationRef::Dimension(_)) => Some("Dimension".to_owned()),
            ViewThing::Mark(AnnotationRef::Annotation(id)) => {
                doc.annotation(id).map(|a| a.type_name().to_owned())
            }
        };
        name.unwrap_or_default()
    }

    /// Remember what of the model is under `pos` in a view of the sheet, for its menu.
    pub(crate) fn note_thing_at(
        &mut self,
        painter: &egui::Painter,
        rect: egui::Rect,
        sheet: &Sheet,
        pos: egui::Pos2,
    ) {
        self.drawing.view.sheet_thing_hit = None;
        let map = self.paper_map(rect);
        let paper = map.to_world(pos);
        let hidden = self.show_hidden_annotations;
        let ed = &mut self.drawing.editor;
        let Some((_, view)) = sheet_notes::port_at(&ed.doc, sheet, paper) else {
            return;
        };
        let mark = |shown: &[AnnotationRef]| {
            sheet_notes::model_annotation_at(painter, &ed.doc, &map, &view, shown, pos)
        };
        let mut hit = None;
        if hidden {
            hit = mark(&ed.view_marks(&view, true));
        }
        let hit = hit
            .or_else(|| mark(&ed.view_marks(&view, false)))
            .map(ViewThing::Mark);
        let reach = PICK_RADIUS * view.scale / map.camera.scale;
        let hit = hit.or_else(|| ed.view_thing_at(&view, view.to_world(paper), reach, hidden));
        self.drawing.view.sheet_thing_hit = hit.map(|t| (view.id, t));
    }

    /// The items for the thing the menu was opened on: hide it in this view, have it look its
    /// own way there, or show it again.
    pub(crate) fn thing_menu(&mut self, ui: &mut egui::Ui) {
        let Some((view, thing)) = self.drawing.view.sheet_thing_hit else {
            return;
        };
        let doc = &self.drawing.editor.doc;
        let Some(v) = doc.view(view).filter(|_| doc.thing_exists(thing)) else {
            return;
        };
        let hidden = v.hidden_things.contains(&thing);
        ui.label(egui::RichText::new(self.thing_name(thing)).small().weak());
        let now = ui.input(|i| i.time);
        let verb = if hidden {
            "Show in this view"
        } else {
            "Hide in this view"
        };
        if ui
            .button(verb)
            .on_hover_text("On every sheet the view is on, and in print. The model isn't changed")
            .clicked()
        {
            self.hide_things(view, &[thing], !hidden, now);
            ui.close();
        }
        if !hidden
            && thing.takes_look()
            && ui
                .button("Restyle in this view")
                .on_hover_text("A color, weight or line type of its own here")
                .clicked()
        {
            self.drawing.open_thing = Some((view, thing));
            self.drawing.view.sheet_pick = SheetPick::View;
            self.show_panel(crate::dock::Panel::Inspector);
            ui.close();
        }
        ui.separator();
    }

    /// Hide `things` in view `view`, or show them again: one undo step, and what to do next is
    /// said.
    pub(crate) fn hide_things(&mut self, view: ViewId, things: &[ViewThing], hide: bool, now: f64) {
        if !self.drawing.editor.hide_in_view(view, things, hide) || !hide {
            return;
        }
        let doc = &self.drawing.editor.doc;
        let title = doc.view(view).map_or("", |v| v.title()).to_owned();
        let mut said = format!("Hidden in {title}");
        if self.entered_placed().is_some() {
            said.push_str(" on its sheets. It still shows while you work in the view");
        } else if !self.show_hidden_annotations {
            said.push_str(". Alt+H shows hidden things");
        }
        self.set_status(said, false, now);
    }

    /// Working in a view of a sheet: hide what is picked in that view, or show it there again.
    pub(crate) fn hide_picked_menu(&mut self, ui: &mut egui::Ui) {
        let Some(view) = self.entered_placed() else {
            return;
        };
        let mut things = self.drawing.editor.picked_things();
        things.extend(self.picked_annotations().into_iter().map(ViewThing::Mark));
        if things.is_empty() || self.drawing.editor.block_edit.is_some() {
            return;
        }
        let hidden = things.iter().all(|t| view.hidden_things.contains(t));
        let verb = if hidden {
            "Show in this view"
        } else {
            "Hide in this view"
        };
        let now = ui.input(|i| i.time);
        if ui
            .button(verb)
            .on_hover_text("On every sheet the view is on. The model isn't changed")
            .clicked()
        {
            self.hide_things(view.id, &things, !hidden, now);
            ui.close();
        }
    }

    /// The rows of the view's Inspector for what it hides, and for each thing that looks its
    /// own way in it.
    pub(crate) fn thing_rows(&mut self, ui: &mut egui::Ui, view: &mut PlacedView) {
        let doc = &self.drawing.editor.doc;
        // (What is deleted is still named, for an undo.)
        let hidden = view
            .hidden_things
            .iter()
            .filter(|t| doc.thing_exists(**t))
            .count();
        if hidden > 0 {
            theme::row(ui, "Hidden", |ui| {
                ui.label(format!(
                    "{hidden} thing{}",
                    if hidden == 1 { "" } else { "s" }
                ));
                if ui
                    .small_button("Show all")
                    .on_hover_text("None of them hidden in this view")
                    .clicked()
                {
                    view.hidden_things.clear();
                }
            });
            theme::row(ui, "", |ui| {
                theme::checkbox(ui, &mut self.show_hidden_annotations, "Show hidden")
                    .on_hover_text(
                        "Paint them faded, to right-click and show again (Alt+H). They never \
                         print",
                    );
            });
        }
        let doc = &self.drawing.editor.doc;
        let open = self.drawing.open_thing.filter(|(v, _)| *v == view.id);
        let open = open.map(|(_, t)| t);
        let mut things: Vec<ViewThing> = view.thing_looks.keys().copied().collect();
        things.extend(open.filter(|t| !view.thing_looks.contains_key(t)));
        things.retain(|t| doc.thing_exists(*t));
        for t in things {
            let mut look = view.thing_looks.get(&t).copied().unwrap_or_default();
            let name = self.thing_name(t);
            ui.push_id(("thing_look", t), |ui| {
                ui.horizontal(|ui| {
                    let on = open == Some(t);
                    let room = (ui.available_width() - 120.0).max(60.0);
                    let clicked = ui
                        .scope(|ui| {
                            ui.set_max_width(room);
                            ui.add(egui::Button::selectable(on, name).truncate())
                                .on_hover_text("How this one thing looks in this view")
                        })
                        .inner
                        .clicked();
                    if clicked {
                        self.drawing.open_thing = (!on).then_some((view.id, t));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .small_button("Reset")
                            .on_hover_text("As it is in the model, in this view too")
                            .clicked()
                        {
                            look = LayerLook::default();
                            self.drawing.open_thing = None;
                        }
                        let text = egui::RichText::new(summary(&look)).small().weak();
                        ui.add(egui::Label::new(text).truncate());
                    });
                });
                if open == Some(t) {
                    ui.indent("thing_look_rows", |ui| {
                        look_rows(ui, &mut look, &self.thing_look_rows(t));
                    });
                }
            });
            if look.is_empty() {
                view.thing_looks.remove(&t);
            } else {
                view.thing_looks.insert(t, look);
            }
        }
    }

    /// What of a look `t` can take, and what color it has without one.
    fn thing_look_rows(&self, t: ViewThing) -> LookRows {
        let doc = &self.drawing.editor.doc;
        let own = match t {
            ViewThing::Curve(id) => doc.get(id).map(|e| (e.appearance.color, e.layer)),
            ViewThing::Text(id) => doc.text(id).map(|t| (t.appearance.color, t.layer)),
            ViewThing::Fill(id) => doc.fill(id).map(|f| (f.color, f.layer)),
            ViewThing::Copy(id) => doc.instance(id).map(|i| (None, i.layer)),
            _ => None,
        };
        let color = own.and_then(|(c, l)| c.or(doc.layer(l)?.color));
        LookRows {
            now: color.map_or(Follows::Ink, Follows::Colour),
            free: "As in the model",
            lines: !matches!(t, ViewThing::Text(_) | ViewThing::Fill(_)),
            halftone: "At half strength, on the paper",
        }
    }

    /// Paint what the sheet's views hide, faded, over the page, while Show hidden is on.
    pub(crate) fn paint_hidden_things(
        &mut self,
        painter: &egui::Painter,
        rect: egui::Rect,
        views: &[PlacedView],
        dark: bool,
    ) {
        if !self.show_hidden_annotations {
            return;
        }
        let paper = self.paper_map(rect);
        let color = theme::accent(dark).gamma_multiply(0.55);
        for v in views.iter().filter(|v| !v.hidden_things.is_empty()) {
            let painter = painter.with_clip_rect(view_clip(painter, &paper, v));
            let map = sheet_notes::port_map(&paper, v);
            let ed = &mut self.drawing.editor;
            for t in &v.hidden_things {
                if ed.doc.thing_exists(*t) {
                    for shape in ed.thing_shapes(*t) {
                        paint_shape(&painter, &map, shape, color);
                    }
                }
            }
            let marks = ed.view_marks(v, true);
            if marks.is_empty() {
                continue;
            }
            let colors = AnnotationColors {
                normal: color,
                driven: color,
                ..AnnotationColors::new(false)
            };
            let space = sheet_notes::port_space(&paper, v);
            let doc = &ed.doc;
            for r in &marks {
                let AnnotationRef::Dimension(id) = *r else {
                    continue;
                };
                let layout = doc.constraint(id).and_then(|c| {
                    space.layout_dimension(&painter, doc, Some(id), c, space.placement(doc, id))
                });
                if let Some(layout) = layout {
                    let state = AnnotationState::Normal;
                    annotations::paint_dimension(&painter, &layout, state, &colors);
                }
            }
            for l in space.layout_annotations(&painter, doc) {
                let r = AnnotationRef::Annotation(l.id);
                if marks.contains(&r) {
                    let style = space.style(&doc.draft_style_for(r));
                    let state = AnnotationState::Normal;
                    notes::paint_annotation(&painter, &l, state, &colors, &style);
                }
            }
        }
    }
}
