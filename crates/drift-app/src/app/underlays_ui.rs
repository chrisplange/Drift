//! Underlays in the UI: what an underlay import reports, and the Underlays section of the
//! Layers panel. Files come in through the import dialog (`import_ui`).

use drift_core::{UnderlayId, underlays::MM_PER_POINT};

use crate::icons::Glyph;
use crate::*;

fn is_pdf(source: &str) -> bool {
    source.contains(", page")
}

/// What takes the place of a CAD drawing's underlay, and of a page's.
pub(crate) const CAD_FILE: FileType = FileType {
    name: "DWG or DXF drawing",
    extensions: &crate::app::import_ui::CAD,
};
pub(crate) const PAGE_FILE: FileType = FileType {
    name: "PDF, SVG or Illustrator drawing",
    extensions: &crate::app::import_ui::PAGES,
};

/// What Insert picture… takes.
pub(crate) const PICTURE_FILE: FileType = FileType {
    name: "PNG or JPEG picture",
    extensions: &["png", "jpg", "jpeg"],
};

/// Whether an underlay is a picture alone (placed with Insert picture…, or an import's
/// pictures): it has a width to set, and nothing to calibrate against but itself.
fn is_picture(u: &drift_core::Underlay) -> bool {
    !u.images.is_empty() && u.prims.is_empty() && u.glyphs.is_empty()
}

impl DriftApp {
    /// Insert picture…: choose a PNG or JPEG file to place.
    pub(crate) fn pick_picture(&mut self) {
        if self.model_tool_refused_on_sheet(ToolKind::PlacePicture) {
            return;
        }
        self.pick_file(crate::app::document::Picking::Picture);
    }

    /// A picture file was chosen or dropped: read it and take the tool that places it.
    pub(crate) fn begin_picture(&mut self, name: &str, contents: &[u8]) -> Result<String, String> {
        let picture = drift_io::picture::read_picture(contents)?;
        if self.model_tool_refused_on_sheet(ToolKind::PlacePicture) {
            return Err("pictures are placed in the model: leave the sheet first".into());
        }
        let (w, h) = picture.upright_pixels();
        let size = picture.true_width().map(|mm| {
            let units = self.drawing.editor.doc.units();
            format!(
                ", {} wide as the file says (Enter after the first click)",
                units.format_readout(mm)
            )
        });
        self.set_tool(ToolKind::PlacePicture);
        self.tool = Box::new(drift_edit::tools::PictureTool::new(name, picture));
        Ok(format!(
            "{name} ({w} × {h} pixels{}): click where a corner of it goes",
            size.unwrap_or_default()
        ))
    }

    /// Replace file…: pick a newer version of the file underlay `id` is from.
    pub(crate) fn pick_underlay_file(&mut self, id: UnderlayId, cad: bool) {
        let of = self.drawing.id;
        self.pick_file(crate::app::document::Picking::Underlay { of, id, cad });
    }

    /// Put the file picked for underlay `id` in its place, and say what came.
    pub(crate) fn replace_underlay_file(
        &mut self,
        id: UnderlayId,
        name: &str,
        contents: &[u8],
    ) -> Result<String, String> {
        let was = self.drawing.editor.doc.underlay(id);
        let was = was.map(|u| u.source.clone()).unwrap_or_default();
        let editor = &mut self.drawing.editor;
        let report =
            crate::app::import_ui::reading(|| editor.replace_underlay(id, name, contents))?;
        let page = report
            .page
            .filter(|(_, n)| *n > 1)
            .map_or(String::new(), |(p, n)| format!(" (page {p} of {n})"));
        let mut said = format!(
            "Replaced {was} with {name}{page}, in the same place: {} curves",
            report.curves
        );
        if !report.skipped.is_empty() {
            said.push_str(&format!("; skipped {}", report.skipped));
        }
        for what in &report.assumed {
            said.push_str(&format!("; {what}"));
        }
        Ok(said)
    }

    pub(crate) fn underlay_imported(
        &mut self,
        name: &str,
        result: Result<drift_edit::underlays::UnderlayReport, String>,
        now: f64,
    ) {
        match result {
            Ok(report) => {
                self.abort_operation();
                let page = report
                    .page
                    .filter(|(_, n)| *n > 1)
                    .map_or(String::new(), |(p, n)| format!(" (page {p} of {n})"));
                let mut msg = format!(
                    "Underlay from {name}{page}: {} curves. Calibrate it in the Layers panel",
                    report.curves
                );
                if !report.skipped.is_empty() {
                    msg.push_str(&format!("; skipped {}", report.skipped));
                }
                self.set_status(msg, false, now);
                self.open_panel(crate::dock::Panel::Layers);
                self.drawing.view.fit_target = Some(self.fit_bounds());
            }
            Err(e) => self.set_status(format!("Could not import {name}: {e}"), true, now),
        }
    }

    /// The Underlays section of the Layers tab.
    pub(crate) fn underlays_section(&mut self, ui: &mut egui::Ui) {
        let underlays: Vec<(UnderlayId, drift_core::Underlay)> = self
            .drawing
            .editor
            .doc
            .underlays()
            .map(|(id, u)| (id, u.clone()))
            .collect();
        ui.add_space(8.0);
        theme::section(ui, &format!("Underlays · {}", underlays.len()));
        // What an underlay is lives on the Import button's tooltip, not as text in the panel.
        let dark = ui.visuals().dark_mode;
        let accent = theme::accent(dark);
        for (id, u) in underlays {
            let picked = self.drawing.editor.selected_underlay == Some(id);
            let mut edited = u.clone();
            let frame = egui::Frame::new()
                .inner_margin(egui::Margin::symmetric(6, 4))
                .corner_radius(6.0)
                .stroke(if picked {
                    egui::Stroke::new(1.0, accent)
                } else {
                    egui::Stroke::NONE
                });
            frame.show(ui, |ui| {
                // The switches from the right first, then the name in the room they leave, so a
                // long name ends in "…" before them instead of running under them (#531).
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    egui::RichText::new("×")
                                        .size(16.0)
                                        .color(ui.visuals().weak_text_color()),
                                )
                                .frame(false),
                            )
                            .on_hover_text("Delete underlay")
                            .clicked()
                        {
                            self.drawing.editor.remove_underlay(id);
                        }
                        let lock_glyph = if edited.locked {
                            Glyph::Lock
                        } else {
                            Glyph::Unlock
                        };
                        crate::layers_ui::icon_toggle(
                            ui,
                            &mut edited.locked,
                            lock_glyph,
                            false,
                            "Locked: can't be moved, scaled or calibrated",
                        );
                        crate::layers_ui::icon_toggle(
                            ui,
                            &mut edited.snap,
                            Glyph::Snap,
                            true,
                            "Snap to its end points, midpoints, centers and curves",
                        );
                        crate::layers_ui::icon_toggle(
                            ui,
                            &mut edited.visible,
                            Glyph::Eye,
                            true,
                            "Show or hide",
                        );
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            let name = egui::RichText::new(&u.name);
                            let name = if picked {
                                name.family(theme::bold())
                            } else {
                                name
                            };
                            if ui
                                .add(
                                    egui::Label::new(name)
                                        .sense(egui::Sense::click())
                                        .truncate()
                                        .show_tooltip_when_elided(false),
                                )
                                .on_hover_text(format!("{}\n{}", u.name, u.source))
                                .clicked()
                            {
                                self.drawing.editor.selected_underlay =
                                    if picked { None } else { Some(id) };
                            }
                        });
                    });
                });
                if picked {
                    self.underlay_details(ui, id, &u, &mut edited);
                }
            });
            if edited != u {
                self.drawing
                    .editor
                    .update_underlay(id, "Edit underlay", |x| *x = edited);
            }
        }
        ui.add_space(6.0);
        if ui
            .button("Import…")
            .on_hover_text(
                "Place a DWG, DXF, SVG, PDF or Illustrator drawing under the sketch to trace \
                 over: snap to it, calibrate its scale, and draw on top",
            )
            .clicked()
        {
            self.pick_import_file(true);
        }
    }

    /// A picture picked on the canvas, in the Inspector: its placement, look and actions, as
    /// its row in the Layers panel has them.
    pub(crate) fn picture_inspector(&mut self, ui: &mut egui::Ui, id: UnderlayId) {
        let Some(u) = self.drawing.editor.doc.underlay(id).cloned() else {
            return;
        };
        let mut edited = u.clone();
        // Pinned or not, first: it is what decides whether the rest can change.
        theme::row(ui, "Pinned", |ui| {
            theme::checkbox(ui, &mut edited.locked, "").on_hover_text(
                "Pinned, a picture stays where it is: a click still picks it, but it can't be \
                 moved, turned, scaled, cropped or deleted, and a drag over it starts a \
                 selection box (Pin, PN; Unpin, UP)",
            );
        });
        self.underlay_details(ui, id, &u, &mut edited);
        if edited != u {
            self.drawing
                .editor
                .update_underlay(id, "Edit picture", |x| *x = edited);
        }
        if !self.drawing.view.sheet_preview {
            self.trace_section(ui, id);
        }
    }

    /// Placement, scale and actions for the picked underlay.
    fn underlay_details(
        &mut self,
        ui: &mut egui::Ui,
        id: UnderlayId,
        u: &drift_core::Underlay,
        edited: &mut drift_core::Underlay,
    ) {
        let units = self.drawing.editor.doc.units();
        let dark = ui.visuals().dark_mode;
        // A file name often has no spaces to wrap at: it ends in "…", whole in its tooltip
        // (the label's own, when it is cut short).
        ui.add(egui::Label::new(egui::RichText::new(&u.source).small().weak()).truncate());
        ui.add_space(2.0);
        // Opacity: live while dragging, one undo step.
        theme::row(ui, "Opacity", |ui| {
            let mut percent = u.opacity * 100.0;
            let r = theme::value_slider(ui, &mut percent, 5.0..=100.0, "%", false);
            if r.changed() {
                let continuing = r.dragged() && !r.drag_started();
                self.drawing
                    .editor
                    .adjust_underlay(id, continuing, |x| x.opacity = percent / 100.0);
                edited.opacity = percent / 100.0;
            }
        });
        // (A picture alone has its own colours, no 1 : n and no curves to convert.)
        let picture = is_picture(u);
        (!picture).then(|| {
            theme::row(ui, "Color", |ui| {
                if let Some(c) = crate::layers_ui::color_choice(
                    ui,
                    "Underlay color",
                    u.color,
                    "Gray",
                    Some(crate::colour::Follows::Colour(drift_core::Rgb(
                        drift_edit::underlays::default_color(dark),
                    ))),
                    dark,
                ) {
                    edited.color = c;
                }
            })
        });
        // Where its pictures stack: beneath the drawing, or on a layer among its fills (an
        // import's pictures go over the fills that came in with them).
        if !u.images.is_empty() {
            let layers: Vec<(drift_core::LayerId, String)> = self
                .drawing
                .editor
                .doc
                .layers()
                .map(|(id, l)| (id, l.name.clone()))
                .collect();
            let name = |l: Option<drift_core::LayerId>| match l {
                Some(l) => layers
                    .iter()
                    .find(|(id, _)| *id == l)
                    .map_or("Beneath the drawing".to_owned(), |(_, n)| format!("On {n}")),
                None => "Beneath the drawing".to_owned(),
            };
            theme::row(ui, "Pictures", |ui| {
                egui::ComboBox::from_id_salt(("underlay_pictures", id.0))
                    .icon(crate::theme::combo_icon)
                    .width(ui.available_width())
                    .truncate()
                    .selected_text(name(u.layer))
                    .show_ui(ui, |ui| {
                        for l in std::iter::once(None).chain(layers.iter().map(|(id, _)| Some(*id)))
                        {
                            if ui.selectable_label(u.layer == l, name(l)).clicked() {
                                edited.layer = l;
                            }
                        }
                    })
                    .response
                    .on_hover_text(format!(
                        "{}\nBeneath the drawing, or on a layer: over its fills, under its lines",
                        name(u.layer)
                    ));
            });
            if u.layer.is_some() {
                theme::row(ui, "Order", |ui| {
                    // (With a sheet shown Arrange is for what is on it.)
                    let model = !self.drawing.view.sheet_preview;
                    ui.add_enabled_ui(model, |ui| self.arrange_icons(ui));
                });
            }
        }
        ui.add_enabled_ui(!u.locked, |ui| {
            // 1 : n, as the import dialog has it: a PDF's curves are in points, the others' in
            // millimetres on their paper.
            let per = if is_pdf(&u.source) { MM_PER_POINT } else { 1.0 };
            let n = u.scale / per;
            let imperial = self.imperial();
            (!picture).then(|| {
                theme::row(ui, "Scale", |ui| {
                    let mut shown = n;
                    if crate::app::scale_menu::scale_menu(
                        ui,
                        ("underlay_scale", id.0),
                        &mut shown,
                        imperial,
                        130.0,
                    ) {
                        edited.scale = shown * per;
                    }
                })
            });
            let unit = units.length.mm_per_unit();
            // A picture's width (what its crop leaves of it), scaling it about its origin.
            let wide = u.local_bounds();
            if is_picture(u) && !wide.is_empty() && wide.max.x > wide.min.x {
                let local = wide.max.x - wide.min.x;
                theme::row(ui, "Width", |ui| {
                    let mut shown = local * u.scale / unit;
                    if theme::drag(
                        ui,
                        egui::DragValue::new(&mut shown)
                            .speed(1.0)
                            .max_decimals(4)
                            .range(1e-6..=f64::MAX)
                            .suffix(format!(" {}", units.length.symbol())),
                    )
                    .changed()
                        && shown > 0.0
                    {
                        edited.scale = shown * unit / local;
                    }
                });
            }
            // X and Y each on a row, as a block copy's are: the fields fill the value column.
            for (axis, value) in [("X", u.at.x), ("Y", u.at.y)] {
                theme::row(ui, axis, |ui| {
                    let mut shown = value / unit;
                    if theme::drag(
                        ui,
                        egui::DragValue::new(&mut shown)
                            .speed(1.0)
                            .max_decimals(4)
                            .suffix(format!(" {}", units.length.symbol())),
                    )
                    .changed()
                    {
                        if axis == "X" {
                            edited.at.x = shown * unit;
                        } else {
                            edited.at.y = shown * unit;
                        }
                    }
                });
            }
            // The angle, and a quarter turn either way beside it (#531).
            let mut quarter = None;
            theme::row(ui, "Angle", |ui| {
                let size = ui.spacing().interact_size.y;
                let gap = ui.spacing().item_spacing.x;
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    for (turn, glyph, tip) in [
                        (-90.0, Glyph::TurnCw, "Turn 90° clockwise"),
                        (90.0, Glyph::TurnCcw, "Turn 90° anticlockwise"),
                    ] {
                        if crate::icons::button(ui, size, false, tip, |p, r, c| {
                            crate::icons::glyph(p, r, glyph, c)
                        })
                        .on_hover_text(tip)
                        .clicked()
                        {
                            quarter = Some(turn);
                        }
                    }
                    ui.add_space(gap);
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        let mut a = u.angle;
                        if theme::drag(ui, egui::DragValue::new(&mut a).suffix("°").speed(0.5))
                            .changed()
                        {
                            edited.angle = a.rem_euclid(360.0);
                        }
                    });
                });
            });
            if let Some(turn) = quarter {
                // Turn about the underlay's middle, so it stays in view.
                let q = (u.angle + turn).rem_euclid(360.0);
                let middle = u.bounds().center();
                let mut turned = u.clone();
                turned.angle = q;
                turned.at += middle - turned.to_world(u.to_local(middle));
                *edited = drift_core::Underlay {
                    angle: q,
                    at: turned.at,
                    ..edited.clone()
                };
            }
        });
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(!u.locked, |ui| {
                if ui
                    .button("Calibrate…")
                    .on_hover_text(
                        "Click two points on the underlay, then type the real distance between \
                         them",
                    )
                    .clicked()
                    && !self.model_tool_refused_on_sheet(ToolKind::Calibrate)
                {
                    self.drawing.editor.selected_underlay = Some(id);
                    self.set_tool(ToolKind::Calibrate);
                }
                if ui
                    .button("Move…")
                    .on_hover_text("Click a point on the underlay, then where it goes")
                    .clicked()
                    && !self.model_tool_refused_on_sheet(ToolKind::MoveUnderlay)
                {
                    self.drawing.editor.selected_underlay = Some(id);
                    self.set_tool(ToolKind::MoveUnderlay);
                }
            });
            if !u.images.is_empty() {
                ui.add_enabled_ui(!u.locked, |ui| {
                    if ui
                        .button("Crop…")
                        .on_hover_text(
                            "Click two opposite corners of the part of the picture to keep; \
                             the rest is hidden, not thrown away",
                        )
                        .clicked()
                        && !self.model_tool_refused_on_sheet(ToolKind::CropPicture)
                    {
                        self.drawing.editor.selected_underlay = Some(id);
                        self.set_tool(ToolKind::CropPicture);
                    }
                    if u.crop.is_some()
                        && ui
                            .button("Show all")
                            .on_hover_text("Remove the crop: the whole picture shows again")
                            .clicked()
                    {
                        edited.crop = None;
                    }
                });
            }
            if let Some(cad) = drift_edit::underlays::replaceable_by_cad(u)
                && ui
                    .button("Replace file…")
                    .on_hover_text(
                        "Put a newer version of the file in its place: where it is, its scale \
                         and turn, its page and how it looks stay as they are",
                    )
                    .clicked()
            {
                self.pick_underlay_file(id, cad);
            }
            if ui.button("Zoom to").clicked() {
                let b = u.bounds();
                if !b.is_empty() {
                    self.ease_zoom();
                    self.drawing.view.fit_target = Some(b);
                }
            }
            if !picture
                && ui
                    .button("Convert to geometry")
                    .on_hover_text(
                        "Replace the underlay with lines, arcs and circles you can edit (on the \
                     current layer)",
                    )
                    .clicked()
            {
                let n = self.drawing.editor.convert_underlay(id);
                let now = ui.input(|i| i.time);
                let said = if n == 0 {
                    "The underlay has no curves to convert".to_owned()
                } else {
                    format!("Converted the underlay into {n} curves")
                };
                self.set_status(said, false, now);
            }
        });
    }
}
