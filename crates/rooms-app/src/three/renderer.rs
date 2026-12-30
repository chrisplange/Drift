//! Draws a [`Scene`] with wgpu, as a clean architectural model: flat colours under a soft
//! sky-and-ground light and one key light, thin dark lines on the edges, on warm paper.
//!
//! The picture is drawn off screen (colour and depth, 4× multisampled), resolved to a texture
//! egui knows, and shown as an image filling a rect: [`Renderer::paint`]. Being an image, the
//! view can be tinted to cross-fade with a 2D drawing painted over the same rect.

use std::num::NonZeroU64;

use eframe::egui::{self, Color32, Rect, Vec2};
use eframe::egui_wgpu::{self, wgpu};
use glam::DVec3;

use super::camera::Camera;
use super::scene::Scene;

const SAMPLES: u32 = 4;
/// egui samples its textures as they are stored and blends in gamma space, so the picture is
/// stored sRGB-encoded in a plain format: the shader lights in linear light and encodes.
const COLOR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

/// How the model is lit and inked. Colours are sRGB, 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    /// The paper behind everything.
    pub background: [f32; 3],
    /// The edge lines: colour and strength.
    pub edge: [f32; 4],
    /// Their width, points.
    pub edge_width: f32,
    /// The light every face gets when it faces straight up (the sky) and straight down (the
    /// ground): faces in between get a blend. Set both to 1 and `key` to 0 for no shading.
    pub sky: f32,
    pub ground: f32,
    /// What the key light adds to a face square to it.
    pub key: f32,
    /// The way to the key light.
    pub key_from: [f32; 3],
}

impl Default for Look {
    fn default() -> Self {
        Self {
            background: [0.965, 0.957, 0.937],
            edge: [0.13, 0.12, 0.11, 0.9],
            edge_width: 1.2,
            sky: 0.80,
            ground: 0.60,
            key: 0.28,
            // From the south-west, high: the plan's top and left, as drawings are lit.
            key_from: [-0.30, -0.72, 0.62],
        }
    }
}

fn srgb_to_linear(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Globals {
    view_proj: [[f32; 4]; 4],
    /// The eye, homogeneous: `xyz - p * w` points from `p` to it, also for a flat view (w 0).
    eye: [f32; 4],
    /// The line of sight, and in w the model inches a pixel covers where clip w is 1.
    forward: [f32; 4],
    /// The target's size in pixels, then the edge width in pixels.
    viewport: [f32; 4],
    /// The way to the key light, and its strength.
    key: [f32; 4],
    /// Sky and ground light.
    ambient: [f32; 4],
    /// Edge colour (sRGB) and strength.
    edge: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct PartUniform {
    /// Linear colour and alpha (the part's alpha times its fade).
    color: [f32; 4],
    /// x: the fade alone, for its edges.
    fade: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Vertex {
    position: [f32; 3],
    normal: [f32; 3],
}

const SHADER: &str = r"
struct Globals {
    view_proj: mat4x4<f32>,
    eye: vec4<f32>,
    forward: vec4<f32>,
    viewport: vec4<f32>,
    key: vec4<f32>,
    ambient: vec4<f32>,
    edge: vec4<f32>,
};
struct Part {
    color: vec4<f32>,
    fade: vec4<f32>,
};
@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var<uniform> part: Part;

// Linear light to sRGB.
fn encode(c: vec3<f32>) -> vec3<f32> {
    let x = clamp(c, vec3<f32>(0.0), vec3<f32>(1.0));
    let low = x * 12.92;
    let high = 1.055 * pow(x, vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(high, low, x <= vec3<f32>(0.0031308));
}

struct FaceOut {
    @builtin(position) position: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
};

@vertex
fn vs_face(@location(0) position: vec3<f32>, @location(1) normal: vec3<f32>) -> FaceOut {
    var out: FaceOut;
    out.position = g.view_proj * vec4<f32>(position, 1.0);
    out.world = position;
    out.normal = normal;
    return out;
}

@fragment
fn fs_face(in: FaceOut) -> @location(0) vec4<f32> {
    let to_eye = normalize(g.eye.xyz - in.world * g.eye.w);
    var n = to_eye;
    if dot(in.normal, in.normal) > 1e-8 {
        n = normalize(in.normal);
    }
    // Whichever side is seen is the lit side.
    if dot(n, to_eye) < 0.0 {
        n = -n;
    }
    let ambient = mix(g.ambient.y, g.ambient.x, n.z * 0.5 + 0.5);
    let key = g.key.w * max(dot(n, g.key.xyz), 0.0);
    let rgb = encode(part.color.rgb * (ambient + key));
    return vec4<f32>(rgb * part.color.a, part.color.a);
}

// An edge is a thin quad facing the screen: six vertices for each instance (a, b).
@vertex
fn vs_edge(
    @builtin(vertex_index) index: u32,
    @location(0) a: vec3<f32>,
    @location(1) b: vec3<f32>,
) -> @builtin(position) vec4<f32> {
    var ca = g.view_proj * vec4<f32>(a, 1.0);
    var cb = g.view_proj * vec4<f32>(b, 1.0);
    // Keep the part in front of the eye.
    let eps = 1e-4;
    if ca.w < eps && cb.w < eps {
        return vec4<f32>(0.0, 0.0, 2.0, 1.0);
    }
    if ca.w < eps {
        ca = mix(cb, ca, (cb.w - eps) / (cb.w - ca.w));
    }
    if cb.w < eps {
        cb = mix(ca, cb, (ca.w - eps) / (ca.w - cb.w));
    }
    // And behind the nearest depth drawn, as the faces are: what a cut takes away takes its
    // edges with it. (An edge lying in the cut itself stays.)
    let za = ca.z + 1e-4 * ca.w;
    let zb = cb.z + 1e-4 * cb.w;
    if za < 0.0 && zb < 0.0 {
        return vec4<f32>(0.0, 0.0, 2.0, 1.0);
    }
    if za < 0.0 {
        ca = mix(cb, ca, zb / (zb - za));
    }
    if zb < 0.0 {
        cb = mix(ca, cb, za / (za - zb));
    }
    // x: which end; y: which side.
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, -1.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 1.0),
    );
    let corner = corners[index % 6u];
    var dir = (cb.xy / cb.w - ca.xy / ca.w) * g.viewport.xy;
    let len = length(dir);
    if len > 1e-6 {
        dir = dir / len;
    } else {
        dir = vec2<f32>(1.0, 0.0);
    }
    let side = vec2<f32>(-dir.y, dir.x);
    var c = ca;
    var along = -1.0;
    if corner.x > 0.5 {
        c = cb;
        along = 1.0;
    }
    let half = g.viewport.z * 0.5;
    // (Half a width past each end too, so edges meeting at a corner close it.)
    let offset = (side * corner.y + dir * along) * half * 2.0 / g.viewport.xy;
    // Its depth is that of a point a pixel and a half nearer the eye, so the faces it lies
    // on don't cut into it.
    let pull = g.forward.w * c.w * 1.5 + 0.02;
    let nearer = c - pull * (g.view_proj * vec4<f32>(g.forward.xyz, 0.0));
    let depth = max(nearer.z / max(nearer.w, eps), 0.0);
    return vec4<f32>(c.xy + offset * c.w, depth * c.w, c.w);
}

@fragment
fn fs_edge() -> @location(0) vec4<f32> {
    let a = g.edge.a * part.fade.x;
    return vec4<f32>(g.edge.rgb * a, a);
}
";

/// A part's place in the buffers.
struct Range {
    indices: std::ops::Range<u32>,
    edges: std::ops::Range<u32>,
    centre: DVec3,
}

struct Geometry {
    fingerprint: u64,
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    edges: wgpu::Buffer,
    ranges: Vec<Range>,
    /// The ball round everything: centre and radius.
    reach: Option<(DVec3, f64)>,
}

struct Target {
    size: [u32; 2],
    color: wgpu::TextureView,
    depth: wgpu::TextureView,
    resolved: wgpu::TextureView,
}

/// The 3D view's renderer. Make one when the app starts ([`Renderer::new`]) and keep it.
pub struct Renderer {
    state: egui_wgpu::RenderState,
    pub look: Look,
    faces: wgpu::RenderPipeline,
    faded_faces: wgpu::RenderPipeline,
    edges: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    globals: wgpu::Buffer,
    /// One [`PartUniform`] for each part, `stride` apart.
    parts: wgpu::Buffer,
    parts_room: usize,
    stride: u64,
    bind_group: wgpu::BindGroup,
    geometry: Option<Geometry>,
    target: Option<Target>,
    texture: Option<egui::TextureId>,
}

impl Renderer {
    /// A renderer on eframe's device (`cc.wgpu_render_state`).
    pub fn new(state: &egui_wgpu::RenderState) -> Self {
        let device = &state.device;
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rooms_three"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let uniform = |binding, dynamic, size| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: dynamic,
                min_binding_size: NonZeroU64::new(size),
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("rooms_three_layout"),
            entries: &[
                uniform(0, false, size_of::<Globals>() as u64),
                uniform(1, true, size_of::<PartUniform>() as u64),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("rooms_three_pipeline_layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        const PREMULTIPLIED: wgpu::BlendState = wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING;
        let vec3 = |offset, shader_location| wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x3,
            offset,
            shader_location,
        };
        let attributes = [vec3(0, 0), vec3(12, 1)];
        let pipeline = |label: &str,
                        vs: &str,
                        fs: &str,
                        step_mode: wgpu::VertexStepMode,
                        blend: Option<wgpu::BlendState>,
                        depth_write: bool,
                        depth_compare: wgpu::CompareFunction,
                        cull_mode: Option<wgpu::Face>| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some(vs),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: size_of::<Vertex>() as u64,
                        step_mode,
                        attributes: &attributes,
                    })],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    cull_mode,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(depth_write),
                    depth_compare: Some(depth_compare),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState {
                    count: SAMPLES,
                    mask: !0,
                    alpha_to_coverage_enabled: false,
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(fs),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: COLOR_FORMAT,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        use wgpu::CompareFunction::{Less, LessEqual};
        use wgpu::VertexStepMode::{Instance, Vertex as PerVertex};
        let faces = pipeline(
            "rooms_faces",
            "vs_face",
            "fs_face",
            PerVertex,
            None,
            true,
            Less,
            None,
        );
        let faded_faces = pipeline(
            "rooms_faded_faces",
            "vs_face",
            "fs_face",
            PerVertex,
            Some(PREMULTIPLIED),
            false,
            Less,
            // Only the faces towards the eye (triangles wind counter-clockwise seen from
            // outside): glass on a wall isn't tinted twice, and its back, lying in the
            // wall's face, doesn't fight it for depth.
            Some(wgpu::Face::Back),
        );
        let edges = pipeline(
            "rooms_edges",
            "vs_edge",
            "fs_edge",
            Instance,
            Some(PREMULTIPLIED),
            false,
            LessEqual,
            None,
        );

        let globals = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("rooms_three_globals"),
            size: size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let align = u64::from(device.limits().min_uniform_buffer_offset_alignment).max(1);
        let stride = (size_of::<PartUniform>() as u64).div_ceil(align) * align;
        let parts_room = 64;
        let parts = Self::parts_buffer(device, stride, parts_room);
        let bind_group = Self::bind(device, &layout, &globals, &parts);
        Self {
            state: state.clone(),
            look: Look::default(),
            faces,
            faded_faces,
            edges,
            layout,
            globals,
            parts,
            parts_room,
            stride,
            bind_group,
            geometry: None,
            target: None,
            texture: None,
        }
    }

    fn parts_buffer(device: &wgpu::Device, stride: u64, room: usize) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("rooms_three_parts"),
            size: stride * room.max(1) as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    fn bind(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        globals: &wgpu::Buffer,
        parts: &wgpu::Buffer,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("rooms_three_bind_group"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: globals.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: parts,
                        offset: 0,
                        size: NonZeroU64::new(size_of::<PartUniform>() as u64),
                    }),
                },
            ],
        })
    }

    /// Draw `scene` through `camera` filling `rect`, under whatever is painted after it.
    /// `opacity` below 1 lets what was painted before show through: the cross-fade with a 2D
    /// drawing of the same view.
    pub fn paint(
        &mut self,
        painter: &egui::Painter,
        rect: Rect,
        scene: &Scene,
        camera: &Camera,
        opacity: f32,
    ) {
        let pixels_per_point = painter.ctx().pixels_per_point();
        let Some(texture) = self.render(scene, camera, rect.size(), pixels_per_point) else {
            return;
        };
        let uv = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        let tint = Color32::WHITE.gamma_multiply(opacity.clamp(0.0, 1.0));
        painter.image(texture, rect, uv, tint);
    }

    /// Draw `scene` through `camera` into the off-screen target, sized for a view of `size`
    /// points, and give the egui texture holding the picture. `None` when there is nothing
    /// to draw into (no size).
    pub fn render(
        &mut self,
        scene: &Scene,
        camera: &Camera,
        size: Vec2,
        pixels_per_point: f32,
    ) -> Option<egui::TextureId> {
        if !(size.x >= 1.0 && size.y >= 1.0 && pixels_per_point > 0.0) {
            return None;
        }
        if !(size.x.is_finite() && size.y.is_finite() && pixels_per_point.is_finite()) {
            return None;
        }
        let most = self
            .state
            .device
            .limits()
            .max_texture_dimension_2d
            .min(8192);
        let pixels = |points: f32| ((points * pixels_per_point).round() as u32).clamp(1, most);
        let px = [pixels(size.x), pixels(size.y)];
        self.fit_target(px);
        self.fit_geometry(scene);
        let geometry = self.geometry.as_ref()?;
        let target = self.target.as_ref()?;

        // The camera, with just the depths the scene needs.
        let height = f64::from(size.y);
        let rig = camera.rig_in(height);
        let (centre, radius) = geometry.reach.unwrap_or((rig.target, 1000.0));
        let (near, far) = camera.depth_range(&rig, centre, radius * 1.02 + 2.0);
        let view_proj = rig.view_proj(f64::from(size.x) / height, near, far);
        let k = rig.inv_distance;
        let eye = (rig.target * k - rig.forward).extend(k);
        let look = self.look;
        let linear = |c: [f32; 3]| c.map(srgb_to_linear);
        let key_from = DVec3::from(look.key_from.map(f64::from)).normalize_or(DVec3::Z);
        let edge = look.edge.map(|c| c.clamp(0.0, 1.0));
        let globals = Globals {
            view_proj: view_proj.as_mat4().to_cols_array_2d(),
            eye: eye.as_vec4().to_array(),
            forward: rig
                .forward
                .extend(rig.inches_per_point(height) / f64::from(pixels_per_point))
                .as_vec4()
                .to_array(),
            viewport: [
                px[0] as f32,
                px[1] as f32,
                (look.edge_width * pixels_per_point).max(1.0),
                0.0,
            ],
            key: key_from.extend(f64::from(look.key)).as_vec4().to_array(),
            ambient: [look.sky, look.ground, 0.0, 0.0],
            edge,
        };
        let queue = &self.state.queue;
        queue.write_buffer(&self.globals, 0, bytemuck::bytes_of(&globals));

        // Each part's colour and fade, and which are solid.
        let count = scene.parts.len().min(geometry.ranges.len());
        let mut uniforms = vec![0u8; self.stride as usize * count.max(1)];
        let mut solid = Vec::new();
        let mut faded = Vec::new();
        for (i, part) in scene.parts.iter().take(count).enumerate() {
            let fade = if part.fade.is_finite() {
                part.fade.clamp(0.0, 1.0)
            } else {
                1.0
            };
            let alpha = part.color[3].clamp(0.0, 1.0) * fade;
            let rgb = linear([part.color[0], part.color[1], part.color[2]]);
            let uniform = PartUniform {
                color: [rgb[0], rgb[1], rgb[2], alpha],
                fade: [fade, 0.0, 0.0, 0.0],
            };
            let at = self.stride as usize * i;
            uniforms[at..at + size_of::<PartUniform>()]
                .copy_from_slice(bytemuck::bytes_of(&uniform));
            if fade < 0.004 {
                continue;
            }
            if alpha > 0.996 {
                solid.push(i);
            } else {
                faded.push(i);
            }
        }
        if count > 0 {
            queue.write_buffer(&self.parts, 0, &uniforms);
        }
        // See-through parts go on last, the farthest first.
        let depth = |i: &usize| (geometry.ranges[*i].centre - rig.target).dot(rig.forward);
        faded.sort_by(|a, b| depth(b).total_cmp(&depth(a)));

        let mut encoder =
            self.state
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("rooms_three"),
                });
        {
            let bg = look.background.map(|c| c.clamp(0.0, 1.0));
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("rooms_three"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.color,
                    depth_slice: None,
                    resolve_target: Some(&target.resolved),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: f64::from(bg[0]),
                            g: f64::from(bg[1]),
                            b: f64::from(bg[2]),
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Discard,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &target.depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_index_buffer(geometry.indices.slice(..), wgpu::IndexFormat::Uint32);
            let offset = |i: usize| [(self.stride * i as u64) as u32];
            let draw_faces = |pass: &mut wgpu::RenderPass<'_>, i: usize| {
                let range = &geometry.ranges[i];
                if !range.indices.is_empty() {
                    pass.set_bind_group(0, &self.bind_group, &offset(i));
                    pass.draw_indexed(range.indices.clone(), 0, 0..1);
                }
            };
            let draw_edges = |pass: &mut wgpu::RenderPass<'_>, i: usize| {
                let range = &geometry.ranges[i];
                if !range.edges.is_empty() {
                    pass.set_bind_group(0, &self.bind_group, &offset(i));
                    pass.draw(0..6, range.edges.clone());
                }
            };
            pass.set_pipeline(&self.faces);
            pass.set_vertex_buffer(0, geometry.vertices.slice(..));
            for &i in &solid {
                draw_faces(&mut pass, i);
            }
            pass.set_pipeline(&self.edges);
            pass.set_vertex_buffer(0, geometry.edges.slice(..));
            for &i in &solid {
                draw_edges(&mut pass, i);
            }
            for &i in &faded {
                pass.set_pipeline(&self.faded_faces);
                pass.set_vertex_buffer(0, geometry.vertices.slice(..));
                draw_faces(&mut pass, i);
                pass.set_pipeline(&self.edges);
                pass.set_vertex_buffer(0, geometry.edges.slice(..));
                draw_edges(&mut pass, i);
            }
        }
        self.state.queue.submit([encoder.finish()]);
        self.texture
    }

    /// Make the target textures this size, if they aren't.
    fn fit_target(&mut self, size: [u32; 2]) {
        if self.target.as_ref().is_some_and(|t| t.size == size) {
            return;
        }
        let device = &self.state.device;
        let texture = |label, sample_count, format, usage| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width: size[0],
                        height: size[1],
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage,
                    view_formats: &[],
                })
                .create_view(&wgpu::TextureViewDescriptor::default())
        };
        use wgpu::TextureUsages as Usage;
        let color = texture(
            "rooms_three_color",
            SAMPLES,
            COLOR_FORMAT,
            Usage::RENDER_ATTACHMENT,
        );
        let depth = texture(
            "rooms_three_depth",
            SAMPLES,
            DEPTH_FORMAT,
            Usage::RENDER_ATTACHMENT,
        );
        let resolved = texture(
            "rooms_three_resolved",
            1,
            COLOR_FORMAT,
            Usage::RENDER_ATTACHMENT | Usage::TEXTURE_BINDING,
        );
        let mut egui_renderer = self.state.renderer.write();
        match self.texture {
            Some(id) => egui_renderer.update_egui_texture_from_wgpu_texture(
                device,
                &resolved,
                wgpu::FilterMode::Linear,
                id,
            ),
            None => {
                self.texture = Some(egui_renderer.register_native_texture(
                    device,
                    &resolved,
                    wgpu::FilterMode::Linear,
                ));
            }
        }
        drop(egui_renderer);
        self.target = Some(Target {
            size,
            color,
            depth,
            resolved,
        });
    }

    /// Put the scene's triangles and edges on the GPU, if they have changed. (Colours and
    /// fades aren't part of this: they go up every frame.)
    fn fit_geometry(&mut self, scene: &Scene) {
        let fingerprint = fingerprint(scene);
        if self
            .geometry
            .as_ref()
            .is_some_and(|g| g.fingerprint == fingerprint)
        {
            return;
        }
        let mut vertices: Vec<Vertex> = Vec::new();
        let mut indices: Vec<u32> = Vec::new();
        let mut edges: Vec<[[f32; 3]; 2]> = Vec::new();
        let mut ranges = Vec::with_capacity(scene.parts.len());
        let (mut lo, mut hi) = (DVec3::splat(f64::INFINITY), DVec3::splat(f64::NEG_INFINITY));
        let finite = |p: &[f32; 3]| p.iter().all(|v| v.is_finite());
        for part in &scene.parts {
            let base = vertices.len() as u32;
            let first_index = indices.len() as u32;
            let first_edge = edges.len() as u32;
            let mut part_lo = DVec3::splat(f64::INFINITY);
            let mut part_hi = DVec3::splat(f64::NEG_INFINITY);
            let mesh = &part.mesh;
            for (i, position) in mesh.positions.iter().enumerate() {
                let normal = mesh
                    .normals
                    .get(i)
                    .copied()
                    .filter(finite)
                    .unwrap_or([0.0; 3]);
                vertices.push(Vertex {
                    position: if finite(position) {
                        *position
                    } else {
                        [0.0; 3]
                    },
                    normal,
                });
            }
            // A triangle naming a vertex that isn't there, or one that isn't anywhere, is
            // left out.
            for tri in mesh.indices.as_chunks::<3>().0 {
                let ok = tri
                    .iter()
                    .all(|&i| mesh.positions.get(i as usize).is_some_and(finite));
                if !ok {
                    continue;
                }
                for &i in tri {
                    indices.push(base + i);
                    let p = DVec3::from(mesh.positions[i as usize].map(f64::from));
                    part_lo = part_lo.min(p);
                    part_hi = part_hi.max(p);
                }
            }
            for edge in &part.edges {
                if finite(&edge[0]) && finite(&edge[1]) {
                    edges.push(*edge);
                    for end in edge {
                        let p = DVec3::from(end.map(f64::from));
                        part_lo = part_lo.min(p);
                        part_hi = part_hi.max(p);
                    }
                }
            }
            let centre = if part_lo.x <= part_hi.x {
                lo = lo.min(part_lo);
                hi = hi.max(part_hi);
                (part_lo + part_hi) * 0.5
            } else {
                DVec3::ZERO
            };
            ranges.push(Range {
                indices: first_index..indices.len() as u32,
                edges: first_edge..edges.len() as u32,
                centre,
            });
        }
        let reach = (lo.x <= hi.x).then(|| ((lo + hi) * 0.5, (hi - lo).length() * 0.5));

        let device = &self.state.device;
        let queue = &self.state.queue;
        let upload = |label, usage, bytes: &[u8]| {
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                // (Never empty: an empty buffer can't be bound.)
                size: bytes.len().max(32) as u64,
                usage: usage | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            if !bytes.is_empty() {
                queue.write_buffer(&buffer, 0, bytes);
            }
            buffer
        };
        use wgpu::BufferUsages as Usage;
        let geometry = Geometry {
            fingerprint,
            vertices: upload(
                "rooms_three_vertices",
                Usage::VERTEX,
                bytemuck::cast_slice(&vertices),
            ),
            indices: upload(
                "rooms_three_indices",
                Usage::INDEX,
                bytemuck::cast_slice(&indices),
            ),
            edges: upload(
                "rooms_three_edges",
                Usage::VERTEX,
                bytemuck::cast_slice(&edges),
            ),
            ranges,
            reach,
        };
        if scene.parts.len() > self.parts_room {
            self.parts_room = scene.parts.len().next_power_of_two();
            self.parts = Self::parts_buffer(device, self.stride, self.parts_room);
            self.bind_group = Self::bind(device, &self.layout, &self.globals, &self.parts);
        }
        self.geometry = Some(geometry);
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        if let Some(id) = self.texture.take() {
            self.state.renderer.write().free_texture(&id);
        }
    }
}

/// A number that changes when the scene's triangles or edges do.
fn fingerprint(scene: &Scene) -> u64 {
    fn mix(h: &mut u64, words: &[u32]) {
        *h = (*h ^ words.len() as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        for &w in words {
            *h = (h.rotate_left(5) ^ u64::from(w)).wrapping_mul(0x517C_C1B7_2722_0A95);
        }
    }
    let mut h = scene.parts.len() as u64;
    for part in &scene.parts {
        mix(&mut h, bytemuck::cast_slice(&part.mesh.positions));
        mix(&mut h, bytemuck::cast_slice(&part.mesh.normals));
        mix(&mut h, &part.mesh.indices);
        mix(&mut h, bytemuck::cast_slice(&part.edges));
    }
    h
}

#[cfg(test)]
#[path = "renderer_tests.rs"]
mod tests;
