use mcrs_minecraft_entity_animation::PropertyDeclarations;
use mcrs_minecraft_entity_gpu::{DrawTargets, EntityGpu, RigBuffer};
use mcrs_minecraft_entity_library::{Capacities, EntityLibrary, EntityPack, TextureImage};
use wgpu::CommandEncoderDescriptor;

pub struct Gpu {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub name: String,
}

impl Gpu {
    pub fn new() -> Option<Self> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::PRIMARY,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapter = futures_lite::future::block_on(instance.request_adapter(
            &wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                ..Default::default()
            },
        ))
        .ok()?;
        let info = adapter.get_info();
        let (device, queue) =
            futures_lite::future::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
                label: Some("entity render test"),
                required_features: adapter.features() & wgpu::Features::TIMESTAMP_QUERY,
                required_limits: wgpu::Limits::default(),
                ..Default::default()
            }))
            .ok()?;
        Some(Self {
            device,
            queue,
            name: format!("{} ({:?})", info.name, info.backend),
        })
    }

    pub fn entity_gpu(
        &self,
        library: &EntityLibrary,
        capacities: Capacities,
        slots: u32,
    ) -> EntityGpu {
        EntityGpu::new(
            &self.device,
            library,
            capacities,
            slots,
            DrawTargets {
                colors: [
                    wgpu::TextureFormat::Rgba8Unorm,
                    wgpu::TextureFormat::Rgba16Float,
                    wgpu::TextureFormat::Rgba16Float,
                ],
                depth: wgpu::TextureFormat::Depth32Float,
                depth_compare: wgpu::CompareFunction::GreaterEqual,
            },
            &self.queue,
        )
    }

    pub fn read(&self, buffer: &wgpu::Buffer) -> Vec<u8> {
        self.read_copy(|device, encoder| {
            let staging = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("readback"),
                size: buffer.size(),
                usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            encoder.copy_buffer_to_buffer(buffer, 0, &staging, 0, buffer.size());
            staging
        })
    }

    pub fn read_rig(&self, entity_gpu: &EntityGpu, buffer: RigBuffer) -> Vec<u8> {
        self.read_copy(|device, encoder| {
            entity_gpu.encode_copy_for_reading(buffer, device, encoder)
        })
    }

    fn read_copy(
        &self,
        encode: impl FnOnce(&wgpu::Device, &mut wgpu::CommandEncoder) -> wgpu::Buffer,
    ) -> Vec<u8> {
        let mut encoder = self
            .device
            .create_command_encoder(&CommandEncoderDescriptor::default());
        let staging = encode(&self.device, &mut encoder);
        self.queue.submit([encoder.finish()]);
        let slice = staging.slice(..);
        slice.map_async(wgpu::MapMode::Read, |result| result.unwrap());
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .unwrap();
        let bytes = slice.get_mapped_range().unwrap().to_vec();
        staging.unmap();
        bytes
    }
}

pub fn pack() -> EntityPack {
    let pack = EntityPack::repository(&PropertyDeclarations::default());
    assert!(pack.diagnostics.is_empty(), "{:#?}", pack.diagnostics);
    pack
}

pub fn white_texture() -> TextureImage {
    TextureImage {
        identifier: "test:white".into(),
        width: std::num::NonZero::new(16).unwrap(),
        height: 16,
        rgba: vec![255; 16 * 16 * 4],
    }
}
