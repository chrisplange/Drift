//! `DriftApp` behaviour, split by area.

/// The least and most of the combs' scale factor (Pen tool bar, and what is read back).
pub(crate) const COMB_GAIN: (f32, f32) = (0.05, 50.0);

mod align_ui;
mod arrange_ui;
pub(crate) mod arrays;
pub(crate) mod blender_link;
pub(crate) mod block_files_ui;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod block_folders;
pub(crate) mod blocks_ui;
pub(crate) mod categories_ui;
pub(crate) mod checker_ui;
pub(crate) mod cloud_ui;
pub(crate) mod combine_ui;
mod context_ui;
pub(crate) mod crosshair;
pub(crate) mod detail_ui;
pub(crate) mod dialogs;
pub(crate) mod dim_align;
pub(crate) mod dim_chain;
pub(crate) mod distribute_ui;
pub(crate) mod dock_ui;
pub(crate) mod document;
pub(crate) mod drafting_ui;
pub(crate) mod drawings;
mod edit;
pub(crate) mod enter_view;
pub(crate) mod fill_ui;
pub(crate) mod find_replace;
pub(crate) mod grid_ui;
mod groups_ui;
pub(crate) mod guard;
pub(crate) mod hatch_ui;
pub(crate) mod heights_ui;
pub(crate) mod import_ui;
pub(crate) mod inspector;
pub(crate) mod issue_set;
mod keyboard;
pub(crate) mod keymap_ui;
pub(crate) mod keynotes_ui;
mod layer_guard;
pub(crate) mod layer_looks_ui;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod link_ui;
pub(crate) mod linked_files;
pub(crate) mod mark_grips;
pub(crate) mod mark_ui;
pub(crate) mod mark_views;
pub(crate) mod match_props;
mod measure_ui;
pub(crate) mod model_3d;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod model_follow;
pub(crate) mod model_ui;
pub(crate) mod model_update;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod model_watch;
pub(crate) mod named_styles_ui;
pub(crate) mod new_drawing;
pub(crate) mod note_look;
pub(crate) mod note_ui;
pub(crate) mod nudge;
pub(crate) mod offset_ui;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod open_in_blender;
pub(crate) mod opening_ui;
pub(crate) mod other_cad;
pub(crate) mod palette;
pub(crate) mod panels;
mod pattern_browser;
pub(crate) mod pick_filter_ui;
pub(crate) mod pie;
pub(crate) mod pie_style;
pub(crate) mod placement_ui;
pub(crate) mod png_preview;
pub(crate) mod pointer_wrap;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod proposal_ui;
pub(crate) mod quick_bar;
pub(crate) mod rail;
pub(crate) mod recovery;
pub(crate) mod relate_ui;
pub(crate) mod rename_ui;
pub(crate) mod revisions_ui;
pub(crate) mod room_ui;
pub(crate) mod scale_menu;
pub(crate) mod select_pie;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod session;
pub(crate) mod shape_ui;
pub(crate) mod sheet_align;
pub(crate) mod sheet_annot_ui;
pub(crate) mod sheet_draw;
pub(crate) mod sheet_editor;
pub(crate) mod sheet_fields;
pub(crate) mod sheet_groups;
pub(crate) mod sheet_inspector;
pub(crate) mod sheet_leaders;
pub(crate) mod sheet_list_ui;
pub(crate) mod sheet_masters_ui;
pub(crate) mod sheet_select;
pub(crate) mod sheet_set_ui;
pub(crate) mod sheet_setup;
pub(crate) mod sheet_table_ui;
pub(crate) mod sheet_trace;
pub(crate) mod sheets_ui;
/// Simplify (#918): the command, its review panel and the original shown over the result.
pub(crate) mod simplify_ui;
pub(crate) mod smart_guides;
pub(crate) mod snap_pie;
pub(crate) mod spot_ui;
pub(crate) mod start_ui;
pub(crate) mod style_presets;
pub(crate) mod sweep_ui;
pub(crate) mod tag_ui;
pub(crate) mod temp_dims_ui;
pub(crate) mod text_ui;
pub(crate) mod title_block_editor;
pub(crate) mod title_block_ui;
pub(crate) mod title_ui;
pub(crate) mod trace_ui;
pub(crate) mod type_picker;
pub(crate) mod types_table;
pub(crate) mod typing;
pub(crate) mod underlays_ui;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod update_ui;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod user_context;
pub(crate) mod view;
pub(crate) mod view_align;
pub(crate) mod view_templates_ui;
pub(crate) mod view_things_ui;
pub(crate) mod views_ui;
pub(crate) mod visibility_ui;
pub(crate) mod wall_lines_ui;
pub(crate) mod wall_ui;
pub(crate) mod why_ui;
