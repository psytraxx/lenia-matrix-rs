//! The GPU field: Lenia at `SIDE`×`SIDE` cells, `SIDE / N` per panel cell
//! each way, behind the curator's [`Field`] port. Rule and creatures are
//! scaled up by that factor, so the scenes play out as on the panel, in
//! far finer detail.
//!
//! Each step leaves a snapshot of the top-left quadrant (density and
//! growth) in a texture for the show, alternating between two so the last
//! two steps can be blended.

use bytemuck::{Pod, Zeroable};

use crate::gpu::{Gpu, buffer_entry, storage};
use crate::life::lenia::Params;
use crate::life::world::{Field, scaled_size};
use crate::life::zoo::Creature;
use crate::life::{N, Q, SCALE};

/// World side in cells: a power of two, at most 4096 (an FFT line must fit
/// workgroup memory). 2048 is about one cell per pixel on a 4K screen.
pub const SIDE: u32 = 2048;
/// Cells per panel cell, each way.
const CELL: u32 = SIDE / N as u32;
/// Threads per workgroup.
const WG: u32 = 256;
const BLOCKS: u64 = (Q * Q * 4) as u64;
/// The largest creature in the catalogue fits.
const MAX_CELLS: u64 = 256 * 256;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Uniforms {
    rule: [f32; 4],
    beta: [f32; 4],
    stamp: [u32; 4],
    stamp_size: [u32; 4],
    scale: [f32; 4],
}

struct Pipelines {
    kernel_rows: wgpu::ComputePipeline,
    cols_fwd: wgpu::ComputePipeline,
    kernel_store: wgpu::ComputePipeline,
    rows_fwd: wgpu::ComputePipeline,
    cols_conv: wgpu::ComputePipeline,
    rows_inv: wgpu::ComputePipeline,
    coarse: wgpu::ComputePipeline,
    fade: wgpu::ComputePipeline,
    symmetrize: wgpu::ComputePipeline,
    stamp: wgpu::ComputePipeline,
}

pub struct GpuField {
    gpu: Gpu,
    p: Pipelines,
    u: Uniforms,
    /// Steps per unit of Lenia time.
    t: f32,
    uniforms: wgpu::Buffer,
    cells: wgpu::Buffer,
    blocks: wgpu::Buffer,
    readback: wgpu::Buffer,
    /// Bind groups writing snapshot 0 and 1.
    bind: [wgpu::BindGroup; 2],
    snapshots: [wgpu::TextureView; 2],
    /// The newest snapshot.
    cur: usize,
}

impl GpuField {
    pub fn new(gpu: &Gpu) -> Self {
        let device = &gpu.device;
        let log_n = SIDE.trailing_zeros();
        let prelude = format!("const N: u32 = {SIDE}u;\nconst LOG_N: u32 = {log_n}u;\nconst WG: u32 = {WG}u;");
        let module = gpu.shader("field", &prelude, include_str!("field.wgsl"));
        use wgpu::BufferBindingType::Uniform;
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("field"),
            entries: &[
                buffer_entry(0, Uniform),
                buffer_entry(1, storage(false)),
                buffer_entry(2, storage(false)),
                buffer_entry(3, storage(false)),
                buffer_entry(4, storage(true)),
                buffer_entry(5, storage(true)),
                buffer_entry(6, storage(false)),
                wgpu::BindGroupLayoutEntry {
                    binding: 7,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: wgpu::TextureFormat::Rgba16Float,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("field"),
            bind_group_layouts: &[Some(&layout)],
            ..Default::default()
        });
        let c = |entry| gpu.compute(&pipeline_layout, &module, entry);
        let p = Pipelines {
            kernel_rows: c("kernel_rows"),
            cols_fwd: c("cols_fwd"),
            kernel_store: c("kernel_store"),
            rows_fwd: c("rows_fwd"),
            cols_conv: c("cols_conv"),
            rows_inv: c("rows_inv"),
            coarse: c("coarse"),
            fade: c("fade"),
            symmetrize: c("symmetrize"),
            stamp: c("stamp"),
        };

        use wgpu::BufferUsages as B;
        let cells2 = (SIDE * SIDE) as u64;
        let uniforms = gpu.buffer("uniforms", size_of::<Uniforms>() as u64, B::UNIFORM | B::COPY_DST);
        let a = gpu.buffer("a", cells2 * 4, B::STORAGE);
        let spec = gpu.buffer("spec", cells2 * 8, B::STORAGE);
        let khat = gpu.buffer("khat", cells2 * 4, B::STORAGE);
        let twiddle = gpu.buffer("twiddle", SIDE as u64 / 2 * 8, B::STORAGE | B::COPY_DST);
        let cells = gpu.buffer("cells", MAX_CELLS * 4, B::STORAGE | B::COPY_DST);
        let blocks = gpu.buffer("blocks", BLOCKS, B::STORAGE | B::COPY_SRC);
        let readback = gpu.buffer("readback", BLOCKS, B::MAP_READ | B::COPY_DST);
        // Twiddles exp(-2πi·k/N), computed in double precision.
        let tw: Vec<[f32; 2]> = (0..SIDE / 2)
            .map(|k| {
                let a = -std::f64::consts::TAU * k as f64 / SIDE as f64;
                [a.cos() as f32, a.sin() as f32]
            })
            .collect();
        gpu.queue.write_buffer(&twiddle, 0, bytemuck::cast_slice(&tw));

        let snapshot = || {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("snapshot"),
                    size: wgpu::Extent3d { width: SIDE / 2, height: SIDE / 2, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba16Float,
                    usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                    texture_binding_view_dimension: None,
                })
                .create_view(&Default::default())
        };
        let snapshots = [snapshot(), snapshot()];
        let bind = |view: &wgpu::TextureView| {
            let buffers = [&uniforms, &a, &spec, &khat, &twiddle, &cells, &blocks];
            let mut entries: Vec<_> = buffers
                .iter()
                .enumerate()
                .map(|(i, b)| wgpu::BindGroupEntry { binding: i as u32, resource: b.as_entire_binding() })
                .collect();
            entries.push(wgpu::BindGroupEntry { binding: 7, resource: wgpu::BindingResource::TextureView(view) });
            device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("field"), layout: &layout, entries: &entries })
        };
        let bind = [bind(&snapshots[0]), bind(&snapshots[1])];
        Self {
            gpu: gpu.clone(),
            p,
            u: Uniforms::zeroed(),
            t: 1.0,
            uniforms,
            cells,
            blocks,
            readback,
            bind,
            snapshots,
            cur: 0,
        }
    }

    /// The last two snapshots, older first: textures of the top-left
    /// quadrant, `SIDE / 2` square, density in `r` and growth in `g`.
    pub fn snapshots(&self) -> (&wgpu::TextureView, &wgpu::TextureView) {
        (&self.snapshots[1 - self.cur], &self.snapshots[self.cur])
    }

    /// Runs `passes` (pipeline, workgroups x, y) in order, after writing the
    /// uniforms; with `read`, reads the panel cell means back.
    fn run(&self, passes: &[(&wgpu::ComputePipeline, u32, u32)], read: bool) -> Option<Vec<f32>> {
        self.gpu.queue.write_buffer(&self.uniforms, 0, bytemuck::bytes_of(&self.u));
        let mut enc = self.gpu.device.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_compute_pass(&Default::default());
            // Each step writes the older snapshot, which becomes the newest.
            pass.set_bind_group(0, &self.bind[1 - self.cur], &[]);
            for &(pipeline, x, y) in passes {
                pass.set_pipeline(pipeline);
                pass.dispatch_workgroups(x, y, 1);
            }
        }
        if read {
            enc.copy_buffer_to_buffer(&self.blocks, 0, &self.readback, 0, BLOCKS);
        }
        self.gpu.queue.submit([enc.finish()]);
        read.then(|| bytemuck::cast_slice(&self.gpu.read(&self.readback)).to_vec())
    }

    /// Mean density of each panel cell of the top-left quadrant.
    fn means(&self) -> Vec<f32> {
        self.run(&[(&self.p.coarse, Q as u32, Q as u32)], true).unwrap()
    }
}

/// Workgroups of 16×16 covering `n`.
fn tiles(n: u32) -> u32 {
    n.div_ceil(16)
}

impl Field for GpuField {
    fn configure(&mut self, p: Params) {
        self.t = p.t;
        self.u.rule = [p.r * CELL as f32, p.mu, p.sigma, 0.0];
        self.u.beta = p.beta;
        self.u.stamp[3] = p.rings.clamp(1, 4) as u32;
        let p = &self.p;
        // kernel_store: one invocation per cell, rows of WG.
        self.run(&[(&p.kernel_rows, SIDE, 1), (&p.cols_fwd, SIDE, 1), (&p.kernel_store, SIDE / WG, SIDE)], false);
    }

    fn fade(&mut self, keep: f32) {
        self.u.scale[1] = keep;
        self.run(&[(&self.p.fade, tiles(SIDE), tiles(SIDE))], false);
    }

    fn stamp(&mut self, c: &Creature, x: usize, y: usize, o: u32) {
        let (w, h) = scaled_size(c);
        let (w, h) = (w as u32 * CELL, h as u32 * CELL);
        let (pw, ph) = if o & 1 != 0 { (h, w) } else { (w, h) };
        let src: Vec<f32> = c.cells.iter().map(|&v| v as f32 / 255.0).collect();
        self.gpu.queue.write_buffer(&self.cells, 0, bytemuck::cast_slice(&src));
        self.u.stamp = [x as u32 * CELL, y as u32 * CELL, o, self.u.stamp[3]];
        self.u.stamp_size = [pw, ph, c.w as u32, c.h as u32];
        self.u.scale[0] = SCALE * CELL as f32;
        self.run(&[(&self.p.stamp, tiles(pw), tiles(ph))], false);
    }

    fn symmetrize(&mut self) {
        self.run(&[(&self.p.symmetrize, tiles(SIDE / 2), tiles(SIDE / 2))], false);
    }

    fn step(&mut self, speed: f32) -> f32 {
        self.u.rule[3] = speed / self.t;
        let p = &self.p;
        let passes = [(&p.rows_fwd, SIDE, 1), (&p.cols_conv, SIDE, 1), (&p.rows_inv, SIDE / 2, 1), (&p.coarse, Q as u32, Q as u32)];
        let means = self.run(&passes, true).unwrap();
        self.cur = 1 - self.cur;
        4.0 * means.iter().sum::<f32>()
    }

    fn mass(&mut self) -> f32 {
        4.0 * self.means().iter().sum::<f32>()
    }

    fn coarse(&mut self, out: &mut [u8; Q * Q]) {
        for (o, m) in out.iter_mut().zip(self.means()) {
            *o = (m * 255.0) as u8;
        }
    }
}
