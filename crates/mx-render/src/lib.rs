pub mod blend;
mod buffer;
pub mod compare;
pub mod css;
pub use mx_model::easing;
pub mod effects;
pub mod grade;
pub mod layer;
pub mod layer_fx;
pub mod mask;
pub mod media;
mod pass;
pub mod path;
pub mod rects;
use mx_model::sample;
pub mod scene;
mod screen;
pub mod style;
pub mod transition;
mod turbulence;
mod videofx;
pub use screen::{Picture, Screen};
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
    /// The last picture worth keeping between frames, under what it was made from.
    kept: std::sync::Mutex<Option<(String, pass::Image)>>,
    /// Mask coverages of recent frames, oldest first.
    covers: std::sync::Mutex<Vec<(String, pass::Image)>>,
    /// Nanoseconds spent uploading.
    uploaded: std::sync::atomic::AtomicU64,
    pub adapter: wgpu::AdapterInfo,
    handle: wgpu::Adapter,
}

impl Gpu {
    pub fn new() -> Result<Self, String> {
        Self::with_instance(&wgpu::Instance::default(), None)
    }

    /// A device that can also draw to `surface`, if one is given.
    fn with_instance(instance: &wgpu::Instance, surface: Option<&wgpu::Surface<'_>>) -> Result<Self, String> {
        pollster::block_on(async {
            // A laptop with two GPUs otherwise tends to give the slower one. `WGPU_POWER_PREF=low` asks for it.
            let mut options = wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::from_env().unwrap_or(wgpu::PowerPreference::HighPerformance),
                compatible_surface: surface,
                ..Default::default()
            };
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
                kept: Default::default(),
                covers: Default::default(),
                uploaded: Default::default(),
                adapter: adapter.get_info(),
                handle: adapter,
            })
        })
    }

    pub fn solid(&self, width: u32, height: u32, color: [u8; 4]) -> Result<Frame, String> {
        self.download(&self.cleared(width, height, color)?)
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
        let mut rgba = Vec::with_capacity(row as usize * size.height as usize);
        for line in mapped.chunks(padded as usize) {
            rgba.extend_from_slice(&line[..row as usize]);
        }
        Ok(Frame {
            width: size.width,
            height: size.height,
            rgba,
        })
    }
}
