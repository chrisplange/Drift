//! The 3D view: a [`Scene`] of parts, drawn by a [`Renderer`] through the one [`Camera`].
//!
//! Each frame: `camera.set_viewport(rect.size())`, `camera.tick(dt)`, set each wall part's
//! `fade` from [`Camera::see_through`], then `renderer.paint(painter, rect, &scene, &camera,
//! opacity)`. A click is `scene.pick(&camera.ray(pos, rect))`.
//!
//! For an elevation of a room: `Pose::elevation_at(e.origin, dir, view.center, zoom)` is the
//! pose a `View2d` of its drawing matches, and `camera.set_cut(Some((e.origin.extend(0.0),
//! e.look)))` slices away what is in front of the room once the view is flat and square-on.

pub mod camera;
pub mod renderer;
pub mod scene;

pub use camera::{Camera, Pose};
pub use renderer::Renderer;
pub use scene::{Mesh, Part, Ray, Scene};
