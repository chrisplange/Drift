//! The Opening tool's bar (size set, family, type, width, the way it opens) and the
//! Inspector for picked openings.

use crate::app::inspector::{Delete, Foot, Skeleton};
use drift_core::{Hand, OpeningAt, OpeningId, Symbol, WallFace};

use crate::*;
use drift_edit::library::{hosted, sizes};
use drift_edit::openings::Flip;

/// The four ways an opening opens, as the bar shows them (Space steps through them).
const SWINGS: [((Hand, WallFace), &str); 4] = [
    ((Hand::Right, WallFace::Right), "Right, in"),
    ((Hand::Left, WallFace::Right), "Left, in"),
    ((Hand::Left, WallFace::Left), "Left, out"),
    ((Hand::Right, WallFace::Left), "Right, out"),
];

impl DriftApp {
    /// The drawing's size set picker: by its units, or a set it names (a drawing setting,
    /// one undo step).
    pub(crate) fn size_set_picker(&mut self, ui: &mut egui::Ui, salt: &str) {
        let rules = self.drawing.editor.doc.rules();
        let named = rules.size_set.map(|s| s.to_string());
        let shown = match &named {
            Some(id) => sizes::get(id).map_or(id.clone(), |s| s.name.clone()),
            None => format!("{} (by units)", self.drawing.editor.size_set().name),
        };
        let mut pick: Option<Option<&'static str>> = None;
        egui::ComboBox::from_id_salt(salt)
            .icon(crate::theme::combo_icon)
            .selected_text(shown)
            .show_ui(ui, |ui| {
                if ui
                    .selectable_label(named.is_none(), "By the drawing's units")
                    .clicked()
                {
                    pick = Some(None);
                }
                for s in sizes::all() {
                    if ui
                        .selectable_label(named.as_deref() == Some(s.id), &s.name)
                        .clicked()
                    {
                        pick = Some(Some(s.id));
                    }
                }
            })
            .response
            .on_hover_text("Which door and window sizes (and wall presets) this drawing uses");
        if let Some(p) = pick {
            let mut r = rules;
            r.size_set = sizes::id_for(p);
            if r != rules {
                self.drawing.editor.doc.begin();
                self.drawing.editor.doc.set_rules(r);
                self.drawing.editor.commit("Size set");
                // The bar's type follows the set.
                let family = self.drawing.editor.prefs.opening.family.clone();
                self.drawing.editor.set_opening_family(&family);
            }
        }
    }

    /// The Opening tool's bar: `[US (imperial) ▾] · [Door – Single Swing ▾] [3′0″ ×
    /// 6′8″ ▾] · Width [ … ] · Right, in | Left, in | Left, out | Right, out`. What is set here
    /// is kept for the next drawing too.
    pub(crate) fn opening_tool_bar(&mut self, ui: &mut egui::Ui) {
        self.size_set_picker(ui, "opening_size_set");
        theme::group_divider(ui);
        let set = self.drawing.editor.size_set();
        let now = self.drawing.editor.opening_type_now();
        let family_name = hosted::family(now.family).map_or(now.family, |f| f.name);
        let mut family: Option<&'static str> = None;
        egui::ComboBox::from_id_salt("opening_family")
            .icon(crate::theme::combo_icon)
            .selected_text(family_name)
            .show_ui(ui, |ui| {
                for f in set.families() {
                    if ui.selectable_label(f.id == now.family, f.name).clicked() {
                        family = Some(f.id);
                    }
                }
            });
        if let Some(f) = family {
            self.drawing.editor.set_opening_family(f);
        }
        let now = self.drawing.editor.opening_type_now();
        let mut row: Option<sizes::SizeRow> = None;
        egui::ComboBox::from_id_salt("opening_type")
            .icon(crate::theme::combo_icon)
            .selected_text(if now.name.is_empty() {
                "Custom".to_owned()
            } else {
                now.name.clone()
            })
            .show_ui(ui, |ui| {
                for r in set.rows_of(now.family) {
                    if ui.selectable_label(r.name == now.name, &r.name).clicked() {
                        row = Some(r.clone());
                    }
                }
            })
            .response
            .on_hover_text("The type: named by its leaf; the wall is cut to its opening");
        if let Some(r) = row {
            self.drawing.editor.set_opening_type(&r);
        }
        theme::group_divider(ui);
        let units = self.drawing.editor.doc.units();
        let unit = units.length.mm_per_unit();
        theme::bar_caption(ui, "Opening");
        let now = self.drawing.editor.opening_type_now();
        let mut shown = now.opening.0 / unit;
        if ui
            .add(
                egui::DragValue::new(&mut shown)
                    .speed(0.05)
                    .range(0.001..=1e6)
                    .max_decimals(4)
                    .suffix(format!(" {}", units.length.symbol())),
            )
            .on_hover_text("The cut in the wall (a door's rough opening); any width will do")
            .changed()
        {
            let w = shown * unit;
            self.drawing.editor.prefs.opening.leaf =
                (w - (now.opening.0 - now.leaf.0)).clamp(0.0, w);
            self.drawing.editor.prefs.opening.width = w;
            self.drawing.editor.prefs.opening.height = now.opening.1;
            self.drawing.editor.prefs.opening.family = now.family.to_owned();
            self.drawing.editor.prefs.opening.type_name.clear();
        }
        theme::group_divider(ui);
        let swing = (
            self.drawing.editor.prefs.opening.hand,
            self.drawing.editor.prefs.opening.facing,
        );
        if let Some((h, f)) = app::context_ui::choice(ui, swing, &SWINGS) {
            self.drawing.editor.prefs.opening.hand = h;
            self.drawing.editor.prefs.opening.facing = f;
        }
        theme::bar_caption(ui, "Space");
    }

    /// The row where an opening's mark is typed: taken when the typing ends, as one undo step.
    /// Nothing typed, or more than a mark holds, leaves it as it was.
    fn opening_mark_row(&mut self, ui: &mut egui::Ui, id: OpeningId, current: &str) {
        use drift_core::openings::{MARK_LENGTH, checked_mark};
        const FIELD: u8 = 4;
        let mut text = match &self.drawing.opening_text {
            Some((o, f, t)) if *o == id && *f == FIELD => t.clone(),
            _ => current.to_owned(),
        };
        let mut done = false;
        theme::row(ui, "Mark", |ui| {
            let field = egui::TextEdit::singleline(&mut text)
                .char_limit(MARK_LENGTH)
                .desired_width(ui.available_width());
            let r = crate::theme::field(ui, field).on_hover_text(
                "What it is called in schedules, and on sheets in views that show Opening marks",
            );
            if r.changed() {
                self.drawing.opening_text = Some((id, FIELD, text.clone()));
            }
            done = r.lost_focus();
        });
        if !done {
            return;
        }
        // (Whatever was typed: kept, it would come back over a mark changed since.)
        self.drawing.opening_text = None;
        if text == current {
            return;
        }
        // (Esc leaves the field too: with the mark as it was.)
        let left = ui.input(|i| i.key_pressed(egui::Key::Escape));
        let Some(mark) = checked_mark(&text).filter(|_| !left) else {
            return;
        };
        let ed = &mut self.drawing.editor;
        ed.edit_openings(&[id], "Opening mark", |o| o.mark = Some(mark.clone()));
        let has = |o: &drift_core::Opening| o.mark.as_deref() == Some(mark.as_str());
        let times = ed.doc.openings().filter(|(_, o)| has(o)).count();
        if times > 1 {
            let times = match times {
                2 => "twice".to_owned(),
                n => format!("{n} times"),
            };
            self.status_next = Some(format!("{mark} is used {times}"));
        }
    }

    /// Say it if some of the `before` openings that had no mark have one now.
    pub(crate) fn say_marked(&mut self, before: usize) {
        let now = self.drawing.editor.doc.unmarked_openings();
        if now < before {
            // (A block being edited is drawn on sheets from a copy, which hasn't got them.)
            self.drawing.finished_preview = None;
        }
        match before.saturating_sub(now) {
            0 => {}
            1 => self.status_next = Some("Marked 1 opening".to_owned()),
            n => self.status_next = Some(format!("Marked {n} openings")),
        }
    }

    /// The Inspector for picked openings. False when no opening is picked.
    pub(crate) fn opening_inspector(&mut self, ui: &mut egui::Ui, sk: &mut Skeleton) -> bool {
        let openings: Vec<OpeningId> = self
            .drawing
            .editor
            .selected_openings()
            .into_iter()
            .collect();
        let Some(&first) = openings.first() else {
            return false;
        };
        let Some(op) = self.drawing.editor.doc.opening(first).cloned() else {
            return false;
        };
        let units = self.drawing.editor.doc.units();
        let name = match (&op.symbol, openings.len()) {
            (Symbol::Library { family, type_name }, 1) => {
                let f = hosted::family(family).map_or(family.as_str(), |f| f.name);
                if type_name.is_empty() {
                    f.to_owned()
                } else {
                    format!("{f} – {type_name}")
                }
            }
            (Symbol::Void, 1) => "Opening".to_owned(),
            (_, n) => format!("{n} openings"),
        };
        sk.title(
            ui,
            Some(ToolKind::Opening),
            &name,
            &format!("In wall {}", op.wall),
        );
        if theme::fold_header(ui, "inspector_opening", "Opening", true) {
            if openings.len() == 1 {
                self.opening_mark_row(ui, first, op.mark.as_deref().unwrap_or(""));
                let offset_now = self
                    .drawing
                    .editor
                    .opening_offsets(first)
                    .zip(self.drawing.editor.opening_span(first))
                    .map(|((a, b, start), (u0, u1))| if start { u0 - a } else { b - u1 });
                let width_now = op
                    .width_expr
                    .clone()
                    .unwrap_or_else(|| units.format_readout(op.width));
                for (field, label, current) in [
                    (0u8, "Offset", offset_now.map(|v| units.format_readout(v))),
                    (1, "Width", Some(width_now)),
                ] {
                    let Some(current) = current else {
                        continue;
                    };
                    let mut text = match &self.drawing.opening_text {
                        Some((o, f, t)) if *o == first && *f == field => t.clone(),
                        _ => current.clone(),
                    };
                    let mut commit = None;
                    theme::row(ui, label, |ui| {
                        let r = crate::theme::field(
                            ui,
                            egui::TextEdit::singleline(&mut text)
                                .desired_width(ui.available_width()),
                        );
                        if r.changed() {
                            self.drawing.opening_text = Some((first, field, text.clone()));
                        }
                        if r.lost_focus() && text != current {
                            commit = Some(text.clone());
                        }
                    });
                    if let Some(t) = commit {
                        self.drawing.opening_text = None;
                        let done = if field == 0 {
                            self.drawing.editor.set_opening_offset(first, &t)
                        } else {
                            self.drawing.editor.set_opening_width(first, &t)
                        };
                        if let Err(e) = done {
                            self.drawing.editor.out.notice = Some(e.to_string());
                        }
                    }
                }
                let door = matches!(&op.symbol, Symbol::Library { family, .. }
                if hosted::family(family).is_some_and(|f| f.kind == hosted::FamilyKind::Door));
                if door && let Some(((jw, _), (jd, _))) = self.drawing.editor.opening_jamb(first) {
                    for (field, label, value, depth) in
                        [(2u8, "Jamb width", jw, false), (3, "Jamb depth", jd, true)]
                    {
                        let current = units.format_readout(value);
                        let mut text = match &self.drawing.opening_text {
                            Some((o, f, t)) if *o == first && *f == field => t.clone(),
                            _ => current.clone(),
                        };
                        let mut commit = None;
                        theme::row(ui, label, |ui| {
                            let r = crate::theme::field(
                            ui,
                            egui::TextEdit::singleline(&mut text)
                                .desired_width(ui.available_width()),
                        )
                        .on_hover_text(if depth {
                            "The frame across the wall; clear it for the wall's thickness"
                        } else {
                            "The frame's face beside the leaf; clear it to fill the space between the cut and the leaf, 0 for none"
                        });
                            if r.changed() {
                                self.drawing.opening_text = Some((first, field, text.clone()));
                            }
                            if r.lost_focus() && text != current {
                                commit = Some(text.clone());
                            }
                        });
                        if let Some(t) = commit {
                            self.drawing.opening_text = None;
                            if let Err(e) = self.drawing.editor.set_opening_jamb(first, depth, &t) {
                                self.drawing.editor.out.notice = Some(e.to_string());
                            }
                        }
                    }
                }
                if op.leaf != op.width && matches!(op.symbol, Symbol::Library { .. }) {
                    theme::row(ui, "Leaf", |ui| {
                        ui.label(units.format_readout(op.leaf));
                    });
                }
                if op.height > 0.0 {
                    theme::row(ui, "Height", |ui| {
                        ui.label(units.format_readout(op.height));
                    });
                }
            }
            self.sill_rows(ui, &openings);
            let swing = (op.hand, op.facing);
            theme::row(ui, "Opens", |ui| {
                egui::ComboBox::from_id_salt("opening_swing")
                    .icon(crate::theme::combo_icon)
                    .width(ui.available_width())
                    .selected_text(
                        SWINGS
                            .iter()
                            .find(|(s, _)| *s == swing)
                            .map_or("", |(_, l)| l),
                    )
                    .show_ui(ui, |ui| {
                        for ((h, f), label) in SWINGS {
                            if ui.selectable_label((h, f) == swing, label).clicked() {
                                self.drawing.editor.edit_openings(
                                    &openings,
                                    "Opening swing",
                                    |o| {
                                        o.hand = h;
                                        o.facing = f;
                                    },
                                );
                            }
                        }
                    });
            });
            ui.horizontal_wrapped(|ui| {
                if ui
                    .button("Flip hinge")
                    .on_hover_text("Hinged at the other jamb")
                    .clicked()
                {
                    self.drawing.editor.flip_openings(&openings, Flip::Hand);
                }
                if ui
                    .button("Flip side")
                    .on_hover_text("Opens to the wall's other face")
                    .clicked()
                {
                    self.drawing.editor.flip_openings(&openings, Flip::Facing);
                }
                let centred = openings.iter().all(|o| {
                    matches!(
                        self.drawing.editor.doc.opening(*o).map(|x| &x.at),
                        Some(OpeningAt::Centred)
                    )
                });
                if !centred
                    && ui
                        .button("Center")
                        .on_hover_text("In the middle of its wall segment")
                        .clicked()
                {
                    self.drawing.editor.centre_openings(&openings);
                }
            });
        }
        if theme::fold_header(ui, "inspector_size_set", "Size set", true) {
            self.size_set_picker(ui, "inspector_size_set");
        }
        // (Delete: the wall closes up.)
        sk.foot(Foot {
            delete: Some(Delete::Openings(openings)),
            ..Foot::default()
        });
        true
    }
}

impl DriftApp {
    /// A picked opening's two flip arrows on the canvas: across the wall (the side it opens
    /// to) and along it (its hinge). A click on one flips it.
    pub(crate) fn paint_opening_arrows(
        &self,
        painter: &egui::Painter,
        map: &crate::overlay::ScreenMap,
        colors: &crate::overlay::OverlayColors,
    ) {
        let picked = self.drawing.editor.selected_openings();
        if picked.len() != 1 {
            return;
        }
        let hover = self
            .drawing
            .view
            .pointer
            .and_then(|p| self.drawing.editor.opening_arrow_at(p.raw, p.tolerance));
        for o in picked {
            for (at, dir, flip) in self.drawing.editor.opening_flip_arrows(o) {
                let c = map.to_screen(at);
                let d = map.way(dir).normalized();
                let n = egui::vec2(-d.y, d.x);
                let lit = hover == Some((o, flip));
                let color = if lit {
                    colors.window
                } else {
                    colors.window.gamma_multiply(0.75)
                };
                let stroke = egui::Stroke::new(if lit { 2.0 } else { 1.5 }, color);
                let half = 9.0;
                let (a, b) = (c - d * half, c + d * half);
                painter.line_segment([a, b], stroke);
                for (tip, back) in [(b, -d), (a, d)] {
                    painter.line_segment([tip, tip + back * 4.5 + n * 4.0], stroke);
                    painter.line_segment([tip, tip + back * 4.5 - n * 4.0], stroke);
                }
            }
        }
    }
}
