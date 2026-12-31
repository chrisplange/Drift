//! Single things a view hides, or has look its own way: hidden and shown again by a right-click
//! on the sheet or inside a view, listed and restyled in the view's Inspector, and painted
//! faded over the page while Show hidden is on (never into it: the page is as it prints).

use drift_core::{AnnotationRef, Bounds, DVec2, LayerLook, PlacedView, Sheet, ViewId, ViewThing};
use eframe::egui;

use crate::annotations::{AnnotationColors, AnnotationState};
use crate::app::layer_looks_ui::{LookRows, look_rows, summary};
use crate::app::sheet_annot_ui::view_clip;
use crate::app::sheet_editor::SheetPick;
use crate::colour::Follows;
use crate::{DriftApp, PICK_RADIUS, sheet_notes, theme};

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
            ViewThing::Sweep(_) => Some("Sweep".to_owned()),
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
        // (The corners of a round detail are paper.)
        if view.is_round() && paper.distance(view.frame.at) > view.frame.size.x * 0.5 {
            return;
        }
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
            self.drawing.view.sheet_thing_hit = None;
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
            // (Of several picked views, that one alone: the Inspector shows its rows.)
            self.drawing.view.view_set = None;
            self.drawing.picked_view = Some(view);
            self.drawing.view.sheet_thing_hit = None;
            self.open_panel(crate::dock::Panel::Inspector);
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
                        look_rows(ui, &mut look, &self.thing_look_rows(view, t));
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

    /// What of a look `t` can take, and what color `v` draws it in without one.
    fn thing_look_rows(&self, v: &PlacedView, t: ViewThing) -> LookRows {
        let doc = &self.drawing.editor.doc;
        let layer = |id: drift_core::LayerId| {
            let layer = doc.layer(id)?;
            Some(match v.layer_looks.get(&id) {
                Some(look) => look.on(layer),
                None => layer.clone(),
            })
        };
        let curve = |id| {
            let e = doc.get(id)?;
            e.appearance.color.or(layer(e.layer)?.color)
        };
        let color = match t {
            ViewThing::Curve(id) => curve(id),
            ViewThing::Text(id) => doc
                .text(id)
                .and_then(|t| t.appearance.color.or(layer(t.layer)?.color)),
            ViewThing::Fill(id) => doc.fill(id).and_then(|f| {
                let own = f.color.or(layer(f.layer)?.fill_colour());
                let solid = f.kind == drift_core::FillKind::Solid;
                own.or(solid.then_some(crate::output::DEFAULT_FILL))
            }),
            ViewThing::Copy(id) => doc.instance(id).and_then(|i| layer(i.layer)?.color),
            ViewThing::Wall(id) => doc.wall(id).and_then(|w| layer(w.layer)?.color),
            ViewThing::Opening(id) => doc.opening(id).and_then(|o| {
                let on = o.layer.or_else(|| Some(doc.wall(o.wall)?.layer));
                layer(on?)?.color
            }),
            ViewThing::Offset(id) => doc
                .offset(id)
                .and_then(|o| curve(*o.made.curves.values().next()?)),
            ViewThing::Sweep(id) => doc
                .sweep(id)
                .and_then(|s| curve(*s.made.curves.values().next()?)),
            ViewThing::Mark(_) => None,
        };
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
        sheet: &Sheet,
        views: &[PlacedView],
        dark: bool,
    ) {
        if !self.show_hidden_annotations {
            return;
        }
        let paper = self.paper_map(rect);
        let color = theme::accent(dark).gamma_multiply(0.55);
        let colors = AnnotationColors {
            normal: color,
            driven: color,
            ..AnnotationColors::paper(self.paper_is_dark(painter.ctx()))
        };
        for (k, v) in views.iter().enumerate() {
            if v.hidden_things.is_empty() {
                continue;
            }
            // (Where a view drawn over this one covers it, it isn't seen.)
            let over = views[k + 1..].iter().filter(|o| {
                let fills = drift_draft::sheet::fills_drawing_area(sheet, o.frame.bounds());
                !(fills || o.clear && !o.is_round())
            });
            let seen = Seen {
                round: v.is_round().then_some((v.frame.at, v.frame.size.x * 0.5)),
                under: over.map(|o| o.frame.bounds()).collect(),
            };
            let painter = painter.with_clip_rect(view_clip(painter, &paper, v));
            let zoom = self.drawing.view.preview.zoom;
            let ed = &mut self.drawing.editor;
            for t in &v.hidden_things {
                if !ed.doc.thing_exists(*t) || !t.takes_look() || !ed.thing_would_draw(v, *t) {
                    continue;
                }
                let stroke = egui::Stroke::new(2.0, color);
                for shape in ed.thing_shapes(*t) {
                    let points = shape.flatten(0.5 * v.scale / paper.camera.scale);
                    for s in points.windows(2) {
                        for [a, b] in seen.parts([v.to_paper(s[0]), v.to_paper(s[1])]) {
                            let ends = [paper.to_screen(a), paper.to_screen(b)];
                            painter.line_segment(ends, stroke);
                        }
                    }
                }
            }
            let marks = ed.view_marks(v, true);
            if marks.is_empty() {
                continue;
            }
            let space = sheet_notes::view_space(&paper, v);
            let doc = &ed.doc;
            let state = AnnotationState::Normal;
            for r in &marks {
                let AnnotationRef::Dimension(id) = *r else {
                    continue;
                };
                let layout = doc.constraint(id).and_then(|c| {
                    space.layout_dimension(&painter, doc, Some(id), c, space.placement(doc, id))
                });
                if let Some(layout) = layout.filter(|l| seen.has(paper.to_world(l.text_pos))) {
                    space.paint_dimension(
                        &crate::app::sheet_annot_ui::page_pen(&painter, zoom),
                        &layout,
                        state,
                        &colors,
                    );
                }
            }
            for l in space.layout_annotations(&painter, doc) {
                let r = AnnotationRef::Annotation(l.id);
                if !marks.contains(&r) {
                    continue;
                }
                // (A center mark is lines alone, which the model draws by itself.)
                for [a, b] in &l.segments {
                    for part in seen.parts([paper.to_world(*a), paper.to_world(*b)]) {
                        let ends = part.map(|p| paper.to_screen(p));
                        painter.line_segment(ends, egui::Stroke::new(1.0, color));
                    }
                }
                space.paint_annotation(&painter, &l, state, &colors, &doc.draft_style_for(r));
            }
        }
    }
}

/// What of a view is seen on the paper (mm).
struct Seen {
    /// The circle of a round detail: its middle and radius.
    round: Option<(DVec2, f64)>,
    /// The frames of the views drawn over it.
    under: Vec<Bounds>,
}

impl Seen {
    fn has(&self, p: DVec2) -> bool {
        self.round.is_none_or(|(c, r)| p.distance(c) <= r)
            && !self
                .under
                .iter()
                .any(|b| p.cmpge(b.min).all() && p.cmple(b.max).all())
    }

    /// The parts of a straight line that are seen.
    fn parts(&self, [a, b]: [DVec2; 2]) -> Vec<[DVec2; 2]> {
        if self.round.is_none() && self.under.is_empty() {
            return vec![[a, b]];
        }
        let d = b - a;
        let mut cuts = vec![0.0, 1.0];
        if let Some((c, r)) = self.round {
            let (f, l) = (a - c, d.length_squared());
            let (half, rest) = (f.dot(d) / l, (f.length_squared() - r * r) / l);
            let root = (half * half - rest).sqrt();
            cuts.extend([-half - root, -half + root]);
        }
        for u in &self.under {
            cuts.extend([u.min, u.max].iter().flat_map(|p| {
                let t = (*p - a) / d;
                [t.x, t.y]
            }));
        }
        cuts.retain(|t| (0.0..=1.0).contains(t));
        cuts.sort_by(f64::total_cmp);
        let between = cuts.windows(2).filter(|w| w[1] > w[0]);
        between
            .filter(|w| self.has(a + d * ((w[0] + w[1]) * 0.5)))
            .map(|w| [a + d * w[0], a + d * w[1]])
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hidden_line_is_painted_only_where_its_view_is_seen() {
        let v = DVec2::new;
        let seen = Seen {
            round: Some((v(0.0, 0.0), 10.0)),
            under: vec![Bounds {
                min: v(2.0, -5.0),
                max: v(4.0, 5.0),
            }],
        };
        let parts = seen.parts([v(-20.0, 0.0), v(20.0, 0.0)]);
        let ends: Vec<f64> = parts.iter().flatten().map(|p| p.x.round()).collect();
        assert_eq!(ends, [-10.0, 2.0, 4.0, 10.0]);
        assert!(seen.parts([v(-20.0, 11.0), v(20.0, 11.0)]).is_empty());
    }
}
