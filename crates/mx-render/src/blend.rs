use crate::{Frame, Gpu};

pub const MODES: [&str; 38] = [
    "normal",
    "multiply",
    "screen",
    "darken",
    "lighten",
    "difference",
    "exclusion",
    "hard-light",
    "overlay",
    "linear-burn",
    "classic-color-burn",
    "classic-color-dodge",
    "subtract",
    "divide",
    "classic-difference",
    "linear-light",
    "vivid-light",
    "pin-light",
    "hard-mix",
    "darker-color",
    "lighter-color",
    "stencil-alpha",
    "stencil-luma",
    "silhouette-alpha",
    "silhouette-luma",
    "alpha-add",
    "luminescent-premul",
    "color-dodge",
    "color-burn",
    "soft-light",
    "add",
    "linear-dodge",
    "hue",
    "saturation",
    "color",
    "luminosity",
    "dissolve",
    "dancing-dissolve",
];

impl Gpu {
    pub fn blend(&self, mode: &str, back: &Frame, src: &Frame) -> Result<Frame, String> {
        self.blend_seeded(mode, back, src, 0)
    }

    /// `seed` is the frame number. Only dancing dissolve uses it.
    pub fn blend_seeded(&self, mode: &str, back: &Frame, src: &Frame, seed: u32) -> Result<Frame, String> {
        let index = MODES
            .iter()
            .position(|m| *m == mode)
            .ok_or_else(|| format!("unsupported blend mode: {mode}"))?;
        if (back.width, back.height) != (src.width, src.height) {
            return Err("layer sizes differ".into());
        }
        let size = wgpu::Extent3d {
            width: back.width,
            height: back.height,
            depth_or_array_layers: 1,
        };
        let texture = |usage| {
            self.device.create_texture(&wgpu::TextureDescriptor {
                label: None,
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
        };
        let inputs = [back, src].map(|frame| {
            let t = texture(wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST);
            self.queue.write_texture(
                t.as_image_copy(),
                &frame.rgba,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(frame.width * 4),
                    rows_per_image: None,
                },
                size,
            );
            t.create_view(&Default::default())
        });
        let uniform = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut bytes = [0u8; 16];
        bytes[..4].copy_from_slice(&(index as u32).to_le_bytes());
        bytes[4..8].copy_from_slice(&seed.to_le_bytes());
        self.queue.write_buffer(&uniform, 0, &bytes);

        let module = self.device.create_shader_module(wgpu::include_wgsl!("blend.wgsl"));
        let pipeline = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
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
        });
        let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&inputs[0]),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&inputs[1]),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: uniform.as_entire_binding(),
                },
            ],
        });
        let target = texture(wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC);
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
        self.read_back(encoder, &target, size)
    }
}
