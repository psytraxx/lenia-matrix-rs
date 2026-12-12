//! The show on the GPU: the core's director picks effects and palettes and
//! its [`Pulse`] works out each frame's values, exactly as on the device;
//! the drawing itself is render.rs ported to shaders (look.wgsl draws the
//! quadrant with every effect, screen.wgsl mirrors it over the screen and
//! colours it), at the field's resolution instead of one LED per cell.

use bytemuck::{Pod, Zeroable};

use crate::field::GpuField;
use crate::gpu::Gpu;
use crate::life::canvas::DARK;
use crate::life::effects::{Director, Look};
use crate::life::palette::PALETTES;
use crate::life::ports::AudioIn;
use crate::life::render::{self, Cues, Pulse, Px};
use crate::life::{N, Q};

/// Palette colour cube side.
const LUT: u32 = 64;
/// The screen is an LED wall of this many LEDs per panel cell each way
/// (256 across the world: about 8 pixels apart at 4K), each a dot `DOT`
/// of the pitch wide, with a `GLOW` around it.
const LEDS: f32 = 4.0;
const DOT: f32 = 0.8;
const GLOW: f32 = 0.12;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct LookUniforms {
    hue: [f32; 4],
    warp: [f32; 4],
    more: [f32; 4],
    spark: [f32; 4],
    ints: [u32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct ScreenUniforms {
    size: [f32; 4],
    tint: [f32; 4],
}

pub struct Show {
    gpu: Gpu,
    director: Director,
    pulse: Pulse,
    look: Look,
    look_pipeline: wgpu::ComputePipeline,
    screen_pipeline: wgpu::RenderPipeline,
    look_uniforms: wgpu::Buffer,
    screen_uniforms: wgpu::Buffer,
    mirror: wgpu::Sampler,
    clamped: wgpu::Sampler,
    palettes: wgpu::TextureView,
    /// The last frame (feedback) and the one being drawn, over the
    /// quadrant, and their side.
    trails: [wgpu::TextureView; 2],
    side: u32,
    frame: u32,
}

/// Rust constants as WGSL ones, so the shaders use render.rs's values.
fn prelude() -> String {
    let f = |name: &str, v: f32| format!("const {name}: f32 = {v:?};\n");
    let i = |name: &str, v: i64| format!("const {name}: i32 = {v};\n");
    let u = |name: &str, v: u64| format!("const {name}: u32 = {v}u;\n");
    [
        i("N", N as i64),
        i("Q", Q as i64),
        i("HUE", render::HUE as i64),
        i("HUE_PER_DENSITY", render::HUE_PER_DENSITY as i64),
        i("HUE_PER_GROWTH", render::HUE_PER_GROWTH as i64),
        i("SPARKLE_MIN", render::SPARKLE_MIN as i64),
        u("TWINKLE_MS", render::TWINKLE_MS as u64),
        u("SPARKLE_ARM", render::SPARKLE_ARM as u64),
        f("SWIRL_RADIUS", render::SWIRL_RADIUS),
        f("RIPPLE_LENGTH", render::RIPPLE_LENGTH),
        f("BEAT_WAVE_WIDTH", render::BEAT_WAVE_WIDTH),
        f("TAU", render::TAU),
        i("DARK", DARK as i64),
        f("LEDS", LEDS),
        f("DOT", DOT),
        f("GLOW", GLOW),
        i("LUT", LUT as i64),
        i("PALETTES", PALETTES.len() as i64),
    ]
    .concat()
}

impl Show {
    /// A show drawing onto targets of `format`.
    pub fn new(gpu: &Gpu, format: wgpu::TextureFormat, seed: u32) -> Self {
        let device = &gpu.device;
        let prelude = prelude();
        let look_module = gpu.shader("look", &prelude, include_str!("look.wgsl"));
        let screen_module = gpu.shader("screen", &prelude, include_str!("screen.wgsl"));
        let look_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("look"),
            layout: None,
            module: &look_module,
            entry_point: Some("look"),
            compilation_options: Default::default(),
            cache: None,
        });
        let screen_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("screen"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &screen_module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &screen_module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(format.into())],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        use wgpu::BufferUsages as B;
        let look_uniforms = gpu.buffer("look", size_of::<LookUniforms>() as u64, B::UNIFORM | B::COPY_DST);
        let screen_uniforms = gpu.buffer("screen", size_of::<ScreenUniforms>() as u64, B::UNIFORM | B::COPY_DST);
        let sampler = |mode| {
            device.create_sampler(&wgpu::SamplerDescriptor {
                address_mode_u: mode,
                address_mode_v: mode,
                address_mode_w: mode,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            })
        };
        let director = Director::new(seed);
        Self {
            gpu: gpu.clone(),
            look: director.look(),
            director,
            pulse: Pulse::new(),
            look_pipeline,
            screen_pipeline,
            look_uniforms,
            screen_uniforms,
            mirror: sampler(wgpu::AddressMode::MirrorRepeat),
            clamped: sampler(wgpu::AddressMode::ClampToEdge),
            palettes: palettes(gpu),
            trails: [trail(gpu, 1), trail(gpu, 1)],
            side: 1,
            frame: 0,
        }
    }

    /// The effects and palette running now.
    pub fn look(&self) -> Look {
        self.look
    }

    /// Draws one frame at `now_ms` onto `target` (`width`×`height`): the
    /// field's last two snapshots blended by `t` (0..=256), of a species with
    /// hue offset step `hue`. Returns the new look when the director just
    /// switched.
    #[allow(clippy::too_many_arguments)]
    pub fn frame(
        &mut self,
        field: &GpuField,
        hue: u8,
        t: u32,
        now_ms: u64,
        audio: &impl AudioIn,
        target: &wgpu::TextureView,
        (width, height): (u32, u32),
    ) -> Option<Look> {
        let cues = Cues { now_ms, audio: audio.audio(now_ms), mix: self.director.update(now_ms) };
        let f = self.pulse.frame(&cues, hue);
        // The quadrant, half the screen's height: one texel per pixel.
        let side = height.div_ceil(2).max(1);
        if side != self.side {
            self.trails = [trail(&self.gpu, side), trail(&self.gpu, side)];
            self.side = side;
        }
        let look = LookUniforms {
            hue: [f.hue0 as f32, f.per_cell as f32, f.gain as f32 / 256.0, t.min(256) as f32 / 256.0],
            warp: [f.lens, f.ripple, f.phase, f.front],
            more: [f.push, f.twist, f.zoom, f.fade as f32 / 256.0],
            spark: [f.sparkle as f32 / 256.0, 0.0, 0.0, 0.0],
            ints: [f.now_ms as u32, f.sparkle_rate, 0, 0],
        };
        let index = |p| PALETTES.iter().position(|&q| q == p).unwrap_or(0) as f32;
        let fade = if f.tint.from == f.tint.to { 1.0 } else { f.tint.t.min(256) as f32 / 256.0 };
        let screen = ScreenUniforms {
            size: [width as f32, height as f32, height as f32 / N as f32, self.frame as f32],
            tint: [index(f.tint.from), index(f.tint.to), fade, 0.0],
        };
        self.frame = (self.frame + 1) % (1 << 20);
        let queue = &self.gpu.queue;
        queue.write_buffer(&self.look_uniforms, 0, bytemuck::bytes_of(&look));
        queue.write_buffer(&self.screen_uniforms, 0, bytemuck::bytes_of(&screen));

        let device = &self.gpu.device;
        let (prev, cur) = field.snapshots();
        let look_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("look"),
            layout: &self.look_pipeline.get_bind_group_layout(0),
            entries: &[
                entry(0, self.look_uniforms.as_entire_binding()),
                entry(1, wgpu::BindingResource::TextureView(prev)),
                entry(2, wgpu::BindingResource::TextureView(cur)),
                entry(3, wgpu::BindingResource::TextureView(&self.trails[0])),
                entry(4, wgpu::BindingResource::Sampler(&self.mirror)),
                entry(5, wgpu::BindingResource::TextureView(&self.trails[1])),
            ],
        });
        let screen_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("screen"),
            layout: &self.screen_pipeline.get_bind_group_layout(0),
            entries: &[
                entry(0, self.screen_uniforms.as_entire_binding()),
                entry(1, wgpu::BindingResource::TextureView(&self.trails[1])),
                entry(2, wgpu::BindingResource::Sampler(&self.mirror)),
                entry(3, wgpu::BindingResource::TextureView(&self.palettes)),
                entry(4, wgpu::BindingResource::Sampler(&self.clamped)),
            ],
        });
        let mut enc = device.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_compute_pass(&Default::default());
            pass.set_pipeline(&self.look_pipeline);
            pass.set_bind_group(0, &look_bind, &[]);
            pass.dispatch_workgroups(side.div_ceil(16), side.div_ceil(16), 1);
        }
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("screen"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.screen_pipeline);
            pass.set_bind_group(0, &screen_bind, &[]);
            pass.draw(0..3, 0..1);
        }
        queue.submit([enc.finish()]);
        self.trails.swap(0, 1);

        let switched = self.director.look() != self.look;
        self.look = self.director.look();
        switched.then_some(self.look)
    }
}

fn entry(binding: u32, resource: wgpu::BindingResource<'_>) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry { binding, resource }
}

/// A trail texture of `side`².
fn trail(gpu: &Gpu, side: u32) -> wgpu::TextureView {
    gpu.device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("trail"),
            size: wgpu::Extent3d { width: side, height: side, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        })
        .create_view(&Default::default())
}

/// Every palette as a colour cube, from the core's own `Palette::apply`.
fn palettes(gpu: &Gpu) -> wgpu::TextureView {
    let n = LUT as usize;
    let level = |i: usize| ((i * 255 + (n - 1) / 2) / (n - 1)) as u8;
    let mut texels = Vec::with_capacity(n * n * n * PALETTES.len() * 4);
    for p in PALETTES {
        for b in 0..n {
            for g in 0..n {
                for r in 0..n {
                    let c = p.apply(Px { r: level(r), g: level(g), b: level(b) });
                    texels.extend([c.r, c.g, c.b, 255]);
                }
            }
        }
    }
    let size = wgpu::Extent3d { width: LUT, height: LUT, depth_or_array_layers: LUT * PALETTES.len() as u32 };
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("palettes"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D3,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    gpu.queue.write_texture(
        texture.as_image_copy(),
        &texels,
        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(LUT * 4), rows_per_image: Some(LUT) },
        size,
    );
    texture.create_view(&Default::default())
}
