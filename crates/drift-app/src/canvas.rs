//! Bridges the egui UI and [`drift_render::CanvasRenderer`] through an egui-wgpu paint callback.

use drift_core::{CanvasImage, DVec2, FillMesh, SketchItem};
use drift_render::{Camera, CanvasRenderer, DrawGroup, Frame, Palette, Viewport, build_frame};
use eframe::egui;
use eframe::egui_wgpu::{self, wgpu};

/// Creates per-frame canvas callbacks. The GPU renderer itself lives in egui-wgpu's callback
/// resources so it can be reached from the render thread.
/// How the canvas is drawn this frame.
/// What the canvas draws. With no `groups`: curves under everything (hatch lines,
/// underlays), the sketch's curves on top, filled areas (beneath both), and underlays'
/// pictures (over the fills, under the curves). With `groups` (fills stacked, in the
/// drawing's [stack](drift_edit::stack)): `images` (pictures beneath the drawing), then `under`,
/// then `fills`, then each group over the last, then `items` on top.
pub struct CanvasContent<'a> {
    /// (In runs, drawn one after another.)
    pub under: &'a [&'a [SketchItem]],
    pub items: &'a [SketchItem],
    pub fills: &'a [FillMesh],
    pub images: &'a [CanvasImage],
    pub groups: &'a [DrawGroup<'a>],
}

#[derive(Clone, Copy, Debug, Default)]
pub struct CanvasOptions {
    pub dark_mode: bool,
    pub imperial_grid: bool,
    pub grid: drift_render::GridSpec,
    pub thin_lines: bool,
    pub show_grid: bool,
    pub show_axes: bool,
    /// Dashes at their printed length for a drawing at 1 : this (see
    /// `drift_render::Viewport::dash_world`).
    pub dash_world: Option<f64>,
}

pub struct CanvasPainter {
    srgb_target: bool,
}

impl CanvasPainter {
    pub fn install(render_state: &egui_wgpu::RenderState) -> Self {
        let renderer = CanvasRenderer::new(&render_state.device, render_state.target_format);
        render_state
            .renderer
            .write()
            .callback_resources
            .insert(renderer);
        Self {
            srgb_target: render_state.target_format.is_srgb(),
        }
    }

    pub fn callback(
        &self,
        rect: egui::Rect,
        pixels_per_point: f64,
        content: CanvasContent<'_>,
        camera: &Camera,
        options: CanvasOptions,
    ) -> egui::PaintCallback {
        let CanvasContent {
            under,
            items,
            fills,
            images,
            groups,
        } = content;
        let palette = Palette::themed(options.dark_mode);
        let viewport = Viewport {
            size_px: DVec2::new(f64::from(rect.width()), f64::from(rect.height()))
                * pixels_per_point,
            pixels_per_point,
            srgb_target: self.srgb_target,
            imperial_grid: options.imperial_grid,
            grid: options.grid,
            thin_lines: options.thin_lines,
            show_grid: options.show_grid,
            show_axes: options.show_axes,
            dash_world: options.dash_world,
        };
        let mut frame = build_frame(
            if groups.is_empty() { items } else { &[] },
            camera,
            viewport,
            &palette,
        );
        // (Room for every fill's triangles at once: a big drawing has millions of them, and
        // making room bit by bit copied them over and over, #253.)
        let in_groups = groups.iter().flat_map(|g| g.fills);
        frame.reserve_fills(fills.iter().chain(in_groups));
        // (Pictures in no group: beneath the groups, or over the fills without them.)
        frame.push_images(images, camera, viewport);
        if groups.is_empty() {
            frame.push_fills(fills, camera, viewport);
        } else {
            let group = |fills, items| DrawGroup {
                fills,
                items,
                ..DrawGroup::default()
            };
            frame.push_group(group(fills, &[]), camera, viewport, &palette);
            for g in groups {
                frame.push_group(*g, camera, viewport, &palette);
            }
            frame.push_group(group(&[], items), camera, viewport, &palette);
        }
        for run in under {
            frame.push_under(run, camera, viewport, &palette);
        }
        egui_wgpu::Callback::new_paint_callback(rect, CanvasCallback { frame })
    }
}

struct CanvasCallback {
    frame: Frame,
}

impl egui_wgpu::CallbackTrait for CanvasCallback {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _screen_descriptor: &egui_wgpu::ScreenDescriptor,
        _egui_encoder: &mut wgpu::CommandEncoder,
        resources: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        if let Some(renderer) = resources.get_mut::<CanvasRenderer>() {
            renderer.prepare(device, queue, &self.frame);
        }
        Vec::new()
    }

    fn paint(
        &self,
        info: egui::PaintCallbackInfo,
        pass: &mut wgpu::RenderPass<'static>,
        resources: &egui_wgpu::CallbackResources,
    ) {
        let Some(renderer) = resources.get::<CanvasRenderer>() else {
            return;
        };
        // egui sets an integer-rounded viewport. Replace it with the exact fractional canvas
        // rectangle so pixel positions computed on the CPU land exactly where intended.
        let ppp = info.pixels_per_point;
        let [screen_w, screen_h] = info.screen_size_px.map(|v| v as f32);
        let x = (info.viewport.min.x * ppp).clamp(0.0, screen_w);
        let y = (info.viewport.min.y * ppp).clamp(0.0, screen_h);
        let w = (info.viewport.width() * ppp).min(screen_w - x);
        let h = (info.viewport.height() * ppp).min(screen_h - y);
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        pass.set_viewport(x, y, w, h, 0.0, 1.0);
        renderer.paint(pass);
    }
}
