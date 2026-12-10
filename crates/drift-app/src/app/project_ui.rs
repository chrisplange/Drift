//! Linked views, prototype (docs/linked-views-design.md §2, §6): Draw linked view on a mark,
//! the Project tool's bar, guides hovered and picked with the select tool, the lighting
//! between guides and their sources, guides seen moving in a drag, and the status bar's
//! broken and held pills.

use std::collections::BTreeSet;

use drift_core::{AnnotationId, Emphasis, EntityId, LineKind, Shape, SketchItem};
use glam::DVec2;

use crate::overlay::ScreenMap;
use crate::*;

impl DriftApp {
    /// Draw linked view: the Project tool, with the mark's direction, placing.
    pub(crate) fn start_project_from_mark(&mut self, id: AnnotationId) {
        let Some(start) = self
            .drawing
            .editor
            .doc
            .annotation(id)
            .and_then(drift_edit::editor::mark_frame)
        else {
            return;
        };
        self.switch_tool(ToolKind::Project);
        // (After the switch: the tool is made fresh, and takes this up.)
        self.drawing.editor.project_from = Some(start);
        self.drawing.editor.project_from_link = None;
        self.drawing.picked_guides.clear();
        // (The mark is let go: Esc then ends the tool, not the mark's pick.)
        self.drawing.editor.selected_annotation = None;
        self.drawing.editor.annotation_picks.clear();
    }

    /// Add guides: the Project tool picking with link `i`'s frame.
    pub(crate) fn start_add_guides(&mut self, i: usize) {
        self.switch_tool(ToolKind::Project);
        self.drawing.editor.project_from_link = Some(i);
        self.drawing.editor.project_from = None;
        self.drawing.picked_guides.clear();
    }

    /// The Project tool's bar: Rotate, Undo guide, Finish (each enabled only in the stage it
    /// acts in), and how many guides there are.
    pub(crate) fn project_tool_bar(&mut self, ui: &mut egui::Ui) {
        let stage = self.tool.stage();
        let placing = stage == Some("place");
        let picking = stage == Some("pick");
        if ui
            .add_enabled(placing, egui::Button::new("Rotate 90°"))
            .on_hover_text("Rotate the linked view 90° (R)")
            .clicked()
        {
            self.tool_modal_key(ToolKey::R);
        }
        if ui
            .add_enabled(picking, egui::Button::new("Undo guide"))
            .on_hover_text("Remove the last guide (Backspace)")
            .clicked()
        {
            self.tool_modal_key(ToolKey::Backspace);
        }
        if ui
            .add_enabled(picking, egui::Button::new("Finish"))
            .on_hover_text("Stop adding guides (Enter)")
            .clicked()
        {
            self.tool_input(Input::Finish);
        }
        let n = self.drawing.editor.live_links().count();
        if n > 0 {
            theme::bar_caption(ui, &plural(n, "guide"));
        }
    }

    /// The guide under the pointer, if the select tool is idle and nothing else is: guides
    /// are on a locked layer, so the tool passes over them; they pick below real geometry.
    fn guide_under_pointer(&self) -> Option<usize> {
        let ed = &self.drawing.editor;
        if self.tool.kind() != ToolKind::Select
            || self.tool.is_busy()
            || ed.live_links().next().is_none()
            || self.drawing.hovered_constraint.is_some()
            || ed.hovered_annotation.is_some()
        {
            return None;
        }
        if ed.hovered.is_some_and(|h| ed.guide_link(h).is_none()) {
            return None;
        }
        let p = self.drawing.view.pointer?;
        let id = ed
            .index
            .pick(p.raw, p.tolerance, |id| ed.guide_link(id).is_some())?;
        ed.guide_link(id)
    }

    /// Before the right-click menu and the lighting: a guide under the pointer is hovered,
    /// and a click on it picks it (any other click lets picked guides go).
    pub(crate) fn guide_hover_and_pick(&mut self, response: &egui::Response) {
        let under = self.guide_under_pointer();
        if let Some(i) = under {
            self.drawing.editor.hovered = self
                .drawing
                .editor
                .proof_links()
                .get(i)
                .map(|l| l.guide.line);
        }
        if response.clicked_by(egui::PointerButton::Primary) && self.tool.kind() == ToolKind::Select
        {
            self.drawing.picked_guides.clear();
            if let Some(i) = under {
                self.drawing.picked_guides.insert(i);
            }
        }
        // (Guides whose making was undone aren't picked.)
        let ed = &self.drawing.editor;
        let live: BTreeSet<usize> = ed.live_links().map(|(i, _)| i).collect();
        self.drawing.picked_guides.retain(|i| live.contains(i));
    }

    /// The guide picked for the menu: the one hovered when the menu opens, else the one
    /// picked.
    pub(crate) fn guide_for_menu(&self) -> Option<usize> {
        self.drawing.picked_guides.iter().next().copied()
    }

    /// What lights up with what is hovered or picked: a guide's source, a source's guides.
    pub(crate) fn guide_lighting(&mut self) {
        let ed = &self.drawing.editor;
        if ed.proof_links().is_empty() {
            return;
        }
        let seeds: Vec<EntityId> = ed
            .hovered
            .into_iter()
            .chain(ed.selection.iter().copied())
            .chain(
                self.drawing
                    .picked_guides
                    .iter()
                    .filter_map(|i| ed.proof_links().get(*i).map(|l| l.guide.line)),
            )
            .collect();
        let partners = ed.link_partners(seeds);
        self.drawing.editor.highlight.extend(partners);
    }

    /// Picked guides drawn picked (the select tool can't pick them itself), and guides seen
    /// moving while a drag moves their sources.
    pub(crate) fn guide_items(&self, items: &mut Vec<SketchItem>, dark: bool) {
        let ed = &self.drawing.editor;
        for i in &self.drawing.picked_guides {
            if let Some(l) = ed.proof_links().get(*i)
                && let (Ok(a), Ok(b)) = (ed.doc.point(l.guide.a), ed.doc.point(l.guide.b))
            {
                items.push(
                    SketchItem::new(Shape::Line { a, b })
                        .with_kind(LineKind::Solid)
                        .with_emphasis(Emphasis::Selected),
                );
            }
        }
        // (Where a guide is going: in its own colour, as it will be drawn.)
        let guide = drift_edit::editor::guide_rgb(dark);
        for (a, b) in self.moving_guides().into_values() {
            items.push(SketchItem::new(Shape::Line { a, b }).with_look(
                Some(guide),
                0,
                drift_core::LineType::Continuous,
            ));
        }
    }

    /// While the select tool drags: each guide whose source has moved off it, by link, and
    /// where it goes (design §7: guides are seen moving, targets solve on release).
    fn moving_guides(&self) -> std::collections::BTreeMap<usize, (DVec2, DVec2)> {
        let ed = &self.drawing.editor;
        let mut out = std::collections::BTreeMap::new();
        if self.tool.kind() != ToolKind::Select || !self.tool.is_busy() {
            return out;
        }
        for (i, l) in ed.live_links() {
            let Some(p) = ed.link_source_pos(i) else {
                continue;
            };
            let (a, b) = l.guide_ends(p);
            let (Ok(na), Ok(nb)) = (ed.doc.point(l.guide.a), ed.doc.point(l.guide.b)) else {
                continue;
            };
            if a.distance(na) + b.distance(nb) > 1e-9 {
                out.insert(i, (a, b));
            }
        }
        out
    }

    /// The guides drawn elsewhere while a drag moves their sources: hidden where they are.
    pub(crate) fn guides_hidden_in_drag(&self) -> BTreeSet<EntityId> {
        let ed = &self.drawing.editor;
        self.moving_guides()
            .keys()
            .filter_map(|i| ed.proof_links().get(*i))
            .flat_map(|l| l.guide.ids())
            .collect()
    }

    /// A ring round each lit guide's source (a jamb's point isn't drawn, so lighting its id
    /// alone shows nothing).
    pub(crate) fn paint_guide_sources(&self, painter: &egui::Painter, map: &ScreenMap, dark: bool) {
        let ed = &self.drawing.editor;
        if ed.proof_links().is_empty() {
            return;
        }
        let stroke = egui::Stroke::new(1.5, theme::guide_color(dark));
        let lit_line = |line: EntityId| {
            ed.hovered == Some(line) || ed.highlight.contains(&line) || ed.selection.contains(&line)
        };
        for (i, l) in ed.live_links() {
            let source = ed.link_source_id(i);
            let lit = source.is_some_and(|s| ed.highlight.contains(&s))
                || lit_line(l.guide.line)
                || self.drawing.picked_guides.contains(&i);
            if lit && let Some(p) = ed.link_source_pos(i) {
                painter.circle_stroke(map.to_screen(p), 5.0, stroke);
            }
        }
    }

    /// Remove guide (the menu): its relations go with it; undo brings both back.
    pub(crate) fn remove_picked_guide(&mut self, i: usize, now: f64) {
        if self.drawing.editor.remove_guide(i) {
            self.drawing.picked_guides.remove(&i);
            self.set_status("Removed guide".into(), false, now);
        }
    }

    /// Delete with guides picked (and nothing else): they go, with the relations on them, as
    /// one undo step. False if no guide was picked.
    pub(crate) fn delete_picked_guides(&mut self) -> bool {
        if self.drawing.picked_guides.is_empty() || !self.drawing.editor.selection.is_empty() {
            return false;
        }
        let of: Vec<usize> = self.drawing.picked_guides.iter().copied().collect();
        let n = self.drawing.editor.remove_guides(&of);
        if n > 0 {
            self.drawing.picked_guides.clear();
            let text = if n == 1 {
                "Removed guide".to_owned()
            } else {
                format!("Removed {n} guides")
            };
            self.drawing.editor.out.inform(text);
        }
        true
    }

    /// The Inspector with guides picked: what each is projected from, whether it is broken,
    /// and Zoom to source and Remove guide. False with no guide picked.
    pub(crate) fn guide_inspector(&mut self, ui: &mut egui::Ui) -> bool {
        let picked: Vec<usize> = self.drawing.picked_guides.iter().copied().collect();
        let Some(&first) = picked.first() else {
            return false;
        };
        if !self.drawing.editor.selection.is_empty() {
            return false;
        }
        let ed = &self.drawing.editor;
        let Some(link) = ed.proof_links().get(first) else {
            return false;
        };
        let name = if picked.len() == 1 {
            "Guide".to_owned()
        } else {
            plural(picked.len(), "guide")
        };
        app::panels::title(
            ui,
            Some(ToolKind::Project),
            &name,
            "Projected into a linked view",
        );
        theme::section(ui, "Guide");
        let from = match link.source {
            drift_edit::editor::LinkSource::Point(_) => "Point".to_owned(),
            drift_edit::editor::LinkSource::Jamb { opening, n, .. } => {
                let what = ed
                    .doc
                    .opening(opening)
                    .map_or("Opening", |o| match &o.symbol {
                        drift_core::Symbol::Library { family, .. }
                            if family.starts_with("window") =>
                        {
                            "Window"
                        }
                        drift_core::Symbol::Library { .. } => "Door",
                        drift_core::Symbol::Void => "Opening",
                    });
                format!(
                    "{what} {opening}, {} jamb",
                    if n == 0 { "first" } else { "second" }
                )
            }
            drift_edit::editor::LinkSource::Corner(c) => {
                let what = if c.is_end() { "end" } else { "corner" };
                match ed.corner_wall(&c) {
                    Some(w) => format!("Wall {w}, {what}"),
                    None => format!("Wall {what}"),
                }
            }
        };
        if picked.len() == 1 {
            theme::row(ui, "Projected from", |ui| {
                ui.label(from);
            });
        }
        let broken = picked
            .iter()
            .filter(|i| ed.proof_links().get(**i).is_some_and(|l| l.broken))
            .count();
        let dark = ui.visuals().dark_mode;
        theme::row(ui, "Status", |ui| {
            if broken == 0 {
                ui.label("Following its source");
            } else if picked.len() == 1 {
                ui.colored_label(theme::error_color(dark), "Broken: its source is gone");
            } else {
                ui.colored_label(theme::error_color(dark), format!("{broken} broken"));
            }
        });
        let now = ui.input(|i| i.time);
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    picked.len() == 1 && broken == 0,
                    egui::Button::new("Zoom to source"),
                )
                .on_hover_text("Zoom to the point or jamb this guide is projected from")
                .clicked()
            {
                self.go_to_guide_source(first, now);
            }
            if ui
                .button(if picked.len() == 1 {
                    "Remove guide"
                } else {
                    "Remove guides"
                })
                .on_hover_text("Delete the guide and the relations drawn on it (Delete)")
                .clicked()
            {
                self.delete_picked_guides();
            }
        });
        true
    }

    /// Zoom to source (the menu, the Inspector): the view framed on the guide's source.
    pub(crate) fn go_to_guide_source(&mut self, i: usize, now: f64) {
        let Some(p) = self.drawing.editor.link_source_pos(i) else {
            self.set_status("This guide's source is gone".into(), true, now);
            return;
        };
        let pad = self.grid().major.max(1e-6) * 2.0;
        self.drawing.view.fit_target = Some(drift_core::Bounds {
            min: p - DVec2::splat(pad),
            max: p + DVec2::splat(pad),
        });
    }

    /// The status bar's guide pills: broken guides (a click picks them and frames them), and
    /// a linked drawing held by relations it can't meet (a click picks the first).
    pub(crate) fn guide_pills(&mut self, ui: &mut egui::Ui) {
        let dark = ui.visuals().dark_mode;
        let broken = self.drawing.editor.broken_guides();
        if !broken.is_empty() {
            let text = format!("{} broken", plural(broken.len(), "guide"));
            if app::panels::pill_button(
                ui,
                "broken_guides",
                &text,
                theme::error_color(dark),
                "Guides whose source is gone. Click to pick them.",
            ) {
                let ed = &self.drawing.editor;
                let mut bounds = drift_core::Bounds::EMPTY;
                for i in &broken {
                    if let Some(l) = ed.proof_links().get(*i) {
                        for id in [l.guide.a, l.guide.b] {
                            if let Ok(p) = ed.doc.point(id) {
                                bounds.include(p);
                            }
                        }
                    }
                }
                self.drawing.picked_guides = broken.into_iter().collect();
                if !bounds.is_empty() {
                    self.drawing.view.fit_target = Some(bounds);
                }
            }
        }
        let unmet = self.drawing.editor.links_unmet().to_vec();
        if !unmet.is_empty() {
            let text = format!("Linked view held · {}", plural(unmet.len(), "relation"));
            if app::panels::pill_button(
                ui,
                "links_unmet",
                &text,
                theme::error_color(dark),
                "A linked view can't follow its guides. Click to pick the first relation in the way.",
            ) {
                self.drawing.selected_constraint = unmet.first().copied();
            }
        }
    }
}

/// `n` and a noun, plural when it isn't one: "1 guide", "3 guides".
fn plural(n: usize, noun: &str) -> String {
    if n == 1 {
        format!("1 {noun}")
    } else {
        format!("{n} {noun}s")
    }
}
