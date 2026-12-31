//! The command palette (Ctrl/⌘+K): type a few letters of any tool, view setting, panel or
//! command and press Return. Arrow keys move, Esc closes; recent commands come first. The
//! entries are the command registry's ([`crate::commands`]), plus the drawing's options.

use crate::app::view::ShowRelations;
use crate::commands::{self, Icon, Spec, registry};
pub(crate) use crate::commands::{Command, ViewFlag};
use crate::dock::Panel;
use crate::icons::{self, Glyph};
use crate::*;

/// The palette's state while open.
#[derive(Default)]
pub(crate) struct Palette {
    query: String,
    /// The highlighted row.
    selected: usize,
    /// Focus the field on the first frame.
    fresh: bool,
}

/// A row in the list.
pub(crate) struct Entry {
    pub(crate) command: Command,
    pub(crate) title: String,
    group: &'static str,
    keys: String,
    /// The registry's entry (`None` for an option of the drawing).
    spec: Option<&'static Spec>,
    /// Whether it can run now; if not, why.
    enabled: bool,
    reason: &'static str,
    /// For toggles: whether it's on.
    on: Option<bool>,
}

impl DriftApp {
    pub(crate) fn open_palette(&mut self) {
        self.palette = Some(Palette {
            fresh: true,
            ..Default::default()
        });
    }

    pub(crate) fn flag(&mut self, f: ViewFlag) -> &mut bool {
        match f {
            // (In a view on a sheet it is over paper, which has switches of its own.)
            ViewFlag::Grid if self.in_view() => &mut self.view_grid,
            ViewFlag::Axes if self.in_view() => &mut self.view_axes,
            ViewFlag::Grid => &mut self.show_grid,
            ViewFlag::Axes => &mut self.show_axes,
            ViewFlag::Snap => &mut self.grid_snap,
            ViewFlag::SmartGuides => &mut self.smart_guides.on,
            ViewFlag::Thin => &mut self.thin_lines,
            ViewFlag::Status => &mut self.status_colors,
            ViewFlag::Endpoints => &mut self.drawing.editor.prefs.always_endpoints,
            ViewFlag::Dimensions => &mut self.show_dimensions,
            ViewFlag::Hidden => &mut self.show_hidden_annotations,
            ViewFlag::Free => &mut self.drawing.params.show_free,
            ViewFlag::Combs => &mut self.show_combs,
            ViewFlag::Crops => &mut self.show_view_crops,
            ViewFlag::SheetGuides => &mut self.show_sheet_guides,
            ViewFlag::Centrelines => &mut self.show_wall_centrelines,
            ViewFlag::AutoRelations => &mut self.drawing.editor.prefs.auto_relations,
            ViewFlag::PickChains => &mut self.drawing.editor.prefs.pick_chains,
            ViewFlag::AutoMerge => &mut self.drawing.editor.prefs.auto_merge,
        }
    }

    /// For a setting: whether it's on (`None` for a command that isn't a setting).
    pub(crate) fn command_state(&mut self, command: Command) -> Option<bool> {
        Some(match command {
            Command::Toggle(f) => *self.flag(f),
            Command::ObjectSnaps => self.object_snaps(),
            Command::Relations => self.show_relations != ShowRelations::Off,
            Command::Panel(p) => self.layout.is_shown(p) && !self.dock_view.hide_all,
            Command::HideAllPanels => self.dock_view.hide_all,
            Command::SheetPreview => self.drawing.view.sheet_preview,
            Command::BlenderLink => self.drawing.is_blender_linked(),
            _ => return None,
        })
    }

    /// A command's title as things stand: the counts of what it clears.
    fn command_title(&self, spec: &Spec, menu: bool) -> String {
        let base = if menu { spec.menu } else { spec.title };
        let count = match spec.command {
            Command::ClearRelations => self.drawing.editor.selection_constraints().0.len(),
            Command::ClearDimensions => self.drawing.editor.selection_constraints().1.len(),
            _ => 0,
        };
        let history = &self.drawing.editor.history;
        match spec.command {
            _ if count > 0 => format!("{base} ({count})"),
            Command::Undo if menu => history
                .undo_label()
                .map_or_else(|| base.to_owned(), |l| format!("Undo {l}")),
            Command::Redo if menu => history
                .redo_label()
                .map_or_else(|| base.to_owned(), |l| format!("Redo {l}")),
            // (Nothing new to follow is picked: it clears the base there is.)
            Command::CoordinateBase
                if self.base_axes().is_some() && self.base_to_set().is_none() =>
            {
                "Clear coordinate base".to_owned()
            }
            _ => base.to_owned(),
        }
    }

    /// A menu's label for a command.
    pub(crate) fn menu_label(&self, spec: &Spec) -> String {
        self.command_title(spec, true)
    }

    /// Everything the palette offers, as things stand: every command in the registry (the
    /// tools first, in toolbar order), then the drawing's options.
    pub(crate) fn palette_entries(&mut self) -> Vec<Entry> {
        let mac = cfg!(target_os = "macos");
        let mut out = Vec::new();
        for spec in registry() {
            if spec.when.hidden() {
                continue;
            }
            let enabled = spec.when.holds(self);
            out.push(Entry {
                command: spec.command,
                title: self.command_title(spec, false),
                group: spec.category.label(),
                keys: spec.key_text(mac),
                spec: Some(spec),
                enabled,
                reason: spec.when.reason(),
                on: self.command_state(spec.command),
            });
        }
        let toolbar = |e: &Entry| match e.command {
            Command::Tool(kind) => ToolKind::ALL.iter().position(|k| *k == kind),
            _ => None,
        };
        out.sort_by_key(|e| toolbar(e).unwrap_or(usize::MAX));
        let options: Vec<_> = self
            .drawing
            .editor
            .doc
            .variants()
            .map(|(id, v)| (id, v.name.clone()))
            .collect();
        for (id, name) in options {
            let ghosted = self.drawing.params.ghosted.contains(&id);
            for (command, title, on) in [
                (
                    Command::ApplyOption(id),
                    format!("Apply option {name}"),
                    None,
                ),
                (
                    Command::GhostOption(id),
                    format!("Ghost of option {name}"),
                    Some(ghosted),
                ),
            ] {
                out.push(Entry {
                    command,
                    title,
                    group: "Options",
                    keys: String::new(),
                    spec: None,
                    enabled: true,
                    reason: "",
                    on,
                });
            }
        }
        out
    }

    /// Entries matching the query, best first (recent ones first when it's empty). What can't
    /// run now comes after what can.
    pub(crate) fn palette_matches(&mut self, query: &str) -> Vec<Entry> {
        let mut scored: Vec<(i32, usize, Entry)> = self
            .palette_entries()
            .into_iter()
            .enumerate()
            .filter_map(|(i, e)| {
                let recent = self.recent_commands.iter().position(|c| *c == e.command);
                let best = match e.spec {
                    Some(spec) => commands::rank(query, spec).or_else(|| {
                        let import = self.model_views && spec.id == "file.import";
                        (import && crate::app::model_ui::is_searched_by(query)).then_some(300)
                    }),
                    None => commands::score(query, &e.title)
                        .max(commands::score(query, e.group).map(|s| s / 3)),
                }?;
                let bonus = recent.map_or(0, |r| 400 - 20 * r as i32);
                let disabled = if e.enabled { 0 } else { 500 };
                Some((best + bonus - disabled, i, e))
            })
            .collect();
        // With no query: recent commands, then the tools in toolbar order.
        scored.sort_by_key(|(s, i, _)| (-*s, *i));
        scored.into_iter().map(|(_, _, e)| e).collect()
    }

    /// Do a command (from a menu, the palette, a key or Enter to repeat it). A bug in it (a
    /// panic) stops it with the drawing as it was before (see [`DriftApp::guarded`]).
    pub(crate) fn run_command(&mut self, ctx: &egui::Context, command: Command) {
        let what = Self::command_name(command);
        let step = |app: &mut Self| app.run_command_unguarded(ctx, command);
        if matches!(command, Command::Undo | Command::Redo) {
            self.guarded_history(&what, step);
        } else {
            self.guarded(&what, step);
        }
    }

    /// [`DriftApp::run_command`], unguarded.
    fn run_command_unguarded(&mut self, ctx: &egui::Context, command: Command) {
        #[cfg(test)]
        if crate::app::guard::PANIC_IN_COMMAND.get() == Some(command) {
            // A command with a bug: one step made, the next part way through.
            let ed = &mut self.drawing.editor;
            ed.doc.begin();
            ed.doc.add_point(drift_core::DVec2::new(1.0, 2.0));
            ed.commit("Point");
            ed.doc.begin();
            ed.doc.add_point(drift_core::DVec2::new(3.0, 4.0));
            panic!("a command's bug (injected)");
        }
        // (A tool that was not taken, having nothing to do on a sheet, is not what Enter
        // repeats.)
        let refused = matches!(command, Command::Tool(kind) if self.tool_refused_on_sheet(kind));
        if !refused && commands::spec(command).is_some_and(|s| s.repeatable) {
            self.last_command = Some(command);
        }
        let painter = ctx.layer_painter(egui::LayerId::background());
        let now = ctx.input(|i| i.time);
        match command {
            Command::Tool(kind) => {
                if kind == ToolKind::Select {
                    self.drawing.editor.prefs.select_lasso = false;
                }
                self.switch_tool(kind);
            }
            Command::AngleByPoints => {
                self.drawing.editor.prefs.dim_mode = drift_edit::editor::DimMode::Angle;
                self.switch_tool(ToolKind::Dimension);
            }
            Command::LassoSelect => {
                self.drawing.editor.prefs.select_lasso = true;
                self.switch_tool(ToolKind::Select);
            }
            Command::ObjectSnaps => {
                self.toggle_object_snaps();
                let state = if self.object_snaps() { "on" } else { "off" };
                self.set_status(format!("Object snaps {state}"), false, now);
            }
            Command::Toggle(ViewFlag::PickChains) => {
                self.set_pick_chains(!self.drawing.editor.prefs.pick_chains, now);
            }
            Command::Toggle(f) => {
                let v = self.flag(f);
                *v = !*v;
                if f == ViewFlag::AutoRelations {
                    let text = if self.drawing.editor.prefs.auto_relations {
                        "Auto relations on"
                    } else {
                        "Auto relations off: plain geometry, nothing added for you"
                    };
                    self.set_status(text.into(), false, now);
                }
                if f == ViewFlag::SmartGuides {
                    let state = if self.smart_guides.on { "on" } else { "off" };
                    self.set_status(format!("Smart guides {state}"), false, now);
                }
                if f == ViewFlag::AutoMerge {
                    let text = if self.drawing.editor.prefs.auto_merge {
                        "Auto merge on: a point dropped on a point joins it (Ctrl: just place it)"
                    } else {
                        "Auto merge off: a point dropped on a point is only placed there (Ctrl: join)"
                    };
                    self.set_status(text.into(), false, now);
                }
            }
            Command::Relations => self.show_relations = self.show_relations.next(),
            Command::RelationsPie => {
                if self.drawing.editor.selection.is_empty()
                    && self.drawing.editor.selected_midpoints.is_empty()
                {
                    self.set_status("Select what to relate first".into(), false, now);
                } else {
                    self.open_pie(ctx);
                }
            }
            Command::SelectionFilterPie => {
                let at = ctx.input(|i| i.pointer.latest_pos());
                self.open_select_pie(ctx, at, false);
            }
            Command::SnapPie => {
                let at = ctx.input(|i| i.pointer.latest_pos());
                self.open_snap_pie(ctx, at, false);
            }
            Command::Panel(p) => self.toggle_panel(p),
            Command::HideAllPanels => self.dock_view.hide_all = !self.dock_view.hide_all,
            Command::ResetPanels => {
                self.layout = Default::default();
                self.dock_view.hide_all = false;
            }
            Command::New => self.request(Pending::New),
            Command::Open => self.request(Pending::Open),
            Command::OpenExample => self.request(Pending::Example),
            Command::CloseDrawing => self.request(Pending::Close(self.drawing.id)),
            Command::NextDrawing => self.step_drawing(true),
            Command::PreviousDrawing => self.step_drawing(false),
            Command::ShowStart => self.show_start = true,
            Command::Save => self.save(),
            Command::SaveAs => self.save_as(),
            Command::Import => self.pick_import_file(false),
            Command::ExportPdf => self.export_pdf(&painter),
            Command::ExportSvg => self.export_svg(&painter),
            Command::ExportAi => self.export_ai(&painter),
            Command::ExportDxf => self.export_dxf(),
            Command::ExportProfiles => self.export_profiles(),
            Command::BlenderLink => self.toggle_blender_link(),
            #[cfg(not(target_arch = "wasm32"))]
            Command::OpenInBlender => self.open_in_blender(),
            #[cfg(target_arch = "wasm32")]
            Command::OpenInBlender => {}
            Command::ExportModelSvg => self.export_model(&painter, false),
            Command::ExportModelAi => self.export_model_ai(&painter),
            Command::ExportModelPdf => self.export_model(&painter, true),
            Command::ExportPng => self.export_png(&painter),
            Command::CopyPng => self.copy_png(ctx, &painter, false),
            Command::Print => self.print(&painter),
            Command::Undo => self.undo(),
            Command::Redo => self.redo(),
            // On a sheet: all its views.
            Command::SelectAll if self.drawing.view.sheet_preview => self.pick_all_views(),
            Command::SelectAll => {
                self.set_tool(ToolKind::Select);
                self.drawing.editor.select_all();
            }
            Command::SelectOverlapping => self.select_overlapping(now),
            Command::Simplify => self.simplify(now),
            Command::SimplifyOriginal => self.toggle_simplify_original(now),
            Command::ReduceToOutline => self.reduce_to_outline(now),
            Command::SelectSimilar => self.select_similar(now),
            Command::FindReplace => self.open_find_replace(ctx),
            Command::MatchProperties => self.start_match_properties(now),
            Command::MakePickedLayerCurrent => self.make_picked_layer_current(now),
            Command::CheckSketch => self.open_sketch_check(),
            Command::PickFilter(f) => {
                self.ensure_select_tool();
                self.set_pick_filter(f);
            }
            Command::ClearRelations => self.clear_selection_constraints(false, now),
            Command::ClearDimensions => self.clear_selection_constraints(true, now),
            Command::AlignDimensions => self.align_picked_dimensions(false, now),
            Command::SpaceDimensions => self.align_picked_dimensions(true, now),
            Command::SelectDimensionChain => self.select_dimension_chain(ctx, now),
            Command::AddChainPoint => self.aim_chain_point(false, now),
            Command::RemoveChainPoint => self.aim_chain_point(true, now),
            Command::ChainEq => self.toggle_chain_eq(ctx, now),
            Command::OtherAngle => self.dimension_other_angle(now),
            Command::Distribute(axis, even) => self.distribute_evenly(axis, even, now),
            Command::DistributeGap => self.open_distribute(),
            Command::EvenCurvature => self.even_curvature(now),
            Command::GridSystem => self.open_grid_system(),
            Command::MakeGridLines => self.make_picked_grid_lines(now),
            Command::AlignOnSheet(how) => self.align_on_sheet(ctx, how, now),
            Command::SpaceOnSheet(axis, even) => self.space_on_sheet(ctx, axis, even, now),
            Command::HideAnnotations => {
                let refs = self.picked_annotations();
                self.set_annotations_shown(&refs, Some(false), None, now);
            }
            Command::AnnotationsOffSheets => {
                let refs = self.picked_annotations();
                self.set_annotations_shown(&refs, None, Some(false), now);
            }
            Command::Cut | Command::Copy if self.drawing.view.sheet_preview => {
                self.copy_on_sheet(ctx, command == Command::Cut);
            }
            Command::Paste | Command::PasteInPlace if self.drawing.view.sheet_preview => {
                self.paste_on_sheet(ctx, None, command == Command::PasteInPlace);
            }
            Command::Duplicate if self.drawing.view.sheet_preview => self.duplicate_on_sheet(ctx),
            Command::Cut => self.cut(ctx),
            Command::Copy => self.copy(ctx),
            Command::Paste => self.paste_copied(false, now),
            Command::PasteInPlace => self.paste_copied(true, now),
            Command::Delete => self.delete_picked(),
            Command::DeleteView => {
                if let Some(view) = self.drawing.picked_view {
                    self.delete_picked_view(view);
                }
            }
            Command::RemoveFromSheet => {
                if let Some(id) = self.current_sheet() {
                    self.remove_picked_views(id);
                    self.drawing.view.sheet_pick = crate::app::sheet_editor::SheetPick::Paper;
                }
            }
            Command::Duplicate => self.duplicate_and_grab(),
            Command::Group if self.drawing.view.sheet_preview => self.group_on_sheet(),
            Command::Ungroup if self.drawing.view.sheet_preview => self.ungroup_on_sheet(),
            Command::LockOnSheet(lock) => self.lock_on_sheet(lock),
            Command::Group => {
                self.drawing.editor.make_group();
            }
            Command::Arrange(how) => self.arrange(ctx, how),
            Command::ArrangeViews(front) => self.arrange_views(front, now),
            Command::TagAll(kind) => self.tag_all(ctx, kind, now),
            Command::TurnViews(by) => {
                if let Some(sheet) = self.current_sheet() {
                    self.turn_picked_views(ctx, sheet, by);
                }
            }
            Command::Rename => self.start_rename(),
            Command::Ungroup => {
                self.drawing.editor.ungroup();
            }
            Command::MakeBlock => self.start_make_block(""),
            Command::ChangeType => {
                // Where the pointer is, over the canvas; else at the canvas's middle.
                let canvas = self.drawing.view.canvas_rect;
                let at = ctx
                    .pointer_latest_pos()
                    .filter(|p| canvas.contains(*p))
                    .unwrap_or(canvas.center() - egui::vec2(170.0, 160.0));
                self.open_type_picker(at);
            }
            Command::EditTypes => {
                if let Some(block) = self.drawing.editor.picked_parametric_block() {
                    self.drawing.type_picker = None;
                    self.open_types_table(block, None);
                }
            }
            Command::Explode => self.drawing.editor.explode_selected(),
            Command::PurgeBlocks => self.purge_blocks(now),
            Command::SaveBlock => self.start_save_picked_block(),
            Command::ReplaceBlock => self.start_replace_picked_block(now),
            Command::InsertBlock => self.pick_file(crate::app::document::Picking::Block),
            Command::InsertPicture => self.pick_picture(),
            Command::PinPicture | Command::UnpinPicture => {
                let ed = &mut self.drawing.editor;
                if let Some(id) = ed.selected_underlay.filter(|id| ed.is_placed_picture(*id)) {
                    ed.pin_picture(id, command == Command::PinPicture);
                }
            }
            Command::LinkFile => self.pick_file(crate::app::document::Picking::Linked),
            Command::UpdateModelViews => self.start_model_update(),
            Command::LinkedFiles => {
                self.show_linked_files = true;
                self.drawing.links.look_soon();
                crate::app::dialogs::bring_to_front(ctx, "linked_files");
            }
            Command::ExportLibrary => self.pick_folder(crate::app::document::FolderFor::Library),
            Command::BlockFromGroup => {
                if let Some(g) = self.drawing.editor.convertible_group() {
                    self.block_from_group(g, now);
                }
            }
            Command::ExplodeToGroup => {
                self.drawing.editor.explode_to_groups();
            }
            Command::WallsFromCurves => {
                let picked: Vec<_> = self.drawing.editor.selection.iter().copied().collect();
                match self.drawing.editor.walls_from_curves(&picked) {
                    Ok(made) => {
                        let n = made.len();
                        let what = if n == 1 { "a wall" } else { "walls" };
                        self.set_status(format!("Made {what} along the curves"), false, now);
                    }
                    Err(why) => self.drawing.editor.out.notice = Some(why),
                }
            }
            Command::WallsFromLines => {
                let picked: Vec<_> = self.drawing.editor.selection.iter().copied().collect();
                match self.drawing.editor.walls_from_lines(&picked) {
                    Ok(report) => self.set_status(report.summary(), false, now),
                    Err(why) => self.drawing.editor.out.notice = Some(why),
                }
            }
            Command::ExplodeWalls => {
                let walls: Vec<_> = self.drawing.editor.selected_walls().into_iter().collect();
                self.drawing.editor.explode_walls(&walls);
            }
            Command::DetachSweep => {
                let sweeps: Vec<_> = self.drawing.editor.selected_sweeps().into_iter().collect();
                self.drawing.editor.detach_sweeps(&sweeps);
            }
            Command::DetachOffset => {
                let offsets: Vec<_> = self.drawing.editor.selected_offsets().into_iter().collect();
                self.drawing.editor.detach_offsets(&offsets);
            }
            Command::EditFill => {
                if let Some(f) = self.drawing.editor.picked_shape_fill() {
                    self.drawing.editor.pick_fill_alone(f);
                }
            }
            Command::Weld(at) => {
                if let Err(why) = self.drawing.editor.weld_points(at) {
                    self.drawing.editor.out.notice = Some(why);
                }
            }
            Command::Combine(op) => self.combine_picked(op),
            Command::JoinCorners => {
                if let Some(f) = self.drawing.editor.joinable_fill()
                    && let Err(why) = self.drawing.editor.join_corners(f)
                {
                    self.drawing.editor.out.notice = Some(why);
                }
            }
            Command::JoinWalls => {
                let walls: Vec<_> = self.drawing.editor.selected_walls().into_iter().collect();
                self.drawing.editor.join_walls(&walls);
            }
            Command::UnjoinWalls => {
                let walls: Vec<_> = self.drawing.editor.selected_walls().into_iter().collect();
                self.drawing.editor.unjoin_walls(&walls);
            }
            Command::CoordinateBase => self.set_coordinate_base(now),
            Command::Move => self.start_transform(ToolKey::G, now),
            Command::Rotate => self.start_transform(ToolKey::R, now),
            Command::Scale => self.start_transform(ToolKey::Scale, now),
            Command::Array(circular) => {
                self.arrays.open(circular);
                self.open_panel(Panel::Inspector);
            }
            Command::PathArray => {
                self.open_panel(Panel::Inspector);
                self.start_path_array(now);
            }
            Command::SaveOption(whole) => {
                let n = self.drawing.editor.doc.variants().count() + 1;
                self.drawing
                    .editor
                    .save_option(&format!("Option {n}"), whole);
                self.open_panel(Panel::Parameters);
            }
            Command::ApplyOption(id) => {
                if let Err(e) = self.drawing.editor.apply_variant(id) {
                    self.set_status(format!("Can't apply it: {e}"), true, now);
                }
            }
            Command::GhostOption(id) => {
                if !self.drawing.params.ghosted.remove(&id) {
                    self.drawing.params.ghosted.insert(id);
                }
            }
            Command::Construction => self.toggle_construction(now),
            Command::ZoomToFit => {
                self.ease_zoom();
                if self.drawing.view.sheet_preview {
                    // (0 is fitted on the next frame.)
                    self.drawing.view.preview.zoom = 0.0;
                } else {
                    self.drawing.view.fit_target = Some(self.fit_bounds());
                }
            }
            Command::ZoomToSelection => {
                self.zoom_to_selection();
            }
            Command::ZoomLifeSize => self.zoom_to_percent(100.0),
            Command::ZoomPrintSize => self.zoom_to_print_size(),
            // (From inside a view, the sheet is its sheet, as Finish shows it.)
            Command::SheetPreview if self.in_view() => self.leave_view(),
            Command::SheetPreview => {
                if self.current_sheet().is_none() {
                    self.add_sheet();
                }
                self.drawing.view.sheet_preview = !self.drawing.view.sheet_preview;
                self.drawing.view.preview.zoom = 0.0;
            }
            Command::BackToSheet => self.back_to_sheet(),
            Command::Palette => self.open_palette(),
            Command::Shortcuts => self.show_shortcuts = true,
            Command::Preferences => self.show_settings = true,
            Command::DrawingSettings => self.open_drawing_settings(ctx),
            Command::CollectRevisions => self.collect_revisions(ctx.input(|i| i.time)),
            Command::SheetSetup => self.open_shown_sheet_setup(ctx),
            Command::RenumberSheets => self.start_renumber(),
            Command::TracePreviousSheet => self.trace_previous_sheet(),
            Command::SheetSymbol(pick) => self.start_symbol(pick),
            Command::SheetCloud => {
                if let Some(id) = self
                    .current_sheet()
                    .filter(|_| self.drawing.view.sheet_preview)
                {
                    self.start_paper_draw(id, crate::app::sheet_draw::PaperTool::Cloud);
                }
            }
            Command::SheetTable(source) => self.start_table(source),
            Command::Keynotes => self.open_keynotes(),
            Command::Categories => self.open_categories(),
            Command::Keynote => {
                let canvas = self.drawing.view.canvas_rect;
                let at = ctx.pointer_latest_pos().filter(|p| canvas.contains(*p));
                let at = at.unwrap_or(canvas.center_top() + egui::vec2(-170.0, 60.0));
                self.open_keynote_picker(at, crate::app::keynotes_ui::PickFor::Place);
            }
            Command::StopTracing => self.stop_tracing(),
            Command::About => self.show_about = true,
            Command::UserGuide => ctx.open_url(egui::OpenUrl::new_tab(crate::links::GUIDE)),
            Command::ReportProblem => self.show_report = true,
            Command::ShowLogs => {
                #[cfg(not(target_arch = "wasm32"))]
                crate::app::start_ui::show_logs_folder();
            }
            Command::Benchmark => self.benchmark = Some(run_benchmark()),
            Command::Theme(look) => crate::theme::set_look(ctx, look),
        }
    }

    /// Enter or Space with nothing in hand: the last command or tool again, if it can run.
    pub(crate) fn repeat_last_command(&mut self, ctx: &egui::Context) -> bool {
        let Some(command) = self.last_command else {
            return false;
        };
        if let Some(spec) = commands::spec(command)
            && !spec.when.holds(self)
        {
            let now = ctx.input(|i| i.time);
            self.set_status(
                format!("{}: {}", spec.title, spec.when.reason()),
                false,
                now,
            );
            return true;
        }
        self.run_command(ctx, command);
        true
    }

    /// Take up the select tool unless it is the tool already. (`set_tool` gives up a view
    /// being added and a detail being called out even when the tool stays the same, so it is
    /// not called then.)
    pub(crate) fn ensure_select_tool(&mut self) {
        if self.tool.kind() != ToolKind::Select {
            self.set_tool(ToolKind::Select);
        }
    }

    /// Move (G) or rotate (R) what is picked, as the keys do.
    fn start_transform(&mut self, key: ToolKey, now: f64) {
        self.ensure_select_tool();
        // From a menu or the palette the pointer is off the canvas: start where it last was.
        // (A scale needs none: 100% is where the pointer comes back to on the canvas, so it
        // doesn't jump from where it was.)
        let pointer = match key {
            ToolKey::Scale => self.drawing.view.pointer,
            _ => self.drawing.view.pointer.or(self.drawing.view.last_pointer),
        };
        // (As the keys do, so that a move follows the coordinate base.)
        if !self.tool_modal_key_at(key, pointer) {
            let text = match key {
                ToolKey::G => "Move: point at the canvas and press G".to_owned(),
                ToolKey::Scale => {
                    "Scale: finish what is under way first (Enter, or Esc)".to_owned()
                }
                _ => "Rotate: point at the canvas and press R".to_owned(),
            };
            self.set_status(text, false, now);
        }
    }

    /// The palette, when open: a search field over a list of commands, near the top of the
    /// window.
    pub(crate) fn palette_ui(&mut self, ctx: &egui::Context) {
        let Some(mut state) = self.palette.take() else {
            return;
        };
        // Keys the list handles, taken before the text field sees them.
        let (up, down, enter, escape) = ctx.input_mut(|i| {
            (
                i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp),
                i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown),
                i.consume_key(egui::Modifiers::NONE, egui::Key::Enter),
                i.consume_key(egui::Modifiers::NONE, egui::Key::Escape),
            )
        });
        if escape {
            return;
        }
        let entries = self.palette_matches(state.query.trim());
        let shown = entries.len().min(12);
        if down && shown > 0 {
            state.selected = (state.selected + 1) % shown;
        }
        if up && shown > 0 {
            state.selected = (state.selected + shown - 1) % shown;
        }
        state.selected = state.selected.min(shown.saturating_sub(1));
        let mut chosen = (enter && shown > 0).then_some(state.selected);
        let mut close = false;

        let content = ctx.content_rect();
        // A light scrim; clicking it closes the palette.
        let scrim = egui::Area::new(egui::Id::new("palette_scrim"))
            .order(egui::Order::Foreground)
            .fixed_pos(content.min)
            .show(ctx, |ui| {
                ui.allocate_exact_size(content.size(), egui::Sense::click())
                    .1
            });
        ctx.layer_painter(scrim.response.layer_id).rect_filled(
            content,
            0.0,
            egui::Color32::from_black_alpha(90),
        );
        if scrim.inner.clicked() {
            close = true;
        }
        let width = 600.0_f32.min(content.width() - 32.0);
        let dark = ctx.theme() == egui::Theme::Dark;
        let accent = theme::accent(dark);
        let n = theme::neutrals(dark);
        egui::Area::new(egui::Id::new("command_palette"))
            .order(egui::Order::Tooltip)
            .fixed_pos(egui::pos2(
                content.center().x - width / 2.0,
                content.top() + 72.0,
            ))
            .show(ctx, |ui| {
                let style = ui.style().clone();
                egui::Frame::popup(&style)
                    .corner_radius(theme::radius::DIALOG)
                    .inner_margin(egui::Margin::same(8))
                    .show(ui, |ui| {
                        ui.set_width(width - 16.0);
                        ui.horizontal(|ui| {
                            // (In line with the rows' icons.)
                            let (r, _) = ui
                                .allocate_exact_size(egui::vec2(28.0, 30.0), egui::Sense::hover());
                            icons::glyph(
                                ui.painter(),
                                egui::Rect::from_center_size(
                                    egui::pos2(r.left() + 18.0, r.center().y),
                                    egui::Vec2::splat(16.0),
                                ),
                                Glyph::Search,
                                n.secondary,
                            );
                            let field = ui.add(
                                egui::TextEdit::singleline(&mut state.query)
                                    .id(egui::Id::new("palette_query"))
                                    .hint_text("Type a tool, setting, panel or command…")
                                    .frame(egui::Frame::NONE)
                                    .font(egui::FontId::proportional(15.0))
                                    .desired_width(f32::INFINITY),
                            );
                            if state.fresh {
                                field.request_focus();
                                state.fresh = false;
                            }
                            if field.changed() {
                                state.selected = 0;
                            }
                        });
                        ui.add_space(2.0);
                        ui.separator();
                        ui.spacing_mut().item_spacing.y = 1.0;
                        if entries.is_empty() {
                            ui.add_space(8.0);
                            ui.vertical_centered(|ui| {
                                ui.label(egui::RichText::new("Nothing matches").weak());
                            });
                            ui.add_space(8.0);
                        }
                        for (k, e) in entries.iter().take(shown).enumerate() {
                            let (r, response) = ui.allocate_exact_size(
                                egui::vec2(ui.available_width(), 32.0),
                                egui::Sense::click(),
                            );
                            response.widget_info(|| {
                                egui::WidgetInfo::labeled(
                                    egui::WidgetType::Button,
                                    e.enabled,
                                    &e.title,
                                )
                            });
                            if response.hovered()
                                && ui.input(|i| i.pointer.delta() != egui::Vec2::ZERO)
                            {
                                state.selected = k;
                            }
                            let selected = k == state.selected;
                            let painter = ui.painter();
                            // The row the keys act on: a tint of the accent, its text as
                            // it is everywhere, its icon in the accent.
                            if selected {
                                painter.rect_filled(
                                    r,
                                    theme::radius::CONTROL,
                                    theme::accent_soft(dark),
                                );
                            }
                            // What can't run now is dimmed, and says why on the right.
                            let fg = if e.enabled { n.text } else { n.tertiary };
                            let mark = if !e.enabled {
                                n.tertiary
                            } else if selected {
                                accent
                            } else {
                                n.secondary
                            };
                            let icon = egui::Rect::from_center_size(
                                egui::pos2(r.left() + 18.0, r.center().y),
                                egui::Vec2::splat(16.0),
                            );
                            match e.spec.and_then(|s| s.icon) {
                                Some(Icon::Tool(kind)) => icons::tool(painter, icon, kind, mark),
                                Some(Icon::Glyph(g)) => icons::glyph(painter, icon, g, mark),
                                None => {
                                    if let Some(on) = e.on {
                                        // A check box for settings.
                                        let b = icon.shrink(2.0);
                                        painter.rect_stroke(
                                            b,
                                            3.0,
                                            egui::Stroke::new(1.2, n.tertiary),
                                            egui::StrokeKind::Inside,
                                        );
                                        if on {
                                            painter.add(egui::Shape::line(
                                                vec![
                                                    b.left_center() + egui::vec2(2.5, 0.0),
                                                    b.center_bottom() + egui::vec2(-1.0, -3.0),
                                                    b.right_top() + egui::vec2(-2.5, 3.0),
                                                ],
                                                egui::Stroke::new(1.6, mark),
                                            ));
                                        }
                                    }
                                }
                            }
                            // At the right: its keys as caps, and before them its group
                            // (or why it can't run), in up to half the room; the title has
                            // what is left. Each ends in "…" where it doesn't fit, and the
                            // row then gives the whole in a tooltip.
                            let left = r.left() + 36.0;
                            let mut right = r.right() - 8.0;
                            if !e.keys.is_empty() {
                                theme::keycap_at(ui, egui::pos2(right, r.center().y), &e.keys);
                                right -= theme::keycaps_width(ui, &e.keys) + 10.0;
                            }
                            let group = if e.enabled { e.group } else { e.reason };
                            let g = theme::one_line(
                                painter,
                                group,
                                egui::FontId::proportional(theme::size::CAPTION),
                                n.tertiary,
                                (right - left) / 2.0,
                            );
                            let mut elided = g.elided;
                            let group_width = g.size().x;
                            painter.galley(
                                egui::pos2(right - group_width, r.center().y - g.size().y / 2.0),
                                g,
                                egui::Color32::PLACEHOLDER,
                            );
                            let gap = if group.is_empty() { 0.0 } else { 12.0 };
                            let t = theme::one_line(
                                painter,
                                &e.title,
                                egui::FontId::proportional(13.0),
                                fg,
                                right - group_width - gap - left,
                            );
                            elided |= t.elided;
                            painter.galley(
                                egui::pos2(left, r.center().y - t.size().y / 2.0),
                                t,
                                egui::Color32::PLACEHOLDER,
                            );
                            let response = if elided && group.is_empty() {
                                response.on_hover_text(&e.title)
                            } else if elided {
                                response.on_hover_text(format!("{}\n{group}", e.title))
                            } else {
                                response
                            };
                            if response.clicked() {
                                chosen = Some(k);
                            }
                        }
                    });
            });
        if let Some(e) = chosen.and_then(|k| entries.get(k)) {
            if e.enabled {
                self.recent_commands.retain(|c| *c != e.command);
                self.recent_commands.insert(0, e.command);
                self.recent_commands.truncate(6);
                self.run_command(ctx, e.command);
            } else {
                let now = ctx.input(|i| i.time);
                self.set_status(format!("{}: {}", e.title, e.reason), false, now);
            }
            return;
        }
        if !close {
            self.palette = Some(state);
        }
    }
}
