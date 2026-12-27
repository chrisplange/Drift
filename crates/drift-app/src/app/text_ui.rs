//! The inspector for sketch text.

use crate::app::inspector::{Delete, Foot, Skeleton};
use drift_core::{SketchText, TextAlign, TextFont};

use crate::*;

/// Text with capitals shorter than this on screen (in points) is typed in a field under it:
/// a caret in it would be too small to see or to aim at.
const LIVE_MIN_POINTS: f64 = 6.0;

/// A sketch text as the paragraph it is set as.
fn paragraph(t: &SketchText) -> drift_draft::outline::StyledParagraph<'_> {
    drift_draft::outline::sketch_paragraph(t)
}

/// The width of a line of a text, in its font and weight.
fn line_width(t: &SketchText, line: &str) -> f64 {
    drift_draft::outline::styled_line_width(line.trim_end(), &t.font, t.bold, t.height)
}

/// A text aligned to another side, staying where it is: its anchor moves to the new side
/// of the first line (or of its wrap width).
fn realigned(t: &SketchText, align: TextAlign) -> SketchText {
    let width =
        drift_draft::outline::styled_paragraph_lines(&t.text, &t.font, t.bold, t.height, t.wrap)
            .first()
            .map_or(0.0, |line| line_width(t, line));
    let span = t.wrap.unwrap_or(width);
    let along = DVec2::from_angle(t.angle.to_radians());
    SketchText {
        at: t.at + along * span * (align.factor() - t.align.factor()),
        align,
        ..t.clone()
    }
}

/// What one field of the Inspector does to each picked thing.
pub(crate) type Change<T> = Box<dyn Fn(&mut T)>;

/// The one value all of `values` share, or `None` when they differ (or there are none).
pub(crate) fn shared<T: PartialEq + Clone>(mut values: impl Iterator<Item = T>) -> Option<T> {
    let first = values.next()?;
    values.all(|v| v == first).then_some(first)
}

/// The field a text on the canvas is typed through.
fn text_field(words: &mut String, id: egui::Id) -> egui::TextEdit<'_> {
    egui::TextEdit::multiline(words)
        .id(id)
        .char_limit(drift_edit::texts::MAX_TEXT_CHARS)
        .desired_rows(1)
        // (Return adds a line; Esc or a click elsewhere finishes.)
        .desired_width(260.0)
}

/// What was chosen from a font menu.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum FontPick {
    /// The standard look (only where the menu offers it).
    Standard,
    BuiltIn(TextFont),
    /// A family kept in the drawing or installed on this computer.
    Family(String),
    /// "Add a font file…".
    AddFile,
}

/// What a font menu is for, and the font it has now.
#[derive(Clone, Copy)]
pub(crate) enum FontsFor<'a> {
    /// The drawing's own font, or the standard look.
    Drawing,
    /// Texts, `None` where they differ.
    Text(Option<&'a TextFont>),
    /// Notes: a font of their own, or the drawing's (`Some(None)`); `None` where they differ.
    Notes(Option<Option<&'a TextFont>>),
}

impl DriftApp {
    /// A font menu: the built-in fonts (or, for the drawing's font, the standard look), the
    /// families kept in this drawing, the computer's families with a field to find one, and
    /// a way to add a font file. `of` says what is chosen now.
    pub(crate) fn font_menu(
        &mut self,
        ui: &mut egui::Ui,
        id: impl std::hash::Hash + std::fmt::Debug,
        shown: &str,
        of: FontsFor<'_>,
    ) -> Option<FontPick> {
        let mut picked = None;
        let own: Vec<String> = self
            .drawing
            .editor
            .doc
            .fonts()
            .embedded
            .keys()
            .cloned()
            .collect();
        let drawing = self.drawing.editor.doc.fonts().drawing.clone();
        // Sketch text chooses among the built-in fonts; the drawing's font, the standard look.
        let (standard, current) = match of {
            FontsFor::Drawing => (
                Some(("Standard (Liberation Sans)", drawing.is_none())),
                drawing.clone().map(TextFont::System),
            ),
            FontsFor::Text(font) => (None, font.cloned()),
            FontsFor::Notes(font) => (
                Some(("Drawing font", font == Some(None))),
                font.flatten().cloned(),
            ),
        };
        let is = |family: &str| matches!(&current, Some(TextFont::System(f)) if f == family);
        egui::ComboBox::from_id_salt(id)
            .icon(crate::theme::combo_icon)
            .selected_text(shown)
            .width(ui.available_width())
            .height(380.0)
            // Clicking into "Find a font" mustn't close it; a pick does.
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show_ui(ui, |ui| {
                ui.set_min_width(220.0);
                if let Some((label, on)) = standard
                    && ui.selectable_label(on, label).clicked()
                {
                    picked = Some(FontPick::Standard);
                }
                if !matches!(of, FontsFor::Drawing) {
                    for f in TextFont::BUILT_IN {
                        if ui
                            .selectable_label(current.as_ref() == Some(&f), f.label())
                            .clicked()
                        {
                            picked = Some(FontPick::BuiltIn(f));
                        }
                    }
                }
                if !own.is_empty() {
                    ui.separator();
                    ui.label(egui::RichText::new("In this drawing").small().weak());
                    for family in &own {
                        if ui.selectable_label(is(family), family).clicked() {
                            picked = Some(FontPick::Family(family.clone()));
                        }
                    }
                }
                ui.separator();
                if ui
                    .button("Add a font file…")
                    .on_hover_text(
                        "Keep a .ttf or .otf font in this drawing. It then works on any \
                         computer, and in the browser",
                    )
                    .clicked()
                {
                    picked = Some(FontPick::AddFile);
                }
                // One field finds among the fonts that come with Drift and the computer's.
                ui.separator();
                crate::theme::field(
                    ui,
                    egui::TextEdit::singleline(&mut self.font_filter)
                        .hint_text("Find a font…")
                        .desired_width(f32::INFINITY),
                );
                let wanted = self.font_filter.trim().to_lowercase();
                let found = |f: &str| wanted.is_empty() || f.to_lowercase().contains(&wanted);
                // The fonts that come with Drift: the same on every computer and in the
                // browser.
                let bundled: Vec<&str> = drift_platform::fonts::bundled_families()
                    .into_iter()
                    .filter(|f| found(f) && !own.iter().any(|o| o == f))
                    .collect();
                if !bundled.is_empty() {
                    ui.label(egui::RichText::new("With Drift").small().weak());
                    for family in bundled {
                        if ui.selectable_label(is(family), family).clicked() {
                            picked = Some(FontPick::Family(family.to_owned()));
                        }
                    }
                }
                // The computer's fonts, found the first time a font menu is opened.
                let families = self
                    .font_families
                    .get_or_insert_with(drift_platform::fonts::families);
                if !families.is_empty() {
                    ui.label(egui::RichText::new("On this computer").small().weak());
                    for family in families
                        .iter()
                        .filter(|f| found(f))
                        .filter(|f| !own.contains(f) && !drift_platform::fonts::is_bundled(f))
                    {
                        if ui.selectable_label(is(family), family).clicked() {
                            picked = Some(FontPick::Family(family.clone()));
                        }
                    }
                }
                if picked.is_some() {
                    ui.close();
                }
            });
        picked
    }

    /// The drawing's own font, in the Drafting section: what dimensions, notes, view titles
    /// and title blocks are set in.
    pub(crate) fn drawing_font_row(&mut self, ui: &mut egui::Ui) {
        let drawing = self.drawing.editor.doc.fonts().drawing.clone();
        let shown = drawing
            .clone()
            .unwrap_or_else(|| "Standard (Liberation Sans)".to_owned());
        let mut picked = None;
        theme::row(ui, "Font", |ui| {
            picked = self.font_menu(ui, "drawing_font", &shown, FontsFor::Drawing);
        });
        let now = ui.input(|i| i.time);
        match picked {
            Some(FontPick::Standard) if drawing.is_some() => {
                self.drawing.editor.set_drawing_font(None);
            }
            Some(FontPick::Family(family)) if drawing.as_deref() != Some(family.as_str()) => {
                if let Some(note) = self.drawing.editor.set_drawing_font(Some(family)) {
                    self.set_status(note, false, now);
                }
            }
            Some(FontPick::AddFile) => self.pick_file(crate::app::document::Picking::Font),
            _ => {}
        }
        if let Some(family) = self.drawing.editor.drawing_font_missing() {
            ui.label(
                egui::RichText::new(format!(
                    "{family} isn't in this drawing or on this computer: the standard font is \
                     shown. The drawing keeps the name, and uses it where it is found."
                ))
                .small()
                .color(crate::theme::amber(ui.visuals().dark_mode)),
            );
        } else if let Some(family) = &drawing {
            let kept = self
                .drawing
                .editor
                .doc
                .fonts()
                .embedded
                .contains_key(family);
            ui.label(
                egui::RichText::new(if kept {
                    "Dimensions, notes and sheets are set in it. It is kept in the drawing and \
                     embedded in PDFs."
                } else {
                    "Dimensions, notes and sheets are set in it. It is used from this computer \
                     only (it can't be kept in the drawing); PDFs draw its text as outlines."
                })
                .small()
                .weak(),
            );
        }
    }

    /// Every way a drawing's fonts add to its file, for the Drafting section.
    pub(crate) fn kept_fonts_note(&self, ui: &mut egui::Ui) {
        let fonts = self.drawing.editor.doc.fonts();
        let used = self.drawing.editor.doc.fonts_in_use();
        let kept: usize = fonts
            .embedded
            .iter()
            .filter(|(family, _)| used.contains(*family))
            .map(|(_, f)| f.regular.data.len() + f.bold.as_ref().map_or(0, |b| b.data.len()))
            .sum();
        if kept > 0 {
            ui.label(
                egui::RichText::new(format!(
                    "Fonts in use add {:.1} MB to the file. One that nothing is set in any \
                     more is dropped when the drawing is saved.",
                    kept as f64 * 4.0 / 3.0 / (1024.0 * 1024.0)
                ))
                .small()
                .weak(),
            );
        }
    }

    /// Whether a text is typed straight into on the canvas (large enough on screen to see
    /// a caret in), or in a field under it.
    fn text_is_live(&self, t: &SketchText) -> bool {
        t.height * self.drawing.view.camera.scale >= LIVE_MIN_POINTS
    }

    /// Stop typing into the text on the canvas, keeping it: spaces and empty lines left at
    /// its end go (in the typing's step).
    pub(crate) fn finish_text(&mut self) {
        if let Some(id) = self.drawing.editor.editing_text
            && self.drawing.text_typing == Some(id)
            && let Some(t) = self.drawing.editor.doc.text(id)
        {
            let kept = t.text.trim_end().to_owned();
            if kept != t.text && !kept.is_empty() {
                self.drawing.editor.type_text(id, &kept, true);
            }
        }
        self.drawing.editor.editing_text = None;
        self.drawing.editor.text_caret_at = None;
        self.drawing.text_typing = None;
        self.drawing.text_focused = None;
        self.drawing.text_cursor = None;
        self.drawing.text_set_cursor = None;
        self.drawing.text_grip = false;
        self.drawing.text_touched = false;
    }

    /// The pointer in the text being typed: a press puts the caret there (Shift: selects up
    /// to there), a drag selects, a double click selects a word and a triple click a line. A press anywhere else on the canvas finishes the typing. True when the
    /// pointer was used here.
    pub(crate) fn text_pointer(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        map: &ScreenMap,
    ) -> bool {
        let Some(id) = self.drawing.editor.editing_text else {
            self.drawing.text_grip = false;
            return false;
        };
        let Some(t) = self.drawing.editor.doc.text(id).cloned() else {
            return false;
        };
        let (pressed, down, at, shift) = ui.input(|i| {
            (
                i.pointer.primary_pressed(),
                i.pointer.primary_down(),
                i.pointer.interact_pos(),
                i.modifiers.shift,
            )
        });
        let para = paragraph(&t);
        let from = self.drawing.text_cursor.map(|c| c.1);
        if pressed && response.is_pointer_button_down_on() {
            let inside = self.text_is_live(&t)
                && at.is_some_and(|at| self.in_text(id, map.to_world(at), map));
            let Some(at) = at.filter(|_| inside) else {
                self.finish_text();
                return false;
            };
            let to = para.index_at(map.to_world(at));
            self.drawing.text_set_cursor = Some((to, from.filter(|_| shift).unwrap_or(to)));
            self.drawing.text_grip = true;
            self.drawing.text_touched = true;
            return true;
        }
        if !self.drawing.text_grip {
            return false;
        }
        self.drawing.text_touched = true;
        if down {
            if let Some(at) = at {
                let to = para.index_at(map.to_world(at));
                self.drawing.text_set_cursor = Some((to, from.unwrap_or(to)));
            }
        } else {
            self.drawing.text_grip = false;
            let caret = self.drawing.text_cursor.map_or(0, |c| c.0);
            if response.triple_clicked() {
                let (start, end) = crate::app::note_ui::paragraph_range(&t.text, caret);
                self.drawing.text_set_cursor = Some((end, start));
            } else if response.double_clicked() {
                let (start, end) = drift_draft::outline::word_range(&t.text, caret);
                self.drawing.text_set_cursor = Some((end, start));
            }
        }
        true
    }

    /// Whether `p` is on the text being typed, with room to spare around it.
    fn in_text(&self, id: drift_core::TextId, p: DVec2, map: &ScreenMap) -> bool {
        let Some(bounds) = self.drawing.editor.text_outline(id).map(|o| o.bounds) else {
            return false;
        };
        let pad = 10.0 / map.camera.scale;
        p.x >= bounds.min.x - pad
            && p.x <= bounds.max.x + pad
            && p.y >= bounds.min.y - pad
            && p.y <= bounds.max.y + pad
    }

    /// Typing a text in place. The keyboard goes to a text field, for all a field knows
    /// (the clipboard, composed characters, the platform's keys): out of sight when the
    /// text is large enough to show a caret and a selection of its own on the canvas, and
    /// under the text when it is too small for that. Return adds a line; Esc or a click
    /// elsewhere finishes, keeping the text.
    pub(crate) fn text_editor(&mut self, ui: &mut egui::Ui, map: &ScreenMap, on: &egui::Painter) {
        let Some(id) = self.drawing.editor.editing_text else {
            self.drawing.text_focused = None;
            self.drawing.text_cursor = None;
            return;
        };
        let Some(t) = self.drawing.editor.doc.text(id).cloned() else {
            self.finish_text();
            return;
        };
        let ctx = ui.ctx().clone();
        let now = ctx.input(|i| i.time);
        let live = self.text_is_live(&t);
        let field = egui::Id::new("text_edit_field");
        let starting = self.drawing.text_focused != Some(id);
        let count = t.text.chars().count();
        let para = paragraph(&t);

        // Where the typing starts: at the click that began it, or at the end.
        if let Some(p) = self.drawing.editor.text_caret_at.take() {
            let at = if live { para.index_at(p) } else { count };
            self.drawing.text_set_cursor = Some((at, at));
        } else if starting && self.drawing.text_set_cursor.is_none() {
            self.drawing.text_set_cursor = Some((count, count));
        }
        // Ctrl+B and Ctrl+I set the whole text bold or italic, as a step of its own (typing
        // after it is another).
        if !starting && ctx.memory(|m| m.has_focus(field)) {
            let bold = ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::B));
            let italic = ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::I));
            if bold || italic {
                self.drawing.editor.update_text(id, |x| {
                    x.bold ^= bold;
                    x.italic ^= italic;
                });
                self.drawing.text_typing = None;
                self.drawing.text_blink = now;
            }
        }
        let Some(t) = self.drawing.editor.doc.text(id).cloned() else {
            return;
        };
        let para = paragraph(&t);
        // Up, Down, Home and End go by the lines as they are set on the canvas, which the
        // field knows nothing of.
        if live
            && !starting
            && ctx.memory(|m| m.has_focus(field))
            && let Some((caret, from)) = self.drawing.text_cursor
        {
            for key in [
                egui::Key::ArrowUp,
                egui::Key::ArrowDown,
                egui::Key::Home,
                egui::Key::End,
            ] {
                let pressed = ctx.input_mut(|i| {
                    if i.consume_key(egui::Modifiers::SHIFT, key) {
                        Some(true)
                    } else {
                        i.consume_key(egui::Modifiers::NONE, key).then_some(false)
                    }
                });
                if let Some(extend) = pressed {
                    let to = match key {
                        egui::Key::ArrowUp => para.line_step(caret, -1),
                        egui::Key::ArrowDown => para.line_step(caret, 1),
                        egui::Key::Home => para.line_ends(caret).0,
                        _ => para.line_ends(caret).1,
                    };
                    self.drawing.text_set_cursor = Some((to, if extend { from } else { to }));
                }
            }
        }
        if let Some((caret, from)) = self.drawing.text_set_cursor.take() {
            let mut state = egui::TextEdit::load_state(&ctx, field).unwrap_or_default();
            state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::two(
                    egui::text::CCursor::new(from.min(count)),
                    egui::text::CCursor::new(caret.min(count)),
                )));
            state.store(&ctx, field);
            self.drawing.text_blink = now;
        }

        let mut words = t.text.clone();
        let response = if live {
            // Out of sight, by the caret (where a window for composing characters opens).
            let caret = self.drawing.text_cursor.map_or(count, |c| c.0);
            let at = map.to_screen(para.caret(caret)[0]);
            let mut hidden = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(egui::Rect::from_min_size(at, egui::vec2(260.0, 20.0))),
            );
            hidden.set_clip_rect(egui::Rect::from_min_size(
                at - egui::vec2(16.0, 16.0),
                egui::Vec2::ZERO,
            ));
            hidden.add(text_field(&mut words, field))
        } else {
            // Under the text's lowest line, so the field doesn't cover what is being typed.
            // (As it lies on the screen, in a view that is turned too.)
            let around = self.drawing.editor.text_outline(id).map(|o| o.bounds);
            let from = map.to_screen(t.at);
            let at = around.map_or(from, |b| {
                let r = egui::Rect::from_two_pos(map.to_screen(b.min), map.to_screen(b.max));
                let level = map.camera.turn == drift_core::QuarterTurn::None;
                let left = if level { from.x } else { r.left() };
                egui::pos2(left, r.bottom().max(from.y))
            });
            let style = ctx.style_of(ctx.theme());
            egui::Area::new(egui::Id::new("text_edit"))
                .fixed_pos(at + egui::vec2(-6.0, 8.0))
                .order(egui::Order::Foreground)
                .show(&ctx, |ui| {
                    egui::Frame::popup(&style)
                        .inner_margin(egui::Margin::same(4))
                        .show(ui, |ui| {
                            let rows =
                                words.lines().count().max(1) + usize::from(words.ends_with('\n'));
                            ui.add(
                                text_field(&mut words, field)
                                    .hint_text("Type the text · Esc to finish")
                                    .desired_rows(rows),
                            )
                        })
                        .inner
                })
                .inner
        };
        if response.changed() {
            // Typing is one undo step per visit to the text.
            let continuing = self.drawing.text_typing == Some(id);
            self.drawing.editor.type_text(id, &words, continuing);
            self.drawing.text_typing = Some(id);
            self.drawing.text_blink = now;
        }
        if starting {
            response.request_focus();
            self.drawing.text_focused = Some(id);
        } else if std::mem::take(&mut self.drawing.text_touched) {
            // A press or a click in the text took the keyboard from the field: give it back.
            response.request_focus();
        } else if !response.has_focus() {
            response.surrender_focus();
            self.finish_text();
            return;
        }
        let cursor = egui::TextEdit::load_state(&ctx, field)
            .and_then(|state| state.cursor.char_range())
            .map(|r| (r.primary.index.0, r.secondary.index.0));
        if cursor != self.drawing.text_cursor {
            self.drawing.text_blink = now;
        }
        self.drawing.text_cursor = cursor;
        if !live {
            return;
        }

        // The caret and the selection, on the text as it now is.
        let Some(t) = self.drawing.editor.doc.text(id).cloned() else {
            return;
        };
        let para = paragraph(&t);
        let (caret, from) = cursor.unwrap_or((0, 0));
        let dark = self.canvas_is_dark(&ctx);
        let colors = OverlayColors::new(dark);
        for corners in para.selection(from, caret) {
            on.add(egui::Shape::convex_polygon(
                corners.iter().map(|c| map.to_screen(*c)).collect(),
                colors.window.gamma_multiply(0.35),
                egui::Stroke::NONE,
            ));
        }
        let [foot, head] = para.caret(caret).map(|p| map.to_screen(p));
        // Steady for half a second after it moves, then half a second off and on.
        let since = (now - self.drawing.text_blink).max(0.0);
        if since % 1.0 < 0.5 {
            let ink = if dark {
                egui::Color32::WHITE
            } else {
                egui::Color32::BLACK
            };
            on.line_segment([foot, head], egui::Stroke::new(1.5, ink));
        }
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(0.5 - since % 0.5));
        if t.text.is_empty() {
            on.text(
                foot + egui::vec2(8.0, 0.0),
                egui::Align2::LEFT_BOTTOM,
                "Type the text",
                egui::FontId::proportional(12.0),
                colors.window.gamma_multiply(0.7),
            );
        }
        // Composed characters (accents, Chinese, Japanese…) open their window at the caret.
        ctx.output_mut(|o| {
            o.ime = Some(egui::output::IMEOutput {
                purpose: egui::IMEPurpose::Normal,
                rect: self.drawing.view.canvas_rect,
                cursor_rect: egui::Rect::from_two_pos(foot, head),
                should_interrupt_composition: false,
            });
        });
        // An I-beam over the text.
        if !self.drawing.text_grip
            && let Some(at) = ctx.input(|i| i.pointer.hover_pos())
            && self.drawing.view.canvas_rect.contains(at)
            && self.in_text(id, map.to_world(at), map)
            && ctx.layer_id_at(at) == Some(ui.layer_id())
        {
            ctx.set_cursor_icon(egui::CursorIcon::Text);
        }
    }

    /// Edit the picked text: its words, size, angle and font; convert it to curves.
    pub(crate) fn text_inspector(&mut self, ui: &mut egui::Ui, sk: &mut Skeleton) -> bool {
        let Some(id) = self.drawing.editor.sole_text() else {
            return false;
        };
        let Some(t) = self.drawing.editor.doc.text(id).cloned() else {
            self.drawing.editor.selected_texts.clear();
            return false;
        };
        let units = self.drawing.editor.doc.units();
        // (Its layer is the row under the title.)
        let font = t.font.label();
        sk.head(self, ui, Some(ToolKind::Text), "Text", &font);
        let unit = units.length.mm_per_unit();
        let mut edited = t.clone();
        if theme::fold_header(ui, "inspector_text", "Text", true) {
            ui.add_space(4.0);
            let mut words = t.text.clone();
            let rows = words.lines().count().clamp(1, 8);
            let edit = crate::theme::field(
                ui,
                egui::TextEdit::multiline(&mut words)
                    .hint_text("Type the text")
                    .char_limit(drift_edit::texts::MAX_TEXT_CHARS)
                    .desired_rows(rows)
                    .desired_width(f32::INFINITY),
            );
            if edit.changed() {
                // Typing is one undo step per visit to the field.
                let continuing = self.drawing.text_typing == Some(id);
                self.drawing.editor.type_text(id, &words, continuing);
                self.drawing.text_typing = Some(id);
            }
            if edit.lost_focus() {
                self.drawing.text_typing = None;
            }
            theme::row(ui, "Height", |ui| {
                let mut shown = t.height / unit;
                if crate::theme::drag(
                    ui,
                    egui::DragValue::new(&mut shown)
                        .speed(0.1)
                        .range(0.001..=1e6)
                        .max_decimals(4)
                        .suffix(format!(" {}", units.length.symbol())),
                )
                .on_hover_text("Height of capital letters")
                .changed()
                {
                    edited.height = shown * unit;
                }
            });
            let turned = theme::angle_row(ui, |ui, _| {
                let mut a = t.angle;
                if crate::theme::drag(ui, egui::DragValue::new(&mut a).suffix("°").speed(0.5))
                    .changed()
                {
                    edited.angle = a.rem_euclid(360.0);
                }
            });
            if let Some(by) = turned {
                edited.angle = (t.angle + by).rem_euclid(360.0);
            }
        }
        if theme::fold_header(ui, "inspector_text_style", "Style", true) {
            theme::row(ui, "Align", |ui| {
                let options: Vec<(TextAlign, &str)> = TextAlign::ALL
                    .iter()
                    .map(|a| (*a, theme::us(a.label())))
                    .collect();
                if let Some(align) = theme::segmented(ui, t.align, &options) {
                    let moved = realigned(&t, align);
                    edited.at = moved.at;
                    edited.align = align;
                }
            });
            theme::row(ui, "Spacing", |ui| {
                let mut spacing = t.spacing;
                if crate::theme::drag(
                    ui,
                    egui::DragValue::new(&mut spacing)
                        .speed(0.02)
                        .range(0.5..=10.0)
                        .max_decimals(2)
                        .prefix("× "),
                )
                .on_hover_text("From one line to the next, in letter heights")
                .changed()
                {
                    edited.spacing = spacing;
                }
            });
            theme::row(ui, "Wrap", |ui| {
                let mut wraps = t.wrap.is_some();
                if crate::theme::checkbox(ui, &mut wraps, "")
                    .on_hover_text("Break lines at spaces to keep within a width")
                    .changed()
                {
                    // Start at the width it has now, so nothing moves until it is narrowed.
                    let widest = drift_draft::outline::styled_paragraph_lines(
                        &t.text, &t.font, t.bold, t.height, None,
                    )
                    .iter()
                    .map(|l| line_width(&t, l))
                    .fold(t.height, f64::max);
                    edited.wrap = wraps.then_some(widest);
                }
                if let Some(width) = t.wrap {
                    let mut shown = width / unit;
                    if crate::theme::drag(
                        ui,
                        egui::DragValue::new(&mut shown)
                            .speed(0.5)
                            .range(0.001..=1e6)
                            .max_decimals(3)
                            .suffix(format!(" {}", units.length.symbol())),
                    )
                    .changed()
                    {
                        edited.wrap = Some(shown * unit);
                    }
                }
            });
            let mut picked = None;
            theme::row(ui, "Font", |ui| {
                picked = self.font_menu(
                    ui,
                    ("text_font", id.0),
                    &t.font.label(),
                    FontsFor::Text(Some(&t.font)),
                );
            });
            theme::row(ui, "Type", |ui| {
                ui.toggle_value(&mut edited.bold, egui::RichText::new("B").strong())
                    .on_hover_text(format!("Bold ({})", app::panels::shortcut("B", false)));
                ui.toggle_value(&mut edited.italic, egui::RichText::new("I").italics())
                    .on_hover_text(format!("Italic ({})", app::panels::shortcut("I", false)));
            });
            match picked {
                Some(FontPick::BuiltIn(font)) => edited.font = font,
                Some(FontPick::Family(family)) => {
                    // Kept in the drawing where its licence and size allow, so it travels.
                    if let Err(why) = self.drawing.editor.embed_font(&family)
                        && drift_platform::fonts::load(&family).is_some()
                    {
                        let now = ui.input(|i| i.time);
                        self.set_status(why, false, now);
                    }
                    edited.font = TextFont::System(family);
                }
                Some(FontPick::AddFile) => self.pick_file(crate::app::document::Picking::Font),
                Some(FontPick::Standard) | None => {}
            }
            if let TextFont::System(family) = &t.font
                && drift_draft::outline::font_known(family) == Some(false)
            {
                ui.label(
                    egui::RichText::new(format!(
                        "{family} isn't in this drawing or on this computer: shown in Sans. The \
                     text keeps the font's name, and uses it where it is found."
                    ))
                    .small()
                    .color(crate::theme::amber(ui.visuals().dark_mode)),
                );
            }
        }
        if edited != t
            && self
                .drawing
                .editor
                .set_texts(&[id], |x| *x = edited.clone())
        {
            // A value dragged or typed is one undo step.
            let key = format!("texts {}", id.0);
            self.commit_typing("Edit text", Some(&key));
        }
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            if ui
                .button("Convert to curves")
                .on_hover_text("Replace the text with its outlines as curves and lines (grouped)")
                .clicked()
            {
                let n = self.drawing.editor.convert_text(id);
                let now = ui.input(|i| i.time);
                self.set_status(format!("Converted the text into {n} curves"), false, now);
            }
        });
        sk.foot(Foot {
            delete: Some(Delete::Text(id)),
            ..Foot::default()
        });
        true
    }
}

impl DriftApp {
    /// With several texts picked (alone or with other things): their size, angle, align,
    /// spacing, font and type, set on all of them at once. A value they don't share reads
    /// Mixed; setting it sets it on each, and leaves their other values as they are. One
    /// change (a drag included) is one undo step.
    pub(crate) fn multi_text_section(&mut self, ui: &mut egui::Ui) {
        let ed = &self.drawing.editor;
        let mut ids: Vec<drift_core::TextId> = ed.selected_texts.iter().copied().collect();
        ids.sort_by_key(|id| id.0);
        let texts: Vec<SketchText> = ids
            .iter()
            .filter_map(|id| ed.doc.text(*id).cloned())
            .collect();
        if texts.len() < 2 {
            return;
        }
        let units = ed.doc.units();
        let unit = units.length.mm_per_unit();
        let symbol = units.length.symbol();
        let key = |field: &str| {
            let list: Vec<String> = ids.iter().map(|id| id.0.to_string()).collect();
            format!("texts {} {field}", list.join(","))
        };
        // What to do to each text, from the one field changed this frame.
        let mut change: Option<(&str, Change<SketchText>)> = None;
        theme::section(ui, &format!("{} texts", texts.len()));
        let height = shared(texts.iter().map(|t| t.height));
        theme::row(ui, "Height", |ui| {
            let mut shown = height.unwrap_or(texts[0].height) / unit;
            let value = egui::DragValue::new(&mut shown)
                .speed(0.1)
                .range(0.001..=1e6)
                .max_decimals(4);
            let value = match height {
                Some(_) => value.suffix(format!(" {symbol}")),
                None => value.custom_formatter(|_, _| "Mixed".to_owned()),
            };
            if crate::theme::drag(ui, value)
                .on_hover_text("Height of capital letters, for every picked text")
                .changed()
            {
                let h = shown * unit;
                change = Some(("height", Box::new(move |t| t.height = h)));
            }
        });
        let angle = shared(texts.iter().map(|t| t.angle));
        let turned = theme::angle_row(ui, |ui, _| {
            let mut a = angle.unwrap_or(texts[0].angle);
            let value = egui::DragValue::new(&mut a).speed(0.5);
            let value = match angle {
                Some(_) => value.suffix("°"),
                None => value.custom_formatter(|_, _| "Mixed".to_owned()),
            };
            if crate::theme::drag(ui, value).changed() {
                let a = a.rem_euclid(360.0);
                change = Some(("angle", Box::new(move |t| t.angle = a)));
            }
        });
        // (Each from where it is: texts at different angles stay so.)
        if let Some(by) = turned {
            change = Some((
                "angle",
                Box::new(move |t| t.angle = (t.angle + by).rem_euclid(360.0)),
            ));
        }
        let align = shared(texts.iter().map(|t| t.align));
        theme::row(ui, "Align", |ui| {
            let options: Vec<(Option<TextAlign>, &str)> = TextAlign::ALL
                .iter()
                .map(|a| (Some(*a), theme::us(a.label())))
                .collect();
            if let Some(Some(a)) = theme::segmented(ui, align, &options) {
                // Each stays where it is: its anchor moves to the new side.
                change = Some(("align", Box::new(move |t| *t = realigned(t, a))));
            }
        });
        let spacing = shared(texts.iter().map(|t| t.spacing));
        theme::row(ui, "Spacing", |ui| {
            let mut s = spacing.unwrap_or(texts[0].spacing);
            let value = egui::DragValue::new(&mut s)
                .speed(0.02)
                .range(0.5..=10.0)
                .max_decimals(2);
            let value = match spacing {
                Some(_) => value.prefix("× "),
                None => value.custom_formatter(|_, _| "Mixed".to_owned()),
            };
            if crate::theme::drag(ui, value)
                .on_hover_text("From one line to the next, in letter heights")
                .changed()
            {
                change = Some(("spacing", Box::new(move |t| t.spacing = s)));
            }
        });
        let font = shared(texts.iter().map(|t| t.font.clone()));
        let mut picked = None;
        theme::row(ui, "Font", |ui| {
            let shown = font.as_ref().map_or("Mixed".to_owned(), |f| f.label());
            picked = self.font_menu(ui, "multi_text_font", &shown, FontsFor::Text(font.as_ref()));
        });
        let bold = texts.iter().all(|t| t.bold);
        let italic = texts.iter().all(|t| t.italic);
        theme::row(ui, "Type", |ui| {
            let mut b = bold;
            if ui
                .toggle_value(&mut b, egui::RichText::new("B").strong())
                .on_hover_text("Bold, for every picked text")
                .changed()
            {
                change = Some(("bold", Box::new(move |t| t.bold = b)));
            }
            let mut i = italic;
            if ui
                .toggle_value(&mut i, egui::RichText::new("I").italics())
                .on_hover_text("Italic, for every picked text")
                .changed()
            {
                change = Some(("italic", Box::new(move |t| t.italic = i)));
            }
        });
        match picked {
            Some(FontPick::BuiltIn(f)) => {
                change = Some(("font", Box::new(move |t| t.font = f.clone())));
            }
            Some(FontPick::Family(family)) => {
                // Kept in the drawing where its licence and size allow, so it travels.
                if let Err(why) = self.drawing.editor.embed_font(&family)
                    && drift_platform::fonts::load(&family).is_some()
                {
                    let now = ui.input(|i| i.time);
                    self.set_status(why, false, now);
                }
                let f = TextFont::System(family);
                change = Some(("font", Box::new(move |t| t.font = f.clone())));
            }
            Some(FontPick::AddFile) => self.pick_file(crate::app::document::Picking::Font),
            Some(FontPick::Standard) | None => {}
        }
        if let Some((field, f)) = change
            && self.drawing.editor.set_texts(&ids, f)
        {
            self.commit_typing("Edit texts", Some(&key(field)));
        }
    }
}
