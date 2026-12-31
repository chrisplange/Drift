//! Shortcuts and typed values for tools.
//!
//! Plain commands' keys come from the command registry ([`crate::commands`]) and are
//! dispatched here in three phases: the Ctrl shortcuts first (even with a text field
//! focused), then those that act during a grab, then the rest. Keys that mean something
//! inside a tool stay here and in the tools: Tab, X / Y, G, B and R's modal claims, Esc,
//! Enter (and Space, to repeat the last command), the sheet preview's keys and Q's pie.

use crate::commands::{self, Command, Guard, Shortcut, Spec};
use crate::*;

/// Which of the registry's keys a dispatch looks at.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// Ctrl shortcuts: before anything else, even with a text field focused.
    Global,
    /// Keys that act during a grab or a turn too.
    Early,
    /// The rest (with `skip_tools`: R or S was taken by a turn or a scale, or P by Align, so no
    /// tool key acts; with `skip_delete`: Backspace took back a tool's last step).
    Late { skip_tools: bool, skip_delete: bool },
}

impl DriftApp {
    pub(crate) fn shortcuts(&mut self, ctx: &egui::Context) {
        if !(ctx.text_edit_focused() || self.text_was_focused) {
            shift_copy_as_key(ctx);
        }
        // Ctrl/⌘ shortcuts (the command palette stops the rest).
        if self.key_commands(ctx, Phase::Global) {
            return;
        }

        // Keys belong to a text field while it has the keyboard, and for the frame in which
        // it gives it up: egui drops a field's focus on Esc before this runs, and that Esc
        // must not also clear the selection.
        if ctx.text_edit_focused() || self.text_was_focused {
            return;
        }
        // The type picker has the keys while it is open (arrows, Enter, Esc).
        if self.type_picker_open() || self.keynote_picker_open() {
            return;
        }
        // Esc closes the Keynotes window, and rows pasted while it is open are its own.
        if self.keynotes_open()
            && (ctx.input(|i| i.key_pressed(Key::Escape)) || self.keynotes_take_paste(ctx))
        {
            return;
        }
        // Esc in the types table steps back in it or closes it, and nothing else; rows
        // pasted while it is open are its own.
        if self.types_table_open()
            && (ctx.input(|i| i.key_pressed(Key::Escape)) || self.types_table_takes_paste(ctx))
        {
            return;
        }
        // An open popup (a colour picker, a layer's line menu, a combo box or menu) closes
        // on Esc later in the frame without taking the key: that Esc only closes it, and
        // must not also clear the selection or cancel the tool.
        if egui::Popup::is_any_open(ctx) && ctx.input(|i| i.key_pressed(Key::Escape)) {
            return;
        }
        // Match properties in hand: Esc lets it go, and does nothing else.
        if self.matching_properties()
            && !self.tool.is_busy()
            && ctx.input(|i| i.key_pressed(Key::Escape))
        {
            self.end_match_properties(ctx.input(|i| i.time));
            return;
        }
        // Ctrl+Tab and Ctrl+Shift+Tab step through the open drawings, wrapping at the ends
        // (Ctrl on a Mac too, where ⌘+Tab is the system's).
        if self.drawing_count() > 1 {
            let step = ctx.input_mut(|i| {
                if i.consume_key(egui::Modifiers::CTRL | egui::Modifiers::SHIFT, Key::Tab) {
                    Some(false)
                } else if i.consume_key(egui::Modifiers::CTRL, Key::Tab) {
                    Some(true)
                } else {
                    None
                }
            });
            if let Some(forward) = step {
                self.step_drawing(forward);
                return;
            }
        }
        // Ctrl/⌘+PgDn and PgUp step through the canvas tabs (the model, then each sheet),
        // wrapping at the ends.
        if !self.tool.is_busy() {
            let step = ctx.input_mut(|i| {
                if i.consume_key(egui::Modifiers::COMMAND, Key::PageDown) {
                    Some(true)
                } else if i.consume_key(egui::Modifiers::COMMAND, Key::PageUp) {
                    Some(false)
                } else {
                    None
                }
            });
            if let Some(forward) = step {
                self.step_canvas_tab(forward);
                return;
            }
        }
        // Add view: Esc (before the crop is started) cancels, back to the sheet if it was
        // started there; from the model the canvas stays on the model.
        if let Some(sheet) = self.drawing.add_view_on
            && !self.tool.is_busy()
            && ctx.input(|i| i.key_pressed(Key::Escape))
        {
            self.set_tool(ToolKind::Select);
            if std::mem::take(&mut self.drawing.add_view_back_to_sheet) {
                self.show_sheet(Some(sheet));
            } else {
                self.drawing.add_view_on = None;
            }
            return;
        }
        // The sheet preview takes no drawing keys. Esc never leaves it for the model (Back
        // to model, the Sheet menu, the canvas tabs or Ctrl+PgDn / PgUp do).
        if self.drawing.view.sheet_preview {
            self.sheet_keys(ctx);
            return;
        }
        // A pie's key with another pie open switches to it.
        if self.switch_pies(ctx) {
            return;
        }
        // Q: the relations pie, which keeps the keys while it is open.
        if self.pie_keys(ctx) {
            return;
        }
        // Shift+Q: the Selection filter pie, which keeps the keys while it is open.
        if self.select_pie_keys(ctx) {
            return;
        }
        // Shift+S: the snap pie, the same way.
        if self.snap_pie_keys(ctx) {
            return;
        }
        self.edit_keys(ctx);
        // ? (the shortcuts), Ctrl+A and F2 (rename, which stops the rest).
        if self.key_commands(ctx, Phase::Early) {
            return;
        }
        let plain = ctx.input(|i| i.modifiers.is_none());
        let pressed = |key| plain && ctx.input(|i| i.key_pressed(key));
        // Tab steps through what is under the pointer, with a tool that takes it.
        let next = pressed(Key::Tab) && self.tool_modal_key(ToolKey::Next);
        if next {
            if let Some(id) = ctx.memory(|m| m.focused()) {
                ctx.memory_mut(|m| m.surrender_focus(id));
            }
            ctx.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
        }
        // Tab selects a chain of connected curves (Revit-style). egui moves keyboard focus on
        // Tab, so take focus back from any button it landed on.
        if pressed(Key::Tab) && !next && !self.tool.is_busy() {
            if let Some(id) = ctx.memory(|m| m.focused()) {
                ctx.memory_mut(|m| m.surrender_focus(id));
            }
            // Nor move it to the next button (the File menu) as Tab otherwise does.
            ctx.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
            self.ensure_select_tool();
            let now = ctx.input(|i| i.time);
            match self.drawing.editor.preview_chain() {
                // (Click picks on Whole chain: down to the one curve.)
                Some(0) if self.drawing.editor.tab_took_one_curve() => self.set_status(
                    "One curve: click to pick it · Tab again for its chain".to_owned(),
                    false,
                    now,
                ),
                // Over a curve: its chain is highlighted, for a click to pick.
                Some(0) => {}
                // (At a corner, which a click there still picks.)
                Some(n)
                    if self.drawing.editor.prefs.pick_chains
                        && self.drawing.editor.lit_chain().is_none()
                        && self.drawing.editor.chain_preview.is_none() =>
                {
                    self.set_status(
                        format!("Clicks pick the chain of {n} again: point at a curve of it"),
                        false,
                        now,
                    );
                }
                Some(n) => self.set_status(
                    format!("A chain of {n}: click to pick it · Tab again for the one curve"),
                    false,
                    now,
                ),
                // Over nothing: the selection widens to whole chains.
                None => {
                    let n = self.drawing.editor.select_chain();
                    if n > 0 {
                        self.set_status(format!("Selected a chain of {n}"), false, now);
                    }
                }
            }
        }

        // Modal keys go to the tool first: X / Y lock an axis, G grabs (moves) the selection,
        // B picks a move's base point.
        // S scales picked geometry (with the select tool), as Blender's G / R / S; with
        // nothing picked it's the Select tool (and S again, Lasso).
        let ed = &self.drawing.editor;
        let picture = ed
            .selected_underlay
            .is_some_and(|id| ed.is_placed_picture(id));
        let s_scales = (!ed.selection.is_empty() || picture || self.tool.is_modal())
            && self.tool.kind() == ToolKind::Select;
        let mut claimed = |key, tool_key| pressed(key) && self.tool_modal_key(tool_key);
        claimed(Key::X, ToolKey::X);
        claimed(Key::Y, ToolKey::Y);
        let g_claimed = claimed(Key::G, ToolKey::G);
        claimed(Key::B, ToolKey::B);
        // R rotates a selection (with the select tool); otherwise it's the rectangle tool.
        let r_claimed = claimed(Key::R, ToolKey::R);
        let s_claimed = s_scales && claimed(Key::S, ToolKey::Scale);
        // Drawing walls: Space steps the orientation, Backspace takes a segment back. A
        // chained arc: Space steps tangent, reverse tangent, free (#500).
        // Placing a block: Space steps through its types.
        let space_claimed = claimed(Key::Space, ToolKey::Space);
        let took_back = claimed(Key::Backspace, ToolKey::Backspace);
        // P: flush or parallel, aligning; otherwise it's the pen.
        let p_claimed = claimed(Key::P, ToolKey::P);
        if space_claimed && self.tool.kind() == ToolKind::Block {
            let now = ctx.input(|i| i.time);
            self.placing_type_stepped(now);
        }
        // Preferences → Editing → G picks a base point first: the grab goes straight to B's base-point
        // pick (#532).
        if g_claimed && self.g_base_point {
            self.tool_modal_key(ToolKey::B);
        }
        // G with another tool in hand moves what is picked: the select tool takes over.
        let picked = !self.drawing.editor.selection.is_empty()
            || !self.drawing.editor.selected_instances.is_empty()
            || self.drawing.editor.picks_annotations();
        if pressed(Key::G)
            && !g_claimed
            && picked
            && self.tool.kind() != ToolKind::Select
            && !self.tool.is_busy()
        {
            self.set_tool(ToolKind::Select);
            if self.tool_modal_key(ToolKey::G) && self.g_base_point {
                self.tool_modal_key(ToolKey::B);
            }
        }
        if self.tool.is_modal() {
            // Only Esc and Enter (and the modal keys above) act during a grab.
            if pressed(Key::Escape) {
                self.tool_cancel();
            }
            if pressed(Key::Enter) {
                self.tool_input(Input::Finish);
            }
            return;
        }

        // An array being previewed: Esc leaves the drawing as it was, Enter applies it
        // (#455). (In one of its fields, the field took the key.)
        let idle = self.tool.kind() == ToolKind::Select && !self.tool.is_busy();
        if idle && self.array_previewing(ctx) {
            if pressed(Key::Escape) {
                self.arrays.cancel();
                return;
            }
            if pressed(Key::Enter) {
                self.apply_array(ctx.input(|i| i.time));
                return;
            }
        }
        if pressed(Key::Escape) {
            // Esc starts click again to pick the next afresh.
            self.drawing.editor.pick_cycle.reset();
            if self.cancel_note_drag()
                || self.drawing.why_held.take().is_some()
                || self.drawing.adding_leader.take().is_some()
                || self.drawing.picking_from.take().is_some()
                || self.drawing.align_edge.take().is_some()
                || self.drawing.selected_leader.take().is_some()
                || self.drawing.selected_constraint.take().is_some()
                || self.drawing.editor.selected_annotation.take().is_some()
                || self.drawing.view.view_set.take().is_some()
                || self.drawing.picked_view.take().is_some()
                || self.drawing.editor.repick_room.take().is_some()
                || self.drawing.editor.selected_room.take().is_some()
            {
                // First Esc just clears a picked relation, dimension, annotation or view.
            } else if !self.tool_cancel() {
                // With nothing left in hand, Esc in a view goes back to its sheet. (Not
                // with a button down: a label or grip being dragged is not the tool's.)
                if self.in_view()
                    && self.tool.kind() == ToolKind::Select
                    && !ctx.input(|i| i.pointer.any_down())
                {
                    self.leave_view();
                } else {
                    self.set_tool(ToolKind::Select);
                }
            }
        }
        // Enter or Space with nothing in hand does the last command again (AutoCAD-style);
        // otherwise Enter finishes what the tool is doing. (Typed values took Enter already.)
        let idle = self.tool.kind() == ToolKind::Select && !self.tool.is_busy();
        let again = idle && (pressed(Key::Enter) || pressed(Key::Space));
        if !(again && self.repeat_last_command(ctx)) && pressed(Key::Enter) {
            self.tool_input(Input::Finish);
        }
        self.key_commands(
            ctx,
            Phase::Late {
                skip_tools: r_claimed || s_claimed || p_claimed,
                skip_delete: took_back,
            },
        );
    }

    /// The keys of a sheet on the canvas: all of them, as no key draws in the model there.
    fn sheet_keys(&mut self, ctx: &egui::Context) {
        // The pies work on the model: one left open when the sheet came up goes.
        self.close_pies();
        // Copies held by the pointer: Esc lets them go, and no other key acts.
        if self.drawing.view.sheet_grab.is_some() {
            if ctx.input(|i| i.key_pressed(Key::Escape)) {
                self.cancel_sheet_annotation_drag();
            }
            return;
        }
        self.sheet_edit_keys(ctx);
        // What the views hide, faded, as hidden dimensions and notes are in the model.
        let id = "view.hidden_annotations";
        if ctx.input(|i| crate::keymap::pressed_released(i, id).0) {
            let toggle = Command::Toggle(crate::commands::ViewFlag::Hidden);
            self.run_command(ctx, toggle);
            return;
        }
        // Shift+V calls out a detail of a view on the sheet.
        if ctx.input(|i| i.modifiers.shift_only() && i.key_pressed(Key::V))
            && let Some(id) = self.current_sheet()
        {
            // (Again: the other shape.)
            if self.drawing.view.detail_draft.is_some() {
                self.set_detail_shape(match self.drawing.view.detail_shape {
                    drift_core::DetailShape::Circle => drift_core::DetailShape::Rectangle,
                    drift_core::DetailShape::Rectangle => drift_core::DetailShape::Circle,
                });
                return;
            }
            self.start_detail(id);
            return;
        }
        // V adds a view, by its region in the model.
        if ctx.input(|i| i.modifiers.is_none() && i.key_pressed(Key::V))
            && let Some(id) = self.current_sheet()
        {
            self.start_add_view(id);
            return;
        }
        // A line being drawn on the paper: Enter finishes it with the points it has.
        if ctx.input(|i| i.modifiers.is_none() && i.key_pressed(Key::Enter))
            && self.finish_paper_line()
        {
            return;
        }
        // A chain or baseline row of sheet dimensions: Enter ends it, B switches between
        // chain and baseline, as in the model.
        if self.tool.kind() == ToolKind::Dimension && self.tool.holds_viewport() {
            if ctx.input(|i| i.modifiers.is_none() && i.key_pressed(Key::Enter)) {
                self.tool_input(Input::Finish);
                return;
            }
            if ctx.input(|i| i.modifiers.is_none() && i.key_pressed(Key::B))
                && self.tool_modal_key(drift_edit::tools::ToolKey::B)
            {
                return;
            }
        }
        // A view being dragged, or a box being dragged round views, holds the pointer (and
        // a drag holds a step open): no tool is taken until it is let go of.
        let view = &self.drawing.view;
        let dragging =
            view.view_drag.is_some() || view.view_box.is_some() || view.title_drag.is_some();
        // S, N, D and Measure: the tools that work on paper, by the keys they have in the
        // model.
        for (id, tool) in [
            ("edit.select", ToolKind::Select),
            ("annotate.note", ToolKind::Note),
            ("annotate.dimension", ToolKind::Dimension),
            ("annotate.measure", ToolKind::Measure),
        ] {
            if !dragging && ctx.input(|i| crate::keymap::pressed_released(i, id).0) {
                self.set_tool(tool);
                return;
            }
        }
        // Every other tool's key: Line, Rectangle, Circle, Arc and Fill draw on the paper, and
        // the rest say they work in the model. None leaves the sheet.
        for &(key, spec) in commands::dispatched().iter() {
            if let Command::Tool(kind) = spec.command
                && !matches!(
                    kind,
                    ToolKind::Select
                        | ToolKind::Note
                        | ToolKind::Dimension
                        | ToolKind::Measure
                        | ToolKind::View
                )
                && !dragging
                && Self::key_down(ctx, key, spec)
            {
                if kind == ToolKind::Fill
                    && self.paper_tool() == Some(crate::app::sheet_draw::PaperTool::Fill)
                {
                    // H again: Solid, and again, the hatch it had; the corners stay.
                    let what = self.toggle_fill_solid();
                    let now = ctx.input(|i| i.time);
                    self.set_status(what, false, now);
                    return;
                }
                self.switch_tool(kind);
                return;
            }
        }
        // Esc gives up what the Note or Dimension tool has picked, then the tool, then
        // a picked annotation, then several picked views. With nothing left it does
        // nothing: one Esc too many never throws you out of the sheet (#487).
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            if self.cancel_sheet_annotation_drag() {
                // (A note or label being dragged went back to where it was.)
            } else if self.end_paper_draw() {
                // (A sheet line, rectangle, circle or arc being drawn was put down.)
            } else if self.sheet_tool() {
                // (A Dimension tool's chain or baseline row is ended, and the tool kept.)
                if self.tool.holds_viewport() {
                    self.tool_cancel();
                } else {
                    self.set_tool(ToolKind::Select);
                }
            } else if self.picked_sheet_annotation().is_some() {
                self.pick_sheet_annotation(None);
            } else if self.picked_in_group() {
                // (A group is let go of whole.)
                self.pick_sheet_annotation(None);
            } else if !self.picked_sheet_annotations().is_empty() {
                self.drawing.view.anno_set = None;
            } else if self.drawing.view.view_set.take().is_some() {
                self.drawing.view.sheet_pick = crate::app::sheet_editor::SheetPick::Paper;
            }
        }
        if ctx.input(|i| i.key_pressed(Key::F) && i.modifiers.shift_only()) {
            self.ease_zoom();
            self.drawing.view.preview.zoom = 0.0;
        }
        // Ctrl/⌘+A picks everything on the sheet.
        if ctx.input(|i| i.modifiers.command_only() && i.key_pressed(Key::A)) {
            self.pick_all_views();
        }
        // Delete deletes a picked annotation of the sheet's, or takes the picked views
        // off the sheet (they stay in the model). With several views picked in the Views
        // list, it deletes those: what reads as picked is what goes. (Not from under a drag,
        // whose step is open.)
        if !dragging
            && ctx.input(|i| {
                i.modifiers.is_none()
                    && (i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace))
            })
            && let Some(id) = self.current_sheet()
            && !self.delete_picked_on_sheet()
            && self.drawing.view.sheet_pick != crate::app::sheet_editor::SheetPick::Annotation
        {
            if self.listed_views_picked().is_some() {
                self.request_delete_listed_views();
            } else {
                self.remove_picked_views(id);
            }
        }
        // Arrows nudge what is picked a millimetre of paper (ten with Shift).
        let mut nudge = DVec2::ZERO;
        ctx.input(|i| {
            if i.modifiers.command || i.modifiers.alt {
                return;
            }
            for (key, dir) in [
                (Key::ArrowLeft, DVec2::NEG_X),
                (Key::ArrowRight, DVec2::X),
                (Key::ArrowUp, DVec2::Y),
                (Key::ArrowDown, DVec2::NEG_Y),
            ] {
                nudge += dir * i.num_presses(key) as f64;
            }
            if i.modifiers.shift {
                nudge *= 10.0;
            }
        });
        if nudge != DVec2::ZERO
            && self.drawing.view.view_drag.is_none()
            && self.drawing.view.title_drag.is_none()
        {
            self.nudge_on_sheet(ctx, nudge);
        }
    }

    /// Undo and redo alone, while Sheet setup is open. A text field with the
    /// keyboard keeps them for its own text.
    pub(crate) fn history_keys(&mut self, ctx: &egui::Context) {
        if ctx.text_edit_focused() || self.text_was_focused {
            return;
        }
        for &(key, spec) in commands::dispatched().iter() {
            if matches!(spec.command, Command::Undo | Command::Redo)
                && Self::key_down(ctx, key, spec)
            {
                self.run_command(ctx, spec.command);
            }
        }
    }

    /// Run the registry's commands whose keys were pressed, in `phase`. True if the rest of
    /// the keys should wait (the palette opened, a rename started, or a late command ran).
    fn key_commands(&mut self, ctx: &egui::Context, phase: Phase) -> bool {
        for &(key, spec) in commands::dispatched().iter() {
            let ours = match phase {
                Phase::Global => spec.global,
                Phase::Early => !spec.global && spec.in_grab,
                Phase::Late {
                    skip_tools,
                    skip_delete,
                } => {
                    !spec.global
                        && !spec.in_grab
                        && !(skip_tools && matches!(spec.command, Command::Tool(_)))
                        && !(skip_delete && spec.command == Command::Delete)
                }
            };
            // While the tool takes typed values, digits are numbers, never shortcuts.
            let typing_digits = is_digit(key.key) && !self.tool.fields().is_empty();
            if !ours || typing_digits || !Self::key_down(ctx, key, spec) {
                continue;
            }
            let busy = self.tool.is_busy();
            let blocked = match spec.guard {
                Guard::Any => false,
                Guard::Idle => busy,
                Guard::IdleUnfocused => busy || ctx.egui_wants_keyboard_input(),
            };
            if blocked {
                continue;
            }
            match spec.command {
                Command::Tool(kind) => self.tool_key(ctx, kind),
                command => self.run_command(ctx, command),
            }
            let stop = match phase {
                Phase::Global => spec.command == Command::Palette,
                Phase::Early => spec.command == Command::Rename,
                Phase::Late { .. } => true,
            };
            if stop {
                return true;
            }
        }
        false
    }

    /// Whether a command's key was pressed this frame. Ctrl shortcuts are used up (egui
    /// matches them ignoring extra Shift, so the registry tries the longer ones first);
    /// others must have exactly their modifiers.
    fn key_down(ctx: &egui::Context, key: Shortcut, spec: &Spec) -> bool {
        if key.typed {
            let text = key.text(false);
            return ctx.input(|i| {
                i.events
                    .iter()
                    .any(|e| matches!(e, egui::Event::Text(t) if *t == text))
            });
        }
        if key.command {
            // Print and the like: once per press, not once per key repeat while held.
            let fresh = ctx.input(|i| {
                i.events.iter().any(|e| {
                    matches!(
                        e,
                        egui::Event::Key {
                            key: k,
                            pressed: true,
                            repeat: false,
                            ..
                        } if *k == key.key
                    )
                })
            });
            let mut mods = EguiModifiers::COMMAND;
            if key.shift {
                mods |= EguiModifiers::SHIFT;
            }
            if key.alt {
                mods |= EguiModifiers::ALT;
            }
            let shortcut = KeyboardShortcut::new(mods, key.key);
            let down = ctx.input_mut(|i| i.consume_shortcut(&shortcut));
            return down && (fresh || !spec.once);
        }
        ctx.input(|i| {
            let m = i.modifiers;
            m.shift == key.shift
                && m.alt == key.alt
                && !m.command
                && !m.ctrl
                && !m.mac_cmd
                && if is_digit(key.key) {
                    // Once per press (holding the key doesn't repeat it), and by where it
                    // is on the keyboard too.
                    digit_pressed(i, key.key)
                } else {
                    i.key_pressed(key.key)
                }
        })
    }

    /// A tool's key: picks the tool, or steps through its cycle (C: circle, ellipse, partial
    /// ellipse; A: the arcs; F: fillet, chamfer; U: the kinds of slot; H: hatch or solid).
    pub(crate) fn tool_key(&mut self, ctx: &egui::Context, mut kind: ToolKind) {
        let current = self.tool.kind();
        if current == ToolKind::Wall {
            // W again: straight or arc walls; A / L mid-run: an arc or a straight segment
            // next. The run goes on.
            let key = match kind {
                ToolKind::Wall => Some(ToolKey::Again),
                ToolKind::ThreePointArc if self.tool.is_busy() => Some(ToolKey::ArcNext),
                ToolKind::Line if self.tool.is_busy() => Some(ToolKey::LineNext),
                _ => None,
            };
            if let Some(key) = key {
                self.tool_modal_key(key);
                let now = ctx.input(|i| i.time);
                let what = if self.drawing.editor.prefs.wall_arc {
                    "Arc walls: click the end, then a point the wall curves through"
                } else {
                    "Straight walls"
                };
                self.set_status(what.to_owned(), false, now);
                return;
            }
        }
        if current == ToolKind::Sweep {
            // Its key again: straight, arcs, a path that is there; A / L mid-run as for walls.
            let key = match kind {
                ToolKind::Sweep => Some(ToolKey::Again),
                ToolKind::ThreePointArc if self.tool.is_busy() => Some(ToolKey::ArcNext),
                ToolKind::Line if self.tool.is_busy() => Some(ToolKey::LineNext),
                _ => None,
            };
            if let Some(key) = key {
                self.tool_modal_key(key);
                let ed = &self.drawing.editor;
                let what = match (ed.sweep_picks, ed.prefs.sweep.arc) {
                    (true, _) => "Pick a path: click a line or curve that is there",
                    (_, true) => "Arcs: click the end, then a point the trim curves through",
                    _ => "Straight trim",
                };
                let now = ctx.input(|i| i.time);
                self.set_status(what.to_owned(), false, now);
                return;
            }
        }
        if kind == ToolKind::Slot && current == ToolKind::Slot {
            // U again: the next kind of slot.
            self.drawing.editor.prefs.slot_mode = self.drawing.editor.prefs.slot_mode.next();
            self.tool_cancel();
            let now = ctx.input(|i| i.time);
            self.set_status(
                self.drawing.editor.prefs.slot_mode.label().to_owned(),
                false,
                now,
            );
        }
        if kind == ToolKind::Fill && current == ToolKind::Fill {
            // H again: Solid, and again, the hatch it had (#497).
            let what = self.toggle_fill_solid();
            let now = ctx.input(|i| i.time);
            self.set_status(what, false, now);
            return;
        }
        if kind == ToolKind::Select {
            // S again: Lasso (and again, Select with its box).
            let ed = &mut self.drawing.editor;
            ed.prefs.select_lasso = current == ToolKind::Select && !ed.prefs.select_lasso;
        }
        if kind == ToolKind::Fillet && current == ToolKind::Fillet {
            // F again: chamfer (and again, fillet).
            kind = ToolKind::Chamfer;
        }
        if kind == ToolKind::Circle
            && let Some(i) = ToolKind::CIRCLES.iter().position(|k| *k == current)
        {
            // C again: the next of circle, ellipse, partial ellipse.
            kind = ToolKind::CIRCLES[(i + 1) % ToolKind::CIRCLES.len()];
        }
        if kind == ToolKind::ThreePointArc {
            kind = if let Some(i) = ToolKind::ARCS.iter().position(|k| *k == current) {
                // A again: the next arc type.
                ToolKind::ARCS[(i + 1) % ToolKind::ARCS.len()]
            } else if current == ToolKind::Line && self.tool.chain_end().is_some() {
                // Mid-polyline: continue with a tangent arc (SolidWorks-style).
                ToolKind::TangentArc
            } else {
                ToolKind::ThreePointArc
            };
        }
        self.switch_tool(kind);
    }

    /// Delete what is picked: geometry, text, annotations and dimensions together; or a
    /// picked leader on its own, or a picked view's crop (asking first if it's on a sheet).
    pub(crate) fn delete_picked(&mut self) {
        // On a sheet: its own picked annotation.
        if self.drawing.view.sheet_preview && self.delete_picked_on_sheet() {
            return;
        }
        if let Some((id, k)) = self.drawing.selected_leader.take()
            && self.drawing.editor.selection.is_empty()
            && self.drawing.editor.selected_texts.is_empty()
            && self.drawing.editor.annotation_picks.is_empty()
        {
            // A picked leader goes on its own; its note stays.
            self.remove_leader(id, k);
            return;
        }
        // (Only one that is all there is picked.)
        self.drawing.editor.selected_room = self.picked_room();
        if self.drawing.editor.selection.is_empty()
            && self.drawing.selected_constraint.is_none()
            && let Some(view) = self.drawing.picked_view
        {
            self.delete_picked_view(view);
            return;
        }
        // A picture picked on the canvas, with nothing else picked: it goes (#755).
        let ed = &self.drawing.editor;
        if let Some(id) = ed.selected_underlay
            && ed.is_placed_picture(id)
            && ed.selection.is_empty()
            && ed.selected_texts.is_empty()
            && ed.selected_instances.is_empty()
            && ed.selected_fills.is_empty()
            && ed.annotation_picks.is_empty()
            && self.drawing.selected_constraint.is_none()
        {
            if ed.doc.underlay(id).is_some_and(|u| u.locked) {
                self.status_error_next = Some(drift_edit::underlays::PINNED.into());
            } else {
                self.drawing.editor.remove_underlay(id);
            }
            return;
        }
        // Everything picked goes together: geometry, text, annotations and dimensions.
        let picked: Vec<_> = self
            .drawing
            .selected_constraint
            .take()
            .into_iter()
            .collect();
        self.drawing.editor.delete_selection_with(&picked);
    }

    /// A picked view goes, from the model and its sheets. One on sheets asks first.
    pub(crate) fn delete_picked_view(&mut self, view: drift_core::ViewId) {
        // Several picked on a sheet: they go together, after a yes.
        if self.drawing.view.sheet_preview
            && let Some(sheet) = self
                .current_sheet()
                .and_then(|id| self.drawing.editor.doc.sheet(id))
            && self.picked_views(sheet).len() > 1
        {
            self.drawing.confirm_delete_set = true;
            return;
        }
        // Several picked in the Views list: they go together too.
        if self.listed_views_picked().is_some() {
            self.request_delete_listed_views();
            return;
        }
        self.request_delete_view(view);
    }

    /// Change tool, continuing a polyline / tangent-arc chain across the switch.
    pub(crate) fn switch_tool(&mut self, kind: ToolKind) {
        // On a sheet a tool never leaves for the model: it draws on the paper, or says it
        // can't.
        if self.tool_on_sheet(kind) {
            return;
        }
        let chain = self.tool.chain_end();
        if self.tool.kind() != kind {
            // (Taken up again, the Sweep tool draws.)
            self.drawing.editor.sweep_picks = false;
        }
        self.set_tool(kind);
        if let Some(point) = chain
            && matches!(kind, ToolKind::Line | ToolKind::TangentArc)
        {
            self.with_tool(|tool, ed| tool.continue_from(point, ed));
        }
        // The last tool picked (however it was picked) is what Enter repeats.
        if commands::spec(Command::Tool(kind)).is_some_and(|s| s.repeatable) {
            self.last_command = Some(Command::Tool(kind));
        }
    }

    /// Route number keys to the active tool's typed fields. Runs before other shortcuts so
    /// Enter, Esc, Tab and Backspace go to the typing when it is active.
    pub(crate) fn handle_typing(&mut self, ctx: &egui::Context) {
        let fields = self.tool.fields();
        // egui moves keyboard focus between widgets on Tab before we see the key. While a
        // tool takes typed values, Tab belongs to it, so release focus that landed on a
        // button (otherwise Enter would also click that button).
        if !fields.is_empty()
            && !ctx.text_edit_focused()
            && let Some(id) = ctx.memory(|m| m.focused())
        {
            ctx.memory_mut(|m| m.surrender_focus(id));
        }
        if fields.is_empty() || ctx.text_edit_focused() || self.text_was_focused {
            self.drawing.typing = None;
            self.tool.set_typed([None; 2]);
            return;
        }
        if self
            .drawing
            .typing
            .as_ref()
            .is_some_and(|t| t.fields != fields)
        {
            self.drawing.typing = None;
        }
        // Typing starts with a digit, `.`, `-`, `(`, or `=` (to start with a variable name).
        // Once it has started, any text goes into the field (units, `'`, `"`, variables), and
        // letter keys no longer act as shortcuts.
        let active = self.drawing.typing.is_some();
        let in_call = self
            .drawing
            .typing
            .as_ref()
            .is_some_and(|t| t.values[t.active].contains('('));
        let typed: String = ctx.input_mut(|i| {
            let mut typed = String::new();
            i.events.retain(|e| match e {
                egui::Event::Text(t)
                    if active || t.chars().all(|c| c.is_ascii_digit() || ".,-(=".contains(c)) =>
                {
                    // A decimal comma, except between function arguments.
                    let t = if in_call {
                        t.clone()
                    } else {
                        t.replace(',', ".")
                    };
                    typed.push_str(&t);
                    false
                }
                egui::Event::Key { key, modifiers, .. }
                    if active
                        && !modifiers.command
                        && !matches!(key, Key::Tab | Key::Enter | Key::Escape | Key::Backspace) =>
                {
                    false
                }
                _ => true,
            });
            typed
        });
        let starting = !active && typed.starts_with('=');
        let typed = if active {
            typed
        } else {
            typed.trim_start_matches('=').to_owned()
        };
        let consume = |key| ctx.input_mut(|i| i.consume_key(EguiModifiers::NONE, key));
        if !typed.is_empty() || starting {
            let t = self
                .drawing
                .typing
                .get_or_insert_with(|| Typing::new(fields));
            t.values[t.active].push_str(&typed);
        } else if self.drawing.typing.is_none() && fields.len() > 1 && consume(Key::Tab) {
            // Tab first: start with the second field (e.g. angle).
            let mut t = Typing::new(fields);
            t.active = 1;
            self.drawing.typing = Some(t);
        }
        if let Some(t) = &mut self.drawing.typing {
            if consume(Key::Tab) {
                t.active = (t.active + 1) % t.fields.len();
            }
            if consume(Key::Backspace) {
                t.values[t.active].pop();
            }
            if consume(Key::Escape) {
                self.drawing.typing = None;
            } else if consume(Key::Enter) {
                if let Some(error) = t
                    .evaluate(&self.drawing.editor)
                    .into_iter()
                    .find_map(Result::err)
                {
                    // Keep the typing so it can be fixed.
                    self.drawing.editor.out.notice = Some(error);
                } else {
                    let values = t.parsed(&self.drawing.editor);
                    self.drawing.editor.typed_exprs = t.expressions(&self.drawing.editor);
                    self.drawing.typing = None;
                    let pointer = self.drawing.view.pointer.unwrap_or_else(|| {
                        let mut p = Pointer::new(
                            self.view_middle(),
                            PICK_RADIUS / self.drawing.view.camera.scale,
                        );
                        p.units = self.drawing.editor.doc.units();
                        p
                    });
                    self.with_tool(|tool, ed| {
                        tool.set_typed(values);
                        tool.commit_typed(&pointer, ed);
                    });
                    self.drawing.editor.typed_exprs = [None, None];
                }
            }
        }
        let values = self
            .drawing
            .typing
            .as_ref()
            .map_or([None; 2], |t| t.parsed(&self.drawing.editor));
        self.tool.set_typed(values);
    }

    /// What zoom-to-fit frames: the geometry plus placed dimension labels (with a little room
    /// for the label text).
    pub(crate) fn fit_bounds(&self) -> Bounds {
        let mut b = self.drawing.editor.bounds();
        for (_, u) in self
            .drawing
            .editor
            .doc
            .underlays()
            .filter(|(_, u)| u.visible)
        {
            let ub = u.bounds();
            if !ub.is_empty() {
                b.include(ub.min);
                b.include(ub.max);
            }
        }
        if b.is_empty() {
            return EMPTY_VIEW;
        }
        if self.show_dimensions {
            let doc = &self.drawing.editor.doc;
            let pad = 0.04 * (b.max - b.min).max_element();
            for (id, c) in doc.constraints() {
                if let (Some(anchor), Some(offset)) = (
                    drift_edit::labels::dimension_anchor(doc, c),
                    doc.model_placement(id),
                ) {
                    let at = anchor + offset;
                    b.include(at - DVec2::splat(pad));
                    b.include(at + DVec2::splat(pad));
                }
            }
            // Notes, callouts and ordinate labels too (the text extends a little further).
            for (_, a) in doc.annotations() {
                if let Some(at) = drift_edit::labels::label_world(doc, a) {
                    b.include(at - DVec2::splat(pad * 2.0));
                    b.include(at + DVec2::splat(pad * 2.0));
                }
            }
        }
        b
    }
}

impl DriftApp {
    /// Shows the next (or previous) canvas tab: the model, then each sheet in order,
    /// wrapping at the ends (Ctrl/⌘+PgDn and PgUp).
    pub(crate) fn step_canvas_tab(&mut self, forward: bool) {
        let mut tabs: Vec<Option<drift_core::SheetId>> = vec![None];
        tabs.extend(self.drawing.editor.doc.sheets().map(|(id, _)| Some(id)));
        // (Inside a view the tab is its sheet's.)
        let here = self.shown_tab();
        let at = tabs.iter().position(|t| *t == here).unwrap_or(0);
        let n = tabs.len();
        let next = if forward {
            (at + 1) % n
        } else {
            (at + n - 1) % n
        };
        if next != at {
            self.show_sheet(tabs[next]);
        }
    }
}

/// A digit key: matched by where it is on the keyboard too, since Shift+1 types "!" (and on
/// some layouts the digit row types other characters without Shift).
fn is_digit(key: Key) -> bool {
    matches!(
        key,
        Key::Num0
            | Key::Num1
            | Key::Num2
            | Key::Num3
            | Key::Num4
            | Key::Num5
            | Key::Num6
            | Key::Num7
            | Key::Num8
            | Key::Num9
    )
}

/// Whether digit `key` went down this frame (not a repeat while held), by the key it typed
/// or by where it is on the keyboard.
fn digit_pressed(i: &egui::InputState, key: Key) -> bool {
    i.events.iter().any(|e| match e {
        egui::Event::Key {
            key: k,
            physical_key,
            pressed: true,
            repeat: false,
            ..
        } => *k == key || *physical_key == Some(key),
        _ => false,
    })
}

/// egui-winit turns Ctrl+C into a Copy event whatever else is held, and the key itself never
/// arrives: so Ctrl+Shift+C was a plain Copy, and its own command (Copy as PNG) never ran.
/// Outside a text field, a Copy with Shift held goes back to being that key.
fn shift_copy_as_key(ctx: &egui::Context) {
    ctx.input_mut(|i| {
        let m = i.modifiers;
        if !(m.shift && m.command) {
            return;
        }
        for e in &mut i.events {
            if matches!(e, egui::Event::Copy) {
                *e = egui::Event::Key {
                    key: Key::C,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: m,
                };
            }
        }
    });
}
