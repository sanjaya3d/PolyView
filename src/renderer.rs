//! Draws the 3D scene into an off-screen texture, which egui then shows.
//! The background is transparent, so screenshots can keep it that way.

use eframe::egui_wgpu::{self, wgpu, wgpu::util::DeviceExt};
use glam::{Mat4, Vec3};

use crate::loader::Model;

const COLOR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const SAMPLES: u32 = 4;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub color: [f32; 3],
    pub uv: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Globals {
    view_proj: [[f32; 4]; 4],
    eye: [f32; 4],
    light_dir: [f32; 4],
    light_color: [f32; 4],
    ambient: [f32; 4],
    params: [f32; 4],
    wire: [f32; 4],
}

/// Everything about the view that can change from frame to frame.
pub struct Frame {
    pub view_proj: Mat4,
    pub eye: Vec3,
    pub light_dir: Vec3,
    pub light_color: [f32; 3],
    pub ambient: [f32; 3],
    pub mode: f32,
    /// Wireframe colour, as sRGB bytes.
    pub wire: [u8; 3],
    pub exposure: f32,
    pub grid: bool,
    pub axes: bool,
}

struct Target {
    size: [u32; 2],
    msaa: wgpu::TextureView,
    resolve: wgpu::TextureView,
    depth: wgpu::TextureView,
}

struct Mesh {
    buffer: wgpu::Buffer,
    count: u32,
}

fn upload(device: &wgpu::Device, data: &[Vertex]) -> Mesh {
    Mesh {
        buffer: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: bytemuck::cast_slice(data),
            // COPY_SRC lets export and Z-up read the model back.
            usage: wgpu::BufferUsages::VERTEX
                | wgpu::BufferUsages::COPY_DST
                | wgpu::BufferUsages::COPY_SRC,
        }),
        count: data.len() as u32,
    }
}

pub struct Renderer {
    state: egui_wgpu::RenderState,
    triangles: wgpu::RenderPipeline,
    lines: wgpu::RenderPipeline,
    globals: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    model: Mesh,
    grid: Mesh,
    axes: Mesh,
    /// Vertex ranges, each with the texture it uses.
    parts: Vec<(std::ops::Range<u32>, Option<usize>)>,
    textures: Vec<wgpu::BindGroup>,
    plain: wgpu::BindGroup,
    texture_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    target: Option<Target>,
    texture_id: Option<egui::TextureId>,
}

use eframe::egui;

impl Renderer {
    pub fn new(state: egui_wgpu::RenderState) -> Self {
        let device = &state.device;
        let shader = device.create_shader_module(wgpu::include_wgsl!("shader.wgsl"));

        let globals = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("globals"),
            size: size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: globals.as_entire_binding(),
            }],
        });
        let texture_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let white = image::RgbaImage::from_pixel(1, 1, image::Rgba([255; 4]));
        let plain = texture_group(&state, &texture_layout, &sampler, &white);
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&layout), Some(&texture_layout)],
            immediate_size: 0,
        });

        let pipeline = |topology, fragment| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: None,
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: size_of::<Vertex>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x3, 3 => Float32x2],
                    })],
                },
                primitive: wgpu::PrimitiveState {
                    topology,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::LessEqual),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: wgpu::MultisampleState {
                    count: SAMPLES,
                    ..Default::default()
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fragment),
                    compilation_options: Default::default(),
                    targets: &[Some(COLOR_FORMAT.into())],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let triangles = pipeline(wgpu::PrimitiveTopology::TriangleList, "fs_main");
        let lines = pipeline(wgpu::PrimitiveTopology::LineList, "fs_line");

        let empty = |label| Mesh {
            buffer: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: size_of::<Vertex>() as u64,
                usage: wgpu::BufferUsages::VERTEX,
                mapped_at_creation: false,
            }),
            count: 0,
        };
        let (model, grid, axes) = (empty("model"), empty("grid"), empty("axes"));

        Self {
            state,
            triangles,
            lines,
            globals,
            bind_group,
            model,
            grid,
            axes,
            parts: Vec::new(),
            textures: Vec::new(),
            plain,
            texture_layout,
            sampler,
            target: None,
            texture_id: None,
        }
    }

    /// Returns false, keeping the old model, if the card cannot hold it.
    /// On success the model's vertices and textures are moved to the card
    /// and freed from the app's own memory.
    pub fn set_model(&mut self, model: &mut Model) -> bool {
        let limits = self.state.device.limits();
        if size_of_val(model.vertices.as_slice()) as u64 > limits.max_buffer_size {
            return false;
        }
        self.model = upload(&self.state.device, &model.vertices);
        model.vertices = Vec::new();
        // Each picture is freed as soon as it has been sent.
        self.textures = std::mem::take(&mut model.images)
            .into_iter()
            .map(|image| {
                let max = limits.max_texture_dimension_2d;
                if image.width() > max || image.height() > max {
                    let small = image::imageops::thumbnail(&image, max.min(image.width()), max.min(image.height()));
                    texture_group(&self.state, &self.texture_layout, &self.sampler, &small)
                } else {
                    texture_group(&self.state, &self.texture_layout, &self.sampler, &image)
                }
            })
            .collect();
        self.parts = model
            .parts
            .iter()
            .map(|p| (p.start..p.start + p.count, p.image))
            .collect();
        // Sends the waiting uploads now, so their temporary copies are released.
        self.state.queue.submit([]);
        true
    }

    /// The model's vertices as the card currently holds them.
    pub fn read_vertices(&self) -> Result<Vec<Vertex>, String> {
        let size = self.model.buffer.size();
        let buffer = self.readback_buffer(size);
        let mut encoder = self.state.device.create_command_encoder(&Default::default());
        encoder.copy_buffer_to_buffer(&self.model.buffer, 0, &buffer, 0, size);
        self.state.queue.submit([encoder.finish()]);
        self.wait_for(&buffer)?;
        let data = buffer.slice(..).get_mapped_range().map_err(|e| e.to_string())?;
        Ok(bytemuck::pod_collect_to_vec(&data))
    }

    fn readback_buffer(&self, size: u64) -> wgpu::Buffer {
        self.state.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        })
    }

    /// Blocks until the card has filled `buffer` and it can be read.
    fn wait_for(&self, buffer: &wgpu::Buffer) -> Result<(), String> {
        let (send, receive) = std::sync::mpsc::channel();
        buffer.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            let _ = send.send(r);
        });
        self.state
            .device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|e| e.to_string())?;
        receive.recv().map_err(|e| e.to_string())?.map_err(|e| e.to_string())
    }

    /// New positions for the same model, as used by animation.
    pub fn update_vertices(&mut self, data: &[Vertex]) {
        if data.len() as u32 == self.model.count {
            self.state
                .queue
                .write_buffer(&self.model.buffer, 0, bytemuck::cast_slice(data));
        }
    }

    pub fn set_floor(&mut self, grid: &[Vertex], axes: &[Vertex]) {
        self.grid = upload(&self.state.device, grid);
        self.axes = upload(&self.state.device, axes);
    }

    fn create_target(&self, size: [u32; 2]) -> Target {
        let view = |format, samples, usage| {
            self.state
                .device
                .create_texture(&wgpu::TextureDescriptor {
                    label: None,
                    size: wgpu::Extent3d {
                        width: size[0],
                        height: size[1],
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: samples,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        let attach = wgpu::TextureUsages::RENDER_ATTACHMENT;
        Target {
            size,
            msaa: view(COLOR_FORMAT, SAMPLES, attach),
            resolve: view(
                COLOR_FORMAT,
                1,
                attach | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
            ),
            depth: view(DEPTH_FORMAT, SAMPLES, attach),
        }
    }

    /// Render at `size` physical pixels and return the texture to display.
    /// Draws one frame off screen at `size` and reads it back with a clear background.
    pub fn capture(&mut self, size: [u32; 2], frame: &Frame) -> Result<image::RgbaImage, String> {
        let max = self.state.device.limits().max_texture_dimension_2d;
        let size = [size[0].clamp(1, max), size[1].clamp(1, max)];
        let target = self.create_target(size);
        self.draw(&target, frame);

        // Rows in the copy buffer must be a multiple of 256 bytes.
        let row = (size[0] * 4).next_multiple_of(256);
        let buffer = self.readback_buffer(u64::from(row) * u64::from(size[1]));
        let mut encoder = self.state.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            target.resolve.texture().as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: None,
                },
            },
            wgpu::Extent3d {
                width: size[0],
                height: size[1],
                depth_or_array_layers: 1,
            },
        );
        self.state.queue.submit([encoder.finish()]);

        let fail = |e: String| format!("the graphics card did not return the image: {e}");
        self.wait_for(&buffer).map_err(fail)?;
        let data = buffer.slice(..).get_mapped_range().map_err(|e| fail(e.to_string()))?;
        let mut pixels = Vec::with_capacity((size[0] * size[1] * 4) as usize);
        for line in data.chunks_exact(row as usize) {
            pixels.extend_from_slice(&line[..(size[0] * 4) as usize]);
        }
        // The GPU stores colour already multiplied by alpha, PNG does not.
        for p in pixels.chunks_exact_mut(4) {
            let a = u32::from(p[3]);
            if a > 0 && a < 255 {
                for c in &mut p[..3] {
                    *c = ((u32::from(*c) * 255 + a / 2) / a).min(255) as u8;
                }
            }
        }
        image::RgbaImage::from_raw(size[0], size[1], pixels).ok_or_else(|| "the image was incomplete".into())
    }

    pub fn render(&mut self, size: [u32; 2], frame: &Frame) -> egui::TextureId {
        let max = self.state.device.limits().max_texture_dimension_2d;
        let size = [size[0].clamp(1, max), size[1].clamp(1, max)];

        if self.target.as_ref().is_none_or(|t| t.size != size) {
            let target = self.create_target(size);
            let mut egui_renderer = self.state.renderer.write();
            let filter = wgpu::FilterMode::Linear;
            match self.texture_id {
                Some(id) => egui_renderer.update_egui_texture_from_wgpu_texture(
                    &self.state.device,
                    &target.resolve,
                    filter,
                    id,
                ),
                None => {
                    self.texture_id = Some(egui_renderer.register_native_texture(
                        &self.state.device,
                        &target.resolve,
                        filter,
                    ));
                }
            }
            self.target = Some(target);
        }
        let target = self.target.as_ref().expect("target created above");
        self.draw(target, frame);
        self.texture_id.expect("registered above")
    }

    fn draw(&self, target: &Target, frame: &Frame) {

        let color = |c: [f32; 3]| [c[0], c[1], c[2], 1.0];
        self.state.queue.write_buffer(
            &self.globals,
            0,
            bytemuck::bytes_of(&Globals {
                view_proj: frame.view_proj.to_cols_array_2d(),
                eye: frame.eye.extend(1.0).to_array(),
                light_dir: frame.light_dir.normalize().extend(0.0).to_array(),
                light_color: color(frame.light_color),
                ambient: color(frame.ambient),
                params: [frame.mode, frame.exposure, 0.0, 0.0],
                wire: color(frame.wire.map(|c| f32::from(c) / 255.0)),
            }),
        );

        let mut encoder = self.state.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("viewport"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.msaa,
                    depth_slice: None,
                    resolve_target: Some(&target.resolve),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &target.depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_bind_group(0, &self.bind_group, &[]);
            pass.set_pipeline(&self.triangles);
            pass.set_vertex_buffer(0, self.model.buffer.slice(..));
            for (range, image) in &self.parts {
                let texture = image.and_then(|i| self.textures.get(i)).unwrap_or(&self.plain);
                pass.set_bind_group(1, texture, &[]);
                pass.draw(range.clone(), 0..1);
            }
            pass.set_pipeline(&self.lines);
            pass.set_bind_group(1, &self.plain, &[]);
            for (mesh, show) in [(&self.grid, frame.grid), (&self.axes, frame.axes)] {
                if show && mesh.count > 0 {
                    pass.set_vertex_buffer(0, mesh.buffer.slice(..));
                    pass.draw(0..mesh.count, 0..1);
                }
            }
        }
        self.state.queue.submit([encoder.finish()]);
    }
}

fn texture_group(
    state: &egui_wgpu::RenderState,
    layout: &wgpu::BindGroupLayout,
    sampler: &wgpu::Sampler,
    image: &image::RgbaImage,
) -> wgpu::BindGroup {
    // Smaller copies of the texture stop it sparkling when seen from afar.
    let mut smaller: Vec<image::RgbaImage> = Vec::new();
    loop {
        let last = smaller.last().unwrap_or(image);
        let (w, h) = last.dimensions();
        if w == 1 && h == 1 {
            break;
        }
        smaller.push(image::imageops::thumbnail(last, (w / 2).max(1), (h / 2).max(1)));
    }
    let size = |i: &image::RgbaImage| wgpu::Extent3d {
        width: i.width(),
        height: i.height(),
        depth_or_array_layers: 1,
    };
    let texture = state.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("model texture"),
        size: size(image),
        mip_level_count: smaller.len() as u32 + 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: COLOR_FORMAT,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    for (level, data) in std::iter::once(image).chain(&smaller).enumerate() {
        state.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: level as u32,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4 * data.width()),
                rows_per_image: Some(data.height()),
            },
            size(data),
        );
    }
    state.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&texture.create_view(&Default::default())),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    })
}

fn line(out: &mut Vec<Vertex>, a: Vec3, b: Vec3, color: [f32; 3]) {
    for p in [a, b] {
        out.push(Vertex { pos: p.to_array(), normal: [0.0; 3], color, uv: [0.0; 2] });
    }
}

/// Floor grid with `half` squares each way and a dashed ring, centred on `centre`.
pub fn grid(centre: Vec3, half: i32, step: f32) -> Vec<Vertex> {
    let mut out = Vec::new();
    let end = half as f32 * step;
    let color = [0.17, 0.15, 0.14];
    for i in -half..=half {
        let t = i as f32 * step;
        line(&mut out, centre + Vec3::new(-end, 0.0, t), centre + Vec3::new(end, 0.0, t), color);
        line(&mut out, centre + Vec3::new(t, 0.0, -end), centre + Vec3::new(t, 0.0, end), color);
    }
    let ring = |i: i32| {
        let a = i as f32 / 96.0 * std::f32::consts::TAU;
        centre + Vec3::new(a.cos(), 0.0, a.sin()) * step * 4.6
    };
    for i in (0..96).step_by(2) {
        line(&mut out, ring(i), ring(i + 1), [0.36, 0.28, 0.23]);
    }
    out
}

/// X (orange) and Z (blue) lines through the middle of the floor.
pub fn axes(centre: Vec3, length: f32) -> Vec<Vertex> {
    let mut out = Vec::new();
    // Lifted a hair so they sit above the grid lines.
    let c = centre + Vec3::Y * length * 0.0002;
    line(&mut out, c - Vec3::X * length, c + Vec3::X * length, [0.91, 0.48, 0.14]);
    line(&mut out, c - Vec3::Z * length, c + Vec3::Z * length, [0.52, 0.81, 1.0]);
    out
}
