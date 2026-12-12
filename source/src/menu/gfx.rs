//! Tiny GPU 2D renderer for the Ludora menu: rounded rectangles (SDF) and text from a
//! fontdue glyph atlas, one wgpu pipeline, rebuilt vertex buffer each frame.

use std::collections::HashMap;
use std::sync::Arc;
use wgpu::util::DeviceExt;
use winit::window::Window;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Vertex {
    pos: [f32; 2],
    uv: [f32; 2],
    color: [f32; 4],
    local: [f32; 2],
    half: [f32; 2],
    radius: f32,
    kind: f32,
}

const SHADER: &str = r#"
struct U { screen: vec2<f32>, _pad: vec2<f32> };
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var atlas: texture_2d<f32>;
@group(0) @binding(2) var samp: sampler;

struct VOut {
  @builtin(position) pos: vec4<f32>,
  @location(0) uv: vec2<f32>,
  @location(1) color: vec4<f32>,
  @location(2) local: vec2<f32>,
  @location(3) half: vec2<f32>,
  @location(4) radius: f32,
  @location(5) kind: f32,
};

@vertex
fn vs_main(@location(0) pos: vec2<f32>, @location(1) uv: vec2<f32>, @location(2) color: vec4<f32>,
           @location(3) local: vec2<f32>, @location(4) half: vec2<f32>, @location(5) radius: f32, @location(6) kind: f32) -> VOut {
  var o: VOut;
  let ndc = pos / u.screen * 2.0 - vec2<f32>(1.0, 1.0);
  o.pos = vec4<f32>(ndc.x, -ndc.y, 0.0, 1.0);
  o.uv = uv; o.color = color; o.local = local; o.half = half; o.radius = radius; o.kind = kind;
  return o;
}

@fragment
fn fs_main(i: VOut) -> @location(0) vec4<f32> {
  var a = 1.0;
  if (i.kind < 0.5) {
    let q = abs(i.local) - i.half + vec2<f32>(i.radius, i.radius);
    let d = length(max(q, vec2<f32>(0.0, 0.0))) + min(max(q.x, q.y), 0.0) - i.radius;
    a = clamp(0.5 - d, 0.0, 1.0);
  } else {
    a = textureSample(atlas, samp, i.uv).r;
  }
  return vec4<f32>(i.color.rgb * i.color.a * a, i.color.a * a);
}
"#;

#[derive(Clone, Copy)]
struct Glyph {
    u0: f32,
    v0: f32,
    u1: f32,
    v1: f32,
    w: f32,
    h: f32,
    xmin: f32,
    ymin: f32,
    advance: f32,
}

pub struct Gfx {
    pub window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    pipeline: wgpu::RenderPipeline,
    bind: wgpu::BindGroup,
    ubuf: wgpu::Buffer,
    atlas: wgpu::Texture,
    font: fontdue::Font,
    glyphs: HashMap<(char, u32), Glyph>,
    shelf_x: u32,
    shelf_y: u32,
    shelf_h: u32,
    verts: Vec<Vertex>,
    pub scale: f32,
}

const ATLAS: u32 = 1024;

fn load_font() -> fontdue::Font {
    for p in ["C:/Windows/Fonts/segoeui.ttf", "C:/Windows/Fonts/arial.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"] {
        if let Ok(b) = std::fs::read(p) {
            if let Ok(f) = fontdue::Font::from_bytes(b, fontdue::FontSettings::default()) {
                return f;
            }
        }
    }
    panic!("no system font found");
}

impl Gfx {
    /// `logical` is the intended window size; the real inner size can lag behind on creation.
    pub fn new(window: Arc<Window>, logical: (f32, f32)) -> Gfx {
        let sf = window.scale_factor() as f32;
        let size = winit::dpi::PhysicalSize::new((logical.0 * sf).round() as u32, (logical.1 * sf).round() as u32);
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor { backends: wgpu::Backends::VULKAN, ..Default::default() });
        let surface = instance.create_surface(window.clone()).expect("surface");
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            compatible_surface: Some(&surface),
            force_fallback_adapter: false,
        }))
        .expect("no GPU adapter");
        let (device, queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor { label: Some("ludora-menu"), required_features: wgpu::Features::empty(), required_limits: adapter.limits(), memory_hints: Default::default() },
            None,
        ))
        .expect("device");
        let caps = surface.get_capabilities(&adapter);
        let format = caps.formats.iter().copied().find(|f| !f.is_srgb()).unwrap_or(caps.formats[0]);
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: wgpu::PresentMode::Fifo,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&device, &config);

        let atlas = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("atlas"),
            size: wgpu::Extent3d { width: ATLAS, height: ATLAS, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = atlas.create_view(&Default::default());
        let samp = device.create_sampler(&wgpu::SamplerDescriptor { mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, ..Default::default() });
        let ubuf = device.create_buffer(&wgpu::BufferDescriptor { label: None, size: 16, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::VERTEX, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 2, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
            ],
        });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: ubuf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&samp) },
            ],
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: None, source: wgpu::ShaderSource::Wgsl(SHADER.into()) });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[&bgl], push_constant_ranges: &[] });
        let attrs = wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x4, 3 => Float32x2, 4 => Float32x2, 5 => Float32, 6 => Float32];
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: None,
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_main"),
                buffers: &[wgpu::VertexBufferLayout { array_stride: std::mem::size_of::<Vertex>() as u64, step_mode: wgpu::VertexStepMode::Vertex, attributes: &attrs }],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState { format, blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING), write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview: None,
            cache: None,
        });
        let scale = window.scale_factor() as f32;
        Gfx { window, surface, device, queue, config, pipeline, bind, ubuf, atlas, font: load_font(), glyphs: HashMap::new(), shelf_x: 0, shelf_y: 0, shelf_h: 0, verts: Vec::new(), scale }
    }

    pub fn resize(&mut self, w: u32, h: u32) {
        self.config.width = w.max(1);
        self.config.height = h.max(1);
        self.surface.configure(&self.device, &self.config);
    }

    pub fn size(&self) -> (f32, f32) {
        (self.config.width as f32 / self.scale, self.config.height as f32 / self.scale)
    }

    fn glyph(&mut self, c: char, px: u32) -> Glyph {
        if let Some(g) = self.glyphs.get(&(c, px)) {
            return *g;
        }
        let (m, bmp) = self.font.rasterize(c, px as f32);
        let (w, h) = (m.width as u32, m.height as u32);
        if self.shelf_x + w + 1 > ATLAS {
            self.shelf_x = 0;
            self.shelf_y += self.shelf_h + 1;
            self.shelf_h = 0;
        }
        if self.shelf_y + h + 1 > ATLAS {
            // atlas full: start over (rare; UI uses few sizes)
            self.glyphs.clear();
            self.shelf_x = 0;
            self.shelf_y = 0;
            self.shelf_h = 0;
        }
        let (x, y) = (self.shelf_x, self.shelf_y);
        if w > 0 && h > 0 {
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo { texture: &self.atlas, mip_level: 0, origin: wgpu::Origin3d { x, y, z: 0 }, aspect: wgpu::TextureAspect::All },
                &bmp,
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w), rows_per_image: Some(h) },
                wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            );
        }
        self.shelf_x += w + 1;
        self.shelf_h = self.shelf_h.max(h);
        let a = ATLAS as f32;
        let g = Glyph { u0: x as f32 / a, v0: y as f32 / a, u1: (x + w) as f32 / a, v1: (y + h) as f32 / a, w: w as f32, h: h as f32, xmin: m.xmin as f32, ymin: m.ymin as f32, advance: m.advance_width };
        self.glyphs.insert((c, px), g);
        g
    }

    fn quad(&mut self, x: f32, y: f32, w: f32, h: f32, uv: [f32; 4], color: [f32; 4], radius: f32, kind: f32) {
        let s = self.scale;
        let (x, y, w, h, r) = (x * s, y * s, w * s, h * s, radius * s);
        let half = [w / 2.0, h / 2.0];
        let c = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 0.0), (1.0, 1.0), (0.0, 1.0)];
        for (fx, fy) in c {
            self.verts.push(Vertex {
                pos: [x + fx * w, y + fy * h],
                uv: [uv[0] + fx * (uv[2] - uv[0]), uv[1] + fy * (uv[3] - uv[1])],
                color,
                local: [(fx - 0.5) * w, (fy - 0.5) * h],
                half,
                radius: r,
                kind,
            });
        }
    }

    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, radius: f32, color: [f32; 4]) {
        self.quad(x, y, w, h, [0.0; 4], color, radius.min(w / 2.0).min(h / 2.0), 0.0);
    }

    pub fn measure(&mut self, text: &str, size: f32) -> f32 {
        let px = (size * self.scale).round() as u32;
        text.chars().map(|c| self.glyph(c, px).advance).sum::<f32>() / self.scale
    }

    /// Draw text with its baseline at y + size*0.8; returns the width.
    pub fn text(&mut self, x: f32, y: f32, text: &str, size: f32, color: [f32; 4]) -> f32 {
        let s = self.scale;
        let px = (size * s).round() as u32;
        let base = (y + size * 0.8) * s;
        let mut pen = x * s;
        for c in text.chars() {
            let g = self.glyph(c, px);
            if g.w > 0.0 {
                let gx = (pen + g.xmin).round();
                let gy = (base - g.ymin - g.h).round();
                self.quad(gx / s, gy / s, g.w / s, g.h / s, [g.u0, g.v0, g.u1, g.v1], color, 0.0, 1.0);
            }
            pen += g.advance;
        }
        (pen / s) - x
    }

    /// Render the queued frame into an offscreen texture and save it as PNG (no window needed).
    pub fn capture(&mut self, clear: [f32; 4], path: &std::path::Path) -> Result<(), String> {
        let (w, h) = (self.config.width, self.config.height);
        let tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("capture"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.config.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = tex.create_view(&Default::default());
        self.queue.write_buffer(&self.ubuf, 0, bytemuck::cast_slice(&[w as f32, h as f32, 0.0, 0.0]));
        let vb = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents: bytemuck::cast_slice(&self.verts), usage: wgpu::BufferUsages::VERTEX });
        let row = (w * 4 + 255) / 256 * 256;
        let out = self.device.create_buffer(&wgpu::BufferDescriptor { label: None, size: (row * h) as u64, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
        let mut enc = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color { r: clear[0] as f64, g: clear[1] as f64, b: clear[2] as f64, a: 1.0 }), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.bind, &[]);
            pass.set_vertex_buffer(0, vb.slice(..));
            pass.draw(0..self.verts.len() as u32, 0..1);
        }
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo { texture: &tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            wgpu::TexelCopyBufferInfo { buffer: &out, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(h) } },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        self.queue.submit([enc.finish()]);
        self.verts.clear();
        let slice = out.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        self.device.poll(wgpu::Maintain::Wait);
        let data = slice.get_mapped_range();
        let bgra = matches!(self.config.format, wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb);
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            let r = &data[(y * row) as usize..(y * row + w * 4) as usize];
            for px in r.chunks(4) {
                if bgra { rgba.extend_from_slice(&[px[2], px[1], px[0], 255]) } else { rgba.extend_from_slice(&[px[0], px[1], px[2], 255]) }
            }
        }
        let f = std::fs::File::create(path).map_err(|e| e.to_string())?;
        let mut enc = png::Encoder::new(std::io::BufWriter::new(f), w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header().map_err(|e| e.to_string())?.write_image_data(&rgba).map_err(|e| e.to_string())
    }

    pub fn frame(&mut self, clear: [f32; 4]) {
        let Ok(tex) = self.surface.get_current_texture() else {
            self.surface.configure(&self.device, &self.config);
            self.verts.clear();
            return;
        };
        let view = tex.texture.create_view(&Default::default());
        self.queue.write_buffer(&self.ubuf, 0, bytemuck::cast_slice(&[self.config.width as f32, self.config.height as f32, 0.0, 0.0]));
        let vb = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents: bytemuck::cast_slice(&self.verts), usage: wgpu::BufferUsages::VERTEX });
        let mut enc = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color { r: clear[0] as f64, g: clear[1] as f64, b: clear[2] as f64, a: 1.0 }), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.bind, &[]);
            pass.set_vertex_buffer(0, vb.slice(..));
            pass.draw(0..self.verts.len() as u32, 0..1);
        }
        self.queue.submit([enc.finish()]);
        tex.present();
        self.verts.clear();
    }
}
