//! The Sweep tool's bar (what the trim's profile is, how the path is drawn or picked, which side
//! it lies on) and the Inspector for picked sweeps (#1013).

use crate::app::inspector::Skeleton;
use drift_core::blocks::AS_DRAWN;
use drift_core::{Block, BlockId, Side, SweepId};
use drift_edit::trim_profiles::{Starter, Stock, TrimProfile};

use crate::*;

/// The way the tool goes on: straight, an arc, or a path that is there.
#[derive(Clone, Copy, PartialEq)]
enum Way {
    Straight,
    Arc,
    Pick,
}

const WAYS: [(Way, &str); 3] = [
    (Way::Straight, "Straight"),
    (Way::Arc, "Arc"),
    (Way::Pick, "Pick path"),
];

const SIDES: [(Side, &str); 2] = [(Side::Left, "Left"), (Side::Right, "Right")];

/// What a block is drawn with as `set`: its type's name, if it is of one.
fn type_shown(block: &Block, set: u32) -> String {
    let named = block.type_of(set).and_then(|t| block.sets.get(&t));
    named.map_or_else(|| "No type".to_owned(), |t| t.name.clone())
}

/// A list of a block's types, and none: what was picked.
fn type_list(ui: &mut egui::Ui, block: &Block, now: Option<u32>) -> Option<u32> {
    let mut picked = None;
    for (id, t) in block.types() {
        if ui.selectable_label(now == Some(id), &t.name).clicked() {
            picked = Some(id);
        }
    }
    if (ui.selectable_label(now == Some(AS_DRAWN), "No type")).clicked() {
        picked = Some(AS_DRAWN);
    }
    picked
}

/// What was picked in a list of profiles.
#[derive(Clone, Copy)]
enum ProfilePick {
    Use(TrimProfile),
    /// A new one, to be drawn.
    Draw,
    /// The shape picked in the drawing, as one.
    FromPicked,
}

impl DriftApp {
    /// A list of the drawing's profiles, then square stock and the starters it hasn't used, then
    /// ways to make one: what was picked.
    fn profile_list(
        &self,
        ui: &mut egui::Ui,
        now: Option<TrimProfile>,
        from_picked: bool,
    ) -> Option<ProfilePick> {
        let ed = &self.drawing.editor;
        let mut picked = None;
        let blocks = ed.trim_blocks();
        for id in &blocks {
            let Some(block) = ed.doc.block(*id) else {
                continue;
            };
            let here = matches!(now, Some(TrimProfile::Block(b, _)) if b == *id);
            if ui.selectable_label(here, &block.name).clicked() {
                let first = block.types().first().map_or(AS_DRAWN, |(t, _)| *t);
                picked = Some(ProfilePick::Use(TrimProfile::Block(*id, first)));
            }
        }
        let used = |s: &Starter| ed.starter_block(*s).is_some_and(|b| blocks.contains(&b));
        let starters = Starter::ALL.into_iter().filter(|s| !used(s));
        if !blocks.is_empty() {
            ui.separator();
        }
        // (Stock of another size is always there to be had: its size is set beside the list.)
        let stock = now.and_then(|p| ed.stock_of(p)).is_some();
        if (ui.selectable_label(stock, "Square stock"))
            .on_hover_text("A plain rectangle, of the width and thickness you set")
            .clicked()
        {
            picked = Some(ProfilePick::Use(TrimProfile::Stock(ed.stock_now())));
        }
        for s in starters {
            let here = now == Some(TrimProfile::Starter(s));
            if ui.selectable_label(here, ed.starter_name(s)).clicked() {
                picked = Some(ProfilePick::Use(TrimProfile::Starter(s)));
            }
        }
        ui.separator();
        if (ui.selectable_label(false, "Draw your own…"))
            .on_hover_text("Opens a section to draw, beginning as a rectangle: Esc when it's done")
            .clicked()
        {
            picked = Some(ProfilePick::Draw);
        }
        if from_picked
            && (ui.selectable_label(false, "From picked shape"))
                .on_hover_text(
                    "The shape picked in the drawing: the wall along its bottom, the path at its left",
                )
                .clicked()
        {
            picked = Some(ProfilePick::FromPicked);
        }
        picked
    }

    /// The Sweep tool's bar: `[Casing 2-1/2" ▾] [type ▾] · Reveal [ … ] · Straight | Arc | Pick
    /// path · Left | Right · ☐ Flip ☐ Miters ☐ Caps`. What is set here is kept for the next
    /// drawing too, but for the profile, which is the drawing's.
    pub(crate) fn sweep_tool_bar(&mut self, ui: &mut egui::Ui) {
        let now = self.drawing.editor.trim_profile_now();
        let block = match now {
            TrimProfile::Block(id, _) => self.drawing.editor.doc.block(id).cloned(),
            TrimProfile::Starter(_) | TrimProfile::Stock(_) => None,
        };
        let shown = match now {
            TrimProfile::Stock(size) => self.drawing.editor.stock_name(size),
            TrimProfile::Starter(s) => self.drawing.editor.starter_name(s),
            TrimProfile::Block(..) => block.as_ref().map(|b| b.name.clone()).unwrap_or_default(),
        };
        let (mut picked, mut set_picked) = (None, None);
        egui::ComboBox::from_id_salt("sweep_profile")
            .icon(crate::theme::combo_icon)
            .selected_text(shown)
            .show_ui(ui, |ui| {
                let from_picked = self.drawing.editor.can_make_profile();
                picked = self.profile_list(ui, Some(now), from_picked);
            })
            .response
            .on_hover_text(
                "The trim's section: a block ticked as a profile, or one to start with, which \
                 becomes a block of the drawing",
            );
        if let (TrimProfile::Block(id, set), Some(b)) = (now, &block)
            && !b.types().is_empty()
        {
            egui::ComboBox::from_id_salt("sweep_type")
                .icon(crate::theme::combo_icon)
                .selected_text(type_shown(b, set))
                .show_ui(ui, |ui| {
                    if let Some(set) = type_list(ui, b, Some(b.type_of(set).unwrap_or(set))) {
                        set_picked = Some(TrimProfile::Block(id, set));
                    }
                })
                .response
                .on_hover_text("The profile's type");
        }
        match picked {
            Some(ProfilePick::Use(p)) => self.drawing.editor.choose_trim_profile(p),
            Some(ProfilePick::Draw) => {
                self.draw_profile(&[]);
                return;
            }
            Some(ProfilePick::FromPicked) => {
                if let Err(e) = self.drawing.editor.profile_from_picked() {
                    self.drawing.editor.out.notice = Some(e.to_string());
                }
            }
            None if set_picked.is_some() => self.drawing.editor.trim_profile = set_picked,
            None => {}
        }
        if let Some(size) = self.drawing.editor.stock_of(now) {
            self.stock_fields(ui, size);
        }
        theme::group_divider(ui);
        let units = self.drawing.editor.doc.units();
        let unit = units.length.mm_per_unit();
        theme::bar_caption(ui, "Reveal");
        let mut reveal = self.drawing.editor.prefs.sweep.reveal / unit;
        if ui
            .add(
                egui::DragValue::new(&mut reveal)
                    .speed(0.05)
                    .max_decimals(4)
                    .suffix(format!(" {}", units.length.symbol())),
            )
            .on_hover_text("How far from the path the trim starts")
            .changed()
            && reveal.is_finite()
        {
            self.drawing.editor.prefs.sweep.reveal = reveal * unit;
        }
        theme::group_divider(ui);
        let ed = &self.drawing.editor;
        let way = match (ed.sweep_picks, ed.prefs.sweep.arc) {
            (true, _) => Way::Pick,
            (_, true) => Way::Arc,
            _ => Way::Straight,
        };
        match app::context_ui::choice(ui, way, &WAYS) {
            Some(Way::Pick) => self.drawing.editor.sweep_picks = true,
            Some(Way::Arc) => {
                self.tool_modal_key_at(ToolKey::ArcNext, None);
            }
            Some(Way::Straight) => {
                self.tool_modal_key_at(ToolKey::LineNext, None);
            }
            None => {}
        }
        theme::bar_caption(ui, "Shift+W");
        theme::group_divider(ui);
        // (Along a path that is picked, the pointer says.)
        let ed = &mut self.drawing.editor;
        if !ed.sweep_picks {
            if let Some(side) = app::context_ui::choice(ui, ed.trim_side_now(), &SIDES) {
                ed.trim_side = Some(side);
            }
            theme::bar_caption(ui, "Space");
            theme::group_divider(ui);
        }
        let set = &mut ed.prefs.sweep;
        theme::checkbox(ui, &mut set.flip, "Flip")
            .on_hover_text("Turn the profile round across its width");
        theme::checkbox(ui, &mut set.mitres, "Miters")
            .on_hover_text("Draw a line across the trim at each corner");
        let mut caps = set.caps != [false, false];
        if theme::checkbox(ui, &mut caps, "Caps")
            .on_hover_text("Draw a line across the trim at its ends")
            .changed()
        {
            set.caps = [caps; 2];
        }
    }

    /// Square stock's width and thickness, on the tool's bar.
    fn stock_fields(&mut self, ui: &mut egui::Ui, size: Stock) {
        let units = self.drawing.editor.doc.units();
        let unit = units.length.mm_per_unit();
        let mut to = size;
        let mut changed = false;
        for (label, tip, mm) in [
            ("Width", "Across the trim's face", &mut to.width),
            (
                "Thickness",
                "How far it stands off the wall",
                &mut to.thickness,
            ),
        ] {
            theme::bar_caption(ui, label);
            let mut shown = *mm / unit;
            let field = egui::DragValue::new(&mut shown)
                .speed(0.05)
                .max_decimals(4)
                .suffix(format!(" {}", units.length.symbol()));
            let response = ui.add(field).on_hover_text(tip);
            if response.changed() {
                *mm = shown * unit;
                changed = true;
            }
        }
        // (Dragged to nothing, it stays at the last size there was.)
        if changed {
            let _ = self.drawing.editor.choose_stock(to);
        }
    }

    /// Draw a new profile: for the Sweep tool, or for `sweeps`.
    fn draw_profile(&mut self, sweeps: &[SweepId]) {
        match self.drawing.editor.new_profile(sweeps) {
            Ok(block) => self.edit_profile(block),
            Err(e) => self.drawing.editor.out.notice = Some(e.to_string()),
        }
    }

    /// Open a profile to change it, with the view on it until that is finished.
    fn edit_profile(&mut self, block: BlockId) {
        self.set_tool(ToolKind::Select);
        if self.drawing.editor.edit_profile(block).is_none() {
            return;
        }
        self.look_at_profile();
        self.status_next = Some(
            "Draw the section: the wall along its bottom, the path at its left · Esc: done".into(),
        );
    }

    /// The view goes to a profile while it is edited (back in that by undo too), and after is as
    /// it was before.
    pub(crate) fn look_at_profile(&mut self) {
        let view = &mut self.drawing.view;
        match (self.drawing.editor.profile_place(), view.before_profile) {
            (Some(place), None) => {
                let room = 0.5 * (place.max - place.min).max_element().max(1.0);
                view.before_profile = Some(view.camera);
                view.fit_target = Some(Bounds {
                    min: place.min - DVec2::splat(room),
                    max: place.max + DVec2::splat(room),
                });
            }
            (None, Some(camera)) => {
                view.camera = camera;
                view.fit_target = None;
                view.before_profile = None;
            }
            _ => {}
        }
    }

    /// The Inspector for picked sweeps. False when anything else is picked, or nothing.
    pub(crate) fn sweep_inspector(&mut self, ui: &mut egui::Ui, sk: &mut Skeleton) -> bool {
        let ed = &self.drawing.editor;
        let sweeps: Vec<SweepId> = ed.selected_sweeps().into_iter().collect();
        let records: Vec<_> = (sweeps.iter())
            .filter_map(|id| ed.doc.sweep(*id).cloned())
            .collect();
        let Some(first) = records.first().cloned() else {
            return false;
        };
        // (Only the sweeps: with something else picked too, the Inspector of the rest shows.)
        let own: std::collections::BTreeSet<drift_core::EntityId> = (sweeps.iter())
            .flat_map(|s| ed.sweep_pick_set(*s))
            .collect();
        if ed.selection.iter().any(|id| !own.contains(id))
            || !ed.selected_instances.is_empty()
            || !ed.selected_fills.is_empty()
            || ed.picks_annotations()
        {
            return false;
        }
        let units = ed.doc.units();
        let closes = sweeps.iter().all(|s| ed.sweep_closes(*s));
        let name = match sweeps.len() {
            1 => format!("Sweep {}", sweeps[0]),
            n => format!("{n} sweeps"),
        };
        sk.head(self, ui, Some(ToolKind::Sweep), &name, "");
        theme::section(ui, "Sweep");
        self.sweep_profile_rows(ui, &sweeps, &records);
        // Reveal: a value or an expression of variables.
        let shown = match records.iter().all(|s| s.reveal == first.reveal) {
            true => (first.reveal.expr.clone())
                .unwrap_or_else(|| units.format_readout(first.reveal.value)),
            false => String::new(),
        };
        let mut typed = None;
        theme::row(ui, "Reveal", |ui| {
            typed = app::panels::value_field(
                ui,
                egui::Id::new(("sweep_reveal", &sweeps)),
                &shown,
                ui.available_width(),
                "How far from its path the trim starts: units and variables work",
            );
        });
        let ed = &mut self.drawing.editor;
        let mut done = match typed {
            Some(t) => ed.set_sweep_reveal(&sweeps, &t),
            None => Ok(()),
        };
        let mut edit = |ed: &mut Editor, label: &str, f: &mut dyn FnMut(&mut drift_core::Sweep)| {
            done = ed.edit_sweeps(&sweeps, label, f).map(|_| ());
        };
        let mut mitres = first.mitres;
        if theme::checkbox(ui, &mut mitres, "Miters")
            .on_hover_text("A line across the trim at each corner")
            .changed()
        {
            edit(ed, "Miters", &mut |s| s.mitres = mitres);
        }
        if !closes {
            for (which, label) in [(0, "Cap at its start"), (1, "Cap at its end")] {
                let mut cap = first.caps[which];
                if theme::checkbox(ui, &mut cap, label)
                    .on_hover_text("A line across the trim where it ends")
                    .changed()
                {
                    edit(ed, "Cap", &mut |s| s.caps[which] = cap);
                }
            }
        }
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            if ui
                .button("Other side")
                .on_hover_text("Put the trim on the other side of its path")
                .clicked()
            {
                edit(ed, "Other side", &mut |s| s.side = s.side.flipped());
            }
            if ui
                .button("Flip profile")
                .on_hover_text("Turn the profile round across its width")
                .clicked()
            {
                edit(ed, "Flip profile", &mut |s| s.flip = !s.flip);
            }
            if ui
                .button("Detach")
                .on_hover_text("Plain curves that no longer follow the path or the profile")
                .clicked()
            {
                ed.detach_sweeps(&sweeps);
            }
        });
        if let Err(e) = done {
            self.drawing.editor.out.notice = Some(e.to_string());
        }
        true
    }

    /// Which profile picked sweeps are of, and which type of it.
    fn sweep_profile_rows(
        &mut self,
        ui: &mut egui::Ui,
        sweeps: &[SweepId],
        records: &[drift_core::Sweep],
    ) {
        let Some(first) = records.first() else {
            return;
        };
        let same = records.iter().all(|s| s.profile == first.profile);
        let block = self.drawing.editor.doc.block(first.profile).cloned();
        let mut picked: Option<BlockId> = None;
        let mut starter: Option<Starter> = None;
        let mut stock: Option<Stock> = None;
        let mut draw = false;
        theme::row(ui, "Profile", |ui| {
            let shown = match (same, &block) {
                (true, Some(b)) => b.name.clone(),
                _ => "Various".to_owned(),
            };
            let now = same.then_some(TrimProfile::Block(first.profile, first.set));
            egui::ComboBox::from_id_salt("inspector_sweep_profile")
                .icon(crate::theme::combo_icon)
                .selected_text(shown)
                .width(ui.available_width())
                .truncate()
                .show_ui(ui, |ui| match self.profile_list(ui, now, false) {
                    Some(ProfilePick::Use(TrimProfile::Block(id, _))) => picked = Some(id),
                    Some(ProfilePick::Use(TrimProfile::Starter(s))) => starter = Some(s),
                    Some(ProfilePick::Use(TrimProfile::Stock(size))) => stock = Some(size),
                    Some(ProfilePick::Draw) => draw = true,
                    Some(ProfilePick::FromPicked) | None => {}
                })
                .response
                .on_hover_text("The block whose section it is");
        });
        // Square stock: its size.
        if let (true, Some(size)) = (same, block.as_ref().and_then(Stock::of)) {
            let units = self.drawing.editor.doc.units();
            for (label, tip, across) in [
                (
                    "Width",
                    "Across the trim's face: units and variables work",
                    true,
                ),
                (
                    "Thickness",
                    "How far it stands off the wall: units and variables work",
                    false,
                ),
            ] {
                let mm = if across { size.width } else { size.thickness };
                let mut typed = None;
                theme::row(ui, label, |ui| {
                    typed = app::panels::value_field(
                        ui,
                        egui::Id::new(("sweep_stock", label, sweeps)),
                        &units.format_readout(mm),
                        ui.available_width(),
                        tip,
                    );
                });
                let Some(text) = typed else { continue };
                match (self.drawing.editor).array_amount(&text, drift_core::Kind::Length) {
                    Ok(a) if across => {
                        stock = Some(Stock {
                            width: a.value,
                            ..size
                        })
                    }
                    Ok(a) => {
                        stock = Some(Stock {
                            thickness: a.value,
                            ..size
                        })
                    }
                    Err(e) => self.drawing.editor.out.notice = Some(e.to_string()),
                }
            }
        }
        let mut set = None;
        if let (true, Some(b)) = (same, &block)
            && !b.types().is_empty()
        {
            theme::row(ui, "Type", |ui| {
                let one = records.iter().all(|s| s.set == first.set);
                let shown = match one {
                    true => type_shown(b, first.set),
                    false => "Various".to_owned(),
                };
                let now = one.then(|| b.type_of(first.set).unwrap_or(first.set));
                egui::ComboBox::from_id_salt("inspector_sweep_type")
                    .icon(crate::theme::combo_icon)
                    .selected_text(shown)
                    .width(ui.available_width())
                    .truncate()
                    .show_ui(ui, |ui| set = type_list(ui, b, now));
            });
        }
        let mut edit = false;
        if same && block.is_some() {
            theme::row(ui, "", |ui| {
                edit = (ui.button("Edit profile"))
                    .on_hover_text("Open its section to change it: every sweep of it follows")
                    .clicked();
            });
        }
        if draw {
            return self.draw_profile(sweeps);
        }
        if edit {
            return self.edit_profile(first.profile);
        }
        let ed = &mut self.drawing.editor;
        if let Some(size) = stock {
            if let Err(e) = ed.set_sweep_stock(sweeps, size) {
                ed.out.notice = Some(e.to_string());
            }
            return;
        }
        let done = match (picked, starter, set) {
            (Some(id), ..) => ed.set_sweep_profile(sweeps, id),
            (_, Some(s), _) => ed.set_sweep_starter(sweeps, s),
            (.., Some(set)) => ed.edit_sweeps(sweeps, "Type", |s| s.set = set).map(|_| ()),
            _ => Ok(()),
        };
        if let Err(e) = done {
            ed.out.notice = Some(e.to_string());
        }
    }
}
