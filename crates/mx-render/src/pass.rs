//! One full-frame fragment pass: input textures at bindings 0.., then read-only float arrays.

use crate::{Frame, Gpu};
use std::collections::HashMap;
use std::sync::Mutex;

pub(crate) type Cache = Mutex<HashMap<&'static str, wgpu::RenderPipeline>>;

impl Gpu {
    /// `shader` has entry points `vs` and `fs` and must read every binding it is given.
    pub(crate) fn pass(&self, shader: &'static str, width: u32, height: u32, inputs: &[&Frame], data: &[&[f32]]) -> Result<Frame, String> {
        let limit = self.device.limits().max_texture_dimension_2d;
        let sizes = inputs.iter().map(|f| (f.width, f.height)).chain([(width, height)]);
        for (w, h) in sizes {
            if w == 0 || h == 0 || w > limit || h > limit {
                return Err(format!("unsupported frame size {w}x{h}"));
            }
        }
        if inputs.iter().any(|f| f.rgba.len() != (f.width * f.height * 4) as usize) {
            return Err("frame data does not match its size".into());
        }
        let texture = |width, height, usage| {
            self.device.create_texture(&wgpu::TextureDescriptor {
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
                usage,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
        };
        let views: Vec<_> = inputs
            .iter()
            .map(|frame| {
                let t = texture(
                    frame.width,
                    frame.height,
                    wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                );
                self.queue.write_texture(
                    t.as_image_copy(),
                    &frame.rgba,
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(frame.width * 4),
                        rows_per_image: None,
                    },
                    t.size(),
                );
                t.create_view(&Default::default())
            })
            .collect();
        let buffers: Vec<_> = data
            .iter()
            .map(|values| {
                let bytes: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
                let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                    label: None,
                    size: bytes.len().max(4) as u64,
                    usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                self.queue.write_buffer(&buffer, 0, &bytes);
                buffer
            })
            .collect();

        let pipeline = self
            .pipelines
            .lock()
            .map_err(|e| e.to_string())?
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
            .clone();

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
        let target = texture(
            width,
            height,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        );
        let view = target.create_view(&Default::default());
        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: Default::default(),
                })],
                ..Default::default()
            });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bind, &[]);
            pass.draw(0..3, 0..1);
        }
        self.read_back(encoder, &target, target.size())
    }
}
