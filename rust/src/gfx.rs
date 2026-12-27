//! GPU renderer. Each frame is drawn into `final`, and that is copied to the screen.
use crate::atlas::{self, Atlas};
use bytemuck::{Pod, Zeroable};

pub const WORK_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Default)]
pub struct Quad {
    pub rect: [f32; 4],
    pub uv: [f32; 4],
    pub color: [f32; 4],
    pub color2: [f32; 4],
    pub params: [f32; 4], // radius, kind (0 fill, 1 glyph, 2 gradient, 3 shadow, 4 picture), softness, border
}

#[derive(Default)]
pub struct Frame {
    pub clear: [f32; 4],
    /// Where the system's screen goes, in pixels, under everything else.
    pub screen: Option<[f32; 4]>,
    pub scene: Vec<Quad>,
    /// Sheets and dialogs, over the page.
    pub top: Vec<Quad>,
}

/// A ROM's picture, as `cover.rs` makes it. All of them are in one texture, a place for each.
pub const COVER: (u32, u32) = (720, 1080);
pub const COVERS: usize = 8;
/// Pictures that wait to go to the graphics card: the place, and its RGBA pixels.
pub static NEW_COVERS: std::sync::Mutex<Vec<(usize, Vec<u8>)>> = std::sync::Mutex::new(Vec::new());

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Globals { size: [f32; 2], srgb: f32, scale: f32 }

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct PassU { dir: [f32; 2], srgb: f32, _pad: f32 }

struct Tex { tex: wgpu::Texture, view: wgpu::TextureView }

fn tex(device: &wgpu::Device, w: u32, h: u32, format: wgpu::TextureFormat, label: &str) -> Tex {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d { width: w.max(1), height: h.max(1), depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let view = tex.create_view(&Default::default());
    Tex { tex, view }
}

struct Targets { w: u32, h: u32, final_: Tex, bg_present: wgpu::BindGroup }

pub struct Renderer {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    sampler: wgpu::Sampler,
    globals: wgpu::Buffer,
    u_copy: wgpu::Buffer,
    u_present: wgpu::Buffer,
    atlas_tex: wgpu::Texture,
    covers: Tex,
    blit_bgl: wgpu::BindGroupLayout,
    shape_bg: wgpu::BindGroup,
    shape_pipe: wgpu::RenderPipeline,
    copy_pipe: wgpu::RenderPipeline,
    blit_shader: wgpu::ShaderModule,
    blit_layout: wgpu::PipelineLayout,
    present_pipe: Option<(wgpu::TextureFormat, wgpu::RenderPipeline)>,
    targets: Option<Targets>,
    /// The system's screen: its picture and its size.
    screen: Option<(Tex, wgpu::BindGroup, u32, u32)>,
    bufs: [Option<(wgpu::Buffer, u64)>; 2],
}

const PREMUL: wgpu::BlendState = wgpu::BlendState {
    color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha, operation: wgpu::BlendOperation::Add },
    alpha: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha, operation: wgpu::BlendOperation::Add },
};

fn attrs(n: u32) -> Vec<wgpu::VertexAttribute> {
    (0..n).map(|i| wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 16 * i as u64, shader_location: i }).collect()
}

fn entry_tex(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
        count: None,
    }
}
fn entry_uniform() -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::VERTEX_FRAGMENT, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None }
}
fn entry_sampler() -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry { binding: 2, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None }
}

impl Renderer {
    pub fn new(device: wgpu::Device, queue: wgpu::Queue) -> Self {
        let uniform = |label: &str, size: u64| device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let globals = uniform("globals", 16);
        let (u_copy, u_present) = (uniform("copy", 16), uniform("present", 16));
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });
        let atlas_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("atlas"),
            size: wgpu::Extent3d { width: atlas::SIZE, height: atlas::SIZE, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let atlas_view = atlas_tex.create_view(&Default::default());
        let covers = tex(&device, COVER.0 * 4, COVER.1 * 2, WORK_FORMAT, "covers");

        let shape_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("shape"), entries: &[entry_uniform(), entry_tex(1), entry_sampler(), entry_tex(3)] });
        let blit_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("blit"), entries: &[entry_uniform(), entry_tex(1), entry_sampler()] });
        let shape_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("shape"),
            layout: &shape_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&atlas_view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&sampler) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&covers.view) },
            ],
        });

        let module = |label: &str, src: &str| device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some(label), source: wgpu::ShaderSource::Wgsl(src.into()) });
        let shape_shader = module("shape", include_str!("shaders/shape.wgsl"));
        let blit_shader = module("blit", include_str!("shaders/blit.wgsl"));
        let layout = |bgl: &wgpu::BindGroupLayout| device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(bgl)], immediate_size: 0 });
        let shape_layout = layout(&shape_bgl);
        let blit_layout = layout(&blit_bgl);

        let quad_attrs = attrs(5);
        let instanced = |shader: &wgpu::ShaderModule, layout: &wgpu::PipelineLayout, stride: u64, a: &[wgpu::VertexAttribute], label: &str| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(layout),
                vertex: wgpu::VertexState {
                    module: shader,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout { array_stride: stride, step_mode: wgpu::VertexStepMode::Instance, attributes: a })],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: shader,
                    entry_point: Some("fs"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState { format: WORK_FORMAT, blend: Some(PREMUL), write_mask: wgpu::ColorWrites::ALL })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let shape_pipe = instanced(&shape_shader, &shape_layout, std::mem::size_of::<Quad>() as u64, &quad_attrs, "shape");
        let copy_pipe = Self::blit_pipe(&device, &blit_shader, &blit_layout, "fs_copy", WORK_FORMAT, None);

        Renderer {
            device, queue, sampler, globals, u_copy, u_present, atlas_tex, covers,
            blit_bgl, shape_bg, shape_pipe, copy_pipe,
            blit_shader, blit_layout, present_pipe: None, targets: None, screen: None, bufs: Default::default(),
        }
    }

    fn blit_pipe(device: &wgpu::Device, shader: &wgpu::ShaderModule, layout: &wgpu::PipelineLayout, fs: &str, format: wgpu::TextureFormat, blend: Option<wgpu::BlendState>) -> wgpu::RenderPipeline {
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(fs),
            layout: Some(layout),
            vertex: wgpu::VertexState { module: shader, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState { module: shader, entry_point: Some(fs), compilation_options: Default::default(), targets: &[Some(wgpu::ColorTargetState { format, blend, write_mask: wgpu::ColorWrites::ALL })] }),
            multiview_mask: None,
            cache: None,
        })
    }

    fn blit_bg(&self, u: &wgpu::Buffer, src: &wgpu::TextureView) -> wgpu::BindGroup {
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.blit_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: u.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(src) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.sampler) },
            ],
        })
    }

    fn ensure_targets(&mut self, w: u32, h: u32) {
        if matches!(&self.targets, Some(t) if t.w == w && t.h == h) { return; }
        let final_ = tex(&self.device, w, h, WORK_FORMAT, "final");
        let bg_present = self.blit_bg(&self.u_present, &final_.view);
        self.targets = Some(Targets { w, h, final_, bg_present });
    }

    fn upload<T: Pod>(&mut self, slot: usize, data: &[T]) -> Option<wgpu::Buffer> {
        if data.is_empty() { return None; }
        let bytes: &[u8] = bytemuck::cast_slice(data);
        let need = bytes.len() as u64;
        let fits = matches!(&self.bufs[slot], Some((_, cap)) if *cap >= need);
        if !fits {
            let cap = need.next_power_of_two().max(4096);
            let b = self.device.create_buffer(&wgpu::BufferDescriptor { label: Some("instances"), size: cap, usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
            self.bufs[slot] = Some((b, cap));
        }
        let (b, _) = self.bufs[slot].as_ref().unwrap();
        self.queue.write_buffer(b, 0, bytes);
        Some(b.clone())
    }

    fn sync_atlas(&mut self, atlas: &mut Atlas) {
        if !atlas.dirty { return; }
        atlas.dirty = false;
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &self.atlas_tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            &atlas.data,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(atlas::SIZE), rows_per_image: Some(atlas::SIZE) },
            wgpu::Extent3d { width: atlas::SIZE, height: atlas::SIZE, depth_or_array_layers: 1 },
        );
    }

    fn sync_covers(&self) {
        for (i, px) in NEW_COVERS.lock().unwrap().drain(..) {
            let origin = wgpu::Origin3d { x: (i % 4) as u32 * COVER.0, y: (i / 4 % 2) as u32 * COVER.1, z: 0 };
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo { texture: &self.covers.tex, mip_level: 0, origin, aspect: wgpu::TextureAspect::All },
                &px,
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(COVER.0 * 4), rows_per_image: None },
                wgpu::Extent3d { width: COVER.0, height: COVER.1, depth_or_array_layers: 1 },
            );
        }
    }

    /// Takes over what the system drew since the last frame.
    fn sync_screen(&mut self) {
        let mut s = crate::androgpu::SCREEN.lock().unwrap();
        let (w, h) = (s.w, s.h);
        let Some((mut y, mut px)) = s.changed() else { return };
        if !matches!(&self.screen, Some((_, _, sw, sh)) if (*sw, *sh) == (w, h)) {
            let t = tex(&self.device, w, h, wgpu::TextureFormat::Bgra8Unorm, "screen");
            let bg = self.blit_bg(&self.u_copy, &t.view);
            self.screen = Some((t, bg, w, h));
            if px.len() < (w * h * 4) as usize { (y, px) = (0, s.px.clone()); }
        }
        drop(s);
        let t = &self.screen.as_ref().unwrap().0;
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &t.tex, mip_level: 0, origin: wgpu::Origin3d { x: 0, y, z: 0 }, aspect: wgpu::TextureAspect::All },
            &px,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: None },
            wgpu::Extent3d { width: w, height: px.len() as u32 / (w * 4), depth_or_array_layers: 1 },
        );
    }

    /// Draws `frame` into the internal `final` texture (w x h pixels).
    pub fn render(&mut self, frame: &Frame, atlas: &mut Atlas, w: u32, h: u32, scale: f32) {
        self.ensure_targets(w, h);
        self.sync_atlas(atlas);
        self.sync_covers();
        if frame.screen.is_some() { crate::speed::WINDOW.time(|| self.sync_screen()); }
        self.queue.write_buffer(&self.globals, 0, bytemuck::bytes_of(&Globals { size: [w as f32, h as f32], srgb: 0.0, scale }));
        self.queue.write_buffer(&self.u_copy, 0, bytemuck::bytes_of(&PassU { dir: [0.0, 0.0], srgb: 0.0, _pad: 0.0 }));
        let lists = [(self.upload(0, &frame.scene), frame.scene.len()), (self.upload(1, &frame.top), frame.top.len())];
        let t = self.targets.as_ref().unwrap();
        let mut enc = self.device.create_command_encoder(&Default::default());
        let c = frame.clear;
        let clear = wgpu::Color { r: c[0] as f64, g: c[1] as f64, b: c[2] as f64, a: 1.0 };
        {
            let mut p = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &t.final_.view, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(clear), store: wgpu::StoreOp::Store } })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            if let (Some([x, y, sw, sh]), Some((_, bg, ..))) = (frame.screen, &self.screen) {
                p.set_viewport(x.max(0.0), y.max(0.0), sw.min(w as f32 - x.max(0.0)), sh.min(h as f32 - y.max(0.0)), 0.0, 1.0);
                p.set_pipeline(&self.copy_pipe);
                p.set_bind_group(0, bg, &[]);
                p.draw(0..3, 0..1);
                p.set_viewport(0.0, 0.0, w as f32, h as f32, 0.0, 1.0);
            }
            p.set_pipeline(&self.shape_pipe);
            p.set_bind_group(0, &self.shape_bg, &[]);
            for (b, n) in &lists {
                if let Some(b) = b { p.set_vertex_buffer(0, b.slice(..)); p.draw(0..6, 0..*n as u32); }
            }
        }
        self.queue.submit([enc.finish()]);
    }

    /// Copies the last rendered frame to a screen (swapchain) view.
    pub fn present(&mut self, view: &wgpu::TextureView, format: wgpu::TextureFormat) {
        if !matches!(&self.present_pipe, Some((f, _)) if *f == format) {
            let p = Self::blit_pipe(&self.device, &self.blit_shader, &self.blit_layout, "fs_copy", format, None);
            self.present_pipe = Some((format, p));
        }
        self.queue.write_buffer(&self.u_present, 0, bytemuck::bytes_of(&PassU { dir: [0.0, 0.0], srgb: if format.has_srgb_suffix() { 1.0 } else { 0.0 }, _pad: 0.0 }));
        let Some(t) = &self.targets else { return };
        let mut enc = self.device.create_command_encoder(&Default::default());
        {
            let mut p = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("present"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment { view, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store } })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            p.set_pipeline(&self.present_pipe.as_ref().unwrap().1);
            p.set_bind_group(0, &t.bg_present, &[]);
            p.draw(0..3, 0..1);
        }
        self.queue.submit([enc.finish()]);
    }

    /// Reads the last rendered frame back as RGBA8 (for screenshots).
    pub fn read_final(&self) -> (u32, u32, Vec<u8>) {
        let t = self.targets.as_ref().expect("render first");
        let row = (t.w * 4).div_ceil(256) * 256;
        let buf = self.device.create_buffer(&wgpu::BufferDescriptor { label: None, size: (row * t.h) as u64, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
        let mut enc = self.device.create_command_encoder(&Default::default());
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo { texture: &t.final_.tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            wgpu::TexelCopyBufferInfo { buffer: &buf, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(t.h) } },
            wgpu::Extent3d { width: t.w, height: t.h, depth_or_array_layers: 1 },
        );
        self.queue.submit([enc.finish()]);
        buf.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
        let data = buf.slice(..).get_mapped_range().expect("map");
        let mut out = Vec::with_capacity((t.w * t.h * 4) as usize);
        for y in 0..t.h { out.extend_from_slice(&data[(y * row) as usize..(y * row + t.w * 4) as usize]); }
        (t.w, t.h, out)
    }
}
