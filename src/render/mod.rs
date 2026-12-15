//! WebGPU and WebGL 2 rendering: one canvas, three stacked viewports.
//! - Bottom & middle regions: cell grids uploaded as R8 textures, drawn as
//!   full-viewport quads with per-region colour mapping.
//! - Top region: the 3D automaton as a lit surface mesh with an orbiting
//!   perspective camera.
use crate::faces::{self, Face};
use crate::sim::ca3d::{Ca3d, CELL_BUDGET};
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};

const QUAD_SHADER: &str = r#"
struct RegionU {
    fg: vec4f,
    bg: vec4f,
    trail: vec4f,
    misc: vec4f,
}
@group(0) @binding(0) var<uniform> u: RegionU;
@group(0) @binding(1) var tex: texture_2d<f32>;
@group(0) @binding(2) var samp: sampler;

struct VSOut {
    @builtin(position) pos: vec4f,
    @location(0) uv: vec2f,
}

@vertex
fn vs_main(@builtin(vertex_index) vi: u32) -> VSOut {
    var p = array<vec2f, 3>(vec2f(-1.0, -1.0), vec2f(3.0, -1.0), vec2f(-1.0, 3.0));
    let xy = p[vi];
    var out: VSOut;
    out.pos = vec4f(xy, 0.0, 1.0);
    out.uv = vec2f(xy.x * 0.5 + 0.5, 1.0 - (xy.y * 0.5 + 0.5));
    return out;
}

@fragment
fn fs_main(in: VSOut) -> @location(0) vec4f {
    let v = textureSample(tex, samp, in.uv).r;
    var col: vec3f;
    if v > 0.97 {
        col = u.fg.rgb;
    } else {
        col = mix(u.bg.rgb, u.trail.rgb, v * v);
    }
    // subtle vertical depth cue, brighter towards the bottom of each region;
    // misc.x is its strength (themes on light paper turn it down)
    col *= 1.0 - u.misc.x * (1.0 - in.uv.y);
    let uv = in.uv * vec2f(textureDimensions(tex));
    let d = abs(fract(uv) - 0.5);
    let edge = smoothstep(0.28, 0.5, max(d.x, d.y));
    return vec4f(mix(col, u.bg.rgb, 0.36 * edge), 1.0);
}
"#;

const CUBE_SHADER: &str = include_str!("cubes.wgsl");

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct RegionUniform {
    fg: [f32; 4],
    bg: [f32; 4],
    trail: [f32; 4],
    misc: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct CubeUniform {
    view_proj: [[f32; 4]; 4],
    sky: [f32; 4],
    grid: [f32; 4],
    alive: [f32; 4],
    fade_a: [f32; 4],
    fade_b: [f32; 4],
    tint: [f32; 4],
}

const FACE_WIDTH: u32 = 1024;

pub use crate::layout::Camera;

const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth24Plus;

/// Colours for one 2D region: live cells, background, and the colour the
/// fading trail blends towards. `depth_cue` darkens the top of the region.
#[derive(Clone, Copy)]
pub struct RegionColors {
    pub fg: [f32; 3],
    pub bg: [f32; 3],
    pub trail: [f32; 3],
    pub depth_cue: f32,
}

impl RegionColors {
    fn uniform(&self) -> RegionUniform {
        let rgba = |c: [f32; 3]| [c[0], c[1], c[2], 1.0];
        RegionUniform {
            fg: rgba(self.fg),
            bg: rgba(self.bg),
            trail: rgba(self.trail),
            misc: [self.depth_cue, 0.0, 0.0, 0.0],
        }
    }
}

/// Every colour the canvas draws with. The page theme (CSS) supplies these
/// through `app::set_palette`; `Default` is the original night palette.
#[derive(Clone, Copy)]
pub struct Palette {
    /// Base colour of the 3D sky and ground.
    pub clear: [f32; 3],
    pub rule30: RegionColors,
    pub gol: RegionColors,
    pub cube_alive: [f32; 3],
    pub cube_fade_a: [f32; 3],
    pub cube_fade_b: [f32; 3],
    /// Per-channel multiplier blended in towards the top of the box.
    pub cube_tint: [f32; 3],
    pub cube_ambient: f32,
}

impl Default for Palette {
    fn default() -> Self {
        Self {
            clear: [0.012, 0.016, 0.034],
            rule30: RegionColors {
                fg: [1.0, 0.72, 0.28],
                bg: [0.016, 0.014, 0.03],
                trail: [0.1, 0.05, 0.03],
                depth_cue: 0.1,
            },
            gol: RegionColors {
                fg: [0.45, 1.0, 0.72],
                bg: [0.012, 0.022, 0.036],
                trail: [0.05, 0.28, 0.30],
                depth_cue: 0.1,
            },
            cube_alive: [1.0, 0.86, 0.5],
            cube_fade_a: [0.93, 0.35, 0.3],
            cube_fade_b: [0.3, 0.12, 0.45],
            cube_tint: [0.55, 0.8, 1.45],
            cube_ambient: 0.35,
        }
    }
}

struct RegionTexture {
    texture: wgpu::Texture,
    bind_group: wgpu::BindGroup,
    width: u32,
    height: u32,
}

pub struct Renderer {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    depth_view: wgpu::TextureView,

    quad_pipeline: wgpu::RenderPipeline,
    quad_bgl: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    rule30_uniform: wgpu::Buffer,
    gol_uniform: wgpu::Buffer,
    rule30_tex: Option<RegionTexture>,
    gol_tex: Option<RegionTexture>,

    cube_pipeline: wgpu::RenderPipeline,
    cube_uniform: wgpu::Buffer,
    cube_bind_group: wgpu::BindGroup,
    stage_pipeline: wgpu::RenderPipeline,
    faces: wgpu::Texture,
    face_data: Vec<Face>,
    face_count: u32,

    palette: Palette,
}

impl Renderer {
    pub async fn new(canvas: web_sys::HtmlCanvasElement) -> Result<Renderer, String> {
        let width = canvas.width().max(8);
        let height = canvas.height().max(24);

        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: if cfg!(feature = "webgl") {
                wgpu::Backends::GL
            } else {
                wgpu::Backends::BROWSER_WEBGPU
            },
            ..Default::default()
        });
        let surface = instance
            .create_surface(wgpu::SurfaceTarget::Canvas(canvas))
            .map_err(|e| format!("create_surface: {e}"))?;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
            })
            .await
            .map_err(|e| format!("request_adapter: {e}"))?;
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("device"),
                required_features: wgpu::Features::empty(),
                required_limits: if cfg!(feature = "webgl") {
                    wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits())
                } else {
                    wgpu::Limits::default()
                },
                memory_hints: wgpu::MemoryHints::default(),
                trace: wgpu::Trace::Off,
            })
            .await
            .map_err(|e| format!("request_device: {e}"))?;

        let mut config = surface
            .get_default_config(&adapter, width, height)
            .ok_or("surface not supported by adapter")?;
        // CSS supplies display colours. WebGL's first format can apply
        // another sRGB conversion, washing out the entire palette.
        #[cfg(feature = "webgl")]
        {
            config.format = surface.get_capabilities(&adapter).formats.into_iter()
                .find(|format| !format.is_srgb())
                .ok_or("WebGL 2 has no suitable canvas colour format")?;
        }
        config.present_mode = wgpu::PresentMode::Fifo;
        surface.configure(&device, &config);

        let depth_view = create_depth(&device, width, height);

        // --- 2D region resources ---
        let quad_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("quad"),
            source: wgpu::ShaderSource::Wgsl(QUAD_SHADER.into()),
        });
        let quad_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("quad bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let quad_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("quad pl"),
            bind_group_layouts: &[&quad_bgl],
            push_constant_ranges: &[],
        });
        let quad_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("quad pipeline"),
            layout: Some(&quad_pl),
            vertex: wgpu::VertexState {
                module: &quad_module,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &quad_module,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(config.format.into())],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: false,
                depth_compare: wgpu::CompareFunction::Always,
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("nearest"),
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });

        let palette = Palette::default();
        let mk_uniform = |label: &str, u: RegionUniform| {
            use wgpu::util::DeviceExt;
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label),
                contents: bytemuck::bytes_of(&u),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            })
        };
        let rule30_uniform = mk_uniform("rule30 u", palette.rule30.uniform());
        let gol_uniform = mk_uniform("gol u", palette.gol.uniform());

        // --- 3D region resources ---
        let cube_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("cube"),
            source: wgpu::ShaderSource::Wgsl(CUBE_SHADER.into()),
        });
        let cube_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("cube bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }, wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Uint,
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        });
        let cube_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("cube pl"),
            bind_group_layouts: &[&cube_bgl],
            push_constant_ranges: &[],
        });
        let make_pipeline = |label, vs, fs, depth| device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(label),
            layout: Some(&cube_pl),
            vertex: wgpu::VertexState {
                module: &cube_module,
                entry_point: Some(vs),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &cube_module,
                entry_point: Some(fs),
                compilation_options: Default::default(),
                targets: &[Some(config.format.into())],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: depth,
                depth_compare: if depth { wgpu::CompareFunction::Less } else { wgpu::CompareFunction::Always },
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        let stage_pipeline = make_pipeline("stage", "vs_stage", "fs_stage", false);
        let cube_pipeline = make_pipeline("cubes", "vs_main", "fs_main", true);

        let cube_uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("cube u"),
            size: std::mem::size_of::<CubeUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let faces = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("faces"),
            size: wgpu::Extent3d { width: FACE_WIDTH, height: (3 * CELL_BUDGET as u32).div_ceil(FACE_WIDTH), depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba16Uint,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let face_view = faces.create_view(&Default::default());
        let cube_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("cube bg"),
            layout: &cube_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: cube_uniform.as_entire_binding(),
            }, wgpu::BindGroupEntry {
                binding: 1, resource: wgpu::BindingResource::TextureView(&face_view)
            }],
        });

        Ok(Renderer {
            surface,
            device,
            queue,
            config,
            depth_view,
            quad_pipeline,
            quad_bgl,
            sampler,
            rule30_uniform,
            gol_uniform,
            rule30_tex: None,
            gol_tex: None,
            cube_pipeline,
            cube_uniform,
            cube_bind_group,
            stage_pipeline,
            faces,
            face_count: 0,
            face_data: Vec::new(),
            palette,
        })
    }

    pub fn set_palette(&mut self, palette: Palette) {
        self.palette = palette;
        self.queue.write_buffer(&self.rule30_uniform, 0, bytemuck::bytes_of(&palette.rule30.uniform()));
        self.queue.write_buffer(&self.gol_uniform, 0, bytemuck::bytes_of(&palette.gol.uniform()));
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        self.config.width = width.max(8);
        self.config.height = height.max(24);
        self.surface.configure(&self.device, &self.config);
        self.depth_view = create_depth(&self.device, self.config.width, self.config.height);
    }

    fn region_texture(&self, label: &str, width: u32, height: u32, uniform: &wgpu::Buffer) -> RegionTexture {
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(label),
            layout: &self.quad_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.sampler) },
            ],
        });
        RegionTexture { texture, bind_group, width, height }
    }

    /// Upload the Rule 30 region as grayscale bytes (row-major, top first).
    pub fn upload_rule30(&mut self, width: u32, height: u32, data: &[u8]) {
        if self.rule30_tex.as_ref().map(|t| (t.width, t.height)) != Some((width, height)) {
            self.rule30_tex = Some(self.region_texture("rule30 tex", width, height, &self.rule30_uniform));
        }
        let tex = &self.rule30_tex.as_ref().unwrap().texture;
        Self::write_region(&self.queue, tex, width, height, data);
    }

    pub fn upload_gol(&mut self, width: u32, height: u32, data: &[u8]) {
        if self.gol_tex.as_ref().map(|t| (t.width, t.height)) != Some((width, height)) {
            self.gol_tex = Some(self.region_texture("gol tex", width, height, &self.gol_uniform));
        }
        let tex = &self.gol_tex.as_ref().unwrap().texture;
        Self::write_region(&self.queue, tex, width, height, data);
    }

    fn write_region(queue: &wgpu::Queue, texture: &wgpu::Texture, width: u32, height: u32, data: &[u8]) {
        // Queue writes accept tightly packed rows (unlike buffer copies).
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width),
                rows_per_image: None,
            },
            wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        );
    }

    // Batch all faces in one draw. Thousands of tiny instances are
    // especially costly on software adapters. Integer textures work on
    // WebGL 2 as well, and need no storage-buffer features.
    fn upload_faces(&mut self, ca: &Ca3d, eye: Vec3) {
        faces::collect(ca, eye, &mut self.face_data);
        self.face_count = self.face_data.len() as u32;
        if self.face_count == 0 {
            return;
        }
        let rows = self.face_count.div_ceil(FACE_WIDTH);
        self.face_data.resize((rows * FACE_WIDTH) as usize, [0; 4]);
        self.queue.write_texture(
            self.faces.as_image_copy(),
            bytemuck::cast_slice(&self.face_data),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(FACE_WIDTH * std::mem::size_of::<Face>() as u32),
                rows_per_image: None,
            },
            wgpu::Extent3d { width: FACE_WIDTH, height: rows, depth_or_array_layers: 1 },
        );
    }

    /// `b1`, `b2`: region boundaries in device pixels measured from the top
    /// (0 < b1 < b2 < height). Returns false to retry a missed frame.
    pub fn render(&mut self, b1: f32, b2: f32, cam: Camera, ca: &Ca3d) -> bool {
        let (nx, ny, nz) = (ca.nx, ca.ny, ca.nz);
        let (w, h) = (self.config.width as f32, self.config.height as f32);
        let b1 = b1.clamp(8.0, h - 16.0);
        let b2 = b2.clamp(b1 + 8.0, h - 8.0);

        // Static orbit camera for the 3D region (see `Camera`)
        let aspect = w / b1.max(1.0);
        let (center, eye) = camera_position(cam, nx, nz);
        self.upload_faces(ca, eye);
        let view = Mat4::look_at_rh(eye, center, Vec3::Y);
        let far = cam.distance + (nx.max(ny).max(nz) as f32) * 2.0;
        let proj = Mat4::perspective_rh(cam.fov_deg.to_radians(), aspect.max(0.05), 1.0, far);
        let p = &self.palette;
        let rgba = |c: [f32; 3]| [c[0], c[1], c[2], 1.0];
        let u3 = CubeUniform {
            view_proj: (proj * view).to_cols_array_2d(),
            sky: [p.clear[0], p.clear[1], p.clear[2], p.cube_ambient],
            grid: [nx as f32, ny as f32, nz as f32, ca.preset.states as f32],
            alive: rgba(p.cube_alive),
            fade_a: rgba(p.cube_fade_a),
            fade_b: rgba(p.cube_fade_b),
            tint: rgba(p.cube_tint),
        };
        self.queue.write_buffer(&self.cube_uniform, 0, bytemuck::bytes_of(&u3));

        let frame = match self.surface.get_current_texture() {
            Ok(f) => f,
            Err(_) => {
                self.surface.configure(&self.device, &self.config);
                match self.surface.get_current_texture() {
                    Ok(f) => f,
                    Err(_) => return false,
                }
            }
        };
        let view = frame.texture.create_view(&Default::default());
        let mut encoder = self.device.create_command_encoder(&Default::default());
        self.record_pass(&mut encoder, &view, b1, b2, w, h);
        self.queue.submit([encoder.finish()]);
        frame.present();
        true
    }

    fn record_pass(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        b1: f32,
        b2: f32,
        w: f32,
        h: f32,
    ) {
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("main"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: self.palette.clear[0] as f64,
                            g: self.palette.clear[1] as f64,
                            b: self.palette.clear[2] as f64,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                occlusion_query_set: None,
                timestamp_writes: None,
            });

            pass.set_viewport(0.0, 0.0, w, b1, 0.0, 1.0);
            pass.set_pipeline(&self.stage_pipeline);
            pass.set_bind_group(0, &self.cube_bind_group, &[]);
            pass.draw(0..12, 0..1);
            if self.face_count > 0 {
                pass.set_pipeline(&self.cube_pipeline);
                pass.draw(0..6 * self.face_count, 0..1);
            }

            // Middle region: Game of Life
            if let Some(t) = &self.gol_tex {
                pass.set_viewport(0.0, b1, w, b2 - b1, 0.0, 1.0);
                pass.set_pipeline(&self.quad_pipeline);
                pass.set_bind_group(0, &t.bind_group, &[]);
                pass.draw(0..3, 0..1);
            }

            // Bottom region: Rule 30
            if let Some(t) = &self.rule30_tex {
                pass.set_viewport(0.0, b2, w, h - b2, 0.0, 1.0);
                pass.set_pipeline(&self.quad_pipeline);
                pass.set_bind_group(0, &t.bind_group, &[]);
                pass.draw(0..3, 0..1);
            }
        }
    }
}

fn create_depth(device: &wgpu::Device, width: u32, height: u32) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("depth"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        })
        .create_view(&Default::default())
}

fn camera_position(cam: Camera, nx: usize, nz: usize) -> (Vec3, Vec3) {
    let center = Vec3::new(nx as f32 / 2.0, cam.target_y, nz as f32 / 2.0);
    let az = cam.azimuth_deg.to_radians();
    let el = cam.elevation_deg.to_radians();
    let eye = center
        + cam.distance
        * Vec3::new(el.cos() * az.cos(), el.sin(), el.cos() * az.sin());
    (center, eye)
}
