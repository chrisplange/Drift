//! Builds per-frame GPU data from world geometry.
//!
//! Everything is computed in `f64` relative to the camera and only converted to `f32` at the
//! end, in physical pixels relative to the canvas centre (y-down). The GPU never sees large
//! world coordinates, which keeps rendering exact at any zoom and any distance from the origin.

use std::f64::consts::TAU;
use std::sync::Arc;

use bytemuck::{Pod, Zeroable};
use drift_core::{
    Bounds, CanvasImage, DVec2, DofState, Emphasis, FillMesh, LineKind, LineType, Shape, SketchItem,
};

use crate::{Camera, Palette};

/// Radii above this many pixels are flattened on the CPU (in `f64`) instead of rendered with the
/// arc SDF, whose `f32` precision degrades for huge radii.
const MAX_SDF_RADIUS_PX: f64 = 16_384.0;
/// Maximum deviation of a flattened curve from the true curve, in physical pixels.
const FLATTEN_TOLERANCE_PX: f64 = drift_core::tolerance::FLATTEN_PX;
/// Extra pixels around the canvas for culling and clipping, so strokes aren't cut at the edge.
const CULL_MARGIN_PX: f64 = 8.0;
/// Minimum on-screen grid spacing, in logical points.
const MIN_GRID_SPACING_PT: f64 = 10.0;

/// Line segment instance. Positions are physical pixels relative to the canvas centre.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct SegmentInstance {
    pub p0: [f32; 2],
    pub p1: [f32; 2],
    pub color: [u8; 4],
    pub half_width: f32,
    /// Dash pattern: `[dash, gap, dot, phase]` in pixels. `dash == 0` means solid.
    pub pattern: [f32; 4],
}

/// Circle / arc / point instance. Positions are physical pixels relative to the canvas centre.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct ArcInstance {
    pub center: [f32; 2],
    /// `[radius, half_width, start_angle, sweep]`. Angles are world-space (counter-clockwise).
    pub params: [f32; 4],
    pub color: [u8; 4],
    pub pattern: [f32; 4],
}

/// A filled-triangle vertex (solid fills and hatch backgrounds). Positions are physical
/// pixels relative to the canvas centre.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct FillVertex {
    pub pos: [f32; 2],
    pub color: [u8; 4],
}

/// A vertex of a picture: where it is (physical pixels relative to the canvas centre), where
/// in the picture (0–1 across and down), and how opaque.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct ImageVertex {
    pub pos: [f32; 2],
    pub uv: [f32; 2],
    pub alpha: f32,
}

/// A picture as this frame draws it: its pixels, and triangles over the part that shows.
#[derive(Clone, Debug)]
pub struct FrameImage {
    pub pixels: Arc<Vec<u8>>,
    pub width: u32,
    pub height: u32,
    pub vertices: Vec<ImageVertex>,
}

/// Uniform block shared by all canvas pipelines. Laid out as `vec4`s for WebGL2 / std140.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub struct Globals {
    /// `[width_px, height_px, srgb_target, 0]`
    pub viewport: [f32; 4],
    /// `[spacing_px, phase_x, phase_y, alpha]`
    pub grid_minor: [f32; 4],
    /// `[spacing_px, phase_x, phase_y, 0]`
    pub grid_major: [f32; 4],
    /// `[origin_x_px, origin_y_px, show_axes, 0]`
    pub axes: [f32; 4],
    pub background: [f32; 4],
    pub minor_color: [f32; 4],
    pub major_color: [f32; 4],
    pub axis_x_color: [f32; 4],
    pub axis_y_color: [f32; 4],
}

/// The canvas being drawn into.
#[derive(Clone, Copy, Debug)]
pub struct Viewport {
    /// Canvas size in physical pixels (may be fractional).
    pub size_px: DVec2,
    pub pixels_per_point: f64,
    /// True if the render target is an sRGB format, so colours must be linearised.
    pub srgb_target: bool,
    /// Use imperial grid steps (fractions of an inch, inches, feet) instead of powers of ten.
    pub imperial_grid: bool,
    /// Auto or fixed grid spacing.
    pub grid: GridSpec,
    /// Draw every curve one device pixel wide, whatever its weight (Revit's thin lines).
    pub thin_lines: bool,
    /// Draw the grid lines.
    pub show_grid: bool,
    /// Draw the x and y axes through the origin.
    pub show_axes: bool,
    /// Show line types' dashes at their printed length for a drawing at 1 : this (world mm
    /// per paper mm), never shorter than the fixed screen pattern; `None`: the fixed screen
    /// pattern.
    pub dash_world: Option<f64>,
}

/// Everything needed to draw one frame of the canvas.
#[derive(Clone, Debug, Default)]
pub struct Frame {
    pub globals: Globals,
    /// Filled triangles, drawn under all curves.
    pub fills: Vec<FillVertex>,
    /// Pictures (underlays'). Those in no group are drawn over the fills and under all
    /// curves, or with groups, beneath them all.
    pub images: Vec<FrameImage>,
    /// Curves drawn under all the others (hatch lines, underlays): arcs and lines are drawn
    /// in separate passes, so order within one list can't keep them below.
    pub under_segments: Vec<SegmentInstance>,
    pub under_arcs: Vec<ArcInstance>,
    pub segments: Vec<SegmentInstance>,
    pub arcs: Vec<ArcInstance>,
    /// Draw groups, bottom first: each a filled area, pictures, and the curves drawn right
    /// over them (hatch lines and outline), as ranges of `fills`, `images`, `arcs` and
    /// `segments`. Each is drawn over every group before it, so a fill covers the curves of
    /// the groups beneath. With no groups, every fill is drawn under every curve.
    pub groups: Vec<GroupRanges>,
}

/// What one draw group covers of a frame's `fills`, `arcs` and `segments`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GroupRanges {
    pub fills: std::ops::Range<u32>,
    pub images: std::ops::Range<u32>,
    pub arcs: std::ops::Range<u32>,
    pub segments: std::ops::Range<u32>,
}

/// A draw group to add to a frame: filled areas, pictures, and the curves drawn right over
/// them.
#[derive(Clone, Copy, Debug, Default)]
pub struct DrawGroup<'a> {
    pub fills: &'a [FillMesh],
    pub images: &'a [CanvasImage],
    pub items: &'a [SketchItem],
    /// More curves, drawn over `items` (lists kept from frame to frame needn't be copied
    /// into one).
    pub more: &'a [SketchItem],
}

/// Grid spacing currently shown, in world units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridInfo {
    pub minor: f64,
    pub major: f64,
}

struct Builder<'a> {
    camera: &'a Camera,
    viewport: Viewport,
    palette: &'a Palette,
    half_size: DVec2,
    frame: Frame,
    /// Pixels per paper mm for line types' printed dashes (`Viewport::dash_world`), if shown.
    px_per_paper: Option<f64>,
}

/// Build the GPU data for one frame.
pub fn build_frame(
    items: &[SketchItem],
    camera: &Camera,
    viewport: Viewport,
    palette: &Palette,
) -> Frame {
    let mut builder = Builder {
        camera,
        viewport,
        palette,
        half_size: viewport.size_px * 0.5 + DVec2::splat(CULL_MARGIN_PX),
        frame: Frame::default(),
        px_per_paper: paper_dash_px(camera, viewport),
    };
    builder.frame.globals = builder.globals();
    for item in items {
        builder.add(item);
    }
    builder.frame
}

/// Pixels per paper mm for line types' printed dashes, when `viewport` shows them.
fn paper_dash_px(camera: &Camera, viewport: Viewport) -> Option<f64> {
    viewport
        .dash_world
        .filter(|n| n.is_finite() && *n > 0.0)
        .map(|n| n * camera.scale * viewport.pixels_per_point)
}

/// Add items' curves and points to `frame`'s `arcs` and `segments`.
fn build_into(
    frame: &mut Frame,
    items: &[SketchItem],
    camera: &Camera,
    viewport: Viewport,
    palette: &Palette,
) {
    let mut builder = Builder {
        camera,
        viewport,
        palette,
        half_size: viewport.size_px * 0.5 + DVec2::splat(CULL_MARGIN_PX),
        frame: std::mem::take(frame),
        px_per_paper: paper_dash_px(camera, viewport),
    };
    for item in items {
        builder.add(item);
    }
    *frame = builder.frame;
}

impl Frame {
    /// Add a draw group: filled areas, then pictures, then curves over them (hatch lines,
    /// outlines), all drawn over every group added before.
    pub fn push_group(
        &mut self,
        group: DrawGroup<'_>,
        camera: &Camera,
        viewport: Viewport,
        palette: &Palette,
    ) {
        let fills = self.fills.len() as u32;
        self.push_fills(group.fills, camera, viewport);
        let images = self.images.len() as u32;
        self.push_images(group.images, camera, viewport);
        let arcs = self.arcs.len() as u32;
        let segments = self.segments.len() as u32;
        build_into(self, group.items, camera, viewport, palette);
        build_into(self, group.more, camera, viewport, palette);
        let mut added = GroupRanges {
            fills: fills..self.fills.len() as u32,
            images: images..self.images.len() as u32,
            arcs: arcs..self.arcs.len() as u32,
            segments: segments..self.segments.len() as u32,
        };
        // After a group of filled areas alone (a drawing full of copies has them in runs),
        // this one draws the same as part of it: fills come first either way.
        match self.groups.last_mut() {
            Some(last)
                if last.images.is_empty() && last.arcs.is_empty() && last.segments.is_empty() =>
            {
                added.fills.start = last.fills.start;
                *last = added;
            }
            _ => self.groups.push(added),
        }
    }

    /// Add curves drawn under all the frame's others (after fills, before the sketch).
    pub fn push_under(
        &mut self,
        items: &[SketchItem],
        camera: &Camera,
        viewport: Viewport,
        palette: &Palette,
    ) {
        let under = build_frame(items, camera, viewport, palette);
        self.under_segments.extend(under.segments);
        self.under_arcs.extend(under.arcs);
    }

    /// Add pictures (drawn over the fills and under the curves, in the order given), each
    /// cut to the canvas as fills are, so far-off corners never reach the GPU.
    pub fn push_images(&mut self, images: &[CanvasImage], camera: &Camera, viewport: Viewport) {
        let ppp = viewport.pixels_per_point;
        let half = viewport.size_px * 0.5 + DVec2::splat(CULL_MARGIN_PX);
        for image in images {
            if image.width == 0 || image.height == 0 || image.opacity <= 0.0 {
                continue;
            }
            let px = image.corners.map(|p| camera.world_to_view(p) * ppp);
            // Where in the picture a point is: solve p = p0 + u·across + v·down.
            let (p0, across, down) = (px[0], px[1] - px[0], px[3] - px[0]);
            let det = across.perp_dot(down);
            if det.abs() < 1e-9 || !det.is_finite() {
                continue;
            }
            let uv = |p: DVec2| {
                let q = p - p0;
                [
                    (q.perp_dot(down) / det) as f32,
                    (across.perp_dot(q) / det) as f32,
                ]
            };
            // (A cropped picture: the part of it to draw, where in the picture as before.)
            let poly = match &image.region {
                Some(region) => {
                    let region: Vec<DVec2> = region
                        .iter()
                        .map(|p| camera.world_to_view(*p) * ppp)
                        .collect();
                    clip_polygon(&region, half)
                }
                None => clip_polygon(&px, half),
            };
            if poly.len() < 3 {
                continue;
            }
            let mut vertices = Vec::with_capacity((poly.len() - 2) * 3);
            for k in 1..poly.len() - 1 {
                for p in [poly[0], poly[k], poly[k + 1]] {
                    vertices.push(ImageVertex {
                        pos: to_f32(p),
                        uv: uv(p),
                        alpha: image.opacity.clamp(0.0, 1.0),
                    });
                }
            }
            self.images.push(FrameImage {
                pixels: image.pixels.clone(),
                width: image.width,
                height: image.height,
                vertices,
            });
        }
    }

    /// Make room for these fills' triangles (as many as they have before any is cut).
    pub fn reserve_fills<'a>(&mut self, meshes: impl Iterator<Item = &'a FillMesh>) {
        self.fills.reserve(meshes.map(|m| m.indices.len()).sum());
    }

    /// Add filled areas (drawn under the curves, in the order given). World coordinates are
    /// made camera-relative in `f64` like everything else, and each triangle is clipped to the
    /// canvas there: one far off screen (or out at 1e150) would otherwise reach the GPU with
    /// vertices beyond `f32`, which can hang it.
    pub fn push_fills(&mut self, meshes: &[FillMesh], camera: &Camera, viewport: Viewport) {
        let ppp = viewport.pixels_per_point;
        let half = viewport.size_px * 0.5 + DVec2::splat(CULL_MARGIN_PX);
        // (One list for every mesh's corners, and none for a triangle all on the canvas: a big
        // drawing has thousands of fills, drawn again every frame, #253.)
        let mut px: Vec<DVec2> = Vec::new();
        for mesh in meshes {
            px.clear();
            px.extend(mesh.vertices.iter().map(|p| camera.world_to_view(*p) * ppp));
            for &[a, b, c] in mesh.indices.as_chunks::<3>().0 {
                let at = |i: u32| px.get(i as usize).copied();
                let (Some(a), Some(b), Some(c)) = (at(a), at(b), at(c)) else {
                    continue;
                };
                let tri = [a, b, c];
                let inside = tri
                    .iter()
                    .all(|p| p.x.abs() <= half.x && p.y.abs() <= half.y);
                let clipped;
                let poly: &[DVec2] = if inside {
                    &tri
                } else {
                    clipped = clip_polygon(&tri, half);
                    &clipped
                };
                // A fan over the (convex) clipped polygon.
                for k in 1..poly.len().saturating_sub(1) {
                    for p in [poly[0], poly[k], poly[k + 1]] {
                        self.fills.push(FillVertex {
                            pos: to_f32(p),
                            color: mesh.color,
                        });
                    }
                }
            }
        }
    }
}

/// Imperial grid steps in inches: (minor, major).
const IMPERIAL_STEPS: [(f64, f64); 9] = [
    (1.0 / 64.0, 1.0 / 8.0),
    (1.0 / 32.0, 1.0 / 4.0),
    (1.0 / 16.0, 1.0),
    (1.0 / 8.0, 1.0),
    (1.0 / 4.0, 1.0),
    (1.0 / 2.0, 6.0),
    (1.0, 12.0),
    (6.0, 60.0),
    (12.0, 120.0),
];

/// Grid spacing for a camera: the smallest step that is at least [`MIN_GRID_SPACING_PT`] on
/// screen. Metric steps are powers of ten (major every 10); imperial steps follow
/// [`IMPERIAL_STEPS`] up to a foot, then powers of ten feet.
pub fn grid_info(camera: &Camera, imperial: bool) -> GridInfo {
    grid_info_for(camera, imperial, GridSpec::Auto)
}

/// How the grid's spacing is chosen.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum GridSpec {
    /// Steps picked from the zoom ([`grid_info`]).
    #[default]
    Auto,
    /// A major square of `spacing` mm split into `divisions` minor steps.
    Fixed { spacing: f64, divisions: u32 },
}

/// Grid spacing for a camera and a [`GridSpec`]. A fixed grid zoomed out too far to show
/// its divisions thins its minor lines by whole factors of the divisions (so they stay on
/// the major lines), then by whole multiples of the major spacing (1, 2, 5, 10, 20, ...)
/// so it never fills the canvas.
pub fn grid_info_for(camera: &Camera, imperial: bool, spec: GridSpec) -> GridInfo {
    let GridSpec::Fixed { spacing, divisions } = spec else {
        return auto_grid(camera, imperial);
    };
    if !(spacing.is_finite() && spacing > 0.0) || divisions == 0 {
        return auto_grid(camera, imperial);
    }
    let min = MIN_GRID_SPACING_PT / camera.scale;
    let n = divisions;
    let step = spacing / f64::from(n);
    if let Some(k) = (1..=n).find(|k| n % k == 0 && step * f64::from(*k) >= min)
        && k < n
    {
        return GridInfo {
            minor: step * f64::from(k),
            major: spacing,
        };
    }
    // Whole multiples of the major spacing: 1, 2, 5, 10, 20, 50, ...
    let mut m = 1.0;
    let mut i = 0;
    while spacing * m < min && m < 1e12 {
        m *= if i % 3 == 1 { 2.5 } else { 2.0 };
        i += 1;
    }
    let minor = spacing * m;
    GridInfo {
        minor,
        major: minor * if n > 1 { f64::from(n) } else { 10.0 },
    }
}

fn auto_grid(camera: &Camera, imperial: bool) -> GridInfo {
    let min = MIN_GRID_SPACING_PT / camera.scale;
    if imperial {
        const INCH: f64 = drift_core::units::MM_PER_INCH;
        if let Some(&(minor, major)) = IMPERIAL_STEPS.iter().find(|(m, _)| m * INCH >= min) {
            return GridInfo {
                minor: minor * INCH,
                major: major * INCH,
            };
        }
        let feet = 10f64.powf((min / (12.0 * INCH)).log10().ceil());
        return GridInfo {
            minor: feet * 12.0 * INCH,
            major: feet * 120.0 * INCH,
        };
    }
    let minor = 10f64.powf(min.log10().ceil());
    GridInfo {
        minor,
        major: minor * 10.0,
    }
}

impl Builder<'_> {
    fn ppp(&self) -> f64 {
        self.viewport.pixels_per_point
    }

    fn to_px(&self, p: DVec2) -> DVec2 {
        self.camera.world_to_view(p) * self.ppp()
    }

    fn scale_px(&self) -> f64 {
        self.camera.scale * self.ppp()
    }

    fn globals(&self) -> Globals {
        let palette = self.palette;
        let scale_px = self.scale_px();
        let grid = grid_info_for(self.camera, self.viewport.imperial_grid, self.viewport.grid);
        let turn = self.camera.turn;
        let center = turn.apply(self.camera.center);
        let phase = |spacing: f64| {
            [
                ((-center.x).rem_euclid(spacing) * scale_px) as f32,
                (center.y.rem_euclid(spacing) * scale_px) as f32,
            ]
        };
        let [minor_x, minor_y] = phase(grid.minor);
        let [major_x, major_y] = phase(grid.major);
        let min_px = MIN_GRID_SPACING_PT * self.ppp();
        let minor_px = grid.minor * scale_px;
        let minor_alpha = ((minor_px - min_px) / (3.0 * min_px)).clamp(0.0, 1.0);
        let origin = self
            .to_px(DVec2::ZERO)
            .clamp(DVec2::splat(-1e7), DVec2::splat(1e7));

        Globals {
            viewport: [
                self.viewport.size_px.x as f32,
                self.viewport.size_px.y as f32,
                if self.viewport.srgb_target { 1.0 } else { 0.0 },
                0.0,
            ],
            grid_minor: [
                minor_px as f32,
                minor_x,
                minor_y,
                if self.viewport.show_grid {
                    minor_alpha as f32
                } else {
                    0.0
                },
            ],
            grid_major: [
                (grid.major * scale_px) as f32,
                major_x,
                major_y,
                if self.viewport.show_grid { 1.0 } else { 0.0 },
            ],
            axes: [
                origin.x as f32,
                origin.y as f32,
                if self.viewport.show_axes { 1.0 } else { 0.0 },
                0.0,
            ],
            background: rgba_f32(palette.background),
            minor_color: rgba_f32(palette.grid_minor),
            major_color: rgba_f32(palette.grid_major),
            // (The model's X runs up the screen in a view turned on its side.)
            axis_x_color: rgba_f32(if turn.is_sideways() {
                palette.axis_y
            } else {
                palette.axis_x
            }),
            axis_y_color: rgba_f32(if turn.is_sideways() {
                palette.axis_x
            } else {
                palette.axis_y
            }),
        }
    }

    fn style(&self, item: &SketchItem) -> ([u8; 4], f64, [f64; 3]) {
        let ppp = self.ppp();
        let p = self.palette;
        let solid = match item.dof {
            DofState::Under => p.under,
            DofState::Over => p.over,
            DofState::Full | DofState::Unknown => p.solid,
        };
        let custom = item.color.map(|[r, g, b]| [r, g, b, 0xff]);
        // A weight is as wide as it prints at the drawing's scale, at this zoom: what a
        // sheet shows of the same drawing, so the two agree (and with the dashes, which go
        // by the same scale). Never thinner than a line with no weight, so zoomed out every
        // line still shows. Where the canvas isn't told the scale, about twice its printed
        // size on a 96 dpi screen. Thin lines draws everything one pixel wide.
        let weighted = if self.viewport.thin_lines {
            0.5 * ppp
        } else if item.weight > 0 {
            let mm = f64::from(item.weight) / 100.0;
            match self.px_per_paper {
                Some(k) => (mm * k / 2.0).max(0.8 * ppp),
                None => (mm * 96.0 / drift_core::units::MM_PER_INCH).max(0.8) * ppp,
            }
        } else {
            0.8 * ppp
        };
        let scale = (weighted / (0.8 * ppp)).max(1.0);
        let fixed = |d: [f64; 3]| [d[0] * ppp * scale, d[1] * ppp * scale, d[2] * ppp * scale];
        let dashes = |line_type: LineType, d: [f64; 3]| match self.px_per_paper {
            Some(k) => paper_pattern(line_type, k, [d[0] * ppp, d[1] * ppp, d[2] * ppp]),
            None => fixed(d),
        };
        let (color, half_width, dash) = match item.kind {
            LineKind::Solid => (
                custom.unwrap_or(solid),
                weighted,
                match item.line_type {
                    LineType::Continuous => [0.0; 3],
                    LineType::Dashed => dashes(LineType::Dashed, [6.0, 3.0, 0.0]),
                    LineType::Hidden => dashes(LineType::Hidden, [3.0, 2.0, 0.0]),
                    LineType::Center => dashes(LineType::Center, [16.0, 3.0, 2.0]),
                    LineType::Phantom => dashes(LineType::Phantom, [16.0, 3.0, -2.0]),
                    // No stroke: only seen picked or hovered (see `add`), as fine dashes.
                    LineType::None => [2.0 * ppp, 3.0 * ppp, 0.0],
                },
            ),
            LineKind::Construction => (
                custom.unwrap_or(p.construction),
                0.5 * ppp,
                [6.0 * ppp, 4.0 * ppp, 0.0],
            ),
            LineKind::Center => (
                custom.unwrap_or(p.center),
                0.5 * ppp,
                [16.0 * ppp, 3.0 * ppp, 2.0 * ppp],
            ),
        };
        // Conflicts show in red whatever the line style.
        let color = if item.dof == DofState::Over {
            p.over
        } else {
            color
        };
        match item.emphasis {
            Emphasis::Normal => (color, half_width, dash),
            Emphasis::Hovered => (p.hover, half_width + 0.5 * ppp, dash),
            Emphasis::Selected => (p.selected, half_width + 0.5 * ppp, dash),
            // (1.5 px wider than the rest of the selection.)
            Emphasis::Active => (p.active, half_width + 1.25 * ppp, dash),
            Emphasis::Preview => (p.preview, half_width, dash),
            Emphasis::Remove => (p.over, half_width + 0.7 * ppp, [5.0 * ppp, 3.0 * ppp, 0.0]),
        }
    }

    fn point_style(&self, item: &SketchItem) -> ([u8; 4], f64) {
        let ppp = self.ppp();
        let p = self.palette;
        let state = match item.dof {
            DofState::Under => Some(p.under),
            DofState::Over => Some(p.over),
            DofState::Full => Some(p.solid),
            DofState::Unknown => None,
        };
        let (color, radius) = if item.vertex {
            (state.unwrap_or(p.solid), 2.25 * ppp)
        } else {
            (state.unwrap_or(p.point), 2.75 * ppp)
        };
        match item.emphasis {
            Emphasis::Normal => (color, radius),
            Emphasis::Hovered => (p.point_hover, 4.0 * ppp),
            Emphasis::Selected => (p.selected, 3.5 * ppp),
            Emphasis::Active => (p.active, 4.25 * ppp),
            Emphasis::Preview => (p.preview, radius),
            Emphasis::Remove => (p.over, radius),
        }
    }

    fn add(&mut self, item: &SketchItem) {
        // A curve without a stroke shows only while picked, hovered or in conflict.
        if item.line_type == LineType::None
            && item.kind == LineKind::Solid
            && item.emphasis == Emphasis::Normal
            && item.dof != DofState::Over
        {
            return;
        }
        let (color, half_width, dash) = self.style(item);
        match item.shape {
            Shape::Point(p) if item.marker && item.emphasis == Emphasis::Normal => {
                // A small muted cross in the construction colour (#501).
                let c = self.to_px(p);
                if self.visible(c, DVec2::ZERO) {
                    let ppp = self.ppp();
                    let r = 3.0 * ppp;
                    let color = if item.dof == DofState::Over {
                        self.palette.over
                    } else {
                        self.palette.construction
                    };
                    for d in [DVec2::new(r, r), DVec2::new(r, -r)] {
                        self.add_segment(c - d, c + d, color, 0.5 * ppp, [0.0; 3], 0.0);
                    }
                }
            }
            Shape::Point(p) => {
                let c = self.to_px(p);
                if self.visible(c, DVec2::ZERO) {
                    let (color, radius) = self.point_style(item);
                    if item.emphasis == Emphasis::Hovered {
                        // A ring around the lit-up point, so it reads at a glance.
                        let ppp = self.ppp();
                        self.frame.arcs.push(ArcInstance {
                            center: to_f32(c),
                            params: [
                                (radius + 2.5 * ppp) as f32,
                                (0.9 * ppp) as f32,
                                0.0,
                                TAU as f32,
                            ],
                            color: self.palette.selected,
                            pattern: [0.0; 4],
                        });
                    }
                    self.frame.arcs.push(ArcInstance {
                        center: to_f32(c),
                        params: [0.0, radius as f32, 0.0, TAU as f32],
                        color,
                        pattern: [0.0; 4],
                    });
                }
            }
            Shape::Line { a, b } => {
                self.add_segment(self.to_px(a), self.to_px(b), color, half_width, dash, 0.0);
            }
            Shape::Circle { center, radius } => {
                self.add_arc(center, radius, 0.0, TAU, color, half_width, dash);
            }
            Shape::Arc {
                center,
                radius,
                start,
                sweep,
            } => {
                let (start, sweep) = if sweep < 0.0 {
                    (start + sweep, -sweep)
                } else {
                    (start, sweep)
                };
                self.add_arc(
                    center,
                    radius,
                    start + self.camera.turn.radians(),
                    sweep.min(TAU),
                    color,
                    half_width,
                    dash,
                );
            }
            Shape::Ellipse { .. } | Shape::Bezier { .. } => {
                // Flattened to within a tenth of a pixel at this zoom.
                let b = item.shape.bounds();
                let (lo, hi) = (self.to_px(b.min), self.to_px(b.max));
                let mid = (lo + hi) * 0.5;
                if !self.visible(mid, (hi - lo).abs() * 0.5 + DVec2::splat(half_width)) {
                    return;
                }
                let pts = item.shape.flatten(FLATTEN_TOLERANCE_PX / self.scale_px());
                let mut distance = 0.0;
                for w in pts.windows(2) {
                    let (a, b) = (self.to_px(w[0]), self.to_px(w[1]));
                    self.add_segment(a, b, color, half_width, dash, distance);
                    distance += a.distance(b);
                }
            }
        }
    }

    fn visible(&self, center: DVec2, half_extent: DVec2) -> bool {
        let lo = center - half_extent;
        let hi = center + half_extent;
        hi.x >= -self.half_size.x
            && lo.x <= self.half_size.x
            && hi.y >= -self.half_size.y
            && lo.y <= self.half_size.y
    }

    /// Add a segment in pixel space, clipped to the canvas. `distance` is how far along the
    /// original curve `a` lies, so dash patterns stay continuous across clipping and flattening.
    fn add_segment(
        &mut self,
        a: DVec2,
        b: DVec2,
        color: [u8; 4],
        half_width: f64,
        dash: [f64; 3],
        distance: f64,
    ) {
        let Some((t0, t1)) = clip_segment(a, b, self.half_size) else {
            return;
        };
        let d = b - a;
        let p0 = a + d * t0;
        let p1 = a + d * t1;
        self.frame.segments.push(SegmentInstance {
            p0: to_f32(p0),
            p1: to_f32(p1),
            color,
            half_width: half_width as f32,
            pattern: pattern(dash, distance + d.length() * t0),
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn add_arc(
        &mut self,
        center: DVec2,
        radius: f64,
        start: f64,
        sweep: f64,
        color: [u8; 4],
        half_width: f64,
        dash: [f64; 3],
    ) {
        let c = self.to_px(center);
        let r = radius * self.scale_px();
        if !self.visible(c, DVec2::splat(r + half_width)) {
            return;
        }
        if r <= MAX_SDF_RADIUS_PX {
            self.frame.arcs.push(ArcInstance {
                center: to_f32(c),
                params: [
                    r as f32,
                    half_width as f32,
                    start.rem_euclid(TAU) as f32,
                    sweep as f32,
                ],
                color,
                pattern: pattern(dash, 0.0),
            });
            return;
        }

        // Huge radius: only a sliver is on screen. Find the angular window that can intersect
        // the canvas and flatten just that part, in f64.
        let view_radius = self.half_size.length();
        let dist = c.length();
        if (dist - r).abs() > view_radius {
            return;
        }
        let cos_half =
            ((dist * dist + r * r - view_radius * view_radius) / (2.0 * dist * r)).clamp(-1.0, 1.0);
        let half_window = cos_half.acos();
        // Direction from the arc centre to the canvas centre. The pixel-space vector is `-c`;
        // flipping y gives world orientation (y-up).
        let towards_view = c.y.atan2(-c.x);
        let window_start = (towards_view - half_window - start).rem_euclid(TAU);
        let window_len = 2.0 * half_window;

        for offset in [0.0, -TAU] {
            let lo = (window_start + offset).max(0.0);
            let hi = (window_start + offset + window_len).min(sweep);
            if hi <= lo {
                continue;
            }
            let n = drift_core::shape::arc_segments(r, hi - lo, FLATTEN_TOLERANCE_PX);
            let at = |t: f64| {
                let angle = start + t;
                c + r * DVec2::new(angle.cos(), -angle.sin())
            };
            let mut prev = at(lo);
            for i in 1..=n {
                let t = lo + (hi - lo) * i as f64 / n as f64;
                let next = at(t);
                let t_prev = lo + (hi - lo) * (i - 1) as f64 / n as f64;
                self.add_segment(prev, next, color, half_width, dash, t_prev * r);
                prev = next;
            }
        }
    }
}

/// Sutherland–Hodgman clip of a polygon against the box `[-half, half]`. Empty when nothing
/// of it is inside, or a corner isn't finite. A convex polygon stays convex; a concave one
/// may gain zero-width bridges along the box's edges, which fill nothing.
pub fn clip_polygon(poly: &[DVec2], half: DVec2) -> Vec<DVec2> {
    if poly.iter().any(|p| !p.is_finite()) {
        return Vec::new();
    }
    let mut out = poly.to_vec();
    // Each edge of the box as (axis, sign): keep `sign * p[axis] <= half[axis]`.
    for (axis, sign) in [(0, 1.0), (0, -1.0), (1, 1.0), (1, -1.0)] {
        let input = std::mem::take(&mut out);
        let Some(&last) = input.last() else {
            break;
        };
        let d = |p: DVec2| sign * p[axis] - half[axis];
        let mut prev = last;
        for &p in &input {
            let (dp, dq) = (d(prev), d(p));
            if dq <= 0.0 {
                if dp > 0.0 {
                    out.push(prev + (p - prev) * (dp / (dp - dq)));
                }
                out.push(p);
            } else if dp <= 0.0 {
                out.push(prev + (p - prev) * (dp / (dp - dq)));
            }
            prev = p;
        }
    }
    out
}

/// Clip of segment `a`→`b` against the box `[-half, half]`: the parameter range that
/// remains visible.
fn clip_segment(a: DVec2, b: DVec2, half: DVec2) -> Option<(f64, f64)> {
    Bounds::from_center_half_size(DVec2::ZERO, half).clip_segment(a, b)
}

/// A line type's printed pattern (`[dash, gap, dot]` as [`pattern`] takes it; a negative dot
/// is two dots) at `px_per_paper` pixels per paper mm, or `floor` (the fixed screen pattern)
/// when that would be shorter on screen.
fn paper_pattern(line_type: LineType, px_per_paper: f64, floor: [f64; 3]) -> [f64; 3] {
    let p = line_type.paper_dashes();
    let at = |i: usize| p.get(i).copied().unwrap_or(0.0) * px_per_paper;
    let paper = match line_type {
        LineType::Dashed | LineType::Hidden => [at(0), at(1), 0.0],
        LineType::Center => [at(0), at(1), at(2)],
        LineType::Phantom => [at(0), at(1), -at(2)],
        _ => return floor,
    };
    if paper[0] < floor[0] { floor } else { paper }
}

fn pattern(dash: [f64; 3], distance: f64) -> [f32; 4] {
    let [long, gap, dot] = dash;
    if long <= 0.0 {
        return [0.0; 4];
    }
    let period = if dot > 0.0 {
        long + 2.0 * gap + dot
    } else {
        long + gap
    };
    [
        long as f32,
        gap as f32,
        dot as f32,
        distance.rem_euclid(period) as f32,
    ]
}

fn to_f32(p: DVec2) -> [f32; 2] {
    [p.x as f32, p.y as f32]
}

fn rgba_f32(c: [u8; 4]) -> [f32; 4] {
    c.map(|v| f32::from(v) / 255.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn viewport() -> Viewport {
        Viewport {
            size_px: DVec2::new(800.0, 600.0),
            pixels_per_point: 1.0,
            srgb_target: false,
            imperial_grid: false,
            grid: GridSpec::Auto,
            thin_lines: false,
            show_grid: true,
            show_axes: true,
            dash_world: None,
        }
    }

    #[test]
    fn imperial_grid_uses_inch_fractions_and_feet() {
        for scale in [1e-4, 0.05, 0.37, 4.0, 123.0, 1e6] {
            let camera = Camera {
                turn: Default::default(),
                center: DVec2::ZERO,
                scale,
            };
            let grid = grid_info(&camera, true);
            assert!(grid.minor * scale >= MIN_GRID_SPACING_PT - 1e-9 || grid.minor == 25.4 / 64.0);
            assert!(grid.major > grid.minor);
            // Every step is a whole number of 1/64 inches.
            let n = grid.minor / 25.4 * 64.0;
            assert!((n - n.round()).abs() < 1e-6, "{}", grid.minor);
        }
        let camera = Camera {
            turn: Default::default(),
            center: DVec2::ZERO,
            scale: 1.0,
        };
        assert_eq!(grid_info(&camera, true).minor, 12.7); // 1/2"
    }

    /// A line's weight is as wide on the canvas as it prints at the drawing's scale, at the
    /// canvas's zoom (as a sheet shows it); zoomed out it is never thinner than a line with
    /// no weight; and thin lines has every line one pixel wide.
    #[test]
    fn weights_are_as_wide_as_they_print_at_the_zoom() {
        let line = SketchItem::new(drift_core::Shape::Line {
            a: DVec2::new(-100.0, 0.0),
            b: DVec2::new(100.0, 0.0),
        })
        .with_look(None, 50, LineType::Continuous);
        let half = |scale: f64, viewport: Viewport| {
            let camera = Camera {
                turn: Default::default(),
                center: DVec2::ZERO,
                scale,
            };
            let frame = build_frame(
                std::slice::from_ref(&line),
                &camera,
                viewport,
                &Palette::dark(),
            );
            f64::from(frame.segments[0].half_width)
        };
        let at = |n: f64| Viewport {
            dash_world: Some(n),
            ..viewport()
        };
        // 1:10 at 2 points per model mm: a paper mm is 20 points, so 0.5 mm is 10 wide.
        assert!((half(2.0, at(10.0)) - 5.0).abs() < 1e-4);
        // Twice the zoom, twice as wide; a retina screen has twice the pixels.
        assert!((half(4.0, at(10.0)) - 10.0).abs() < 1e-4);
        let retina = Viewport {
            pixels_per_point: 2.0,
            ..at(10.0)
        };
        assert!((half(2.0, retina) - 10.0).abs() < 1e-4);
        // Zoomed far out: as a line with no weight.
        assert!((half(0.001, at(10.0)) - 0.8).abs() < 1e-4);
        let thin = Viewport {
            thin_lines: true,
            ..at(10.0)
        };
        assert!((half(4.0, thin) - 0.5).abs() < 1e-4);
        // Not told the scale: twice its printed size at 96 dpi, at any zoom.
        let fixed = 0.5 * 96.0 / 25.4;
        assert!((half(2.0, viewport()) - fixed).abs() < 1e-4);
        assert!((half(40.0, viewport()) - fixed).abs() < 1e-4);
    }

    /// With annotations at print size, a dashed line's dashes are as long on screen as they
    /// print for the drawing scale (4 mm dashes, 1.5 mm gaps at 1 : n), never shorter than
    /// the fixed screen pattern; without, the fixed pattern.
    #[test]
    fn dashes_at_print_size_follow_the_drawing_scale() {
        let line = SketchItem::new(drift_core::Shape::Line {
            a: DVec2::new(-100.0, 0.0),
            b: DVec2::new(100.0, 0.0),
        })
        .with_look(None, 0, LineType::Dashed);
        let dash = |scale: f64, dash_world: Option<f64>| {
            let camera = Camera {
                turn: Default::default(),
                center: DVec2::ZERO,
                scale,
            };
            let frame = build_frame(
                std::slice::from_ref(&line),
                &camera,
                Viewport {
                    dash_world,
                    ..viewport()
                },
                &Palette::dark(),
            );
            frame.segments[0].pattern
        };
        // 1:50 at 0.1 points per mm: a 4 mm dash is 200 mm, 20 points; its gap 7.5.
        let p = dash(0.1, Some(50.0));
        assert!(
            (p[0] - 20.0).abs() < 1e-4 && (p[1] - 7.5).abs() < 1e-4,
            "{p:?}"
        );
        // Zoomed out so that would be shorter than the screen's 6-point dashes: those.
        let p = dash(0.01, Some(50.0));
        assert!(
            (p[0] - 6.0).abs() < 1e-4 && (p[1] - 3.0).abs() < 1e-4,
            "{p:?}"
        );
        // Off: the screen's pattern at any zoom.
        assert_eq!(dash(0.1, None)[..2], [6.0, 3.0]);
        assert_eq!(dash(10.0, None)[..2], [6.0, 3.0]);
    }

    /// A fill far bigger than `f32` reaches the GPU cut to the canvas, with finite corners
    /// (issue #82: a 1e150 fill hung the GPU).
    #[test]
    fn huge_fill_is_clipped_to_the_canvas() {
        let camera = Camera {
            turn: Default::default(),
            center: DVec2::new(1e150 * 0.5, 0.0),
            scale: 1.0,
        };
        let mesh = FillMesh {
            vertices: vec![
                DVec2::ZERO,
                DVec2::new(1e150, 0.0),
                DVec2::new(1e150, 1e150),
                DVec2::new(0.0, 1e150),
            ],
            indices: vec![0, 1, 2, 0, 2, 3],
            color: [255; 4],
        };
        let mut frame = Frame::default();
        frame.push_fills(&[mesh], &camera, viewport());
        assert!(!frame.fills.is_empty());
        assert_eq!(frame.fills.len() % 3, 0);
        for v in &frame.fills {
            assert!(
                v.pos[0].abs() <= 410.0 && v.pos[1].abs() <= 310.0,
                "{:?}",
                v.pos
            );
        }
        // Wholly off screen, or not finite: nothing.
        let mut frame = Frame::default();
        let far = FillMesh {
            vertices: vec![
                DVec2::splat(1e300),
                DVec2::new(f64::INFINITY, 0.0),
                DVec2::ZERO,
            ],
            indices: vec![0, 1, 2],
            color: [255; 4],
        };
        frame.push_fills(&[far], &camera, viewport());
        assert!(frame.fills.is_empty());
    }

    #[test]
    fn clip_triangle_inside_is_kept() {
        let tri = [DVec2::ZERO, DVec2::new(1.0, 0.0), DVec2::new(0.0, 1.0)];
        assert_eq!(clip_polygon(&tri, DVec2::splat(10.0)), tri.to_vec());
    }

    #[test]
    fn clip_keeps_inside_segment() {
        let half = DVec2::new(10.0, 10.0);
        assert_eq!(
            clip_segment(DVec2::new(-1.0, 0.0), DVec2::new(1.0, 0.0), half),
            Some((0.0, 1.0))
        );
    }

    #[test]
    fn clip_trims_long_segment() {
        let half = DVec2::new(10.0, 10.0);
        let (t0, t1) = clip_segment(DVec2::new(-30.0, 0.0), DVec2::new(30.0, 0.0), half).unwrap();
        assert!((t0 - 20.0 / 60.0).abs() < 1e-12);
        assert!((t1 - 40.0 / 60.0).abs() < 1e-12);
    }

    #[test]
    fn clip_rejects_outside_segment() {
        let half = DVec2::new(10.0, 10.0);
        assert_eq!(
            clip_segment(DVec2::new(-30.0, 20.0), DVec2::new(30.0, 20.0), half),
            None
        );
    }

    #[test]
    fn far_from_origin_geometry_is_exact_in_pixels() {
        // A 1 µm line a kilometre from the origin, zoomed in so it spans 100 px.
        let a = DVec2::new(1.0e6, 1.0e6);
        let b = a + DVec2::new(0.001, 0.0);
        let camera = Camera {
            turn: Default::default(),
            center: (a + b) * 0.5,
            scale: 100_000.0,
        };
        let items = [SketchItem::new(Shape::Line { a, b })];
        let frame = build_frame(&items, &camera, viewport(), &Palette::dark());
        let seg = frame.segments[0];
        assert!((seg.p0[0] + 50.0).abs() < 1e-3, "{:?}", seg.p0);
        assert!((seg.p1[0] - 50.0).abs() < 1e-3, "{:?}", seg.p1);
    }

    #[test]
    fn huge_circle_is_flattened_and_stays_on_the_curve() {
        // Zoomed far into the top of a 1 m circle: radius is ~1e8 px.
        let radius = 1000.0;
        let camera = Camera {
            turn: Default::default(),
            center: DVec2::new(0.0, radius),
            scale: 100_000.0,
        };
        let items = [SketchItem::new(Shape::Circle {
            center: DVec2::ZERO,
            radius,
        })];
        let frame = build_frame(&items, &camera, viewport(), &Palette::dark());
        assert!(frame.arcs.is_empty());
        assert!(!frame.segments.is_empty());
        let r_px = radius * camera.scale;
        for seg in &frame.segments {
            for p in [seg.p0, seg.p1] {
                // The circle passes through the canvas centre; in pixel space its centre is at
                // (0, r_px) (y-down), so every vertex must lie on that circle.
                let d = DVec2::new(f64::from(p[0]), f64::from(p[1]) - r_px).length();
                assert!((d - r_px).abs() < 0.5, "off curve by {}", d - r_px);
            }
        }
        // Covers the full canvas width.
        let min_x = frame
            .segments
            .iter()
            .map(|s| s.p0[0].min(s.p1[0]))
            .fold(f32::MAX, f32::min);
        let max_x = frame
            .segments
            .iter()
            .map(|s| s.p0[0].max(s.p1[0]))
            .fold(f32::MIN, f32::max);
        assert!(min_x <= -400.0 && max_x >= 400.0, "{min_x}..{max_x}");
    }

    #[test]
    fn offscreen_shapes_are_culled() {
        let camera = Camera::default();
        let items = [
            SketchItem::new(Shape::Circle {
                center: DVec2::new(1.0e4, 0.0),
                radius: 1.0,
            }),
            SketchItem::new(Shape::Line {
                a: DVec2::new(1.0e4, 0.0),
                b: DVec2::new(1.0e4, 10.0),
            }),
        ];
        let frame = build_frame(&items, &camera, viewport(), &Palette::dark());
        assert!(frame.arcs.is_empty() && frame.segments.is_empty());
    }

    #[test]
    fn fixed_grid_shows_divisions_then_thins_by_whole_multiples() {
        let spec = GridSpec::Fixed {
            spacing: 600.0,
            divisions: 4,
        };
        let at = |scale: f64| {
            let camera = Camera {
                scale,
                ..Camera::default()
            };
            grid_info_for(&camera, false, spec)
        };
        assert_eq!(
            at(1.0),
            GridInfo {
                minor: 150.0,
                major: 600.0
            }
        );
        // 150 mm is under 10 pt at 0.05; 300 mm (two divisions) isn't.
        assert_eq!(
            at(0.05),
            GridInfo {
                minor: 300.0,
                major: 600.0
            }
        );
        for k in 1..60 {
            let scale = 0.05 * 0.8f64.powi(k);
            let grid = at(scale);
            assert!(grid.minor * scale >= MIN_GRID_SPACING_PT);
            let m = grid.minor / 600.0;
            assert!(m >= 0.25 && (m.fract() == 0.0 || m == 0.5), "{m}");
            assert!((grid.major / grid.minor).fract() == 0.0);
        }
    }

    #[test]
    fn grid_spacing_is_power_of_ten_and_large_enough() {
        for scale in [1e-4, 0.37, 4.0, 123.0, 1e6] {
            let camera = Camera {
                turn: Default::default(),
                center: DVec2::ZERO,
                scale,
            };
            let grid = grid_info(&camera, false);
            let on_screen = grid.minor * scale;
            assert!(on_screen >= MIN_GRID_SPACING_PT - 1e-9);
            assert!(on_screen < MIN_GRID_SPACING_PT * 10.0 + 1e-9);
            assert!((grid.minor.log10() - grid.minor.log10().round()).abs() < 1e-9);
        }
    }

    /// Stacked draw groups: each group covers just its own fills and curves, in order, and a
    /// frame built the plain way has none.
    #[test]
    fn draw_groups_cover_their_own_fills_and_curves() {
        let camera = Camera::default();
        let palette = Palette::light();
        let square = FillMesh {
            vertices: vec![
                DVec2::ZERO,
                DVec2::new(10.0, 0.0),
                DVec2::new(10.0, 10.0),
                DVec2::new(0.0, 10.0),
            ],
            indices: vec![0, 1, 2, 0, 2, 3],
            color: [255; 4],
        };
        let line = SketchItem::new(Shape::Line {
            a: DVec2::ZERO,
            b: DVec2::new(10.0, 10.0),
        });
        let circle = SketchItem::new(Shape::Circle {
            center: DVec2::ZERO,
            radius: 5.0,
        });
        let mut frame = Frame::default();
        let group = |fills, items| DrawGroup {
            fills,
            items,
            ..DrawGroup::default()
        };
        let lines = [line, line];
        let circles = [circle];
        let squares = [square];
        frame.push_group(group(&squares, &lines), &camera, viewport(), &palette);
        frame.push_group(group(&[], &circles), &camera, viewport(), &palette);
        frame.push_group(group(&squares, &[]), &camera, viewport(), &palette);
        // (Fills alone, then more: one group, drawn the same.)
        frame.push_group(group(&squares, &[]), &camera, viewport(), &palette);
        let [a, b, c] = frame.groups.as_slice() else {
            panic!("three groups");
        };
        assert_eq!(
            (a.fills.clone(), a.arcs.clone(), a.segments.clone()),
            (0..6, 0..0, 0..2)
        );
        assert_eq!(
            (b.fills.clone(), b.arcs.clone(), b.segments.clone()),
            (6..6, 0..1, 2..2)
        );
        assert_eq!(
            (c.fills.clone(), c.arcs.clone(), c.segments.clone()),
            (6..18, 1..1, 2..2)
        );
        assert_eq!(frame.fills.len(), 18);
        assert!(
            build_frame(&[line], &camera, viewport(), &palette)
                .groups
                .is_empty()
        );
    }
}
