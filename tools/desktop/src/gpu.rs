//! The GPU: the fastest adapter there is, and helpers for the pipelines.

use std::borrow::Cow;

/// Adapter, device and queue, shared by the field and the show (all cheap
/// handles).
#[derive(Clone)]
pub struct Gpu {
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
}

impl Gpu {
    /// The high-performance adapter (a discrete card over an integrated one),
    /// able to draw to `surface` if there is one.
    pub fn new(instance: &wgpu::Instance, surface: Option<&wgpu::Surface<'_>>) -> Self {
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: surface,
            ..Default::default()
        }))
        .expect("no GPU adapter");
        let info = adapter.get_info();
        println!("gpu: {} ({:?})", info.name, info.backend);
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("lenia"),
            // The FFT keeps a whole line in workgroup memory.
            required_limits: wgpu::Limits {
                max_compute_workgroup_storage_size: 32 * 1024,
                ..wgpu::Limits::default()
            }
            .using_resolution(adapter.limits()),
            ..Default::default()
        }))
        .expect("cannot open the GPU");
        Self { adapter, device, queue }
    }

    /// The card's DRM render node, for its video encoder.
    pub fn render_node(&self) -> Option<String> {
        let bus = self.adapter.get_info().device_pci_bus_id;
        let path = format!("/dev/dri/by-path/pci-{bus}-render");
        (!bus.is_empty() && std::path::Path::new(&path).exists()).then_some(path)
    }

    /// A shader from WGSL source, after a prelude of constants.
    pub fn shader(&self, label: &str, prelude: &str, source: &str) -> wgpu::ShaderModule {
        self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some(label),
            source: wgpu::ShaderSource::Wgsl(Cow::Owned(format!("{prelude}\n{source}"))),
        })
    }

    /// A compute pipeline for `entry` of `module`, on `layout`.
    pub fn compute(&self, layout: &wgpu::PipelineLayout, module: &wgpu::ShaderModule, entry: &str) -> wgpu::ComputePipeline {
        self.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some(entry),
            layout: Some(layout),
            module,
            entry_point: Some(entry),
            compilation_options: Default::default(),
            cache: None,
        })
    }

    /// A storage buffer of `size` bytes.
    pub fn buffer(&self, label: &str, size: u64, usage: wgpu::BufferUsages) -> wgpu::Buffer {
        self.device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size, usage, mapped_at_creation: false })
    }

    /// Waits for the GPU to finish everything submitted, and reads `buffer`
    /// (mappable) back.
    pub fn read(&self, buffer: &wgpu::Buffer) -> Vec<u8> {
        let mut bytes = vec![0; buffer.size() as usize];
        self.read_into(buffer, &mut bytes);
        bytes
    }

    /// [`Self::read`] into `out`, which is as long as the buffer.
    pub fn read_into(&self, buffer: &wgpu::Buffer, out: &mut [u8]) {
        let slice = buffer.slice(..);
        slice.map_async(wgpu::MapMode::Read, |r| r.expect("cannot read back from the GPU"));
        self.device.poll(wgpu::PollType::wait_indefinitely()).expect("GPU lost");
        out.copy_from_slice(&slice.get_mapped_range().expect("not mapped"));
        buffer.unmap();
    }
}

/// Bind group layout entry for compute: a buffer.
pub fn buffer_entry(binding: u32, ty: wgpu::BufferBindingType) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer { ty, has_dynamic_offset: false, min_binding_size: None },
        count: None,
    }
}

/// Storage buffer, read-write or read-only.
pub fn storage(read_only: bool) -> wgpu::BufferBindingType {
    wgpu::BufferBindingType::Storage { read_only }
}
