//! Showing frames in a window without bringing them back to the CPU.

use crate::pass::Image;
use crate::{Frame, Gpu};

/// A frame held in GPU memory, from [`Gpu::draw`].
#[derive(Debug)]
pub struct Picture(pub(crate) Image);

impl Picture {
    pub fn size(&self) -> (u32, u32) {
        (self.0.width, self.0.height)
    }
}

/// A window's surface.
pub struct Screen {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    pipeline: wgpu::RenderPipeline,
}

impl Screen {
    pub fn size(&self) -> (u32, u32) {
        (self.config.width, self.config.height)
    }
}

impl Gpu {
    /// The pixels of `picture`.
    pub fn read(&self, picture: &Picture) -> Result<Frame, String> {
        self.download(&picture.0)
    }

    /// A device and the surface of `window`, which is `width` x `height` pixels. Presenting waits for the display.
    pub fn with_window(window: impl Into<wgpu::SurfaceTarget<'static>>, width: u32, height: u32) -> Result<(Self, Screen), String> {
        let instance = wgpu::Instance::default();
        let surface = instance.create_surface(window).map_err(|e| e.to_string())?;
        let gpu = Self::with_instance(&instance, Some(&surface))?;
        let caps = surface.get_capabilities(&gpu.handle);
        let mut config = surface
            .get_default_config(&gpu.handle, width.max(1), height.max(1))
            .ok_or("the GPU cannot draw to this window")?;
        // Pictures are already sRGB coded, so the surface must not code them again.
        use wgpu::TextureFormat::{Bgra8Unorm, Rgba8Unorm};
        if let Some(format) = caps.formats.iter().copied().find(|f| matches!(f, Bgra8Unorm | Rgba8Unorm)) {
            config.format = format;
        }
        config.present_mode = wgpu::PresentMode::AutoVsync;
        surface.configure(&gpu.device, &config);
        let pipeline = gpu.screen_pipeline(config.format);
        Ok((gpu, Screen { surface, config, pipeline }))
    }

    /// Call when the window changes size.
    pub fn resize(&self, screen: &mut Screen, width: u32, height: u32) {
        let limit = self.max_side();
        screen.config.width = width.clamp(1, limit);
        screen.config.height = height.clamp(1, limit);
        screen.surface.configure(&self.device, &screen.config);
    }

    /// Shows `picture` centred. `false` if the window could not take a frame just now (hidden, or being resized).
    pub fn show(&self, screen: &mut Screen, picture: &Picture) -> Result<bool, String> {
        use wgpu::CurrentSurfaceTexture as Current;
        let target = match screen.surface.get_current_texture() {
            Current::Success(t) | Current::Suboptimal(t) => t,
            Current::Outdated | Current::Lost => {
                screen.surface.configure(&self.device, &screen.config);
                return Ok(false);
            }
            Current::Timeout | Current::Occluded => return Ok(false),
            Current::Validation => return Err("the window surface failed".into()),
        };
        let offset = [
            (screen.config.width.saturating_sub(picture.0.width) / 2) as f32,
            (screen.config.height.saturating_sub(picture.0.height) / 2) as f32,
        ];
        let view = target.texture.create_view(&Default::default());
        self.blit(&screen.pipeline, &view, picture, offset);
        self.queue.present(target);
        Ok(true)
    }

    fn screen_pipeline(&self, format: wgpu::TextureFormat) -> wgpu::RenderPipeline {
        let module = self.device.create_shader_module(wgpu::include_wgsl!("screen.wgsl"));
        self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: None,
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(format.into())],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        })
    }

    fn blit(&self, pipeline: &wgpu::RenderPipeline, view: &wgpu::TextureView, picture: &Picture, offset: [f32; 2]) {
        let bytes: Vec<u8> = [offset[0], offset[1], 0.0, 0.0].iter().flat_map(|v| v.to_le_bytes()).collect();
        let offset = self.buffer(&bytes, wgpu::BufferUsages::UNIFORM);
        let source = picture.0.texture.create_view(&Default::default());
        let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&source),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: offset.as_entire_binding(),
                },
            ],
        });
        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &bind, &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit([encoder.finish()]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_centred_over_black() -> Result<(), String> {
        let gpu = Gpu::new()?;
        // Half transparent red.
        let picture = Picture(gpu.cleared(2, 2, [255, 0, 0, 128])?);
        let target = gpu.cleared(4, 4, [0, 255, 0, 255])?;
        let view = target.texture.create_view(&Default::default());
        let pipeline = gpu.screen_pipeline(wgpu::TextureFormat::Rgba8Unorm);
        gpu.blit(&pipeline, &view, &picture, [1.0, 1.0]);
        let out = gpu.download(&target)?;
        let at = |x: usize, y: usize| &out.rgba[(y * 4 + x) * 4..][..4];
        assert_eq!(at(0, 0), [0, 0, 0, 255]);
        assert_eq!(at(3, 3), [0, 0, 0, 255]);
        assert_eq!(at(1, 1), [128, 0, 0, 255]);
        assert_eq!(at(2, 2), [128, 0, 0, 255]);
        Ok(())
    }
}
