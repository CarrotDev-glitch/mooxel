pub mod blend;
mod buffer;
pub mod compare;
pub mod css;
pub mod easing;
pub mod effects;
pub mod grade;
pub mod layer;
pub mod layer_fx;
pub mod mask;
pub mod media;
mod pass;
pub mod path;
pub mod rects;
mod sample;
pub mod scene;
pub mod style;
pub mod transition;
mod turbulence;
mod videofx;
pub use videofx::Part;

#[derive(Debug)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

pub struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipelines: pass::Cache,
    pub adapter: wgpu::AdapterInfo,
}

impl Gpu {
    pub fn new() -> Result<Self, String> {
        pollster::block_on(async {
            let instance = wgpu::Instance::default();
            let mut options = wgpu::RequestAdapterOptions::default();
            let adapter = match instance.request_adapter(&options).await {
                Ok(a) => a,
                Err(_) => {
                    options.force_fallback_adapter = true;
                    instance.request_adapter(&options).await.map_err(|e| e.to_string())?
                }
            };
            let (device, queue) = adapter
                .request_device(&wgpu::DeviceDescriptor::default())
                .await
                .map_err(|e| e.to_string())?;
            Ok(Self {
                device,
                queue,
                pipelines: Default::default(),
                adapter: adapter.get_info(),
            })
        })
    }

    pub fn solid(&self, width: u32, height: u32, color: [u8; 4]) -> Result<Frame, String> {
        let size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = texture.create_view(&Default::default());
        let [r, g, b, a] = color.map(|c| f64::from(c) / 255.0);
        let mut encoder = self.device.create_command_encoder(&Default::default());
        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        self.read_back(encoder, &texture, size)
    }

    fn read_back(&self, mut encoder: wgpu::CommandEncoder, texture: &wgpu::Texture, size: wgpu::Extent3d) -> Result<Frame, String> {
        let row = size.width * 4;
        let padded = row.next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(padded) * u64::from(size.height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded),
                    rows_per_image: None,
                },
            },
            size,
        );
        self.queue.submit([encoder.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        buffer.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        self.device.poll(wgpu::PollType::wait_indefinitely()).map_err(|e| e.to_string())?;
        rx.recv().map_err(|e| e.to_string())?.map_err(|e| e.to_string())?;
        let mapped = buffer.slice(..).get_mapped_range().map_err(|e| e.to_string())?;
        let rgba = mapped
            .chunks(padded as usize)
            .flat_map(|line| &line[..row as usize])
            .copied()
            .collect();
        Ok(Frame {
            width: size.width,
            height: size.height,
            rgba,
        })
    }
}
