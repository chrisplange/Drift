//! Editing a Drift drawing without a window: the [`editor::Editor`] (one editing session on one
//! document, with its undo history and caches), the edits that hang off it, and the drawing
//! [`tools`], which turn gestures into edits. Nothing here depends on egui, eframe or the GPU;
//! the app (drift-app) draws what the editor holds and feeds the tools its input.

#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unreachable,
    clippy::todo,
    clippy::unimplemented
)]

pub mod align;
#[cfg(test)]
mod areas_props;
pub mod array_copies;
#[cfg(test)]
mod array_copies_tests;
pub mod array_dims;
#[cfg(test)]
mod array_dims_tests;
#[cfg(test)]
mod array_grid_tests;
mod array_kinds;
#[cfg(test)]
mod array_kinds_tests;
#[cfg(test)]
mod array_path_tests;
#[cfg(test)]
mod array_ties_tests;
pub mod arrays;
#[cfg(test)]
mod arrays_tests;
mod block_dims;
pub mod block_files;
pub mod blocks;
pub mod build;
pub mod categories;
pub mod checker;
pub mod clipboard;
pub mod combine;
pub mod combs;
pub mod continuity;
pub mod curves;
pub mod dimension_rows;
pub mod distribute;
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unreachable,
    clippy::todo,
    clippy::unimplemented,
    reason = "solver-tier files: their sites are fixed in their own solver PR (#442)"
)]
#[cfg(test)]
mod drag_props;
pub mod editor;
#[cfg(test)]
mod fill_tests;
pub mod fills;
pub mod find_text;
pub mod fonts;
pub mod frame_items;
pub mod grids;
pub mod guides;
pub mod heights;
#[cfg(test)]
mod heights_tests;
pub mod keynotes;
pub mod labels;
pub mod legends;
pub mod library;
pub mod match_props;
pub mod measure;
pub mod model_marks;
#[cfg(test)]
mod model_marks_tests;
#[cfg(test)]
mod model_section_tests;
pub mod model_sights;
#[cfg(test)]
mod model_sights_tests;
pub mod model_views;
#[cfg(test)]
mod model_views_tests;
pub mod modify;
pub mod named_styles;
pub mod objects;
pub mod offsets;
#[cfg(test)]
mod offsets_tests;
pub mod on_fill;
pub mod opening_dims;
pub mod openings;
#[cfg(test)]
mod openings_props;
pub mod outline;
pub mod parametric;
#[cfg(test)]
mod perf_big;
#[cfg(test)]
mod perf_tests;
pub mod pick_cycle;
pub mod picks;
pub mod picks_at;
pub mod point_angles;
pub mod prefs;
pub mod rooms;
pub mod sandbox;
pub mod sheet_annotations;
pub mod sheet_copies;
pub mod sheet_leaders;
pub mod simplify;
pub mod stack;
pub mod sweeps;
pub mod symmetry;
pub mod tags;
pub mod temp_dims;
#[cfg(any(test, feature = "test-support"))]
#[allow(
    clippy::unwrap_used,
    reason = "test-only fixtures (also built for drift-app's tests): a bad one should fail loudly"
)]
pub mod test_sketches;
pub mod texts;
mod tips;
pub mod tools;
pub mod trace;
pub mod transform;
mod trial;
pub mod trim_handles;
pub mod trim_profiles;
pub mod underlays;
pub mod view_things;
pub mod view_turn;
pub mod views;
pub mod walls;
pub mod walls_from_lines;
#[cfg(test)]
mod walls_props;
pub mod weld;
