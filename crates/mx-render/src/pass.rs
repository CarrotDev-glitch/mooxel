//! One full-frame fragment pass: input textures at bindings 0.., then buffers. Pictures stay on the GPU between
//! passes; [`Gpu::download`] is the only wait.

use crate::{Frame, Gpu};
use std::collections::HashMap;
use std::sync::Mutex;

pub(crate) type Cache = Mutex<HashMap<&'static str, wgpu::RenderPipeline>>;

/// An RGBA picture in GPU memory.
#[derive(Debug, Clone)]
pub(crate) struct Image {
    pub texture: wgpu::Texture,
    pub width: u32,
    pub height: u32,
}

impl Gpu {
    fn check_size(&self, width: u32, height: u32) -> Result<(), String> {
        let limit = self.max_side();
        if width == 0 || height == 0 || width > limit || height > limit {
            return Err(format!("unsupported frame size {width}x{height}"));
        }
        Ok(())
    }

    /// The longest side a picture may have.
    pub(crate) fn max_side(&self) -> u32 {
        self.device.limits().max_texture_dimension_2d
    }

    fn image(&self, width: u32, height: u32) -> Result<Image, String> {
        self.check_size(width, height)?;
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        Ok(Image { texture, width, height })
    }

    pub(crate) fn upload(&self, frame: &Frame) -> Result<Image, String> {
        let image = self.image(frame.width, frame.height)?;
        if frame.rgba.len() != frame.width as usize * frame.height as usize * 4 {
            return Err("frame data does not match its size".into());
        }
        self.queue.write_texture(
            image.texture.as_image_copy(),
            &frame.rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(frame.width * 4),
                rows_per_image: None,
            },
            image.texture.size(),
        );
        Ok(image)
    }

    pub(crate) fn download(&self, image: &Image) -> Result<Frame, String> {
        let encoder = self.device.create_command_encoder(&Default::default());
        self.read_back(encoder, &image.texture, image.texture.size())
    }

    fn encode(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        target: &Image,
        load: wgpu::LoadOp<wgpu::Color>,
        draw: Option<(&wgpu::RenderPipeline, &wgpu::BindGroup)>,
    ) {
        let view = target.texture.create_view(&Default::default());
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        if let Some((pipeline, bind)) = draw {
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, bind, &[]);
            pass.draw(0..3, 0..1);
        }
    }

    /// A picture of one colour.
    pub(crate) fn cleared(&self, width: u32, height: u32, color: [u8; 4]) -> Result<Image, String> {
        let image = self.image(width, height)?;
        let [r, g, b, a] = color.map(|c| f64::from(c) / 255.0);
        let mut encoder = self.device.create_command_encoder(&Default::default());
        self.encode(&mut encoder, &image, wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a }), None);
        self.queue.submit([encoder.finish()]);
        Ok(image)
    }

    fn pipeline(&self, shader: &'static str) -> Result<wgpu::RenderPipeline, String> {
        let mut cache = self.pipelines.lock().map_err(|e| e.to_string())?;
        Ok(cache
            .entry(shader)
            .or_insert_with(|| {
                let module = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: None,
                    source: wgpu::ShaderSource::Wgsl(shader.into()),
                });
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
                        targets: &[Some(wgpu::TextureFormat::Rgba8Unorm.into())],
                    }),
                    primitive: Default::default(),
                    depth_stencil: None,
                    multisample: Default::default(),
                    multiview_mask: None,
                    cache: None,
                })
            })
            .clone())
    }

    /// Draws `shader` with `inputs` at bindings 0.. and `buffers` after them.
    pub(crate) fn draw_pass(
        &self,
        shader: &'static str,
        width: u32,
        height: u32,
        inputs: &[&Image],
        buffers: &[wgpu::Buffer],
    ) -> Result<Image, String> {
        let target = self.image(width, height)?;
        let pipeline = self.pipeline(shader)?;
        let views: Vec<_> = inputs.iter().map(|i| i.texture.create_view(&Default::default())).collect();
        let entries: Vec<_> = views
            .iter()
            .map(wgpu::BindingResource::TextureView)
            .chain(buffers.iter().map(|b| b.as_entire_binding()))
            .enumerate()
            .map(|(i, resource)| wgpu::BindGroupEntry {
                binding: i as u32,
                resource,
            })
            .collect();
        let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &entries,
        });
        let mut encoder = self.device.create_command_encoder(&Default::default());
        self.encode(&mut encoder, &target, Default::default(), Some((&pipeline, &bind)));
        self.queue.submit([encoder.finish()]);
        Ok(target)
    }

    pub(crate) fn buffer(&self, bytes: &[u8], usage: wgpu::BufferUsages) -> wgpu::Buffer {
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: bytes.len().max(4) as u64,
            usage: usage | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.queue.write_buffer(&buffer, 0, bytes);
        buffer
    }

    /// A pass whose buffers are read-only float arrays.
    pub(crate) fn run(&self, shader: &'static str, width: u32, height: u32, inputs: &[&Image], data: &[&[f32]]) -> Result<Image, String> {
        let buffers: Vec<_> = data
            .iter()
            .map(|values| {
                let bytes: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
                self.buffer(&bytes, wgpu::BufferUsages::STORAGE)
            })
            .collect();
        self.draw_pass(shader, width, height, inputs, &buffers)
    }

    /// [`Gpu::run`] from and to CPU memory. `shader` has entry points `vs` and `fs` and must read every binding
    /// it is given.
    pub(crate) fn pass(&self, shader: &'static str, width: u32, height: u32, inputs: &[&Frame], data: &[&[f32]]) -> Result<Frame, String> {
        let images = inputs.iter().map(|f| self.upload(f)).collect::<Result<Vec<_>, _>>()?;
        let images: Vec<&Image> = images.iter().collect();
        self.download(&self.run(shader, width, height, &images, data)?)
    }
}
