//! `DriftApp` behaviour, split by area.

mod arrange_ui;
pub(crate) mod arrays;
pub(crate) mod blocks_ui;
pub(crate) mod checker_ui;
mod context_ui;
pub(crate) mod crosshair;
pub(crate) mod detail_ui;
pub(crate) mod dialogs;
pub(crate) mod dim_align;
pub(crate) mod dock_ui;
pub(crate) mod document;
mod drafting_ui;
mod edit;
mod fill_ui;
mod groups_ui;
pub(crate) mod guard;
pub(crate) mod hatch_ui;
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unreachable,
    clippy::todo,
    clippy::unimplemented,
    reason = "gated files: their sites are fixed in their own gated PR (#442)"
)]
pub(crate) mod import_ui;
mod keyboard;
pub(crate) mod keymap_ui;
mod layer_guard;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod link_ui;
pub(crate) mod mark_views;
mod measure_ui;
pub(crate) mod new_drawing;
pub(crate) mod note_ui;
pub(crate) mod nudge;
pub(crate) mod offset_ui;
pub(crate) mod opening_ui;
pub(crate) mod palette;
pub(crate) mod panels;
mod pattern_browser;
pub(crate) mod pick_filter_ui;
pub(crate) mod pie;
pub(crate) mod pie_style;
pub(crate) mod quick_bar;
pub(crate) mod rail;
pub(crate) mod recovery;
pub(crate) mod rename_ui;
pub(crate) mod scale_menu;
pub(crate) mod select_pie;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod session;
pub(crate) mod shape_ui;
pub(crate) mod sheet_annot_ui;
pub(crate) mod sheet_editor;
pub(crate) mod sheet_fields;
pub(crate) mod sheet_leaders;
pub(crate) mod sheet_select;
pub(crate) mod sheets_ui;
pub(crate) mod smart_guides;
pub(crate) mod snap_pie;
pub(crate) mod start_ui;
pub(crate) mod temp_dims_ui;
pub(crate) mod text_ui;
pub(crate) mod type_picker;
pub(crate) mod types_table;
pub(crate) mod typing;
pub(crate) mod underlays_ui;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod update_ui;
pub(crate) mod view;
pub(crate) mod view_align;
pub(crate) mod views_ui;
pub(crate) mod visibility_ui;
pub(crate) mod wall_lines_ui;
pub(crate) mod wall_ui;
